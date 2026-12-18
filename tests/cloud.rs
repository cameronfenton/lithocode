use std::{env::consts::EXE_SUFFIX, fs, process::Command, process::Stdio};

// A native fixture works with the same executable resolution rules on Windows and Unix.
// It records presence only. No provider, sign-in or network is involved.
#[test]
fn claude_billing_is_explicit_for_every_launch_path() {
    let tmp = tempfile::tempdir().unwrap();
    let project = tmp.path().join("project");
    fs::create_dir(&project).unwrap();
    let fake = tmp.path().join(format!("claude{EXE_SUFFIX}"));
    let source = tmp.path().join("fixture.rs");
    fs::write(
        &source,
        r##"
        fn main() {
            assert!(!std::env::args().any(|arg| arg == "--use-api-key"));
            let present = std::env::var_os("ANTHROPIC_API_KEY").is_some();
            std::fs::write("observed", present.to_string()).unwrap();
            if std::env::args().any(|arg| arg == "status") {
                eprintln!("private fixture status");
                println!("private fixture status");
            }
            if std::env::args().any(|arg| arg == "-p") {
                // Ask mode: emit stream-json events so the streaming path completes.
                let event = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"ok"}]}}"#;
                let result = r#"{"type":"result","is_error":false,"session_id":"private-session"}"#;
                println!("{event}");
                println!("{result}");
            }
        }
    "##,
    )
    .unwrap();
    assert!(
        Command::new("rustc")
            .arg(source)
            .arg("-o")
            .arg(&fake)
            .status()
            .unwrap()
            .success()
    );
    fs::copy(&fake, tmp.path().join(format!("codex{EXE_SUFFIX}"))).unwrap();
    let observed = project.join("observed");
    let run = |args: &[&str], key: bool| {
        if observed.exists() {
            fs::remove_file(&observed).unwrap();
        }
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_litho"));
        cmd.current_dir(&project)
            .args(args)
            .env("PATH", tmp.path())
            .env_remove("ANTHROPIC_API_KEY");
        if key {
            cmd.env("ANTHROPIC_API_KEY", "synthetic-marker");
        }
        let out = cmd.output().unwrap();
        assert!(!String::from_utf8_lossy(&out.stdout).contains("synthetic-marker"));
        assert!(!String::from_utf8_lossy(&out.stderr).contains("synthetic-marker"));
        assert!(!String::from_utf8_lossy(&out.stdout).contains("private-session"));
        out
    };
    for action in ["", "--ask", "--login", "--status", "--doctor"] {
        for opt_in in [false, true] {
            let mut args = vec!["cloud", "claude"];
            if !action.is_empty() {
                args.push(action);
            }
            if opt_in {
                args.push("--use-api-key");
            }
            let out = run(&args, true);
            assert!(out.status.success(), "{args:?}");
            assert_eq!(fs::read_to_string(&observed).unwrap(), opt_in.to_string());
            if action == "--doctor" {
                let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
                assert_eq!(
                    report["billing"],
                    if opt_in { "API key" } else { "Claude sign-in" }
                );
                assert_eq!(report["check"], "status_ok");
                assert!(!report.to_string().contains("private"));
                assert!(out.stderr.is_empty());
            }
        }
    }
    assert!(run(&["cloud", "codex", "--ask"], true).status.success());
    assert_eq!(fs::read_to_string(&observed).unwrap(), "true");
    let missing = run(&["cloud", "claude", "--use-api-key", "--doctor"], false);
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stdout).contains("missing_api_key"));
    assert!(!observed.exists());
    assert!(
        !run(&["cloud", "claude", "--ask", "--use-api-key"], false)
            .status
            .success()
    );
    assert!(!observed.exists());
    let offline = run(&["--doctor"], true);
    assert!(offline.status.success());
    assert!(String::from_utf8_lossy(&offline.stdout).contains("Claude sign-in"));
    assert!(!observed.exists());

    // A workspace-local Claude CLI is ignored even when the workspace is on PATH.
    let local = project.join(format!("claude{EXE_SUFFIX}"));
    fs::copy(tmp.path().join(format!("claude{EXE_SUFFIX}")), &local).unwrap();
    let rejected = Command::new(env!("CARGO_BIN_EXE_litho"))
        .current_dir(&project)
        .args(["cloud", "claude", "--ask"])
        .env("PATH", &project)
        .env_remove("ANTHROPIC_API_KEY")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(!rejected.status.success());
    let message = String::from_utf8_lossy(&rejected.stderr);
    assert!(
        message.contains("outside the workspace")
            && message.contains("workspace-local CLIs are ignored"),
        "{message}"
    );
}
