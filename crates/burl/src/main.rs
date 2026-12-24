#![cfg_attr(windows, windows_subsystem = "windows")]

mod composer;
mod editor;
mod paint;
mod timeline;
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
    composer: composer::Composer,
    blocks: timeline::Timeline,
    hooked: bool,
    running: Option<String>,
    direct: bool,
    height: f32,
    submitting: bool,
    revision: u64,
    _shortcuts: gpui::Subscription,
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
        let (session, dirty, notices) = Session::integrated(layout.size, theme.colors);
        let composer = composer::Composer::new(theme, window, cx);
        cx.subscribe_in(&composer.input, window, |this, _, event, w, cx| {
            this.input_event(event, w, cx)
        })
        .detach();
        let weak = cx.weak_entity();
        let shortcuts = cx.intercept_keystrokes(move |e, w, cx| {
            let _ = weak.update(cx, |this, wcx| {
                if this.focus.contains_focused(w, wcx) && this.shortcut(&e.keystroke, w, wcx) {
                    w.prevent_default();
                    wcx.stop_propagation();
                    wcx.notify();
                }
            });
        });
        let work = cx.background_spawn(async { composer::installed() });
        cx.spawn(async move |this, cx| {
            let programs = work.await;
            let _ = this.update(cx, |this, cx| {
                this.composer.programs = programs.into();
                cx.notify();
            });
        })
        .detach();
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
                            Notice::Failed(error) => this.title = error,
                            Notice::Rejected(error) => {
                                this.submitting = false;
                                this.composer.message = Some(error);
                            }
                            Notice::Prompt(folder) => this.prompt(folder, window, cx),
                            Notice::Running(command) => {
                                this.submitting = false;
                                this.blocks.selection = None;
                                this.composer.history.remember(&command);
                                if this.composer.input.read(cx).value().as_ref() == command.as_str()
                                {
                                    this.composer.set(String::new(), window, cx);
                                }
                                this.direct = this.composer.input.read(cx).value().is_empty();
                                if this.direct {
                                    window.focus(&this.focus, cx);
                                }
                                this.running = Some(command);
                            }
                            Notice::Finished(block) => this.blocks.push(block),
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
            composer,
            hooked: false,
            submitting: false,
            blocks: timeline::Timeline::default(),
            running: None,
            direct: true,
            height: 0.,
            revision: 0,
            _shortcuts: shortcuts,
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
        if !self.direct && !self.frame.modes.alternate {
            return;
        }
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
        self.direct = true;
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

