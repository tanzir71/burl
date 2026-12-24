//! A process-backed terminal. The view gets only visible, cell-aligned spans.
mod engine;
mod input;
mod session;
#[cfg(test)]
mod tests;
pub use engine::CursorShape;
pub use input::{Key, Modifiers, Mouse};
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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Style {
    pub fg: u32,
    pub bg: u32,
    pub bold: bool,
    pub underline: Option<u32>,
    pub strike: bool,
    pub selected: bool,
}
#[derive(Debug)]
pub struct Span {
    pub col: usize,
    pub width: usize,
    pub text: String,
    pub style: Style,
    pub link: Option<String>,
}
#[derive(Default, Debug)]
pub struct Frame {
    pub rows: Vec<Vec<Span>>,
    pub modes: Modes,
    pub cursor: Option<(Position, CursorShape)>,
    pub offset: usize,
    pub history: usize,
}
impl Frame {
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
        let mut line = String::new();
        let mut at = 0;
        for s in row {
            if s.col == span.col {
                at = line.len()
                    + if s.text.is_ascii() {
                        pos.col - s.col
                    } else {
                        0
                    };
            }
            line.push_str(&s.text);
        }
        let delim = |c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'' | '\u{60}');
        let left = line[..at].rsplit(delim).next()?;
        let right = line[at..].split(delim).next()?;
        let word = format!("{left}{right}");
        http_url(
            word.trim_start_matches(['(', '['])
                .trim_end_matches(['.', ',', ')', ']', ';', ':']),
        )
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
    fn update(&mut self, update: Update);
    fn copy(&self) -> Option<String>;
}
