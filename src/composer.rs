use crate::attachments::{Attachment, Paste};
use anyhow::{Result, ensure};
use std::sync::Arc;
use unicode_width::UnicodeWidthChar;

#[derive(Clone)]
enum Unit {
    Key(char),
    Blob(Arc<str>, String),
    Image(Arc<Attachment>),
}
#[derive(Default, Clone)]
pub struct Draft {
    units: Vec<Unit>,
    pos: usize,
}
impl Draft {
    pub fn empty(&self) -> bool {
        self.units.is_empty()
    }
    pub fn clear(&mut self) {
        *self = Self::default()
    }
    fn insert(&mut self, u: Unit) {
        self.units.insert(self.pos, u);
        self.pos += 1;
    }
    pub fn push(&mut self, c: char) {
        self.insert(Unit::Key(c))
    }
    pub fn pop(&mut self) {
        if self.pos > 0 {
            self.pos -= 1;
            self.delete();
        }
    }
    pub fn delete(&mut self) {
        if self.pos < self.units.len() {
            self.units.remove(self.pos);
        }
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
                if s.len() > 256 || s.contains(['\n', '\r']) || s.trim_start().starts_with('/') {
                    let badge = format!("[Paste: {} lines, {} bytes]", s.lines().count(), s.len());
                    self.insert(Unit::Blob(s.into(), badge))
                } else {
                    for c in s.chars().filter(|c| !c.is_control() || *c == '\t') {
                        self.push(c)
                    }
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
    pub fn plain(&self) -> bool {
        self.units.iter().all(|u| matches!(u, Unit::Key(_)))
    }
    pub fn is_command(&self) -> bool {
        matches!(self.units.first(), Some(Unit::Key('/')))
            && self.units.iter().all(|u| matches!(u, Unit::Key(_)))
    }
    pub fn preview(&self, width: usize) -> (String, u16) {
        let mut left = String::new();
        let mut right = String::new();
        for (i, u) in self.units.iter().enumerate() {
            let dst = if i < self.pos { &mut left } else { &mut right };
            match u {
                Unit::Key('\n') => dst.push('↵'),
                Unit::Key('\t') => dst.push('→'),
                Unit::Key(c) => dst.push(*c),
                Unit::Blob(_, label) => dst.push_str(label),
                Unit::Image(image) => dst.push_str(&format!("[Image: {}]", image.label)),
            }
        }
        let mut remaining = width;
        let mut take = |c: &char| {
            let w = c.width().unwrap_or(0);
            if remaining < w {
                return false;
            }
            remaining -= w;
            true
        };
        let mut visible = crate::tools::clean(&left)
            .chars()
            .rev()
            .take_while(&mut take)
            .collect::<Vec<_>>();
        visible.reverse();
        let mut text: String = visible.into_iter().collect();
        let cursor = unicode_width::UnicodeWidthStr::width(text.as_str());
        text.extend(crate::tools::clean(&right).chars().take_while(take));
        (text, cursor as u16)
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
        assert_eq!(d.text(), format!("a{s}b"));
        assert!(d.preview(60).0.contains("Paste:"));
        d.pop();
        assert_eq!(d.text(), "ab");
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
