use crate::{
    attachments::{self, Paste},
    composer::Draft,
};
use anyhow::{Context, Result, bail};
use crossterm::{
    cursor,
    event::{
        self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, KeyEventKind,
        KeyModifiers, MouseEventKind,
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

mod screen;
use screen::Screen;

#[derive(Default)]
struct MarkdownStream {
    pending: String,
    code: bool,
    no_color: bool,
}
impl MarkdownStream {
    fn push(&mut self, text: &str) -> Vec<String> {
        if self.no_color {
            return vec![text.to_owned()];
        }
        let mut lines = Vec::new();
        for part in text.split_inclusive('\n') {
            self.pending.push_str(part);
            if part.ends_with('\n') || self.pending.len() > 8192 {
                lines.push(self.finish().unwrap())
            }
        }
        lines
    }
    fn finish(&mut self) -> Option<String> {
        if self.pending.is_empty() {
            return None;
        }
        let raw = std::mem::take(&mut self.pending);
        let mut result = self.format_line(raw.trim_end_matches('\n'));
        if raw.ends_with('\n') {
            result.push('\n')
        }
        Some(result)
    }
    fn format_line(&mut self, line: &str) -> String {
        let trimmed = line.trim();
        if trimmed.starts_with("```") && (!self.code || trimmed.trim_matches('`').is_empty()) {
            self.code = !self.code;
            let label = trimmed.trim_start_matches("```").trim();
            return if self.code {
                format!(
                    "\x1b[90m╭─ {}\x1b[0m",
                    if label.is_empty() { "code" } else { label }
                )
            } else {
                "\x1b[90m╰──\x1b[0m".into()
            };
        }
        if self.code {
            // Dim gutter with a subtle border, like Codex code blocks.
            let color = if trimmed.starts_with(['#', '/']) {
                "\x1b[32m"
            } else if trimmed.contains("fn ")
                || trimmed.contains("let ")
                || trimmed.contains("def ")
                || trimmed.contains("const ")
            {
                "\x1b[36m"
            } else {
                return format!("\x1b[90m│\x1b[0m {line}");
            };
            return format!("\x1b[90m│\x1b[0m {color}{line}\x1b[0m");
        }
        if let Some((prefix, _)) = trimmed.split_once(' ')
            && (1..=6).contains(&prefix.len())
            && prefix.bytes().all(|b| b == b'#')
        {
            // Claude/Codex style: strip the # markers and show a bold heading.
            let text = line.trim_start_matches(['#', ' ']);
            return format!("\x1b[1m{text}\x1b[0m");
        }
        if trimmed.starts_with('|') && trimmed[1..].contains('|') {
            // Divider rows like |---|---| render dim; content rows stay cyan.
            let cells = trimmed
                .trim_matches('|')
                .split('|')
                .all(|c| c.trim().chars().all(|x| x == '-' || x == ':'));
            if cells {
                return format!("\x1b[90m{}\x1b[0m", line);
            }
            return format!("\x1b[36m{}\x1b[0m", line);
        }
        let start = line.trim_start();
        let indent = &line[..line.len() - start.len()];
        if let Some(item) = start
            .strip_prefix("- ")
            .or_else(|| start.strip_prefix("* "))
        {
            return format!("{indent}\x1b[90m  •\x1b[0m {}", inline(item));
        }
        if let Some(item) = start.strip_prefix("> ") {
            return format!("{indent}\x1b[90m│\x1b[0m {}", inline(item));
        }
        if trimmed.len() >= 3
            && (trimmed.bytes().all(|b| b == b'-') || trimmed.bytes().all(|b| b == b'*'))
        {
            return format!("{indent}\x1b[90m────────\x1b[0m");
        }
        if let Some((n, item)) = start.split_once(". ")
            && !n.is_empty()
            && n.bytes().all(|b| b.is_ascii_digit())
        {
            return format!("{indent}\x1b[36m{n}.\x1b[0m {}", inline(item));
        }
        inline(line)
    }
}
fn inline(line: &str) -> String {
    let mut result = String::new();
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        match chars[i] {
            '`' => {
                let end = (i + 1..chars.len()).find(|&j| chars[j] == '`');
                match end {
                    Some(j) => {
                        result.push_str("\x1b[36m`");
                        result.extend(&chars[i + 1..j]);
                        result.push_str("`\x1b[0m");
                        i = j + 1;
                    }
                    None => {
                        result.push('`');
                        i += 1;
                    }
                }
            }
            '*' if i + 1 < chars.len() && chars[i + 1] == '*' => {
                let end = (i + 2..chars.len())
                    .find(|&j| chars[j] == '*' && j + 1 < chars.len() && chars[j + 1] == '*');
                match end {
                    Some(j) if j > i + 1 => {
                        result.push_str("\x1b[1m");
                        result.extend(&chars[i + 2..j]);
                        result.push_str("\x1b[0m");
                        i = j + 2;
                    }
                    _ => {
                        result.push_str("**");
                        i += 2;
                    }
                }
            }
            '*' => {
                let end = (i + 1..chars.len()).find(|&j| chars[j] == '*');
                match end {
                    Some(j) if j > i + 1 => {
                        result.push_str("\x1b[3m");
                        result.extend(&chars[i + 1..j]);
                        result.push_str("\x1b[0m");
                        i = j + 1;
                    }
                    _ => {
                        result.push('*');
                        i += 1;
                    }
                }
            }
            c => {
                result.push(c);
                i += 1;
            }
        }
    }
    result
}

// Two vertical pixels share one terminal cell. Centered horizontally and vertically.
fn panda_banner(cols: u16, rows: u16) -> Option<String> {
    use std::fmt::Write;
    let sprite = image::load_from_memory(include_bytes!("../vscode/media/panda.png"))
        .ok()?
        .into_rgba8();
    let art_rows = sprite.height().div_ceil(2) as usize;
    let art_cols = sprite.width() as usize;
    if art_rows + 2 >= usize::from(rows) || art_cols + 2 >= usize::from(cols) {
        return None;
    }
    let pad = (usize::from(cols) - art_cols) / 2;
    let top = (usize::from(rows) - art_rows) / 2;
    let mut out = String::new();
    for _ in 0..top {
        out.push_str("\r\n");
    }
    for y in (0..sprite.height()).step_by(2) {
        out.push_str(&" ".repeat(pad));
        for x in 0..sprite.width() {
            let [r, g, b, a] = sprite.get_pixel(x, y).0;
            let [u, v, w, d] = sprite.get_pixel_checked(x, y + 1).map_or([0; 4], |p| p.0);
            match (a, d) {
                (0, 0) => out.push(' '),
                (0, _) => write!(out, "\x1b[38;2;{u};{v};{w}m\u{2584}\x1b[0m").ok()?,
                (_, 0) => write!(out, "\x1b[38;2;{r};{g};{b}m\u{2580}\x1b[0m").ok()?,
                _ => write!(
                    out,
                    "\x1b[38;2;{r};{g};{b};48;2;{u};{v};{w}m\u{2580}\x1b[0m"
                )
                .ok()?,
            }
        }
        out.push_str("\r\n");
    }
    Some(out)
}

/// Poll interval for the idle red panda animation.
const IDLE_TICK_MS: u64 = 120;
/// Idle ticks (about one second) before the mascot starts walking.
const IDLE_TICKS_BEFORE_MASCOT: u64 = 8;
/// Sprite width in terminal cells (20x14 pixels, two pixels per cell row).
const PANDA_COLS: u16 = 20;
/// Sprite height in terminal cell rows.
const PANDA_ROWS: usize = 7;

struct PandaSprite {
    pixels: Vec<[u8; 4]>,
    width: u16,
    height: u16,
}

fn panda_sprite() -> Option<&'static PandaSprite> {
    static SPRITE: std::sync::OnceLock<Option<PandaSprite>> = std::sync::OnceLock::new();
    SPRITE
        .get_or_init(|| {
            let image = image::load_from_memory(include_bytes!("../vscode/media/panda.png"))
                .ok()?
                .into_rgba8();
            let (width, height) = image.dimensions();
            Some(PandaSprite {
                pixels: image.pixels().map(|p| p.0).collect(),
                width: width as u16,
                height: height as u16,
            })
        })
        .as_ref()
}

/// Render the pixel red panda sprite at column `x`. Two vertical pixels share
/// one terminal cell with half-block glyphs. `flip` mirrors the sprite and
/// `bob` adds a one-row hop above it.
fn panda_sprite_rows(x: u16, flip: bool, bob: bool) -> Option<Vec<String>> {
    use std::fmt::Write;
    let art = panda_sprite()?;
    let (w, h) = (usize::from(art.width), usize::from(art.height));
    if w == 0 || h == 0 {
        return None;
    }
    let mut rows = Vec::new();
    if bob {
        rows.push(String::new());
    }
    let pad = " ".repeat(usize::from(x));
    for y in (0..h).step_by(2) {
        let mut out = pad.clone();
        for cx in 0..w {
            let sx = if flip { w - 1 - cx } else { cx };
            let pixel = |py: usize| -> [u8; 4] {
                if py < h {
                    art.pixels[py * w + sx]
                } else {
                    [0; 4]
                }
            };
            let [r, g, b, a] = pixel(y);
            let [u, v, n, d] = pixel(y + 1);
            match (a, d) {
                (0, 0) => out.push(' '),
                (0, _) => write!(out, "\x1b[38;2;{u};{v};{n}m\u{2584}\x1b[0m").ok()?,
                (_, 0) => write!(out, "\x1b[38;2;{r};{g};{b}m\u{2580}\x1b[0m").ok()?,
                _ => write!(
                    out,
                    "\x1b[38;2;{r};{g};{b};48;2;{u};{v};{n}m\u{2580}\x1b[0m"
                )
                .ok()?,
            }
        }
        rows.push(out);
    }
    Some(rows)
}

/// Pose of the idle walking mascot for a tick: `(column, facing_left, hop)`.
fn mascot_pose(tick: u64, cols: u16) -> (u16, bool, bool) {
    // Keep a one-cell margin on both sides so the sprite never touches an edge.
    let max_x = cols.saturating_sub(PANDA_COLS + 2);
    let (x, flip) = if max_x == 0 {
        (0, false)
    } else {
        let period = u64::from(max_x) * 2;
        let m = tick % period;
        if m < u64::from(max_x) {
            (m as u16, false)
        } else {
            ((period - m) as u16, true)
        }
    };
    (x + 1, flip, (tick / 6) % 2 == 1)
}

/// Build the walking red panda strip when there are enough free rows below
/// the transcript. Returns one row per terminal line.
fn panda_walk(cols: u16, free_rows: usize, tick: u64) -> Option<Vec<String>> {
    if cols < PANDA_COLS + 2 || free_rows < PANDA_ROWS + 2 {
        return None;
    }
    let (x, flip, bob) = mascot_pose(tick, cols);
    panda_sprite_rows(x, flip, bob)
}

// Reserve the last cell to prevent terminal autowrap on narrow SSH screens.
fn prompt_layout(cols: u16, auto: bool, planning: bool) -> (&'static str, usize) {
    let room = usize::from(cols.saturating_sub(1));
    let prefix = match (auto, planning, room) {
        (_, _, 0) => "",
        (true, _, 1..=3) => "!",
        (_, true, 1..=3) => "?",
        (true, _, 4..=20) => "Y! ",
        (_, true, 4..=20) => "P> ",
        (true, _, _) => "[YOLO] > ",
        (_, true, _) => "[PLAN] > ",
        (_, _, 1..=3) => ">",
        _ => "> ",
    };
    (prefix, room - prefix.len())
}

/// A color theme for the TUI chrome. `Red Panda` is the default palette:
/// warm rust-orange, copper, cream and deep charcoal.
pub(super) struct Theme {
    pub name: &'static str,
    pub rust: &'static str,
    pub copper: &'static str,
    pub cream: &'static str,
    pub charcoal: &'static str,
    pub accent: &'static str,
}

pub(super) const RED_PANDA_THEME: Theme = Theme {
    name: "red-panda",
    rust: BANNER_RUST,
    copper: BANNER_COPPER,
    cream: BANNER_CREAM,
    charcoal: BANNER_CHARCOAL,
    accent: COMPOSER_ACCENT,
};

pub(super) const THEMES: [Theme; 3] = [
    RED_PANDA_THEME,
    Theme {
        name: "mono",
        rust: "\x1b[1;37m",
        copper: "\x1b[37m",
        cream: "\x1b[97m",
        charcoal: "\x1b[90m",
        accent: "\x1b[37m",
    },
    Theme {
        name: "ocean",
        rust: "\x1b[38;5;39m",
        copper: "\x1b[38;5;45m",
        cream: "\x1b[38;5;195m",
        charcoal: "\x1b[38;5;240m",
        accent: "\x1b[38;5;45m",
    },
];

static CURRENT_THEME: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub(super) fn current_theme() -> &'static Theme {
    let i = CURRENT_THEME.load(std::sync::atomic::Ordering::Relaxed);
    &THEMES[i.min(THEMES.len() - 1)]
}

