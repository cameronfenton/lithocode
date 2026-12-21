use crate::policy::Policy;
use anyhow::{Context, Result, bail};
use regex::Regex;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

/// Default per-read cap for `read_file` output: at most 8000 characters and
/// 200 lines, with a line-range hint when truncated.
pub const READ_FILE_CHAR_LIMIT: usize = 8000;
pub const READ_FILE_LINE_LIMIT: usize = 200;
/// Maximum `read_file` calls allowed per turn before the agent guard
/// soft-blocks with a tool error.
pub const READ_FILE_CALLS_PER_TURN: usize = 8;

pub fn clean(s: &str) -> String {
    s.chars()
        .filter(|&c| {
            !(c <= '\u{8}'
                || ('\u{b}'..='\u{1f}').contains(&c)
                || ('\u{7f}'..='\u{9f}').contains(&c)
                || ('\u{202a}'..='\u{202e}').contains(&c)
                || ('\u{2066}'..='\u{2069}').contains(&c))
        })
        .collect()
}
pub(crate) fn blocked(n: &str) -> bool {
    static RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"(?i)^(\.git|\.hg|\.svn|node_modules|\.venv|\.ssh|\.aws|\.tuning|\.env.*|\.npmrc|\.netrc|\.git-credentials|id_rsa.*|id_ed25519.*|.*\.(pem|key|pfx|p12|kdbx)|credentials.*|secrets?\.json|\.basalt-agent|\.claude|\.codex|\.bdev|\.lithocode|\.litho)$").unwrap()
    });
    RE.is_match(n)
}
fn ignored(n: &str) -> bool {
    static RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"(?i)^(build|dist|target|coverage|\.next|\.cache|__pycache__|intermediate|binaries|deriveddatacache|library|obj|vendor)$").unwrap()
    });
    RE.is_match(n)
}
fn safe(root: &Path, rel: &str) -> Result<PathBuf> {
    if rel.is_empty() || Path::new(rel).is_absolute() || rel.contains(':') || rel.contains('\0') {
        bail!("Use a project-relative path")
    }
    static DEVICE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"(?i)^(con|prn|aux|nul|com\d|lpt\d)(\.|$)").unwrap()
    });
    let mut p = root.to_path_buf();
    for c in rel.split(['/', '\\']) {
        if c.is_empty()
            || c == "."
            || c == ".."
            || blocked(c)
            || c.ends_with([' ', '.'])
            || DEVICE.is_match(c)
        {
            bail!("Restricted path")
        }
        p.push(c);
        if let Ok(m) = fs::symlink_metadata(&p)
            && (m.file_type().is_symlink() || !fs::canonicalize(&p)?.starts_with(root))
        {
            bail!("Links are not allowed")
        }
    }
    Ok(p)
}
fn read(p: &Path) -> Result<String> {
    let m = fs::metadata(p)?;
    if !m.is_file() || m.len() > 2_000_000 {
        bail!("Expected a regular file under 2 MB")
    }
    let b = fs::read(p)?;
    if b.contains(&0) {
        bail!("Binary file")
    }
    String::from_utf8(b).context("Invalid UTF-8")
}
fn prop(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_owned()
}
fn reject_unsafe_text(field: &str, text: &str) -> Result<()> {
    if clean(text) != text {
        bail!("Control or bidi characters are not allowed in {field}")
    }
    Ok(())
}
pub fn schemas(access: &str) -> Vec<Value> {
    if !matches!(access, "read" | "ask" | "auto") {
        return vec![];
    }
    let mut v = vec![
        schema(
            "read_file",
            "Read a UTF-8 source file relative to the current directory. Optional start and end are 1-based line numbers as strings. Without an explicit end, at most 200 lines and 8000 characters are returned with a truncation note.",
            &["path"],
            &["start", "end"],
        ),
        schema(
            "list_files",
            "List project files. Optional filter is a path substring.",
            &[],
            &["filter"],
        ),
        schema(
            "search",
            "Find a literal substring in project text files.",
            &["query"],
            &["filter"],
        ),
    ];
    if access != "read" {
        v.extend([
            schema(
                "edit_file",
                "Replace one unique exact excerpt. Read the file first. Empty after removes the excerpt.",
                &["path", "before", "after"],
                &[],
            ),
            schema(
                "create_file",
                "Create a new UTF-8 file. Cannot overwrite existing files.",
                &["path", "content"],
                &[],
            ),
            schema(
                "shell",
                "Run a command in the working directory. In ask mode the user must approve it first.",
                &["command"],
                &[],
            ),
        ]);
    }
    v.push(schema(
        "image_gen",
        "Generate an image from a text prompt using the configured MCP image server and save it under the workspace. Use when the user asks for an image, picture, illustration or artwork. Returns the saved relative path.",
        &["prompt"],
        &["path"],
    ));
    v.push(schema(
        "video_gen",
        "Generate a short video from a text prompt using the configured MCP video server and save it under the workspace. Use when the user asks for a video, clip or animation. Returns the saved relative path.",
        &["prompt"],
        &["path"],
    ));
    v
}
pub fn schemas_with_policy(access: &str, policy: &Policy) -> Vec<Value> {
    schemas(access)
        .into_iter()
        .filter(|item| {
            item["name"]
                .as_str()
                .is_some_and(|name| policy.allows_tool(name))
        })
        .collect()
}
fn schema(n: &str, d: &str, req: &[&str], opt: &[&str]) -> Value {
    let mut p = serde_json::Map::new();
    for x in req.iter().chain(opt) {
        p.insert((*x).into(), json!({"type":"string"}));
    }
    json!({"name":n,"description":d,"input_schema":{"type":"object","additionalProperties":false,"properties":p,"required":req}})
}
#[derive(Clone)]
struct Change {
    path: String,
    before: Option<String>,
    after: String,
}
pub struct Workspace {
    pub audit_path: Option<PathBuf>,
    pub policy: Policy,
    initial_policy: Policy,
    root: PathBuf,
    pub access: String,
    reads: HashMap<PathBuf, String>,
    changes: Vec<Change>,
}
impl Workspace {
    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn diff(&self) -> String {
        let mut lines = Vec::new();
        for c in &self.changes {
            if !self.policy.allows_path(&c.path) {
                continue;
            }
            lines.push(format!("--- {}\n+++ {}", c.path, c.path));
            let before = c.before.as_deref().unwrap_or("");
            let skip = before
                .lines()
                .zip(c.after.lines())
                .take_while(|(a, b)| a == b)
                .count();
            let tail = before.lines().skip(skip).collect::<Vec<_>>();
            let new = c.after.lines().skip(skip).collect::<Vec<_>>();
            let same = tail
                .iter()
                .rev()
                .zip(new.iter().rev())
                .take_while(|(a, b)| a == b)
                .count();
            lines.extend(tail[..tail.len() - same].iter().map(|s| format!("-{s}")));
            lines.extend(new[..new.len() - same].iter().map(|s| format!("+{s}")));
        }
        clean(&lines.join("\n"))
    }
    pub fn new(root: PathBuf, access: String) -> Result<Self> {
        let root = fs::canonicalize(root)?;
        let policy = Policy::load(&root)?;
        Ok(Self {
            root,
            access,
            initial_policy: policy.clone(),
            policy,
            reads: HashMap::new(),
            changes: vec![],
            audit_path: None,
        })
    }
    pub fn schemas(&self) -> Vec<Value> {
        schemas_with_policy(&self.access, &self.policy)
    }
    fn check_policy(&self) -> Result<()> {
        anyhow::ensure!(
            Policy::load(&self.root)? == self.initial_policy,
            "Local policy changed. Restart the session before using tools."
        );
        Ok(())
    }
    fn permit(&self, preview: &str, approve: &mut dyn FnMut(&str) -> bool) -> bool {
        if self.access == "auto" {
            if let Some(path) = &self.audit_path {
                let record = json!({"time":chrono::Utc::now().to_rfc3339(),"decision":"auto-approved","preview":clean(preview)});
                let append = || -> std::io::Result<()> {
                    if let Some(dir) = path.parent() {
                        fs::create_dir_all(dir)?;
                    }
                    let mut options = fs::OpenOptions::new();
                    options.append(true).create(true);
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::OpenOptionsExt;
                        options.mode(0o600);
                    }
                    writeln!(options.open(path)?, "{record}")
                };
                if append().is_err() {
                    return false;
                }
            }
            true
        } else {
            self.access == "ask" && approve(&clean(preview))
        }
    }
    pub(crate) fn proposal_source(&self, relative: &str) -> Result<String> {
        self.check_policy()?;
        anyhow::ensure!(
            matches!(self.access.as_str(), "ask" | "auto")
                && self.policy.allows_tool("edit_file")
                && self.policy.allows_tool("read_file")
                && self.policy.allows_path(relative),
            "Proposal requires read and edit permissions"
        );
        let text = read(&safe(&self.root, relative)?)?;
        anyhow::ensure!(
            !text.is_empty() && text.len() <= 32_768,
            "Choose a nonempty UTF-8 file up to 32 KiB"
        );
        Ok(text)
    }

    pub(crate) fn apply_proposal(
        &mut self,
        path: &str,
        source: &str,
        before: &str,
        after: &str,
        approve: &mut dyn FnMut(&str) -> bool,
    ) -> Result<String> {
        let current = self.proposal_source(path)?;
        anyhow::ensure!(
            current == source,
            "File changed since proposal. Request a new proposal."
        );
        self.reads.insert(safe(&self.root, path)?, current);
        // Background proposals always require a human decision, even in auto mode.
        let previous = std::mem::replace(&mut self.access, "ask".into());
        let result = self.run(
            "edit_file",
            &json!({"path":path,"before":before,"after":after}),
            approve,
            &AtomicBool::new(false),
        );
        self.access = previous;
        result
    }

    pub fn undo(&mut self, approve: &mut dyn FnMut(&str) -> bool) -> Result<String> {
        self.check_policy()?;
        let Some(c) = self.changes.last().cloned() else {
            return Ok("No edits in this session.".into());
        };
        if !self.policy.allows_path(&c.path) {
            bail!("Path is denied by local policy");
        }
        let p = safe(&self.root, &c.path)?;
        if read(&p)? != c.after {
            bail!("File changed since the edit. Refusing to overwrite.")
        }
        if !self.permit(&format!("Undo last agent edit to {}?", c.path), approve) {
            return Ok("Cancelled".into());
        }
        self.check_policy()?;
        if read(&p)? != c.after {
            bail!("File changed")
        }
        if let Some(b) = c.before {
            fs::write(&p, b)?
        } else {
            fs::remove_file(&p)?
        }
        self.changes.pop();
        self.reads.remove(&p);
        Ok(format!("Undid {}", c.path))
    }
    pub fn run(
        &mut self,
        name: &str,
        input: &Value,
        approve: &mut dyn FnMut(&str) -> bool,
        cancel: &AtomicBool,
    ) -> Result<String> {
        if cancel.load(Ordering::Relaxed) {
            bail!("Cancelled")
        }
        self.check_policy()?;
        if !self.policy.allows_tool(name) || !self.schemas().iter().any(|x| x["name"] == name) {
            bail!("Tool not enabled")
        }
        let required = match name {
            "read_file" => vec!["path"],
            "search" => vec!["query"],
            "edit_file" => vec!["path", "before", "after"],
            "create_file" => vec!["path", "content"],
            "shell" => vec!["command"],
            "image_gen" => vec!["prompt"],
            "video_gen" => vec!["prompt"],
            _ => vec![],
        };
        for k in required {
            if !input.get(k).is_some_and(Value::is_string) {
                bail!("Missing string field {k}")
            }
        }
        if name == "list_files" || name == "search" {
            let output = Command::new("git")
                .args([
                    "ls-files",
                    "--cached",
                    "--others",
                    "--exclude-standard",
                    "-z",
                ])
                .current_dir(&self.root)
                .output();
            let paths = output
                .ok()
                .filter(|o| o.status.success())
                .map(|o| {
                    String::from_utf8_lossy(&o.stdout)
                        .split('\0')
                        .map(str::to_owned)
                        .collect::<Vec<_>>()
                })
                .unwrap_or_else(|| walk(&self.root, cancel));
            let filter = prop(input, "filter");
            let files: Vec<_> = paths
                .into_iter()
                .filter(|x| {
                    !x.is_empty()
                        && (filter.is_empty() || x.contains(&filter))
                        && self.policy.allows_path(x)
                        && !x.split('/').any(|s| blocked(s) || ignored(s))
                })
                .collect();
            if name == "list_files" {
                return Ok(files
                    .iter()
                    .take(500)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("\n")
                    .chars()
                    .take(16000)
                    .collect::<String>()
                    .chars()
                    .fold(String::new(), |mut a, c| {
                        a.push(c);
                        a
                    })
                    .trim()
                    .to_owned());
            }
            let q = prop(input, "query");
            let mut out = vec![];
            for f in files.iter().take(4000) {
                if self.policy.allows_path(f)
                    && let Ok(s) = read(&safe(&self.root, f)?)
                {
                    for (i, l) in s.lines().enumerate() {
                        if l.contains(&q) {
                            out.push(format!(
                                "{}:{}: {}",
                                f,
                                i + 1,
                                l.chars().take(240).collect::<String>()
                            ));
                            if out.len() == 60 {
                                break;
                            }
                        }
                    }
                }
                if out.len() == 60 {
                    break;
                }
            }
            return Ok(if out.is_empty() {
                "No matches in scanned files".into()
            } else {
                out.join("\n")
            });
        }
        if name == "shell" {
            let cmd = prop(input, "command");
            if clean(&cmd) != cmd {
                bail!("Control characters not allowed")
            }
            if !self.permit(
                &format!(
                    "Run outside any sandbox in {}?\n{}",
                    self.root.display(),
                    cmd
                ),
                approve,
            ) {
                bail!("Command declined")
            }
            self.check_policy()?;
            return shell(&self.root, &cmd, cancel);
        }
        if name == "image_gen" {
            let prompt = prop(input, "prompt");
            if prompt.trim().is_empty() || prompt.len() > 4000 {
                bail!("Prompt must be 1-4000 characters")
            }
            reject_unsafe_text("prompt", &prompt)?;
            let mut checkpoint = prop(input, "checkpoint");
            if checkpoint.trim().is_empty() {
                checkpoint = std::env::var("LITHO_IMAGE_MODEL").unwrap_or_default();
            }
            let rel = prop(input, "path");
            let rel = if rel.is_empty() {
                default_image_rel()?
            } else {
                rel
            };
            if !self.policy.allows_path(&rel) {
                bail!("Path is denied by local policy");
            }
            if !self.permit(
                &format!("Generate an image in {}?\n{prompt}", self.root.display()),
                approve,
            ) {
                bail!("Image generation declined")
            }
            self.check_policy()?;
            let bytes = image_bytes(&prompt, &checkpoint, cancel)?;
            let p = safe(&self.root, &rel)?;
            if let Some(parent) = p.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut f = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&p)?;
            f.write_all(&bytes)?;
            return Ok(format!(
                "Saved {rel} ({} bytes). Show it to the user with the path.",
                bytes.len()
            ));
        }
        if name == "video_gen" {
            let prompt = prop(input, "prompt");
            if prompt.trim().is_empty() || prompt.len() > 4000 {
                bail!("Prompt must be 1-4000 characters")
            }
            reject_unsafe_text("prompt", &prompt)?;
            let mut checkpoint = prop(input, "checkpoint");
            if checkpoint.trim().is_empty() {
                checkpoint = std::env::var("LITHO_VIDEO_MODEL").unwrap_or_default();
            }
            let rel = prop(input, "path");
            let rel = if rel.is_empty() {
                default_video_rel()?
            } else {
                rel
            };
            if !self.policy.allows_path(&rel) {
                bail!("Path is denied by local policy")
            }
            if !self.permit(
                &format!("Generate a video in {}?\n{prompt}", self.root.display()),
                approve,
            ) {
                bail!("Video generation declined")
            }
            self.check_policy()?;
            let bytes = video_bytes(&prompt, &checkpoint, cancel)?;
            let p = safe(&self.root, &rel)?;
            if let Some(parent) = p.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut f = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&p)?;
            f.write_all(&bytes)?;
            return Ok(format!(
                "Saved {rel} ({} bytes). Show it to the user with the path.",
                bytes.len()
            ));
        }
        let rel = prop(input, "path");
        if !self.policy.allows_path(&rel) {
            bail!("Path is denied by local policy");
        }
        let p = safe(&self.root, &rel)?;
        if name == "read_file" {
            let s = read(&p)?;
            self.reads.insert(p.clone(), s.clone());
            let start = prop(input, "start").parse::<usize>().unwrap_or(1).max(1);
            let lines: Vec<&str> = s.lines().skip(start - 1).collect();
            let end = prop(input, "end").parse::<usize>().ok();
            let limit = end
                .map(|e| e.saturating_add(1).saturating_sub(start))
                .unwrap_or(READ_FILE_LINE_LIMIT);
            let shown = lines.len().min(limit);
            let mut out = lines[..shown].join("\n");
            // Default working budget: cap read_file output at 8000 chars with
            // a line-range hint so one read cannot exhaust the turn budget.
            if out.len() > READ_FILE_CHAR_LIMIT {
                let head: String = out.chars().take(READ_FILE_CHAR_LIMIT).collect();
                let cut = head.lines().count();
                out = format!(
                    "{head}\n[truncated at {} characters / line {}; pass start/end to read more]",
                    READ_FILE_CHAR_LIMIT,
                    start + cut - 1
                );
            } else if lines.len() > shown {
                out.push_str(&format!(
                    "\n[truncated after line {}; pass start/end to read more]",
                    start + shown - 1
                ));
            }
            return Ok(out);
        }
        let create = name == "create_file";
        let old = if create { None } else { Some(read(&p)?) };
        if create && p.exists() {
            bail!("File already exists")
        }
        if !create && self.reads.get(&p) != old.as_ref() {
            bail!("Read current contents before editing")
        }
        let before = prop(input, "before");
        let after = prop(input, if create { "content" } else { "after" });
        reject_unsafe_text(if create { "content" } else { "after" }, &after)?;
        if !create {
            reject_unsafe_text("before", &before)?;
        }
        let mut value = if create {
            after.clone()
        } else {
            let o = old.as_ref().unwrap();
            if before.is_empty() || o.matches(&before).count() != 1 {
                bail!("Expected one unique match")
            }
            o.replacen(&before, &after, 1)
        };
        if value.len() > 2_000_000 || value.contains('\0') {
            bail!("Invalid text edit")
        }
        let changes = if !create && self.access == "ask" {
            crate::hunks::hunks(&before, &after)
        } else {
            vec![]
        };
        let mut notice = String::new();
        if changes.len() > 1 {
            let original = old.as_deref().unwrap();
            let offset = original.find(&before).unwrap();
            let first = original[..offset].bytes().filter(|&b| b == b'\n').count() + 1;
            let mut approved = 0;
            let mut replacement = String::new();
            let mut cursor = 0;
            for (index, hunk) in changes.iter().enumerate() {
                if cancel.load(Ordering::Relaxed) {
                    bail!("Cancelled");
                }
                let removed = &before[hunk.old.clone()];
                let added = &after[hunk.new.clone()];
                replacement.push_str(&before[cursor..hunk.old.start]);
                let preview = format!(
                    "Edit {rel} line {} (hunk {} of {})\n- {}\n+ {}",
                    first + hunk.line,
                    index + 1,
                    changes.len(),
                    removed.replace('\n', "\n- "),
                    added.replace('\n', "\n+ ")
                );
                if self.permit(&preview, approve) {
                    approved += 1;
                    replacement.push_str(added);
                } else {
                    replacement.push_str(removed);
                }
                cursor = hunk.old.end;
            }
            if approved == 0 {
                bail!("Edit declined");
            }
            replacement.push_str(&before[cursor..]);
            value = original.replacen(&before, &replacement, 1);
            anyhow::ensure!(value.len() <= 2_000_000, "Partial edit exceeds file limit");
            notice = format!(
                " ({approved} of {} hunks approved, re-read before further edits)",
                changes.len()
            );
        } else {
            let preview = if create {
                format!("Create {rel}\n+ {after}")
            } else {
                format!("Edit {rel}\n- {before}\n+ {after}")
            };
            if !self.permit(&preview, approve) {
                bail!("Edit declined");
            }
        }
        if cancel.load(Ordering::Relaxed) {
            bail!("Cancelled")
        }
        self.check_policy()?;
        safe(&self.root, &rel)?;
        if create {
            if let Some(parent) = p.parent() {
                fs::create_dir_all(parent)?
            }
            let mut f = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&p)?;
            f.write_all(value.as_bytes())?
        } else {
            safe(&self.root, &rel)?;
            if read(&p)? != *old.as_ref().unwrap() {
                bail!("File changed")
            }
            let tmp = p.with_extension(format!(
                "{}.tmp",
                SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
            ));
            fs::write(&tmp, &value)?;
            fs::rename(&tmp, &p)?
        }
        self.changes.push(Change {
            path: rel.clone(),
            before: old,
            after: value.clone(),
        });
        self.reads.insert(p, value);
        Ok(format!("Saved {rel}{notice}"))
    }
}