impl Shell {
    fn past_down(&mut self, e: &MouseDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        self.composer.focus(w, cx);
        self.blocks.selection = None;
        self.selecting = false;
        if let Some((i, mut p)) = self.blocks.hit(
            e.position.x.into(),
            f32::from(e.position.y) - self.theme.bar,
            self.layout,
            self.height,
        ) {
            let output = &self.blocks.entries[i].block.output;
            if (e.modifiers.control || e.modifiers.platform)
                && let Some(url) = output.link(p)
            {
                cx.open_url(&url);
                return;
            }
            self.blocks.current = Some(i);
            self.selecting = true;
            if e.click_count == 2 {
                self.blocks.selection = self.blocks.entries[i].word(p).map(|(a, b)| (i, a, b));
            } else if e.click_count >= 3 {
                let mut right = p;
                p.col = 0;
                right.col = output.rows[p.row].last().map_or(0, |s| s.col + s.width - 1);
                self.blocks.selection = Some((i, p, right));
            } else {
                self.blocks.selection = Some((i, p, p));
            }
        }
        cx.notify();
    }
    fn past_drag(&mut self, e: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.selecting
            && e.dragging()
            && let Some((i, a, _)) = self.blocks.selection
            && let Some((j, b)) = self.blocks.hit(
                e.position.x.into(),
                f32::from(e.position.y) - self.theme.bar,
                self.layout,
                self.height,
            )
            && i == j
        {
            self.blocks.selection = Some((i, a, b));
            cx.notify();
        }
    }
}
impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        if let Some(next) = self.session.try_frame() {
            if !next.modes.mouse {
                self.mouse = MouseReporter::default();
            }
            if next.modes.alternate && !self.direct {
                self.direct = true;
                window.focus(&self.focus, cx);
            }
            self.frame = Rc::new(next);
        } else {
            window.request_animation_frame();
        }
        let frame = self.frame.clone();
        let full = frame.modes.alternate;
        let past = self.hooked && self.running.is_none() && !full;
        let show = self.hooked && !full;
        let footer = if show {
            self.composer.height(t, cx)
        } else {
            0.
        };
        let top = if full { 0. } else { t.bar };
        self.height = (f32::from(window.viewport_size().height) - top - footer).max(0.);
        let mut layout = Layout::new(window, t);
        let live_header = if show { 40. } else { 0. };
        layout.top = px(top + live_header + if show { 0. } else { 8. });
        layout.size.rows = ((window.viewport_size().height - layout.top - px(8. + footer))
            / layout.line)
            .floor()
            .max(1.) as u16;
        if self.layout.size != layout.size {
            self.session.resize(layout.size);
        }
        self.layout = layout;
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
            .when(!full, |d| d.child(window::title_bar(t, title)))
            .when(show && !past, |d| {
                d.child(
                    div()
                        .w_full()
                        .flex_none()
                        .h(px(40.))
                        .px(px(24.))
                        .flex()
                        .items_center()
                        .font_family("Lilex")
                        .font_features(gpui::FontFeatures::disable_ligatures())
                        .text_size(px(t.font))
                        .text_color(rgb(t.colors.foreground))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(
                            div()
                                .truncate()
                                .child(self.running.clone().unwrap_or_default()),
                        ),
                )
            })
            .when(!past, |d| d.child(grid))
            .when(past, |d| {
                let weak = cx.weak_entity();
                let handler: timeline::Handler = Rc::new(move |i, a, w, cx| {
                    let _ = weak.update(cx, |this, cx| this.block_action(i, a, w, cx));
                });
                d.child(
                    div()
                        .w_full()
                        .flex_1()
                        .min_h_0()
                        .overflow_hidden()
                        .on_scroll(cx.listener(|this, e: &ScrollEvent, _, cx| {
                            let dy = match e.delta {
                                ScrollDelta::Lines(p) => p.y * this.theme.line,
                                ScrollDelta::Pixels(p) => p.y.into(),
                            };
                            this.blocks.scroll(dy, this.theme.line, this.height);
                            cx.notify();
                        }))
                        .on_mouse_down(MouseButton::Left, cx.listener(Self::past_down))
                        .on_mouse_move(cx.listener(Self::past_drag))
                        .on_mouse_up(
                            MouseButton::Left,
                            cx.listener(|this, _, _, _| this.selecting = false),
                        )
                        .child(self.blocks.view(
                            t,
                            layout,
                            self.height,
                            window.viewport_size().width.into(),
                            handler,
                        )),
                )
            })
            .when(show, |d| {
                d.child(self.composer.view(
                    t,
                    &self.title,
                    self.running.as_deref().filter(|_| self.direct),
                    window,
                    cx,
                ))
            })
    }
}

fn main() {
    let theme = Theme::load();
    let (positions, save) = window::persistence();
    application().with_assets(Icons).run(move |cx: &mut App| {
        gpui_base::init(cx);
        let fonts = [
            include_bytes!("../../../assets/fonts/Lilex.ttf").as_slice(),
            include_bytes!("../../../assets/fonts/SUSE.ttf"),
        ];
        cx.text_system()
            .add_fonts(fonts.map(Cow::Borrowed).to_vec())
            .expect("load fonts");
        let options = WindowOptions {
            window_bounds: Some(positions.restore(cx, theme)),
            window_min_size: Some(size(px(480.), px(320.))),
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
