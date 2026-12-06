//! Route tests against the real router (in memory, no network, no GPU work: the
//! uploaded "recording" is junk, so its job fails at the probe step).

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use tower::ServiceExt;

use super::*;

const TOKEN: &str = "test-token-123456";

fn state() -> (AppState, PathBuf) {
    let dir = std::env::temp_dir().join(format!("scaler-server-test-{}-{}", std::process::id(), auth::new_token().unwrap()));
    std::fs::create_dir_all(dir.join("uploads")).unwrap();
    std::fs::create_dir_all(dir.join("jobs")).unwrap();
    let (events, _) = tokio::sync::broadcast::channel(64);
    let queue = Queue::start(jobs::sink(dir.clone(), events.clone(), Arc::new(AtomicBool::new(false))), Vec::new());
    let st = Arc::new(Inner {
        data_dir: dir.clone(),
        token: TOKEN.into(),
        max_upload: 1_000_000,
        queue,
        events,
        uploads: Mutex::new(HashMap::new()),
        checks: OnceCell::new(),
    });
    (st, dir)
}

async fn call(st: &AppState, method: &str, uri: &str, auth: bool, body: Body) -> (StatusCode, axum::http::HeaderMap, serde_json::Value) {
    let mut req = Request::builder().method(method).uri(uri);
    if auth {
        req = req.header(header::AUTHORIZATION, format!("Bearer {TOKEN}"));
    }
    req = req.header(header::CONTENT_TYPE, "application/json");
    let res = router(st.clone()).oneshot(req.body(body).unwrap()).await.unwrap();
    let (status, headers) = (res.status(), res.headers().clone());
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (status, headers, serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null))
}

fn json(v: serde_json::Value) -> Body {
    Body::from(v.to_string())
}