fn walk(root: &Path, cancel: &AtomicBool) -> Vec<String> {
    let mut dirs = vec![root.to_path_buf()];
    let mut files = vec![];
    while let Some(dir) = dirs.pop() {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if cancel.load(Ordering::Relaxed) || files.len() >= 10000 {
                return files;
            }
            let p = entry.path();
            let Ok(rel) = p.strip_prefix(root) else {
                continue;
            };
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if ignored(&name) || blocked(&name) {
                continue;
            }
            let rel = rel.to_string_lossy().replace('\\', "/");
            if safe(root, &rel).is_err() {
                continue;
            }
            let Ok(t) = entry.file_type() else { continue };
            if t.is_dir() {
                dirs.push(p)
            } else if t.is_file() {
                files.push(rel)
            }
        }
    }
    files.sort();
    files
}

/// Maximum generated image size: 7 MiB, matching the Android bridge limit.
const IMAGE_LIMIT: usize = 7 * 1024 * 1024;

/// Resolve the directory for default `image_gen` output. The directory
/// comes from the `image_output_dir` field in the user config; it
/// defaults to `generated`.
fn image_output_dir() -> String {
    crate::calibrate::load_config()
        .ok()
        .and_then(|c| c.image_output_dir)
        .map(|s| s.trim().trim_end_matches('/').to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "generated".to_owned())
}

