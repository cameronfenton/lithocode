use serde_json::Value;
use std::{net::TcpListener, process::Command, thread};

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_litho")
}

#[test]
fn failed_connect_is_jsonl_error() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    drop(listener);
    let out = Command::new(binary())
        .args(["--jsonl", "-p", "hello"])
        .env("LITHO_URL", format!("http://{addr}"))
        .output()
        .unwrap();
    assert!(!out.status.success());
    let line: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(line["type"], "error");
    assert!(line["error"].as_str().unwrap().contains("Cannot reach"));
    assert!(out.stderr.is_empty());
}

#[test]
fn invalid_mode_is_json_error() {
    let out = Command::new(binary())
        .args(["--json", "--mode", "strange", "-p", "hello"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let value: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(value["error"].as_str().unwrap().contains("invalid value"));
}

#[test]
fn writes_only_final_answer_atomically() {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let addr = server.server_addr().to_ip().unwrap();
    let thread = thread::spawn(move || {
        for _ in 0..3 {
            let req = server.recv().unwrap();
            let (status, body) = match req.url() {
                "/health" => (200, r#"{"loaded":true,"model":"stub","max_context":32768}"#),
                "/v1/messages/count_tokens" => (200, r#"{"input_tokens":20}"#),
                "/v1/messages" => (
                    200,
                    "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":20}}}\n\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"text\":\"FINAL ONLY\"}}\n\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":2}}\n\ndata: {\"type\":\"message_stop\"}\n\n",
                ),
                _ => (404, "{}"),
            };
            let response = tiny_http::Response::from_string(body).with_status_code(status);
            req.respond(response).unwrap();
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("answer.md");
    let out = Command::new(binary())
        .args([
            "--json",
            "-p",
            "hello",
            "--tools",
            "none",
            "--output-last-message",
        ])
        .arg(&path)
        .env("LITHO_URL", format!("http://{addr}"))
        .env("LITHO_HOME", dir.path().join("home"))
        .output()
        .unwrap();
    thread.join().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert_eq!(std::fs::read_to_string(path).unwrap(), "FINAL ONLY");
    let result: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(result["answer"], "FINAL ONLY");
}