pub(super) fn find_theme(name: &str) -> Option<&'static Theme> {
    let key = name.trim().to_ascii_lowercase().replace(['_', ' '], "-");
    let key = if key == "redpanda" { "red-panda" } else { &key };
    THEMES.iter().find(|theme| theme.name == key)
}

pub(super) fn set_theme(name: &str) -> Result<&'static Theme> {
    let Some(theme) = find_theme(name) else {
        bail!(
            "Unknown theme. Choose: {}",
            THEMES.iter().map(|t| t.name).collect::<Vec<_>>().join(", ")
        );
    };
    let index = THEMES
        .iter()
        .position(|candidate| candidate.name == theme.name)
        .unwrap_or(0);
    CURRENT_THEME.store(index, std::sync::atomic::Ordering::Relaxed);
    Ok(theme)
}

// Warm red-panda rust/copper accents for the composer chrome.
pub(super) const COMPOSER_ACCENT: &str = "\x1b[38;5;173m";
pub(super) const COMPOSER_RESET: &str = "\x1b[0m";

/// Mode pill shown inside the composer frame: [ASK], [AUTO] or [YOLO].
pub(super) fn mode_pill(auto: bool, planning: bool) -> &'static str {
    if auto {
        "[YOLO]"
    } else if planning {
        "[ASK]"
    } else {
        "[AUTO]"
    }
}

/// Warm red-panda palette for the startup banner: rust, copper, cream and
/// charcoal accents.
pub(super) const BANNER_RUST: &str = "\x1b[38;5;166m";
pub(super) const BANNER_COPPER: &str = "\x1b[38;5;173m";
pub(super) const BANNER_CREAM: &str = "\x1b[38;5;223m";
pub(super) const BANNER_CHARCOAL: &str = "\x1b[38;5;238m";

/// Startup banner facts shown in the right column: model name, working
/// directory, git branch (when available), context capacity and quick slash
/// hints.
pub(super) struct BannerInfo<'a> {
    pub model: &'a str,
    pub cwd: &'a str,
    pub branch: Option<&'a str>,
    pub used: usize,
    pub budget: usize,
}

/// Render the two-column startup banner: the red panda logo on the left and
/// model/cwd/branch/context/hints on the right. Returns None when the
/// terminal is too narrow or short for the two-column layout.
pub(super) fn startup_banner(info: &BannerInfo, cols: u16, rows: u16) -> Option<String> {
    let (cols, rows) = (usize::from(cols), usize::from(rows));
    // The logo needs 20 cols x 7 rows plus a margin; the right column needs
    // at least 24 cells and the layout needs room for both columns.
    if cols < 48 || rows < 9 {
        return None;
    }
    let left_width = 22.min(cols / 2);
    let right_width = cols.saturating_sub(left_width + 2);
    let theme = current_theme();
    let mut right = Vec::new();
    right.push(format!(
        "{}model {COMPOSER_RESET}{}{}{COMPOSER_RESET}",
        theme.rust,
        theme.cream,
        screen::clip(info.model, right_width.saturating_sub(6))
    ));
    right.push(format!(
        "{}cwd   {COMPOSER_RESET}{}{}{COMPOSER_RESET}",
        theme.copper,
        theme.cream,
        screen::clip(info.cwd, right_width.saturating_sub(6))
    ));
    if let Some(branch) = info.branch {
        right.push(format!(
            "{}git   {COMPOSER_RESET}{}{}{COMPOSER_RESET}",
            theme.copper,
            theme.cream,
            screen::clip(branch, right_width.saturating_sub(6))
        ));
    }
    let capacity = if info.budget == 0 {
        "0/0".to_owned()
    } else {
        format!("{}/{}", info.used, info.budget)
    };
    right.push(format!(
        "{}ctx   {COMPOSER_RESET}{}{capacity}{COMPOSER_RESET}",
        theme.copper, theme.cream
    ));
    right.push(format!(
        "{}{}{COMPOSER_RESET}",
        theme.charcoal,
        screen::clip("/help · /model · /clear · /quit", right_width)
    ));
    let height = right.len().min(7).min(rows);
    let mut out = String::new();
    for row in 0..height {
        if row > 0 {
            out.push('\n');
        }
        let left = if row == 0 {
            format!("{}🐾 red panda{COMPOSER_RESET}", theme.rust)
        } else {
            String::new()
        };
        let right = right.get(row).map(String::as_str).unwrap_or("");
        let pad = left_width.saturating_sub(unicode_width::UnicodeWidthStr::width(left.as_str()));
        out.push_str(&left);
        out.push_str(&" ".repeat(pad));
        out.push(' ');
        out.push_str(right);
    }
    Some(out)
}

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
    let dir = crate::calibrate::session_cache_dir();
    let _ = agent;
    Ok(dir.join(name))
}

/// Show a workspace path without the Windows verbatim prefix (`\\?\`).
fn display_path(path: &std::path::Path) -> String {
    let text = path.display().to_string();
    text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned()
}

