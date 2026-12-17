use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    thread,
};

fn run_fixture(case: &str, url: &str) {
    use lithocode::{agent::Agent, api::Basalt, summary::summarize, tools::Workspace};
    use std::sync::atomic::AtomicBool;

    let mut api = Basalt::at(url).unwrap();
    api.connect().unwrap();
    let workspace = Workspace::new(std::env::current_dir().unwrap(), "none".into()).unwrap();
    let mut agent = Agent::new(api, workspace, 32 * 1024, "fast".into());
    agent.history = vec![
        json!({"role":"user","content":[{"type":"image","source":{"type":"base64","media_type":"image/png","data":"PRIVATE_IMAGE_BASE64"}},{"type":"text","text":"old request"}]}),
        json!({"role":"assistant","content":[{"type":"tool_use","id":"tool-1","name":"read_file","input":{"path":"src/lib.rs"}}]}),
        json!({"role":"user","content":[{"type":"tool_result","tool_use_id":"tool-1","content":"tool result survives in summary input"}]}),
        json!({"role":"assistant","content":[{"type":"text","text":"old answer"}]}),
        json!({"role":"user","content":"retained prompt"}),
        json!({"role":"assistant","content":[{"type":"text","text":"retained answer"}]}),
    ];
    let retained = agent.history[4..].to_vec();
    if case.starts_with("auto") {
        agent
            .turn(
                "latest",
                1024,
                &AtomicBool::new(false),
                &mut |_, _| {},
                &mut |_| false,
            )
            .unwrap();
        if case == "auto-fallback" {
            assert_eq!(&agent.history[..2], retained.as_slice());
            assert_eq!(agent.history[2]["content"], "latest");
            return;
        }
        assert_eq!(&agent.history[2..4], retained.as_slice());
        assert_eq!(agent.history[4]["content"], "latest");
        return;
    }
    if case == "zero" {
        assert!(summarize(&mut agent, 0, &AtomicBool::new(false)).is_err());
        return;
    }
    let before = agent.history.clone();
    let result = summarize(&mut agent, 1, &AtomicBool::new(false));
    if case == "truncated" {
        assert!(result.is_err());
        assert_eq!(
            agent.history, before,
            "failure must leave history untouched"
        );
    } else {
        assert_eq!(result.unwrap(), "Compact continuity summary");
        assert_eq!(agent.history.len(), 4);
        assert_eq!(
            &agent.history[2..],
            retained.as_slice(),
            "retained turn must remain intact"
        );
        assert_eq!(
            agent.history[1]["content"][0]["text"],
            "Compact continuity summary"
        );
    }
}

fn run_child(case: &str, stop_reason: &'static str) -> Vec<Value> {
    let zero = case == "zero";
    let auto = case.starts_with("auto");
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let addr = server.server_addr().to_ip().unwrap();
    let captured = Arc::new(Mutex::new(Vec::<Value>::new()));
    let captured_server = captured.clone();
    let server_thread = thread::spawn(move || {
        for i in 0..if zero {
            1
        } else if auto {
            7
        } else {
            4
        } {
            let mut request = server
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap()
                .expect("missing fixture request");
            let path = request.url().to_owned();
            let (status, body) = match path.as_str() {
                "/health" => (
                    200,
                    r#"{"loaded":true,"model":"summary-stub","max_context":32768}"#.to_owned(),
                ),
                "/v1/messages/count_tokens" if auto && i == 1 => {
                    (200, r#"{"input_tokens":32700}"#.to_owned())
                }
                "/v1/messages/count_tokens" => (200, r#"{"input_tokens":100}"#.to_owned()),
                "/v1/messages" => {
                    let mut body = String::new();
                    request.as_reader().read_to_string(&mut body).unwrap();
                    captured_server
                        .lock()
                        .unwrap()
                        .push(serde_json::from_str(&body).unwrap());
                    let answer = if stop_reason == "max_tokens" {
                        "Incomplete"
                    } else {
                        "Compact continuity summary"
                    };
                    let sse = format!(
                        "data: {{\"type\":\"message_start\",\"message\":{{\"usage\":{{\"input_tokens\":100}}}}}}\n\ndata: {{\"type\":\"content_block_start\",\"index\":0,\"content_block\":{{\"type\":\"text\",\"text\":\"\"}}}}\n\ndata: {{\"type\":\"content_block_delta\",\"index\":0,\"delta\":{{\"text\":\"{answer}\"}}}}\n\ndata: {{\"type\":\"message_delta\",\"delta\":{{\"stop_reason\":\"{stop_reason}\"}},\"usage\":{{\"output_tokens\":10}}}}\n\ndata: {{\"type\":\"message_stop\"}}\n\n"
                    );
                    (200, sse)
                }
                _ => (404, "{}".to_owned()),
            };
            request
                .respond(tiny_http::Response::from_string(body).with_status_code(status))
                .unwrap();
        }
    });
    run_fixture(case, &format!("http://{addr}"));
    server_thread.join().unwrap();
    Arc::try_unwrap(captured).unwrap().into_inner().unwrap()
}

#[test]
fn summarizes_redacted_grouped_history_without_tools() {
    let requests = run_child("success", "end_turn");
    let request = requests.first().expect("summarizer request captured");
    assert!(
        request.get("tools").is_none(),
        "summary agent must have no tools"
    );
    let prompt = request["messages"][0]["content"].as_str().unwrap();
    assert!(!prompt.contains("PRIVATE_IMAGE_BASE64"));
    assert!(prompt.contains("image data redacted") || prompt.contains("redacted"));
    assert!(prompt.contains("tool result survives in summary input"));
    assert!(prompt.contains("old request"));
    assert!(
        !prompt.contains("retained prompt"),
        "kept turn should not be sent to summary model"
    );
}

#[test]
fn truncation_failure_does_not_mutate_history() {
    let requests = run_child("truncated", "max_tokens");
    assert_eq!(requests.len(), 1);
}

#[test]
fn zero_keep_is_rejected_without_model_requests() {
    assert!(run_child("zero", "end_turn").is_empty());
}

#[test]
fn automatically_summarizes_before_eviction_and_retains_latest_turn() {
    let requests = run_child("auto", "end_turn");
    assert_eq!(requests.len(), 2);
    assert!(!requests[0].to_string().contains("PRIVATE_IMAGE_BASE64"));
    assert_eq!(
        requests[1]["messages"][1]["content"][0]["text"],
        "Compact continuity summary"
    );
    assert_eq!(requests[1]["messages"][4]["content"], "latest");
}

#[test]
fn truncated_auto_summary_falls_back_to_whole_turn_eviction() {
    let requests = run_child("auto-fallback", "max_tokens");
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[1]["messages"][0]["content"], "retained prompt");
    assert!(!requests[1].to_string().contains("Incomplete"));
}
