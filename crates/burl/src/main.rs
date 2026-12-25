#![cfg_attr(windows, windows_subsystem = "windows")]

mod cli;
mod composer;
mod editor;
mod paint;
mod reader;
mod run_sheet;
mod settings;
mod timeline;
mod window;
mod workspace;

use burl_harness::{
    history::Store,
    threads::{Area, Pane},
};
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
use reader::Reader;
use std::{borrow::Cow, rc::Rc};
use std::{cell::Cell, sync::Arc};
use window::{Icons, Theme};

enum PaneEvent {
    Snippet(burl_harness::snippet::Excerpt),
    Models(String),
    Habit(&'static str, burl_core::taste::Habit),
    Typing,
    View,
    State,
    Closed,
    Focus,
    More,
    Launch(String, std::path::PathBuf, Option<String>),
    Block(Arc<burl_term::Block>),
}
impl gpui::EventEmitter<PaneEvent> for Shell {}

type PaneSession = (
    Session,
    async_channel::Receiver<()>,
    async_channel::Receiver<Notice>,
);

struct Shell {
    focus: FocusHandle,
    composer: composer::Composer,
    blocks: timeline::Timeline,
    hooked: bool,
    running: Option<String>,
    task: Option<run_sheet::RunView>,
    router: burl_harness::router::Router,
    thread_id: u64,
    local: Option<burl_harness::models::Model>,
    history: Option<Store>,
    turns: Vec<burl_core::model::Turn>,
    library: Option<burl_harness::learning::Library>,
    learning: bool,
    offers: Vec<String>,
    editing_plan: Option<String>,
    cached: Option<u64>,
    slow: usize,
    runtime_path: Option<String>,
    pending_delete: Option<String>,
    direct: bool,
    height: f32,
    submitting: bool,
    revision: u64,
    area: Cell<Area>,
    active: Cell<bool>,
    visible: Cell<bool>,
    before: usize,
    loading: bool,
    starting: bool,
    failure: Option<String>,
    queued: Option<String>,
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
        pane: &Pane,
        programs: Arc<burl_core::Programs>,
        path: Option<String>,
        initial: Option<PaneSession>,
    ) -> Self {
        let layout = Layout::new(window, theme);
        let (session, dirty, notices) = if let Some(initial) = initial {
            initial.0.resize(layout.size);
            initial
        } else {
            Session::in_folder_with_path(
                layout.size,
                theme.colors,
                pane.folder.clone().into(),
                path.clone(),
            )
        };
        let mut composer = composer::Composer::new(theme, window, cx);
        composer.programs = programs;
        composer.folder = pane.folder.clone();
        composer.repo = pane.branch.clone();
        cx.subscribe_in(&composer.input, window, |this, _, event, w, cx| {
            this.input_event(event, w, cx);
            cx.emit(PaneEvent::View);
        })
        .detach();
        let focus = cx.focus_handle();
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(5))
                .await;
            let _ = this.update_in(cx, |this, w, cx| {
                if this.starting {
                    this.starting = false;
                    this.direct = true;
                    if this.active.get() {
                        w.focus(&this.focus, cx);
                    }
                    cx.emit(PaneEvent::View);
                    cx.notify();
                }
            });
        })
        .detach();
        cx.observe_window_activation(window, |this, window, _| {
            if this.active.get() && this.frame.modes.focus {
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
                if this
                    .update(cx, |this, cx| {
                        if this.visible.get() {
                            cx.notify()
                        }
                    })
                    .is_err()
                {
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
                                this.title = name.trim_end_matches(".exe").to_string();
                                cx.emit(PaneEvent::State);
                            }
                            Notice::Failed(error) => {
                                this.failure = Some(error);
                                this.starting = false;
                            }
                            Notice::Rejected(error) => {
                                this.submitting = false;
                                this.composer.message = Some(error);
                            }
                            Notice::Prompt(folder) => {
                                this.starting = false;
                                this.prompt(folder, window, cx);
                                cx.emit(PaneEvent::State);
                            }
                            Notice::Running(command) => {
                                this.submitting = false;
                                this.blocks.selection = None;
                                this.composer.history.remember(&command);
                                if this.composer.input.read(cx).value().as_ref() == command.as_str()
                                {
                                    this.composer.set(String::new(), window, cx);
                                }
                                this.direct = this.composer.input.read(cx).value().is_empty();
                                if this.direct && this.active.get() {
                                    window.focus(&this.focus, cx);
                                }
                                this.running = Some(command);
                                cx.emit(PaneEvent::State);
                            }
                            Notice::Finished(block) => {
                                this.blocks.push(block.clone());
                                this.find_offer(block.clone(), cx);
                                this.running = None;
                                cx.emit(PaneEvent::Block(block));
                            }
                            Notice::Clipboard(text) => {
                                cx.write_to_clipboard(ClipboardItem::new_string(text))
                            }
                            Notice::Closed => cx.emit(PaneEvent::Closed),
                        }
                        cx.emit(PaneEvent::View);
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
            task: None,
            router: Default::default(),
            thread_id: 0,
            local: None,
            history: None,
            turns: vec![],
            library: None,
            learning: false,
            offers: vec![],
            editing_plan: None,
            cached: None,
            slow: 0,
            runtime_path: path,
            pending_delete: None,
            direct: false,
            height: 0.,
            revision: 0,
            area: Cell::default(),
            active: Cell::new(false),
            visible: Cell::new(false),
            before: 0,
            loading: false,
            starting: true,
            failure: None,
            queued: None,
            session,
            theme,
            layout,
            frame: Rc::default(),
            title: if cfg!(windows) { "PowerShell" } else { "Shell" }.into(),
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
        if !self.active.get() || !self.direct && !self.frame.modes.alternate {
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
        cx.emit(PaneEvent::Focus);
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
        cx.emit(PaneEvent::Focus);
        self.direct = false;
        self.composer.focus(w, cx);
        self.blocks.selection = None;
        self.selecting = false;
        if let Some((i, mut p)) = self.blocks.hit(
            f32::from(e.position.x) - self.area.get().x,
            f32::from(e.position.y) - self.area.get().y,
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
                f32::from(e.position.x) - self.area.get().x,
                f32::from(e.position.y) - self.area.get().y,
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
        #[cfg(all(test, feature = "render-check", windows))]
        workspace::speed::DRAWS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut t = self.theme;
        if !self.active.get() && self.visible.get() {
            t.pane_bg = t.sunken;
        }
        if let Some(next) = self.session.try_frame() {
            if !next.modes.mouse {
                self.mouse = MouseReporter::default();
            }
            if self.frame.modes.alternate != next.modes.alternate {
                cx.emit(PaneEvent::View);
            }
            if next.modes.alternate && self.active.get() && !self.direct {
                self.direct = true;
                window.focus(&self.focus, cx);
            }
            self.frame = Rc::new(next);
        } else {
            window.request_animation_frame();
        }
        let frame = self.frame.clone();
        let full = frame.modes.alternate;
        let mut reader = Reader::new(window, self.active.get());
        let past = (self.hooked || self.starting) && self.running.is_none() && !full;
        let show = self.hooked && !full;
        let r = self.area.get();
        let sheet_h = if past {
            self.task.as_ref().map_or(0., |v| v.height(r.h, t))
        } else {
            0.
        };
        self.height = (r.h - sheet_h).max(0.);
        let mut layout = Layout::new(window, t);
        let live_header = if show { 40. } else { 8. };
        layout.left = px(r.x + 24.);
        layout.top = px(r.y + live_header);
        layout.size.cols = ((px(r.w) - px(48.)) / layout.cell).floor().max(2.) as u16;
        layout.size.rows = ((px(r.h - 8. - live_header)) / layout.line).floor().max(1.) as u16;
        if self.layout.size != layout.size {
            self.session.resize(layout.size);
        }
        self.layout = layout;
        let mut grid = div()
            .id("live-terminal")
            .role(gpui::Role::Group)
            .aria_label("Terminal output")
            .when(!past && reader.connected, |d| {
                d.aria_description(frame.text())
            })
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
        div()
            .size_full()
            .overflow_hidden()
            .flex()
            .flex_col()
            .bg(rgb(t.pane_bg))
            .id("terminal-pane")
            .role(gpui::Role::Group)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .when_some(self.failure.clone(), |d, error| {
                d.child(div().px(px(24.)).text_color(rgb(t.hard)).child(error))
            })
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
                            this.more(cx);
                            cx.notify();
                        }))
                        .on_mouse_down(MouseButton::Left, cx.listener(Self::past_down))
                        .on_mouse_move(cx.listener(Self::past_drag))
                        .on_mouse_up(
                            MouseButton::Left,
                            cx.listener(|this, _, _, _| this.selecting = false),
                        )
                        .child(
                            self.blocks
                                .view(t, layout, self.height, r.w, handler, &mut reader),
                        ),
                )
                .when_some(self.task.as_ref(), |d, v| {
                    d.child(v.view(t, sheet_h, r.w, &mut reader, cx))
                })
            })
            .when(reader.connected, |d| {
                d.a11y_synthetic_children(move |tree| reader.announce(tree))
            })
    }
}