/// Default workspace-relative output path for `image_gen` when no `path` is
/// given, using the resolved output directory.
fn default_image_rel_in(dir: &str) -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("{}/{}.png", dir, millis)
}

fn default_image_rel() -> Result<String> {
    Ok(default_image_rel_in(&image_output_dir()))
}

/// Call the configured MCP image server and return PNG bytes.
/// The server is found in the user-local mcp.json; its generation tool is
/// granted through the server's `imageTools` list. The reply must carry
/// base64 PNG in `content[0].data` or a `data:image/png;base64,` text block.
fn image_bytes(prompt: &str, checkpoint: &str, cancel: &AtomicBool) -> Result<Vec<u8>> {
    use base64::Engine;
    let mut servers = crate::mcp::config()
        .context("No image backend configured. Add an MCP image server to mcp.json")?;
    let (name, server) = servers
        .iter_mut()
        .find(|(_, s)| !s.image_tools.is_empty())
        .context("No image backend configured. Add imageTools to an MCP server in mcp.json")?;
    let tool = server.image_tools.first().cloned().unwrap_or_default();
    anyhow::ensure!(!tool.is_empty(), "Image tool name is empty");
    let mut args = json!({"prompt": prompt});
    if !checkpoint.trim().is_empty() {
        args["checkpoint"] = json!(checkpoint.trim());
    }
    anyhow::ensure!(
        serde_json::to_string(&args)?.len() <= 16384,
        "Image prompt too large"
    );
    let reply = crate::mcp::call(
        name,
        server,
        "tools/call",
        json!({"name":tool,"arguments":args}),
        cancel,
    )?;
    anyhow::ensure!(reply["isError"] != true, "Image server reported a failure");
    // The MCP image server may return either inline base64 PNG data or a JSON
    // result pointing at a generated file on disk. Accept both.
    let mut bytes: Option<Vec<u8>> = None;
    if let Some(items) = reply["content"].as_array() {
        // Inline base64 first.
        for item in items {
            if let Some(data) = item.get("data").and_then(Value::as_str)
                && let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(data)
            {
                bytes = Some(decoded);
                break;
            }
            let is_text = item.get("type").and_then(Value::as_str) == Some("text");
            if !is_text {
                continue;
            }
            let Some(text) = item.get("text").and_then(Value::as_str) else {
                continue;
            };
            if let Some(stripped) = text.strip_prefix("data:image/png;base64,")
                && let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(stripped)
            {
                bytes = Some(decoded);
                break;
            }
            // JSON result with an "outputs" array of file paths.
            if let Ok(json) = serde_json::from_str::<Value>(text) {
                if let Some(outputs) = json.get("outputs").and_then(Value::as_array) {
                    for out in outputs {
                        let Some(path) = out.as_str() else { continue };
                        let Ok(file_bytes) = std::fs::read(path) else {
                            continue;
                        };
                        bytes = Some(file_bytes);
                        break;
                    }
                }
                if bytes.is_some() {
                    break;
                }
            }
        }
    }
    let bytes = bytes.context("Image server returned no image data")?;
    anyhow::ensure!(
        bytes.len() <= IMAGE_LIMIT
            && bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]),
        "Generated image is not a valid PNG under 7 MiB"
    );
    Ok(bytes)
}

