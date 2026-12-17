use anyhow::{Context, Result, bail};
use std::{
    env,
    path::PathBuf,
    process::{Command, Stdio},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Vendor {
    Codex,
    Claude,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Interactive,
    Login,
    Status,
    Ask,
}

fn parse(args: &[String]) -> Result<(Vendor, Action)> {
    let Some(v) = args.first().map(String::as_str) else {
        bail!("Usage: litho cloud <codex|claude> [--login|--status|--ask]")
    };
    let vendor = match v {
        "codex" => Vendor::Codex,
        "claude" => Vendor::Claude,
        _ => bail!("Cloud provider must be codex or claude"),
    };
    if args.len() > 2 {
        bail!("Unexpected cloud arguments")
    }
    let action = match args.get(1).map(String::as_str) {
        None => Action::Interactive,
        Some("--login") => Action::Login,
        Some("--status") => Action::Status,
        Some("--ask") => Action::Ask,
        Some(_) => bail!("Supported options: --login, --status, --ask"),
    };
    Ok((vendor, action))
}
fn cli_name(v: Vendor) -> &'static str {
    match v {
        Vendor::Codex => {
            if cfg!(windows) {
                "codex.exe"
            } else {
                "codex"
            }
        }
        Vendor::Claude => {
            if cfg!(windows) {
                "claude.exe"
            } else {
                "claude"
            }
        }
    }
}

/// Resolve only absolute executables found in PATH, skipping relative entries and the current workspace.
fn resolve(v: Vendor) -> Result<PathBuf> {
    let cwd = env::current_dir()?.canonicalize()?;
    let path = env::var_os("PATH").unwrap_or_default();
    let paths = env::split_paths(&path);
    for entry in paths {
        if !entry.is_absolute() {
            continue;
        }
        let entry = match entry.canonicalize() {
            Ok(p) => p,
            Err(_) => continue,
        };
        if entry.starts_with(&cwd) {
            continue;
        }
        let mut candidates = vec![entry.join(cli_name(v))];
        if v == Vendor::Claude {
            candidates.push(
                entry
                    .join("node_modules")
                    .join("@anthropic-ai")
                    .join("claude-code")
                    .join("bin")
                    .join("claude.exe"),
            );
        }
        for candidate in candidates {
            if candidate.is_file()
                && let Ok(real) = candidate.canonicalize()
                && real.is_absolute()
                && !real.starts_with(&cwd)
            {
                return Ok(real);
            }
        }
    }
    bail!(
        "{} CLI was not found in an absolute PATH directory",
        match v {
            Vendor::Codex => "Codex",
            Vendor::Claude => "Claude",
        }
    )
}
fn command_args(v: Vendor, a: Action) -> Vec<&'static str> {
    match (v, a) {
        (Vendor::Codex, Action::Interactive) => vec![],
        (Vendor::Codex, Action::Login) => vec!["login"],
        (Vendor::Codex, Action::Status) => vec!["login", "status"],
        (Vendor::Codex, Action::Ask) => vec!["exec", "--ephemeral", "--sandbox", "read-only", "-"],
        (Vendor::Claude, Action::Interactive) => vec![],
        (Vendor::Claude, Action::Login) => vec!["auth", "login"],
        (Vendor::Claude, Action::Status) => vec!["auth", "status"],
        (Vendor::Claude, Action::Ask) => vec![
            "-p",
            "--permission-mode",
            "plan",
            "--tools",
            "Read,Grep,Glob",
            "--no-session-persistence",
        ],
    }
}

/// Launch an installed official Codex or Claude CLI. `args` excludes `litho cloud`.
pub fn run(args: Vec<String>) -> Result<()> {
    let (vendor, action) = parse(&args)?;
    let exe = resolve(vendor)?;
    let mut child = Command::new(exe)
        .args(command_args(vendor, action))
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .context("Could not start cloud CLI")?;
    let status = child.wait()?;
    if !status.success() {
        bail!("Cloud CLI exited with {status}")
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }
    #[test]
    fn mappings_match_vendor_clis() {
        assert_eq!(
            parse(&s(&["codex", "--ask"])).unwrap(),
            (Vendor::Codex, Action::Ask)
        );
        assert_eq!(
            command_args(Vendor::Codex, Action::Ask),
            ["exec", "--ephemeral", "--sandbox", "read-only", "-"]
        );
        assert_eq!(
            command_args(Vendor::Claude, Action::Ask),
            [
                "-p",
                "--permission-mode",
                "plan",
                "--tools",
                "Read,Grep,Glob",
                "--no-session-persistence"
            ]
        );
        assert_eq!(command_args(Vendor::Codex, Action::Login), ["login"]);
        assert_eq!(
            command_args(Vendor::Claude, Action::Status),
            ["auth", "status"]
        );
    }
    #[test]
    fn rejects_unsupported_arguments() {
        assert!(parse(&s(&[])).is_err());
        assert!(parse(&s(&["gpt"])).is_err());
        assert!(parse(&s(&["codex", "--resume"])).is_err());
        assert!(parse(&s(&["claude", "--ask", "unexpected"])).is_err());
    }
}
