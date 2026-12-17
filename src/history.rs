use anyhow::Result;
use crossterm::{
    cursor,
    event::{self, Event, KeyCode, KeyEventKind},
    queue,
    terminal::{self, Clear, ClearType},
};
use serde_json::Value;
use std::io::{self, Write};
use unicode_width::UnicodeWidthChar;

fn transcript(messages: &[Value], expanded: bool) -> String {
    let mut text = String::new();
    for msg in messages {
        let role = if msg["role"] == "assistant" {
            "Litho"
        } else {
            "You"
        };
        let mut append = |label: &str, body: &str| {
            text.push_str(label);
            text.push_str(": ");
            text.push_str(body);
            text.push('\n');
        };
        if let Some(body) = msg["content"].as_str() {
            append(role, body);
        } else if let Some(blocks) = msg["content"].as_array() {
            for block in blocks {
                match block["type"].as_str() {
                    Some("text") => append(role, block["text"].as_str().unwrap_or_default()),
                    Some("image") => append(role, "[image]"),
                    Some("tool_use") => append("Tool", block["name"].as_str().unwrap_or_default()),
                    Some("tool_result") if expanded => {
                        if let Some(items) = block["content"].as_array() {
                            for item in items {
                                if item["type"] == "text" {
                                    append("Result", item["text"].as_str().unwrap_or_default());
                                }
                            }
                        } else {
                            append("Result", block["content"].as_str().unwrap_or_default());
                        }
                    }
                    Some("tool_result") => append("Result", "[collapsed]"),
                    _ => {}
                }
            }
        }
    }
    crate::tools::clean(&text).replace('\t', "    ")
}

// Store byte ranges into one transcript so scrolling does not copy the history.
fn wrap(text: &str, width: usize) -> Vec<&str> {
    let mut rows = vec![];
    for line in text.lines() {
        let (mut start, mut used) = (0, 0);
        for (i, c) in line.char_indices() {
            let cells = c.width().unwrap_or(0);
            if cells > width {
                if start < i {
                    rows.push(&line[start..i]);
                }
                start = i + c.len_utf8();
                used = 0;
                continue;
            }
            if used + cells > width {
                rows.push(&line[start..i]);
                start = i;
                used = 0;
            }
            used += cells;
        }
        rows.push(&line[start..]);
    }
    rows
}

pub(crate) fn show(messages: &[Value]) -> Result<()> {
    let mut out = io::stdout();
    let mut expanded = false;
    let mut offset = 0usize;
    'layout: loop {
        let (cols, height) = terminal::size()?;
        let width = usize::from(cols.saturating_sub(1));
        let page = usize::from(height.saturating_sub(1));
        let text = transcript(messages, expanded);
        let rows = wrap(&text, width);
        let max = rows.len().saturating_sub(page);
        loop {
            offset = offset.min(max);
            let start = max - offset;
            queue!(out, cursor::MoveTo(0, 0), Clear(ClearType::All))?;
            for (y, row) in rows.iter().skip(start).take(page).enumerate() {
                queue!(out, cursor::MoveTo(0, y as u16))?;
                write!(out, "{row}")?;
            }
            let label = format!(
                "q exit | t {} tools | {}/{} | arrows PgUp PgDn",
                if expanded { "hide" } else { "show" },
                (start + page).min(rows.len()),
                rows.len()
            );
            queue!(
                out,
                cursor::MoveTo(0, page as u16),
                Clear(ClearType::CurrentLine)
            )?;
            write!(out, "{}", &label[..width.min(label.len())])?;
            out.flush()?;
            match event::read()? {
                Event::Resize(_, _) => continue 'layout,
                Event::Key(k) if k.kind == KeyEventKind::Press => match k.code {
                    KeyCode::Char('q') | KeyCode::Esc | KeyCode::Enter => break 'layout,
                    KeyCode::Char('c') if k.modifiers.contains(event::KeyModifiers::CONTROL) => {
                        break 'layout;
                    }
                    KeyCode::Char('t') => {
                        expanded = !expanded;
                        continue 'layout;
                    }
                    KeyCode::Up | KeyCode::Char('k') => offset = offset.saturating_add(1),
                    KeyCode::Down | KeyCode::Char('j') => offset = offset.saturating_sub(1),
                    KeyCode::PageUp => offset = offset.saturating_add(page),
                    KeyCode::PageDown => offset = offset.saturating_sub(page),
                    KeyCode::Home => offset = max,
                    KeyCode::End => offset = 0,
                    _ => {}
                },
                _ => {}
            }
        }
    }
    queue!(out, cursor::MoveToColumn(0), Clear(ClearType::CurrentLine))?;
    out.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn tool_output_is_optional_and_images_never_dump_data() {
        let h = [
            json!({"role":"user","content":"hi"}),
            json!({"role":"assistant","content":[{"type":"tool_use","name":"read_file"}]}),
            json!({"role":"user","content":[{"type":"tool_result","content":"private\u{1b}[2J"},{"type":"image","source":{"data":"encoded"}}]}),
        ];
        let folded = transcript(&h, false);
        assert!(folded.contains("read_file") && !folded.contains("private"));
        let full = transcript(&h, true);
        assert!(full.contains("private") && !full.contains("encoded") && !full.contains('\x1b'));
    }
    #[test]
    fn narrow_wrapping_preserves_unicode_and_empty_lines() {
        let text = "a\u{6771}b\n\nc";
        assert_eq!(wrap(text, 3), ["a\u{6771}", "b", "", "c"]);
        for width in 0..50 {
            for line in wrap(text, width) {
                assert!(unicode_width::UnicodeWidthStr::width(line) <= width);
            }
        }
    }
}
