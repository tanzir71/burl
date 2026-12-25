use crate::{
    paint::{self, Layout},
    window::Theme,
};
use burl_core::FOLD_AFTER;
use burl_term::{Block, Position};
use gpui::{
    App, FontFeatures, FontWeight, MouseButton, Role, Window, canvas, div, point, prelude::*, px,
    rgb,
};
use std::{rc::Rc, sync::Arc};

const HEADER: f32 = 40.;
const MORE: f32 = 30.;

#[derive(Clone, Copy)]
pub enum Action {
    Copy,
    Link,
    Again,
    Filter,
    Bookmark,
    Fold,
    More,
    Offer,
}
pub type Handler = Rc<dyn Fn(usize, Action, &mut Window, &mut App)>;

pub struct Entry {
    pub block: Arc<Block>,
    pub bookmark: bool,
    pub folded: bool,
    expanded: bool,
    pub query: String,
    pub offer: Option<String>,
    matches: Option<Arc<Vec<usize>>>,
}
impl Entry {
    pub fn word(&self, p: Position) -> Option<(Position, Position)> {
        let mut start = None;
        let mut end = 0;
        for span in self.block.output.rows.get(p.row)? {
            // An ASCII run contains a character per cell. Other spans are
            // single graphemes and can occupy two cells.
            let plain = span.text.is_ascii() && span.text.len() == span.width;
            for (offset, c) in span.text.chars().enumerate() {
                if !plain && offset > 0 {
                    break;
                }
                let col = span.col + offset;
                if c.is_whitespace() {
                    if col >= p.col {
                        break;
                    }
                    start = None;
                } else {
                    start.get_or_insert(col);
                    end = if plain { col } else { col + span.width - 1 };
                }
            }
            if end + 1 < span.col + span.width && span.col + span.width > p.col {
                break;
            }
        }
        let start = start?;
        (start <= p.col && p.col <= end)
            .then_some((Position { col: start, ..p }, Position { col: end, ..p }))
    }
    pub fn copy(&self) -> String {
        if let Some(rows) = &self.matches {
            rows.iter()
                .map(|&i| self.block.output.line(i))
                .collect::<Vec<_>>()
                .join("\n")
        } else {
            self.block.output.text()
        }
    }
    fn len(&self) -> usize {
        self.matches
            .as_ref()
            .map_or(self.block.output.rows.len(), |m| m.len())
    }
    fn visible(&self) -> usize {
        if self.folded {
            0
        } else if self.expanded {
            self.len()
        } else {
            self.len().min(FOLD_AFTER)
        }
    }
    fn extra(&self) -> bool {
        !self.folded && self.len() > FOLD_AFTER
    }
    fn height(&self, line: f32) -> f32 {
        (if self.offer.is_some() { MORE } else { 0. })
            + HEADER
            + (self.visible() as f32 * line)
            + if self.extra() { MORE } else { 0. }
            + 11.
    }
    fn row(&self, i: usize) -> usize {
        self.matches.as_ref().map_or(i, |m| m[i])
    }
    pub fn filter(&mut self, query: &str) {
        self.query = query.to_owned();
        self.folded = false;
        let needle = query.to_lowercase();
        let output = &self.block.output;
        self.matches = (!needle.is_empty()).then(|| {
            Arc::new(
                (0..output.rows.len())
                    .filter(|i| output.line(*i).to_lowercase().contains(&needle))
                    .collect(),
            )
        });
    }
    fn timing(&self) -> String {
        let ms = self.block.elapsed.as_millis();
        let elapsed = if ms < 1000 {
            format!("{ms} ms")
        } else {
            format!("{:.1} s", self.block.elapsed.as_secs_f32())
        };
        match self.block.exit {
            Some(0) => elapsed,
            Some(n) => format!(
                "Stopped with exit code {n} after {}",
                if ms >= 100 {
                    format!("{:.1} s", self.block.elapsed.as_secs_f32())
                } else {
                    elapsed
                }
            ),
            None => format!("Exit code unavailable · {elapsed}"),
        }
    }
}

