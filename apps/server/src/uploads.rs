//! Resumable uploads of big recordings (phones on flaky Wi-Fi included):
//!
//!   POST   /api/uploads               {name, size}        -> {id, received, chunk_size}
//!   PUT    /api/uploads/{id}?offset=N  <bytes>              -> {received}   (409 + {received} if N is not where we are)
//!   GET    /api/uploads/{id}                                -> {received, size}
//!   POST   /api/uploads/{id}/finish   {spec, cursor_log?}  -> the queued job
//!   DELETE /api/uploads/{id}
//!
//! A client that loses the connection asks where the upload stands and continues.
//! State lives on disk (`uploads/<id>.part` + `.json`), so uploads survive a restart.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::Json;
use axum::body::Body;
use axum::extract::{Path as UrlPath, Query, State};
use axum::http::StatusCode;
use futures_util::StreamExt;
use scaler_core::JobSpec;
use scaler_core::queue::JobView;
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;

use crate::{ApiError, ApiResult, AppState, jobs};

/// Clients send chunks of this size (the last one shorter).
pub const CHUNK: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Meta {
    /// Sanitized file name.
    pub name: String,
    pub size: u64,
    pub created: u64,
}

pub struct Upload {
    pub meta: Meta,
    pub received: u64,
}

#[derive(Serialize)]
pub struct Status {
    id: String,
    name: String,
    size: u64,
    received: u64,
    chunk_size: u64,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn part_path(st: &AppState, id: &str) -> PathBuf {
    st.data_dir.join("uploads").join(format!("{id}.part"))
}

fn meta_path(st: &AppState, id: &str) -> PathBuf {
    st.data_dir.join("uploads").join(format!("{id}.json"))
}

/// Upload ids are ours (hex); anything else in a URL is refused before touching the disk.
fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

/// A safe file name for the recording: no folders, no odd characters, a video extension.
pub fn sanitize(name: &str) -> Option<String> {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let mut s: String = base
        .chars()
        .map(|c| if c.is_alphanumeric() || " -_.()[]".contains(c) { c } else { '_' })
        .collect();
    s = s.trim().trim_matches('.').trim().to_owned();
    let path = Path::new(&s);
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if !scaler_core::job::VIDEO_EXTS.contains(&ext.as_str()) {
        return None;
    }
    let mut stem: String = path.file_stem()?.to_str()?.chars().take(100).collect();
    if stem.trim().is_empty() {
        stem = "recording".into();
    }
    // Names Windows reserves for devices.
    let upper = stem.to_ascii_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&upper.as_str())
        || ((upper.starts_with("COM") || upper.starts_with("LPT")) && upper.len() == 4 && upper.as_bytes()[3].is_ascii_digit());
    if reserved {
        stem.insert(0, '_');
    }
    Some(format!("{stem}.{ext}"))
}

/// Uploads left from before a restart.
pub fn restore(dir: &Path) -> Vec<(String, Upload)> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    rd.filter_map(|e| e.ok())
        .filter_map(|e| {
            let p = e.path();
            let id = p.file_stem()?.to_str()?.to_owned();
            if p.extension()? != "json" || !valid_id(&id) {
                return None;
            }
            let meta: Meta = serde_json::from_slice(&std::fs::read(&p).ok()?).ok()?;
            let received = std::fs::metadata(p.with_extension("part")).map(|m| m.len()).unwrap_or(0);
            Some((id, Upload { meta, received }))
        })
        .collect()
}

fn get(st: &AppState, id: &str) -> ApiResult<Arc<tokio::sync::Mutex<Upload>>> {
    if !valid_id(id) {
        return Err(ApiError::not_found("no such upload"));
    }
    st.uploads.lock().unwrap_or_else(|e| e.into_inner()).get(id).cloned().ok_or_else(|| ApiError::not_found("no such upload (it may have expired)"))
}

#[derive(Deserialize)]
pub struct CreateBody {
    name: String,
    size: u64,
}

pub async fn create(State(st): State<AppState>, Json(b): Json<CreateBody>) -> ApiResult<Json<Status>> {
    let name = sanitize(&b.name).ok_or_else(|| ApiError::bad(format!("{} is not a recording (mkv, mp4, mov, flv, ts)", b.name)))?;
    if b.size == 0 {
        return Err(ApiError::bad("the file is empty"));
    }
    if b.size > st.max_upload {
        return Err(ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, format!("the file is larger than this server accepts ({} GB)", st.max_upload / 1_000_000_000)));
    }
    let id = crate::auth::new_token().map_err(ApiError::internal)?;
    let meta = Meta { name: name.clone(), size: b.size, created: now() };
    tokio::fs::write(meta_path(&st, &id), serde_json::to_vec(&meta).map_err(ApiError::internal)?).await?;
    tokio::fs::File::create(part_path(&st, &id)).await?;
    st.uploads.lock().unwrap_or_else(|e| e.into_inner()).insert(id.clone(), Arc::new(tokio::sync::Mutex::new(Upload { meta, received: 0 })));
    tracing::info!("upload {id}: {name} ({} MB)", b.size / 1_000_000);
    Ok(Json(Status { id, name, size: b.size, received: 0, chunk_size: CHUNK }))
}

