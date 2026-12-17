use lithocode::tools::Workspace;
use serde_json::json;
use std::{fs, process::Command, sync::atomic::AtomicBool};

#[test]
fn revocation_while_awaiting_approval_denies_write() {
    // A separate test process gives this test its own LITHO_HOME.
    if std::env::var_os("LITHO_POLICY_FIXTURE").is_none() {
        let tmp = tempfile::tempdir().unwrap();
        let result = Command::new(std::env::current_exe().unwrap())
            .env("LITHO_POLICY_FIXTURE", "yes")
            .env("LITHO_HOME", tmp.path())
            .current_dir(tmp.path())
            .status()
            .unwrap();
        assert!(result.success());
        return;
    }
    let mut ws = Workspace::new(std::env::current_dir().unwrap(), "ask".into()).unwrap();
    let cancel = AtomicBool::new(false);
    let result = ws.run(
        "create_file",
        &json!({"path":"new.txt","content":"test"}),
        &mut |_| {
            fs::write("policy.json", br#"{"denyTools":["create_file"]}"#).unwrap();
            true
        },
        &cancel,
    );
    assert!(result.unwrap_err().to_string().contains("policy changed"));
    assert!(!std::path::Path::new("new.txt").exists());
    fs::write("policy.json", "{").unwrap();
    assert!(
        ws.run("list_files", &json!({}), &mut |_| true, &cancel)
            .is_err()
    );
}
