//! Opt-in comparison only. The Windows installer and normal Cargo builds
//! never load this module. See handover/vt-trial.md for the boundaries.
use super::{CursorShape, Engine, Frame, Modes, Palette, Position, Size, Span, Style, Update};
use std::{
    ffi::c_void,
    ptr,
    sync::{Arc, mpsc::Sender},
};

#[cfg(test)]
mod tests;

// Relink after changes to the external adapter compiled by run.ps1.
const _: &[u8] = include_bytes!("bridge.c");

// Fixed buffers for the controlled corpus. The SDK rejects oversized results.
// All borrowed references to the grid stay inside a single bridge.c call.
#[repr(C)]
struct Cell {
    width: u32,
    wrap: u32,
    fg: u32,
    bg: u32,
    underline: u32,
    bold: u32,
    strike: u32,
    hidden: u32,
    count: usize,
    len: usize,
    chars: [u32; 32],
    uri: [u8; 512],
}
type Terminal = *mut c_void;
type Reply = unsafe extern "C" fn(Terminal, *const c_void, *const u8, usize);

unsafe extern "C" fn reply(_: Terminal, tx: *const c_void, bytes: *const u8, len: usize) {
    if len == 0 {
        return;
    }
    // SAFETY: the SDK calls this synchronously. Ghost owns the sender until
    // after terminal_free. Copy the reply before returning to the SDK.
    let tx = unsafe { &*tx.cast::<Sender<Vec<u8>>>() };
    let data = unsafe { std::slice::from_raw_parts(bytes, len) };
    let _ = tx.send(data.to_vec());
}

#[link(name = "burl_vt", kind = "static")]
#[link(name = "ghostty-vt")]
unsafe extern "C" {
    fn ghostty_terminal_new(
        allocator: *const c_void,
        t: *mut Terminal,
        cols: u16,
        rows: u16,
    ) -> i32;
    fn ghostty_terminal_free(t: Terminal);
    fn ghostty_terminal_vt_write(t: Terminal, bytes: *const u8, len: usize);
    fn ghostty_terminal_resize(t: Terminal, cols: u16, rows: u16, width: u32, height: u32) -> i32;
    fn vt_setup(t: Terminal, tx: *const c_void, reply: Reply) -> i32;
    fn vt_scroll(t: Terminal, delta: i32, bottom: i32) -> i32;
    fn vt_state(t: Terminal, out: *mut [u32; 14]) -> i32;
    fn vt_cell_size() -> usize;
    fn vt_cell(t: Terminal, x: u16, y: u32, cell: *mut Cell) -> i32;
}

pub(super) struct Ghost {
    t: Terminal,
    replies: Arc<Sender<Vec<u8>>>,
    size: Size,
    palette: Palette,
    selection: Option<(Position, Position)>,
}

// SAFETY: one owner per handle, a thread-safe channel and the default allocator.
// Session serializes the reader and snapshot threads through its Screen mutex.
unsafe impl Send for Ghost {}

impl Drop for Ghost {
    fn drop(&mut self) {
        // SAFETY: only new constructs this owner and it cannot be cloned.
        unsafe { ghostty_terminal_free(self.t) };
    }
}

impl Ghost {
    pub(super) fn new(size: Size, palette: Palette, tx: Sender<Vec<u8>>) -> Self {
        let mut t = ptr::null_mut();
        // SAFETY: use the SDK's own allocator and a writable handle slot.
        unsafe {
            assert_eq!(vt_cell_size(), size_of::<Cell>());
            assert_eq!(
                ghostty_terminal_new(ptr::null(), &mut t, size.cols, size.rows),
                0
            );
        }
        assert!(!t.is_null());
        let grid = Self {
            t,
            replies: Arc::new(tx),
            size,
            palette,
            selection: None,
        };
        // SAFETY: grid owns this live terminal.
        assert_eq!(
            unsafe { vt_setup(t, Arc::as_ptr(&grid.replies).cast(), reply) },
            0
        );
        grid
    }

    fn resolve(&self, color: u32) -> (u32, Option<u16>) {
        if color < 1 << 24 {
            return (color, None);
        }
        let index = (color - (1 << 24)) as u16;
        (
            self.palette.get(index.into()),
            (!(16..256).contains(&index)).then_some(index),
        )
    }

