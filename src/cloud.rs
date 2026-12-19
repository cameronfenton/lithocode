use anyhow::{Context, Result, bail};
use std::{
    env, io,
    path::PathBuf,
    process::{Command, Stdio},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Vendor {
    Codex,
    Claude,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Interactive,
    Login,
    Status,
    Doctor,
    Ask,
}

fn parse(args: &[String]) -> Result<(Vendor, Action, bool)> {
    let Some(v) = args.first().map(String::as_str) else {
        bail!("Usage: litho cloud <codex|claude> [--login|--status|--doctor|--ask]")
    };
    let vendor = match v {
        "codex" => Vendor::Codex,
        "claude" => Vendor::Claude,
        _ => bail!("Cloud provider must be codex or claude"),
    };
    let mut action = Action::Interactive;
    let mut use_api_key = false;
    for arg in &args[1..] {
        if arg == "--use-api-key" && vendor == Vendor::Claude && !use_api_key {
            use_api_key = true;
            continue;
        }
        if action != Action::Interactive {
            bail!("Choose only one cloud action");
        }
        action = match arg.as_str() {
            "--login" => Action::Login,
            "--doctor" => Action::Doctor,
            "--status" => Action::Status,
            "--ask" => Action::Ask,
            _ => bail!(
                "Use --login, --status, --doctor or --ask. Only Claude supports --use-api-key."
            ),
        };
    }
    Ok((vendor, action, use_api_key))
}

pub fn claude_billing(use_api_key: bool) -> &'static str {
    if use_api_key {
        "API key"
    } else {
        "Claude sign-in"
    }
}

fn provider_command(
    vendor: Vendor,
    action: Action,
    use_api_key: bool,
    stream: bool,
) -> Result<Command> {
    let mut command = Command::new(resolve(vendor)?);
    command.args(command_args(vendor, action, stream));
    if vendor == Vendor::Claude && !use_api_key {
        command.env_remove("ANTHROPIC_API_KEY");
    }
    Ok(command)
}
fn cli_name(v: Vendor) -> &'static str {
    match v {
        Vendor::Codex => {
            if cfg!(windows) {
                "codex.exe"
            } else {
                "codex"
            }
        }
        Vendor::Claude => {
            if cfg!(windows) {
                "claude.exe"
            } else {
                "claude"
            }
        }
    }
}

/// Resolve only absolute executables found in PATH, skipping relative entries and the current workspace.
fn resolve(v: Vendor) -> Result<PathBuf> {
    let cwd = env::current_dir()?.canonicalize()?;
    let path = env::var_os("PATH").unwrap_or_default();
    let paths = env::split_paths(&path);
    for entry in paths {
        if !entry.is_absolute() {
            continue;
        }
        let entry = match entry.canonicalize() {
            Ok(p) => p,
            Err(_) => continue,
        };
        if entry.starts_with(&cwd) {
            continue;
        }
        let mut candidates = vec![entry.join(cli_name(v))];
        if v == Vendor::Claude {
            candidates.push(
                entry
                    .join("node_modules")
                    .join("@anthropic-ai")
                    .join("claude-code")
                    .join("bin")
                    .join("claude.exe"),
            );
        }
        for candidate in candidates {
            if candidate.is_file()
                && let Ok(real) = candidate.canonicalize()
                && real.is_absolute()
                && !real.starts_with(&cwd)
            {
                return Ok(real);
            }
        }
    }
    bail!(
        "{} CLI was not found in an absolute PATH directory. Install it outside the workspace; workspace-local CLIs are ignored.",
        match v {
            Vendor::Codex => "Codex",
            Vendor::Claude => "Claude",
        }
    )
}
fn command_args(v: Vendor, a: Action, stream: bool) -> Vec<&'static str> {
    match (v, a) {
        (Vendor::Codex, Action::Interactive) => vec![],
        (Vendor::Codex, Action::Login) => vec!["login"],
        (Vendor::Codex, Action::Status | Action::Doctor) => vec!["login", "status"],
        (Vendor::Codex, Action::Ask) => vec!["exec", "--ephemeral", "--sandbox", "read-only", "-"],
        (Vendor::Claude, Action::Interactive) => vec![],
        (Vendor::Claude, Action::Login) => vec!["auth", "login"],
        (Vendor::Claude, Action::Status | Action::Doctor) => vec!["auth", "status"],
        (Vendor::Claude, Action::Ask) if stream => vec![
            "-p",
            "--output-format",
            "stream-json",
            "--verbose",
            "--permission-mode",
            "plan",
            "--tools",
            "Read,Grep,Glob",
            "--no-session-persistence",
        ],
        (Vendor::Claude, Action::Ask) => vec![
            "-p",
            "--permission-mode",
            "plan",
            "--tools",
            "Read,Grep,Glob",
            "--no-session-persistence",
        ],
    }
}

