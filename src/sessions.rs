use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{fs, path::PathBuf};

#[derive(Serialize, Deserialize)]
struct Snapshot {
    #[serde(default)]
    version: Option<u32>,
    root: String,
    model: String,
    used: usize,
    messages: Vec<Value>,
}

fn root_hash() -> Result<(String, String)> {
    let root = std::fs::canonicalize(std::env::current_dir()?)?
        .to_string_lossy()
        .into_owned();
    let hash = Sha256::digest(root.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Ok((root, hash))
}
fn valid_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}
fn dir() -> PathBuf {
    crate::calibrate::session_cache_dir()
}
fn path(name: &str) -> Result<PathBuf> {
    if !valid_name(name) {
        bail!("Session name must use 1–64 letters, numbers, '-' or '_' ")
    }
    Ok(dir().join(root_hash()?.1).join(format!("{name}.json")))
}
fn snapshot(agent: &crate::agent::Agent) -> Result<Snapshot> {
    Ok(Snapshot {
        root: root_hash()?.0,
        version: Some(1),
        model: agent.api.model.clone(),
        used: agent.used,
        messages: agent.history.clone(),
    })
}
fn write_private(path: &std::path::Path, data: &[u8]) -> Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| anyhow!("Invalid session path"))?;
    fs::create_dir_all(parent)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(parent, fs::Permissions::from_mode(0o700))?;
    }
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    std::io::Write::write_all(&mut tmp, data)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    Ok(())
}
fn save(agent: &crate::agent::Agent, name: &str) -> Result<()> {
    let data = serde_json::to_vec(&snapshot(agent)?)?;
    anyhow::ensure!(data.len() <= 32_000_000, "Session exceeds 32 MB");
    write_private(&path(name)?, &data)
}
fn load(agent: &mut crate::agent::Agent, name: &str) -> Result<usize> {
    restore(agent, &path(name)?)
}

pub(crate) fn restore(agent: &mut crate::agent::Agent, file: &std::path::Path) -> Result<usize> {
    use std::io::Read;
    let mut data = Vec::new();
    fs::File::open(file)?
        .take(32_000_001)
        .read_to_end(&mut data)?;
    anyhow::ensure!(data.len() <= 32_000_000, "Session exceeds 32 MB");
    let d = decode(&data, &root_hash()?.0, &agent.api.model)?;
    agent.history = d.messages;
    agent.used = d.used;
    Ok(agent.history.len())
}