    fn snapshot(&self, all: bool) -> Frame {
        let mut data = [0; 14];
        // SAFETY: matching fixed-length array. No concurrent mutation.
        assert_eq!(unsafe { vt_state(self.t, &mut data) }, 0);
        let flag = |i: usize| data[i] != 0;
        let history = data[3] as usize;
        let offset = data[4] as usize;
        let cy = data[1] as usize + offset;
        let mut f = Frame {
            history,
            offset,
            modes: Modes {
                alternate: flag(5),
                app_cursor: flag(6),
                paste: flag(7),
                focus: flag(8),
                mouse: flag(9) || flag(10) || flag(11),
                drag: flag(10),
                motion: flag(11),
                sgr: flag(12),
                utf8: flag(13),
            },
            cursor: (flag(2) && cy < self.size.rows as usize).then_some((
                Position {
                    col: data[0] as usize,
                    row: cy,
                },
                CursorShape::Beam,
            )),
            ..Default::default()
        };
        let start = if all { 0 } else { history - offset };
        let count = self.size.rows as usize + if all { history } else { 0 };
        // SAFETY: only unsigned integer fields and arrays. Reuse the buffer,
        // reading only the grapheme and URI lengths returned for this cell.
        let mut cell: Cell = unsafe { std::mem::zeroed() };
        for y in 0..count {
            let mut row: Vec<Span> = vec![];
            for x in 0..self.size.cols {
                // SAFETY: vt_cell writes at most sizeof(Cell) and retains no pointer.
                assert_eq!(
                    unsafe { vt_cell(self.t, x, (start + y) as u32, &mut cell) },
                    0
                );
                if x == 0 {
                    f.wraps.push(cell.wrap != 0);
                }
                if cell.width == 0 {
                    continue;
                }
                let col = x as usize;
                let width = cell.width as usize;
                let (fg, fi) = self.resolve(cell.fg);
                let (bg, bi) = self.resolve(cell.bg);
                let linked = cell.len > 0;
                let underline = (cell.underline != 0 || linked).then_some(fg);
                let style = Style {
                    fg,
                    bg,
                    bold: cell.bold != 0,
                    strike: cell.strike != 0,
                    underline,
                    selected: false,
                    palette: Some([fi, bi, underline.and(fi)]),
                };
                let chars = if cell.hidden != 0 || cell.count == 0 || cell.chars[0] == 0 {
                    &[32u32][..]
                } else {
                    &cell.chars[..cell.count]
                };
                if chars.len() == 1
                    && chars[0] < 128
                    && !linked
                    && width == 1
                    && let Some(last) = row.last_mut()
                    && last.style == style
                    && last.link.is_none()
                    && last.col + last.width == col
                    && last.text.len() == last.width
                {
                    last.text.push(chars[0] as u8 as char);
                    last.width += 1;
                    continue;
                }
                row.push(Span {
                    col,
                    width,
                    style,
                    text: chars.iter().map(|&c| char::from_u32(c).unwrap()).collect(),
                    link: linked
                        .then(|| String::from_utf8_lossy(&cell.uri[..cell.len]).into_owned()),
                });
            }
            f.rows.push(row);
        }
        f
    }
}

impl Engine for Ghost {
    fn advance(&mut self, bytes: &[u8]) {
        // SAFETY: the slice remains valid throughout this synchronous call.
        unsafe { ghostty_terminal_vt_write(self.t, bytes.as_ptr(), bytes.len()) };
    }
    fn resize(&mut self, s: Size) {
        // SAFETY: exclusive live handle, with dimensions in cells and pixels.
        assert_eq!(
            unsafe {
                ghostty_terminal_resize(
                    self.t,
                    s.cols,
                    s.rows,
                    s.cell_width.into(),
                    s.cell_height.into(),
                )
            },
            0
        );
        self.size = s;
        self.selection = None;
    }
    fn frame(&self) -> Frame {
        self.snapshot(false)
    }
    fn freeze(&mut self) -> Frame {
        self.selection = None;
        let mut f = self.snapshot(true);
        f.trim_for_block(self.palette.background);
        f.cursor = None;
        f.modes = Modes::default();
        f.history = 0;
        f.offset = 0;
        f
    }
    fn update(&mut self, action: Update) {
        match action {
            Update::Scroll(_) | Update::Bottom => {
                let (delta, bottom) = if let Update::Scroll(d) = action {
                    (d, 0)
                } else {
                    (0, 1)
                };
                self.selection = None;
                // SAFETY: scroll has exclusive access to the live handle.
                assert_eq!(unsafe { vt_scroll(self.t, delta, bottom) }, 0);
            }
            Update::Select(p, false, 1) => self.selection = Some((p, p)),
            Update::Drag(p, true) => {
                let (a, b) = self.selection.as_mut().unwrap();
                assert!(
                    p.row == a.row && p.col >= a.col,
                    "trial supports forward, single-row copy"
                );
                *b = p;
            }
            _ => panic!("selection outside the comparison corpus"),
        }
    }
    fn copy(&self) -> Option<String> {
        let (a, b) = self.selection?;
        let f = self.frame();
        let mut text = String::new();
        for span in f.rows.get(a.row)? {
            if let Some(range) = span.selected_bytes(a.col, b.col + 1) {
                text.push_str(&span.text[range]);
            }
        }
        Some(text)
    }
}
