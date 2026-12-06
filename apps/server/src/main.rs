//! scaler-server: the web platform. Runs on the PC with the GPU; upload recordings
//! from any browser (or the mobile app), get the exports back.
//!
//! Same engine and queue as the desktop app. One access token protects everything.

mod auth;
mod jobs;
mod uploads;
mod web;

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Context;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router, middleware};
use clap::Parser;
use scaler_core::doctor::Check;
use scaler_core::queue::Queue;
use tokio::sync::OnceCell;

#[derive(Parser)]
#[command(name = "scaler-server", version, about = "Scaler web platform: upload screen recordings from a browser or phone, download sharp exports")]
struct Args {
    /// Address to listen on. 127.0.0.1 = this PC only; 0.0.0.0 = also phones and PCs on your network.
    #[arg(long, default_value = "127.0.0.1:8080")]
    listen: SocketAddr,

    /// Where uploads, jobs and exports are kept. Default: %LOCALAPPDATA%\scaler\server
    #[arg(long)]
    data_dir: Option<PathBuf>,

    /// Access token (at least 12 characters). Default: generated once and kept in <data-dir>\token.txt.
    #[arg(long, env = "SCALER_TOKEN", hide_env_values = true)]
    token: Option<String>,

    /// Delete finished jobs and their exports after this many days.
    #[arg(long, default_value_t = 7)]
    keep_days: u64,

    /// Largest recording accepted, in GB.
    #[arg(long, default_value_t = 20.0)]
    max_upload_gb: f64,
}

pub type Uploads = Mutex<HashMap<String, Arc<tokio::sync::Mutex<uploads::Upload>>>>;

pub struct Inner {
    pub data_dir: PathBuf,
    pub token: String,
    pub max_upload: u64,
    pub queue: Arc<Queue>,
    pub events: tokio::sync::broadcast::Sender<String>,
    pub uploads: Uploads,
    pub checks: OnceCell<Vec<Check>>,
}

pub type AppState = Arc<Inner>;

// ---- errors --------------------------------------------------------------------

/// A JSON error: `{"error": "...", ...extra}`.
#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    message: String,
    extra: serde_json::Map<String, serde_json::Value>,
}

pub type ApiResult<T> = Result<T, ApiError>;

impl ApiError {
    pub fn new(status: StatusCode, message: impl Into<String>) -> Self {
        ApiError { status, message: message.into(), extra: Default::default() }
    }
    pub fn bad(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, message)
    }
    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, message)
    }
    pub fn internal(e: impl std::fmt::Display) -> Self {
        tracing::error!("{e}");
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
    }
    pub fn with(mut self, key: &str, value: impl serde::Serialize) -> Self {
        self.extra.insert(key.into(), serde_json::to_value(value).unwrap_or_default());
        self
    }
}

impl From<std::io::Error> for ApiError {
    fn from(e: std::io::Error) -> Self {
        ApiError::internal(e)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut body = self.extra;
        body.insert("error".into(), self.message.into());
        (self.status, Json(serde_json::Value::Object(body))).into_response()
    }
}

// ---- status --------------------------------------------------------------------

async fn status(State(st): State<AppState>) -> Json<serde_json::Value> {
    let checks = st.checks.get_or_init(|| async { tokio::task::spawn_blocking(scaler_core::doctor::checks).await.unwrap_or_default() }).await;
    Json(serde_json::json!({
        "version": env!("CARGO_PKG_VERSION"),
        "checks": checks,
        "busy": st.queue.busy(),
        "max_upload": st.max_upload,
        "chunk_size": uploads::CHUNK,
    }))
}

pub fn router(st: AppState) -> Router {
    let chunk_limit = (uploads::CHUNK * 2) as usize;
    Router::new()
        .route("/", get(web::index))
        .route("/favicon.png", get(web::favicon))
        .route("/login", get(auth::login_page))
        .route("/api/login", post(auth::login))
        .route("/api/logout", post(auth::logout))
        .route("/api/status", get(status))
        .route("/api/events", get(jobs::events))
        .route("/api/uploads", post(uploads::create))
        .route("/api/uploads/{id}", get(uploads::status).delete(uploads::delete).put(uploads::put_chunk).layer(DefaultBodyLimit::max(chunk_limit)))
        .route("/api/uploads/{id}/finish", post(uploads::finish).layer(DefaultBodyLimit::max(64 * 1024 * 1024)))
        .route("/api/jobs", get(jobs::list))
        .route("/api/jobs/{id}", get(jobs::get).delete(jobs::delete))
        .route("/api/jobs/{id}/cancel", post(jobs::cancel))
        .route("/api/jobs/{id}/retry", post(jobs::retry))
        .route("/api/jobs/{id}/files/{name}", get(jobs::file))
        .fallback(web::asset)
        .layer(middleware::from_fn_with_state(st.clone(), auth::require))
        .layer(tower_http::trace::TraceLayer::new_for_http())
        .with_state(st)
}

