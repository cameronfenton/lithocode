use super::*;
use crossterm::queue;
use std::sync::{Arc, Mutex};
use unicode_width::UnicodeWidthChar;

#[derive(Default, Clone)]
pub(super) struct Screen(Arc<Mutex<View>>);

#[derive(Default)]
struct View {
    history: String,
    partial: String,
    status: String,
    busy_since: Option<std::time::Instant>,
    stream_started: Option<std::time::Instant>,
    stream_tokens: usize,
    context: String,
    previous: Vec<String>,
    cursor: Option<(u16, u16)>,
    size: (u16, u16),
    offset: usize,
    auto: bool,
    plan: bool,
    banner: Option<BannerInfo<'static>>,
    suggestions: Vec<String>,
    suggested: usize,
    idle_ticks: u64,
}

impl Write for Screen {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let mut v = self.0.lock().unwrap();
        v.history
            .push_str(std::str::from_utf8(bytes).map_err(io::Error::other)?);
        if v.history.len() > 512 * 1024 {
            let start = v.history.ceil_char_boundary(256 * 1024);
            let cut = v.history[start..]
                .find('\n')
                .map_or(start, |n| start + n + 1);
            v.history.drain(..cut);
        }
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(super) fn color() -> bool {
    std::env::var_os("NO_COLOR").is_none() && std::env::var("TERM").as_deref() != Ok("dumb")
}

pub(super) fn clip(text: &str, width: usize) -> String {
    let mut room = width;
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take_while(|c| {
            let Some(left) = room.checked_sub(c.width().unwrap_or(0)) else {
                return false;
            };
            room = left;
            true
        })
        .collect()
}

// Only SGR styling is accepted. Each physical row can be repainted independently.
fn wrap(text: &str, width: usize, styled: bool) -> Vec<String> {
    let mut rows = vec![String::new()];
    let mut used = 0;
    let mut style = String::new();
    let mut chars = text.chars().peekable();
    while let Some(mut c) = chars.next() {
        if c == '\x1b' && chars.next_if_eq(&'[').is_some() {
            let mut seq = String::from("\x1b[");
            while let Some(n) = chars.next_if(|n| n.is_ascii_digit() || *n == ';') {
                seq.push(n)
            }
            if chars.next_if_eq(&'m').is_some() && styled {
                seq.push('m');
                if seq == "\x1b[0m" {
                    style.clear()
                } else {
                    style.clone_from(&seq)
                }
                rows.last_mut().unwrap().push_str(&seq);
            }
            continue;
        }
        if c == '\n' {
            rows.push(style.clone());
            used = 0;
            continue;
        }
        if c == '\t' {
            c = ' '
        }
        if c.is_control() {
            continue;
        }
        let w = c.width().unwrap_or(0);
        if w > width {
            continue;
        }
        if used + w > width {
            rows.push(style.clone());
            used = 0
        }
        rows.last_mut().unwrap().push(c);
        used += w;
    }
    rows
}

fn composer_rows(
    draft: &Draft,
    prefix: &str,
    room: usize,
    limit: usize,
) -> (Vec<String>, u16, u16) {
    if limit == 1 || room < 2 {
        let (line, col) = draft.preview(room);
        return (
            vec![format!("{prefix}{line}")],
            prefix.len() as u16 + col,
            0,
        );
    }
    let (left, right) = draft.display_parts();
    let mut lines = wrap(&left, room, false);
    let cursor = lines.len() - 1;
    let current = lines.pop().unwrap();
    let x = prefix.len() + unicode_width::UnicodeWidthStr::width(current.as_str());
    lines.extend(wrap(&(current + &right), room, false));
    let start = cursor
        .saturating_sub(limit / 2)
        .min(lines.len().saturating_sub(limit));
    let pad = " ".repeat(prefix.len());
    let rows = lines
        .into_iter()
        .skip(start)
        .take(limit)
        .enumerate()
        .map(|(i, line)| {
            let marker = if i == 0 { prefix } else { &pad };
            format!("{marker}{line}")
        })
        .collect();
    (rows, x as u16, (cursor - start) as u16)
}

/// Wrap composer rows in the rounded rust/copper frame with a mode pill.
/// Returns one framed row per input row plus a top border row.
pub(super) fn composer_frame_block(
    rows: &[String],
    auto: bool,
    planning: bool,
    cols: u16,
) -> Vec<String> {
    let room = usize::from(cols);
    // Top row: ╭ + pill + fill + ╮ must fit within cols cells.
    // Reserve 2 cells for the corners; the pill only fits when it leaves
    // room for the fill. Keep the last cell free so narrow terminals never
    // autowrap.
    let top_width = room.saturating_sub(3);
    let pill = mode_pill(auto, planning);
    let pill = if pill.len() + 2 <= top_width {
        pill
    } else {
        ""
    };
    let fill = top_width.saturating_sub(pill.len());
    let accent = current_theme().accent;
    let top = format!(
        "{accent}╭{COMPOSER_RESET}{pill}{accent}{}╮{COMPOSER_RESET}",
        "─".repeat(fill)
    );
    let mut out = vec![clip_framed(&top, cols)];
    // Pad every row to the inner width so the side borders line up with the
    // top and bottom corners.
    let inner = top_width.saturating_sub(2);
    for row in rows {
        let visible = unicode_width::UnicodeWidthStr::width(row.as_str());
        let pad = " ".repeat(inner.saturating_sub(visible));
        out.push(clip_framed(
            &format!("{accent}│{COMPOSER_RESET} {row}{pad} {accent}│{COMPOSER_RESET}"),
            cols,
        ));
    }
    out.push(clip_framed(
        &format!("{accent}╰{}╯{COMPOSER_RESET}", "─".repeat(top_width)),
        cols,
    ));
    out
}

/// Clip a framed row so it never exceeds `cols` visible cells.
fn clip_framed(line: &str, cols: u16) -> String {
    let limit = usize::from(cols);
    let mut out = String::new();
    let mut visible = 0usize;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            // Keep the escape sequence intact; it takes no cells.
            out.push(c);
            if chars.peek() == Some(&'[') {
                out.push(chars.next().unwrap());
                for c in chars.by_ref() {
                    out.push(c);
                    if c.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            continue;
        }
        let w = UnicodeWidthChar::width(c).unwrap_or(0);
        if visible + w > limit {
            break;
        }
        out.push(c);
        visible += w;
    }
    out
}

/// Drop carriage returns from pre-rendered banner rows so each row prints on
/// its own line without moving the cursor back to column zero.
fn banner_row(line: &str) -> String {
    line.trim_end_matches('\r').to_owned()
}

impl View {
    fn frame(
        &mut self,
        (cols, rows): (u16, u16),
        draft: &Draft,
        overlay: Option<&str>,
        styled: bool,
    ) -> (Vec<String>, u16, u16) {
        let width = usize::from(cols.saturating_sub(1));
        let limit = usize::from(rows / 3).clamp(1, 6);
        let (input_rows, x, caret) = if let Some(label) = overlay {
            let visible = clip(label, width);
            let x = unicode_width::UnicodeWidthStr::width(visible.as_str()) as u16;
            (vec![visible], x, 0)
        } else if styled && cols >= 12 && rows >= 4 {
            // The frame border already carries the mode pill, so the input row
            // shows one plain prompt marker. Inner rows leave room for the
            // borders (4 cells) plus the free last cell (no autowrap).
            let inner_room = usize::from(cols).saturating_sub(7).max(1);
            let (rows, x, caret) = composer_rows(draft, "> ", inner_room, limit);
            let framed = composer_frame_block(&rows, self.auto, self.plan, cols);
            (framed, x.saturating_add(2), caret.saturating_add(1))
        } else {
            let (prefix, room) = prompt_layout(cols, self.auto, self.plan);
            composer_rows(draft, prefix, room, limit)
        };
        // Reserve the hint row and the composer rows first, then fit the
        // optional status row, suggestions and transcript into what is left.
        let hint_row = usize::from(rows > 1);
        let input = usize::from(rows).saturating_sub(input_rows.len() + hint_row);
        // A busy status gets its own row above the composer; the bottom hint
        // always keeps the context line visible.
        let status_row = usize::from(!self.status.is_empty() && input >= 1);
        let available = input.saturating_sub(status_row);
        // Completion suggestions live in the frame just above the composer,
        // never in the transcript history.
        let popup = if overlay.is_none() {
            self.suggestions
                .len()
                .min(5)
                .min(available.saturating_sub(1))
        } else {
            0
        };
        let height = available - popup;
        let mut body = Vec::new();
        if self.history.is_empty() && self.partial.is_empty() && styled {
            if let Some(info) = self.banner.as_ref() {
                // Two-column startup banner: logo left, facts right.
                if let Some(banner) = startup_banner(info, cols, rows) {
                    body = banner.lines().map(banner_row).collect()
                }
            }
            if body.is_empty()
                && let Some(art) = panda_banner(cols, input as u16)
            {
                body = art.lines().map(banner_row).collect()
            }
        } else {
            let text = if self.partial.is_empty() {
                std::borrow::Cow::Borrowed(self.history.as_str())
            } else {
                std::borrow::Cow::Owned(format!("{}{}", self.history, self.partial))
            };
            // Limit work to the logical lines needed for this viewport.
            let start = text
                .rmatch_indices('\n')
                .nth(height + self.offset)
                .map_or(0, |(i, _)| i + 1);
            body = wrap(&text[start..], width, styled);
        }
        self.offset = self.offset.min(body.len().saturating_sub(height));
        body.truncate(body.len() - self.offset);
        body.drain(..body.len().saturating_sub(height));
        let content = body.len();
        body.resize(height, String::new());
        // Idle red panda: after a short pause with an empty draft the pixel
        // mascot walks along the free rows just above the composer.
        if styled
            && overlay.is_none()
            && popup == 0
            && draft.text().is_empty()
            && self.idle_ticks >= IDLE_TICKS_BEFORE_MASCOT
        {
            let free = height.saturating_sub(content);
            let tick = self.idle_ticks - IDLE_TICKS_BEFORE_MASCOT;
            if let Some(strip) = panda_walk(cols, free, tick) {
                let start = height - strip.len();
                for (i, row) in strip.into_iter().enumerate() {
                    body[start + i] = row;
                }
            }
        }
        for (i, item) in self.suggestions.iter().take(popup).enumerate() {
            let selected = i == self.suggested;
            let row = match (styled, selected) {
                (true, true) => format!("{}› {item}{COMPOSER_RESET}", current_theme().accent),
                (true, false) => format!("  {item}"),
                (false, true) => format!("> {item}"),
                (false, false) => format!("  {item}"),
            };
            body.push(clip_framed(&row, width as u16));
        }
        if status_row > 0 {
            let ticks = self
                .busy_since
                .map_or(0, |start| start.elapsed().as_millis() / 125);
            let frames = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
            let icon = frames[(ticks % frames.len() as u128) as usize];
            let status = clip(&format!("{icon} {} · Ctrl+C cancel", self.status), width);
            body.push(if styled {
                format!("\x1b[90m{status}\x1b[0m")
            } else {
                status
            });
        }
        body.extend(input_rows);
        if hint_row > 0 {
            let mut hint = if self.offset > 0 {
                format!("↑ {} rows · PgDn to return", self.offset)
            } else if overlay.is_some_and(|s| s.starts_with("Approve?")) {
                "y approve · N decline · PgUp review".into()
            } else if overlay.is_some() {
                "↑↓ navigate · Enter select · Esc cancel".into()
            } else {
                self.context.clone()
            };
            if let Some(started) = self.stream_started
                && self.stream_tokens > 0
            {
                hint.push_str(&format!(
                    " · {}",
                    format_tok_s(self.stream_tokens, started.elapsed().as_secs_f64())
                ));
            }
            let hint = clip(&hint, width);
            body.push(if styled {
                format!("\x1b[90m{hint}\x1b[0m")
            } else {
                hint
            });
        }
        (body, x, (input + usize::from(caret)) as u16)
    }
}

/// Estimate streaming output tokens from newly arrived text. Four characters
/// approximate one token; empty chunks add nothing.
pub(super) fn estimate_stream_tokens(text: &str) -> usize {
    let chars = text.chars().count();
    chars.div_ceil(4)
}

/// Format a live streaming rate, rounding to one decimal place.
fn format_tok_s(tokens: usize, elapsed_secs: f64) -> String {
    format!("{:.1} tok/s", tokens as f64 / elapsed_secs.max(0.1))
}

impl Screen {
    /// Add newly streamed text tokens to the live tok/s status bar.
    pub(super) fn stream(&self, tokens: usize) {
        if tokens == 0 {
            return;
        }
        let mut v = self.0.lock().unwrap();
        v.stream_started.get_or_insert_with(std::time::Instant::now);
        v.stream_tokens += tokens;
    }
    pub(super) fn configure(&self, agent: &crate::agent::Agent) {
        let mut v = self.0.lock().unwrap();
        v.auto = agent.workspace.access == "auto";
        v.plan = agent.planning;
        v.banner = Some(BannerInfo {
            model: Box::leak(crate::tools::clean(&agent.api.model).into_boxed_str()),
            cwd: Box::leak(display_path(agent.workspace.root()).into_boxed_str()),
            branch: super::branch_badge(agent.workspace.root())
                .map(|b| Box::leak(b.into_boxed_str()) as &'static str),
            used: agent.used,
            budget: agent.budget,
        });
        let bar = super::context_bar(agent.used, agent.budget);
        let branch = super::branch_badge(agent.workspace.root())
            .map(|b| format!(" · {b}"))
            .unwrap_or_default();
        v.context = format!(
            "{} · {}/{} ctx {bar} · /help · Tab context · PgUp scroll · {}{branch}",
            if v.plan {
                "plan"
            } else {
                &agent.workspace.access
            },
            agent.used,
            agent.budget,
            crate::tools::clean(&agent.api.model)
        );
    }
    pub(super) fn status(&self, s: &str) {
        let mut v = self.0.lock().unwrap();
        if s.is_empty() {
            v.busy_since = None;
            v.stream_started = None;
            v.stream_tokens = 0;
        } else {
            v.busy_since.get_or_insert_with(std::time::Instant::now);
        }
        v.status = s.to_owned()
    }
    pub(super) fn partial(&self, s: &str) {
        self.0.lock().unwrap().partial = s.to_owned()
    }
    pub(super) fn invalidate(&self) {
        self.0.lock().unwrap().previous.clear()
    }
    /// Set the inline completion suggestions shown above the composer.
    pub(super) fn suggest(&self, items: &[String], selected: usize) {
        let mut v = self.0.lock().unwrap();
        v.suggestions.clear();
        v.suggestions.extend(items.iter().cloned());
        v.suggested = selected;
    }
    /// Advance the idle animation clock.
    pub(super) fn tick(&self) {
        let mut v = self.0.lock().unwrap();
        v.idle_ticks = v.idle_ticks.saturating_add(1);
    }
    /// Reset the idle animation clock after user input.
    pub(super) fn touch(&self) {
        let mut v = self.0.lock().unwrap();
        v.idle_ticks = 0;
    }
    pub(super) fn clear(&self) {
        let mut v = self.0.lock().unwrap();
        v.history.clear();
        v.partial.clear();
        v.offset = 0;
        // Redraw the launch banner in the same spot instead of the "cleared" notice.
        v.previous.clear();
    }
    pub(super) fn scroll(&self, delta: isize) {
        let mut v = self.0.lock().unwrap();
        v.offset = v.offset.saturating_add_signed(delta);
    }
    pub(super) fn draw(&self, draft: &Draft, overlay: Option<&str>) -> Result<()> {
        let mut v = self.0.lock().unwrap();
        let size = terminal::size()?;
        let size = if size.0 == 0 || size.1 == 0 {
            (80, 24)
        } else {
            size
        };
        let (frame, x, y) = v.frame(size, draft, overlay, color());
        if v.size == size && v.previous == frame && v.cursor == Some((x, y)) {
            return Ok(());
        }
        let mut bytes = Vec::new();
        queue!(bytes, cursor::Hide)?;
        if v.size != size {
            v.previous.clear();
            v.size = size;
        }
        for (i, row) in frame.iter().enumerate() {
            if v.previous.get(i) != Some(row) {
                queue!(
                    bytes,
                    cursor::MoveTo(0, i as u16),
                    Clear(ClearType::CurrentLine)
                )?;
                write!(bytes, "{row}")?;
                if row.contains('\x1b') {
                    bytes.extend_from_slice(b"\x1b[0m");
                }
            }
        }
        queue!(bytes, cursor::MoveTo(x, y), cursor::Show)?;
        let mut stdout = io::stdout().lock();
        stdout.write_all(&bytes)?;
        stdout.flush()?;
        v.cursor = Some((x, y));
        v.previous = frame;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strip_ansi(line: &str) -> String {
        let mut out = String::new();
        let mut chars = line.chars().peekable();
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
    }

    #[test]
    fn framed_composer_shows_one_mode_pill_and_tracks_caret() {
        let mut v = View {
            auto: true,
            context: "ctx".into(),
            ..Default::default()
        };
        let draft = Draft::default();
        let (frame, x, y) = v.frame((40, 10), &draft, None, true);
        assert_eq!(frame.len(), 10);
        let top = strip_ansi(&frame[6]);
        let content = strip_ansi(&frame[7]);
        let bottom = strip_ansi(&frame[8]);
        assert!(top.starts_with('╭') && top.contains("[YOLO]"));
        assert!(top.ends_with('╮'));
        // The input row is padded so its side borders align with the corners.
        assert!(content.starts_with("│ > ") && content.ends_with('│'));
        assert_eq!(unicode_width::UnicodeWidthStr::width(content.as_str()), 39);
        assert_eq!(
            unicode_width::UnicodeWidthStr::width(top.as_str()),
            unicode_width::UnicodeWidthStr::width(content.as_str())
        );
        assert!(!content.contains("[YOLO]"));
        assert!(bottom.starts_with('╰') && bottom.ends_with('╯'));
        assert_eq!(
            unicode_width::UnicodeWidthStr::width(bottom.as_str()),
            unicode_width::UnicodeWidthStr::width(content.as_str())
        );
        // The frame carries the only mode pill: no duplicated label or caret.
        assert!(
            frame
                .iter()
                .all(|row| strip_ansi(row).matches("[YOLO]").count() <= 1)
        );
        assert_eq!((x, y), (4, 7));
        // Typing moves the single caret inside the box.
        let mut typed = Draft::default();
        for c in "hi".chars() {
            typed.push(c);
        }
        let (frame, x, y) = v.frame((40, 10), &typed, None, true);
        let typed_row = strip_ansi(&frame[7]);
        assert!(typed_row.starts_with("│ > hi") && typed_row.ends_with('│'));
        assert_eq!(
            unicode_width::UnicodeWidthStr::width(typed_row.as_str()),
            39
        );
        assert_eq!((x, y), (6, 7));
    }

    #[test]
    fn framed_composer_keeps_long_wide_input_inside_borders() {
        let mut v = View {
            auto: true,
            context: "ctx".into(),
            ..Default::default()
        };
        let mut draft = Draft::default();
        for c in "abcdefghij界".repeat(6).chars() {
            draft.push(c);
        }
        for cols in [12u16, 20, 40] {
            let (frame, x, _) = v.frame((cols, 12), &draft, None, true);
            assert!(x < cols);
            for row in &frame {
                let visible = strip_ansi(row);
                let width = unicode_width::UnicodeWidthStr::width(visible.as_str());
                assert!(width < usize::from(cols), "cols={cols} row={visible:?}");
            }
            let top = frame
                .iter()
                .position(|r| strip_ansi(r).starts_with('╭'))
                .unwrap();
            let bottom = frame
                .iter()
                .position(|r| strip_ansi(r).starts_with('╰'))
                .unwrap();
            for row in &frame[top + 1..bottom] {
                let visible = strip_ansi(row);
                assert!(
                    visible.starts_with('│') && visible.ends_with('│'),
                    "{visible:?}"
                );
            }
        }
    }

    #[test]
    fn suggestions_render_in_the_frame_above_the_composer() {
        let mut v = View {
            history: "hello".into(),
            context: "ctx".into(),
            suggestions: vec!["/yolo".into(), "/yolo on".into()],
            suggested: 0,
            ..Default::default()
        };
        let (frame, _, _) = v.frame((40, 12), &Draft::default(), None, true);
        assert_eq!(strip_ansi(&frame[0]), "hello");
        assert_eq!(strip_ansi(&frame[6]), "› /yolo");
        assert_eq!(strip_ansi(&frame[7]), "  /yolo on");
        assert!(strip_ansi(&frame[8]).starts_with('╭'));
        v.suggested = 1;
        let (frame, _, _) = v.frame((40, 12), &Draft::default(), None, true);
        assert_eq!(strip_ansi(&frame[6]), "  /yolo");
        assert_eq!(strip_ansi(&frame[7]), "› /yolo on");
    }

    #[test]
    fn idle_red_panda_walks_in_free_rows_above_the_composer() {
        let banner = BannerInfo {
            model: "m",
            cwd: "/w",
            branch: None,
            used: 1,
            budget: 10,
        };
        let mut v = View {
            banner: Some(banner),
            context: "ctx".into(),
            idle_ticks: IDLE_TICKS_BEFORE_MASCOT,
            ..Default::default()
        };
        let has_panda = |frame: &[String]| {
            frame
                .iter()
                .any(|row| row.contains('\u{2580}') || row.contains('\u{2584}'))
        };
        let draft = Draft::default();
        let (frame, _, _) = v.frame((60, 20), &draft, None, true);
        assert!(has_panda(&frame), "mascot appears when idle");
        v.idle_ticks += 1;
        let (moved, _, _) = v.frame((60, 20), &draft, None, true);
        assert!(has_panda(&moved));
        assert_ne!(frame, moved, "the panda moves between ticks");
        // Typing hides the mascot again.
        let mut typed = Draft::default();
        typed.push('x');
        v.idle_ticks = IDLE_TICKS_BEFORE_MASCOT + 40;
        let (typing, _, _) = v.frame((60, 20), &typed, None, true);
        assert!(!has_panda(&typing));
        // Before the idle delay passes the mascot stays hidden.
        v.idle_ticks = 0;
        let (early, _, _) = v.frame((60, 20), &draft, None, true);
        assert!(!has_panda(&early));
    }

    #[test]
    fn frame_fits_tiny_terminals_without_overflow() {
        for (cols, rows) in [
            (1u16, 1u16),
            (1, 6),
            (2, 2),
            (3, 1),
            (10, 3),
            (12, 4),
            (20, 4),
            (20, 5),
            (20, 6),
            (40, 20),
            (48, 10),
            (60, 20),
        ] {
            for styled in [false, true] {
                for status in ["", "Working"] {
                    for text in ["", "hi界", "a long line that wraps around the terminal"] {
                        let banner = BannerInfo {
                            model: "a-very-long-model-name-for-narrow-screens",
                            cwd: "/a/long/working/directory/path",
                            branch: Some("feature/very-long-branch-name"),
                            used: 1,
                            budget: 10,
                        };
                        let mut v = View {
                            banner: Some(banner),
                            history: "old line".into(),
                            context: "ctx".into(),
                            status: status.into(),
                            busy_since: Some(std::time::Instant::now()),
                            suggestions: vec!["/yolo".into(), "/help".into()],
                            idle_ticks: IDLE_TICKS_BEFORE_MASCOT + 3,
                            auto: true,
                            ..Default::default()
                        };
                        let mut draft = Draft::default();
                        for c in text.chars() {
                            draft.push(c);
                        }
                        let (frame, x, y) = v.frame((cols, rows), &draft, None, styled);
                        let label = format!(
                            "cols={cols} rows={rows} styled={styled} status={status:?} text={text:?}"
                        );
                        assert_eq!(frame.len(), usize::from(rows), "{label}");
                        assert!(x < cols, "{label} x={x}");
                        assert!(y < rows, "{label} y={y}");
                        for row in &frame {
                            assert!(
                                !row.contains('\r') && !row.contains('\n'),
                                "{label} row={row:?}"
                            );
                            let visible = strip_ansi(row);
                            let width = unicode_width::UnicodeWidthStr::width(visible.as_str());
                            assert!(
                                width < usize::from(cols),
                                "{label} row={visible:?} width={width}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn composer_cursor_tracks_wrapped_wide_text_inside_the_frame() {
        let mut v = View {
            context: "ctx".into(),
            ..Default::default()
        };
        let mut draft = Draft::default();
        for c in "界界界界界界界界界界".chars() {
            draft.push(c);
        }
        draft.go(-3);
        // At 21 columns the inner room is 14 cells: seven wide glyphs fill one
        // row and the cursor sits directly after them, before the spacer.
        let (frame, x, y) = v.frame((21, 14), &draft, None, true);
        assert_eq!(strip_ansi(&frame[10]), "│ > 界界界界界界界 │");
        assert_eq!((x, y), (18, 10));
        // Other widths keep the cursor on a content row inside the border.
        for cols in [12u16, 16, 25, 40] {
            let (frame, x, y) = v.frame((cols, 14), &draft, None, true);
            assert!(x < cols, "cols={cols} x={x}");
            assert!(y < 14, "cols={cols} y={y}");
            let row = strip_ansi(&frame[y as usize]);
            assert!(
                row.starts_with('│') && row.ends_with('│'),
                "cols={cols} row={row:?}"
            );
        }
    }

    #[test]
    fn overlay_prompt_clips_and_places_cursor_inside_the_terminal() {
        let label = "Approve? [y]es / [a]lways (this turn) / [N]o ";
        for (cols, rows) in [(1u16, 1u16), (5, 2), (10, 3), (20, 4), (30, 6), (60, 8)] {
            let mut v = View {
                suggestions: vec!["/yolo".into()],
                context: "ctx".into(),
                ..Default::default()
            };
            let (frame, x, y) = v.frame((cols, rows), &Draft::default(), Some(label), true);
            assert_eq!(frame.len(), usize::from(rows), "cols={cols} rows={rows}");
            assert!(x < cols && y < rows, "cols={cols} rows={rows} x={x} y={y}");
            for row in &frame {
                let visible = strip_ansi(row);
                assert!(
                    unicode_width::UnicodeWidthStr::width(visible.as_str()) < usize::from(cols),
                    "cols={cols} row={visible:?}"
                );
                assert!(
                    !visible.contains("/yolo"),
                    "suggestions must hide under an overlay"
                );
            }
        }
    }

    #[test]
    fn viewport_reflows_without_losing_prompt_or_leaking_drafts() {
        let mut v = View {
            history: "one\ntwo\nthree\nfour\n".into(),
            partial: "界 reply".into(),
            context: "ask · 42/8192 ctx".into(),
            ..Default::default()
        };
        let mut draft = Draft::default();
        for c in "private界".chars() {
            draft.push(c)
        }
        draft.go(-1);
        for size in [(80, 24), (10, 5), (2, 2), (1, 1), (80, 6)] {
            let (frame, x, y) = v.frame(size, &draft, None, false);
            assert_eq!(frame.len(), usize::from(size.1));
            assert!(x < size.0);
            assert!(y <= size.1.saturating_sub(2));
            for row in &frame {
                assert!(unicode_width::UnicodeWidthStr::width(row.as_str()) < usize::from(size.0))
            }
            if size.0 == 80 {
                assert_eq!(x, 9);
                assert_eq!(frame[y as usize], "> private界");
                assert_eq!(frame.last().unwrap(), "ask · 42/8192 ctx");
                assert!(frame.iter().any(|r| r == "界 reply"));
            }
        }
    }
    #[test]
    fn streaming_rate_appears_in_bottom_status_bar() {
        assert_eq!(estimate_stream_tokens(""), 0);
        assert_eq!(estimate_stream_tokens("abcd"), 1);
        assert_eq!(estimate_stream_tokens("abcde"), 2);
        assert_eq!(format_tok_s(100, 2.0), "50.0 tok/s");
        assert_eq!(format_tok_s(5, 0.0), "50.0 tok/s");
        let mut v = View {
            history: "hello".into(),
            context: "ask · 42/8192 ctx".into(),
            stream_tokens: 120,
            stream_started: Some(
                std::time::Instant::now()
                    .checked_sub(std::time::Duration::from_secs(2))
                    .unwrap(),
            ),
            ..Default::default()
        };
        let draft = Draft::default();
        let (frame, _, _) = v.frame((80, 6), &draft, None, false);
        let bottom = frame.last().unwrap();
        assert!(bottom.contains("ask · 42/8192 ctx"), "{bottom:?}");
        assert!(bottom.contains("tok/s"), "{bottom:?}");
    }
    #[test]
    fn busy_status_shows_above_the_composer_without_hiding_context() {
        let mut v = View {
            history: "one\ntwo\n".into(),
            status: "Working".into(),
            busy_since: Some(std::time::Instant::now()),
            context: "ask · 42/8192 ctx".into(),
            ..Default::default()
        };
        let draft = Draft::default();
        let (frame, _, _) = v.frame((80, 6), &draft, None, false);
        assert_eq!(frame.len(), 6);
        assert!(frame[3].ends_with("Working · Ctrl+C cancel"));
        assert_eq!(frame[4], "> ");
        assert_eq!(frame[5], "ask · 42/8192 ctx");
        v.status = String::new();
        let (frame, _, _) = v.frame((80, 6), &draft, None, false);
        assert_eq!(frame[4], "> ");
        assert_eq!(frame[5], "ask · 42/8192 ctx");
    }
    #[test]
    fn scroll_reaches_the_first_line_of_a_long_output() {
        // 40 logical lines in a 6-row viewport: scrolling far past the top
        // must clamp so the first line is reachable, and PgUp from the top
        // must not go negative.
        let history: String = (1..=40)
            .map(|i| format!("line {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut v = View {
            history: history.clone(),
            ..Default::default()
        };
        let draft = Draft::default();
        // Scroll well past the top; the offset must clamp to the wrapped rows.
        v.offset = 10_000;
        let (frame, _, _) = v.frame((32, 6), &draft, None, false);
        assert_eq!(frame[0], "line 1", "top of history must be reachable");
        // Scrolling back down returns toward the newest lines.
        v.offset = 0;
        let (frame, _, _) = v.frame((32, 6), &draft, None, false);
        assert!(frame.iter().any(|r| r == "line 40"));
    }
    #[test]
    fn scroll_and_modal_keep_transcript_intact() {
        let mut v = View {
            history: "a\nb\nc\nd".into(),
            offset: 2,
            ..Default::default()
        };
        let draft = Draft::default();
        let (frame, _, _) = v.frame((32, 4), &draft, Some("Approve? [y/N]"), false);
        assert_eq!(&frame[..3], ["a", "b", "Approve? [y/N]"]);
        v.offset = 0;
        let (frame, _, _) = v.frame((32, 4), &draft, None, false);
        assert_eq!(&frame[..3], ["c", "d", "> "]);
    }
    #[test]
    fn wrapped_rows_restore_color_and_strip_terminal_commands() {
        let text = "\x1b[36mabc界\x1b[0m\r\n\x1b[2Jok";
        assert_eq!(wrap(text, 4, true)[1], "\x1b[36m界\x1b[0m");
        assert_eq!(wrap(text, 4, false), ["abc", "界", "Jok"]);
    }
}

#[cfg(test)]
#[test]
fn composer_tracks_the_caret_across_wraps_and_newlines() {
    let mut draft = Draft::default();
    for c in "abc界\nnext".chars() {
        draft.push(c)
    }
    let (lines, x, y) = composer_rows(&draft, "> ", 4, 3);
    assert_eq!(lines, ["> abc", "  界", "  next"]);
    assert_eq!((x, y), (6, 2));
    draft.go(-5);
    let (_, x, y) = composer_rows(&draft, "> ", 4, 3);
    assert_eq!((x, y), (4, 1));
}