/// Replace tool arguments and paths with a bounded key-only summary so private
/// paths and command arguments never leave the cloud stream.
fn redact_tool_input(input: Option<&serde_json::Value>) -> String {
    match input {
        Some(serde_json::Value::Object(map)) => {
            let mut keys = map.keys().take(8).cloned().collect::<Vec<_>>();
            keys.sort();
            let summary = keys
                .into_iter()
                .map(|key| format!("{key}: [redacted]"))
                .collect::<Vec<_>>()
                .join(", ");
            format!("{{{summary}}}")
        }
        Some(serde_json::Value::Array(items)) => {
            format!("[{} items redacted]", items.len().min(16))
        }
        Some(serde_json::Value::Null) | None => String::new(),
        Some(_) => "[redacted]".into(),
    }
}

#[derive(Default)]
struct StreamState {
    tool_block_open: bool,
}

/// Translate one Claude stream-json event into a bounded allowlisted line.
/// Only fixed labels, tool names and assistant text pass through; paths, ids,
/// usage and account data never leave. Returns None for events with nothing to show.
#[cfg(test)]
fn stream_event(line: &str) -> Option<String> {
    stream_event_state(line, &mut StreamState::default())
}

fn stream_event_state(line: &str, state: &mut StreamState) -> Option<String> {
    let event: serde_json::Value = serde_json::from_str(line).ok()?;
    let text = |s: &str| serde_json::json!({"type":"text","data":{"text":s}}).to_string();
    match event.get("type")?.as_str()? {
        "assistant" => {
            let mut out = Vec::new();
            for block in event
                .pointer("/message/content")
                .and_then(|c| c.as_array())?
            {
                match block.get("type")?.as_str()? {
                    "text" => {
                        let t = block
                            .get("text")?
                            .as_str()?
                            .chars()
                            .take(4000)
                            .collect::<String>();
                        if !t.is_empty() {
                            out.push(text(&t));
                        }
                    }
                    "tool_use" => {
                        let name = block.get("name")?.as_str()?;
                        let input = redact_tool_input(block.get("input"));
                        out.push(
                            serde_json::json!({"type":"tool","data":{"name":name,"input":input}})
                                .to_string(),
                        );
                    }
                    _ => (),
                }
            }
            (!out.is_empty()).then(|| out.join("\n"))
        }
        "content_block_delta" => {
            let delta = event.pointer("/delta/text")?.as_str()?;
            (!delta.is_empty()).then(|| text(delta))
        }
        "content_block_start" => {
            let block = event.pointer("/content_block")?;
            if block.get("type")?.as_str()? == "tool_use" {
                state.tool_block_open = true;
                let name = block.get("name")?.as_str()?;
                let input = redact_tool_input(block.get("input"));
                Some(
                    serde_json::json!({"type":"tool","data":{"name":name,"input":input}})
                        .to_string(),
                )
            } else {
                state.tool_block_open = false;
                None
            }
        }
        "content_block_stop" => {
            if state.tool_block_open {
                state.tool_block_open = false;
                Some(
                    serde_json::json!({"type":"toolResult","data":{"name":"","ok":true}})
                        .to_string(),
                )
            } else {
                None
            }
        }
        "result" => {
            let error = event
                .get("is_error")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let truncated = event
                .get("stop_reason")
                .and_then(|v| v.as_str())
                .is_some_and(|reason| reason == "max_tokens")
                || event
                    .get("subtype")
                    .and_then(|v| v.as_str())
                    .is_some_and(|subtype| subtype == "error_max_tokens");
            state.tool_block_open = false;
            Some(
                serde_json::json!({"type":"result","data":{"error":error,"truncated":truncated}})
                    .to_string(),
            )
        }
        _ => None,
    }
}

