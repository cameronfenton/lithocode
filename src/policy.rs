use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::{collections::HashSet, fs, path::Path};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Policy {
    denied_tools: HashSet<String>,
    denied_paths: Vec<String>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Config {
    #[serde(default)]
    deny_tools: Vec<String>,
    #[serde(default)]
    deny_paths: Vec<String>,
    #[serde(default)]
    projects: std::collections::BTreeMap<String, Denies>,
}
#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Denies {
    #[serde(default)]
    deny_tools: Vec<String>,
    #[serde(default)]
    deny_paths: Vec<String>,
}

fn normalize_project(path: &Path) -> Result<String> {
    if !path.is_absolute() {
        bail!("Project override keys must be absolute canonical paths");
    }
    let canonical = fs::canonicalize(path)
        .with_context(|| format!("Invalid project override path: {}", path.display()))?;
    let mut s = canonical.to_string_lossy().replace('\\', "/");
    while s.len() > 1 && s.ends_with('/') {
        s.pop();
    }
    #[cfg(windows)]
    {
        s = s.to_lowercase();
    }
    Ok(s)
}

fn normalize_relative(raw: &str) -> Result<String> {
    if raw.is_empty() || raw.contains('\0') || raw.contains(':') || raw.starts_with(['/', '\\']) {
        bail!("Deny paths must be nonempty project-relative paths");
    }
    let normalized = raw.replace('\\', "/");
    let mut parts = Vec::new();
    for part in normalized.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            bail!("Invalid deny path: {raw}");
        }
        parts.push(part);
    }
    let result = parts.join("/");
    #[cfg(windows)]
    let result = result.to_lowercase();
    Ok(result)
}
fn normalize_tool(tool: &str) -> Result<String> {
    if tool.is_empty() || tool.trim() != tool || tool.chars().any(char::is_control) {
        bail!("Invalid denied tool name");
    }
    #[cfg(windows)]
    {
        Ok(tool.to_lowercase())
    }
    #[cfg(not(windows))]
    {
        Ok(tool.to_owned())
    }
}
fn collect_denies(tools: &[String], paths: &[String], out: &mut Policy) -> Result<()> {
    for tool in tools {
        out.denied_tools.insert(normalize_tool(tool)?);
    }
    for path in paths {
        out.denied_paths.push(normalize_relative(path)?);
    }
    Ok(())
}
fn parse_config(bytes: &[u8], root: &Path) -> Result<Policy> {
    let config: Config = serde_json::from_slice(bytes).context("Invalid local policy.json")?;
    let mut policy = Policy::default();
    collect_denies(&config.deny_tools, &config.deny_paths, &mut policy)?;
    let current = normalize_project(root)?;
    for (project, denies) in config.projects {
        let key = normalize_project(Path::new(&project))?;
        if key == current {
            collect_denies(&denies.deny_tools, &denies.deny_paths, &mut policy)?;
        }
    }
    Ok(policy)
}

impl Policy {
    /// Load user-local policy.json and apply its global and matching project denials.
    /// Missing policy files mean no additional denials; malformed files return an error.
    pub fn load(root: &Path) -> Result<Self> {
        let root = fs::canonicalize(root).context("Cannot resolve project root for policy")?;
        let path = crate::calibrate::home().join("policy.json");
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e).context("Cannot inspect policy.json"),
            Ok(m) if !m.is_file() || m.len() > 256 * 1024 => {
                bail!("policy.json must be a regular file under 256 KB")
            }
            Ok(_) => {}
        }
        let bytes = fs::read(&path).context("Cannot read policy.json")?;
        let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
        parse_config(bytes, &root)
    }
    pub fn allows_tool(&self, tool: &str) -> bool {
        normalize_tool(tool).is_ok_and(|name| {
            !self.denied_tools.contains(&name) && (name != "shell" || self.denied_paths.is_empty())
        })
    }

    pub fn allows_path(&self, relative: &str) -> bool {
        let Ok(path) = normalize_relative(relative) else {
            return false;
        };
        !self
            .denied_paths
            .iter()
            .any(|denied| path == *denied || path.starts_with(&format!("{denied}/")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn global_and_matching_project_denials_are_additive() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("project");
        fs::create_dir(&root)?;
        let other = tmp.path().join("other");
        fs::create_dir(&other)?;
        let config = serde_json::json!({
            "denyTools":["shell"],"denyPaths":["private"],
            "projects":{
                root.to_string_lossy():{"denyTools":["edit_file"],"denyPaths":["generated/cache"]},
                other.to_string_lossy():{"denyTools":["read_file"],"denyPaths":["elsewhere"]}
            }
        });
        let p = parse_config(config.to_string().as_bytes(), &root)?;
        assert!(!p.allows_tool("shell"));
        assert!(!p.allows_tool("edit_file"));
        assert!(p.allows_tool("read_file"));
        assert!(!p.allows_path("private/a.txt"));
        assert!(!p.allows_path("generated\\cache\\x"));
        assert!(p.allows_path("privateer/a.txt"));
        assert!(p.allows_path("src/main.rs"));
        Ok(())
    }
    #[test]
    fn restricted_workspace_filters_discovery_and_execution() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        fs::write(tmp.path().join("hidden.txt"), "needle")?;
        fs::write(tmp.path().join("visible.txt"), "needle")?;
        let mut ws = crate::tools::Workspace::new(tmp.path().into(), "auto".into())?;
        ws.policy = parse_config(
            br#"{"denyPaths":["hidden.txt"],"denyTools":["create_file"]}"#,
            tmp.path(),
        )?;
        assert!(
            !ws.schemas()
                .iter()
                .any(|item| item["name"] == "shell" || item["name"] == "create_file")
        );
        let mut run = |tool: &str, input: serde_json::Value| {
            ws.run(
                tool,
                &input,
                &mut |_| panic!("unexpected approval"),
                &std::sync::atomic::AtomicBool::new(false),
            )
        };
        for name in ["list_files", "search"] {
            let output = run(name, serde_json::json!({"query":"needle"}))?;
            assert!(output.contains("visible.txt") && !output.contains("hidden.txt"));
        }
        assert!(run("read_file", serde_json::json!({"path":"hidden.txt"})).is_err());
        assert!(
            run(
                "create_file",
                serde_json::json!({"path":"new.txt","content":"blocked"})
            )
            .is_err()
        );
        assert!(!tmp.path().join("new.txt").exists());
        Ok(())
    }
    #[test]
    fn malformed_or_unsafe_configuration_fails_closed() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        assert!(parse_config(br#"{"denyPaths":["../escape"]}"#, tmp.path()).is_err());
        assert!(parse_config(br#"{"unknown":true}"#, tmp.path()).is_err());
        assert!(
            parse_config(
                br#"{"projects":{"relative":{"denyTools":["shell"]}}}"#,
                tmp.path()
            )
            .is_err()
        );
        let p = Policy::default();
        assert!(!p.allows_path("../secret"));
        assert!(!p.allows_path("C:\\secret"));
        Ok(())
    }
}