fn project_root() -> Result<String> {
    Ok(std::env::current_dir()?
        .canonicalize()?
        .to_string_lossy()
        .trim_start_matches(r"\\?\")
        .to_owned())
}

/// Double-Esc rewind: pressing Esc twice within 500 ms restores the previous
/// user prompt into the input buffer. Returns the prompt to restore when the
/// second press lands inside the window, otherwise records the press time.
fn double_esc_rewind(
    last_esc: &mut Option<std::time::Instant>,
    recall: &[Draft],
    recall_at: usize,
) -> Option<String> {
    let now = std::time::Instant::now();
    let within_window = last_esc
        .map(|t| now.duration_since(t).as_millis() < 500)
        .unwrap_or(false);
    *last_esc = Some(now);
    if !within_window {
        return None;
    }
    recall
        .get(recall_at.checked_sub(1)?.checked_sub(1)?)
        .map(Draft::text)
}

fn ranked_recall(recall: &[Draft], query: &str) -> Option<usize> {
    if query.is_empty() {
        return None;
    }
    if let Some(i) = recall.iter().rposition(|d| d.matches(query)) {
        return Some(i);
    }
    let choices = recall.iter().map(Draft::text).collect::<Vec<_>>();
    let ranked = crate::completion::filtered(&choices, query);
    ranked
        .first()
        .and_then(|best| choices.iter().rposition(|s| s == best))
}
pub fn audit_path(agent: &crate::agent::Agent) -> Result<PathBuf> {
    Ok(session_path(agent)?.with_extension("json.actions.log"))
}
/// Save the active conversation to the workspace's default session file.
pub fn save_session(agent: &crate::agent::Agent) -> Result<()> {
    let path = session_path(agent)?;
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir)?;
    let mut history = agent.history.clone();
    loop {
        let data = serde_json::to_vec(
            &serde_json::json!({"version":1,"model":agent.api.model,"messages":history,"used":agent.used,"root":project_root()?}),
        )?;
        if data.len() <= 32_000_000 {
            let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
            tmp.write_all(&data)?;
            tmp.as_file().sync_all()?;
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
    crate::sessions::restore(agent, &session_path(agent)?)
}

/// Decide whether a `/persist` task should start its retry loop. A task that
/// never ran must not be reported as "failed after 0 attempts"; when cancel is
/// already set we skip the task instead of entering the loop.
fn persist_task_should_run(cancel: &AtomicBool) -> bool {
    !cancel.load(std::sync::atomic::Ordering::Relaxed)
}

/// Clear a stale cancel flag when `/persist` starts so a prior Ctrl+C never
/// skips the first task.
fn persist_reset_cancel(cancel: &AtomicBool) {
    cancel.store(false, std::sync::atomic::Ordering::Relaxed);
}

/// Concise completion status for a `/persist` task that succeeded, so
/// unattended runs show clear progress.
fn persist_done_status(id: u64) -> String {
    format!("✓ Task {id} done")
}

/// Colorize a unified diff for the approval prompt: `+` lines green, `-`
/// lines red and `@@` hunks cyan. Plain lines and diff headers are left
/// untouched.
fn colorize_diff(text: &str) -> String {
    text.lines()
        .map(|line| {
            let color = if line.starts_with('+') {
                "\x1b[32m"
            } else if line.starts_with('-') {
                "\x1b[31m"
            } else if line.starts_with("@@") {
                "\x1b[36m"
            } else {
                ""
            };
            if color.is_empty() {
                line.to_owned()
            } else {
                format!("{color}{line}\x1b[0m")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Map an approval key press to a decision: `y` approves once, `a` approves
/// for the rest of the turn, anything else (including Enter) declines.
fn approval_choice(code: KeyCode, modifiers: KeyModifiers) -> Option<bool> {
    if modifiers != KeyModifiers::NONE {
        return None;
    }
    match code {
        KeyCode::Char('y' | 'Y') => Some(true),
        KeyCode::Char('a' | 'A') => Some(true),
        _ => Some(false),
    }
}

/// Run a verification command; on non-zero exit return a truncated combined
/// stderr/stdout report so it can be fed into the next retry prompt.
pub fn run_verification(cmd: &str) -> Result<()> {
    #[cfg(windows)]
    let mut command = {
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", cmd]);
        c
    };
    #[cfg(not(windows))]
    let mut command = {
        let mut c = std::process::Command::new("sh");
        c.arg("-c").arg(cmd);
        c
    };
    let output = command
        .output()
        .with_context(|| format!("Cannot run verification command: {cmd}"))?;
    if output.status.success() {
        return Ok(());
    }
    let mut report = String::from_utf8_lossy(&output.stderr).into_owned();
    report.push_str(&String::from_utf8_lossy(&output.stdout));
    bail!(
        "Verification `{cmd}` failed:\n{}",
        report.chars().take(4000).collect::<String>()
    )
}

fn checkpoint_draft(path: &std::path::Path, draft: &Draft) -> Result<()> {
    let text = draft.text();
    if text.is_empty() || text.len() > 8_000_000 || draft.images().next().is_some() {
        match fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.into()),
            _ => return Ok(()),
        }
    }
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(text.as_bytes())?;
    tmp.persist(path)?;
    Ok(())
}

fn recover_draft(path: &std::path::Path, draft: &mut Draft) -> Result<bool> {
    let file = match fs::File::open(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        file => file?,
    };
    use std::io::Read;
    let mut text = String::new();
    file.take(8_000_001).read_to_string(&mut text)?;
    draft.paste(Paste::Text(text))?;
    Ok(true)
}

/// Interactive crossterm chat loop. Commands are handled locally; other lines
/// are sent to the agent and its events are rendered as they arrive.
pub fn chat(agent: crate::agent::Agent, max: usize) -> Result<()> {
    chat_with_persistence(agent, max, true)
}
pub fn chat_with_persistence(
    mut agent: crate::agent::Agent,
    max: usize,
    persist: bool,
) -> Result<()> {
    if persist
        && session_path(&agent)?.exists()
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
    let session_started = std::time::Instant::now();
    let mut line = Draft::default();
    let draft_file = if persist && std::env::var("LITHO_RECOVER_DRAFT").as_deref() == Ok("1") {
        Some(session_path(&agent)?.with_extension("draft.txt"))
    } else {
        None
    };
    let mut saved = false;
    let mut stash = Draft::default();
    let mut recall: Vec<Draft> = Vec::new();
    let mut recall_at = 0usize;
    let mut last_esc: Option<std::time::Instant> = None;
    let mut popup = Popup::default();
    let mut workers = crate::workers::Workers::default();
    // Collapsed by default like the Claude Code CLI; Ctrl+O expands tool and
    // command details and persists across turns.
    let details = AtomicBool::new(false);
    let result = (|| -> Result<()> {
        let mut out = Screen::default();
        let ui = out.clone();
        if let Some(path) = &draft_file {
            saved = recover_draft(path, &mut line)?;
            if saved {
                write!(out, "Recovered unsent text. Ctrl+U clears it.\r\n")?;
            }
        }
        loop {
            ui.configure(&agent);
            if popup.active() {
                ui.suggest(&popup.items, popup.selected);
            } else {
                ui.suggest(&[], 0);
            }
            ui.draw(&line, None)?;
            if let Some(path) = &draft_file
                && line.empty()
                && saved
            {
                checkpoint_draft(path, &line)?;
                saved = false;
            }
            // Wait briefly while idle so the red panda can walk; any event
            // resets the idle clock. Unsent drafts still checkpoint after a
            // 300 ms pause.
            let idle = line.empty() && !popup.active();
            let wait = std::time::Duration::from_millis(if idle { IDLE_TICK_MS } else { 300 });
            if !event::poll(wait)? {
                if idle {
                    ui.tick();
                } else if let Some(path) = &draft_file
                    && !line.empty()
                    && !saved
                {
                    checkpoint_draft(path, &line)?;
                    saved = true;
                }
                continue;
            }
            ui.touch();
            match event::read()? {
                Event::Key(key) if key.kind == KeyEventKind::Press => match key.code {
                    KeyCode::Esc => {
                        if let Some(previous) = double_esc_rewind(&mut last_esc, &recall, recall_at)
                        {
                            line = Draft::default();
                            for c in previous.chars() {
                                line.push(c);
                            }
                            popup.refresh(&line);
                        }
                    }
                    KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        if !line.empty() {
                            line.clear();
                            popup.refresh(&line);
                        } else {
                            break;
                        }
                    }
                    KeyCode::Char('d')
                        if key.modifiers.contains(KeyModifiers::CONTROL) && line.empty() =>
                    {
                        break;
                    }

                    KeyCode::Char('v' | 'V')
                        if key
                            .modifiers
                            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                    {
                        match attachments::clipboard().and_then(|p| line.paste(p)) {
                            Ok(()) => {
                                popup.refresh(&line);
                            }
                            Err(e) => {
                                writeln!(out, "\r\n{}", crate::tools::clean(&e.to_string()))?;
                            }
                        }
                    }
                    KeyCode::Char('z') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        line.undo();
                        popup.refresh(&line);
                    }
                    KeyCode::Char('y') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        line.redo();
                        popup.refresh(&line);
                    }
                    KeyCode::Char('r') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        let term = line.text();
                        if let Some(i) = ranked_recall(&recall, &term) {
                            recall_at = i;
                            line = recall[i].clone();
                            popup.refresh(&line);
                        }
                    }
                    KeyCode::Char('s') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        std::mem::swap(&mut line, &mut stash);
                        popup.refresh(&line);
                    }
                    KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        line.clear();
                        popup.refresh(&line);
                    }
                    KeyCode::Char('o') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        let expanded = toggle_details(&details);
                        writeln!(
                            out,
                            "\r\n\x1b[90mTool details {}\x1b[0m",
                            if expanded { "expanded" } else { "collapsed" }
                        )?;
                    }
                    KeyCode::PageUp => ui.scroll(8),
                    KeyCode::PageDown => ui.scroll(-8),
                    KeyCode::Left => line.go(-1),
                    KeyCode::Right => line.go(1),
                    KeyCode::Home => line.go(isize::MIN),
                    KeyCode::End => line.go(isize::MAX),
                    KeyCode::Delete => line.delete(),
                    KeyCode::Enter
                        if key
                            .modifiers
                            .intersects(KeyModifiers::SHIFT | KeyModifiers::ALT) =>
                    {
                        line.push('\n')
                    }
                    KeyCode::Enter if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        line.push('\n')
                    }
                    KeyCode::Enter => {
                        if popup.active() {
                            if !popup.exact_match(&line) {
                                popup.insert(&mut line);
                                popup.refresh(&line);
                                continue;
                            }
                            popup.refresh(&Draft::default());
                        }
                        let draft = std::mem::take(&mut line);
                        // The composer owns no suggestions once a turn starts;
                        // stale popup rows must not linger during the reply.
                        ui.suggest(&[], 0);
                        if let Some(path) = &draft_file
                            && saved
                        {
                            checkpoint_draft(path, &line)?;
                            saved = false;
                        }
                        let mut query = draft.text();
                        let images = draft.images().collect::<Vec<_>>();
                        if query.trim().is_empty() && images.is_empty() {
                            continue;
                        }
                        ui.scroll(isize::MIN);
                        let (left, right) = draft.display_parts();
                        let caption = (left + &right).replace('\n', "\n  ");
                        write!(out, "\r\n\x1b[1m> {caption}\x1b[0m")?;
                        let side = draft.is_command() && query.starts_with("/btw ");
                        let review = draft.is_command() && query.trim() == "/review";
                        if draft.is_command() {
                            query = query.trim().to_string();
                            if query == "/exit" || query == "/quit" {
                                break;
                            }
                            if !persist
                                && matches!(
                                    query.split_whitespace().next(),
                                    Some(
                                        "/sessions"
                                            | "/save"
                                            | "/resume"
                                            | "/load"
                                            | "/branch"
                                            | "/delete"
                                            | "/export"
                                            | "/edit-task"
                                            | "/depends"
                                            | "/unlink-task"
                                            | "/task"
                                            | "/tasks"
                                            | "/done"
                                            | "/reopen"
                                            | "/drop"
                                    )
                                )
                            {
                                writeln!(
                                    out,
                                    "\r\nSession and task storage disabled in ephemeral mode."
                                )?;
                                continue;
                            }
                            if query == "/survey" || query.starts_with("/survey ") {
                                let task = query[7..].trim();
                                let result = while_busy(&ui, &mut line, &cancel, &details, |_| {
                                    crate::survey::generate(&agent.api, task, &cancel)
                                });
                                match result {
                                    Ok(questions) if line.empty() => {
                                        let mut answers = String::new();
                                        for q in questions {
                                            let Some(answer) = pick_with_custom(
                                                &ui,
                                                &q.question,
                                                &q.choices,
                                                "",
                                                true,
                                            )?
                                            else {
                                                answers.clear();
                                                break;
                                            };
                                            answers
                                                .push_str(&format!("\n{} {}", q.question, answer));
                                        }
                                        if answers.is_empty() {
                                            line = draft;
                                        } else {
                                            let prompt =
                                                format!("Task: {task}\nMy preferences:{answers}");
                                            writeln!(
                                                out,
                                                "\r\n{}\r\nReview the draft. Add corrections or press Enter to send. Ctrl+U clears it.",
                                                crate::tools::clean(&prompt).replace('\n', "\r\n")
                                            )?;
                                            line.paste(Paste::Text(prompt))?;
                                        }
                                    }
                                    Ok(_) => writeln!(
                                        out,
                                        "\r\nKept queued input. Run /survey again when ready."
                                    )?,
                                    Err(e) => {
                                        writeln!(
                                            out,
                                            "\r\n{}",
                                            crate::tools::clean(&e.to_string())
                                        )?;
                                        if line.empty() {
                                            line = draft;
                                        }
                                    }
                                }
                                continue;
                            }
                            if query == "/mcp" || query.starts_with("/mcp ") {
                                let args = crate::mcp::arguments(&query[4..]);
                                if !args.is_empty()
                                    && !approve(
                                        &ui,
                                        "Run a configured MCP server with your account permissions?",
                                    )
                                {
                                    continue;
                                }
                                let result = while_busy(&ui, &mut line, &cancel, &details, |_| {
                                    crate::mcp::run(&args, &cancel)
                                });
                                let output = result.unwrap_or_else(|e| format!("{e:#}"));
                                writeln!(out, "\r\n{}", crate::tools::clean(&output))?;
                                continue;
                            }
                            if query == "/history" {
                                crate::history::show(&agent.history)?;
                                ui.invalidate();
                                continue;
                            }
                            if query == "/paste" || query.starts_with("/image ") {
                                let paste = if query == "/paste" {
                                    attachments::clipboard()
                                } else {
                                    attachments::from_path(std::path::Path::new(
                                        query[7..].trim().trim_matches(['"', '\'']),
                                    ))
                                    .map(Paste::Image)
                                };
                                if let Err(e) = paste.and_then(|p| line.paste(p)) {
                                    writeln!(out, "\r\n{}", crate::tools::clean(&e.to_string()))?;
                                }
                                continue;
                            }

                            if query == "/load" {
                                match crate::sessions::names()
                                    .and_then(|names| pick(&ui, "Session", &names, ""))
                                {
                                    Ok(Some(name)) => query = format!("/load {name}"),
                                    Ok(None) => continue,
                                    Err(e) => {
                                        writeln!(
                                            out,
                                            "\r\n{}",
                                            crate::tools::clean(&e.to_string())
                                        )?;
                                        continue;
                                    }
                                }
                            }
                            if query == "/persist" || query.starts_with("/persist ") {
                                persist_reset_cancel(&cancel);
                                let verify = query.strip_prefix("/persist").unwrap_or("").trim();
                                let verify = if verify.is_empty() {
                                    "cargo +stable test --lib".to_owned()
                                } else {
                                    verify.to_owned()
                                };
                                let mut done_titles: Vec<String> = Vec::new();
                                loop {
                                    let Some((id, text)) = crate::tasks::next_ready()? else {
                                        break;
                                    };
                                    writeln!(out, "\r\nPersist: task {id}: {text}")?;
                                    let prompt = if done_titles.is_empty() {
                                        text.clone()
                                    } else {
                                        let handoff = done_titles
                                            .iter()
                                            .rev()
                                            .take(8)
                                            .map(|t| format!("- {t}"))
                                            .collect::<Vec<_>>()
                                            .join("\n");
                                        format!(
                                            "Completed tasks so far:\n{handoff}\n\nNow do this task: {text}"
                                        )
                                    };
                                    let mut attempt = 0;
                                    let mut outcome = Err(anyhow::anyhow!("not started"));
                                    let mut feedback = String::new();
                                    if !persist_task_should_run(&cancel) {
                                        writeln!(out, "\r\nTask {id} skipped: cancelled.")?;
                                        break;
                                    }
                                    while attempt < 3
                                        && !cancel.load(std::sync::atomic::Ordering::Relaxed)
                                    {
                                        attempt += 1;
                                        agent.clear();
                                        let turn_prompt = if feedback.is_empty() {
                                            prompt.clone()
                                        } else {
                                            format!(
                                                "{prompt}\n\nPrevious attempt failed verification:\n{feedback}\nFix the failure and retry."
                                            )
                                        };
                                        feedback.clear();
                                        if let Err(e) = agent.api.wait_ready(&cancel) {
                                            writeln!(
                                                out,
                                                "\r\n{}",
                                                crate::tools::clean(&e.to_string())
                                            )?;
                                            break;
                                        }
                                        outcome = while_busy(
                                            &ui,
                                            &mut line,
                                            &cancel,
                                            &details,
                                            |permit| {
                                                agent.turn_observed(
                                                    (&turn_prompt, &[]),
                                                    max,
                                                    &cancel,
                                                    &mut |_, _| {},
                                                    permit,
                                                    &mut |_, _| {},
                                                )
                                            },
                                        );
                                        if outcome.is_ok()
                                            && let Err(e) = run_verification(&verify)
                                        {
                                            outcome = Err(e);
                                        }
                                        if outcome.is_ok() {
                                            break;
                                        }
                                        writeln!(
                                            out,
                                            "\r\nAttempt {attempt} failed: {}",
                                            crate::tools::clean(
                                                &outcome.as_ref().unwrap_err().to_string()
                                            )
                                        )?;
                                        feedback = outcome
                                            .as_ref()
                                            .unwrap_err()
                                            .to_string()
                                            .chars()
                                            .take(4000)
                                            .collect();
                                    }
                                    match outcome {
                                        Ok(_) => {
                                            writeln!(out, "\r\n{}", persist_done_status(id))?;
                                            crate::tasks::command(&format!("/done {id}"))?;
                                            done_titles.push(text);
                                        }
                                        Err(e) => {
                                            writeln!(
                                                out,
                                                "\r\nTask {id} failed after {attempt} attempts: {}",
                                                crate::tools::clean(&e.to_string())
                                            )?;
                                            break;
                                        }
                                    }
                                }
                                if persist && let Err(e) = save_session(&agent) {
                                    writeln!(out, "\r\nCould not save: {e}")?;
                                }
                                writeln!(out, "\r\nPersist finished.")?;
                                continue;
                            }
                            if query == "/help" {
                                writeln!(
                                    out,
                                    "\r\n{}",
                                    crate::completion::help().replace('\n', "\r\n")
                                )?;
                                continue;
                            }
                            if query == "/summarize" || query.starts_with("/summarize ") {
                                let Some(n) = query
                                    .split_once(' ')
                                    .and_then(|(_, n)| n.trim().parse::<usize>().ok())
                                    .filter(|n| *n > 0)
                                else {
                                    writeln!(
                                        out,
                                        "\r\nUsage: /summarize N (keep at least one recent turn)"
                                    )?;
                                    continue;
                                };
                                writeln!(out, "\r\nSummarizing older messages. Ctrl+C cancels.")?;
                                match while_busy(&ui, &mut line, &cancel, &details, |_| {
                                    crate::summary::summarize(&mut agent, n, &cancel)
                                }) {
                                    Ok(summary) => {
                                        writeln!(out, "\r\n{}", crate::tools::clean(&summary))?;
                                        if persist && let Err(e) = save_session(&agent) {
                                            writeln!(out, "\r\nCould not save: {e}")?;
                                        }
                                    }
                                    Err(e) => writeln!(
                                        out,
                                        "\r\n{}",
                                        crate::tools::clean(&e.to_string())
                                    )?,
                                }
                                continue;
                            }
                            if query.starts_with("/apply ") {
                                let message = workers
                                    .apply(&query, &mut agent.workspace, &mut |preview| {
                                        approve(&ui, preview)
                                    })
                                    .unwrap_or_else(|e| e.to_string());
                                writeln!(out, "\r\n{}", crate::tools::clean(&message))?;
                                continue;
                            }
                            match workers.command(&query, &agent) {
                                Ok(Some(message)) => {
                                    writeln!(
                                        out,
                                        "\r\n{}",
                                        crate::tools::clean(&message).replace('\n', "\r\n")
                                    )?;
                                    continue;
                                }
                                Err(e) => {
                                    writeln!(out, "\r\n{}", crate::tools::clean(&e.to_string()))?;
                                    continue;
                                }
                                Ok(None) => {}
                            }
                            if let Some(arg) = query.strip_prefix("/context ") {
                                let n: usize = arg.trim_end_matches('K').parse().unwrap_or(0);
                                if ![16, 32, 64, 128].contains(&n) || n * 1024 > agent.api.capacity
                                {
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
                            if query == "/theme" || query.starts_with("/theme ") {
                                let arg = query.strip_prefix("/theme").unwrap_or("").trim();
                                if arg.is_empty() {
                                    writeln!(
                                        out,
                                        "\r\nTheme: {} (choose: {})",
                                        current_theme().name,
                                        THEMES
                                            .iter()
                                            .map(|t| t.name)
                                            .collect::<Vec<_>>()
                                            .join(", ")
                                    )?;
                                } else {
                                    match set_theme(arg) {
                                        Ok(theme) => {
                                            ui.invalidate();
                                            writeln!(out, "\r\nTheme: {}", theme.name)?;
                                        }
                                        Err(e) => {
                                            writeln!(
                                                out,
                                                "\r\n{}",
                                                crate::tools::clean(&e.to_string())
                                            )?;
                                        }
                                    }
                                }
                                continue;
                            }
                            if query == "/init" {
                                let root = agent.workspace.root();
                                if let Some(name) = existing_guidance(root) {
                                    writeln!(out, "\r\n{name} already exists.")?;
                                    continue;
                                }
                                let preview = format!(
                                    "Create AGENTS.md in {} with starter project guidance?\n\n{}",
                                    root.display(),
                                    crate::prompts::AGENTS_SCAFFOLD
                                );
                                if approve(&ui, &preview) {
                                    match crate::prompts::scaffold(root) {
                                        Ok(Some(path)) => {
                                            writeln!(out, "\r\nCreated {}", path.display())?;
                                        }
                                        Ok(None) => {
                                            writeln!(out, "\r\nProject guidance already exists.")?;
                                        }
                                        Err(e) => {
                                            writeln!(
                                                out,
                                                "\r\n{}",
                                                crate::tools::clean(&e.to_string())
                                            )?;
                                        }
                                    }
                                } else {
                                    writeln!(out, "\r\nInit cancelled.")?;
                                }
                                continue;
                            }
                            if query == "/doctor" {
                                let report = crate::doctor::report();
                                writeln!(
                                    out,
                                    "\r\n{}",
                                    doctor_card(&report).replace('\n', "\r\n")
                                )?;
                                continue;
                            }
                            if query == "/model" || query.starts_with("/model ") {
                                let current = crate::tools::clean(&agent.api.model);
                                let options = model_options(&current);
                                if let Some(choice) =
                                    pick_with_custom(&ui, "Model", &options, "", true)?
                                {
                                    agent.api.model = crate::tools::clean(&choice);
                                    ui.invalidate();
                                    writeln!(out, "\r\nModel: {}", agent.api.model)?;
                                } else {
                                    writeln!(out, "\r\nModel picker cancelled")?;
                                }
                                continue;
                            }
                            if query == "/tasks ui" {
                                let tasks = crate::tasks::entries()?;
                                if tasks.is_empty() {
                                    writeln!(
                                        out,
                                        "\r\nNo tasks for this project. Add one with /task TEXT"
                                    )?;
                                    continue;
                                }
                                let labels = task_picker_labels(&tasks);
                                let Some(label) = pick(&ui, "Task", &labels, "")? else {
                                    writeln!(out, "\r\nTask picker cancelled")?;
                                    continue;
                                };
                                let Some(id) = parse_task_id(&label) else {
                                    writeln!(out, "\r\nCould not read the selected task")?;
                                    continue;
                                };
                                let Some((_, done, text)) =
                                    tasks.iter().find(|(task_id, _, _)| *task_id == id)
                                else {
                                    writeln!(out, "\r\nSelected task no longer exists")?;
                                    continue;
                                };
                                let actions = task_action_labels();
                                let Some(action) =
                                    pick(&ui, &format!("Action for task {id}"), &actions, "")?
                                else {
                                    writeln!(out, "\r\nTask picker cancelled")?;
                                    continue;
                                };
                                if action == "Run task" {
                                    write!(
                                        out,
                                        "\r\nTask {id} loaded into the composer. Press Enter to run."
                                    )?;
                                    for ch in format!("Run this task:\n{text}").chars() {
                                        line.push(ch);
                                    }
                                    continue;
                                }
                                if let Some(command) = task_action_command(&action, id, *done) {
                                    let notice = crate::tasks::command(&command)?
                                        .unwrap_or_else(|| "Task updated".into());
                                    writeln!(
                                        out,
                                        "\r\n{}",
                                        crate::tools::clean(&notice).replace('\n', "\r\n")
                                    )?;
                                }
                                continue;
                            }
                            if query == "/status" {
                                let model = crate::tools::clean(&agent.api.model);
                                let (adds, dels) = diff_stats(&agent.workspace.diff());
                                let tasks = crate::tasks::summary_counts().unwrap_or((0, 0, 0));
                                let card = status_card(
                                    &model,
                                    agent.used,
                                    agent.budget,
                                    session_started.elapsed().as_secs(),
                                    adds,
                                    dels,
                                    tasks,
                                    agent.history.len(),
                                    &agent.workspace.access,
                                );
                                writeln!(out, "\r\n{}", card.replace('\n', "\r\n"))?;
                                continue;
                            }
                            if matches!(
                                query.as_str(),
                                "/yolo" | "/yolo on" | "/yolo off" | "/plan" | "/plan off"
                            ) {
                                agent.planning = query == "/plan";
                                let auto = query == "/yolo on"
                                    || (query == "/yolo" && agent.workspace.access != "auto");
                                agent.workspace.access = if auto {
                                    "auto"
                                } else if agent.planning {
                                    "read"
                                } else {
                                    "ask"
                                }
                                .to_owned();
                                writeln!(
                                    out,
                                    "\r\n{}",
                                    if auto {
                                        "YOLO enabled. Edits and unsandboxed commands run without confirmation."
                                    } else if agent.planning {
                                        "Planning with read-only tools."
                                    } else {
                                        "Ask before editing or running commands."
                                    }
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
                                    agent.planning = false;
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
                                if let Err(e) =
                                    while_busy(&ui, &mut line, &cancel, &details, |_| {
                                        crate::calibrate::calibrate(&agent.api, &cancel, |s| {
                                            let _ = writeln!(out, "\r\n{}", crate::tools::clean(s));
                                        })
                                    })
                                {
                                    writeln!(out, "\r\n{}", crate::tools::clean(&e.to_string()))?;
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
                                out.clear();
                                if persist {
                                    save_session(&agent)?;
                                }
                                continue;
                            }
                            if query == "/undo" {
                                writeln!(
                                    out,
                                    "\r\n{}",
                                    agent.workspace.undo(&mut |preview| approve(&ui, preview))?
                                )?;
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
                                    Err(e) => writeln!(
                                        out,
                                        "\r\n{}",
                                        crate::tools::clean(&e.to_string())
                                    )?,
                                }
                                continue;
                            }

                            if side {
                                query = query[5..].trim().to_string();
                            } else if let Some(expanded) =
                                crate::prompts::expand_command(agent.workspace.root(), &query)
                            {
                                query = expanded;
                            } else if let Some(spec) = query.strip_prefix("/skill ") {
                                let (name, task) = spec.split_once(' ').unwrap_or((spec, ""));
                                match crate::prompts::apply(name, task) {
                                    Ok(input) => query = input,
                                    Err(e) => {
                                        writeln!(
                                            out,
                                            "\r\n{}",
                                            crate::tools::clean(&e.to_string())
                                        )?;
                                        continue;
                                    }
                                }
                            } else if review {
                                if agent.workspace.access == "none" {
                                    writeln!(out, "\r\nReview requires read access.")?;
                                    continue;
                                }
                                match crate::review::review_context() {
                                    Ok(prompt) => query = prompt,
                                    Err(e) => {
                                        writeln!(
                                            out,
                                            "\r\n{}",
                                            crate::tools::clean(&e.to_string())
                                        )?;
                                        continue;
                                    }
                                }
                            } else {
                                let response = if matches!(
                                    query.as_str(),
                                    "/git" | "/changes" | "/staged" | "/branches" | "/branch"
                                ) {
                                    crate::review::command(&query)
                                } else {
                                    crate::tasks::command(&query).and_then(|notice| match notice {
                                        Some(n) => Ok(Some(n)),
                                        None => crate::sessions::command(&mut agent, &query),
                                    })
                                };
                                let notice = match response {
                                    Ok(Some(text)) => text,
                                    Ok(None) => "Unknown command. Use /help".into(),
                                    Err(e) => e.to_string(),
                                };
                                writeln!(
                                    out,
                                    "\r\n{}",
                                    crate::tools::clean(&notice).replace('\n', "\r\n")
                                )?;
                                continue;
                            }
                        } else if draft.plain() && query.contains('@') {
                            match crate::review::expand_mentions(&query, &mut agent.workspace) {
                                Ok(expanded) => query = expanded,
                                Err(e) => {
                                    writeln!(out, "\r\n{}", crate::tools::clean(&e.to_string()))?;
                                    line = draft;
                                    continue;
                                }
                            }
                        }
                        recall.push(draft.clone());
                        if recall.len() > 32 {
                            recall.remove(0);
                        }
                        recall_at = recall.len();

                        cancel.store(false, std::sync::atomic::Ordering::Relaxed);
                        let mut markdown = MarkdownStream {
                            no_color: !screen::color(),
                            ..Default::default()
                        };
                        writeln!(out)?;
                        let mut last_error = String::new();
                        let mut render = |kind: &str, p: Value| {
                            let get = |key: &str| {
                                crate::tools::clean(
                                    p.get(key)
                                        .and_then(Value::as_str)
                                        .or_else(|| p.as_str())
                                        .unwrap_or_default(),
                                )
                            };
                            if matches!(kind, "tool" | "toolResult" | "status") {
                                if let Some(last) = markdown.finish() {
                                    let _ = writeln!(out, "{last}");
                                }
                                out.partial("");
                            }
                            match kind {
                                "text" => {
                                    let text = get("text");
                                    out.stream(screen::estimate_stream_tokens(&text));
                                    for line in markdown.push(&text) {
                                        let _ = write!(out, "{line}");
                                    }
                                    out.partial(&markdown.pending);
                                    out.status("Writing");
                                }
                                "status" => {
                                    let label = get("status");
                                    if label != last_error {
                                        out.status(&label)
                                    }
                                }
                                "tool" => {
                                    let name = get("name");
                                    out.status(&format!("Running {name}"));
                                    let _ = writeln!(out, "\x1b[36m● {name}\x1b[0m");
                                    let expanded =
                                        details.load(std::sync::atomic::Ordering::Relaxed);
                                    let summary = tool_summary_line(&p, expanded);
                                    let _ = writeln!(out, "\x1b[90m{summary}\x1b[0m");
                                    if expanded {
                                        tool_details(&p, &mut |line| {
                                            let _ = writeln!(out, "{line}");
                                        });
                                    }
                                }
                                "toolResult" => {
                                    last_error = get("error");
                                    if last_error.is_empty() {
                                        let _ = writeln!(out, "  \x1b[32m✓ Done\x1b[0m");
                                    } else {
                                        let _ = writeln!(out, "  \x1b[31m× {last_error}\x1b[0m");
                                    }
                                }
                                _ => (),
                            }
                        };
                        let saved = side.then(|| (agent.history.clone(), agent.used));
                        let access = agent.workspace.access.clone();
                        let plan = agent.planning;
                        if review || side {
                            agent.workspace.access =
                                if access == "none" { "none" } else { "read" }.into();
                            agent.planning = false;
                        }
                        let outcome = while_busy(&ui, &mut line, &cancel, &details, |permit| {
                            agent.turn_with((&query, &images), max, &cancel, &mut render, permit)
                        });
                        out.partial("");
                        if let Some(last) = markdown.finish() {
                            write!(out, "{}", last)?;
                        }
                        if let Some((history, used)) = saved {
                            agent.history = history;
                            agent.used = used;
                        }
                        agent.workspace.access = access;
                        agent.planning = plan;
                        match outcome {
                            Err(e) => {
                                writeln!(out, "\r\n{}", crate::tools::clean(&e.to_string()))?;
                                if line.empty() {
                                    line = draft;
                                }
                            }
                            Ok(_) => {
                                write!(out, "{}", terminal_bell())?;
                                if persist && let Err(e) = save_session(&agent) {
                                    writeln!(
                                        out,
                                        "\r\nSession was not saved: {}",
                                        crate::tools::clean(&e.to_string())
                                    )?;
                                }
                            }
                        }
                        writeln!(out, "\r\n")?;
                    }
                    KeyCode::Tab if line.is_command() => {
                        if popup.active() {
                            popup.insert(&mut line);
                            popup.refresh(&Draft::default());
                        } else {
                            let matches = complete_commands(agent.workspace.root(), &line.text());
                            if let [one] = matches.as_slice() {
                                line.go(isize::MAX);
                                for c in one[line.text().len()..].chars() {
                                    line.push(c);
                                }
                                popup.refresh(&Draft::default());
                            } else if !matches.is_empty() {
                                writeln!(out, "\r\n{}", matches.join("   "))?;
                            }
                        }
                    }
                    KeyCode::Tab if line.mention().is_some() => {
                        let token = line.mention().unwrap();
                        let listing = agent.workspace.run(
                            "list_files",
                            &serde_json::json!({}),
                            &mut |_| false,
                            &AtomicBool::new(false),
                        );
                        let result = listing.and_then(|paths| {
                            let choices = paths
                                .lines()
                                .filter(|p| {
                                    !p.chars().any(|c| c.is_control() || c.is_whitespace())
                                        && crate::tools::clean(p) == *p
                                })
                                .map(str::to_owned)
                                .collect::<Vec<_>>();
                            pick(&ui, "File", &choices, &token)
                        });
                        match result {
                            Ok(Some(path)) => {
                                for _ in token.chars() {
                                    line.pop();
                                }
                                for c in path.chars() {
                                    line.push(c)
                                }
                                line.push(' ');
                            }
                            Ok(None) => {}
                            Err(e) => writeln!(out, "\r\n{}", crate::tools::clean(&e.to_string()))?,
                        }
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
                    KeyCode::Up if popup.active() => popup.move_selection(-1),
                    KeyCode::Up if !recall.is_empty() => {
                        recall_at = recall_at.saturating_sub(1);
                        line = recall[recall_at].clone();
                    }
                    KeyCode::Down if popup.active() => popup.move_selection(1),
                    KeyCode::Down if recall_at < recall.len() => {
                        recall_at += 1;
                        line = recall.get(recall_at).cloned().unwrap_or_default();
                    }
                    KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                        line.push(c);
                        popup.refresh(&line);
                    }
                    KeyCode::Backspace => {
                        line.pop();
                        popup.refresh(&line);
                    }
                    _ => {}
                },
                Event::Paste(s) => match line.paste(Paste::Text(s)) {
                    Ok(()) => {
                        popup.refresh(&line);
                    }
                    Err(e) => {
                        writeln!(out, "\r\n{e}")?;
                    }
                },
                // Reflow on rotation and mobile keyboard changes.
                Event::Resize(_, _) => continue,
                Event::Mouse(m) => match m.kind {
                    MouseEventKind::ScrollUp => ui.scroll(3),
                    MouseEventKind::ScrollDown => ui.scroll(-3),
                    _ => {}
                },
                _ => {}
            }
        }
        Ok(())
    })();
    let cleanup = execute!(
        out,
        cursor::Show,
        DisableBracketedPaste,
        terminal::LeaveAlternateScreen
    );
    terminal::disable_raw_mode()?;
    cleanup?;
    result
}