#[derive(Default)]
pub struct Timeline {
    pub entries: Vec<Entry>,
    pub current: Option<usize>,
    offset: f32,
    pub selection: Option<(usize, Position, Position)>,
}
impl Timeline {
    pub fn at_start(&self, line: f32, h: f32) -> bool {
        self.top(line, h) >= -line
    }
    pub fn prepend(
        &mut self,
        page: burl_harness::history::Page,
        pane: &burl_harness::threads::Pane,
    ) {
        let mut older = Vec::new();
        for (i, block) in page.blocks.into_iter().enumerate() {
            let seq = i + page.before;
            older.push(Entry {
                block,
                bookmark: pane.bookmarks.contains(&seq),
                folded: pane.folded.contains(&seq),
                expanded: false,
                offer: None,
                query: String::new(),
                matches: None,
            });
        }
        let n = older.len();
        if let Some(current) = self.current.as_mut() {
            *current += n
        }
        if let Some((i, _, _)) = self.selection.as_mut() {
            *i += n
        }
        older.append(&mut self.entries);
        self.entries = older;
    }
    pub fn push(&mut self, block: Arc<Block>) {
        self.entries.push(Entry {
            block,
            bookmark: false,
            folded: false,
            expanded: false,
            offer: None,
            query: String::new(),
            matches: None,
        });
        self.current = None;
        self.selection = None;
        self.offset = 0.;
    }
    fn total(&self, line: f32) -> f32 {
        self.entries.iter().map(|e| e.height(line)).sum()
    }
    pub fn scroll(&mut self, dy: f32, line: f32, h: f32) {
        self.offset = (self.offset + dy).clamp(0., (self.total(line) - h).max(0.));
        self.current = None;
    }
    pub fn select(&mut self, i: usize, line: f32, h: f32) {
        self.current = Some(i);
        let end: f32 = self.entries[i..].iter().map(|e| e.height(line)).sum();
        self.offset = (end - h).clamp(0., (self.total(line) - h).max(0.));
    }
    pub fn step(&mut self, up: bool, marked: bool, line: f32, h: f32) {
        let end = self.entries.len();
        let from = self.current.unwrap_or(end);
        let mut indices = if up {
            0..from
        } else {
            self.current.map_or(0, |i| i + 1)..end
        };
        let matches = |i: &usize| !marked || self.entries[*i].bookmark;
        let found = if up {
            indices.rfind(matches)
        } else {
            indices.find(matches)
        };
        if let Some(i) = found {
            self.select(i, line, h)
        } else if !up {
            self.current = None;
            self.offset = 0.;
        }
    }
    pub fn toggle(&mut self, i: usize, action: Action, line: f32, h: f32) {
        let e = &mut self.entries[i];
        match action {
            Action::Fold => e.folded = !e.folded,
            Action::More => e.expanded = !e.expanded,
            Action::Bookmark => {
                e.bookmark = !e.bookmark;
                return;
            }
            _ => return,
        }
        self.select(i, line, h);
    }
    fn top(&self, line: f32, h: f32) -> f32 {
        (h - self.total(line) + self.offset).min(0.)
    }
    pub fn hit(&self, x: f32, mut y: f32, layout: Layout, h: f32) -> Option<(usize, Position)> {
        let line = f32::from(layout.line);
        y -= self.top(line, h);
        for (i, e) in self.entries.iter().enumerate() {
            let height = e.height(line);
            if y < height {
                if y < HEADER {
                    return None;
                }
                let row = ((y - HEADER) / line) as usize;
                if row >= e.visible() {
                    return None;
                }
                return Some((
                    i,
                    Position {
                        row: e.row(row),
                        col: ((x - 24.) / f32::from(layout.cell)).max(0.) as usize,
                    },
                ));
            }
            y -= height;
        }
        None
    }
    pub fn selected(&self) -> Option<String> {
        let (i, a, b) = self.selection?;
        let (a, b) = ordered(a, b);
        let e = &self.entries[i];
        let mut lines = Vec::new();
        for y in a.row..=b.row {
            if e.matches
                .as_ref()
                .is_some_and(|m| m.binary_search(&y).is_err())
            {
                continue;
            }
            let mut s = String::new();
            for span in &e.block.output.rows[y] {
                let left = if y == a.row { a.col } else { 0 };
                let right = if y == b.row { b.col + 1 } else { usize::MAX };
                if let Some(bytes) = span.selected_bytes(left, right) {
                    s.push_str(&span.text[bytes]);
                }
            }
            s.truncate(s.trim_end_matches(' ').len());
            lines.push(s);
        }
        Some(lines.join("\n")).filter(|s| !s.is_empty())
    }

    pub fn excerpt(&self, i: usize) -> burl_harness::snippet::Excerpt {
        let e = &self.entries[i];
        burl_harness::snippet::Excerpt {
            block: e.block.clone(),
            matches: e.matches.clone(),
            selection: self
                .selection
                .filter(|(n, _, _)| *n == i)
                .map(|(_, a, b)| ordered(a, b)),
        }
    }

