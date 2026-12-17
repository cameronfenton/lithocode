use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{Shutdown, TcpListener, TcpStream},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};
use tempfile::tempdir;

struct ChildGuard(Child);
impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[derive(Clone, Copy)]
enum StallAt {
    Health,
    Count,
    Stream,
}

fn request(stream: &mut TcpStream) -> std::io::Result<(String, Vec<u8>)> {
    stream.set_read_timeout(Some(Duration::from_secs(3)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut first = String::new();
    reader.read_line(&mut first)?;
    if first.is_empty() {
        return Ok((String::new(), vec![]));
    }
    let mut length = 0usize;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        if line == "\r\n" || line == "\n" {
            break;
        }
        if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = v.trim().parse().unwrap_or(0)
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    Ok((first, body))
}
fn json_response(stream: &mut TcpStream, value: Value) {
    let body = value.to_string();
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
        body.len(),
        body
    );
    let _ = stream.flush();
}

/// Test both the context-count request and the streamed generation request while
/// the editor has an active turn. The mock stalls for longer than the cancel
/// deadline, then closes as a bounded cleanup fallback.
fn cancel_during(stall_at: StallAt) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (seen_tx, seen_rx) = mpsc::channel::<String>();
    let server = thread::spawn(move || serve(listener, stall_at, seen_tx));
    let temp = tempdir().unwrap();
    let mut child = ChildGuard(
        Command::new(env!("CARGO_BIN_EXE_litho-editor"))
            .current_dir(temp.path())
            .env("LITHO_HOME", temp.path())
            .env("LITHO_URL", url)
            .arg("--tools")
            .arg("none")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let input = child.0.stdin.take().unwrap();
    let output = child.0.stdout.take().unwrap();
    let (line_tx, line_rx) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(output).lines() {
            match line {
                Ok(s) => {
                    if line_tx.send(s).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });
    let mut input = input;
    send(&mut input, 1, "initialize", json!({}));
    assert_eq!(packet(&line_rx, Duration::from_secs(5))["id"], 1);
    send(&mut input, 2, "prompt", json!({"prompt":"Say hello"}));
    let expected = match stall_at {
        StallAt::Health => "/health",
        StallAt::Count => "/v1/messages/count_tokens",
        StallAt::Stream => "/v1/messages",
    };
    let first = seen_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    if matches!(stall_at, StallAt::Stream) {
        assert_eq!(first, "/v1/messages/count_tokens");
        assert_eq!(
            seen_rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            expected,
            "server did not reach stall point"
        );
    } else {
        assert_eq!(first, expected, "server did not reach stall point");
    }
    let start = Instant::now();
    send(&mut input, 3, "cancel", json!({}));
    let mut cancel_ack = false;
    let mut prompt_error = false;
    while start.elapsed() < Duration::from_secs(2) {
        let left = Duration::from_secs(2).saturating_sub(start.elapsed());
        let line = line_rx
            .recv_timeout(left)
            .unwrap_or_else(|e| panic!("cancel did not finish promptly: {e}"));
        let v: Value = serde_json::from_str(&line).unwrap();
        if v["id"] == 3 {
            assert_eq!(v["result"]["cancelled"], true);
            cancel_ack = true;
        }
        if v["id"] == 2 {
            assert!(
                v["error"].is_object(),
                "cancelled prompt should return an RPC error: {v}"
            );
            prompt_error = true;
        }
        if cancel_ack && prompt_error {
            break;
        }
    }
    assert!(
        cancel_ack && prompt_error,
        "missing cancel or prompt response"
    );
    assert!(start.elapsed() < Duration::from_secs(2));
    send(&mut input, 4, "status", json!({}));
    let status = packet(&line_rx, Duration::from_secs(2));
    assert_eq!(status["id"], 4);
    assert_eq!(status["result"]["busy"], false);
    send(&mut input, 5, "clear", json!({}));
    let clear = packet(&line_rx, Duration::from_secs(2));
    assert_eq!(clear["id"], 5);
    assert_eq!(clear["result"]["cleared"], true);
    send(&mut input, 6, "shutdown", json!({}));
    let shut = packet(&line_rx, Duration::from_secs(2));
    assert_eq!(shut["id"], 6);
    assert_eq!(shut["result"]["ok"], true);
    drop(input);
    let _ = child.0.wait();
    server.join().unwrap();
}
fn send(w: &mut impl Write, id: u64, method: &str, params: Value) {
    writeln!(
        w,
        "{}",
        json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
    )
    .unwrap();
    w.flush().unwrap();
}
fn packet(rx: &Receiver<String>, timeout: Duration) -> Value {
    serde_json::from_str(
        &rx.recv_timeout(timeout)
            .expect("timed out waiting for editor response"),
    )
    .unwrap()
}

fn serve(listener: TcpListener, stall: StallAt, seen: Sender<String>) {
    let deadline = Instant::now() + Duration::from_secs(12);
    let mut step = 0;
    while Instant::now() < deadline && step < 4 {
        let mut socket = match listener.accept() {
            Ok((s, _)) => s,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(10));
                continue;
            }
            Err(_) => break,
        };
        let (line, _) = match request(&mut socket) {
            Ok(v) => v,
            Err(_) => break,
        };
        if line.starts_with("GET /health ") {
            if matches!(stall, StallAt::Health) {
                let _ = seen.send("/health".into());
                thread::sleep(Duration::from_secs(4));
                json_response(
                    &mut socket,
                    json!({"loaded":true,"model":"fixture","max_context":32768}),
                );
                break;
            }
            json_response(
                &mut socket,
                json!({"loaded":true,"model":"fixture","max_context":32768}),
            );
            step += 1;
            continue;
        }
        if line.starts_with("POST /v1/messages/count_tokens ") {
            let _ = seen.send("/v1/messages/count_tokens".into());
            step += 1;
            if matches!(stall, StallAt::Count) {
                thread::sleep(Duration::from_secs(4));
                json_response(&mut socket, json!({"input_tokens":10}));
                break;
            }
            json_response(&mut socket, json!({"input_tokens":10}));
            continue;
        }
        if line.starts_with("POST /v1/messages ") {
            let _ = seen.send("/v1/messages".into());
            if matches!(stall, StallAt::Stream) {
                let first = "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n";
                let chunk = format!("{:X}\r\n{}\r\n", first.len(), first);
                let _ = write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n{chunk}"
                );
                let _ = socket.flush();
                thread::sleep(Duration::from_secs(4));
                let _ = write!(socket, "0\r\n\r\n");
                let _ = socket.shutdown(Shutdown::Both);
                break;
            }
            break;
        }
        break;
    }
}

#[test]
fn cancel_interrupts_stalled_context_count() {
    cancel_during(StallAt::Count)
}
#[test]
fn cancel_interrupts_stalled_startup_health() {
    cancel_during(StallAt::Health)
}
#[test]
fn cancel_interrupts_stalled_sse_stream() {
    cancel_during(StallAt::Stream)
}
