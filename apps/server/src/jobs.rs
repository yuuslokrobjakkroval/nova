//! Jobs on the server: each upload gets a folder `jobs/<id>/` holding the recording,
//! `spec.json`, `job.json` (kept up to date) and `out/` with the exports.
//!
//!   GET    /api/jobs                       all jobs
//!   GET    /api/jobs/{id}
//!   POST   /api/jobs/{id}/cancel
//!   POST   /api/jobs/{id}/retry            optional JobSpec body: run again (overwriting)
//!   DELETE /api/jobs/{id}                  forget it and delete its files
//!   GET    /api/jobs/{id}/files/{name}     download an export (?inline=1 to play it)
//!   GET    /api/events                     server-sent events: job / progress / resync

use std::convert::Infallible;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::Json;
use axum::body::Body;
use axum::extract::{Path as UrlPath, Query, Request, State};
use axum::http::{HeaderValue, header};
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use futures_util::Stream;
use scaler_core::queue::{JobView, Sink, Update};
use scaler_core::{CursorLog, JobSpec};
use serde::Deserialize;
use tokio_stream::StreamExt;
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::wrappers::errors::BroadcastStreamRecvError;
use tower::ServiceExt;
use tower_http::services::ServeFile;

use crate::{ApiError, ApiResult, AppState};

pub fn job_dir(data_dir: &Path, id: u64) -> PathBuf {
    data_dir.join("jobs").join(id.to_string())
}

/// Write via a temporary file so a crash never leaves half a JSON file.
fn write_json(path: &Path, value: &impl serde::Serialize) -> std::io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(value)?)?;
    std::fs::rename(tmp, path)
}

/// The queue's sink: keep `job.json` current and tell every connected browser.
pub fn sink(data_dir: PathBuf, events: tokio::sync::broadcast::Sender<String>, shutting_down: std::sync::Arc<std::sync::atomic::AtomicBool>) -> Sink {
    Box::new(move |u| match u {
        Update::Job(v) => {
            // During shutdown the running job is stopped; leave it marked running on disk
            // so it starts again next time instead of showing as cancelled.
            if !shutting_down.load(Ordering::SeqCst) {
                let dir = job_dir(&data_dir, v.id);
                if dir.is_dir() {
                    if let Err(e) = write_json(&dir.join("job.json"), v) {
                        tracing::warn!("saving job {}: {e}", v.id);
                    }
                }
            }
            if let Ok(s) = serde_json::to_string(&serde_json::json!({ "type": "job", "job": v })) {
                let _ = events.send(s);
            }
        }
        Update::Progress { id, stage, progress } => {
            if let Ok(s) = serde_json::to_string(&serde_json::json!({ "type": "progress", "id": id, "stage": stage, "progress": progress })) {
                let _ = events.send(s);
            }
        }
    })
}

/// Jobs saved by an earlier run.
pub fn restore(data_dir: &Path) -> Vec<(JobView, JobSpec)> {
    let Ok(rd) = std::fs::read_dir(data_dir.join("jobs")) else { return Vec::new() };
    let mut out: Vec<(JobView, JobSpec)> = rd
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let dir = e.path();
            let view: JobView = serde_json::from_slice(&std::fs::read(dir.join("job.json")).ok()?).ok()?;
            let spec: JobSpec = serde_json::from_slice(&std::fs::read(dir.join("spec.json")).ok()?).ok()?;
            (dir.file_name()?.to_str()? == view.id.to_string()).then_some((view, spec))
        })
        .collect();
    out.sort_by_key(|(v, _)| v.id);
    out
}

/// Turn a finished upload into a queued job.
pub async fn create_from_upload(st: &AppState, part: &Path, name: &str, mut spec: JobSpec, cursor: Option<CursorLog>) -> ApiResult<JobView> {
    let id = st.queue.reserve_id();
    let dir = job_dir(&st.data_dir, id);
    tokio::fs::create_dir_all(dir.join("out")).await?;
    let input = dir.join(name);
    tokio::fs::rename(part, &input).await?;
    if let Some(log) = cursor {
        log.save(&CursorLog::sidecar_path(&input)).map_err(ApiError::internal)?;
    }
    // The server decides where files go; the client only chooses what to make.
    spec.out_dir = Some(dir.join("out"));
    spec.cursor = None;
    spec.whisper_model = None;
    spec.force = true;
    write_json(&dir.join("spec.json"), &spec)?;
    let queue = st.queue.clone();
    let view = tokio::task::spawn_blocking(move || queue.add_as(id, &input, spec, "upload")) // add probes the file
        .await
        .map_err(ApiError::internal)?
        .ok_or_else(|| ApiError::bad("that recording is already queued"))?;
    tracing::info!("job {id}: queued {name}");
    Ok(view)
}

pub async fn list(State(st): State<AppState>) -> Json<Vec<JobView>> {
    Json(st.queue.list())
}

pub async fn get(State(st): State<AppState>, UrlPath(id): UrlPath<u64>) -> ApiResult<Json<JobView>> {
    st.queue.get(id).map(Json).ok_or_else(|| ApiError::not_found("no such job"))
}

pub async fn cancel(State(st): State<AppState>, UrlPath(id): UrlPath<u64>) -> ApiResult<Json<serde_json::Value>> {
    st.queue.get(id).ok_or_else(|| ApiError::not_found("no such job"))?;
    st.queue.cancel(id);
    Ok(Json(serde_json::json!({ "ok": true })))
}