fn decode(data: &[u8], root: &str, model: &str) -> Result<Snapshot> {
    let d: Snapshot = serde_json::from_slice(data)?;
    anyhow::ensure!(
        matches!(d.version, None | Some(1)),
        "Unsupported session version"
    );
    anyhow::ensure!(
        d.root.trim_start_matches(r"\\?\") == root.trim_start_matches(r"\\?\") && d.model == model,
        "Session project or model mismatch"
    );
    validate_messages(&d.messages)?;
    Ok(d)
}

fn validate_messages(messages: &[Value]) -> Result<()> {
    use anyhow::ensure;
    use std::collections::HashSet;
    let mut pending = HashSet::new();
    for (index, message) in messages.iter().enumerate() {
        let user = index % 2 == 0;
        ensure!(
            message["role"] == if user { "user" } else { "assistant" },
            "Unexpected session role"
        );
        let results = !pending.is_empty();
        let content = &message["content"];
        if content.is_string() {
            ensure!(!results, "Missing tool results");
            continue;
        }
        let blocks = content.as_array().context("Invalid session content")?;
        ensure!(!blocks.is_empty(), "Empty session content");
        for block in blocks {
            match block["type"].as_str() {
                Some("tool_use") if !user => {
                    let id = block["id"].as_str().context("Missing tool id")?;
                    ensure!(
                        !id.is_empty() && pending.insert(id),
                        "Duplicate or empty tool id"
                    );
                }
                Some("tool_result") if user && results => {
                    let id = block["tool_use_id"].as_str().context("Missing result id")?;
                    ensure!(pending.remove(id), "Unmatched tool result");
                }
                Some("text") if !results && block["text"].is_string() => (),
                Some("image") if user && !results => (),
                _ => anyhow::bail!("Unexpected session block"),
            }
        }
        ensure!(!user || pending.is_empty(), "Missing tool results");
    }
    ensure!(
        messages.len().is_multiple_of(2) && pending.is_empty(),
        "Interrupted turn in session"
    );
    Ok(())
}
fn text_content(v: &Value) -> String {
    if let Some(s) = v.as_str() {
        return s.to_owned();
    }
    if let Some(a) = v.as_array() {
        return a
            .iter()
            .map(|b| {
                if b["type"] == "text" {
                    b["text"].as_str().unwrap_or("").to_owned()
                } else if b["type"] == "image" {
                    "[image omitted]".to_owned()
                } else {
                    String::new()
                }
            })
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
    }
    String::new()
}
fn export(agent: &crate::agent::Agent) -> String {
    let mut out = String::from("# Lithocode session\n\n");
    for m in &agent.history {
        let role = m["role"].as_str().unwrap_or("message");
        out.push_str(&format!(
            "## {}\n\n{}\n\n",
            if role == "assistant" {
                "Assistant"
            } else {
                "User"
            },
            text_content(&m["content"])
        ));
    }
    out
}
pub(crate) fn names() -> Result<Vec<String>> {
    let d = dir().join(root_hash()?.1);
    if !d.exists() {
        return Ok(vec![]);
    }
    let mut names = fs::read_dir(d)?
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| e.path().file_stem()?.to_str().map(str::to_owned))
        .filter(|name| valid_name(name))
        .collect::<Vec<_>>();
    names.sort();
    Ok(names)
}
fn list() -> Result<String> {
    let names = names()?;
    Ok(if names.is_empty() {
        "No saved sessions.".into()
    } else {
        names.join("\n")
    })
}

fn latest_at(d: &std::path::Path) -> Option<String> {
    if !d.exists() {
        return None;
    }
    fs::read_dir(d)
        .ok()?
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| {
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext != "json") {
                return None;
            }
            let name = path.file_stem()?.to_str()?.to_owned();
            if !valid_name(&name) {
                return None;
            }
            let modified = entry.metadata().ok()?.modified().ok()?;
            Some((name, modified))
        })
        .max_by(|(a_name, a_time), (b_name, b_time)| {
            a_time.cmp(b_time).then_with(|| a_name.cmp(b_name))
        })
        .map(|(name, _)| name)
}

/// Return the most recently modified named session in this workspace.
pub fn latest_name() -> Result<Option<String>> {
    Ok(latest_at(&dir().join(root_hash()?.1)))
}

/// Resume a named workspace session, or the most recent named session when
/// `name` is None or empty. Returns `(session name, message count)`.
pub fn resume(agent: &mut crate::agent::Agent, name: Option<&str>) -> Result<(String, usize)> {
    let target = match name.map(str::trim).filter(|n| !n.is_empty()) {
        Some(name) => name.to_owned(),
        None => latest_name()?.context("No saved workspace session to resume")?,
    };
    let count = load(agent, &target)?;
    Ok((target, count))
}

/// Delete a named session from the cache. Returns a human-readable message.
pub fn delete(name: &str) -> Result<String> {
    anyhow::ensure!(!name.is_empty(), "Usage: /delete NAME");
    let file = path(name)?;
    if !file.exists() {
        anyhow::bail!("No session named '{name}'");
    }
    fs::remove_file(&file)?;
    // Also remove any sidecar files (actions log, draft, markdown export).
    let stem = file.with_extension("");
    for ext in ["json.actions.log", "draft.txt", "md"] {
        let side = stem.with_extension(ext);
        let _ = fs::remove_file(side);
    }
    Ok(format!("Deleted session '{name}'."))
}