const VIDEO_LIMIT: usize = 32 * 1024 * 1024;

fn video_output_dir() -> String {
    crate::calibrate::load_config()
        .ok()
        .and_then(|c| c.video_output_dir)
        .map(|s| s.trim().trim_end_matches('/').to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "generated".to_owned())
}

fn default_video_rel_in(dir: &str) -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("{}/{}.mp4", dir, millis)
}

fn default_video_rel() -> Result<String> {
    Ok(default_video_rel_in(&video_output_dir()))
}

/// Call the configured MCP video server and return video bytes.
fn video_bytes(prompt: &str, checkpoint: &str, cancel: &AtomicBool) -> Result<Vec<u8>> {
    use base64::Engine;
    let mut servers = crate::mcp::config()
        .context("No video backend configured. Add an MCP video server to mcp.json")?;
    let (name, server) = servers
        .iter_mut()
        .find(|(_, s)| !s.video_tools.is_empty())
        .context("No video backend configured. Add videoTools to an MCP server in mcp.json")?;
    let tool = server.video_tools.first().cloned().unwrap_or_default();
    anyhow::ensure!(!tool.is_empty(), "Video tool name is empty");
    let mut args = json!({"prompt": prompt});
    if !checkpoint.trim().is_empty() {
        args["checkpoint"] = json!(checkpoint.trim());
    }
    anyhow::ensure!(
        serde_json::to_string(&args)?.len() <= 16384,
        "Video prompt too large"
    );
    let reply = crate::mcp::call(
        name,
        server,
        "tools/call",
        json!({"name":tool,"arguments":args}),
        cancel,
    )?;
    anyhow::ensure!(reply["isError"] != true, "Video server reported a failure");
    let mut bytes: Option<Vec<u8>> = None;
    if let Some(items) = reply["content"].as_array() {
        for item in items {
            if let Some(data) = item.get("data").and_then(Value::as_str)
                && let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(data)
            {
                bytes = Some(decoded);
                break;
            }
            let is_text = item.get("type").and_then(Value::as_str) == Some("text");
            if !is_text {
                continue;
            }
            let Some(text) = item.get("text").and_then(Value::as_str) else {
                continue;
            };
            if let Some(stripped) = text.strip_prefix("data:video/mp4;base64,")
                && let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(stripped)
            {
                bytes = Some(decoded);
                break;
            }
            if let Ok(json) = serde_json::from_str::<Value>(text) {
                if let Some(outputs) = json.get("outputs").and_then(Value::as_array) {
                    for out in outputs {
                        let Some(path) = out.as_str() else { continue };
                        let Ok(file_bytes) = std::fs::read(path) else {
                            continue;
                        };
                        bytes = Some(file_bytes);
                        break;
                    }
                }
                if bytes.is_some() {
                    break;
                }
            }
        }
    }
    let bytes = bytes.context("Video server returned no video data")?;
    anyhow::ensure!(
        bytes.len() <= VIDEO_LIMIT,
        "Generated video is not a valid file under 32 MiB"
    );
    Ok(bytes)
}

