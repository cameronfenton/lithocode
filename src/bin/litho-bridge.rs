use anyhow::{Context, Result, bail};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use lithocode::{
    agent::Agent,
    api::Basalt,
    attachments::{Attachment, from_path},
    tools::Workspace,
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    env,
    io::Read,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

const MAX_BODY: usize = 10 * 1024 * 1024;
const MAX_SESSIONS: usize = 16;
const SESSION_TTL: Duration = Duration::from_secs(30 * 60);

fn token_ok(expected: &[u8], supplied: &[u8]) -> bool {
    expected.len() >= 32 && expected.len() == supplied.len() && bool::from(expected.ct_eq(supplied))
}

fn bearer(request: &Request, expected: &[u8]) -> bool {
    let Some(header) = request
        .headers()
        .iter()
        .find(|h| h.field.equiv("Authorization"))
    else {
        return false;
    };
    let value = header.value.as_str();
    let Some(token) = value.strip_prefix("Bearer ") else {
        return false;
    };
    token_ok(expected, token.as_bytes())
}

fn response(status: u16, body: Value) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_string(body.to_string())
        .with_status_code(StatusCode(status))
        .with_header(Header::from_bytes("Content-Type", "application/json; charset=utf-8").unwrap())
}

fn parse_turn(body: &[u8]) -> Result<(String, Option<String>, Option<String>)> {
    let value: Value = serde_json::from_slice(body).context("Request body must be JSON")?;
    let prompt = value
        .get("prompt")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow::anyhow!("prompt must be a string"))?
        .to_owned();
    if prompt.len() > 1_000_000 {
        bail!("prompt exceeds 1 MiB");
    }
    let image = value
        .get("image")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let session = value
        .get("session")
        .and_then(Value::as_str)
        .map(str::to_owned);
    if let Some(ref id) = session
        && (id.is_empty()
            || id.len() > 64
            || !id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_'))
    {
        bail!("Invalid session id");
    }
    Ok((prompt, image, session))
}

struct Saved {
    agent: Agent,
    touched: Instant,
}

static NEXT_SESSION: AtomicU64 = AtomicU64::new(1);
fn handle_turn(
    body: &[u8],
    cwd: &std::path::Path,
    read: bool,
    sessions: &mut HashMap<String, Saved>,
) -> Result<String> {
    let (prompt, image64, session) = parse_turn(body)?;
    let mut images: Vec<Attachment> = Vec::new();
    if let Some(encoded) = image64 {
        let bytes = STANDARD
            .decode(encoded)
            .context("image must be base64 PNG data")?;
        if bytes.len() > 8 * 1024 * 1024 {
            bail!("image exceeds 8 MiB");
        }
        // Decode and rebuild through the shared bounded image loader, then keep no user file.
        let file = tempfile::Builder::new().suffix(".png").tempfile()?;
        std::fs::write(file.path(), bytes)?;
        images.push(from_path(file.path())?);
    }
    sessions.retain(|_, s| s.touched.elapsed() <= SESSION_TTL);
    let id = session
        .unwrap_or_else(|| format!("ephemeral-{}", NEXT_SESSION.fetch_add(1, Ordering::Relaxed)));
    if !sessions.contains_key(&id) {
        if sessions.len() >= MAX_SESSIONS
            && let Some(oldest) = sessions
                .iter()
                .min_by_key(|(_, s)| s.touched)
                .map(|(k, _)| k.clone())
        {
            sessions.remove(&oldest);
        }
        let mut basalt = Basalt::new()?;
        basalt.connect()?;
        let workspace =
            Workspace::new(cwd.to_path_buf(), if read { "read" } else { "none" }.into())?;
        sessions.insert(
            id.clone(),
            Saved {
                agent: Agent::new(basalt, workspace, 64 * 1024, "fast".into()),
                touched: Instant::now(),
            },
        );
    }
    let saved = sessions.get_mut(&id).unwrap();
    saved.touched = Instant::now();
    let refs: Vec<&Attachment> = images.iter().collect();
    let cancel = AtomicBool::new(false);
    let mut event = |_: &str, _: Value| {};
    let mut approve = |_: &str| false;
    let answer =
        saved
            .agent
            .turn_with((&prompt, &refs), 4096, &cancel, &mut event, &mut approve)?;
    if serde_json::to_vec(&saved.agent.history)?.len() > 24 * 1024 * 1024 {
        saved.agent.clear();
    }
    Ok(answer
        .get("answer")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned())
}

fn serve_request(
    mut request: Request,
    token: &[u8],
    cwd: &std::path::Path,
    read: bool,
    sessions: &mut HashMap<String, Saved>,
) {
    if !bearer(&request, token) {
        let _ = request.respond(response(401, json!({"error":"Unauthorized"})));
        return;
    }
    if request.method() == &Method::Get && request.url() == "/health" {
        let _ = request.respond(response(200, json!({"status":"ok"})));
        return;
    }
    if request.method() != &Method::Post || request.url() != "/turn" {
        let _ = request.respond(response(404, json!({"error":"Not found"})));
        return;
    }
    let mut body = Vec::new();
    let read_result = request
        .as_reader()
        .take((MAX_BODY + 1) as u64)
        .read_to_end(&mut body);
    if read_result.is_err() || body.len() > MAX_BODY {
        let _ = request.respond(response(
            413,
            json!({"error":"Request body too large or unreadable"}),
        ));
        return;
    }
    let result = handle_turn(&body, cwd, read, sessions);
    let (status, payload) = match result {
        Ok(answer) => (200, json!({"answer":answer})),
        Err(e) => (400, json!({"error":e.to_string()})),
    };
    let _ = request.respond(response(status, payload));
}

fn main() -> Result<()> {
    let mut read = false;
    for arg in env::args().skip(1) {
        if arg == "--read" {
            read = true;
        } else {
            bail!("Usage: litho-bridge [--read]");
        }
    }
    let token = env::var("LITHO_BRIDGE_TOKEN").context("LITHO_BRIDGE_TOKEN is required")?;
    if token.len() < 32 {
        bail!("LITHO_BRIDGE_TOKEN must be at least 32 bytes");
    }
    let server = Server::http("127.0.0.1:8787")
        .map_err(|e| anyhow::anyhow!("Could not bind local bridge: {e}"))?;
    let cwd = env::current_dir()?;
    let token = token.into_bytes();
    let mut sessions = HashMap::new();
    for request in server.incoming_requests() {
        serve_request(request, &token, &cwd, read, &mut sessions);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bearer_requires_long_exact_match() {
        let t = b"0123456789abcdef0123456789abcdef";
        assert!(token_ok(t, t));
        assert!(!token_ok(t, b"wrong"));
        assert!(!token_ok(b"short", b"short"));
    }
    #[test]
    fn request_validation_requires_prompt_and_safe_session() {
        assert!(parse_turn(br#"{"prompt":"hello","session":"abc-1"}"#).is_ok());
        assert!(parse_turn(br#"{"prompt":"hello","session":"../oops"}"#).is_err());
        assert!(parse_turn(br#"{"prompt":4}"#).is_err());
    }
}
