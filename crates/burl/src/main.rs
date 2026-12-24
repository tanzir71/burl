#![cfg_attr(windows, windows_subsystem = "windows")]

mod paint;
mod window;
use burl_term::{
    Frame, Key, Modifiers as TerminalModifiers, Mouse, MouseReporter, Notice, Position, Session,
    Update,
};
use gpui::{
    App, ClipboardItem, Context, FocusHandle, KeyDownEvent, Modifiers, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ScrollDelta, ScrollEvent, TitlebarOptions, Window, WindowOptions,
    canvas, div, prelude::*, px, rgb, size,
};
use gpui_platform::application;
use paint::Layout;
use std::{borrow::Cow, rc::Rc, sync::mpsc::Sender};
use window::{Icons, Placement, Theme};

struct Shell {
    focus: FocusHandle,
    session: Session,
    theme: Theme,
    title: String,
    layout: Layout,
    frame: Rc<Frame>,
    selecting: bool,
    mouse: MouseReporter,
    scroll: f32,
    pending_paste: Option<String>,
}

impl Shell {
    fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        theme: Theme,
        save: Sender<Placement>,
    ) -> Self {
        let layout = Layout::new(window, theme);
        let (session, dirty, notices) = Session::launch(layout.size, theme.colors);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        cx.observe_window_bounds(window, move |_, window, cx| {
            if let Some(state) = Placement::capture(window, cx) {
                let _ = save.send(state);
            }
        })
        .detach();
        cx.observe_window_activation(window, |this, window, _| {
            if this.frame.modes.focus {
                this.session.write(if window.is_window_active() {
                    b"\x1b[I".to_vec()
                } else {
                    b"\x1b[O".to_vec()
                });
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            while dirty.recv().await.is_ok() {
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(notice) = notices.recv().await {
                if this
                    .update_in(cx, |this, window, cx| {
                        match notice {
                            Notice::Started(name) => {
                                this.title = name.trim_end_matches(".exe").to_string()
                            }
                            Notice::Failed(error) | Notice::Rejected(error) => this.title = error,
                            Notice::Prompt(_) | Notice::Running(_) | Notice::Finished(_) => {}
                            Notice::Clipboard(text) => {
                                cx.write_to_clipboard(ClipboardItem::new_string(text))
                            }
                            Notice::Closed => window.remove_window(),
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        Self {
            focus,
            session,
            theme,
            layout,
            frame: Rc::default(),
            title: String::new(),
            selecting: false,
            mouse: MouseReporter::default(),
            scroll: 0.,
            pending_paste: None,
        }
    }

    fn type_bytes(&self, bytes: Vec<u8>) {
        if !bytes.is_empty() {
            self.session.update(Update::Bottom);
            self.session.write(bytes);
        }
    }
    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let k = &event.keystroke;
        let m = k.modifiers;
        let command = m.control || cfg!(target_os = "macos") && m.platform;
        if let Some(text) = self.pending_paste.take() {
            if command && k.key == "enter" {
                self.type_bytes(self.frame.modes.paste_bytes(&text));
            } else if k.key != "escape" && !(command && k.key == "c") {
                self.pending_paste = Some(text);
            }
            cx.notify();
            cx.stop_propagation();
            return;
        }
        match k.key.as_str() {
            "c" if command && !m.alt => self.session.copy(!m.shift && !m.platform),
            "v" if command && !m.alt => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    // Without bracketed paste, line endings are real Enter presses.
                    if !self.frame.modes.paste && text.contains(['\r', '\n']) {
                        self.pending_paste = Some(text);
                        cx.notify();
                    } else {
                        self.type_bytes(self.frame.modes.paste_bytes(&text));
                    }
                }
            }
            "pageup" | "pagedown" if m.shift => {
                let delta = i32::from(self.layout.size.rows);
                self.session.update(Update::Scroll(if k.key == "pageup" {
                    delta
                } else {
                    -delta
                }));
            }
            _ if m.platform => return,
            _ => self.type_bytes(
                Key {
                    key: &k.key,
                    text: k.key_char.as_deref(),
                    modifiers: mods(m),
                }
                .encode(self.frame.modes),
            ),
        }
        cx.stop_propagation();
    }

    fn down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let (pos, right) = self.layout.hit(e.position);
        let modes = self.frame.modes;
        if e.button == MouseButton::Left
            && (e.modifiers.control || e.modifiers.platform)
            && let Some(link) = self.frame.link(pos)
        {
            cx.open_url(&link);
        } else if modes.mouse && !e.modifiers.shift {
            self.report(pos, e.modifiers, button(e.button), false, false);
        } else if e.button == MouseButton::Left {
            self.selecting = true;
            self.session
                .update(Update::Select(pos, right, e.click_count));
        }
    }
    fn up(&mut self, e: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        if e.button == MouseButton::Left {
            self.selecting = false;
        }
        self.report(
            self.layout.hit(e.position).0,
            e.modifiers,
            button(e.button),
            true,
            false,
        );
    }
    fn motion(&mut self, e: &MouseMoveEvent, _: &mut Window, _: &mut Context<Self>) {
        let (pos, right) = self.layout.hit(e.position);
        if self.selecting && e.dragging() {
            self.session.update(Update::Drag(pos, right));
        } else if self.frame.modes.mouse {
            self.report(
                pos,
                e.modifiers,
                e.pressed_button.map(button).unwrap_or(3),
                false,
                true,
            );
        }
    }
    fn wheel(&mut self, e: &ScrollEvent, _: &mut Window, _: &mut Context<Self>) {
        self.scroll += match e.delta {
            ScrollDelta::Lines(p) => p.y,
            ScrollDelta::Pixels(p) => p.y / self.layout.line,
        };
        let lines = self.scroll.trunc() as i32;
        self.scroll -= lines as f32;
        if lines == 0 {
            return;
        }
        let modes = self.frame.modes;
        if modes.mouse && !e.modifiers.shift {
            for _ in 0..lines.unsigned_abs().min(64) {
                self.report(
                    self.layout.hit(e.position).0,
                    e.modifiers,
                    if lines > 0 { 64 } else { 65 },
                    false,
                    false,
                );
            }
        } else if modes.alternate && !e.modifiers.shift {
            let arrow = Key {
                key: if lines > 0 { "up" } else { "down" },
                text: None,
                modifiers: Default::default(),
            };
            self.session.write(
                arrow
                    .encode(modes)
                    .repeat(lines.unsigned_abs().min(64) as usize),
            );
        } else {
            self.session.update(Update::Scroll(lines));
        }
    }
    fn report(
        &mut self,
        position: Position,
        m: Modifiers,
        button: u8,
        release: bool,
        motion: bool,
    ) {
        let bytes = self.mouse.report(
            Mouse {
                button,
                position,
                modifiers: mods(m),
                release,
                motion,
            },
            self.frame.modes,
        );
        self.session.write(bytes);
    }
}

fn mods(m: Modifiers) -> TerminalModifiers {
    TerminalModifiers {
        ctrl: m.control,
        alt: m.alt,
        shift: m.shift,
    }
}
fn button(b: MouseButton) -> u8 {
    match b {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
        _ => 3,
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let layout = Layout::new(window, t);
        if self.layout.size != layout.size {
            self.session.resize(layout.size);
        }
        self.layout = layout;
        if let Some(next) = self.session.try_frame() {
            if !next.modes.mouse {
                self.mouse = MouseReporter::default();
            }
            self.frame = Rc::new(next);
        } else {
            window.request_animation_frame();
        }
        let frame = self.frame.clone();
        let mut grid = div()
            .w_full()
            .flex_1()
            .overflow_hidden()
            .cursor_text()
            .on_mouse_move(cx.listener(Self::motion))
            .on_scroll(cx.listener(Self::wheel))
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, _, window, cx| paint::paint(&frame, layout, t, window, cx),
                )
                .size_full(),
            );
        for button in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
            grid = grid
                .on_mouse_down(button, cx.listener(Self::down))
                .on_mouse_up(button, cx.listener(Self::up))
                .on_mouse_up_out(button, cx.listener(Self::up));
        }
        let title = if self.pending_paste.is_some() {
            "Paste may run commands. Ctrl Enter to paste, Esc to cancel".into()
        } else {
            self.title.clone()
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(t.colors.background))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .child(window::title_bar(t, title))
            .child(grid)
    }
}

fn main() {
    let theme = Theme::load();
    let (positions, save) = window::persistence();
    application().with_assets(Icons).run(move |cx: &mut App| {
        let fonts = [
            include_bytes!("../../../assets/fonts/Lilex.ttf").as_slice(),
            include_bytes!("../../../assets/fonts/SUSE.ttf"),
        ];
        cx.text_system()
            .add_fonts(fonts.map(Cow::Borrowed).to_vec())
            .expect("load fonts");
        let options = WindowOptions {
            window_bounds: Some(positions.restore(cx, theme)),
            window_min_size: Some(size(px(320.), px(180.))),
            titlebar: Some(TitlebarOptions {
                title: Some("Burl".into()),
                appears_transparent: cfg!(windows),
                traffic_light_position: None,
            }),
            ..Default::default()
        };
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        cx.open_window(options, move |window, cx| {
            cx.new(|cx| Shell::new(window, cx, theme, save))
        })
        .detach();
        cx.activate(true);
    });
}