    pub fn view(
        &self,
        t: Theme,
        l: Layout,
        h: f32,
        width: f32,
        act: Handler,
        reader: &mut crate::Reader,
    ) -> impl IntoElement + use<> {
        let mut body = div()
            .relative()
            .size_full()
            .overflow_hidden()
            .text_size(px(t.font))
            .font_family("SUSE");
        let mut y = self.top(t.line, h);
        for (index, e) in self.entries.iter().enumerate() {
            let height = e.height(t.line);
            if y >= h {
                break;
            }
            if y + height <= 0. {
                y += height;
                continue;
            }
            let block = e.block.clone();
            let failed = block.exit != Some(0);
            let bg = if failed { t.danger } else { t.pane_bg };
            let group = format!("block-{index}");
            let head = (-y).clamp(0., height - HEADER);
            let button = |action: Action, label: &'static str, key: &'static str| {
                let act = act.clone();
                div()
                    .id((label, index))
                    .role(Role::Button)
                    .aria_label(format!("{label} Alt {key}"))
                    .cursor_pointer()
                    .rounded(px(4.))
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .px(px(6.))
                    .py(px(3.))
                    .text_size(px(t.small))
                    .text_color(rgb(t.muted))
                    .hover(move |s| s.bg(rgb(t.hover)))
                    .child(label)
                    .child(
                        div()
                            .font_family("Lilex")
                            .text_color(rgb(t.faint))
                            .child(format!("Alt {key}")),
                    )
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(move |_, w, cx| act(index, action, w, cx))
            };
            let mut tools = div().flex().items_center().gap(px(2.)).bg(rgb(bg));
            let compact = width < 1010.;
            for (action, label, key) in [
                (Action::Copy, "Copy", "C"),
                (Action::Link, "Link", "K"),
                (Action::Again, "Run again", "R"),
                (Action::Filter, "Filter", "F"),
                (
                    Action::Bookmark,
                    if e.bookmark { "Unmark" } else { "Bookmark" },
                    "B",
                ),
                (Action::Fold, if e.folded { "Unfold" } else { "Fold" }, "L"),
            ] {
                tools = tools.child(button(action, label, key));
            }
            let cmd = block.command.replace('\n', "  ↵  ");
            let mut header = div()
                .absolute()
                .top(px(head))
                .left_0()
                .right_0()
                .h(px(HEADER))
                .bg(rgb(bg))
                .px(px(24.))
                .flex()
                .items_center()
                .gap(px(12.))
                .when(e.bookmark, |d| {
                    d.child(div().text_color(rgb(t.colors.cursor)).child("★"))
                })
                .when(self.current == Some(index), |d| {
                    d.child(div().text_color(rgb(t.colors.cursor)).child("›"))
                })
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .font_family("Lilex")
                        .font_weight(FontWeight::SEMIBOLD)
                        .font_features(FontFeatures::disable_ligatures())
                        .text_color(rgb(t.colors.foreground))
                        .child(cmd),
                )
                .when(!e.query.is_empty(), |d| {
                    d.child(
                        div()
                            .text_color(rgb(t.colors.cursor))
                            .child(format!("{} matches", e.len())),
                    )
                })
                .when(e.folded, |d| {
                    d.child(
                        div()
                            .text_color(rgb(t.muted))
                            .child(format!("{} lines", e.len())),
                    )
                })
                .child(
                    div()
                        .text_size(px(t.small))
                        .text_color(rgb(if failed { t.hard } else { t.faint }))
                        .child(e.timing()),
                );
            header = header.child(
                tools
                    .absolute()
                    .right(px(if compact {
                        20.
                    } else if failed {
                        235.
                    } else {
                        110.
                    }))
                    .top(px(7.))
                    .opacity(0.)
                    .when(compact, |d| d.left(px(16.)).justify_end())
                    .group_hover(group.clone(), |d| d.opacity(1.)),
            );
            let start = ((-y - HEADER) / t.line).floor().max(0.) as usize;
            let end = (((h - y - HEADER) / t.line).ceil().max(0.) as usize).min(e.visible());
            let rows = (start..end).map(|i| e.row(i)).collect::<Vec<_>>();
            let selection = self
                .selection
                .filter(|(n, _, _)| *n == index)
                .map(|(_, a, b)| ordered(a, b));
            let mut card = div()
                .group(group)
                .absolute()
                .top(px(y))
                .h(px(height))
                .w_full()
                .overflow_hidden()
                .bg(rgb(bg))
                .id(("block", index))
                .role(Role::Group)
                .aria_label(format!("{} · {}", block.command, e.timing()))
                .when(reader.connected, |d| {
                    // Only expose the viewport, respecting folds and active filters.
                    let visible = rows
                        .iter()
                        .map(|&row| block.output.line(row))
                        .collect::<Vec<_>>();
                    let output = visible.join("\n");
                    let selected = self.current == Some(index);
                    if reader.speak && selected {
                        reader.block = Some(format!("{}. {}. {output}", block.command, e.timing()));
                    }
                    d.aria_selected(selected).aria_description(output)
                })
                .child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, w, cx| {
                            for (j, &row) in rows.iter().enumerate() {
                                let pos = bounds.origin
                                    + point(px(24.), px(HEADER) + l.line * (start + j) as f32);
                                paint::paint_line(&block.output.rows[row], pos, l, t, true, w, cx);
                                if let Some((a, b)) = selection
                                    && row >= a.row
                                    && row <= b.row
                                {
                                    let left = if row == a.row { a.col } else { 0 };
                                    let right = if row == b.row {
                                        b.col + 1
                                    } else {
                                        l.size.cols as usize
                                    };
                                    w.paint_quad(gpui::fill(
                                        gpui::Bounds::new(
                                            pos + point(l.cell * left as f32, px(0.)),
                                            gpui::size(
                                                l.cell * right.saturating_sub(left) as f32,
                                                l.line,
                                            ),
                                        ),
                                        rgb(t.colors.cursor).opacity(0.25),
                                    ));
                                }
                            }
                        },
                    )
                    .size_full(),
                );
            if e.extra() {
                let act = act.clone();
                card = card.child(
                    div()
                        .id(("more", index))
                        .absolute()
                        .bottom(px(if e.offer.is_some() { 39. } else { 9. }))
                        .left(px(24.))
                        .cursor_pointer()
                        .role(Role::Button)
                        .text_color(rgb(t.colors.cursor))
                        .child(if e.expanded {
                            "Show fewer  Alt M".into()
                        } else {
                            format!("Show {} more  Alt M", e.len() - FOLD_AFTER)
                        })
                        .on_click(move |_, w, cx| act(index, Action::More, w, cx)),
                );
            }
            card = card
                .child(header.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()));
            if let Some(label) = e.offer.clone() {
                let act = act.clone();
                card = card.child(
                    div()
                        .absolute()
                        .bottom(px(6.))
                        .left(px(24.))
                        .right(px(24.))
                        .id(("offer", index))
                        .role(Role::Button)
                        .aria_label(format!("{label} Alt A"))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .h(px(26.))
                        .text_color(rgb(t.colors.cursor))
                        .child(div().truncate().child(label))
                        .child(
                            div()
                                .text_size(px(t.small))
                                .font_family("Lilex")
                                .text_color(rgb(t.muted))
                                .child("Alt A"),
                        )
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(move |_, w, cx| act(index, Action::Offer, w, cx)),
                );
            }
            if failed {
                card = card.child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .h_full()
                        .w(px(t.failed_bar))
                        .bg(rgb(t.hard)),
                );
            }
            body = body.child(card);
            y += height;
        }
        body
    }
}