/// Handle `/sessions`, `/save [name]`, `/load name`, `/branch name`,
/// `/search query`, `/export`, and `/compact turns`. Returns None otherwise.
pub fn command(agent: &mut crate::agent::Agent, query: &str) -> Result<Option<String>> {
    let mut words = query.splitn(2, char::is_whitespace);
    let cmd = words.next().unwrap_or("");
    let arg = words.next().unwrap_or("").trim();
    let answer = match cmd {
        "/sessions" => Some(list()?),
        "/delete" => {
            if arg.is_empty() {
                bail!("Usage: /delete NAME")
            }
            Some(delete(arg)?)
        }
        "/save" => {
            let n = if arg.is_empty() { "default" } else { arg };
            save(agent, n)?;
            Some(format!("Saved session '{n}'."))
        }
        "/load" => {
            if arg.is_empty() {
                bail!("Usage: /load NAME")
            }
            Some(format!(
                "Loaded {} messages from '{arg}'.",
                load(agent, arg)?
            ))
        }
        "/branch" => {
            if arg.is_empty() {
                bail!("Usage: /branch NAME")
            }
            save(agent, arg)?;
            Some(format!(
                "Created branch '{arg}' from the current conversation."
            ))
        }
        "/search" => {
            if arg.is_empty() {
                bail!("Usage: /search TEXT")
            }
            let needle = arg.to_lowercase();
            let hits = agent
                .history
                .iter()
                .enumerate()
                .filter_map(|(i, m)| {
                    let t = text_content(&m["content"]);
                    t.to_lowercase().contains(&needle).then(|| {
                        format!(
                            "{} {}: {}",
                            i + 1,
                            m["role"].as_str().unwrap_or("message"),
                            t.lines()
                                .next()
                                .unwrap_or("")
                                .chars()
                                .take(180)
                                .collect::<String>()
                        )
                    })
                })
                .collect::<Vec<_>>();
            Some(if hits.is_empty() {
                "No matching messages.".into()
            } else {
                hits.join("\n")
            })
        }
        "/export" => {
            let name = if arg.is_empty() { "transcript" } else { arg };
            let output = path(name)?.with_extension("md");
            write_private(&output, export(agent).as_bytes())?;
            Some(format!("Exported {}", output.display()))
        }

        "/copy" => {
            let answer = agent
                .history
                .iter()
                .rev()
                .filter(|m| m["role"] == "assistant")
                .map(|m| text_content(&m["content"]))
                .find(|s| !s.trim().is_empty())
                .context("No assistant text to copy")?;
            arboard::Clipboard::new()?.set_text(answer)?;
            Some("Copied last assistant reply.".into())
        }
        "/rewind" => {
            let turns = if arg.is_empty() {
                1
            } else {
                arg.parse::<usize>().context("Usage: /rewind [turns]")?
            };
            anyhow::ensure!(turns > 0, "Choose a positive turn count");
            let i = agent
                .history
                .iter()
                .enumerate()
                .rev()
                .filter(|(_, m)| {
                    m["role"] == "user"
                        && (m["content"].is_string()
                            || matches!(m["content"][0]["type"].as_str(), Some("image" | "text")))
                })
                .nth(turns - 1)
                .map(|(i, _)| i)
                .context("Not enough turns")?;
            agent.history.truncate(i);
            agent.used = 0;
            Some(format!(
                "Removed {turns} conversation turn(s). Workspace files are unchanged."
            ))
        }
        "/skills" => Some(crate::prompts::list()?),
        "/instructions" => {
            if arg == "off" {
                agent.instructions = None;
                Some("Instructions cleared.".into())
            } else if arg == "auto" {
                agent.instructions = crate::prompts::default_instructions(agent.workspace.root())?;
                Some(match &agent.instructions {
                    Some(_) => "Reloaded default project instructions.".into(),
                    None => "No AGENTS.md or CLAUDE.md found in the workspace root.".into(),
                })
            } else if arg.is_empty() {
                Some(
                    agent
                        .instructions
                        .clone()
                        .unwrap_or_else(|| "No instruction file loaded.".into()),
                )
            } else {
                agent.instructions = Some(crate::prompts::instructions(std::path::Path::new(arg))?);
                Some("Loaded trusted instructions for this session.".into())
            }
        }
        "/compact" => {
            let n: usize = arg.parse().context("Usage: /compact TURNS")?;
            if n == 0 {
                bail!("Keep at least one turn")
            }
            let starts = agent
                .history
                .iter()
                .enumerate()
                .filter(|(_, m)| {
                    m["role"] == "user"
                        && (m["content"].is_string()
                            || matches!(m["content"][0]["type"].as_str(), Some("image" | "text")))
                })
                .map(|(i, _)| i)
                .collect::<Vec<_>>();
            if starts.len() > n {
                let cut = starts[starts.len() - n];
                agent.history.drain(..cut);
                agent.used = 0;
            }
            Some(format!(
                "Kept the last {} complete turns ({} messages).",
                n,
                agent.history.len()
            ))
        }
        _ => None,
    };
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::*;
    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    #[test]
    fn interrupted_write_recovers_last_checkpoint_without_replaying_tools() -> Result<()> {
        use serde_json::json;
        let tmp = tempfile::tempdir()?;
        let mut agent = crate::agent::Agent::new(
            crate::api::Basalt::new()?,
            crate::tools::Workspace::new(tmp.path().into(), "ask".into())?,
            16384,
            "fast".into(),
        );
        agent.history = vec![
            json!({"role":"user","content":"first"}),
            json!({"role":"assistant","content":"done"}),
        ];
        agent.used = 42;
        let file = tmp.path().join("last.json");
        let mut doc = snapshot(&agent)?;
        write_private(&file, &serde_json::to_vec(&doc)?)?;
        let input = json!({"path":"note.txt","content":"written once"});
        agent.workspace.run(
            "create_file",
            &input,
            &mut |_| true,
            &std::sync::atomic::AtomicBool::new(false),
        )?;
        agent.clear();
        assert_eq!(restore(&mut agent, &file)?, 2);
        let good = agent.history.clone();
        doc.messages
            .push(json!({"role":"user","content":"create file"}));
        doc.messages.push(json!({"role":"assistant","content":[{"type":"tool_use","id":"x","name":"create_file","input":input}]}));
        doc.used = 77;
        write_private(&file, &serde_json::to_vec(&doc)?)?;
        fs::write(tmp.path().join("note.txt"), "manual edit")?;
        assert!(restore(&mut agent, &file).is_err());
        assert_eq!(agent.history, good);
        assert_eq!(agent.used, 42);
        assert_eq!(
            fs::read_to_string(tmp.path().join("note.txt"))?,
            "manual edit"
        );
        Ok(())
    }
    #[test]
    fn restores_legacy_and_rejects_unfinished_or_mismatched_turns() {
        use serde_json::json;
        let mut doc = json!({"model":"local","root":"project","messages":[],"used":0});
        let check = |v: &Value| decode(&serde_json::to_vec(v).unwrap(), "project", "local").is_ok();
        assert!(check(&doc));
        doc["messages"] = json!([
           {"role":"user","content":"question"},
           {"role":"assistant","content":[{"type":"tool_use","id":"t","name":"read","input":{}}]},
           {"role":"user","content":[{"type":"tool_result","tool_use_id":"t","content":"answer"}]},
           {"role":"assistant","content":[{"type":"text","text":"done"}]}
        ]);
        assert!(check(&doc));
        doc["version"] = json!(2);
        assert!(!check(&doc));
        doc["version"] = json!(1);
        assert!(check(&doc));
        doc["messages"][2]["content"][0]["tool_use_id"] = json!("other");
        assert!(!check(&doc));
        doc["messages"].as_array_mut().unwrap().truncate(2);
        assert!(!check(&doc));
        assert!(decode(b"{", "project", "local").is_err());
    }
    #[test]
    fn session_names_are_confined() {
        assert!(valid_name("work_2"));
        assert!(!valid_name("../x"));
        assert!(!valid_name(""));
        assert!(!valid_name("has space"));
    }
    #[test]
    fn delete_removes_named_session_and_sidecars() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        // Use a serial guard so env mutation is safe in tests.
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let original = std::env::var_os("LITHO_HOME");
        // SAFETY: single-threaded test with mutex guard.
        unsafe { std::env::set_var("LITHO_HOME", tmp.path()) };
        let result = (|| -> Result<()> {
            let dir = dir().join(root_hash()?.1);
            fs::create_dir_all(&dir)?;
            let file = dir.join("work.json");
            fs::write(&file, b"{}")?;
            fs::write(dir.join("work.json.actions.log"), b"log")?;
            fs::write(dir.join("work.draft.txt"), b"draft")?;
            fs::write(dir.join("work.md"), b"# export")?;
            let msg = delete("work")?;
            assert!(msg.contains("Deleted"));
            assert!(!file.exists());
            assert!(!dir.join("work.json.actions.log").exists());
            assert!(!dir.join("work.draft.txt").exists());
            assert!(!dir.join("work.md").exists());
            assert!(delete("work").is_err());
            Ok(())
        })();
        // Restore env.
        unsafe {
            match original {
                Some(v) => std::env::set_var("LITHO_HOME", v),
                None => std::env::remove_var("LITHO_HOME"),
            }
        }
        result
    }
    #[test]
    fn resume_loads_named_or_latest_saved_session() -> Result<()> {
        use serde_json::json;
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::tempdir()?;
        let original = std::env::var_os("LITHO_HOME");
        // SAFETY: single-threaded test with the shared env mutex held.
        unsafe { std::env::set_var("LITHO_HOME", tmp.path()) };
        let result = (|| -> Result<()> {
            let mut agent = crate::agent::Agent::new(
                crate::api::Basalt::new()?,
                crate::tools::Workspace::new(tmp.path().into(), "ask".into())?,
                16384,
                "fast".into(),
            );
            agent.history = vec![
                json!({"role":"user","content":"first"}),
                json!({"role":"assistant","content":"done"}),
            ];
            save(&agent, "alpha")?;
            std::thread::sleep(std::time::Duration::from_millis(25));
            agent
                .history
                .push(json!({"role":"user","content":"second"}));
            agent
                .history
                .push(json!({"role":"assistant","content":"done"}));
            save(&agent, "beta")?;
            assert_eq!(latest_name()?.as_deref(), Some("beta"));
            let mut latest = crate::agent::Agent::new(
                crate::api::Basalt::new()?,
                crate::tools::Workspace::new(tmp.path().into(), "ask".into())?,
                16384,
                "fast".into(),
            );
            assert_eq!(resume(&mut latest, None)?, ("beta".into(), 4));
            let mut named = crate::agent::Agent::new(
                crate::api::Basalt::new()?,
                crate::tools::Workspace::new(tmp.path().into(), "ask".into())?,
                16384,
                "fast".into(),
            );
            assert_eq!(resume(&mut named, Some("alpha"))?, ("alpha".into(), 2));
            assert_eq!(resume(&mut named, Some("  "))?, ("beta".into(), 4));
            assert!(resume(&mut named, Some("missing")).is_err());
            Ok(())
        })();
        // Restore env.
        unsafe {
            match original {
                Some(v) => std::env::set_var("LITHO_HOME", v),
                None => std::env::remove_var("LITHO_HOME"),
            }
        }
        result
    }
    #[test]
    fn export_redacts_images() {
        let a = serde_json::json!({"role":"user","content":[{"type":"text","text":"hello"},{"type":"image","source":{"data":"secret"}}]});
        assert!(text_content(&a["content"]).contains("[image omitted]"));
        assert!(!export_messages(&[a]).contains("secret"));
    }
    fn export_messages(m: &[Value]) -> String {
        let mut s = String::new();
        for x in m {
            s.push_str(&text_content(&x["content"]));
        }
        s
    }
}
