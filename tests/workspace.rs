use lithocode::{
    calibrate::{Point, estimate},
    tools::{Workspace, clean, schemas},
};
use serde_json::{Value, json};
use std::{fs, sync::atomic::AtomicBool};
use tempfile::tempdir;

fn run(w: &mut Workspace, name: &str, args: Value) -> anyhow::Result<String> {
    w.run(name, &args, &mut |_| true, &AtomicBool::new(false))
}
#[test]
fn permissions_fail_closed() {
    for (access, count) in [
        ("none", 0),
        ("read", 4),
        ("ask", 7),
        ("auto", 7),
        ("unknown", 0),
    ] {
        assert_eq!(schemas(access).len(), count)
    }
    let dir = tempdir().unwrap();
    let mut w = Workspace::new(dir.path().into(), "read".into()).unwrap();
    assert!(run(&mut w, "create_file", json!({"path":"a","content":"x"})).is_err());
    assert!(run(&mut w, "shell", json!({"command":"echo hi"})).is_err());
}
#[test]
fn blocked_paths() {
    let dir = tempdir().unwrap();
    let mut w = Workspace::new(dir.path().into(), "auto".into()).unwrap();
    for path in [
        "../escape",
        "nested/../a",
        ".env.local",
        "src/.git/config",
        "foo:bar",
        "aux.txt",
        "credentials.json",
        "file.key",
        "test.",
    ] {
        assert!(
            run(&mut w, "create_file", json!({"path":path,"content":"x"})).is_err(),
            "{path}"
        );
    }
}
#[test]
fn discovery_without_git() {
    let dir = tempdir().unwrap();
    let mut w = Workspace::new(dir.path().into(), "read".into()).unwrap();
    fs::write(dir.path().join("a.txt"), "needle").unwrap();
    fs::write(dir.path().join(".env"), "needle").unwrap();
    assert_eq!(run(&mut w, "list_files", json!({})).unwrap(), "a.txt");
    assert_eq!(
        run(&mut w, "search", json!({"query":"needle"})).unwrap(),
        "a.txt:1: needle"
    );
}
#[test]
fn edit_and_undo() {
    let dir = tempdir().unwrap();
    let mut w = Workspace::new(dir.path().into(), "ask".into()).unwrap();
    let file = dir.path().join("a");
    fs::write(&file, "one").unwrap();
    let edit = json!({"path":"a","before":"one","after":"two"});
    assert!(run(&mut w, "edit_file", edit.clone()).is_err());
    run(&mut w, "read_file", json!({"path":"a"})).unwrap();
    assert!(
        w.run("edit_file", &edit, &mut |_| false, &AtomicBool::new(false))
            .is_err()
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), "one");
    run(&mut w, "edit_file", edit.clone()).unwrap();
    assert!(w.diff().contains("+two"));
    w.undo(&mut |_| true).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "one");
    run(&mut w, "read_file", json!({"path":"a"})).unwrap();
    fs::write(&file, "external").unwrap();
    assert!(run(&mut w, "edit_file", edit).is_err());
}
#[test]
fn never_overwrite_external_change() {
    let dir = tempdir().unwrap();
    let mut w = Workspace::new(dir.path().into(), "auto".into()).unwrap();
    let args = json!({"path":"nested/a","content":"abc"});
    run(&mut w, "create_file", args.clone()).unwrap();
    assert!(run(&mut w, "create_file", args).is_err());
    fs::write(dir.path().join("nested/a"), "other").unwrap();
    assert!(w.undo(&mut |_| true).is_err());
}
#[test]
fn read_file_ranges_and_truncation() {
    let dir = tempdir().unwrap();
    let mut w = Workspace::new(dir.path().into(), "read".into()).unwrap();
    let text: String = (1..=200)
        .map(|i| format!("line {i}\n"))
        .collect::<String>()
        .trim_end()
        .to_owned();
    fs::write(dir.path().join("big.txt"), text).unwrap();
    let whole = run(&mut w, "read_file", json!({"path":"big.txt"})).unwrap();
    assert!(whole.starts_with("line 1\nline 2"));
    assert!(whole.contains("line 200"));
    assert!(!whole.contains("line 201\n"));
    let ranged = run(
        &mut w,
        "read_file",
        json!({"path":"big.txt","start":"140","end":"160"}),
    )
    .unwrap();
    assert!(ranged.starts_with("line 140\nline 141"));
    assert!(ranged.contains("line 160"));
    assert!(!ranged.contains("line 161"));
    let tail = run(&mut w, "read_file", json!({"path":"big.txt","start":"199"})).unwrap();
    assert!(tail.starts_with("line 199\nline 200"));
    assert!(!tail.contains("truncated"));
}
#[test]
fn read_file_caps_default_output_at_8000_chars() {
    let dir = tempdir().unwrap();
    let mut w = Workspace::new(dir.path().into(), "read".into()).unwrap();
    let text: String = (1..=500)
        .map(|i| format!("line {i} {}", "x".repeat(60)))
        .collect::<String>();
    fs::write(dir.path().join("wide.txt"), text).unwrap();
    let out = run(&mut w, "read_file", json!({"path":"wide.txt"})).unwrap();
    assert!(out.len() <= lithocode::tools::READ_FILE_CHAR_LIMIT + 128);
    assert!(out.contains("pass start/end to read more"));
    // The line cap is 200 by default.
    assert!(!out.contains("line 201"));
}
#[test]
fn estimates_clamp_and_interpolate() {
    let points = [
        Point {
            input: 20,
            tps: 50,
            ..Default::default()
        },
        Point {
            input: 10,
            tps: 100,
            ..Default::default()
        },
    ];
    assert_eq!(estimate(&[], 10), None);
    assert_eq!(estimate(&points, 0), Some(100));
    assert_eq!(estimate(&points, 15), Some(75));
    assert_eq!(estimate(&points, 30), Some(50));
}
#[test]
fn sanitize_terminal_controls() {
    assert_eq!(clean("\x1b[31mHi\x07\u{202e}\n"), "[31mHi\n");
}
#[test]
fn cancellation_precedes_changes() {
    let dir = tempdir().unwrap();
    let mut w = Workspace::new(dir.path().into(), "auto".into()).unwrap();
    assert!(
        w.run(
            "create_file",
            &json!({"path":"a","content":"x"}),
            &mut |_| true,
            &AtomicBool::new(true)
        )
        .is_err()
    );
    assert!(!dir.path().join("a").exists());
}

#[test]
fn review_each_hunk_and_preserve_intervening_edits() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("a.txt");
    let original = "start\nold\nkeep\nend\n";
    let edit = json!({"path":"a.txt","before":original,"after":"start\nnew\nkeep\nupdated\n"});
    fs::write(&path, original).unwrap();
    let mut w = Workspace::new(dir.path().into(), "ask".into()).unwrap();
    run(&mut w, "read_file", json!({"path":"a.txt"})).unwrap();
    let result = w
        .run(
            "edit_file",
            &edit,
            &mut |p| p.contains("hunk 1 of 2"),
            &AtomicBool::new(false),
        )
        .unwrap();
    assert!(result.contains("1 of 2"));
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "start\nnew\nkeep\nend\n"
    );
    w.undo(&mut |_| true).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
    run(&mut w, "read_file", json!({"path":"a.txt"})).unwrap();
    assert!(
        w.run(
            "edit_file",
            &edit,
            &mut |_| {
                fs::write(&path, "manual").unwrap();
                true
            },
            &AtomicBool::new(false)
        )
        .is_err()
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), "manual");
}
