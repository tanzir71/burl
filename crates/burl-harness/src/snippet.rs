//! A shareable snapshot contains only the text shown in the review.
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use burl_core::answers::{mask, sensitive_ranges};
use burl_term::{Block, Position};
use std::{ops::Range, sync::Arc};

const LIMIT: usize = 4096;
const TOO_LONG: &str = "Select a shorter excerpt. Links hold up to 4 KiB of text.";
const EMPTY: &str = "Select some output first. Commands are excluded.";

#[derive(Clone)]
pub struct Excerpt {
    pub block: Arc<Block>,
    pub matches: Option<Arc<Vec<usize>>>,
    pub selection: Option<(Position, Position)>,
}

pub struct Snippet(String);

impl Snippet {
    pub fn text(&self) -> &str {
        &self.0
    }

    pub fn link(&self) -> String {
        format!(
            "https://tanzir71.github.io/burl/snippet/#v1.{}.{}",
            self.0.len(),
            URL_SAFE_NO_PAD.encode(&self.0)
        )
    }
}

impl Excerpt {
    pub fn prepare(&self) -> Result<Snippet, &'static str> {
        let home = std::env::home_dir().unwrap_or_default();
        self.review(&home.to_string_lossy())
    }

    fn review(&self, home: &str) -> Result<Snippet, &'static str> {
        // Keep the original context for masking, including hidden filter rows.
        // Only adjacent soft-wrapped runs belong to the same logical line.
        let frame = &self.block.output;
        let mut full = String::new();
        let mut lines: Vec<Range<usize>> = Vec::new();
        let mut previous = None;
        let mut bytes = 0;
        for (i, row) in frame.rows.iter().enumerate() {
            let continued = i > 0 && frame.wraps(i - 1);
            if i > 0 && !continued {
                full.push('\n');
            }
            let visible = self
                .matches
                .as_ref()
                .is_none_or(|m| m.binary_search(&i).is_ok())
                && self
                    .selection
                    .is_none_or(|(a, b)| (a.row..=b.row).contains(&i));
            let (left, right) = self.selection.map_or((0, usize::MAX), |(a, b)| {
                (
                    if i == a.row { a.col } else { 0 },
                    if i == b.row {
                        b.col.saturating_add(1)
                    } else {
                        usize::MAX
                    },
                )
            });
            let start = full.len();
            let mut from = None;
            let mut end = start;
            for span in row {
                if visible && let Some(part) = span.selected_bytes(left, right) {
                    from.get_or_insert(full.len() + part.start);
                    end = full.len() + part.end;
                }
                full.push_str(&span.text);
            }
            if !frame.wraps(i) {
                full.truncate(start + full[start..].trim_end().len());
            }
            if !visible {
                continue;
            }
            let range = from.unwrap_or(start).min(full.len())..end.min(full.len());
            bytes += range.len();
            if continued
                && previous == i.checked_sub(1)
                && let Some(last) = lines.last_mut()
            {
                last.end = range.end;
            } else {
                lines.push(range);
            }
            previous = Some(i);
            if bytes + lines.len() > LIMIT + 1 {
                return Err(TOO_LONG);
            }
        }
        let secrets = if self.selection.is_some() || self.matches.is_some() {
            sensitive_ranges(&full, home)
        } else {
            vec![]
        };
        let mut secrets = secrets.iter().peekable();
        let mut text = String::new();
        for (i, line) in lines.into_iter().enumerate() {
            if i > 0 {
                text.push('\n');
            }
            let mut pos = line.start;
            while let Some(secret) = secrets.peek().filter(|s| s.start < line.end) {
                if secret.end <= pos {
                    secrets.next();
                    continue;
                }
                if pos >= line.end {
                    break;
                }
                if secret.start > pos {
                    text.push_str(&full[pos..secret.start]);
                }
                text.push_str("[hidden]");
                pos = secret.end.min(line.end);
            }
            text.push_str(&full[pos..line.end]);
        }
        let text = mask(&text, home).0;
        if text.trim().is_empty() {
            return Err(EMPTY);
        }
        if text.len() > LIMIT {
            return Err(TOO_LONG);
        }
        if text.chars().any(|c| (c.is_control() && !matches!(c, '\t' | '\n')) ||
            matches!(c, '\u{061c}' | '\u{200e}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')) {
            return Err("Select output without control or direction override characters.");
        }
        Ok(Snippet(text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use burl_term::{Frame, Palette, Size};
    fn excerpt(raw: &str, cols: u16, rows: u16) -> Excerpt {
        let size = Size {
            rows,
            cols,
            cell_width: 8,
            cell_height: 20,
        };
        Excerpt {
            block: Arc::new(Block {
                command: "do not include".into(),
                folder: "private".into(),
                exit: Some(0),
                elapsed: Default::default(),
                output: Frame::transcript(size, Palette::default(), raw.as_bytes()),
            }),
            selection: None,
            matches: None,
        }
    }
    #[test]
    fn masked_review_is_the_entire_payload() {
        let e = excerpt(
            "build ✓\r\n/home/sam/log a@example.com\r\nPASSWORD=example",
            40,
            3,
        );
        let s = e.review("/home/sam").unwrap();
        assert_eq!(s.text(), "build ✓\n~/log [an email]\nPASSWORD=[a value]");
        let prefix = format!(
            "https://tanzir71.github.io/burl/snippet/#v1.{}.",
            s.text().len()
        );
        assert_eq!(
            URL_SAFE_NO_PAD
                .decode(s.link().strip_prefix(&prefix).unwrap())
                .unwrap(),
            s.text().as_bytes()
        );
    }
    #[test]
    fn filters_and_cell_ranges_cannot_split_a_known_secret() {
        let mut e = excerpt("PASSWORD=example", 10, 2);
        e.selection = Some((Position { row: 0, col: 9 }, Position { row: 1, col: 2 }));
        assert_eq!(e.review("").unwrap().text(), "[hidden]");
        e.selection = None;
        e.matches = Some(Arc::new(vec![1]));
        assert_eq!(e.review("").unwrap().text(), "[hidden]");
        let mut e = excerpt(
            "-----BEGIN PRIVATE KEY-----\r\nexample\r\n-----END PRIVATE KEY-----",
            40,
            3,
        );
        e.matches = Some(Arc::new(vec![1]));
        assert_eq!(e.review("").unwrap().text(), "[hidden]");
    }
    #[test]
    fn wraps_and_wide_cells_survive_but_empty_and_overlong_output_do_not_fall_back() {
        let mut e = excerpt("abc界def", 5, 2);
        assert_eq!(e.review("").unwrap().text(), "abc界def");
        e.selection = Some((Position { row: 0, col: 4 }, Position { row: 1, col: 0 }));
        assert_eq!(e.review("").unwrap().text(), "界d");
        e.matches = Some(Arc::new(vec![]));
        assert_eq!(e.review("").err(), Some(EMPTY));
        assert_eq!(excerpt("", 12, 1).review("").err(), Some(EMPTY));
        assert_eq!(
            excerpt(&"x".repeat(4100), 100, 41).review("").err(),
            Some(TOO_LONG)
        );
    }
}
