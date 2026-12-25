use super::{Engine, Frame, Modes, Palette, Position, Size, Span, Style, Update};
pub use alacritty_terminal::vte::ansi::CursorShape;
use alacritty_terminal::{
    event::{Event, EventListener, WindowSize},
    grid::{Dimensions, Scroll},
    index::{Column, Line, Point, Side},
    selection::{Selection, SelectionType},
    term::{Config, Term, TermMode, cell::Flags, color::Colors},
    vte::ansi::{Color, CursorStyle, Processor, Rgb},
};
use parking_lot::Mutex;
use std::sync::{Arc, mpsc::Sender};

impl Dimensions for Size {
    fn columns(&self) -> usize {
        self.cols.into()
    }
    fn screen_lines(&self) -> usize {
        self.rows.into()
    }
    fn total_lines(&self) -> usize {
        self.rows.into()
    }
}

const DIM: u16 = 1 << 9;
impl Palette {
    pub(super) fn get(&self, index: usize) -> u32 {
        match index {
            0..16 => self.ansi[index],
            16..232 => {
                let i = (index - 16) as u32;
                let channel = |n: u32| if n == 0 { 0 } else { 55 + n * 40 };
                channel(i / 36) << 16 | channel((i / 6) % 6) << 8 | channel(i % 6)
            }
            232..256 => (8 + (index as u32 - 232) * 10) * 65793,
            256 => self.foreground,
            257 => self.background,
            258 => self.cursor,
            259..267 => dim(self.ansi[index - 259]),
            267 => self.ansi[15],
            268 => dim(self.foreground),
            _ => self.foreground,
        }
    }
    fn resolve(&self, color: Color, overrides: &Colors) -> (u32, Option<u16>) {
        let pack = |rgb: Rgb| u32::from_be_bytes([0, rgb.r, rgb.g, rgb.b]);
        let index = match color {
            Color::Spec(rgb) => return (pack(rgb), None),
            Color::Indexed(i) => i as usize,
            Color::Named(i) => i as usize,
        };
        if let Some(rgb) = overrides[index] {
            return (pack(rgb), None);
        }
        (
            self.get(index),
            (!(16..256).contains(&index)).then_some(index as u16),
        )
    }
    /// Leave RGB, indexed cube colours and application overrides alone.
    pub fn restyle(&self, mut style: Style, legacy: &Self) -> Style {
        let channel = |slot: usize, rgb: u32| {
            if let Some(indices) = style.palette {
                return match indices[slot] {
                    None => rgb,
                    Some(i) if i >= DIM => dim(self.get(usize::from(i - DIM))),
                    Some(i) => self.get(usize::from(i)),
                };
            }
            if rgb == legacy.background {
                self.background
            } else if rgb == legacy.foreground {
                self.foreground
            } else if let Some(i) = legacy.ansi.iter().position(|&value| value == rgb) {
                self.ansi[i]
            } else {
                rgb
            }
        };
        style.fg = channel(0, style.fg);
        style.bg = channel(1, style.bg);
        style.underline = style.underline.map(|color| channel(2, color));
        style
    }
}
fn dim(c: u32) -> u32 {
    let mut bytes = c.to_be_bytes();
    for byte in &mut bytes {
        *byte = (*byte as u16 * 2 / 3) as u8;
    }
    u32::from_be_bytes(bytes)
}

struct Listener {
    tx: Sender<Vec<u8>>,
    size: Arc<Mutex<Size>>,
    palette: Palette,
}
impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        let reply = match event {
            Event::PtyWrite(text) => text,
            Event::TextAreaSizeRequest(reply) => {
                let s = *self.size.lock();
                reply(WindowSize {
                    num_lines: s.rows,
                    num_cols: s.cols,
                    cell_width: s.cell_width,
                    cell_height: s.cell_height,
                })
            }
            Event::ColorRequest(index, reply) => {
                let [_, r, g, b] = self.palette.get(index).to_be_bytes();
                reply(Rgb { r, g, b })
            }
            // Untrusted output cannot read or overwrite the system clipboard.
            _ => return,
        };
        let _ = self.tx.send(reply.into_bytes());
    }
}