fn approve(ui: &Screen, preview: &str) -> bool {
    ui.scroll(isize::MIN);
    let mut out = ui.clone();
    let preview = crate::tools::clean(preview);
    let preview = if screen::color() {
        colorize_diff(&preview)
    } else {
        preview
    };
    let _ = writeln!(out, "\n{preview}");
    loop {
        if ui
            .draw(
                &Draft::default(),
                Some("Approve? [y]es / [a]lways (this turn) / [N]o "),
            )
            .is_err()
        {
            return false;
        }
        match event::read() {
            Ok(Event::Key(k)) if k.kind == KeyEventKind::Press => match k.code {
                KeyCode::PageUp => ui.scroll(8),
                KeyCode::PageDown => ui.scroll(-8),
                code => {
                    ui.scroll(isize::MIN);
                    let yes = approval_choice(code, k.modifiers).unwrap_or(false);
                    let _ = writeln!(out, "{}", if yes { "Approved" } else { "Declined" });
                    return yes;
                }
            },
            Ok(Event::Key(_) | Event::Resize(..)) => continue,
            Ok(Event::Mouse(m)) => match m.kind {
                MouseEventKind::ScrollUp => ui.scroll(3),
                MouseEventKind::ScrollDown => ui.scroll(-3),
                _ => {}
            },
            _ => return false,
        }
    }
}
// Only the UI thread reads terminal events. The worker waits for each approval.
// Typed input during generation is a draft and is never submitted automatically.
// Collapsed by default like the Claude Code CLI; Ctrl+O expands tool and
// command details and persists across turns.
fn tool_details(p: &Value, emit: &mut dyn FnMut(&str)) {
    if let Some(obj) = p["input"].as_object() {
        for (k, v) in obj {
            let s = match v {
                Value::String(s) => s.lines().next().unwrap_or("").to_string(),
                other => other.to_string(),
            };
            let short: String = s.chars().take(120).collect();
            emit(&format!("  \x1b[90m{k} {short}\x1b[0m"));
        }
    }
}
fn toggle_details(details: &AtomicBool) -> bool {
    use std::sync::atomic::Ordering;
    let expanded = !details.load(Ordering::Relaxed);
    details.store(expanded, Ordering::Relaxed);
    expanded
}
/// Pure formatter for the collapsed tool-output summary line, e.g.
/// `▸ Read(path) · 12 lines`. `▾` is used when the details are expanded.
fn collapsed_tool_summary(name: &str, path: &str, lines: usize, expanded: bool) -> String {
    let marker = if expanded { '▾' } else { '▸' };
    format!("{marker} {name}({path}) · {lines} lines")
}
/// Animated spinner frames cycled while reasoning tokens stream in.
#[allow(dead_code)] // Reserved for the collapsible reasoning header.
const SPINNER_FRAMES: [char; 10] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
/// Pure formatter for the collapsible reasoning header line, e.g.
/// `⠋ Thinking… (3s)`. `frame` indexes into the spinner frames and wraps
/// around; `elapsed_secs` is the reasoning duration in whole seconds.
#[allow(dead_code)] // Reserved for the collapsible reasoning header.
fn thinking_header(frame: usize, elapsed_secs: u64) -> String {
    let glyph = SPINNER_FRAMES[frame % SPINNER_FRAMES.len()];
    format!("{glyph} Thinking… ({elapsed_secs}s)")
}
/// Build the compact summary line for a tool event: the target is the first
/// string input value (usually a path), and the line count is the number of
/// lines in that value. Falls back to `name(?) · 0 lines` when no string
/// input exists.
fn tool_summary_line(p: &Value, expanded: bool) -> String {
    let name = p["name"].as_str().unwrap_or("tool");
    let (path, lines) = p["input"]
        .as_object()
        .and_then(|obj| obj.values().find_map(Value::as_str))
        .map(|s| (s.to_string(), s.lines().count()))
        .unwrap_or_else(|| ("?".to_string(), 0));
    collapsed_tool_summary(name, &path, lines, expanded)
}
/// Filter `/` slash commands or `@` file paths matching `prefix`,
/// returning at most 5 candidates in their original order.
fn filter_matches<'a>(candidates: impl Iterator<Item = &'a str>, prefix: &str) -> Vec<&'a str> {
    candidates
        .filter(|item| item.starts_with(prefix))
        .take(5)
        .collect()
}
/// Build the 8-cell context usage bar shown in the bottom status bar.
/// `used` and `budget` are token counts; the filled cells scale to 8 cells.
/// Terminal BEL character, emitted when an assistant turn finishes.
fn terminal_bell() -> char {
    '\x07'
}