/// Stream Claude's stream-json output to stdout as bounded lines, keeping only
/// a small tail of stderr so diagnostics survive without buffering the session.
fn stream_ask(mut command: Command) -> Result<()> {
    use std::io::{BufRead, Read, Write};
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("Could not start cloud CLI")?;
    let mut stdin = child.stdin.take().context("Cloud CLI stdin")?;
    let mut prompt = String::new();
    std::io::stdin().lock().read_to_string(&mut prompt)?;
    stdin
        .write_all(prompt.as_bytes())
        .context("Could not pass the prompt to the cloud CLI")?;
    drop(stdin);
    let stdout = child.stdout.take().context("Cloud CLI stdout")?;
    let stderr = child.stderr.take().context("Cloud CLI stderr")?;
    let tail = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let sink = std::sync::Arc::clone(&tail);
    let err_reader = std::thread::spawn(move || {
        let mut kept = String::new();
        for line in std::io::BufReader::new(stderr)
            .lines()
            .map_while(|l| l.ok())
        {
            kept.push_str(&line);
            kept.push('\n');
            let cut = kept.len().saturating_sub(2048);
            kept.drain(..cut);
            if let Ok(mut guard) = sink.lock() {
                *guard = kept.clone();
            }
        }
    });
    let mut completed = false;
    let mut state = StreamState::default();
    for line in std::io::BufReader::new(stdout).lines() {
        let Ok(line) = line else { break };
        if let Some(out) = stream_event_state(&line, &mut state) {
            for part in out.lines() {
                println!("{part}");
            }
            let _ = io::stdout().flush();
            if serde_json::from_str::<serde_json::Value>(&out)
                .ok()
                .and_then(|v| v.get("type").and_then(|t| t.as_str().map(str::to_owned)))
                .as_deref()
                == Some("result")
            {
                completed = true;
            }
        }
    }
    let status = child.wait()?;
    let _ = err_reader.join();
    let errors = tail.lock().map(|t| t.clone()).unwrap_or_default();
    if !status.success() || !completed {
        bail!(
            "{}",
            if errors.trim().is_empty() {
                "Cloud CLI stopped without a result.".into()
            } else {
                errors.trim().to_string()
            }
        );
    }
    Ok(())
}

// Output is allowlisted. Never copy a CLI response, path, or account name.
fn diagnose(command: &mut Command, timeout: std::time::Duration) -> &'static str {
    use std::time::{Duration, Instant};
    let Ok(mut child) = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return "launch_failed";
    };
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                return if status.success() {
                    "status_ok"
                } else {
                    "status_failed"
                };
            }
            Ok(None) if start.elapsed() < timeout => std::thread::sleep(Duration::from_millis(25)),
            result => {
                let _ = child.kill();
                let _ = child.wait();
                return if result.is_err() {
                    "check_failed"
                } else {
                    "timeout"
                };
            }
        }
    }
}