impl From<TermMode> for Modes {
    fn from(m: TermMode) -> Self {
        Self {
            app_cursor: m.contains(TermMode::APP_CURSOR),
            alternate: m.contains(TermMode::ALT_SCREEN),
            paste: m.contains(TermMode::BRACKETED_PASTE),
            focus: m.contains(TermMode::FOCUS_IN_OUT),
            mouse: m.intersects(TermMode::MOUSE_MODE),
            drag: m.contains(TermMode::MOUSE_DRAG),
            motion: m.contains(TermMode::MOUSE_MOTION),
            sgr: m.contains(TermMode::SGR_MOUSE),
            utf8: m.contains(TermMode::UTF8_MOUSE),
        }
    }
}

pub(crate) struct Grid {
    term: Term<Listener>,
    parser: Processor,
    palette: Palette,
    size: Arc<Mutex<Size>>,
}
impl Grid {
    pub fn new(size: Size, palette: Palette, tx: Sender<Vec<u8>>) -> Self {
        let cfg = Config {
            scrolling_history: 10000,
            default_cursor_style: CursorStyle {
                shape: CursorShape::Beam,
                blinking: false,
            },
            ..Default::default()
        };
        let dims = Arc::new(Mutex::new(size));
        let term = Term::new(
            cfg,
            &size,
            Listener {
                tx,
                palette,
                size: dims.clone(),
            },
        );
        Self {
            term,
            parser: Processor::new(),
            palette,
            size: dims,
        }
    }
    fn point(&self, pos: Position) -> Point {
        let grid = self.term.grid();
        let row = pos.row.min(grid.screen_lines() - 1);
        let col = pos.col.min(grid.columns() - 1);
        Point::new(Line(row as i32 - grid.display_offset() as i32), Column(col))
    }
}
impl Engine for Grid {
    fn advance(&mut self, data: &[u8]) {
        self.parser.advance(&mut self.term, data);
    }
    fn resize(&mut self, size: Size) {
        self.term.resize(size);
        *self.size.lock() = size;
    }
    fn update(&mut self, update: Update) {
        match update {
            Update::Scroll(delta) => self.term.scroll_display(Scroll::Delta(delta)),
            Update::Bottom => {
                self.term.selection = None;
                if self.term.grid().display_offset() != 0 {
                    self.term.scroll_display(Scroll::Bottom);
                }
            }
            Update::Select(pos, right, count) => {
                let ty = match count {
                    2 => SelectionType::Semantic,
                    3.. => SelectionType::Lines,
                    _ => SelectionType::Simple,
                };
                self.term.selection = Some(Selection::new(
                    ty,
                    self.point(pos),
                    if right { Side::Right } else { Side::Left },
                ));
            }
            Update::Drag(pos, right) => {
                let p = self.point(pos);
                if let Some(sel) = &mut self.term.selection {
                    sel.update(p, if right { Side::Right } else { Side::Left });
                }
            }
        }
    }
    fn copy(&self) -> Option<String> {
        self.term.selection_to_string().filter(|s| !s.is_empty())
    }
    fn freeze(&mut self) -> Frame {
        // Walk the saved rows exactly once on the reader thread. No grid or
        // shaped glyphs survive the command.
        self.term.selection = None;
        self.term.scroll_display(Scroll::Top);
        let mut output = Frame::default();
        loop {
            let page = self.frame();
            let count = if page.offset == 0 {
                page.rows.len()
            } else {
                page.offset.min(page.rows.len())
            };
            output.wraps.extend_from_slice(&page.wraps[..count]);
            output.rows.extend(page.rows.into_iter().take(count));
            if page.offset == 0 {
                break;
            }
            self.term.scroll_display(Scroll::Delta(-(count as i32)));
        }
        output.trim_for_block(self.palette.background);
        output
    }
    fn frame(&self) -> Frame {
        let content = self.term.renderable_content();
        let mut rows: Vec<Vec<Span>> = (0..self.term.grid().screen_lines())
            .map(|_| Vec::new())
            .collect();
        let mut wraps = vec![false; rows.len()];
        let offset = content.display_offset;
        let cursor = content.cursor;
        let cy = cursor.point.line.0 as usize + offset;
        let cursor = (cy < rows.len() && cursor.shape != CursorShape::Hidden).then_some((
            Position {
                row: cy,
                col: cursor.point.column.0,
            },
            cursor.shape,
        ));
        let resolve = |c| self.palette.resolve(c, content.colors);
        for item in content.display_iter {
            let cell = item.cell;
            let f = cell.flags;
            let y = (item.point.line.0 + offset as i32) as usize;
            if f.contains(Flags::WRAPLINE) {
                wraps[y] = true;
            }
            if f.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                continue;
            }
            let row = &mut rows[y];
            let col = item.point.column.0;
            let mut fg = resolve(cell.fg);
            let mut bg = resolve(cell.bg);
            if f.contains(Flags::DIM) {
                fg = (dim(fg.0), fg.1.map(|index| index + DIM));
            }
            if f.contains(Flags::INVERSE) {
                std::mem::swap(&mut fg, &mut bg);
            }
            let selected = content
                .selection
                .as_ref()
                .is_some_and(|s| s.contains(item.point));
            let link = cell.hyperlink();
            let underline = (f.intersects(Flags::ALL_UNDERLINES) || link.is_some())
                .then(|| cell.underline_color().map(resolve).unwrap_or(fg));
            let style = Style {
                palette: Some([fg.1, bg.1, underline.and_then(|u| u.1)]),
                fg: fg.0,
                bg: bg.0,
                selected,
                bold: f.contains(Flags::BOLD),
                underline: underline.map(|u| u.0),
                strike: f.contains(Flags::STRIKEOUT),
            };
            let hidden = f.contains(Flags::HIDDEN);
            let symbol = if hidden || cell.c == '\0' {
                ' '
            } else {
                cell.c
            };
            let cols = if f.contains(Flags::WIDE_CHAR) { 2 } else { 1 };
            // Anchor fallback glyphs independently of the font's advance.
            if symbol.is_ascii()
                && cell.zerowidth().is_none()
                && link.is_none()
                && let Some(last) = row.last_mut()
                && last.style == style
                && last.link.is_none()
                && last.col + last.width == col
                && last.text.len() == last.width
            {
                last.text.push(symbol);
                last.width += 1;
                continue;
            }
            let mut text = String::from(symbol);
            if !hidden && let Some(extra) = cell.zerowidth() {
                text.extend(extra);
            }
            row.push(Span {
                col,
                width: cols,
                text,
                style,
                link: link.map(|l| l.uri().to_owned()),
            });
        }
        Frame {
            rows,
            wraps,
            modes: content.mode.into(),
            cursor,
            offset,
            history: self.term.grid().history_size(),
        }
    }
}

impl Frame {
    pub(super) fn trim_for_block(&mut self, background: u32) {
        for (row, wrap) in self.rows.iter_mut().zip(&self.wraps) {
            if *wrap {
                continue;
            }
            while let Some(last) = row.last_mut() {
                if last.style.bg != background
                    || last.style.underline.is_some()
                    || last.style.strike
                    || last.link.is_some()
                {
                    break;
                }
                let n = last.text.trim_end_matches(' ').len();
                if n != 0 {
                    last.width -= last.text.len() - n;
                    last.text.truncate(n);
                    last.text.shrink_to_fit();
                    break;
                }
                row.pop();
            }
        }
        while self.rows.last().is_some_and(Vec::is_empty) {
            self.rows.pop();
            self.wraps.pop();
        }
    }
}
