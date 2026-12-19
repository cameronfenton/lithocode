use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};

const MAX_TASKS: usize = 500;
const MAX_TEXT: usize = 1000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Task {
    id: u64,
    text: String,
    done: bool,
    #[serde(default)]
    depends: Vec<u64>,
}

fn project_id(path: &Path) -> Result<String> {
    let canonical = fs::canonicalize(path)
        .with_context(|| format!("Cannot resolve project path {}", path.display()))?;
    let mut h = Sha256::new();
    h.update(canonical.to_string_lossy().to_lowercase().as_bytes());
    Ok(format!("{:x}", h.finalize()))
}
fn file_at(home: &Path, project: &Path) -> Result<PathBuf> {
    Ok(home
        .join("tasks")
        .join(format!("{}.json", project_id(project)?)))
}
fn load_at(path: &Path) -> Result<Vec<Task>> {
    if !path.exists() {
        return Ok(vec![]);
    }
    let meta = fs::metadata(path)?;
    if !meta.is_file() || meta.len() > 512_000 {
        bail!("Task list file is invalid or too large");
    }
    let data = fs::read(path)?;
    let tasks: Vec<Task> = serde_json::from_slice(&data).context("Task list file is malformed")?;
    if tasks.len() > MAX_TASKS
        || tasks
            .iter()
            .any(|t| t.text.len() > MAX_TEXT || t.text.trim().is_empty())
    {
        bail!("Task list contains invalid entries");
    }
    Ok(tasks)
}
fn save_at(path: &Path, tasks: &[Task]) -> Result<()> {
    let parent = path.parent().context("Task list has no parent directory")?;
    fs::create_dir_all(parent)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(parent, fs::Permissions::from_mode(0o700))?;
    }
    let data = serde_json::to_vec_pretty(tasks)?;
    if data.len() > 512_000 {
        bail!("Project task list is too large");
    }
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        temp.as_file()
            .set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    use std::io::Write;
    temp.write_all(&data)?;
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|e| e.error)?;
    Ok(())
}
fn operate(query: &str, project: &Path, home: &Path) -> Result<Option<String>> {
    let q = query.trim();
    if q == "/tasks" {
        let tasks = load_at(&file_at(home, project)?)?;
        if tasks.is_empty() {
            return Ok(Some(
                "No tasks for this project. Add one with /task TEXT".into(),
            ));
        }
        let (open, done, blocked) = summary_counts_at(project, home)?;
        return Ok(Some(format!(
            "Tasks: {open} open, {done} done, {blocked} blocked\n{}",
            tasks
                .iter()
                .map(|t| {
                    format!(
                        "{} [{}]{} {}",
                        t.id,
                        if t.done { "done" } else { "open" },
                        if t.depends.is_empty() {
                            String::new()
                        } else {
                            format!(" depends on {:?}", t.depends)
                        },
                        t.text
                    )
                })
                .collect::<Vec<_>>()
                .join("\n"),
        )));
    }
    if q == "/clear-done" {
        let path = file_at(home, project)?;
        let mut tasks = load_at(&path)?;
        let removed = clear_done(&mut tasks);
        save_at(&path, &tasks)?;
        return Ok(Some(format!(
            "Removed {removed} completed task{}",
            if removed == 1 { "" } else { "s" }
        )));
    }
    if let Some(text) = q.strip_prefix("/task ") {
        let text = text.trim();
        if text.is_empty() || text.len() > MAX_TEXT || text.chars().any(char::is_control) {
            bail!("Task text must be 1–1000 characters without control characters");
        }
        let path = file_at(home, project)?;
        let mut tasks = load_at(&path)?;
        if tasks.len() >= MAX_TASKS {
            bail!("Project task list is full");
        }
        let id = tasks
            .iter()
            .map(|t| t.id)
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .context("Task IDs exhausted")?;
        tasks.push(Task {
            id,
            text: text.into(),
            done: false,
            depends: vec![],
        });
        save_at(&path, &tasks)?;
        return Ok(Some(format!("Added task {id}: {text}")));
    }
    for prefix in ["/edit-task ", "/depends ", "/unlink-task "] {
        if let Some(raw) = q.strip_prefix(prefix) {
            let (id_raw, value) = raw.split_once(' ').context("Expected task ID and value")?;
            let id: u64 = id_raw.parse().context("Expected a numeric task ID")?;
            if id == 0 {
                bail!("Task IDs start at 1");
            }
            let path = file_at(home, project)?;
            let mut tasks = load_at(&path)?;
            let i = tasks
                .iter()
                .position(|t| t.id == id)
                .context(format!("No task with ID {id}"))?;
            if prefix == "/edit-task " {
                let text = value.trim();
                if text.is_empty() || text.len() > MAX_TEXT || text.chars().any(char::is_control) {
                    bail!("Invalid task text");
                }
                tasks[i].text = text.to_string();
            } else {
                let dep: u64 = value
                    .trim()
                    .parse()
                    .context("Expected prerequisite task ID")?;
                if dep == id || !tasks.iter().any(|t| t.id == dep) {
                    bail!("Invalid prerequisite task ID");
                }
                if prefix == "/unlink-task " {
                    tasks[i].depends.retain(|&x| x != dep);
                    save_at(&path, &tasks)?;
                    return Ok(Some("Prerequisite removed".into()));
                }
                if tasks[i].done {
                    bail!("Reopen the task before adding a prerequisite");
                }
                let mut seen = std::collections::HashSet::new();
                let mut todo = vec![dep];
                while let Some(next) = todo.pop() {
                    if next == id {
                        bail!("Dependency would create a cycle");
                    }
                    if seen.insert(next) {
                        let item = tasks
                            .iter()
                            .find(|t| t.id == next)
                            .context("Missing prerequisite")?;
                        todo.extend(item.depends.iter().copied());
                    }
                }
                if !tasks[i].depends.contains(&dep) {
                    tasks[i].depends.push(dep);
                }
            }
            save_at(&path, &tasks)?;
            return Ok(Some("Task updated".into()));
        }
    }
    for (prefix, action) in [
        ("/done ", "done"),
        ("/reopen ", "reopen"),
        ("/drop ", "drop"),
    ] {
        if let Some(raw) = q.strip_prefix(prefix) {
            let id: u64 = raw.trim().parse().context("Expected a numeric task ID")?;
            if id == 0 {
                bail!("Task IDs start at 1");
            }
            let path = file_at(home, project)?;
            let mut tasks = load_at(&path)?;
            let Some(index) = tasks.iter().position(|t| t.id == id) else {
                bail!("No task with ID {id}");
            };
            match action {
                "done" => {
                    if tasks[index]
                        .depends
                        .iter()
                        .any(|dep| tasks.iter().any(|t| t.id == *dep && !t.done))
                    {
                        bail!("Task has unfinished prerequisites");
                    }
                    tasks[index].done = true
                }
                "reopen" => {
                    if tasks.iter().any(|t| t.done && t.depends.contains(&id)) {
                        bail!("Reopen dependent tasks first");
                    }
                    tasks[index].done = false;
                }
                _ => {
                    if tasks.iter().any(|t| t.depends.contains(&id)) {
                        bail!("Task is a prerequisite for another task");
                    }
                    tasks.remove(index);
                }
            }
            save_at(&path, &tasks)?;
            return Ok(Some(if action == "drop" {
                format!("Dropped task {id}")
            } else {
                format!("Marked task {id} {action}")
            }));
        }
    }
    Ok(None)
}

