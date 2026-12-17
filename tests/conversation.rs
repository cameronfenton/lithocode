use lithocode::{agent::Agent, api::Basalt, sessions::command, tools::Workspace};
use serde_json::json;

#[test]
fn rewind_and_compact_keep_complete_multimodal_turns() {
    let root = tempfile::tempdir().unwrap();
    let mut agent = Agent::new(
        Basalt::new().unwrap(),
        Workspace::new(root.path().into(), "none".into()).unwrap(),
        16384,
        "fast".into(),
    );
    agent.history = vec![
        json!({"role":"user","content":"first"}),
        json!({"role":"assistant","content":[{"type":"text","text":"one"}]}),
        json!({"role":"user","content":[{"type":"image"},{"type":"text","text":"second"}]}),
        json!({"role":"assistant","content":[{"type":"tool_use","id":"t"}]}),
        json!({"role":"user","content":[{"type":"tool_result","tool_use_id":"t"}]}),
        json!({"role":"assistant","content":[{"type":"text","text":"two"}]}),
    ];
    let history = agent.history.clone();
    command(&mut agent, "/compact 1").unwrap();
    assert_eq!(agent.history, history[2..]);
    agent.history = history.clone();
    command(&mut agent, "/rewind").unwrap();
    assert_eq!(agent.history, history[..2]);
    assert!(command(&mut agent, "/rewind 2").is_err());
    assert_eq!(agent.history, history[..2]);
}
#[test]
fn list_named_skills_without_a_server() {
    let home = tempfile::tempdir().unwrap();
    let skill = home.path().join("skills/check");
    std::fs::create_dir_all(&skill).unwrap();
    std::fs::write(skill.join("SKILL.md"), "Check tests").unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_litho"))
        .env("LITHO_HOME", home.path())
        .env("LITHO_URL", "http://127.0.0.1:1")
        .arg("--list-skills")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "check");
}
