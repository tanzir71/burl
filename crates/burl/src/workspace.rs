use super::*;
use burl_harness::threads::{Axis, Book, Group, Id, Thread, now};
use gpui::{Entity, FontWeight, Keystroke, WindowControlArea, svg};
use gpui_base::input::{Input, InputEvent, InputState};
use std::{collections::BTreeMap, sync::mpsc::Sender, time::Duration};

#[path = "commands.rs"]
mod commands;
#[path = "models.rs"]
mod models;
#[path = "personal.rs"]
mod personal;
#[path = "picker.rs"]
mod picker;
#[path = "preferences.rs"]
mod preferences;
#[path = "sidebar.rs"]
mod sidebar;
#[path = "update_notice.rs"]
mod update_notice;
use commands::{Action, Dialog};

pub struct Workspace {
    theme: Theme,
    models: models::Local,
    personal: personal::Panel,
    library: Option<burl_harness::learning::Library>,
    observer: Option<Sender<Arc<burl_term::Block>>>,
    preferences: settings::Preferences,
    bindings: settings::Bindings,
    update: update_notice::Notice,
    draft: Option<settings::Preferences>,
    writer: Option<settings::Writer>,
    book: Book,
    panes: BTreeMap<Id, Entity<Shell>>,
    programs: Arc<burl_core::Programs>,
    launch_path: Option<String>,
    store: Option<Store>,
    error: Option<String>,
    input: Entity<InputState>,
    dialog: Option<Dialog>,
    snippet: Option<Result<burl_harness::snippet::Snippet, &'static str>>,
    choice: usize,
    search_id: u64,
    hits: Vec<(String, String, Action)>,
    jump: Option<(Id, usize)>,
    last_order: Vec<Id>,
    moving: BTreeMap<Id, (std::time::Instant, f32)>,
    overlay: bool,
    order: Option<Vec<(Id, Group)>>,
    hover: Option<Id>,
    card: Option<(Id, f32)>,
    hover_epoch: u64,
    _keys: gpui::Subscription,
}

// Open the focused PTY while GPUI initializes graphics and fonts. Other panes
// still start on activation. The first window supplies the exact grid size.
pub struct Startup {
    book: Book,
    pub(super) history: anyhow::Result<(Store, async_channel::Receiver<String>)>,
    session: PaneSession,
    programs: async_channel::Receiver<Arc<burl_core::Programs>>,
}

impl Startup {
    pub fn new(
        t: Theme,
        folder: String,
        storage: anyhow::Result<(Store, Book, async_channel::Receiver<String>)>,
    ) -> Self {
        let (mut book, history) = match storage {
            Ok((store, book, errors)) => (book, Ok((store, errors))),
            Err(e) => (Book::default(), Err(e)),
        };
        if book.list.is_empty() {
            book.new_thread(folder);
        }
        book.archive_idle();
        let t = t.zoomed(book.zoom_steps);
        let size = burl_term::Size {
            cols: 80,
            rows: 24,
            cell_width: (t.font * 0.6).round() as u16,
            cell_height: t.line as u16,
        };
        let folder = &book.current().focused().folder;
        let session = Session::in_folder(size, t.colors, folder.into());
        Self {
            book,
            history,
            session,
            programs: composer::index_programs(),
        }
    }
}

