use crate::attachments::{Attachment, Paste};
use anyhow::{Result, ensure};
use std::{collections::VecDeque, sync::Arc};
use unicode_width::UnicodeWidthChar;

#[derive(Clone)]
enum Unit {
    Key(char),
    Blob(Arc<str>, String),
    Image(Arc<Attachment>),
}
#[derive(Clone)]
enum Edit {
    Insert {
        at: usize,
        units: Vec<Unit>,
        before: usize,
        after: usize,
    },
    Remove {
        at: usize,
        units: Vec<Unit>,
        before: usize,
        after: usize,
    },
}
impl Edit {
    fn bytes(&self) -> usize {
        let units = match self {
            Self::Insert { units, .. } | Self::Remove { units, .. } => units,
        };
        units
            .iter()
            .map(|u| match u {
                Unit::Key(c) => c.len_utf8(),
                Unit::Blob(s, l) => s.len() + l.len(),
                Unit::Image(a) => a.block["source"]["data"].as_str().map_or(128, str::len),
            })
            .sum()
    }
}
const HISTORY_LIMIT: usize = 80;
const HISTORY_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, Default)]
pub struct Draft {
    units: Vec<Unit>,
    pos: usize,
    undo: VecDeque<Edit>,
    redo: Vec<Edit>,
    undo_bytes: usize,
}
impl Draft {
    pub fn empty(&self) -> bool {
        self.units.is_empty()
    }
    pub fn clear(&mut self) {
        if self.units.is_empty() {
            return;
        }
        let before = self.pos;
        let units = std::mem::take(&mut self.units);
        self.pos = 0;
        self.record(Edit::Remove {
            at: 0,
            units,
            before,
            after: 0,
        });
    }
    fn insert(&mut self, u: Unit) {
        let at = self.pos;
        let before = self.pos;
        self.units.insert(at, u.clone());
        self.pos += 1;
        self.record(Edit::Insert {
            at,
            units: vec![u],
            before,
            after: self.pos,
        });
    }
    fn record(&mut self, e: Edit) {
        self.redo.clear();
        let n = e.bytes();
        if n > HISTORY_BYTES {
            self.undo.clear();
            self.undo_bytes = 0;
            return;
        }
        self.undo_bytes += n;
        self.undo.push_back(e);
        while self.undo.len() > HISTORY_LIMIT || self.undo_bytes > HISTORY_BYTES {
            if let Some(old) = self.undo.pop_front() {
                self.undo_bytes = self.undo_bytes.saturating_sub(old.bytes())
            } else {
                break;
            }
        }
    }
    fn insert_many(&mut self, units: Vec<Unit>) {
        if units.is_empty() {
            return;
        }
        let at = self.pos;
        let before = self.pos;
        let count = units.len();
        self.units.splice(at..at, units.iter().cloned());
        self.pos += count;
        self.record(Edit::Insert {
            at,
            units,
            before,
            after: self.pos,
        });
    }
    pub fn push(&mut self, c: char) {
        self.insert(Unit::Key(c))
    }
    pub fn pop(&mut self) {
        if self.pos > 0 {
            let before = self.pos;
            self.pos -= 1;
            let at = self.pos;
            let unit = self.units.remove(at);
            self.record(Edit::Remove {
                at,
                units: vec![unit],
                before,
                after: self.pos,
            });
        }
    }
    pub fn delete(&mut self) {
        if self.pos < self.units.len() {
            let at = self.pos;
            let unit = self.units.remove(at);
            self.record(Edit::Remove {
                at,
                units: vec![unit],
                before: self.pos,
                after: self.pos,
            });
        }
    }
    pub fn undo(&mut self) {
        if let Some(e) = self.undo.pop_back() {
            self.undo_bytes = self.undo_bytes.saturating_sub(e.bytes());
            match &e {
                Edit::Insert { at, units, .. } => {
                    self.units.drain(*at..*at + units.len());
                }
                Edit::Remove { at, units, .. } => {
                    self.units.splice(*at..*at, units.iter().cloned());
                }
            }
            self.pos = match e {
                Edit::Insert { before, .. } | Edit::Remove { before, .. } => before,
            };
            self.redo.push(e);
        }
    }
    pub fn redo(&mut self) {
        if let Some(e) = self.redo.pop() {
            match &e {
                Edit::Insert { at, units, .. } => {
                    self.units.splice(*at..*at, units.iter().cloned());
                }
                Edit::Remove { at, units, .. } => {
                    self.units.drain(*at..*at + units.len());
                }
            }
            self.pos = match &e {
                Edit::Insert { after, .. } | Edit::Remove { after, .. } => *after,
            };
            self.undo_bytes += e.bytes();
            self.undo.push_back(e);
            while self.undo.len() > HISTORY_LIMIT || self.undo_bytes > HISTORY_BYTES {
                if let Some(old) = self.undo.pop_front() {
                    self.undo_bytes = self.undo_bytes.saturating_sub(old.bytes())
                } else {
                    break;
                }
            }
        }
    }
    pub fn matches(&self, query: &str) -> bool {
        !query.is_empty() && self.text().to_lowercase().contains(&query.to_lowercase())
    }
    pub fn go(&mut self, delta: isize) {
        self.pos = self.pos.saturating_add_signed(delta).min(self.units.len());
    }
    pub fn paste(&mut self, p: Paste) -> Result<()> {
        match p {
            Paste::Image(image) => {
                ensure!(self.images().count() < 4, "At most four images per prompt");
                self.insert(Unit::Image(Arc::new(image)));
            }
            Paste::Text(s) => {
                ensure!(s.len() <= 8_000_000, "Paste exceeds 8 MB");
                // Normalize Windows CRLF line endings to a single LF so burst
                // pastes never carry stray carriage returns into the draft.
                let s = if s.contains('\r') {
                    s.replace("\r\n", "\n").replace('\r', "\n")
                } else {
                    s
                };
                if s.len() > 256 || s.contains(['\n', '\r']) || s.trim_start().starts_with('/') {
                    let badge = format!("[Paste: {} lines, {} bytes]", s.lines().count(), s.len());
                    self.insert(Unit::Blob(s.into(), badge))
                } else {
                    self.insert_many(
                        s.chars()
                            .filter(|c| !c.is_control() || *c == '\t')
                            .map(Unit::Key)
                            .collect(),
                    )
                }
            }
        }
        Ok(())
    }
    pub fn images(&self) -> impl Iterator<Item = &Attachment> {
        self.units.iter().filter_map(|u| match u {
            Unit::Image(a) => Some(a.as_ref()),
            _ => None,
        })
    }
    pub fn text(&self) -> String {
        let mut out = String::new();
        for unit in &self.units {
            match unit {
                Unit::Key(c) => out.push(*c),
                Unit::Blob(s, _) => out.push_str(s),
                Unit::Image(_) => {}
            }
        }
        out
    }
    pub fn mention(&self) -> Option<String> {
        if self.pos != self.units.len() || !self.plain() {
            return None;
        }
        self.text()
            .rsplit(char::is_whitespace)
            .next()?
            .strip_prefix('@')
            .map(str::to_owned)
    }
    pub fn plain(&self) -> bool {
        self.units.iter().all(|u| matches!(u, Unit::Key(_)))
    }
    pub fn at_end(&self) -> bool {
        self.pos == self.units.len()
    }
    pub fn is_command(&self) -> bool {
        matches!(self.units.first(), Some(Unit::Key('/')))
            && self.units.iter().all(|u| matches!(u, Unit::Key(_)))
    }
    pub(crate) fn display_parts(&self) -> (String, String) {
        let mut left = String::new();
        let mut right = String::new();
        for (i, u) in self.units.iter().enumerate() {
            let dst = if i < self.pos { &mut left } else { &mut right };
            match u {
                Unit::Key('\t') => dst.push('→'),
                Unit::Key(c) => dst.push(*c),
                Unit::Blob(_, label) => dst.push_str(label),
                Unit::Image(image) => dst.push_str(&format!("[Image: {}]", image.label)),
            }
        }
        (crate::tools::clean(&left), crate::tools::clean(&right))
    }