/// Format an elapsed session duration for the status card.
fn format_duration(secs: u64) -> String {
    if secs >= 3600 {
        format!("{}h {:02}m", secs / 3600, (secs % 3600) / 60)
    } else if secs >= 60 {
        format!("{}m {:02}s", secs / 60, secs % 60)
    } else {
        format!("{secs}s")
    }
}

/// Count added and removed lines in a unified diff, ignoring file headers.
fn diff_stats(diff: &str) -> (usize, usize) {
    let mut adds = 0;
    let mut dels = 0;
    for line in diff.lines() {
        if line.starts_with('+') && !line.starts_with("+++") {
            adds += 1;
        } else if line.starts_with('-') && !line.starts_with("---") {
            dels += 1;
        }
    }
    (adds, dels)
}

/// Render `/status` as a bordered five-row card inside the terminal.
#[allow(clippy::too_many_arguments)]
fn status_card(
    model: &str,
    used: usize,
    budget: usize,
    elapsed_secs: u64,
    additions: usize,
    deletions: usize,
    tasks: (usize, usize, usize),
    messages: usize,
    access: &str,
) -> String {
    let lines = [
        format!("model    {model}"),
        format!("tokens   {used}/{budget} · {messages} messages"),
        format!("duration {}", format_duration(elapsed_secs)),
        format!("diff     +{additions} -{deletions}"),
        format!(
            "tasks    {} open · {} done · {} blocked",
            tasks.0, tasks.1, tasks.2
        ),
        format!("access   {access}"),
    ];
    let width = lines
        .iter()
        .map(|line| unicode_width::UnicodeWidthStr::width(line.as_str()))
        .max()
        .unwrap_or(0)
        .max(8);
    let accent = current_theme().accent;
    let reset = COMPOSER_RESET;
    let mut out = String::new();
    out.push_str(&format!(
        "{accent}╭─ status {}╮{reset}\n",
        "─".repeat(width - 7)
    ));
    for line in &lines {
        let pad = width.saturating_sub(unicode_width::UnicodeWidthStr::width(line.as_str()));
        out.push_str(&format!(
            "{accent}│{reset} {line}{} {accent}│{reset}\n",
            " ".repeat(pad)
        ));
    }
    out.push_str(&format!("{accent}╰{}╯{reset}", "─".repeat(width + 2)));
    out
}

fn context_bar(used: usize, budget: usize) -> String {
    const CELLS: usize = 8;
    let filled = if budget == 0 {
        0
    } else {
        (used.min(budget) * CELLS).div_ceil(budget)
    };
    format!("{}{}", "█".repeat(filled), "░".repeat(CELLS - filled))
}
/// Build the git branch badge for the bottom status bar. Returns None when
/// the branch cannot be determined (not a repo, or detached HEAD).
fn branch_badge(root: &std::path::Path) -> Option<String> {
    let head = std::fs::read_to_string(root.join(".git/HEAD")).ok()?;
    let head = head.trim();
    let branch = head.strip_prefix("ref: refs/heads/")?;
    if branch.is_empty() {
        None
    } else {
        Some(branch.to_owned())
    }
}
/// Combine built-in and custom Markdown slash commands.
fn complete_commands(root: &std::path::Path, input: &str) -> Vec<String> {
    let mut found = crate::completion::complete(input);
    found.extend(
        crate::prompts::custom_command_names(root)
            .into_iter()
            .filter(|name| name.starts_with(input)),
    );
    found.sort();
    found.dedup();
    found
}