fn shell(root: &Path, cmd: &str, cancel: &AtomicBool) -> Result<String> {
    use std::{
        io::{Read, Seek, SeekFrom},
        process::Stdio,
        time::{Duration, Instant},
    };
    let mut output = tempfile::tempfile()?;
    let mut command = if cfg!(windows) {
        let mut c = Command::new("powershell.exe");
        c.args(["-NoProfile", "-NonInteractive", "-Command", cmd]);
        c
    } else {
        let mut c = Command::new("/bin/sh");
        c.args(["-c", cmd]);
        c
    };
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    anyhow::ensure!(!cancel.load(Ordering::Relaxed), "Command cancelled");
    let mut child = command
        .current_dir(root)
        .env("CARGO_BUILD_JOBS", "2")
        .stdin(Stdio::null())
        .stdout(output.try_clone()?)
        .stderr(output.try_clone()?)
        .spawn()?;
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if cancel.load(Ordering::Relaxed)
            || start.elapsed() > Duration::from_secs(120)
            || output.metadata()?.len() > 16_000_000
        {
            #[cfg(windows)]
            let _ = Command::new("taskkill.exe")
                .args(["/PID", &child.id().to_string(), "/T", "/F"])
                .output();
            #[cfg(unix)]
            // The unreaped child leads its own group, including ordinary shell descendants.
            // SAFETY: the pid is positive and belongs to the child we just spawned.
            unsafe {
                libc::killpg(child.id() as libc::pid_t, libc::SIGKILL);
            }
            let _ = child.kill();
            let _ = child.wait();
            bail!("Command cancelled or exceeded time or output limit")
        }
        std::thread::sleep(Duration::from_millis(25));
    };
    output.seek(SeekFrom::Start(
        output.metadata()?.len().saturating_sub(16000),
    ))?;
    let mut bytes = vec![];
    output.take(16000).read_to_end(&mut bytes)?;
    Ok(format!(
        "Exit {}\n{}",
        status.code().unwrap_or(-1),
        clean(&String::from_utf8_lossy(&bytes))
    ))
}