impl Workspace {
    pub fn new(
        w: &mut Window,
        cx: &mut Context<Self>,
        t: Theme,
        save: Sender<window::Placement>,
        startup: Startup,
    ) -> Self {
        cx.observe_window_bounds(w, move |_, w, cx| {
            if let Some(state) = window::Placement::capture(w, cx) {
                let _ = save.send(state);
            }
        })
        .detach();
        let Startup {
            book,
            history,
            session,
            programs,
        } = startup;
        let (store, error) = match history {
            Ok((store, errors)) => {
                cx.spawn(async move |this, cx| {
                    while let Ok(error) = errors.recv().await {
                        if this
                            .update(cx, |this, cx| {
                                this.error = Some(error);
                                cx.notify();
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                })
                .detach();
                (Some(store), None)
            }
            Err(e) => (None, Some(format!("History unavailable · {e}"))),
        };
        let input = cx.new(|cx| {
            let mut field = InputState::new(w, cx);
            field.set_editor_style(t.editor());
            field
        });
        cx.subscribe(&input, |this, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                this.choice = 0;
                this.find(cx);
                cx.notify();
            }
        })
        .detach();
        let weak = cx.weak_entity();
        let id = w.window_handle().window_id();
        let keys = cx.intercept_keystrokes(move |e, w, cx| {
            if w.window_handle().window_id() != id {
                return;
            }
            let _ = weak.update(cx, |this, cx| {
                if this.shortcut(&e.keystroke, w, cx) {
                    w.prevent_default();
                    cx.stop_propagation();
                    cx.notify();
                }
            });
        });
        let initial_programs = programs
            .try_recv()
            .unwrap_or_else(|_| Arc::new(burl_core::Programs::new()));
        cx.spawn(async move |this, cx| {
            while let Ok(index) = programs.recv().await {
                if this
                    .update(cx, |this, cx| this.update_programs(index, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(60))
                    .await;
                if this
                    .update(cx, |this, cx| {
                        this.check_updates(cx);
                        this.auto_sync(cx);
                        let count = this.book.visible().len();
                        this.book.archive_idle();
                        if this.book.visible().len() != count {
                            this.release_archived();
                            this.save();
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let mut this = Self {
            theme: t.zoomed(book.zoom_steps),
            models: Default::default(),
            personal: Default::default(),
            update: Default::default(),
            bindings: Default::default(),
            preferences: settings::Preferences {
                welcomed: true,
                ..Default::default()
            },
            draft: None,
            writer: None,
            book,
            store,
            library: None,
            observer: None,
            error,
            panes: BTreeMap::new(),
            programs: initial_programs,
            launch_path: None,
            input,
            dialog: None,
            snippet: None,
            choice: 0,
            search_id: 0,
            hits: Vec::new(),
            jump: None,
            last_order: vec![],
            moving: BTreeMap::new(),
            overlay: false,
            order: None,
            hover: None,
            card: None,
            hover_epoch: 0,
            _keys: keys,
        };
        this.activate_panes(w, cx, Some(session));
        this.look_again(cx);
        this
    }

    fn save(&self) {
        if let Some(store) = &self.store {
            store.save(&self.book, None);
        }
    }
    fn release_archived(&mut self) {
        for t in &self.book.list {
            if t.archived.is_some() {
                for p in &t.panes {
                    self.panes.remove(&p.id);
                }
            }
        }
    }
    pub fn attach_library(
        &mut self,
        library: Option<burl_harness::learning::Library>,
        cx: &mut Context<Self>,
    ) {
        self.library = library;
        self.listen_for_drafts(cx);
        self.auto_sync(cx);
        for entity in self.panes.values() {
            entity.update(cx, |s, _| {
                s.library = self.library.as_ref().map(|lib| lib.thread());
                s.learning = self.preferences.learn[0]
            });
        }
    }
    fn listen_for_drafts(&mut self, cx: &mut Context<Self>) {
        let (tx, rx) = async_channel::bounded(1);
        self.observer = self.library.as_ref().map(|lib| lib.observer(tx));
        cx.spawn(async move |this, cx| {
            while let Ok(folder) = rx.recv().await {
                if this
                    .update(cx, |this, cx| {
                        if this.models.page.is_some() {
                            return;
                        }
                        this.active().update(cx, |s, cx| {
                            if s.composer.folder == folder
                                && s.composer.input.read(cx).value().is_empty()
                            {
                                s.composer.message = Some(
                                    "Save as skill · open /taste and press K to review".into(),
                                );
                                cx.notify()
                            }
                        })
                    })
                    .is_err()
                {
                    return;
                }
            }
        })
        .detach();
    }
    fn update_programs(&mut self, index: Arc<burl_core::Programs>, cx: &mut Context<Self>) {
        self.programs = index;
        for entity in self.panes.values() {
            entity.update(cx, |s, cx| {
                s.composer.update_programs(self.programs.clone(), cx)
            });
        }
        cx.notify();
    }
    fn active(&self) -> Entity<Shell> {
        self.panes[&self.book.current().focus].clone()
    }
    fn activate(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.activate_panes(w, cx, None);
    }
    fn activate_panes(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
        mut initial: Option<PaneSession>,
    ) {
        self.models.page = None;
        self.dialog = None;
        self.snippet = None;
        self.card = None;
        self.hover = None;
        self.overlay = false;
        let tid = self.book.active;
        for p in self.book.current().panes.clone() {
            let id = p.id;
            if !self.panes.contains_key(&id) {
                let path = self.launch_path.take();
                let session = if id == self.book.current().focus {
                    initial.take()
                } else {
                    None
                };
                let entity = cx.new(|cx| {
                    Shell::new(w, cx, self.theme, &p, self.programs.clone(), path, session)
                });
                entity.update(cx, |s, _| {
                    s.local = self.models.current.clone();
                    s.router = self.models.router.clone();
                    s.thread_id = tid;
                    s.history = self.store.clone();
                    s.library = self.library.as_ref().map(|lib| lib.thread());
                    s.learning = self.preferences.learn[0];
                });
                cx.subscribe_in(&entity, w, move |this, entity, event: &PaneEvent, w, cx| {
                    if this.panes.get(&id) == Some(entity) {
                        this.event(tid, id, event, w, cx);
                    }
                })
                .detach();
                self.panes.insert(id, entity);
                self.load(p, None, cx);
            }
        }
        let t = self.book.current();
        for (id, entity) in &self.panes {
            let s = entity.read(cx);
            s.active.set(*id == t.focus);
            s.visible.set(t.panes.iter().any(|p| p.id == *id));
        }
        self.active().update(cx, |s, cx| s.focus(w, cx));
        self.save();
        cx.notify();
    }
    fn load(&self, p: Pane, before: Option<usize>, cx: &mut Context<Self>) {
        let Some(store) = &self.store else { return };
        let entity = &self.panes[&p.id];
        if entity.read(cx).loading {
            return;
        }
        entity.update(cx, |s, _| s.loading = true);
        let weak = entity.downgrade();
        let rx = store.load(p.id, before);
        cx.spawn(async move |this, cx| {
            let result = rx.recv().await;
            let _ = weak.update(cx, |s, cx| {
                s.loading = false;
                match result {
                    Ok(Ok(page)) => {
                        s.before = page.before;
                        if let Some((i, _)) = &mut s.composer.filter {
                            *i += page.blocks.len();
                        }
                        s.composer
                            .history
                            .prepend(page.blocks.iter().map(|b| b.command.clone()).collect());
                        s.blocks.prepend(page, &p);
                        cx.notify();
                    }
                    _ => {
                        let _ = this.update(cx, |this, cx| {
                            this.jump = None;
                            this.error = Some("Could not read scrollback".into());
                            cx.notify();
                        });
                    }
                }
            });
            let _ = this.update(cx, |this, cx| {
                this.reveal(cx);
                cx.notify();
            });
        })
        .detach();
    }
    fn event(
        &mut self,
        tid: Id,
        id: Id,
        event: &PaneEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self.book.active == tid;
        let t = self.book.thread_mut(tid);
        match event {
            PaneEvent::Snippet(excerpt) => {
                if !current || self.dialog.is_some() || self.draft.is_some() {
                    return;
                }
                if t.focus != id {
                    t.focus = id;
                    self.activate(w, cx);
                }
                // The dialog identity also invalidates late results after Esc and reopen.
                self.search_id += 1;
                let dialog = Dialog::Snippet(self.search_id);
                self.action(Action::Show(dialog), w, cx);
                let excerpt = excerpt.clone();
                let work = cx.background_spawn(async move { excerpt.prepare() });
                cx.spawn(async move |this, cx| {
                    let result = work.await;
                    let _ = this.update(cx, |this, cx| {
                        if this.dialog == Some(dialog) {
                            this.snippet = Some(result);
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
            PaneEvent::Launch(command, cwd, path) => {
                let was = self.book.active;
                self.launch_path = path.clone();
                self.book.new_thread(cwd.display().to_string());
                self.activate(w, cx);
                self.active().update(cx, |s, cx| {
                    s.composer.set(command.clone(), w, cx);
                    s.submit(command.clone(), cx);
                });
                self.book.open(was);
                self.activate(w, cx);
            }
            PaneEvent::Habit(verb, h) => {
                if current && t.focus == id {
                    self.learned(verb, h.clone(), w, cx)
                }
            }
            PaneEvent::Models(line) => {
                if current && t.focus == id {
                    self.open_models(line, w, cx);
                }
            }
            PaneEvent::Focus => {
                if !current {
                    return;
                }
                t.focus = id;
                self.activate(w, cx);
            }
            PaneEvent::Closed => {
                self.panes.remove(&id);
                if t.panes.len() > 1 {
                    t.tree.remove(id);
                    t.panes.retain(|p| p.id != id);
                    if t.focus == id {
                        t.focus = t.panes[0].id;
                    }
                } else if current && self.book.visible().len() == 1 {
                    w.remove_window();
                    return;
                } else {
                    self.book.away(tid, None);
                }
                if current {
                    self.activate(w, cx);
                } else {
                    self.save();
                }
            }
            PaneEvent::More => {
                let p = t.panes.iter().find(|p| p.id == id).unwrap().clone();
                self.load(p, Some(self.panes[&id].read(cx).before), cx);
            }
            PaneEvent::View | PaneEvent::Typing => {
                if !current {
                    return;
                }
                if t.focus == id && matches!(event, PaneEvent::Typing) {
                    self.warm_if_needed(cx);
                }
            }
            PaneEvent::State | PaneEvent::Block(_) => {
                let s = self.panes[&id].read(cx);
                if let Some(view) = &s.task {
                    t.name_from(&view.sheet.line);
                    if view.sheet.completed == Some(false) && !current {
                        t.stopped = Some(view.sheet.message.clone());
                    }
                }
                t.question = t.panes.iter().find_map(|pane| {
                    self.panes
                        .get(&pane.id)?
                        .read(cx)
                        .task
                        .as_ref()?
                        .sheet
                        .question
                        .as_ref()
                        .map(|q| q.text.clone())
                });
                if let Some(cmd) = &s.running {
                    t.name_from(cmd);
                }
                let p = t.panes.iter_mut().find(|p| p.id == id).unwrap();
                p.folder.clone_from(&s.composer.folder);
                p.branch.clone_from(&s.composer.repo);
                p.running = s.running.clone().or_else(|| {
                    s.task
                        .as_ref()
                        .filter(|v| v.active())
                        .map(|v| v.sheet.line.clone())
                });
                if !s.loading {
                    p.bookmarks.retain(|n| *n < s.before);
                    p.folded.retain(|n| *n < s.before);
                    for (i, e) in s.blocks.entries.iter().enumerate() {
                        if e.bookmark {
                            p.bookmarks.push(s.before + i);
                        }
                        if e.folded {
                            p.folded.push(s.before + i);
                        }
                    }
                }
                let addition = if let PaneEvent::Block(block) = event {
                    if self.preferences.learn[0]
                        && let Some(tx) = &self.observer
                    {
                        let _ = tx.send(block.clone());
                    }
                    p.last.clone_from(&block.command);
                    p.exit = block.exit;
                    t.updated = now();
                    if !current && let Some(code) = block.exit.filter(|v| *v != 0) {
                        t.stopped = Some(format!("{} · exit {code}", p.last));
                    }
                    Some((id, block.clone()))
                } else {
                    None
                };
                if let Some(store) = &self.store {
                    store.save(&self.book, addition);
                }
            }
        }
        cx.notify();
    }
}
#[cfg(all(test, feature = "render-check", target_os = "linux"))]
#[path = "reader_test.rs"]
mod reader_test;
#[cfg(all(test, feature = "render-check", windows))]
#[path = "restart.rs"]
mod restart;
#[cfg(all(test, feature = "render-check", windows))]
#[path = "speed.rs"]
pub(crate) mod speed;
