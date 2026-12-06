//! One access token per server (generated on first run, kept in the data folder).
//! Browsers get it as an HttpOnly cookie after logging in; the mobile app sends it
//! as `Authorization: Bearer <token>`.

use std::path::Path;
use std::time::Duration;

use axum::Json;
use axum::extract::{Query, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Redirect, Response};
use serde::Deserialize;

use crate::AppState;

pub const COOKIE: &str = "scaler_token";

/// 128 random bits as hex.
pub fn new_token() -> anyhow::Result<String> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).map_err(|e| anyhow::anyhow!("no system randomness: {e}"))?;
    Ok(hex(&b))
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The token from `--token` / SCALER_TOKEN, else `<data>/token.txt` (created if missing).
pub fn load_or_create(data_dir: &Path, given: Option<String>) -> anyhow::Result<String> {
    if let Some(t) = given.filter(|t| !t.trim().is_empty()) {
        anyhow::ensure!(t.trim().len() >= 12, "the token must be at least 12 characters");
        return Ok(t.trim().to_owned());
    }
    let path = data_dir.join("token.txt");
    if let Ok(t) = std::fs::read_to_string(&path) {
        if t.trim().len() >= 12 {
            return Ok(t.trim().to_owned());
        }
    }
    let t = new_token()?;
    std::fs::write(&path, &t)?;
    Ok(t)
}

/// Compare without leaking how many leading characters matched.
pub fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn presented(headers: &HeaderMap) -> Option<String> {
    if let Some(v) = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        if let Some(t) = v.strip_prefix("Bearer ") {
            return Some(t.trim().to_owned());
        }
    }
    let cookies = headers.get_all(header::COOKIE);
    for c in cookies.iter().filter_map(|v| v.to_str().ok()) {
        for part in c.split(';') {
            if let Some((k, v)) = part.trim().split_once('=') {
                if k == COOKIE {
                    return Some(v.to_owned());
                }
            }
        }
    }
    None
}

/// The API and the app's page need the token. The app's scripts, styles and fonts do not
/// (the log-in screen is part of the app), and neither does logging in.
pub async fn require(State(st): State<AppState>, req: Request, next: Next) -> Response {
    let path = req.uri().path();
    let public = path == "/api/login" || (path != "/" && !path.starts_with("/api/"));
    if public {
        return next.run(req).await;
    }
    if presented(req.headers()).is_some_and(|t| same(&t, &st.token)) {
        return next.run(req).await;
    }
    if path.starts_with("/api/") {
        (StatusCode::UNAUTHORIZED, Json(serde_json::json!({ "error": "not logged in" }))).into_response()
    } else {
        Redirect::to("/login").into_response()
    }
}

fn cookie(token: &str, max_age_s: u64) -> String {
    format!("{COOKIE}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={max_age_s}")
}

#[derive(Deserialize)]
pub struct LoginQuery {
    token: Option<String>,
}

/// `/login`, or `/login?token=...` (the link the server prints) to log in at once.
pub async fn login_page(State(st): State<AppState>, Query(q): Query<LoginQuery>) -> Response {
    if let Some(t) = q.token {
        if same(t.trim(), &st.token) {
            return ([(header::SET_COOKIE, cookie(&st.token, 30 * 86400))], Redirect::to("/")).into_response();
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    crate::web::index_html()
}

#[derive(Deserialize)]
pub struct LoginBody {
    token: String,
}

pub async fn login(State(st): State<AppState>, Json(b): Json<LoginBody>) -> Response {
    if same(b.token.trim(), &st.token) {
        ([(header::SET_COOKIE, cookie(&st.token, 30 * 86400))], Json(serde_json::json!({ "ok": true }))).into_response()
    } else {
        tokio::time::sleep(Duration::from_millis(500)).await; // slow down guessing
        (StatusCode::UNAUTHORIZED, Json(serde_json::json!({ "error": "wrong access token" }))).into_response()
    }
}

pub async fn logout() -> Response {
    ([(header::SET_COOKIE, cookie("", 0))], Json(serde_json::json!({ "ok": true }))).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_comparison_and_extraction() {
        assert!(same("abc123", "abc123") && !same("abc123", "abc124") && !same("abc", "abcd"));
        let mut h = HeaderMap::new();
        h.insert(header::COOKIE, "theme=dark; scaler_token=t0ken; x=1".parse().unwrap());
        assert_eq!(presented(&h).as_deref(), Some("t0ken"));
        h.insert(header::AUTHORIZATION, "Bearer abc".parse().unwrap());
        assert_eq!(presented(&h).as_deref(), Some("abc"));
        assert_eq!(new_token().unwrap().len(), 32);
    }
}
