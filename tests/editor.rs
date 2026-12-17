use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    process::{Command, Stdio},
    thread,
};
use tempfile::tempdir;

#[test]
fn editor_streams_a_tool_round_trip() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
        for step in 0..5 {
            let (mut socket, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(&socket);
            let mut len = 0;
            loop {
                let mut line = String::new();
                assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
                if let Some(v) = line.to_lowercase().strip_prefix("content-length:") {
                    len = v.trim().parse().unwrap()
                }
            }
            let mut body = vec![0; len];
            reader.read_exact(&mut body).unwrap();
            let response = match step {
                0 => json!({"loaded":true,"model":"fixture","max_context":32768}).to_string(),
                1 | 3 => json!({"input_tokens":10}).to_string(),
                _ => {
                    let events = if step == 2 {
                        vec![
                            json!({"type":"content_block_start","index":0,"content_block":{"type":"tool_use","name":"read_file","id":"t1"}}),
                            json!({"type":"content_block_delta","index":0,"delta":{"partial_json":"{\"path\":"}}),
                            json!({"type":"content_block_delta","index":0,"delta":{"partial_json":"\"a.txt\"}"}}),
                        ]
                    } else {
                        let req: Value = serde_json::from_slice(&body).unwrap();
                        assert_eq!(req["messages"][2]["content"][0]["content"], "fixture data");
                        vec![
                            json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
                            json!({"type":"content_block_delta","index":0,"delta":{"text":"success"}}),
                        ]
                    };
                    events
                        .into_iter()
                        .chain([json!({"type":"message_stop"})])
                        .map(|v| format!("data: {v}\n\n"))
                        .collect()
                }
            };
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{response}",
                response.len()
            )
            .unwrap();
        }
    });
    let dir = tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "fixture data").unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_litho-editor"))
        .current_dir(dir.path())
        .env("LITHO_HOME", dir.path())
        .env("LITHO_URL", url)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut methods = vec![];
    for (id, method, params) in [
        (1, "initialize", json!({})),
        (2, "setAccess", json!({"access":"auto"})),
        (3, "prompt", json!({"prompt":"Read a.txt"})),
        (4, "shutdown", json!({})),
    ] {
        writeln!(
            stdin,
            "{}",
            json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
        )
        .unwrap();
        loop {
            let packet: Value = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
            if let Some(m) = packet["method"].as_str() {
                methods.push(m.to_owned());
                continue;
            }
            assert_eq!(packet["id"], id);
            match id {
                1 => assert_eq!(packet["result"]["model"], "fixture"),
                2 => assert_eq!(packet["error"]["code"], -32602),
                3 => {
                    assert_eq!(packet["result"]["answer"], "success");
                    assert_eq!(packet["result"]["calls"], 1)
                }
                _ => assert_eq!(packet["result"]["ok"], true),
            }
            break;
        }
    }
    for m in ["tool", "toolDelta", "text", "status"] {
        assert!(methods.iter().any(|s| s == m))
    }
    assert!(child.wait().unwrap().success());
    server.join().unwrap();
}

#[test]
fn reject_external_endpoint() {
    let result = Command::new(env!("CARGO_BIN_EXE_litho"))
        .env("LITHO_URL", "https://example.invalid")
        .env("LITHO_HOME", tempdir().unwrap().path())
        .arg("--status")
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("loopback"));
}