#[tokio::test]
async fn everything_but_login_needs_the_token() {
    let (st, dir) = state();
    assert_eq!(call(&st, "GET", "/api/jobs", false, Body::empty()).await.0, StatusCode::UNAUTHORIZED);
    let (s, h, _) = call(&st, "GET", "/", false, Body::empty()).await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    assert_eq!(h[header::LOCATION], "/login");
    assert_eq!(call(&st, "GET", "/login", false, Body::empty()).await.0, StatusCode::OK);
    assert_eq!(call(&st, "GET", "/api/jobs", true, Body::empty()).await.0, StatusCode::OK);

    assert_eq!(call(&st, "POST", "/api/login", false, json(serde_json::json!({ "token": "nope" }))).await.0, StatusCode::UNAUTHORIZED);
    let (s, h, _) = call(&st, "POST", "/api/login", false, json(serde_json::json!({ "token": TOKEN }))).await;
    assert_eq!(s, StatusCode::OK);
    let cookie = h[header::SET_COOKIE].to_str().unwrap();
    assert!(cookie.contains("HttpOnly") && cookie.contains("SameSite=Strict"));
    // The cookie works like the bearer token.
    let req = Request::get("/api/jobs").header(header::COOKIE, format!("{}={TOKEN}", auth::COOKIE)).body(Body::empty()).unwrap();
    assert_eq!(router(st.clone()).oneshot(req).await.unwrap().status(), StatusCode::OK);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn resumable_upload_becomes_a_job() {
    let (st, dir) = state();
    let (s, _, b) = call(&st, "POST", "/api/uploads", true, json(serde_json::json!({ "name": "notes.txt", "size": 20 }))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{b}");
    let (s, _, _) = call(&st, "POST", "/api/uploads", true, json(serde_json::json!({ "name": "big.mkv", "size": 5_000_000 }))).await;
    assert_eq!(s, StatusCode::PAYLOAD_TOO_LARGE);

    let (s, _, b) = call(&st, "POST", "/api/uploads", true, json(serde_json::json!({ "name": "../My Lesson.mkv", "size": 20 }))).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let id = b["id"].as_str().unwrap().to_owned();
    assert_eq!(b["name"], "My Lesson.mkv");

    // Wrong offset: told where we are.
    let (s, _, b) = call(&st, "PUT", &format!("/api/uploads/{id}?offset=5"), true, Body::from(vec![1u8; 5])).await;
    assert_eq!((s, b["received"].as_u64()), (StatusCode::CONFLICT, Some(0)));
    let (s, _, b) = call(&st, "PUT", &format!("/api/uploads/{id}?offset=0"), true, Body::from(vec![7u8; 12])).await;
    assert_eq!((s, b["received"].as_u64()), (StatusCode::OK, Some(12)));
    let (_, _, b) = call(&st, "GET", &format!("/api/uploads/{id}"), true, Body::empty()).await;
    assert_eq!(b["received"].as_u64(), Some(12));
    // Finishing early is refused.
    let (s, _, _) = call(&st, "POST", &format!("/api/uploads/{id}/finish"), true, json(serde_json::json!({ "spec": { "presets": ["discord"] } }))).await;
    assert_eq!(s, StatusCode::CONFLICT);
    // More than declared is refused, and the file stays at the last good size.
    let (s, _, _) = call(&st, "PUT", &format!("/api/uploads/{id}?offset=12"), true, Body::from(vec![7u8; 30])).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (_, _, b) = call(&st, "GET", &format!("/api/uploads/{id}"), true, Body::empty()).await;
    assert_eq!(b["received"].as_u64(), Some(12));
    assert_eq!(std::fs::metadata(dir.join("uploads").join(format!("{id}.part"))).unwrap().len(), 12);
    let (s, _, _) = call(&st, "PUT", &format!("/api/uploads/{id}?offset=12"), true, Body::from(vec![7u8; 8])).await;
    assert_eq!(s, StatusCode::OK);

    // No platform: refused. With one: a job.
    let (s, _, _) = call(&st, "POST", &format!("/api/uploads/{id}/finish"), true, json(serde_json::json!({ "spec": { "presets": [] } }))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _, job) = call(&st, "POST", &format!("/api/uploads/{id}/finish"), true, json(serde_json::json!({ "spec": { "presets": ["discord"], "out_dir": "C:/Windows" } }))).await;
    assert_eq!(s, StatusCode::OK, "{job}");
    let jid = job["id"].as_u64().unwrap();
    let jdir = dir.join("jobs").join(jid.to_string());
    assert!(jdir.join("My Lesson.mkv").is_file());
    // The client cannot choose where files are written.
    let spec: scaler_core::JobSpec = serde_json::from_slice(&std::fs::read(jdir.join("spec.json")).unwrap()).unwrap();
    assert_eq!(spec.out_dir.as_deref(), Some(jdir.join("out").as_path()));
    assert!(!dir.join("uploads").join(format!("{id}.part")).exists());
    // The upload is gone once used.
    assert_eq!(call(&st, "GET", &format!("/api/uploads/{id}"), true, Body::empty()).await.0, StatusCode::NOT_FOUND);

    // The junk "recording" fails quickly; its state is saved to job.json.
    let mut state = String::new();
    for _ in 0..100 {
        let (_, _, j) = call(&st, "GET", &format!("/api/jobs/{jid}"), true, Body::empty()).await;
        state = j["state"].as_str().unwrap_or("").to_owned();
        if state == "failed" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert_eq!(state, "failed");
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(jdir.join("job.json")).unwrap()).unwrap();
    assert_eq!(saved["state"], "failed");
    assert_eq!(jobs::restore(&dir).len(), 1);

    // Only files the job made can be downloaded.
    for bad in ["..%2F..%2Ftoken.txt", "spec.json", "My%20Lesson.mkv"] {
        assert_eq!(call(&st, "GET", &format!("/api/jobs/{jid}/files/{bad}"), true, Body::empty()).await.0, StatusCode::NOT_FOUND, "{bad}");
    }
    // Delete removes the folder.
    assert_eq!(call(&st, "DELETE", &format!("/api/jobs/{jid}"), true, Body::empty()).await.0, StatusCode::OK);
    assert!(!jdir.exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn the_app_loads_without_a_token_but_the_api_does_not() {
    let (st, dir) = state();
    // The log-in screen is part of the app, so its files are public...
    let res = router(st.clone()).oneshot(Request::get("/logo.png").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers()[header::CONTENT_TYPE], "image/png");
    let (s, _, _) = call(&st, "GET", "/login", false, Body::empty()).await;
    assert_eq!(s, StatusCode::OK);
    // ...the data is not.
    assert_eq!(call(&st, "GET", "/api/status", false, Body::empty()).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(call(&st, "GET", "/api/events", false, Body::empty()).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(call(&st, "GET", "/no-such-file.js", false, Body::empty()).await.0, StatusCode::NOT_FOUND);
    let _ = std::fs::remove_dir_all(dir);
}
