//! The browser UI: the same React app as the desktop (apps/desktop/frontend), built with
//! `npm run build` there and compiled into this binary. In browser mode the app talks to
//! the REST API and event stream below instead of Tauri.

use axum::http::{StatusCode, Uri, header};
use axum::response::{Html, IntoResponse, Response};
use rust_embed::Embed;

#[derive(Embed)]
#[folder = "../desktop/frontend/dist"]
struct Ui;

const FAVICON: &[u8] = include_bytes!("../../desktop/icons/128x128.png");

const MISSING: &str = "<!DOCTYPE html><meta charset=utf-8><title>Scaler</title>\
<body style=\"font:15px system-ui;background:#0e1015;color:#e7e9ef;display:grid;place-items:center;height:100vh;margin:0\">\
<p>The web UI was not built into this server. Run <code>npm install &amp;&amp; npm run build</code> in \
<code>apps/desktop/frontend</code>, then build the server again.</p>";

/// The app's page. The app itself shows the log-in form when the API answers 401.
pub fn index_html() -> Response {
    match Ui::get("index.html") {
        Some(f) => ([(header::CACHE_CONTROL, "no-cache")], Html(f.data.into_owned())).into_response(),
        None => Html(MISSING).into_response(),
    }
}

pub async fn index() -> Response {
    index_html()
}

/// Scripts, styles, fonts and images of the app.
pub async fn asset(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let Some(f) = Ui::get(path).filter(|_| !path.is_empty()) else {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    };
    // Vite puts a content hash in every file name under assets/, so those never change.
    let cache = if path.starts_with("assets/") { "public, max-age=31536000, immutable" } else { "no-cache" };
    ([(header::CONTENT_TYPE, f.metadata.mimetype().to_owned()), (header::CACHE_CONTROL, cache.to_owned())], f.data.into_owned()).into_response()
}

pub async fn favicon() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "image/png"), (header::CACHE_CONTROL, "max-age=86400")], FAVICON)
}
