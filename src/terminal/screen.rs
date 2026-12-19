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
    // room for the fill.
    let top_width = room.saturating_sub(2);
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
    for row in rows {
        out.push(clip_framed(
            &format!("{accent}│{COMPOSER_RESET} {row} {accent}│{COMPOSER_RESET}"),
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
    let mut visible = 0;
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
        if visible >= limit {
            break;
        }
        out.push(c);
        visible += 1;
    }
    out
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
        let (prefix, room) = prompt_layout(cols, self.auto, self.plan);
        let (input_rows, x, caret) = if let Some(label) = overlay {
            let visible = clip(label, width);
            let x = unicode_width::UnicodeWidthStr::width(visible.as_str()) as u16;
            (vec![visible], x, 0)
        } else {
            let (rows, x, caret) =
                composer_rows(draft, prefix, room, usize::from(rows / 3).clamp(1, 6));
            if styled && cols >= 12 {
                // Rounded rust/copper composer frame with a mode pill on top.
                let framed = composer_frame_block(&rows, self.auto, self.plan, cols);
                (framed, x.saturating_add(2), caret.saturating_add(1))
            } else {
                (rows, x, caret)
            }
        };
        let input = rows.saturating_sub(1 + input_rows.len() as u16);
        // A busy status gets its own row above the composer; the bottom hint
        // always keeps the context line visible.
        let status_row = usize::from(!self.status.is_empty());
        let height = usize::from(input).saturating_sub(status_row);
        let mut body = Vec::new();
        if self.history.is_empty() && self.partial.is_empty() && styled {
            if let Some(info) = self.banner.as_ref() {
                // Two-column startup banner: logo left, facts right.
                if let Some(banner) = startup_banner(info, cols, rows) {
                    body = banner.lines().map(String::from).collect()
                }
            }
            if body.is_empty()
                && let Some(art) = panda_banner(cols, input)
            {
                body = art.lines().map(String::from).collect()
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
        body.resize(height, String::new());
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
        if rows > 1 {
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
        (body, x, input + caret)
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
            cwd: Box::leak(
                agent
                    .workspace
                    .root()
                    .display()
                    .to_string()
                    .into_boxed_str(),
            ),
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