    pub fn preview(&self, width: usize) -> (String, u16) {
        let (left, right) = self.display_parts();
        let left = left.replace('\n', "↵");
        let right = right.replace('\n', "↵");
        let mut remaining = width;
        let mut take = |c: &char| {
            let w = c.width().unwrap_or(0);
            if remaining < w {
                return false;
            }
            remaining -= w;
            true
        };
        let mut visible = left.chars().rev().take_while(&mut take).collect::<Vec<_>>();
        visible.reverse();
        let mut text: String = visible.into_iter().collect();
        let cursor = unicode_width::UnicodeWidthStr::width(text.as_str());
        text.extend(right.chars().take_while(take));
        (text, cursor as u16)
    }
}
#[cfg(test)]
mod history_tests {
    use super::*;
    #[test]
    fn paste_is_one_undo_and_redo() {
        let mut d = Draft::default();
        d.push('a');
        d.paste(Paste::Text("one\ntwo".into())).unwrap();
        assert_eq!(d.text(), "aone\ntwo");
        d.undo();
        assert_eq!(d.text(), "a");
        d.redo();
        assert_eq!(d.text(), "aone\ntwo");
    }
    #[test]
    fn edit_cursor_and_redo_stack() {
        let mut d = Draft::default();
        d.push('a');
        d.push('b');
        d.pop();
        assert_eq!(d.text(), "a");
        d.undo();
        assert_eq!(d.text(), "ab");
        assert_eq!(d.preview(8).1, 2);
        d.redo();
        assert_eq!(d.text(), "a");
        d.push('x');
        d.redo();
        assert_eq!(d.text(), "ax");
    }
    #[test]
    fn substring_match_ignores_case() {
        let mut d = Draft::default();
        d.paste(Paste::Text("A long pasted sentence".into()))
            .unwrap();
        assert!(d.matches("PASTED sent"));
        assert!(!d.matches("missing"));
        assert!(!d.matches(""));
    }
    #[test]
    fn history_is_bounded() {
        let mut d = Draft::default();
        for _ in 0..HISTORY_LIMIT + 5 {
            d.push('x')
        }
        for _ in 0..HISTORY_LIMIT {
            d.undo()
        }
        assert_eq!(d.text().len(), 5);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paste_round_trip() {
        let mut d = Draft::default();
        d.push('a');
        d.push('b');
        d.go(-1);
        let s = "α\r\n\txyz\n".repeat(50000);
        d.paste(Paste::Text(s.clone())).unwrap();
        let normalized = s.replace("\r\n", "\n");
        assert_eq!(d.text(), format!("a{normalized}b"));
        assert!(d.preview(60).0.contains("Paste:"));
        d.pop();
        assert_eq!(d.text(), "ab");
    }
    #[test]
    fn multiline_paste_inserts_all_lines_without_submitting() {
        let mut d = Draft::default();
        d.paste(Paste::Text("line one\r\nline two\r\nline three".into()))
            .unwrap();
        assert_eq!(d.text(), "line one\nline two\nline three");
        assert!(d.preview(120).0.contains("Paste:"));
    }
    #[test]
    fn pasted_commands_are_data() {
        let mut d = Draft::default();
        d.paste(Paste::Text("/tools auto".into())).unwrap();
        assert!(!d.is_command());
    }
    #[test]
    fn unicode_cursor() {
        let mut d = Draft::default();
        d.push('界');
        d.push('a');
        d.go(-1);
        assert_eq!(d.preview(3), ("界a".to_string(), 2));
    }
}