/// Removes all done tasks from `tasks`, returning how many were removed.
pub(crate) fn clear_done(tasks: &mut Vec<Task>) -> usize {
    let before = tasks.len();
    tasks.retain(|t| !t.done);
    before - tasks.len()
}

/// Return `(id, done, text)` entries for the current project's task list.
pub fn entries() -> Result<Vec<(u64, bool, String)>> {
    let tasks = load_at(&file_at(
        &std::env::current_dir()?,
        &crate::calibrate::home(),
    )?)?;
    Ok(tasks.into_iter().map(|t| (t.id, t.done, t.text)).collect())
}

/// Counts of `(open, done, blocked)` tasks; blocked tasks are open tasks
/// with at least one unfinished prerequisite.
pub fn summary_counts() -> Result<(usize, usize, usize)> {
    summary_counts_at(&std::env::current_dir()?, &crate::calibrate::home())
}
fn summary_counts_at(project: &Path, home: &Path) -> Result<(usize, usize, usize)> {
    let tasks = load_at(&file_at(home, project)?)?;
    let done = tasks.iter().filter(|t| t.done).count();
    let blocked = tasks
        .iter()
        .filter(|t| {
            !t.done
                && t.depends
                    .iter()
                    .any(|dep| tasks.iter().any(|d| d.id == *dep && !d.done))
        })
        .count();
    let open = tasks.iter().filter(|t| !t.done).count();
    Ok((open - blocked, done, blocked))
}

/// Handle project-scoped task commands; unrelated input returns None.
pub fn command(query: &str) -> Result<Option<String>> {
    operate(query, &std::env::current_dir()?, &crate::calibrate::home())
}