/// Completion popup state for the prompt: candidates plus the selected index.
#[derive(Clone, Default)]
struct Popup {
    items: Vec<String>,
    selected: usize,
}
impl Popup {
    fn active(&self) -> bool {
        !self.items.is_empty()
    }
    /// True when the typed command already exactly matches the highlighted
    /// completion, so Enter should submit instead of inserting it again.
    fn exact_match(&self, draft: &Draft) -> bool {
        self.active()
            && self
                .items
                .get(self.selected)
                .is_some_and(|item| *item == draft.text())
    }
    /// Rebuild candidates from the current draft token; returns false when the
    /// token has no matches, which also clears any prior popup.
    fn refresh(&mut self, draft: &Draft) -> bool {
        self.items.clear();
        self.selected = 0;
        if draft.plain() && draft.at_end() {
            let text = draft.text();
            if let Some(token) = text.rsplit(char::is_whitespace).next() {
                if let Some(_prefix) = token.strip_prefix('@') {
                    // File paths are resolved lazily by the Tab handler; the
                    // popup only lists slash commands inline.
                    self.items = Vec::new();
                } else if token.starts_with('/') && !token.contains(' ') {
                    let root = std::env::current_dir().unwrap_or_default();
                    let matches = complete_commands(&root, token);
                    self.items = filter_matches(matches.iter().map(String::as_str), token)
                        .into_iter()
                        .map(str::to_owned)
                        .collect();
                }
            }
        }
        self.active()
    }
    fn move_selection(&mut self, delta: isize) {
        if self.active() {
            let count = self.items.len() as isize;
            self.selected = (self.selected as isize + delta).rem_euclid(count) as usize;
        }
    }
    /// Replace the typed token with the selected candidate.
    fn insert(&mut self, draft: &mut Draft) {
        if let Some(item) = self.items.get(self.selected).cloned() {
            let text = draft.text();
            let token = text
                .rsplit(char::is_whitespace)
                .next()
                .unwrap_or_default()
                .to_owned();
            for _ in token.chars() {
                draft.pop();
            }
            for c in item.chars() {
                draft.push(c)
            }
        }
    }
}
fn while_busy<T: Send>(
    ui: &Screen,
    draft: &mut Draft,
    cancel: &AtomicBool,
    _details: &AtomicBool,
    work: impl FnOnce(&mut dyn FnMut(&str) -> bool) -> Result<T> + Send,
) -> Result<T> {
    use std::sync::{atomic::Ordering, mpsc};
    cancel.store(false, Ordering::Release);
    ui.suggest(&[], 0);
    ui.status("Working");
    ui.draw(draft, None)?;
    let result = std::thread::scope(|scope| {
        let (request, requests) = mpsc::channel::<String>();
        let (answer, answers) = mpsc::channel::<bool>();
        let handle = scope.spawn(move || {
            work(&mut |preview| {
                if cancel.load(Ordering::Acquire) || request.send(preview.to_owned()).is_err() {
                    return false;
                }
                answers.recv().unwrap_or(false)
            })
        });
        let mut last = std::time::Instant::now();
        while !handle.is_finished() {
            if last.elapsed().as_millis() >= 50 {
                if let Err(e) = ui.draw(draft, None) {
                    cancel.store(true, Ordering::Release);
                    drop(answer);
                    return Err(e);
                }
                last = std::time::Instant::now();
            }
            if let Ok(preview) = requests.try_recv() {
                let allowed = !cancel.load(Ordering::Acquire) && approve(ui, &preview);
                let _ = answer.send(allowed);
                continue;
            }
            match event::poll(std::time::Duration::from_millis(20)).and_then(|ready| {
                if ready {
                    event::read().map(Some)
                } else {
                    Ok(None)
                }
            }) {
                Ok(Some(Event::Key(k)))
                    if k.kind == KeyEventKind::Press
                        && matches!(k.code, KeyCode::PageUp | KeyCode::PageDown) =>
                {
                    ui.scroll(if k.code == KeyCode::PageUp { 8 } else { -8 });
                }
                Ok(Some(Event::Mouse(m))) => match m.kind {
                    MouseEventKind::ScrollUp => ui.scroll(3),
                    MouseEventKind::ScrollDown => ui.scroll(-3),
                    _ => {}
                },
                Ok(Some(e)) => {
                    if let Err(e) = buffer_input(draft, cancel, e) {
                        let _ = writeln!(ui.clone(), "\n{}", crate::tools::clean(&e.to_string()));
                    }
                }
                Ok(None) => {}
                Err(e) => {
                    cancel.store(true, Ordering::Release);
                    drop(answer);
                    return Err(e.into());
                }
            }
        }
        handle
            .join()
            .map_err(|_| anyhow::anyhow!("Request worker stopped unexpectedly"))?
    });
    ui.status("");
    result
}
fn buffer_input(draft: &mut Draft, cancel: &AtomicBool, input: Event) -> Result<()> {
    match input {
        Event::Paste(text) => draft.paste(Paste::Text(text))?,
        Event::Key(k) if k.kind == KeyEventKind::Press => match k.code {
            KeyCode::Char('c' | 'C') if k.modifiers.contains(KeyModifiers::CONTROL) => {
                cancel.store(true, std::sync::atomic::Ordering::Release)
            }
            KeyCode::Char('v' | 'V')
                if k.modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                draft.paste(attachments::clipboard()?)?
            }
            KeyCode::Char(c) if !k.modifiers.contains(KeyModifiers::CONTROL) => draft.push(c),
            KeyCode::Backspace => draft.pop(),
            // Windows Terminal may deliver Enter as \r or \r\n; normalize to \n
            // so burst keystrokes never submit the draft prematurely.
            KeyCode::Enter => draft.push('\n'),
            _ => {}
        },
        _ => {}
    }
    Ok(())
}

fn existing_guidance(root: &std::path::Path) -> Option<String> {
    crate::prompts::DEFAULT_INSTRUCTION_FILES
        .iter()
        .find(|name| root.join(name).is_file())
        .map(|name| (*name).to_owned())
}

/// Format offline diagnostics for the `/doctor` TUI command.
fn doctor_card(report: &Value) -> String {
    let check = |key: &str| {
        if report.get(key).and_then(Value::as_bool).unwrap_or(false) {
            "ok"
        } else {
            "issue"
        }
    };
    format!(
        "Doctor\n  version    {}\n  platform   {} {}\n  model      {}\n  policy     {}\n  offline    {}\n  interactive {}",
        report.get("version").and_then(Value::as_str).unwrap_or("?"),
        report.get("os").and_then(Value::as_str).unwrap_or("?"),
        report.get("arch").and_then(Value::as_str).unwrap_or("?"),
        check("modelConfigValid"),
        check("policyValid"),
        report
            .get("offline")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        report
            .get("interactive")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    )
}

/// Move a picker selection with wrap-around; an empty list stays at zero.
fn picker_next(index: usize, count: usize, delta: isize) -> usize {
    if count == 0 {
        0
    } else {
        (index as isize + delta).rem_euclid(count as isize) as usize
    }
}

/// Candidate models for the `/model` picker: the current model first, then
/// any comma-separated extras from LITHO_MODELS.
fn model_options(current: &str) -> Vec<String> {
    let mut options = Vec::new();
    let current = current.trim();
    if !current.is_empty() {
        options.push(current.to_owned());
    }
    if let Ok(extra) = std::env::var("LITHO_MODELS") {
        for name in extra.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            if !options.iter().any(|existing| existing == name) {
                options.push(name.to_owned());
            }
        }
    }
    if options.is_empty() {
        options.push("default".into());
    }
    options
}

fn task_picker_labels(tasks: &[(u64, bool, String)]) -> Vec<String> {
    tasks
        .iter()
        .map(|(id, done, text)| format!("{id} [{}] {}", if *done { "done" } else { "open" }, text))
        .collect()
}

fn parse_task_id(label: &str) -> Option<u64> {
    label.split_whitespace().next()?.parse().ok()
}

fn task_action_labels() -> Vec<String> {
    ["Toggle done", "Drop", "Run task"]
        .into_iter()
        .map(str::to_owned)
        .collect()
}

fn task_action_command(action: &str, id: u64, done: bool) -> Option<String> {
    match action {
        "Toggle done" => Some(format!("/{} {id}", if done { "reopen" } else { "done" })),
        "Drop" => Some(format!("/drop {id}")),
        _ => None,
    }
}

fn pick(ui: &Screen, label: &str, options: &[String], initial: &str) -> Result<Option<String>> {
    pick_with_custom(ui, label, options, initial, false)
}

