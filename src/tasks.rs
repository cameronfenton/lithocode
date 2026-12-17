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
struct Task {
    id: u64,
    text: String,
    done: bool,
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
        return Ok(Some(
            tasks
                .iter()
                .map(|t| {
                    format!(
                        "{} [{}] {}",
                        t.id,
                        if t.done { "done" } else { "open" },
                        t.text
                    )
                })
                .collect::<Vec<_>>()
                .join("\n"),
        ));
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
        });
        save_at(&path, &tasks)?;
        return Ok(Some(format!("Added task {id}: {text}")));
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
                "done" => tasks[index].done = true,
                "reopen" => tasks[index].done = false,
                _ => {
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

/// Handle project-scoped task commands; unrelated input returns None.
pub fn command(query: &str) -> Result<Option<String>> {
    operate(query, &std::env::current_dir()?, &crate::calibrate::home())
}

#[cfg(test)]
mod tests {
    use super::*;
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
    fn rejects_invalid_and_unknown_commands() -> Result<()> {
        let t = tempfile::tempdir()?;
        assert!(operate("/task  bad\ntext", t.path(), t.path()).is_err());
        assert!(operate("/done nope", t.path(), t.path()).is_err());
        assert!(operate("hello", t.path(), t.path())?.is_none());
        Ok(())
    }
}