/// Launch an installed official Codex or Claude CLI. `args` excludes `litho cloud`.
pub fn run(args: Vec<String>) -> Result<()> {
    let (vendor, action, use_api_key) = parse(&args)?;
    let missing_key = use_api_key && env::var_os("ANTHROPIC_API_KEY").is_none_or(|v| v.is_empty());
    if action == Action::Doctor {
        let check = if missing_key {
            "missing_api_key"
        } else {
            match provider_command(vendor, action, use_api_key, false) {
                Ok(mut command) => diagnose(&mut command, std::time::Duration::from_secs(10)),
                Err(_) => "unavailable",
            }
        };
        let mut report = serde_json::json!({"provider":args[0],"check":check});
        if vendor == Vendor::Claude {
            report["billing"] = claude_billing(use_api_key).into();
        }
        println!("{report}");
        if check != "status_ok" {
            bail!("Provider diagnostic failed");
        }
        return Ok(());
    }
    if missing_key {
        bail!("API key billing requires ANTHROPIC_API_KEY. Omit --use-api-key for Claude sign-in.");
    }
    if vendor == Vendor::Claude && action == Action::Ask {
        return stream_ask(provider_command(vendor, action, use_api_key, true)?);
    }
    let mut child = provider_command(vendor, action, use_api_key, false)?
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .context("Could not start cloud CLI")?;
    let status = child.wait()?;
    if !status.success() {
        bail!("Cloud CLI exited with {status}")
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }
    #[test]
    fn mappings_match_vendor_clis() {
        assert_eq!(
            parse(&s(&["codex", "--ask"])).unwrap(),
            (Vendor::Codex, Action::Ask, false)
        );
        assert_eq!(
            command_args(Vendor::Codex, Action::Ask, false),
            ["exec", "--ephemeral", "--sandbox", "read-only", "-"]
        );
        assert_eq!(
            command_args(Vendor::Claude, Action::Ask, false),
            [
                "-p",
                "--permission-mode",
                "plan",
                "--tools",
                "Read,Grep,Glob",
                "--no-session-persistence"
            ]
        );
        assert_eq!(
            command_args(Vendor::Claude, Action::Ask, true),
            [
                "-p",
                "--output-format",
                "stream-json",
                "--verbose",
                "--permission-mode",
                "plan",
                "--tools",
                "Read,Grep,Glob",
                "--no-session-persistence"
            ]
        );
        assert_eq!(command_args(Vendor::Codex, Action::Login, false), ["login"]);
        assert_eq!(
            command_args(Vendor::Claude, Action::Status, false),
            ["auth", "status"]
        );
    }
    #[test]
    fn stream_events_stay_allowlisted_and_bounded() {
        let text = stream_event(
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"hello"}]}}"#,
        )
        .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&text).unwrap(),
            serde_json::json!({"type":"text","data":{"text":"hello"}})
        );
        let tool = stream_event(
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Read","input":{"file_path":"/secret/private.rs"}}]}}"#,
        )
        .unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&tool).unwrap();
        assert_eq!(parsed["type"], "tool");
        assert_eq!(parsed["data"]["name"], "Read");
        assert!(parsed["data"]["input"].is_string());
        let redacted = parsed["data"]["input"].as_str().unwrap();
        assert!(!redacted.contains("/secret/private.rs"), "{redacted}");
        assert!(redacted.contains("file_path") && redacted.contains("[redacted]"));
        assert!(redacted.len() <= 600);
        let delta = stream_event(
            r#"{"type":"content_block_delta","delta":{"type":"text_delta","text":"more"}}"#,
        )
        .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&delta).unwrap(),
            serde_json::json!({"type":"text","data":{"text":"more"}})
        );
        let result = stream_event(r#"{"type":"result","is_error":true,"session_id":"x"}"#).unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&result).unwrap(),
            serde_json::json!({"type":"result","data":{"error":true,"truncated":false}})
        );
        let truncated =
            stream_event(r#"{"type":"result","is_error":false,"stop_reason":"max_tokens"}"#)
                .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&truncated).unwrap(),
            serde_json::json!({"type":"result","data":{"error":false,"truncated":true}})
        );
        assert!(stream_event(r#"{"type":"system","session_id":"secret"}"#).is_none());
        assert!(stream_event("not json").is_none());
        assert!(stream_event(r#"{"type":"assistant","message":{"content":[]}}"#).is_none());

        // toolResult is emitted only after a tool_use block, never for text.
        let mut state = StreamState::default();
        assert!(
            stream_event_state(
                r#"{"type":"content_block_start","content_block":{"type":"text","text":"hi"}}"#,
                &mut state,
            )
            .is_none()
        );
        assert!(stream_event_state(r#"{"type":"content_block_stop"}"#, &mut state).is_none());
        let tool_start = stream_event_state(
            r#"{"type":"content_block_start","content_block":{"type":"tool_use","name":"Read","input":{"file_path":"/private/a"}}}"#,
            &mut state,
        )
        .unwrap();
        assert!(tool_start.contains("tool") && !tool_start.contains("/private/a"));
        let tool_stop = stream_event_state(r#"{"type":"content_block_stop"}"#, &mut state)
            .expect("tool result for tool block");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&tool_stop).unwrap()["type"],
            "toolResult"
        );
        assert!(stream_event_state(r#"{"type":"content_block_stop"}"#, &mut state).is_none());
    }
    #[test]
    fn rejects_unsupported_arguments() {
        assert!(parse(&s(&[])).is_err());
        assert!(parse(&s(&["gpt"])).is_err());
        assert!(parse(&s(&["codex", "--resume"])).is_err());
        assert!(parse(&s(&["claude", "--ask", "unexpected"])).is_err());
        assert!(parse(&s(&["codex", "--use-api-key"])).is_err());
        assert!(parse(&s(&["claude", "--use-api-key", "--use-api-key"])).is_err());
        assert!(parse(&s(&["claude", "--ask", "--login"])).is_err());
    }
}

#[cfg(test)]
mod diagnostic_tests {
    use super::*;
    #[test]
    fn only_fixed_status_labels_escape() {
        for (code, expected) in [(0, "status_ok"), (1, "status_failed")] {
            let mut cmd = Command::new(if cfg!(windows) { "cmd.exe" } else { "/bin/sh" });
            if cfg!(windows) {
                cmd.args([
                    "/d",
                    "/c",
                    &format!("echo private@example.com & exit /b {code}"),
                ]);
            } else {
                cmd.args(["-c", &format!("echo private@example.com >&2; exit {code}")]);
            }
            assert_eq!(
                diagnose(&mut cmd, std::time::Duration::from_secs(3)),
                expected
            );
        }
        assert_eq!(
            diagnose(
                &mut Command::new("missing-litho-fixture-cli"),
                std::time::Duration::ZERO
            ),
            "launch_failed"
        );
    }
}