#[cfg(test)]
mod guard_tests {
    use super::*;

    #[test]
    fn edit_and_create_reject_bidi_and_control_characters() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut w = Workspace::new(dir.path().to_path_buf(), "auto".into())?;
        let cancel = AtomicBool::new(false);
        let bidi = "safe\u{202e}txt";
        assert!(
            w.run(
                "create_file",
                &json!({"path":"bad.txt","content":bidi}),
                &mut |_| true,
                &cancel,
            )
            .is_err()
        );
        assert!(!dir.path().join("bad.txt").exists());
        fs::write(dir.path().join("ok.txt"), "hello\n")?;
        w.run(
            "read_file",
            &json!({"path":"ok.txt"}),
            &mut |_| true,
            &cancel,
        )?;
        assert!(
            w.run(
                "edit_file",
                &json!({"path":"ok.txt","before":"hello","after":"hi\u{202e}"}),
                &mut |_| true,
                &cancel,
            )
            .is_err()
        );
        assert_eq!(fs::read_to_string(dir.path().join("ok.txt"))?, "hello\n");
        Ok(())
    }
}

#[cfg(test)]
mod shell_tests {
    use super::*;

    #[test]
    fn cancelled_before_spawn() {
        let dir = tempfile::tempdir().unwrap();
        assert!(
            shell(
                dir.path(),
                "echo unexpected > started",
                &AtomicBool::new(true)
            )
            .is_err()
        );
        assert!(!dir.path().join("started").exists());
    }