pub async fn status(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> ApiResult<Json<Status>> {
    let up = get(&st, &id)?;
    let up = up.lock().await;
    Ok(Json(Status { id, name: up.meta.name.clone(), size: up.meta.size, received: up.received, chunk_size: CHUNK }))
}

#[derive(Deserialize)]
pub struct ChunkQuery {
    offset: u64,
}

pub async fn put_chunk(State(st): State<AppState>, UrlPath(id): UrlPath<String>, Query(q): Query<ChunkQuery>, body: Body) -> ApiResult<Json<serde_json::Value>> {
    let up = get(&st, &id)?;
    let mut up = up.lock().await; // one writer per upload
    if q.offset != up.received {
        return Err(ApiError::new(StatusCode::CONFLICT, "offset mismatch").with("received", up.received));
    }
    let path = part_path(&st, &id);
    let mut file = tokio::fs::OpenOptions::new().append(true).open(&path).await?;
    let mut stream = body.into_data_stream();
    let mut result: ApiResult<()> = Ok(());
    while let Some(piece) = stream.next().await {
        let piece = match piece {
            Ok(p) => p,
            Err(e) => {
                result = Err(ApiError::bad(format!("upload interrupted: {e}")));
                break;
            }
        };
        if up.received + piece.len() as u64 > up.meta.size {
            result = Err(ApiError::bad("more data than the declared file size"));
            break;
        }
        if let Err(e) = file.write_all(&piece).await {
            result = Err(e.into());
            break;
        }
        up.received += piece.len() as u64;
    }
    let flushed = file.flush().await;
    if result.is_err() || flushed.is_err() {
        // Keep the file consistent with `received` so the client can resume exactly.
        drop(file);
        if let Ok(f) = tokio::fs::OpenOptions::new().write(true).open(&path).await {
            let _ = f.set_len(up.received).await;
        }
        result?;
        flushed?;
    }
    Ok(Json(serde_json::json!({ "received": up.received, "size": up.meta.size })))
}

#[derive(Deserialize)]
pub struct FinishBody {
    #[serde(default)]
    spec: JobSpec,
    /// The `<name>.cursor.json` from the tracker, for auto-zoom.
    cursor_log: Option<serde_json::Value>,
}

pub async fn finish(State(st): State<AppState>, UrlPath(id): UrlPath<String>, Json(b): Json<FinishBody>) -> ApiResult<Json<JobView>> {
    let up = get(&st, &id)?;
    let up = up.lock().await;
    if up.received != up.meta.size {
        return Err(ApiError::new(StatusCode::CONFLICT, format!("upload incomplete: {} of {} bytes", up.received, up.meta.size)).with("received", up.received));
    }
    if b.spec.platforms().is_empty() {
        return Err(ApiError::bad("choose at least one platform"));
    }
    let cursor = match b.cursor_log {
        Some(v) => Some(serde_json::from_value::<scaler_core::CursorLog>(v).map_err(|e| ApiError::bad(format!("that cursor log is not valid: {e}")))?),
        None => None,
    };
    let job = jobs::create_from_upload(&st, &part_path(&st, &id), &up.meta.name, b.spec, cursor).await?;
    let _ = tokio::fs::remove_file(meta_path(&st, &id)).await;
    drop(up);
    st.uploads.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
    Ok(Json(job))
}

pub async fn delete(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> ApiResult<Json<serde_json::Value>> {
    let up = get(&st, &id)?;
    let _guard = up.lock().await;
    st.uploads.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
    let _ = tokio::fs::remove_file(part_path(&st, &id)).await;
    let _ = tokio::fs::remove_file(meta_path(&st, &id)).await;
    Ok(Json(serde_json::json!({ "ok": true })))
}

/// Forget uploads nobody finished within `max_age_s`.
pub fn expire(st: &AppState, max_age_s: u64) {
    let cutoff = now().saturating_sub(max_age_s);
    let stale: Vec<String> = {
        let map = st.uploads.lock().unwrap_or_else(|e| e.into_inner());
        map.iter().filter(|(_, u)| u.try_lock().is_ok_and(|u| u.meta.created < cutoff)).map(|(id, _)| id.clone()).collect()
    };
    for id in stale {
        st.uploads.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
        let _ = std::fs::remove_file(part_path(st, &id));
        let _ = std::fs::remove_file(meta_path(st, &id));
        tracing::info!("upload {id} expired");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_sanitized() {
        assert_eq!(sanitize("2026-12-06 10-00-00.mkv").as_deref(), Some("2026-12-06 10-00-00.mkv"));
        assert_eq!(sanitize(r"C:\Users\me\Videos\lesson.MP4").as_deref(), Some("lesson.mp4"));
        assert_eq!(sanitize("../../etc/passwd.mkv").as_deref(), Some("passwd.mkv"));
        assert_eq!(sanitize("a<b>:c|d?.mov").as_deref(), Some("a_b__c_d_.mov"));
        assert_eq!(sanitize("CON.mkv").as_deref(), Some("_CON.mkv"));
        assert_eq!(sanitize("com1.mp4").as_deref(), Some("_com1.mp4"));
        assert_eq!(sanitize(".mkv").as_deref(), None); // no extension after trimming dots... treated as no name
        assert!(sanitize("notes.txt").is_none() && sanitize("video").is_none());
        assert!(valid_id("0123456789abcdef0123456789abcdef") && !valid_id("../x") && !valid_id("abc"));
    }
}
