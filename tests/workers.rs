use lithocode::{agent::Agent, api::Basalt, tools::Workspace, workers::Workers};
use serde_json::{Value, json};
use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use tiny_http::{Header, Response, Server, StatusCode};

fn response(code: u16, body: &str, content_type: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::new(
        StatusCode(code),
        vec![Header::from_bytes("Content-Type", content_type).unwrap()],
        std::io::Cursor::new(body.as_bytes().to_vec()),
        Some(body.len()),
        None,
    )
}
fn fixture(
    stall: bool,
) -> (
    String,
    mpsc::Receiver<Value>,
    mpsc::Sender<()>,
    thread::JoinHandle<()>,
) {
    let server = Server::http("127.0.0.1:0").unwrap();
    let addr = server.server_addr().to_ip().unwrap();
    let url = format!("http://{addr}");
    let (seen_tx, seen_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let thread = thread::spawn(move || {
        let mut requests = 0;
        for mut request in server.incoming_requests() {
            let method = request.method().to_string();
            let path = request.url().to_string();
            let mut data = String::new();
            let _ = request.as_reader().read_to_string(&mut data);
            let parsed = serde_json::from_str::<Value>(&data).unwrap_or(Value::Null);
            if method == "GET" && path == "/health" {
                let _ = request.respond(response(
                    200,
                    &json!({"loaded":true,"model":"fixture","max_context":32768}).to_string(),
                    "application/json",
                ));
            } else if method == "POST" && path == "/v1/messages/count_tokens" {
                let _ =
                    request.respond(response(200, r#"{"input_tokens":10}"#, "application/json"));
            } else if method == "POST" && path == "/v1/messages" {
                let _ = seen_tx.send(parsed);
                if stall {
                    let _ = release_rx.recv_timeout(Duration::from_secs(8));
                }
                let events=[
                    json!({"type":"message_start","message":{"usage":{"input_tokens":10}}}),
                    json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
                    json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"worker answer"}}),
                    json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":3}}),
                    json!({"type":"message_stop"}),
                ].into_iter().map(|v|format!("data: {}\n\n",v)).collect::<String>();
                let _ = request.respond(response(200, &events, "text/event-stream"));
            } else {
                let _ = request.respond(response(404, "{}", "application/json"));
            }
            requests += 1;
            if requests >= 4 || (method == "POST" && path == "/v1/messages") {
                break;
            }
        }
    });
    (url, seen_rx, release_tx, thread)
}
fn parent(url: &str, access: &str) -> Agent {
    let mut api = Basalt::at(url).unwrap();
    api.model = "fixture".into();
    api.capacity = 32768;
    api.images = Some(false);
    Agent::new(
        api,
        Workspace::new(std::env::current_dir().unwrap(), access.into()).unwrap(),
        16384,
        "fast".into(),
    )
}
fn wait_result(workers: &mut Workers, agent: &Agent) -> String {
    let end = Instant::now() + Duration::from_secs(8);
    loop {
        let r = workers.command("/result 1", agent).unwrap().unwrap();
        if !r.contains("still running") {
            return r;
        }
        assert!(Instant::now() < end, "worker did not finish");
        thread::sleep(Duration::from_millis(10));
    }
}
#[test]
fn worker_no_access() {
    // Explicitly none: no tools and no parent chat history crosses into the worker.
    let (url, seen, _release, server) = fixture(false);
    let mut p = parent(&url, "none");
    p.history = vec![json!({"role":"user","content":"PARENT_SECRET_SENTINEL"})];
    let mut w = Workers::default();
    assert!(
        w.command("/spawn investigate this isolated task", &p)
            .unwrap()
            .unwrap()
            .contains("worker 1")
    );
    let req = seen.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(
        req["messages"]
            .to_string()
            .contains("investigate this isolated task")
    );
    assert!(!req.to_string().contains("PARENT_SECRET_SENTINEL"));
    assert!(req.get("tools").is_none());
    assert_eq!(wait_result(&mut w, &p), "worker answer");
    drop(w);
    server.join().unwrap();
}
#[test]
fn worker_auto_is_read_only() {
    // Even an auto-enabled parent yields only read tools to its worker.
    let (url, seen, _release, server) = fixture(false);
    let p = parent(&url, "auto");
    let mut w = Workers::default();
    w.command("/spawn inspect without editing", &p).unwrap();
    let req = seen.recv_timeout(Duration::from_secs(5)).unwrap();
    let tools = req["tools"].as_array().expect("worker read tools");
    let names = tools
        .iter()
        .map(|x| x["name"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        names,
        [
            "read_file",
            "list_files",
            "search",
            "image_gen",
            "video_gen"
        ]
    );
    assert_eq!(wait_result(&mut w, &p), "worker answer");
    drop(w);
    server.join().unwrap();
}
#[test]
fn worker_cancel() {
    // Cancel while generation is awaiting the fixture's delayed stream response.
    let (url, seen, release, server) = fixture(true);
    let p = parent(&url, "none");
    let mut w = Workers::default();
    w.command("/spawn --steps 2 --tokens 72 cancel me", &p)
        .unwrap();
    let request = seen.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(request["max_tokens"], 72);
    let jobs = w.command("/jobs", &p).unwrap().unwrap();
    assert!(jobs.contains("2 steps/72 tokens"));
    assert!(jobs.contains("generating, step 1, 0 tools"), "{jobs}");
    assert!(
        w.command("/cancel 1", &p)
            .unwrap()
            .unwrap()
            .contains("Cancellation requested")
    );
    let result = wait_result(&mut w, &p);
    let _ = release.send(());
    assert!(
        result.contains("Cancelled") || result.contains("cancelled"),
        "{result}"
    );
    drop(w);
    server.join().unwrap();
}
