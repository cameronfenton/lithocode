use lithocode::tools::Workspace;
use serde_json::json;
use std::process::Command;
use std::sync::atomic::AtomicBool;

#[test]
fn conflicting_modes_rejected_before_network() {
    for other in ["--plan", "--tools=read"] {
        let o = Command::new(env!("CARGO_BIN_EXE_litho"))
            .args(["--yolo", other])
            .output()
            .unwrap();
        assert_eq!(o.status.code(), Some(2));
    }
}
#[test]
fn auto_requires_audit_when_configured() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = Workspace::new(dir.path().into(), "auto".into()).unwrap();
    let input = json!({"path":"file","content":"hello"});
    let flag = AtomicBool::new(false);
    w.audit_path = Some(dir.path().into());
    assert!(
        w.run("create_file", &input, &mut |_| panic!(), &flag)
            .is_err()
    );
    assert!(!dir.path().join("file").exists());
    let log = dir.path().join("events.log");
    w.audit_path = Some(log.clone());
    w.run("create_file", &input, &mut |_| panic!(), &flag)
        .unwrap();
    assert!(
        std::fs::read_to_string(log)
            .unwrap()
            .contains("auto-approved")
    );
}
