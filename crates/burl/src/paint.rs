use crate::window::Theme;
use burl_term::{CursorShape, Frame, Position, Size};
use gpui::{
    App, Bounds, Font, FontFeatures, FontWeight, Pixels, SharedString, StrikethroughStyle,
    TextAlign, TextRun, UnderlineStyle, Window, fill, font, point, px, rgb, size,
};

#[derive(Clone, Copy)]
pub struct Layout {
    pub size: Size,
    pub cell: Pixels,
    pub line: Pixels,
    pub top: Pixels,
    pub left: Pixels,
}
impl Layout {
    pub fn new(window: &Window, t: Theme) -> Self {
        let cell = window
            .text_system()
            .shape_line(
                "M".into(),
                px(t.font),
                &[run(1, t.colors.foreground, false)],
                None,
            )
            .width();
        let view = window.viewport_size();
        let line = px(t.line);
        let left = px(24.);
        let top = px(t.bar + 8.);
        let size = Size {
            cols: ((view.width - left * 2.) / cell).floor().max(2.) as u16,
            rows: ((view.height - top - px(8.)) / line).floor().max(1.) as u16,
            cell_width: f32::from(cell).round() as u16,
            cell_height: t.line as u16,
        };
        Self {
            size,
            cell,
            line,
            top,
            left,
        }
    }
    pub fn hit(&self, p: gpui::Point<Pixels>) -> (Position, bool) {
        let x = ((p.x - self.left) / self.cell).max(0.);
        let y = ((p.y - self.top) / self.line).max(0.);
        let pos = Position {
            col: (x as usize).min(self.size.cols as usize - 1),
            row: (y as usize).min(self.size.rows as usize - 1),
        };
        (pos, x.fract() >= 0.5)
    }
}
fn run(len: usize, color: u32, bold: bool) -> TextRun {
    TextRun {
        len,
        font: Font {
            weight: if bold {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::NORMAL
            },
            features: FontFeatures::disable_ligatures(),
            ..font("Lilex")
        },
        color: rgb(color).into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    }
}

// The font's ascent and descent do not span the terminal's line height.
// Join common light and heavy box strokes exactly at shared cell edges.
fn box_strokes(
    text: &str,
    at: gpui::Point<Pixels>,
    l: Layout,
    fg: u32,
    window: &mut Window,
) -> bool {
    let (left, right, up, down) = match text {
        "─" | "━" => (true, true, false, false),
        "│" | "┃" => (false, false, true, true),
        "┌" | "┏" => (false, true, false, true),
        "┐" | "┓" => (true, false, false, true),
        "└" | "┗" => (false, true, true, false),
        "┘" | "┛" => (true, false, true, false),
        "├" | "┣" => (false, true, true, true),
        "┤" | "┫" => (true, false, true, true),
        "┬" | "┳" => (true, true, false, true),
        "┴" | "┻" => (true, true, true, false),
        "┼" | "╋" => (true, true, true, true),
        _ => return false,
    };
    let weight = if "━┃┏┓┗┛┣┫┳┻╋".contains(text) {
        px(2.)
    } else {
        px(1.)
    };
    let x = (at.x + (l.cell - weight) * 0.5).round();
    let y = (at.y + (l.line - weight) * 0.5).round();
    if left || right {
        let start = if left { at.x.round() } else { x };
        let end = if right {
            (at.x + l.cell).round()
        } else {
            x + weight
        };
        window.paint_quad(fill(
            Bounds::new(point(start, y), size(end - start, weight)),
            rgb(fg),
        ));
    }
    if up || down {
        let start = if up { at.y } else { y };
        let end = if down { at.y + l.line } else { y + weight };
        window.paint_quad(fill(
            Bounds::new(point(x, start), size(weight, end - start)),
            rgb(fg),
        ));
    }
    true
}

pub fn paint(frame: &Frame, l: Layout, t: Theme, window: &mut Window, cx: &mut App) {
    let origin = point(l.left, l.top);
    let line = l.line;
    let cell = l.cell;
    for (y, row) in frame.rows.iter().take(l.size.rows as usize).enumerate() {
        paint_line(
            row,
            origin + point(px(0.), line * y as f32),
            l,
            t,
            false,
            window,
            cx,
        );
    }
    if let Some((pos, shape)) = frame.cursor {
        let at = origin + point(cell * pos.col as f32, line * pos.row as f32);
        let color = rgb(t.colors.cursor);
        let mut rect =
            |x, y, w, h| window.paint_quad(fill(Bounds::new(at + point(x, y), size(w, h)), color));
        match shape {
            CursorShape::Hidden => {}
            CursorShape::Beam => rect(px(0.), px(2.), px(2.), line - px(4.)),
            CursorShape::Underline => rect(px(0.), line - px(2.), cell, px(2.)),
            CursorShape::Block => {
                window.paint_quad(fill(Bounds::new(at, size(cell, line)), color.opacity(0.55)))
            }
            CursorShape::HollowBlock => {
                rect(px(0.), px(0.), cell, px(1.));
                rect(px(0.), line - px(1.), cell, px(1.));
                rect(px(0.), px(0.), px(1.), line);
                rect(cell - px(1.), px(0.), px(1.), line);
            }
        }
    }
    if frame.offset > 0 {
        let rows = l.size.rows as f32;
        let track = line * rows;
        let height = (track * (rows / (rows + frame.history as f32))).max(px(18.));
        let y = (track - height) * (1. - frame.offset as f32 / frame.history as f32);
        window.paint_quad(fill(
            Bounds::new(
                point(
                    l.left + l.cell * f32::from(l.size.cols) + px(16.),
                    l.top + y,
                ),
                size(px(3.), height),
            ),
            rgb(t.faint),
        ));
    }
}
pub fn paint_line(
    row: &[burl_term::Span],
    origin: gpui::Point<Pixels>,
    l: Layout,
    t: Theme,
    finished: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let line = l.line;
    let cell = l.cell;
    for span in row {
        let at = origin + point(cell * span.col as f32, px(0.));
        static LEGACY: std::sync::LazyLock<burl_term::Palette> =
            std::sync::LazyLock::new(|| Theme::load().colors);
        let style = t.colors.restyle(span.style, &LEGACY);
        let bg = if style.selected {
            t.colors.cursor
        } else {
            style.bg
        };
        if bg != t.colors.background {
            window.paint_quad(fill(
                Bounds::new(at, size(cell * span.width as f32, line)),
                rgb(bg),
            ));
        }
        if style.underline.is_none() && !style.strike && span.text.trim().is_empty() {
            continue;
        }
        let fg = if style.selected {
            t.colors.background
        } else if finished && style.fg == t.colors.foreground {
            t.muted
        } else {
            style.fg
        };
        if box_strokes(&span.text, at, l, fg, window) {
            continue;
        }
        let mut run = run(span.text.len(), fg, style.bold);
        run.underline = style.underline.map(|color| UnderlineStyle {
            thickness: px(1.),
            color: Some(rgb(color).into()),
            wavy: false,
        });
        run.strikethrough = style.strike.then_some(StrikethroughStyle {
            thickness: px(1.),
            color: None,
        });
        let shaped = window.text_system().shape_line(
            SharedString::from(span.text.clone()),
            px(t.font),
            &[run],
            span.text.is_ascii().then_some(cell),
        );
        let _ = shaped.paint(at, line, TextAlign::Left, None, window, cx);
    }
}
