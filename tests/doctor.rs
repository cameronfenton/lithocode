#[test]
fn offline_diagnostics_do_not_echo_invalid_settings() {
    let home = tempfile::tempdir().unwrap();
    std::fs::write(home.path().join("policy.json"), "private-canary").unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_litho"))
        .arg("--doctor")
        .env("LITHO_URL", "private-canary")
        .env("LITHO_HOME", home.path())
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["modelConfigValid"], false);
    assert_eq!(report["policyValid"], false);
    assert_eq!(report["offline"], true);
    assert!(!report.to_string().contains("private-canary"));
    assert!(
        !report
            .to_string()
            .contains(home.path().file_name().unwrap().to_str().unwrap())
    );
}