pub async fn retry(State(st): State<AppState>, UrlPath(id): UrlPath<u64>, body: Option<Json<JobSpec>>) -> ApiResult<Json<JobView>> {
    let old = st.queue.spec(id).ok_or_else(|| ApiError::not_found("no such job"))?;
    let mut spec = body.map(|Json(s)| s).unwrap_or_else(|| old.clone());
    if spec.platforms().is_empty() {
        return Err(ApiError::bad("choose at least one platform"));
    }
    spec.out_dir = old.out_dir;
    spec.cursor = None;
    spec.whisper_model = None;
    spec.force = true;
    let dir = job_dir(&st.data_dir, id);
    write_json(&dir.join("spec.json"), &spec)?;
    // Old exports would be stale next to the new ones.
    let _ = tokio::fs::remove_dir_all(dir.join("out")).await;
    tokio::fs::create_dir_all(dir.join("out")).await?;
    st.queue.retry(id, Some(spec)).map(Json).ok_or_else(|| ApiError::bad("the job is still running"))
}

pub async fn delete(State(st): State<AppState>, UrlPath(id): UrlPath<u64>) -> ApiResult<Json<serde_json::Value>> {
    let job = st.queue.get(id).ok_or_else(|| ApiError::not_found("no such job"))?;
    if job.state.is_active() {
        return Err(ApiError::bad("cancel the job first"));
    }
    st.queue.remove(Some(id));
    remove_files(&st.data_dir, id).await;
    if let Ok(s) = serde_json::to_string(&serde_json::json!({ "type": "removed", "id": id })) {
        let _ = st.events.send(s);
    }
    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn remove_files(data_dir: &Path, id: u64) {
    if let Err(e) = tokio::fs::remove_dir_all(job_dir(data_dir, id)).await {
        tracing::warn!("deleting job {id}: {e}");
    }
}

/// The files a job made that may be downloaded, by name.
fn downloadable(job: &JobView) -> Vec<PathBuf> {
    let Some(r) = &job.report else { return Vec::new() };
    let mut files: Vec<PathBuf> = r.outputs.iter().flat_map(|o| o.files.iter().map(|f| f.path.clone())).collect();
    files.extend(r.captions_file.clone());
    files.extend(r.chapters_file.clone());
    files.extend(r.clip_output.iter().flat_map(|o| o.files.iter().map(|f| f.path.clone())));
    files
}

#[derive(Deserialize)]
pub struct FileQuery {
    inline: Option<u8>,
}

pub async fn file(State(st): State<AppState>, UrlPath((id, name)): UrlPath<(u64, String)>, Query(q): Query<FileQuery>, req: Request) -> ApiResult<Response> {
    let job = st.queue.get(id).ok_or_else(|| ApiError::not_found("no such job"))?;
    let path = downloadable(&job)
        .into_iter()
        .find(|p| p.file_name().is_some_and(|n| n.to_string_lossy() == name))
        .ok_or_else(|| ApiError::not_found("no such file"))?;
    // Only files inside this job's folder, whatever the report says.
    let dir = tokio::fs::canonicalize(job_dir(&st.data_dir, id)).await?;
    let real = tokio::fs::canonicalize(&path).await.map_err(|_| ApiError::not_found("the file is gone"))?;
    if !real.starts_with(&dir) {
        return Err(ApiError::not_found("no such file"));
    }
    // ServeFile handles Range requests, so videos can be scrubbed and downloads resumed.
    let mut res = ServeFile::new(&real).oneshot(req).await.map_err(ApiError::internal)?.map(Body::new);
    let ascii: String = name.chars().map(|c| if c.is_ascii_graphic() && c != '"' && c != '\\' || c == ' ' { c } else { '_' }).collect();
    let disposition = if q.inline == Some(1) { format!("inline; filename=\"{ascii}\"") } else { format!("attachment; filename=\"{ascii}\"") };
    if let Ok(v) = HeaderValue::from_str(&disposition) {
        res.headers_mut().insert(header::CONTENT_DISPOSITION, v);
    }
    if name.ends_with(".srt") || name.ends_with(".txt") {
        res.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("text/plain; charset=utf-8"));
    }
    Ok(res.into_response())
}

pub async fn events(State(st): State<AppState>) -> Sse<impl Stream<Item = Result<SseEvent, Infallible>>> {
    let stream = BroadcastStream::new(st.events.subscribe()).map(|m| {
        Ok(match m {
            Ok(json) => SseEvent::default().data(json),
            // This client fell behind: tell it to fetch the full list again.
            Err(BroadcastStreamRecvError::Lagged(_)) => SseEvent::default().data(r#"{"type":"resync"}"#),
        })
    });
    Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
}

/// Delete finished jobs older than `keep_days`.
pub async fn expire(st: &AppState, keep_days: u64) {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let cutoff = now.saturating_sub(keep_days * 86400);
    for job in st.queue.list() {
        if !job.state.is_active() && job.finished_at.unwrap_or(job.added_at) < cutoff {
            st.queue.remove(Some(job.id));
            remove_files(&st.data_dir, job.id).await;
            tracing::info!("job {} expired after {keep_days} days", job.id);
            if let Ok(s) = serde_json::to_string(&serde_json::json!({ "type": "removed", "id": job.id })) {
                let _ = st.events.send(s);
            }
        }
    }
}