fn ordered(a: Position, b: Position) -> (Position, Position) {
    if (a.row, a.col) <= (b.row, b.col) {
        (a, b)
    } else {
        (b, a)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use burl_term::{Frame, Palette, Size};
    fn sample(n: usize) -> Arc<Block> {
        let raw = (0..n)
            .map(|i| format!("line {i}"))
            .collect::<Vec<_>>()
            .join("\r\n");
        Arc::new(Block {
            command: "sample".into(),
            folder: String::new(),
            exit: Some(1),
            elapsed: std::time::Duration::from_millis(900),
            output: Frame::transcript(
                Size {
                    rows: n as u16,
                    cols: 20,
                    cell_width: 8,
                    cell_height: 21,
                },
                Palette::default(),
                raw.as_bytes(),
            ),
        })
    }
    #[test]
    fn fold_filter_and_bookmark_navigation() {
        let mut t = Timeline::default();
        t.push(sample(260));
        assert_eq!(t.entries[0].visible(), 200);
        t.toggle(0, Action::More, 21., 380.);
        assert_eq!(t.entries[0].visible(), 260);
        t.toggle(0, Action::Fold, 21., 380.);
        assert_eq!(t.entries[0].visible(), 0);
        t.entries[0].filter("LINE 25");
        assert_eq!(t.entries[0].visible(), 11);
        assert_eq!(t.entries[0].row(1), 250);
        t.toggle(0, Action::Bookmark, 21., 380.);
        t.push(sample(12));
        t.step(true, true, 21., 380.);
        assert_eq!(t.current, Some(0));
        assert_eq!(t.top(21., 380.), 0.);
        t.step(false, false, 21., 380.);
        assert_eq!(t.current, Some(1));
        assert_eq!(
            t.entries[1].timing(),
            "Stopped with exit code 1 after 0.9 s"
        );
    }
    #[test]
    fn backwards_selection_copies_visible_rows_only() {
        let mut t = Timeline::default();
        t.push(sample(20));
        t.entries[0].filter("line 1");
        t.selection = Some((0, Position { row: 10, col: 5 }, Position { row: 1, col: 3 }));
        assert_eq!(t.selected().as_deref(), Some("e 1\nline 1"));
        assert_eq!(t.excerpt(0).prepare().unwrap().text(), "e 1\nline 1");
        t.selection = Some((
            0,
            Position { row: 1, col: 17 },
            Position { row: 1, col: 18 },
        ));
        assert!(t.excerpt(0).prepare().is_err());
    }
}