/// The lowest-ID open task whose dependencies are all done, if any.
pub fn next_ready() -> Result<Option<(u64, String)>> {
    next_ready_at(&std::env::current_dir()?, &crate::calibrate::home())
}
fn next_ready_at(project: &Path, home: &Path) -> Result<Option<(u64, String)>> {
    let tasks = load_at(&file_at(home, project)?)?;
    Ok(tasks
        .iter()
        .filter(|t| !t.done)
        .filter(|t| {
            t.depends
                .iter()
                .all(|dep| tasks.iter().any(|d| d.id == *dep && d.done))
        })
        .min_by_key(|t| t.id)
        .map(|t| (t.id, t.text.clone())))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prerequisite_graph_checks_every_branch() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let run = |q| operate(q, temp.path(), temp.path());
        for q in [
            "/task a",
            "/task b",
            "/task c",
            "/depends 1 2",
            "/depends 1 3",
            "/edit-task 1 build",
        ] {
            run(q)?;
        }
        assert!(run("/tasks")?.unwrap().contains("build"));
        assert!(run("/tasks")?.unwrap().starts_with("Tasks: "));
        assert!(run("/depends 3 1").is_err());
        assert!(run("/drop 3").is_err());
        run("/done 2")?;
        assert!(run("/done 1").is_err());
        run("/unlink-task 1 3")?;
        run("/drop 3")?;
        run("/done 1")?;
        assert!(run("/reopen 2").is_err());
        Ok(())
    }
    #[test]
    fn task_lifecycle_and_project_isolation() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let home = temp.path().join("private");
        let a = temp.path().join("a");
        let b = temp.path().join("b");
        fs::create_dir_all(&a)?;
        fs::create_dir_all(&b)?;
        assert!(
            operate("/task First", &a, &home)?
                .unwrap()
                .contains("task 1")
        );
        assert!(operate("/tasks", &b, &home)?.unwrap().contains("No tasks"));
        assert!(
            operate("/tasks", &a, &home)?
                .unwrap()
                .contains("1 [open] First")
        );
        assert!(
            operate("/tasks", &a, &home)?
                .unwrap()
                .starts_with("Tasks: 1 open, 0 done, 0 blocked")
        );
        operate("/done 1", &a, &home)?;
        assert!(
            operate("/tasks", &a, &home)?
                .unwrap()
                .contains("1 [done] First")
        );
        operate("/reopen 1", &a, &home)?;
        assert!(
            operate("/tasks", &a, &home)?
                .unwrap()
                .contains("1 [open] First")
        );
        operate("/drop 1", &a, &home)?;
        assert!(operate("/tasks", &a, &home)?.unwrap().contains("No tasks"));
        Ok(())
    }
    #[test]
    fn clear_done_removes_only_done_tasks() -> Result<()> {
        let task = |id, done| Task {
            id,
            text: format!("task {id}"),
            done,
            depends: vec![],
        };
        let mut empty = vec![];
        assert_eq!(clear_done(&mut empty), 0);
        assert!(empty.is_empty());
        let mut none_done = vec![task(1, false), task(2, false)];
        assert_eq!(clear_done(&mut none_done), 0);
        assert_eq!(none_done.len(), 2);
        let mut mixed = vec![task(1, true), task(2, false), task(3, true)];
        assert_eq!(clear_done(&mut mixed), 2);
        assert_eq!(mixed.iter().map(|t| t.id).collect::<Vec<_>>(), vec![2]);
        Ok(())
    }
    #[test]
    fn clear_done_command_reports_removed_count() -> Result<()> {
        let t = tempfile::tempdir()?;
        operate("/task First", t.path(), t.path())?;
        operate("/task Second", t.path(), t.path())?;
        operate("/done 1", t.path(), t.path())?;
        let notice = operate("/clear-done", t.path(), t.path())?.expect("notice");
        assert_eq!(notice, "Removed 1 completed task");
        let tasks = operate("/tasks", t.path(), t.path())?.expect("tasks");
        assert!(tasks.contains("Second"));
        assert!(!tasks.contains("First"));
        Ok(())
    }
    #[test]
    fn rejects_invalid_and_unknown_commands() -> Result<()> {
        let t = tempfile::tempdir()?;
        assert!(operate("/task  bad\ntext", t.path(), t.path()).is_err());
        assert!(operate("/done nope", t.path(), t.path()).is_err());
        assert!(operate("hello", t.path(), t.path())?.is_none());
        Ok(())
    }
    #[test]
    fn next_ready_returns_lowest_ready_task() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let run = |q| operate(q, temp.path(), temp.path());
        run("/task first")?;
        run("/task second")?;
        run("/task third")?;
        run("/depends 2 1")?;
        assert_eq!(
            next_ready_at(temp.path(), temp.path())?,
            Some((1, "first".into()))
        );
        run("/done 1")?;
        assert_eq!(
            next_ready_at(temp.path(), temp.path())?,
            Some((2, "second".into()))
        );
        run("/done 2")?;
        assert_eq!(
            next_ready_at(temp.path(), temp.path())?,
            Some((3, "third".into()))
        );
        run("/done 3")?;
        assert_eq!(next_ready_at(temp.path(), temp.path())?, None);
        Ok(())
    }
    #[test]
    fn summary_counts_covers_empty_blocked_and_mixed_states() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let run = |q| operate(q, temp.path(), temp.path());
        assert_eq!(summary_counts_at(temp.path(), temp.path())?, (0, 0, 0));
        run("/task a")?;
        run("/task b")?;
        run("/depends 2 1")?;
        assert_eq!(summary_counts_at(temp.path(), temp.path())?, (1, 0, 1));
        run("/done 1")?;
        assert_eq!(summary_counts_at(temp.path(), temp.path())?, (1, 1, 0));
        run("/done 2")?;
        assert_eq!(summary_counts_at(temp.path(), temp.path())?, (0, 2, 0));
        Ok(())
    }
}
