use anyhow::Result;
use crossterm::{
    cursor,
    event::{
        self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, KeyEventKind,
        KeyModifiers,
    },
    execute,
    terminal::{self, Clear, ClearType},
};
use serde_json::Value;
use sha2::Digest;
use std::{
    fs,
    io::{self, Write},
    path::PathBuf,
    sync::atomic::AtomicBool,
};

fn session_path(agent: &crate::agent::Agent) -> Result<PathBuf> {
    let root = std::env::current_dir()?;
    let digest = sha2::Sha256::digest(
        root.canonicalize()?
            .to_string_lossy()
            .trim_start_matches(r"\\?\")
            .as_bytes(),
    );
    let name = format!(
        "{}.json",
        digest
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    );
    let dir = crate::calibrate::home();
    let _ = agent;
    Ok(dir.join(name))
}

fn project_root() -> Result<String> {
    Ok(std::env::current_dir()?
        .canonicalize()?
        .to_string_lossy()
        .trim_start_matches(r"\\?\")
        .to_owned())
}
fn save_session(agent: &crate::agent::Agent) -> Result<()> {
    let path = session_path(agent)?;
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir)?;
    let mut history = agent.history.clone();
    loop {
        let data = serde_json::to_vec(
            &serde_json::json!({"model":agent.api.model,"messages":history,"used":agent.used,"root":project_root()?}),
        )?;
        if data.len() <= 8_000_000 {
            let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
            tmp.write_all(&data)?;
            tmp.persist(path)?;
            return Ok(());
        }
        anyhow::ensure!(
            crate::agent::trim_oldest(&mut history),
            "Current turn is too large to save"
        );
    }
}
fn restore_session(agent: &mut crate::agent::Agent) -> Result<usize> {
    let path = session_path(agent)?;
    anyhow::ensure!(
        fs::metadata(&path)?.len() <= 8_000_000,
        "Session exceeds 8 MB"
    );
    let doc: Value = serde_json::from_slice(&fs::read(path)?)?;
    anyhow::ensure!(
        doc["root"]
            .as_str()
            .unwrap_or_default()
            .trim_start_matches(r"\\?\")
            == project_root()?
            && doc["model"] == agent.api.model
            && doc["messages"].is_array(),
        "Session mismatch"
    );
    agent.history = serde_json::from_value(doc["messages"].clone())?;
    agent.used = doc["used"].as_u64().unwrap_or(0) as usize;
    Ok(agent.history.len())
}

/// Interactive crossterm chat loop. Commands are handled locally; other lines
/// are sent to the agent and its events are rendered as they arrive.
pub fn chat(mut agent: crate::agent::Agent, max: usize) -> Result<()> {
    if session_path(&agent)?.exists()
        && let Err(e) = restore_session(&mut agent)
    {
        eprintln!(
            "Could not restore session: {}",
            crate::tools::clean(&e.to_string())
        );
    }
    agent.workspace.audit_path = Some(session_path(&agent)?.with_extension("json.actions.log"));
    let mut out = io::stdout();
    terminal::enable_raw_mode()?;
    execute!(
        out,
        terminal::EnterAlternateScreen,
        EnableBracketedPaste,
        cursor::Hide
    )?;
    let cancel = AtomicBool::new(false);
    let mut line = String::new();
    let mut recall: Vec<String> = Vec::new();
    let mut recall_at = 0usize;
    let result = (|| -> Result<()> {
        execute!(out, Clear(ClearType::All), cursor::MoveTo(0, 0))?;
        writeln!(
            out,
            "◆ LITHOCODE  {} · {}K · {} · /help for commands",
            crate::tools::clean(&agent.api.model),
            agent.budget / 1024,
            agent.mode
        )?;
        out.flush()?;
        loop {
            execute!(out, cursor::Show)?;
            write!(out, "\r\n› {line} ")?;
            out.flush()?;
            match event::read()? {
                Event::Key(key) if key.kind == KeyEventKind::Press => match key.code {
                    KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        if !line.is_empty() {
                            line.clear();
                        } else {
                            break;
                        }
                    }
                    KeyCode::Char('d')
                        if key.modifiers.contains(KeyModifiers::CONTROL) && line.is_empty() =>
                    {
                        break;
                    }
                    KeyCode::Enter => {
                        let query = std::mem::take(&mut line).trim().to_owned();
                        if query.is_empty() {
                            continue;
                        }
                        if query == "/exit" || query == "/quit" {
                            break;
                        }
                        recall.push(query.clone());
                        recall_at = recall.len();
                        if query == "/help" {
                            writeln!(
                                out,
                                "\r\n/context 16|32|64|128  /mode fast|low|high  /tools none|read|ask|auto  /save /resume /diff /bench /default /status  /clear  /undo  /exit"
                            )?;
                            continue;
                        }
                        if let Some(arg) = query.strip_prefix("/context ") {
                            let n: usize = arg.trim_end_matches('K').parse().unwrap_or(0);
                            if ![16, 32, 64, 128].contains(&n) || n * 1024 > agent.api.capacity {
                                writeln!(out, "\r\nUnsupported context")?;
                            } else {
                                agent.budget = n * 1024;
                            }
                            continue;
                        }
                        if let Some(arg) = query.strip_prefix("/mode ") {
                            if !["fast", "low", "high"].contains(&arg) {
                                writeln!(out, "\r\nChoose fast, low or high")?;
                            } else {
                                agent.mode = arg.to_owned();
                            }
                            continue;
                        }
                        if query == "/status" {
                            writeln!(
                                out,
                                "\r\n{} · {} context · {} used / {} budget · {} messages · tools {}",
                                crate::tools::clean(&agent.api.model),
                                agent.api.capacity,
                                agent.used,
                                agent.budget,
                                agent.history.len(),
                                agent.workspace.access
                            )?;
                            continue;
                        }
                        if let Some(arg) = query.strip_prefix("/tools") {
                            let next = arg.trim();
                            let next = if next.is_empty() {
                                if agent.workspace.access == "read" {
                                    "none"
                                } else {
                                    "read"
                                }
                            } else {
                                next
                            };
                            if ["none", "read", "ask", "auto"].contains(&next) {
                                agent.workspace.access = next.to_owned();
                                writeln!(out, "\r\nTools: {next}")?;
                            } else {
                                writeln!(out, "\r\nChoose none, read, ask or auto")?;
                            }
                            continue;
                        }
                        if query == "/diff" {
                            writeln!(out, "\r\n{}", agent.workspace.diff())?;
                            continue;
                        }
                        if query == "/bench" {
                            cancel.store(false, std::sync::atomic::Ordering::Relaxed);
                            if let Err(e) = crate::calibrate::calibrate(&agent.api, &cancel, |s| {
                                println!("\r\n{}", crate::tools::clean(s))
                            }) {
                                writeln!(out, "\r\n{e}")?;
                            }
                            continue;
                        }
                        if query == "/default" {
                            let mut settings = crate::calibrate::load()?;
                            settings.budget = Some(agent.budget / 1024);
                            crate::calibrate::save(&settings)?;
                            writeln!(out, "\r\nDefault saved")?;
                            continue;
                        }
                        if query == "/clear" {
                            agent.clear();
                            save_session(&agent)?;
                            writeln!(out, "\r\nConversation cleared")?;
                            continue;
                        }
                        if query == "/undo" {
                            writeln!(out, "\r\n{}", agent.workspace.undo(&mut approve)?)?;
                            continue;
                        }
                        if query == "/save" {
                            save_session(&agent)?;
                            writeln!(out, "\r\nSaved local session")?;
                            continue;
                        }
                        if query == "/resume" {
                            match restore_session(&mut agent) {
                                Ok(n) => writeln!(out, "\r\nResumed {n} messages")?,
                                Err(e) => {
                                    writeln!(out, "\r\n{}", crate::tools::clean(&e.to_string()))?
                                }
                            }
                            continue;
                        }
                        if query.starts_with('/') {
                            writeln!(out, "\r\nUnknown command. Use /help")?;
                            continue;
                        }
                        writeln!(out, "\r\n› {query}")?;
                        out.flush()?;

                        cancel.store(false, std::sync::atomic::Ordering::Relaxed);
                        let mut render = |kind: &str, p: Value| {
                            if event::poll(std::time::Duration::ZERO).unwrap_or(false)
                                && let Ok(Event::Key(key)) = event::read()
                                && key.code == KeyCode::Char('c')
                                && key.modifiers.contains(KeyModifiers::CONTROL)
                            {
                                cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                            }

                            match kind {
                                "text" => {
                                    if let Some(s) =
                                        p.as_str().or_else(|| p.get("text").and_then(Value::as_str))
                                    {
                                        let _ = write!(out, "{}", crate::tools::clean(s));
                                    }
                                }
                                "status" => {
                                    if let Some(s) = p
                                        .as_str()
                                        .or_else(|| p.get("status").and_then(Value::as_str))
                                    {
                                        let _ = write!(out, "\r\n[{}]\r\n", crate::tools::clean(s));
                                    }
                                }
                                "tool" => {
                                    let _ = write!(out, "\r\n[tool {}]\r\n", p);
                                }
                                _ => (),
                            }
                            let _ = out.flush();
                        };
                        if let Err(e) = agent.turn(&query, max, &cancel, &mut render, &mut approve)
                        {
                            writeln!(out, "\r\n{}", crate::tools::clean(&e.to_string()))?;
                        }
                        if !agent.history.is_empty() {
                            save_session(&agent)?;
                        }
                        writeln!(out, "\r\n")?;
                    }
                    KeyCode::Tab => {
                        let choices: Vec<_> = crate::calibrate::PRESETS
                            .into_iter()
                            .map(|k| k * 1024)
                            .filter(|n| *n <= agent.api.capacity)
                            .collect();
                        agent.budget = choices
                            .iter()
                            .copied()
                            .find(|n| *n > agent.budget)
                            .unwrap_or(choices[0]);
                        writeln!(out, "\r\n{}K context", agent.budget / 1024)?;
                    }
                    KeyCode::Backspace => {
                        line.pop();
                    }
                    KeyCode::Up if !recall.is_empty() => {
                        recall_at = recall_at.saturating_sub(1);
                        line = recall[recall_at].clone();
                    }
                    KeyCode::Down if recall_at < recall.len() => {
                        recall_at += 1;
                        line = recall.get(recall_at).cloned().unwrap_or_default();
                    }
                    KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                        line.push(c)
                    }
                    _ => {}
                },
                Event::Paste(s) => line.push_str(&crate::tools::clean(&s)),
                Event::Resize(_, _) => execute!(out, Clear(ClearType::All), cursor::MoveTo(0, 0))?,
                _ => {}
            }
        }
        Ok(())
    })();
    execute!(
        out,
        cursor::Show,
        DisableBracketedPaste,
        terminal::LeaveAlternateScreen
    )?;
    terminal::disable_raw_mode()?;
    result
}

fn approve(preview: &str) -> bool {
    let mut out = io::stdout();
    if write!(
        out,
        "\r\n{}\r\nApprove? [y/N] ",
        crate::tools::clean(preview)
    )
    .and_then(|_| out.flush())
    .is_err()
    {
        return false;
    }
    loop {
        match event::read() {
            Ok(Event::Key(k)) if k.kind == KeyEventKind::Press => {
                return matches!(k.code, KeyCode::Char('y' | 'Y'));
            }
            Ok(Event::Key(_)) => continue,
            _ => return false,
        }
    }
}
