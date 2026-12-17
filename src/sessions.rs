use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{fs, path::PathBuf};

#[derive(Serialize, Deserialize)]
struct Snapshot {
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
    crate::calibrate::home().join("sessions")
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
    write_private(&path(name)?, &serde_json::to_vec(&snapshot(agent)?)?)
}
fn load(agent: &mut crate::agent::Agent, name: &str) -> Result<usize> {
    let d: Snapshot = serde_json::from_slice(&fs::read(path(name)?)?)?;
    anyhow::ensure!(
        d.root == root_hash()?.0 && d.model == agent.api.model,
        "Session project or model mismatch"
    );
    agent.history = d.messages;
    agent.used = d.used;
    Ok(agent.history.len())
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

/// Handle `/sessions`, `/save [name]`, `/load name`, `/branch name`,
/// `/search query`, `/export`, and `/compact turns`. Returns None otherwise.
pub fn command(agent: &mut crate::agent::Agent, query: &str) -> Result<Option<String>> {
    let mut words = query.splitn(2, char::is_whitespace);
    let cmd = words.next().unwrap_or("");
    let arg = words.next().unwrap_or("").trim();
    let answer = match cmd {
        "/sessions" => Some(list()?),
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
    #[test]
    fn session_names_are_confined() {
        assert!(valid_name("work_2"));
        assert!(!valid_name("../x"));
        assert!(!valid_name(""));
        assert!(!valid_name("has space"));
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