    #[test]
    fn cancellation_interrupts_running_command() {
        use std::time::{Duration, Instant};
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let cancel = AtomicBool::new(false);
        let cmd = if cfg!(windows) {
            "Set-Content started yes; Start-Sleep -Seconds 30"
        } else {
            "(sleep 1; echo leaked > leaked) & echo yes > started; wait"
        };
        std::thread::scope(|scope| {
            let task = scope.spawn(|| shell(root, cmd, &cancel));
            let deadline = Instant::now() + Duration::from_secs(30);
            while !root.join("started").exists() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(
                root.join("started").exists(),
                "command did not start before timeout"
            );
            cancel.store(true, Ordering::Relaxed);
            assert!(
                task.join()
                    .unwrap()
                    .unwrap_err()
                    .to_string()
                    .contains("cancelled")
            );
            assert!(root.join("started").exists());
            #[cfg(unix)]
            {
                std::thread::sleep(Duration::from_millis(1200));
                assert!(!root.join("leaked").exists());
            }
        });
    }
}

#[cfg(test)]
mod image_gen_tests {
    use super::*;

    #[test]
    fn image_gen_schema_is_exposed_in_read_mode() {
        let available = schemas("read");
        let names: Vec<&str> = available
            .iter()
            .filter_map(|s| s["name"].as_str())
            .collect();
        assert!(names.contains(&"image_gen"));
    }

    #[test]
    fn default_image_rel_uses_configured_output_dir() {
        let rel = default_image_rel_in("out");
        assert!(rel.starts_with("out/"));
        assert!(rel.ends_with(".png"));
    }
}
