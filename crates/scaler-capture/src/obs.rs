//! Minimal obs-websocket v5 client: authenticate, then report recording start/stop/pause.
//! Enable it in OBS under Tools -> WebSocket Server Settings.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tungstenite::Message;

pub const DEFAULT_URL: &str = "ws://127.0.0.1:4455";
const EVENTS_OUTPUTS: u32 = 1 << 6;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ObsEvent {
    Connected { obs_version: String, recording: bool },
    Started,
    Stopped { path: Option<String> },
    Paused,
    Resumed,
    /// Connection lost or refused; the client retries every few seconds.
    Disconnected(String),
}

/// Connect in a background thread (reconnecting as needed) and stream events.
/// The thread ends within about half a second of `stop` being set or the receiver dropped.
pub fn spawn(url: String, password: Option<String>, stop: Arc<AtomicBool>) -> mpsc::Receiver<ObsEvent> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut last_err = String::new();
        while !stop.load(Ordering::Relaxed) {
            let err = match session(&url, password.as_deref(), &tx, &stop) {
                Ok(()) => return, // stopped, or receiver dropped
                Err(e) => e,
            };
            if err != last_err && tx.send(ObsEvent::Disconnected(err.clone())).is_err() {
                return;
            }
            last_err = err;
            for _ in 0..30 {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                thread::sleep(Duration::from_millis(100));
            }
        }
    });
    rx
}

fn session(url: &str, password: Option<&str>, tx: &mpsc::Sender<ObsEvent>, stop: &AtomicBool) -> Result<(), String> {
    let (mut ws, _) = tungstenite::connect(url).map_err(|e| format!("cannot reach OBS at {url} ({e}). Is OBS open with the WebSocket server enabled?"))?;
    let mut recv = || -> Result<Value, String> {
        loop {
            let msg = ws_read(&mut ws)?;
            if let Some(v) = msg {
                return Ok(v);
            }
        }
    };

    let hello = recv()?;
    if hello["op"] != 0 {
        return Err("unexpected first message from OBS".into());
    }
    let obs_version = hello["d"]["obsStudioVersion"].as_str().or(hello["d"]["obsWebSocketVersion"].as_str()).unwrap_or("?").to_owned();
    let mut identify = json!({ "op": 1, "d": { "rpcVersion": 1, "eventSubscriptions": EVENTS_OUTPUTS } });
    if let Some(auth) = hello["d"].get("authentication") {
        let pw = password.filter(|p| !p.is_empty()).ok_or("OBS requires a password: copy it from OBS (Tools -> WebSocket Server Settings -> Show Connect Info)")?;
        let (salt, challenge) = (auth["salt"].as_str().unwrap_or(""), auth["challenge"].as_str().unwrap_or(""));
        identify["d"]["authentication"] = json!(auth_string(pw, salt, challenge));
    }
    ws_send(&mut ws, &identify)?;
    let ident = loop {
        let v = ws_read(&mut ws)?;
        if let Some(v) = v {
            break v;
        }
    };
    if ident["op"] != 2 {
        return Err("OBS rejected the connection (wrong password?)".into());
    }

    ws_send(&mut ws, &json!({ "op": 6, "d": { "requestType": "GetRecordStatus", "requestId": "status" } }))?;
    // Wake up regularly so a stop request is noticed while OBS is quiet.
    if let tungstenite::stream::MaybeTlsStream::Plain(s) = ws.get_ref() {
        s.set_read_timeout(Some(Duration::from_millis(500))).map_err(|e| e.to_string())?;
    }
    loop {
        if stop.load(Ordering::Relaxed) {
            let _ = ws.close(None);
            return Ok(());
        }
        let v = match ws.read() {
            Ok(Message::Text(t)) => serde_json::from_str::<Value>(t.as_str()).map_err(|e| format!("bad message from OBS: {e}"))?,
            Ok(Message::Close(_)) => return Err("OBS closed the connection".into()),
            Ok(_) => continue,
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => continue,
            Err(e) => return Err(format!("OBS connection lost: {e}")),
        };
        let ev = match v["op"].as_u64() {
            Some(7) if v["d"]["requestId"] == "status" => {
                Some(ObsEvent::Connected { obs_version: obs_version.clone(), recording: v["d"]["responseData"]["outputActive"].as_bool().unwrap_or(false) })
            }
            Some(5) => parse_event(&v["d"]),
            _ => None,
        };
        if let Some(ev) = ev {
            if tx.send(ev).is_err() {
                return Ok(());
            }
        }
    }
}

type Ws = tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<std::net::TcpStream>>;

fn ws_read(ws: &mut Ws) -> Result<Option<Value>, String> {
    match ws.read().map_err(|e| format!("OBS connection lost: {e}"))? {
        Message::Text(t) => serde_json::from_str(t.as_str()).map(Some).map_err(|e| format!("bad message from OBS: {e}")),
        Message::Close(_) => Err("OBS closed the connection".into()),
        _ => Ok(None),
    }
}

fn ws_send(ws: &mut Ws, v: &Value) -> Result<(), String> {
    ws.send(Message::text(v.to_string())).map_err(|e| format!("OBS connection lost: {e}"))
}

/// obs-websocket v5 auth: base64(sha256(base64(sha256(password + salt)) + challenge)).
pub fn auth_string(password: &str, salt: &str, challenge: &str) -> String {
    let secret = B64.encode(Sha256::digest(format!("{password}{salt}").as_bytes()));
    B64.encode(Sha256::digest(format!("{secret}{challenge}").as_bytes()))
}

/// `d` of an op-5 event message.
pub fn parse_event(d: &Value) -> Option<ObsEvent> {
    if d["eventType"] != "RecordStateChanged" {
        return None;
    }
    let data = &d["eventData"];
    match data["outputState"].as_str()? {
        "OBS_WEBSOCKET_OUTPUT_STARTED" => Some(ObsEvent::Started),
        "OBS_WEBSOCKET_OUTPUT_STOPPED" => Some(ObsEvent::Stopped { path: data["outputPath"].as_str().map(str::to_owned) }),
        "OBS_WEBSOCKET_OUTPUT_PAUSED" => Some(ObsEvent::Paused),
        "OBS_WEBSOCKET_OUTPUT_RESUMED" => Some(ObsEvent::Resumed),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_matches_reference_construction() {
        // Recompute by hand to pin the order: secret = b64(sha256(pw+salt)); auth = b64(sha256(secret+challenge)).
        let secret = B64.encode(Sha256::digest(b"supersecretsalt"));
        let expected = B64.encode(Sha256::digest(format!("{secret}challenge").as_bytes()));
        assert_eq!(auth_string("supersecret", "salt", "challenge"), expected);
        assert_eq!(expected.len(), 44);
    }

    #[test]
    fn parses_record_events() {
        let stopped = json!({"eventType": "RecordStateChanged", "eventData": {
            "outputActive": false, "outputState": "OBS_WEBSOCKET_OUTPUT_STOPPED", "outputPath": "C:/Videos/2026-12-06 10-00-00.mkv"}});
        assert_eq!(parse_event(&stopped), Some(ObsEvent::Stopped { path: Some("C:/Videos/2026-12-06 10-00-00.mkv".into()) }));
        let started = json!({"eventType": "RecordStateChanged", "eventData": {"outputActive": true, "outputState": "OBS_WEBSOCKET_OUTPUT_STARTED", "outputPath": null}});
        assert_eq!(parse_event(&started), Some(ObsEvent::Started));
        assert_eq!(parse_event(&json!({"eventType": "StreamStateChanged"})), None);
    }
}