fn pick_with_custom(
    ui: &Screen,
    label: &str,
    options: &[String],
    initial: &str,
    custom: bool,
) -> Result<Option<String>> {
    anyhow::ensure!(!options.is_empty(), "No available entries");
    let mut filter = crate::tools::clean(initial);
    let mut index = 0usize;
    ui.scroll(isize::MIN);
    let mut out = ui.clone();
    let label = crate::tools::clean(label);
    writeln!(
        out,
        "\r\n{label}: type to filter, arrows to browse, Enter to choose, Esc to cancel"
    )?;
    if custom {
        writeln!(
            out,
            "\r\nType = followed by your own answer for a custom response."
        )?;
    }
    let result = loop {
        let typed = filter
            .strip_prefix('=')
            .map(str::trim)
            .filter(|s| custom && !s.is_empty());
        let found = if let Some(text) = typed {
            vec![text]
        } else if filter.is_empty() {
            options.iter().map(String::as_str).collect()
        } else {
            crate::completion::filtered(options, &filter)
        };
        let selected = found.get(index).copied().unwrap_or("No match");
        let count = found.len();
        let (cols, rows) = terminal::size()?;
        let limit = usize::from(rows.saturating_sub(5)).clamp(1, 5);
        let start = index
            .saturating_sub(limit / 2)
            .min(count.saturating_sub(limit));
        let mut menu = String::new();
        for (i, option) in found.iter().enumerate().skip(start).take(limit) {
            let option = screen::clip(
                &crate::tools::clean(option),
                usize::from(cols.saturating_sub(3)),
            );
            if i == index {
                menu.push_str(&format!("\n\x1b[36m› {option}\x1b[0m"))
            } else {
                menu.push_str(&format!("\n  {option}"))
            }
        }
        if count == 0 {
            menu.push_str("\nNo match")
        }
        ui.partial(&menu);
        let display = format!("[{}/{}] > {}", (index + 1).min(count), count, filter);
        ui.draw(&Draft::default(), Some(&display))?;
        let Event::Key(key) = event::read()? else {
            continue;
        };
        if key.kind != KeyEventKind::Press {
            continue;
        }
        match key.code {
            KeyCode::Esc => break None,
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => break None,
            KeyCode::Enter if count > 0 => break Some(selected.to_owned()),
            KeyCode::Down if count > 0 => index = picker_next(index, count, 1),
            KeyCode::Up if count > 0 => index = picker_next(index, count, -1),
            KeyCode::Backspace => {
                filter.pop();
                index = 0;
            }
            KeyCode::Char(c)
                if !c.is_control()
                    && crate::tools::clean(&c.to_string()) == c.to_string()
                    && filter.len() < 512 =>
            {
                filter.push(c);
                index = 0;
            }
            _ => {}
        }
    };
    ui.partial("");
    writeln!(
        out,
        "{}",
        result
            .as_deref()
            .map(crate::tools::clean)
            .unwrap_or_else(|| "Cancelled".into())
    )?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn custom_markdown_commands_join_completion_and_expansion() {
        let dir = tempfile::tempdir().unwrap();
        let commands = dir.path().join(".lithocode/commands");
        std::fs::create_dir_all(&commands).unwrap();
        std::fs::write(
            commands.join("deploy-check.md"),
            "Run deployment checks for $ARGUMENTS",
        )
        .unwrap();
        let matches = complete_commands(dir.path(), "/deploy");
        assert!(matches.contains(&"/deploy-check".to_owned()), "{matches:?}");
        assert_eq!(
            crate::prompts::expand_command(dir.path(), "/deploy-check staging").as_deref(),
            Some("Run deployment checks for staging")
        );
        assert_eq!(crate::prompts::expand_command(dir.path(), "/unknown"), None);
    }
    #[test]
    fn popup_lists_commands_and_inserts_selection() {
        let mut popup = Popup::default();
        let mut line = Draft::default();
        for c in "/hel".chars() {
            line.push(c)
        }
        assert!(popup.refresh(&line));
        assert!(popup.items.contains(&"/help".to_owned()));
        assert_eq!(popup.selected, 0);
        popup.move_selection(1);
        popup.move_selection(-1);
        assert_eq!(popup.selected, 0);
        popup.insert(&mut line);
        assert_eq!(line.text(), "/help");
        // A plain token or empty draft leaves the popup inactive.
        line.clear();
        line.push('x');
        assert!(!popup.refresh(&line));
        assert!(!popup.active());
    }
    #[test]
    fn popup_wraps_selection_and_stays_within_five() {
        let mut popup = Popup::default();
        let mut line = Draft::default();
        for c in "/".chars() {
            line.push(c)
        }
        assert!(popup.refresh(&line));
        assert!(popup.items.len() <= 5);
        popup.move_selection(-1);
        assert_eq!(popup.selected, popup.items.len() - 1);
        popup.move_selection(1);
        assert_eq!(popup.selected, 0);
    }
    #[test]
    fn filter_matches_limits_to_five_items() {
        let commands = ["/help", "/clear", "/persist", "/task", "/model", "/done"];
        assert_eq!(
            filter_matches(commands.iter().copied(), "/"),
            vec!["/help", "/clear", "/persist", "/task", "/model"]
        );
    }
    #[test]
    fn filter_matches_prefix_narrows_slash_commands() {
        let commands = ["/help", "/hello", "/clear"];
        assert_eq!(
            filter_matches(commands.iter().copied(), "/he"),
            vec!["/help", "/hello"]
        );
    }
    #[test]
    fn filter_matches_prefix_narrows_file_paths() {
        let files = ["src/main.rs", "src/terminal.rs", "README.md", "src/lib.rs"];
        assert_eq!(
            filter_matches(files.iter().copied(), "src/"),
            vec!["src/main.rs", "src/terminal.rs", "src/lib.rs"]
        );
    }
    #[test]
    fn filter_matches_returns_empty_when_nothing_matches() {
        let files = ["README.md"];
        assert!(filter_matches(files.iter().copied(), "@docs").is_empty());
    }
    #[test]
    fn composer_frame_wraps_prompt_with_rust_border_and_mode_pill() {
        fn strip_ansi(line: &str) -> String {
            let mut out = String::new();
            let mut chars = line.chars().peekable();
            while let Some(c) = chars.next() {
                if c == '\x1b' {
                    // Skip the CSI sequence: ESC [ ... final byte.
                    if chars.peek() == Some(&'[') {
                        chars.next();
                        for c in chars.by_ref() {
                            if c.is_ascii_alphabetic() {
                                break;
                            }
                        }
                    }
                } else {
                    out.push(c);
                }
            }
            out
        }
        // Mode pill reflects the current permission mode.
        assert_eq!(mode_pill(false, false), "[AUTO]");
        assert_eq!(mode_pill(false, true), "[ASK]");
        assert_eq!(mode_pill(true, false), "[YOLO]");
        // The rendered frame wraps rows in rounded rust/copper borders with
        // the pill on the top edge.
        let framed = screen::composer_frame_block(&["> hello".to_owned()], false, false, 20);
        assert_eq!(framed.len(), 3);
        assert!(framed[0].contains("[AUTO]"));
        assert!(framed[0].contains('╭') && framed[0].contains('╮'));
        assert!(framed[2].contains('╰') && framed[2].contains('╯'));
        assert!(framed[1].contains("> hello"));
        assert!(framed.iter().all(|line| line.contains(COMPOSER_ACCENT)));
        assert!(framed.iter().all(|line| line.contains(COMPOSER_RESET)));
        // Planning mode shows [ASK]; auto access shows [YOLO].
        assert!(
            screen::composer_frame_block(&["> x".to_owned()], false, true, 20)[0].contains("[ASK]")
        );
        assert!(
            screen::composer_frame_block(&["> x".to_owned()], true, false, 20)[0]
                .contains("[YOLO]")
        );
        // Narrow terminals never overflow the frame: each row is at most
        // cols visible cells wide.
        for cols in 0..=12 {
            let framed = screen::composer_frame_block(&["> hi".to_owned()], false, false, cols);
            for line in framed {
                let visible = strip_ansi(&line);
                assert!(
                    visible.chars().count() <= usize::from(cols),
                    "cols={cols} line={visible:?}"
                );
            }
        }
        // Wide terminals keep the full rounded frame.
        let wide = screen::composer_frame_block(&["> hi".to_owned()], false, false, 40);
        assert!(strip_ansi(&wide[0]).starts_with('╭'));
        assert!(strip_ansi(&wide[0]).ends_with('╮'));
        assert!(strip_ansi(&wide[2]).starts_with('╰'));
        assert!(strip_ansi(&wide[2]).ends_with('╯'));
    }

    #[test]
    fn thinking_header_formats_spinner_and_elapsed() {
        assert_eq!(thinking_header(0, 0), "⠋ Thinking… (0s)");
        assert_eq!(thinking_header(3, 12), "⠸ Thinking… (12s)");
        // Frame index wraps around the spinner frames.
        assert_eq!(thinking_header(10, 1), "⠋ Thinking… (1s)");
        assert_eq!(thinking_header(19, 59), "⠏ Thinking… (59s)");
    }
    #[test]
    fn init_detects_existing_guidance_and_doctor_formats_checks() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(existing_guidance(dir.path()), None);
        std::fs::write(dir.path().join("CLAUDE.md"), "guidance").unwrap();
        assert_eq!(existing_guidance(dir.path()).as_deref(), Some("CLAUDE.md"));
        let report = serde_json::json!({
            "version":"0.5.11",
            "os":"linux",
            "arch":"x86_64",
            "modelConfigValid":true,
            "policyValid":false,
            "offline":true,
            "interactive":true
        });
        let card = doctor_card(&report);
        assert!(card.contains("Doctor"));
        assert!(card.contains("version    0.5.11"));
        assert!(card.contains("model      ok"));
        assert!(card.contains("policy     issue"));
        assert!(card.contains("offline    true"));
    }
    #[test]
    fn exact_slash_command_submits_but_partial_completion_inserts() {
        let mut popup = Popup::default();
        let mut line = Draft::default();
        for c in "/status".chars() {
            line.push(c);
            popup.refresh(&line);
        }
        assert!(popup.active());
        assert!(popup.exact_match(&line));
        line.clear();
        for c in "/sta".chars() {
            line.push(c);
            popup.refresh(&line);
        }
        assert!(popup.active());
        assert!(!popup.exact_match(&line));
    }
    #[test]
    fn terminal_bell_emits_alert_character() {
        assert_eq!(terminal_bell(), '\x07');
    }
    #[test]
    fn picker_navigation_wraps_and_task_actions_map_to_commands() {
        assert_eq!(picker_next(0, 3, 1), 1);
        assert_eq!(picker_next(2, 3, 1), 0);
        assert_eq!(picker_next(0, 3, -1), 2);
        assert_eq!(picker_next(0, 0, 1), 0);
        let tasks = vec![
            (1, false, "first".to_owned()),
            (2, true, "second".to_owned()),
        ];
        let labels = task_picker_labels(&tasks);
        assert_eq!(labels, ["1 [open] first", "2 [done] second"]);
        assert_eq!(parse_task_id(&labels[1]), Some(2));
        assert_eq!(
            task_action_labels(),
            vec!["Toggle done", "Drop", "Run task"]
        );
        assert_eq!(
            task_action_command("Toggle done", 1, false).as_deref(),
            Some("/done 1")
        );
        assert_eq!(
            task_action_command("Toggle done", 2, true).as_deref(),
            Some("/reopen 2")
        );
        assert_eq!(
            task_action_command("Drop", 2, true).as_deref(),
            Some("/drop 2")
        );
        assert_eq!(task_action_command("Run task", 1, false), None);
        assert!(!model_options("local-model").is_empty());
    }
    #[test]
    fn status_card_shows_tokens_duration_diff_and_tasks() {
        let card = status_card("gpt-test", 1200, 32000, 125, 7, 3, (2, 5, 1), 9, "ask");
        assert!(card.contains('╭') && card.contains('╯'));
        assert!(card.contains("tokens   1200/32000 · 9 messages"));
        assert!(card.contains("duration 2m 05s"));
        assert!(card.contains("diff     +7 -3"));
        assert!(card.contains("tasks    2 open · 5 done · 1 blocked"));
        assert!(card.contains("model    gpt-test"));
        let diff = "--- a/x\n+++ b/x\n@@ -1 +1,2 @@\n-old\n+new\n+more\n context";
        assert_eq!(diff_stats(diff), (2, 1));
        assert_eq!(format_duration(59), "59s");
        assert_eq!(format_duration(3601), "1h 00m");
    }
    #[test]
    fn context_bar_fills_eight_cells_proportionally() {
        assert_eq!(context_bar(0, 100), "░░░░░░░░");
        assert_eq!(context_bar(100, 100), "████████");
        assert_eq!(context_bar(50, 100), "████░░░░");
        // Over budget saturates at full; zero budget never divides by zero.
        assert_eq!(context_bar(150, 100), "████████");
        assert_eq!(context_bar(10, 0), "░░░░░░░░");
    }
    #[test]
    fn branch_badge_reads_head_ref() {
        let root = std::env::temp_dir().join("litho_branch_badge_test");
        let git = root.join(".git");
        std::fs::create_dir_all(&git).unwrap();
        std::fs::write(git.join("HEAD"), "ref: refs/heads/dev\n").unwrap();
        assert_eq!(branch_badge(&root).as_deref(), Some("dev"));
        // Detached HEAD and missing repo yield no badge.
        std::fs::write(git.join("HEAD"), "0123456789abcdef\n").unwrap();
        assert_eq!(branch_badge(&root), None);
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(branch_badge(&root), None);
    }
    #[test]
    fn details_toggle_flips_shared_flag() {
        let details = AtomicBool::new(false);
        assert!(toggle_details(&details));
        assert!(details.load(std::sync::atomic::Ordering::Relaxed));
        assert!(!toggle_details(&details));
        assert!(!details.load(std::sync::atomic::Ordering::Relaxed));
    }
    #[test]
    fn collapsed_tool_summary_formats_marker_path_and_line_count() {
        assert_eq!(
            collapsed_tool_summary("Read", "src/main.rs", 12, false),
            "▸ Read(src/main.rs) · 12 lines"
        );
        assert_eq!(
            collapsed_tool_summary("Read", "src/main.rs", 12, true),
            "▾ Read(src/main.rs) · 12 lines"
        );
        assert_eq!(
            collapsed_tool_summary("Write", "notes.md", 0, false),
            "▸ Write(notes.md) · 0 lines"
        );
    }
    #[test]
    fn tool_summary_line_uses_first_string_input_and_expansion_marker() {
        let p = serde_json::json!({
            "name": "Read",
            "input": {"file_path": "src/main.rs\nfn main() {}\n", "limit": 12}
        });
        assert_eq!(
            tool_summary_line(&p, false),
            "▸ Read(src/main.rs\nfn main() {}\n) · 2 lines"
        );
        assert_eq!(
            tool_summary_line(&p, true),
            "▾ Read(src/main.rs\nfn main() {}\n) · 2 lines"
        );
        // No string input falls back to a placeholder target with zero lines.
        let empty = serde_json::json!({"name": "Bash", "input": {"cmd": 7}});
        assert_eq!(tool_summary_line(&empty, false), "▸ Bash(?) · 0 lines");
    }
    #[test]
    fn persist_task_runs_unless_cancelled_before_start() {
        // A task must never report "failed after 0 attempts: not started";
        // when cancel is already set the task is skipped instead.
        let cancel = AtomicBool::new(false);
        assert!(persist_task_should_run(&cancel));
        cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        assert!(!persist_task_should_run(&cancel));
    }
    #[test]
    fn persist_reset_clears_prior_cancel() {
        // A prior Ctrl+C must not skip the first task of a fresh /persist run.
        let cancel = AtomicBool::new(true);
        persist_reset_cancel(&cancel);
        assert!(!cancel.load(std::sync::atomic::Ordering::Relaxed));
        assert!(persist_task_should_run(&cancel));
    }
    #[test]
    fn persist_done_status_reports_task_completion() {
        assert_eq!(persist_done_status(42), "✓ Task 42 done");
    }
    #[test]
    fn diff_lines_are_colorized_for_approval() {
        let diff = "@@ -1,2 +1,2 @@\n-old line\n+new line\ncontext line\n--- a/file\n+++ b/file";
        let colored = colorize_diff(diff);
        let lines: Vec<&str> = colored.split('\n').collect();
        assert!(lines[0].starts_with("\x1b[36m@@"));
        assert!(lines[1].starts_with("\x1b[31m-"));
        assert!(lines[2].starts_with("\x1b[32m+"));
        assert_eq!(lines[3], "context line");
        assert_eq!(lines[4], "\x1b[31m--- a/file\x1b[0m");
        assert_eq!(lines[5], "\x1b[32m+++ b/file\x1b[0m");
        assert!(lines[0].ends_with("\x1b[0m"));
    }
    #[test]
    fn approval_prompt_accepts_yes_always_and_declines() {
        assert_eq!(
            approval_choice(KeyCode::Char('y'), KeyModifiers::NONE),
            Some(true)
        );
        assert_eq!(
            approval_choice(KeyCode::Char('Y'), KeyModifiers::NONE),
            Some(true)
        );
        assert_eq!(
            approval_choice(KeyCode::Char('a'), KeyModifiers::NONE),
            Some(true)
        );
        assert_eq!(
            approval_choice(KeyCode::Char('A'), KeyModifiers::NONE),
            Some(true)
        );
        assert_eq!(
            approval_choice(KeyCode::Char('n'), KeyModifiers::NONE),
            Some(false)
        );
        assert_eq!(
            approval_choice(KeyCode::Enter, KeyModifiers::NONE),
            Some(false)
        );
        assert_eq!(
            approval_choice(KeyCode::Char('y'), KeyModifiers::CONTROL),
            None
        );
    }
    #[test]
    fn panda_is_only_in_spacious_launch_banners() {
        // Sprite is 20x14 -> 20 cols x 7 art rows.
        assert!(panda_banner(21, 40).is_none());
        assert!(panda_banner(120, 8).is_none());
        let art = panda_banner(120, 40).unwrap();
        assert!(art.starts_with("\r\n"));
        assert!(art.contains("\u{2580}") || art.contains("\u{2584}"));
    }
    #[test]
    fn cwd_display_strips_windows_verbatim_prefix() {
        assert_eq!(
            display_path(std::path::Path::new(r"\\?\C:\work\project")),
            r"C:\work\project"
        );
        assert_eq!(
            display_path(std::path::Path::new("/work/project")),
            "/work/project"
        );
    }

    #[test]
    fn startup_banner_clips_long_facts_and_hints_to_the_terminal_width() {
        set_theme("red-panda").unwrap();
        let info = BannerInfo {
            model: "a-very-long-model-name-that-would-overflow-the-banner",
            cwd: "/a/very/long/working/directory/path/that/overflows/the/right/column",
            branch: Some("feature/a-very-long-branch-name-that-overflows"),
            used: 1,
            budget: 10,
        };
        let strip = |s: &str| {
            let mut out = String::new();
            let mut chars = s.chars().peekable();
            while let Some(c) = chars.next() {
                if c == '\x1b' {
                    if chars.peek() == Some(&'[') {
                        chars.next();
                        for c in chars.by_ref() {
                            if c.is_ascii_alphabetic() {
                                break;
                            }
                        }
                    }
                } else {
                    out.push(c);
                }
            }
            out
        };
        for cols in [48u16, 52, 60, 80, 120] {
            let banner = startup_banner(&info, cols, 24).unwrap();
            for row in banner.split('\n') {
                let visible = strip(row);
                let width = unicode_width::UnicodeWidthStr::width(visible.as_str());
                assert!(
                    width < usize::from(cols),
                    "cols={cols} row={visible:?} width={width}"
                );
            }
        }
    }

    #[test]
    fn popup_refresh_after_programmatic_edits_drops_stale_suggestions() {
        let mut popup = Popup::default();
        let mut line = Draft::default();
        for c in "/he".chars() {
            line.push(c);
            popup.refresh(&line);
        }
        assert!(popup.active());
        // Clearing the draft (Ctrl+U) must close the popup so Enter submits
        // the empty draft instead of inserting a stale command.
        line.clear();
        assert!(!popup.refresh(&line));
        assert!(!popup.active() && !popup.exact_match(&line));
        // Tab completion inserts the highlighted command and closes the list.
        for c in "/he".chars() {
            line.push(c);
            popup.refresh(&line);
        }
        popup.insert(&mut line);
        assert_eq!(line.text(), "/help");
        assert!(!popup.refresh(&Draft::default()));
        assert!(!popup.active());
        // Enter now submits the completed command directly.
        assert!(!popup.exact_match(&line));
    }

    #[test]
    fn idle_red_panda_walks_bounces_and_turns_around() {
        let cols = 60;
        let max_x = cols - PANDA_COLS - 2;
        assert_eq!(mascot_pose(0, cols).0, 1);
        assert!(!mascot_pose(0, cols).1);
        assert_eq!(mascot_pose(1, cols).0, 2);
        // At the right edge the panda turns around.
        let (edge, flip, _) = mascot_pose(u64::from(max_x) - 1, cols);
        assert_eq!((edge, flip), (max_x, false));
        let (edge, flip, _) = mascot_pose(u64::from(max_x), cols);
        assert_eq!((edge, flip), (max_x + 1, true));
        let (back, flip, _) = mascot_pose(u64::from(max_x) + 1, cols);
        assert_eq!((back, flip), (max_x, true));
        // A small hop every few ticks.
        assert!(!mascot_pose(0, cols).2);
        assert!(mascot_pose(6, cols).2);
    }

    #[test]
    fn panda_sprite_rows_draw_half_blocks_and_hop() {
        let rows = panda_sprite_rows(3, false, false).unwrap();
        assert_eq!(rows.len(), PANDA_ROWS);
        assert!(rows[0].starts_with("   "));
        assert!(
            rows.iter()
                .any(|r| r.contains('\u{2580}') || r.contains('\u{2584}'))
        );
        let hop = panda_sprite_rows(0, true, true).unwrap();
        assert_eq!(hop.len(), PANDA_ROWS + 1);
        assert_eq!(hop[0], "");
        // Wide enough idle terminal gets a strip; small terminals do not.
        assert!(panda_walk(60, 10, 0).is_some());
        assert!(panda_walk(20, 10, 0).is_none());
        assert!(panda_walk(60, 8, 0).is_none());
    }
    #[test]
    fn red_panda_palette_is_default_and_theme_command_switches() {
        let default = find_theme("red-panda").expect("red panda theme");
        assert_eq!(default.name, "red-panda");
        assert_eq!(default.rust, BANNER_RUST);
        assert_eq!(default.copper, BANNER_COPPER);
        assert_eq!(default.cream, BANNER_CREAM);
        assert_eq!(default.charcoal, BANNER_CHARCOAL);
        assert_eq!(default.accent, COMPOSER_ACCENT);
        assert_eq!(set_theme("ocean").unwrap().name, "ocean");
        assert_eq!(current_theme().name, "ocean");
        assert!(find_theme("missing").is_none());
        assert_eq!(set_theme("redpanda").unwrap().name, "red-panda");
        assert_eq!(current_theme().name, "red-panda");
    }
    #[test]
    fn startup_banner_is_two_columns_with_palette_and_facts() {
        set_theme("red-panda").unwrap();
        let info = BannerInfo {
            model: "gpt-test",
            cwd: "/work/project",
            branch: Some("dev"),
            used: 40,
            budget: 100,
        };
        // Too narrow or too short for the two-column layout.
        assert!(startup_banner(&info, 47, 40).is_none());
        assert!(startup_banner(&info, 80, 8).is_none());
        let banner = startup_banner(&info, 80, 24).unwrap();
        let rows: Vec<&str> = banner.split('\n').collect();
        assert!(!rows.is_empty());
        // Left column carries the red panda logo; right column the facts.
        assert!(rows[0].contains("red panda"));
        assert!(rows[0].contains("gpt-test"));
        assert!(rows.iter().any(|r| r.contains("/work/project")));
        assert!(rows.iter().any(|r| r.contains("dev")));
        assert!(rows.iter().any(|r| r.contains("40/100")));
        assert!(rows.iter().any(|r| r.contains("/help")));
        // Rust/copper/cream/charcoal accents are all present.
        assert!(banner.contains(BANNER_RUST));
        assert!(banner.contains(BANNER_COPPER));
        assert!(banner.contains(BANNER_CREAM));
        assert!(banner.contains(BANNER_CHARCOAL));
        // Without a git branch the git row is omitted.
        let no_branch = BannerInfo {
            branch: None,
            ..info
        };
        let banner = startup_banner(&no_branch, 80, 24).unwrap();
        assert!(!banner.contains("git"));
        // Zero budget never divides by zero.
        let empty = BannerInfo {
            used: 0,
            budget: 0,
            ..info
        };
        assert!(startup_banner(&empty, 80, 24).unwrap().contains("0/0"));
    }
    #[test]
    fn markdown_stream_handles_split_fences_and_flushes_partial_line() {
        let mut stream = MarkdownStream::default();
        assert!(stream.push("```ru").is_empty());
        let lines = stream.push("st\nlet x = 1;\n```\n| a | b |\n");
        assert!(lines[0].contains("\x1b[90m"));
        assert!(lines[1].contains("\x1b[36m"));
        assert!(lines[3].contains("\x1b[36m"));
        assert!(stream.push("tail").is_empty());
        assert_eq!(stream.push("# prose\n"), ["tail# prose\n"]);
        stream.push("# title");
        assert_eq!(stream.finish().unwrap(), "\x1b[1mtitle\x1b[0m");
        let mut mid = MarkdownStream::default();
        assert_eq!(
            mid.push("use **bold** and `code` now\n"),
            ["use \x1b[1mbold\x1b[0m and \x1b[36m`code`\x1b[0m now\n"]
        );
        stream.no_color = true;
        assert_eq!(stream.push("```rs\nlet x"), ["```rs\nlet x"]);
    }
    #[test]
    fn markdown_does_not_depend_on_network_chunk_boundaries() {
        let text = "  * **one**\n- two\n> quote\n1. item\n# Heading\n```rs\nlet a = 2;\n```\n";
        let mut md = MarkdownStream::default();
        let mut result = String::new();
        for c in text.chars() {
            result.push_str(&md.push(&c.to_string()).concat());
        }
        assert_eq!(result.lines().count(), 8);
        assert!(result.starts_with("  \x1b[90m  •\x1b[0m \x1b[1mone"));
        assert_eq!(result, MarkdownStream::default().push(text).concat());
    }
    #[test]
    fn queued_input_never_submits() {
        let mut line = Draft::default();
        let cancel = AtomicBool::new(false);
        buffer_input(&mut line, &cancel, Event::Paste("next".into())).unwrap();
        buffer_input(
            &mut line,
            &cancel,
            Event::Key(event::KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
        )
        .unwrap();
        buffer_input(
            &mut line,
            &cancel,
            Event::Key(event::KeyEvent::new(
                KeyCode::Char('c'),
                KeyModifiers::CONTROL,
            )),
        )
        .unwrap();
        assert_eq!(line.text(), "next\n");
        assert!(cancel.load(std::sync::atomic::Ordering::Acquire));
    }

    #[test]
    fn burst_enter_and_crlf_paste_never_submit() {
        let mut line = Draft::default();
        let cancel = AtomicBool::new(false);
        // Windows Terminal may deliver a multiline paste with CRLF endings.
        buffer_input(
            &mut line,
            &cancel,
            Event::Paste("one\r\ntwo\r\nthree".into()),
        )
        .unwrap();
        assert_eq!(line.text(), "one\ntwo\nthree");
        // A rapid burst of Enter key events must insert newlines, not submit.
        for _ in 0..5 {
            buffer_input(
                &mut line,
                &cancel,
                Event::Key(event::KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
            )
            .unwrap();
        }
        assert_eq!(line.text(), "one\ntwo\nthree\n\n\n\n\n");
        assert!(!cancel.load(std::sync::atomic::Ordering::Acquire));
    }

    #[test]
    fn bracketed_multiline_paste_is_one_prompt() {
        let mut line = Draft::default();
        let cancel = AtomicBool::new(false);
        // Terminals with bracketed paste deliver the whole block in one
        // event; it must land as a single draft, never as per-line submits.
        buffer_input(
            &mut line,
            &cancel,
            Event::Paste("first line\nsecond line\nthird line".into()),
        )
        .unwrap();
        assert_eq!(line.text(), "first line\nsecond line\nthird line");
        assert!(!line.is_command());
        // One paste is one undo step, confirming a single prompt unit.
        line.undo();
        assert!(line.empty());
        line.redo();
        assert_eq!(line.text(), "first line\nsecond line\nthird line");
        assert!(!cancel.load(std::sync::atomic::Ordering::Acquire));
    }

    #[test]
    fn recovered_slash_text_is_pasted_as_data() {
        let mut line = Draft::default();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("draft.txt");
        assert!(!recover_draft(&path, &mut line).unwrap());
        for c in "/tools auto".chars() {
            line.push(c);
        }
        checkpoint_draft(&path, &line).unwrap();
        line.clear();
        assert!(recover_draft(&path, &mut line).unwrap());
        assert_eq!(line.text(), "/tools auto");
        assert!(!line.is_command());
        line.clear();
        checkpoint_draft(&path, &line).unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn verification_reports_nonzero_exit_with_truncated_output() {
        #[cfg(not(windows))]
        assert!(run_verification("true").is_ok());
        #[cfg(windows)]
        assert!(run_verification("exit /b 0").is_ok());
        #[cfg(not(windows))]
        let err = run_verification("echo out; echo err >&2; exit 3").unwrap_err();
        #[cfg(windows)]
        let err = run_verification("(echo out & echo err 1>&2 & exit 3)").unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("failed"));
        assert!(msg.contains("err"));
        assert!(msg.contains("out"));
        #[cfg(not(windows))]
        let long = run_verification("printf 'x%.0s' $(seq 1 5000); exit 1").unwrap_err();
        #[cfg(windows)]
        let long = run_verification(
            "powershell -NoProfile -Command [Console]::Write('x'*5000);[Environment]::Exit(1)",
        )
        .unwrap_err();
        assert!(long.to_string().chars().count() < 4200);
    }

    #[test]
    fn double_esc_rewind_restores_previous_prompt_within_500ms() {
        let make = |s: &str| {
            let mut d = Draft::default();
            for c in s.chars() {
                d.push(c);
            }
            d
        };
        let recall = vec![make("first prompt"), make("second prompt")];
        let mut last_esc: Option<std::time::Instant> = None;
        // First press only records the timestamp.
        assert_eq!(double_esc_rewind(&mut last_esc, &recall, 2), None);
        // Second press inside the window rewinds to the previous prompt.
        assert_eq!(
            double_esc_rewind(&mut last_esc, &recall, 2).as_deref(),
            Some("first prompt")
        );
        // A press after the window elapsed starts a new pair instead.
        std::thread::sleep(std::time::Duration::from_millis(510));
        assert_eq!(double_esc_rewind(&mut last_esc, &recall, 2), None);
        // No previous prompt to restore.
        assert_eq!(double_esc_rewind(&mut last_esc, &recall, 0), None);
        assert_eq!(double_esc_rewind(&mut last_esc, &[], 0), None);
    }

    #[test]
    fn ctrl_r_uses_fuzzy_completion_ranking() {
        let make = |s: &str| {
            let mut d = Draft::default();
            for c in s.chars() {
                d.push(c);
            }
            d
        };
        let entries = vec![make("src/main.rs"), make("main.rs"), make("src/map.rs")];
        assert_eq!(ranked_recall(&entries, "main"), Some(1));
        assert_eq!(ranked_recall(&entries, "smrs"), Some(2));
        assert_eq!(ranked_recall(&entries, "zz"), None);
        assert_eq!(ranked_recall(&entries, ""), None);
    }
}

#[cfg(test)]
mod mobile_ssh {
    use super::*;
    use unicode_width::UnicodeWidthStr;

    #[test]
    fn portrait_keyboard_and_rotation_keep_draft_and_cursor_in_bounds() {
        let mut draft = Draft::default();
        let input = "inspect /a/long/path/with spaces/\u{6771}\u{4eac}/\u{1f642}/caf\u{e9} and keep the rest";
        for c in input.chars() {
            draft.push(c);
        }
        for offset in [0, -12, -20, 8] {
            draft.go(offset);
            let original = draft.preview(120);
            for cols in [36, 36, 24, 72, 32, 16, 8, 2, 1, 0, 40, 120] {
                for (auto, plan) in [(false, false), (true, false), (false, true)] {
                    let (prefix, width) = prompt_layout(cols, auto, plan);
                    let (text, cursor) = draft.preview(width);
                    let cells = text.width();
                    assert!(prefix.len() + cells <= usize::from(cols.saturating_sub(1)));
                    assert!(usize::from(cursor) <= cells);
                    assert_eq!(draft.text(), input);
                }
            }
            assert_eq!(draft.preview(120), original);
        }
    }

    #[test]
    fn narrow_prompt_keeps_modes_distinguishable() {
        for cols in 2..=80 {
            let prefixes = [(false, false), (true, false), (false, true)]
                .map(|(a, p)| prompt_layout(cols, a, p).0);
            assert_ne!(prefixes[0], prefixes[1]);
            assert_ne!(prefixes[1], prefixes[2]);
            assert_ne!(prefixes[0], prefixes[2]);
        }
    }
}
