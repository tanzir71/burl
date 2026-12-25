//! A process-backed terminal. The view gets only visible, cell-aligned spans.
mod blocks;
mod engine;
mod input;
mod marks;
mod scripts;
mod session;
#[cfg(test)]
mod tests;
#[cfg(burl_vt_trial)]
mod trial;
pub use blocks::Block;
pub use engine::CursorShape;
pub use input::{Key, Modifiers, Mouse, MouseReporter};
pub use session::{Notice, Session};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub rows: u16,
    pub cols: u16,
    pub cell_width: u16,
    pub cell_height: u16,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Palette {
    pub ansi: [u32; 16],
    pub foreground: u32,
    pub background: u32,
    pub cursor: u32,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Modes {
    pub app_cursor: bool,
    pub alternate: bool,
    pub paste: bool,
    pub focus: bool,
    pub mouse: bool,
    pub drag: bool,
    pub motion: bool,
    pub sgr: bool,
    pub utf8: bool,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Position {
    pub row: usize,
    pub col: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Style {
    /// Store palette references for live and restored scrollback. Older
    /// recordings only have the resolved dark RGB values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub palette: Option<[Option<u16>; 3]>,
    pub fg: u32,
    pub bg: u32,
    pub bold: bool,
    pub underline: Option<u32>,
    pub strike: bool,
    pub selected: bool,
}
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct Span {
    pub col: usize,
    pub width: usize,
    pub text: String,
    pub style: Style,
    pub link: Option<String>,
}
impl Span {
    /// A double-width character belongs to both cells and is never split.
    pub fn selected_bytes(&self, left: usize, right: usize) -> Option<std::ops::Range<usize>> {
        if self.col + self.width <= left || self.col >= right {
            return None;
        }
        Some(if self.text.is_ascii() && self.text.len() == self.width {
            left.saturating_sub(self.col)..(right - self.col).min(self.width)
        } else {
            0..self.text.len()
        })
    }
}
#[derive(Default, Debug, serde::Serialize, serde::Deserialize)]
pub struct Frame {
    pub rows: Vec<Vec<Span>>,
    /// Whether each visible row continues onto the next row.
    wraps: Vec<bool>,
    #[serde(skip)]
    pub modes: Modes,
    #[serde(skip)]
    pub cursor: Option<(Position, CursorShape)>,
    pub offset: usize,
    pub history: usize,
}
impl Frame {
    pub fn wraps(&self, row: usize) -> bool {
        self.wraps[row]
    }
    pub fn line(&self, index: usize) -> String {
        let mut s = String::new();
        for span in &self.rows[index] {
            s.push_str(&span.text);
        }
        s.truncate(s.trim_end().len());
        s
    }

    /// Copy logical lines, joining soft wraps but retaining explicit newlines.
    pub fn text(&self) -> String {
        let mut text = String::new();
        for i in 0..self.rows.len() {
            if i > 0 && !self.wraps[i - 1] {
                text.push('\n');
            }
            if self.wraps[i] {
                for span in &self.rows[i] {
                    text.push_str(&span.text);
                }
            } else {
                text.push_str(&self.line(i));
            }
        }
        text
    }
    /// Render a fixed terminal transcript without starting a shell.
    pub fn transcript(size: Size, palette: Palette, bytes: &[u8]) -> Self {
        let mut grid = engine::Grid::new(size, palette, std::sync::mpsc::channel().0);
        grid.advance(bytes);
        grid.frame()
    }

    pub fn link(&self, pos: Position) -> Option<String> {
        let row = self.rows.get(pos.row)?;
        let span = row
            .iter()
            .find(|s| s.col <= pos.col && pos.col < s.col + s.width)?;
        if let Some(link) = &span.link {
            return http_url(link);
        }
        let mut first = pos.row;
        while first > 0 && self.wraps[first - 1] {
            first -= 1;
        }
        let mut line = String::new();
        let mut at = 0;
        let mut clipped = false;
        for y in first..self.rows.len() {
            for s in &self.rows[y] {
                if y == pos.row && s.col == span.col {
                    at = line.len();
                    // Only ASCII cells are coalesced. Both halves of a wide
                    // character point to the start of its UTF-8 sequence.
                    if s.text.is_ascii() {
                        at += pos.col - s.col;
                    }
                }
                line.push_str(&s.text);
            }
            if !self.wraps[y] {
                break;
            }
            clipped = y + 1 == self.rows.len();
        }
        let delim = |c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'' | '\u{60}');
        let left = line[..at].rsplit(delim).next()?;
        let right = line[at..].split(delim).next()?;
        if clipped && at + right.len() == line.len() {
            return None;
        }
        let word = &line[at - left.len()..at + right.len()];
        let mut url = word.trim_start_matches(['(', '[']);
        let start = word.len() - url.len();
        let excess = |open, close| {
            url.matches(close)
                .count()
                .saturating_sub(url.matches(open).count())
        };
        let mut parens = excess('(', ')');
        let mut brackets = excess('[', ']');
        while let Some(last) = url.as_bytes().last() {
            match last {
                b'.' | b',' | b';' | b':' => (),
                b')' if parens > 0 => parens -= 1,
                b']' if brackets > 0 => brackets -= 1,
                _ => break,
            }
            url = &url[..url.len() - 1];
        }
        if !(start..start + url.len()).contains(&left.len()) {
            return None;
        }
        http_url(url)
    }
}
fn http_url(s: &str) -> Option<String> {
    let tail = s
        .strip_prefix("https://")
        .or_else(|| s.strip_prefix("http://"))?;
    (!tail.is_empty() && !s.chars().any(|c| c.is_whitespace() || c.is_control()))
        .then(|| s.to_string())
}

pub enum Update {
    Scroll(i32),
    Bottom,
    Select(Position, bool, usize),
    Drag(Position, bool),
}
trait Engine: Send {
    fn advance(&mut self, data: &[u8]);
    fn resize(&mut self, size: Size);
    fn frame(&self) -> Frame;
    fn freeze(&mut self) -> Frame;
    fn update(&mut self, update: Update);
    fn copy(&self) -> Option<String>;
}
