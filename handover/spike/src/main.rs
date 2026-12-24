//! Spike: one shell in one GPUI window, drawn from alacritty_terminal's grid.
//! It proves the stack and the current API. It is a starting point, not the app.

mod marks;

use std::io::{Read, Write};
use std::sync::Arc;

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point as GridPoint};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Config, Term};
use alacritty_terminal::vte::ansi::{Color, NamedColor, Processor, Rgb};
use gpui::{
    App, Bounds, Context, FocusHandle, Font, FontFeatures, FontWeight, Hsla, KeyDownEvent, Pixels, SharedString,
    TextAlign, TextRun, Window, WindowBounds, WindowOptions, canvas, div, fill, font, point,
    prelude::*, px, rgb, size,
};
use gpui_platform::application;
use parking_lot::Mutex;
use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};

const FONT_SIZE: f32 = 13.0;
const LINE_HEIGHT: f32 = 21.0;
const PAD: f32 = 24.0;

/// The terminal answers some queries itself (cursor position, colours). Those bytes go back
/// to the shell, so the listener needs the writer.
#[derive(Clone)]
struct Listener(Arc<Mutex<Box<dyn Write + Send>>>);

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        match event {
            Event::PtyWrite(text) => {
                let _ = self.0.lock().write_all(text.as_bytes());
            }
            Event::TextAreaSizeRequest(reply) => {
                let text = reply(WindowSize { num_lines: 24, num_cols: 80, cell_width: 8, cell_height: 21 });
                let _ = self.0.lock().write_all(text.as_bytes());
            }
            _ => {}
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct GridSize {
    cols: usize,
    rows: usize,
}

impl Dimensions for GridSize {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

struct Shell {
    term: Arc<Mutex<Term<Listener>>>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    master: Arc<Mutex<Box<dyn MasterPty + Send>>>,
    size: Arc<Mutex<GridSize>>,
    focus: FocusHandle,
}

impl Shell {
    fn new(cx: &mut Context<Self>) -> anyhow::Result<Self> {
        let start = GridSize { cols: 100, rows: 30 };
        let pty = native_pty_system().openpty(PtySize { rows: 30, cols: 100, pixel_width: 0, pixel_height: 0 })?;
        let program = if cfg!(windows) { "pwsh.exe" } else { "bash" };
        let mut command = CommandBuilder::new(program);
        // The marks that split output into blocks. The app takes the nonce from the system's random source.
        let scripts = concat!(env!("CARGO_MANIFEST_DIR"), "/../../shell");
        let nonce = format!("{:x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos());
        if cfg!(windows) {
            command.args(["-NoLogo", "-NoExit", "-Command", &format!(". '{scripts}/burl.ps1'")]);
        } else {
            command.args(["--rcfile", &format!("{scripts}/burl.bash"), "-i"]);
        }
        command.env("BURL_NONCE", &nonce);
        command.env("BURL_KEEP_PROMPT", "1"); // the spike has no input box of its own
        command.env("TERM", "xterm-256color");
        command.env("TERM_PROGRAM", "burl");
        let _child = pty.slave.spawn_command(command)?;
        drop(pty.slave);

        let mut reader = pty.master.try_clone_reader()?;
        let writer = Arc::new(Mutex::new(pty.master.take_writer()?));
        let term = Arc::new(Mutex::new(Term::new(Config::default(), &start, Listener(writer.clone()))));

        // A plain thread reads the shell. Capacity 1 joins a burst of output into one redraw.
        let (wake, awake) = async_channel::bounded::<()>(1);
        let feed = term.clone();
        std::thread::spawn(move || {
            let mut parser: Processor = Processor::new();
            let mut scanner = marks::Scanner::sealed(nonce);
            let mut buffer = [0u8; 65536];
            while let Ok(count) = reader.read(&mut buffer) {
                if count == 0 {
                    break;
                }
                for (_, mark) in scanner.push(&buffer[..count]) {
                    eprintln!("shell mark {mark:?}");
                }
                parser.advance(&mut *feed.lock(), &buffer[..count]);
                let _ = wake.try_send(());
            }
        });
        cx.spawn(async move |this, cx| {
            while awake.recv().await.is_ok() {
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
        .detach();

        Ok(Self {
            term,
            writer,
            master: Arc::new(Mutex::new(pty.master)),
            size: Arc::new(Mutex::new(start)),
            focus: cx.focus_handle(),
        })
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, _: &mut Context<Self>) {
        let stroke = &event.keystroke;
        let bytes: Vec<u8> = match stroke.key.as_str() {
            "enter" => b"\r".to_vec(),
            "backspace" => vec![0x7f],
            "tab" => b"\t".to_vec(),
            "escape" => vec![0x1b],
            "up" => b"\x1b[A".to_vec(),
            "down" => b"\x1b[B".to_vec(),
            "right" => b"\x1b[C".to_vec(),
            "left" => b"\x1b[D".to_vec(),
            key if stroke.modifiers.control && key.len() == 1 => vec![key.as_bytes()[0] & 0x1f],
            _ => stroke.key_char.clone().unwrap_or_default().into_bytes(),
        };
        let _ = self.writer.lock().write_all(&bytes);
    }
}

fn hsla(hex: u32) -> Hsla {
    rgb(hex).into()
}

fn colour(color: Color, default: u32) -> Hsla {
    let hex = match color {
        Color::Spec(Rgb { r, g, b }) => (r as u32) << 16 | (g as u32) << 8 | b as u32,
        Color::Named(name) => match name {
            NamedColor::Red | NamedColor::BrightRed => 0xF2978A,
            NamedColor::Green | NamedColor::BrightGreen => 0x8ED1BE,
            NamedColor::Yellow | NamedColor::BrightYellow => 0xE3BE7C,
            NamedColor::Blue | NamedColor::BrightBlue => 0x94B8E8,
            NamedColor::Black | NamedColor::BrightBlack => 0x8A9A96,
            NamedColor::White | NamedColor::BrightWhite => 0xE3E9E6,
            _ => default,
        },
        Color::Indexed(_) => default,
    };
    hsla(hex)
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.focus.is_focused(window) {
            window.focus(&self.focus, cx);
        }
        let (term, master, grid_size) = (self.term.clone(), self.master.clone(), self.size.clone());
        div()
            .size_full()
            .bg(rgb(0x1B2224))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .child(
                canvas(
                    // Prepaint: measure one cell, then resize the grid and the PTY if needed.
                    move |bounds: Bounds<Pixels>, window: &mut Window, _: &mut App| {
                        let run = plain_run(1, hsla(0xE3E9E6), false);
                        let cell = window.text_system().shape_line("M".into(), px(FONT_SIZE), &[run], None).width();
                        let next = GridSize {
                            cols: ((bounds.size.width - px(PAD * 2.0)) / cell).floor().max(2.0) as usize,
                            rows: ((bounds.size.height - px(PAD)) / px(LINE_HEIGHT)).floor().max(1.0) as usize,
                        };
                        let mut now = grid_size.lock();
                        if *now != next {
                            *now = next;
                            term.lock().resize(next);
                            let _ = master.lock().resize(PtySize {
                                rows: next.rows as u16,
                                cols: next.cols as u16,
                                pixel_width: 0,
                                pixel_height: 0,
                            });
                        }
                        (term, cell)
                    },
                    |bounds, (term, cell), window, cx| paint(bounds, &term.lock(), cell, window, cx),
                )
                .size_full(),
            )
    }
}

fn plain_run(len: usize, color: Hsla, bold: bool) -> TextRun {
    let face = Font {
        weight: if bold { FontWeight::SEMIBOLD } else { FontWeight::NORMAL },
        features: FontFeatures::disable_ligatures(), // joined glyphs would break the grid
        ..font("Lilex")
    };
    TextRun { len, font: face, color, background_color: None, underline: None, strikethrough: None }
}

/// One shaped line per grid row, with a run for each change of style. Wide characters and
/// the full 256-colour table are left to the real renderer.
fn paint(bounds: Bounds<Pixels>, term: &Term<Listener>, cell: Pixels, window: &mut Window, cx: &mut App) {
    let grid = term.grid();
    let origin = bounds.origin + point(px(PAD), px(PAD / 2.0));
    for row in 0..grid.screen_lines() {
        let mut text = String::new();
        let mut runs: Vec<TextRun> = Vec::new();
        for column in 0..grid.columns() {
            let cell = &grid[GridPoint::new(Line(row as i32), Column(column))];
            let symbol = if cell.c == '\0' { ' ' } else { cell.c };
            let color = colour(cell.fg, 0xE3E9E6);
            let run = plain_run(symbol.len_utf8(), color, cell.flags.contains(Flags::BOLD));
            text.push(symbol);
            match runs.last_mut() {
                Some(last) if last.color == run.color && last.font == run.font => last.len += run.len,
                _ => runs.push(run),
            }
        }
        if text.trim().is_empty() {
            continue;
        }
        let line = window.text_system().shape_line(SharedString::from(text), px(FONT_SIZE), &runs, Some(cell));
        let at = origin + point(px(0.0), px(LINE_HEIGHT * row as f32));
        let _ = line.paint(at, px(LINE_HEIGHT), TextAlign::Left, None, window, cx);
    }
    let cursor = grid.cursor.point;
    let at = origin + point(cell * cursor.column.0 as f32, px(LINE_HEIGHT * cursor.line.0 as f32 + 2.0));
    window.paint_quad(fill(Bounds::new(at, size(px(2.0), px(17.0))), hsla(0x8ED1BE)));
}

fn main() {
    application().run(|cx: &mut App| {
        let lilex = std::borrow::Cow::Borrowed(include_bytes!("../../../assets/fonts/Lilex.ttf").as_slice());
        cx.text_system().add_fonts(vec![lilex]).expect("load Lilex");
        let bounds = Bounds::centered(None, size(px(1032.0), px(700.0)), cx);
        let options = WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() };
        cx.open_window(options, |_, cx| cx.new(|cx| Shell::new(cx).expect("start a shell"))).detach();
        cx.activate(true);
    });
}