fn main() {
    cli::handle();
    let settings = std::thread::spawn(settings::start);
    let theme = Theme::load();
    let (positions, save) = window::persistence();
    let storage = window::storage()
        .ok_or_else(|| anyhow::anyhow!("No local storage directory"))
        .and_then(|path| Store::start(&path.with_file_name("burl.db")));
    let library = storage
        .as_ref()
        .ok()
        .and_then(|(s, _, _)| burl_harness::learning::Library::system(s.clone()).ok());
    let folder = std::env::current_dir()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let startup = workspace::Startup::new(theme, folder, storage);
    let settings = settings
        .join()
        .unwrap_or_else(|_| Err(anyhow::anyhow!("Settings reader stopped")));
    application().with_assets(Icons).run(move |cx: &mut App| {
        gpui_base::init(cx);
        if let Ok((store, _)) = &startup.history {
            let store = store.clone();
            cx.on_app_quit(move |_| {
                let done = store.flush();
                async move {
                    let _ = done.recv().await;
                }
            })
            .detach();
        }
        let fonts = [
            include_bytes!("../../../assets/fonts/Lilex.ttf").as_slice(),
            include_bytes!("../../../assets/fonts/SUSE.ttf"),
        ];
        cx.text_system()
            .add_fonts(fonts.map(Cow::Borrowed).to_vec())
            .expect("load fonts");
        let options = WindowOptions {
            show: !cfg!(test),
            focus: !cfg!(test),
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
            cx.new(|cx| {
                let mut root = workspace::Workspace::new(window, cx, theme, save, startup);
                root.configure(settings, window, cx);
                root.attach_library(library, cx);
                #[cfg(all(test, feature = "render-check", windows))]
                workspace::speed::watch_launch(&root, window, cx);
                root
            })
        })
        .detach();
        #[cfg(not(test))]
        cx.activate(true);
    });
}