/// The address other devices on the network can use (no traffic is sent).
fn lan_ip() -> Option<std::net::IpAddr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?; // TEST-NET address: only picks the outgoing interface
    s.local_addr().ok().map(|a| a.ip())
}

fn default_data_dir() -> PathBuf {
    scaler_core::captions::data_dir().join("server")
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "scaler_server=info,tower_http=warn".into()))
        .init();
    let a = Args::parse();
    anyhow::ensure!(a.max_upload_gb > 0.0 && a.keep_days >= 1, "--max-upload-gb must be positive and --keep-days at least 1");

    let data_dir = a.data_dir.unwrap_or_else(default_data_dir);
    for sub in ["uploads", "jobs"] {
        std::fs::create_dir_all(data_dir.join(sub)).with_context(|| format!("creating {}", data_dir.join(sub).display()))?;
    }
    let token = auth::load_or_create(&data_dir, a.token)?;

    let (events, _) = tokio::sync::broadcast::channel(512);
    let shutting_down = Arc::new(AtomicBool::new(false));
    let restored = jobs::restore(&data_dir);
    let restored_count = restored.len();
    let queue = Queue::start(jobs::sink(data_dir.clone(), events.clone(), shutting_down.clone()), restored);
    let uploads: Uploads = Mutex::new(uploads::restore(&data_dir.join("uploads")).into_iter().map(|(id, u)| (id, Arc::new(tokio::sync::Mutex::new(u)))).collect());

    let st: AppState = Arc::new(Inner {
        data_dir: data_dir.clone(),
        token: token.clone(),
        max_upload: (a.max_upload_gb * 1e9) as u64,
        queue,
        events,
        uploads,
        checks: OnceCell::new(),
    });

    // Housekeeping: old jobs and abandoned uploads.
    {
        let st = st.clone();
        let keep = a.keep_days;
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_secs(3600));
            loop {
                tick.tick().await;
                jobs::expire(&st, keep).await;
                uploads::expire(&st, 2 * 86400);
            }
        });
    }
    // Warm up the machine checks (the encoder test takes a moment).
    {
        let st = st.clone();
        tokio::spawn(async move {
            let _ = status(State(st)).await;
        });
    }

    let listener = tokio::net::TcpListener::bind(a.listen).await.with_context(|| format!("cannot listen on {}", a.listen))?;
    println!("Scaler web is running. Data: {}", data_dir.display());
    if restored_count > 0 {
        println!("  {restored_count} job(s) restored from the last run");
    }
    let port = a.listen.port();
    if a.listen.ip().is_unspecified() {
        println!("  On this PC:          http://127.0.0.1:{port}/login?token={token}");
        if let Some(ip) = lan_ip() {
            println!("  On your network:     http://{ip}:{port}/login?token={token}");
        }
        println!("  Anyone on the network who has the token can use this server. Plain HTTP: use it on networks you trust.");
    } else {
        println!("  Open: http://{}/login?token={token}", a.listen);
        if a.listen.ip().is_loopback() {
            println!("  (this PC only; add --listen 0.0.0.0:{port} to use it from your phone)");
        }
    }
    println!("  Ctrl+C to stop. An unfinished job starts again next time.");

    let app = router(st.clone());
    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            let _ = tokio::signal::ctrl_c().await;
            println!("Stopping...");
            // Stop ffmpeg/whisper (child processes would outlive us on Windows), but keep the
            // job marked as running on disk so it is resumed next time.
            shutting_down.store(true, Ordering::SeqCst);
            scaler_core::cancel::request();
            for _ in 0..50 {
                if !st.queue.list().iter().any(|j| j.state == scaler_core::queue::State::Running) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            // Open event streams never finish on their own; everything is saved, so just go.
            std::process::exit(0);
        })
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests;
