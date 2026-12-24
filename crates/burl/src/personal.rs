#[path = "personal_view.rs"]
mod view;
use super::*;
use burl_core::taste::{self, Habit};
use burl_harness::learning::{
    Directory, Edit,
    sync::{Mode, Review},
};
use models::Page;
use std::path::PathBuf;

#[derive(Default)]
pub(super) struct Panel {
    pub data: Directory,
    pub counts: [Option<usize>; 4],
    pub hints: burl_harness::learning::Hints,
    pub review: Option<Review>,
    pub repo: String,
    pub known: bool,
    status: String,
    filter: String,
    selected: usize,
    writing: Option<Field>,
    job: u64,
    busy: bool,
    verified: bool,
    checked: u64,
}
#[derive(Clone)]
enum Field {
    Teach,
    Note(String),
    Memory,
    Repo,
    Device,
    Export,
}
enum Task {
    Load,
    Edit(Edit),
    Sync(Mode, bool),
    Rename(String),
    Export(PathBuf),
    Disconnect,
}
fn topic(h: &Habit) -> &'static str {
    taste::topic(&h.swap).unwrap_or("other")
}
impl Panel {
    fn items(&self) -> Vec<&Habit> {
        let mut habits = self
            .data
            .habits()
            .filter(|h| {
                self.filter.is_empty()
                    || h.id == self.filter
                    || h.note.to_lowercase().contains(&self.filter)
                    || h.swap.contains(&self.filter)
            })
            .collect::<Vec<_>>();
        habits.sort_by_key(|h| match topic(h) {
            "packages" => 0,
            "git" => 1,
            "servers" => 2,
            "files" => 3,
            _ => 4,
        });
        habits
    }
    fn conflict(&self) -> Option<&Habit> {
        let day = (now() / 86400) as u32;
        self.items()
            .into_iter()
            .find(|h| h.decision.is_empty() && h.score(day).1 == "conflict")
    }
    fn count(&self, page: Page) -> usize {
        match page {
            Page::Taste => self.items().len(),
            Page::Sync => self.review.as_ref().map_or(0, |r| r.changes.len()),
            Page::Routine => self.data.personal.len(),
            _ => 0,
        }
    }
}
impl Workspace {
    pub(super) fn auto_sync(&mut self, cx: &mut Context<Self>) {
        if self.personal.busy
            || self.models.page.is_some()
            || now().saturating_sub(self.personal.checked) < 3600
        {
            return;
        }
        self.personal.checked = now();
        self.personal_task(Task::Sync(Mode::Auto, false), cx)
    }
    fn personal_task(&mut self, task: Task, cx: &mut Context<Self>) {
        let Some(mut lib) = self.library.clone() else {
            self.personal.status = "Local storage is unavailable".into();
            return;
        };
        let cwd = PathBuf::from(&self.active().read(cx).composer.folder);
        let repo = self.personal.repo.clone();
        let verified = self.personal.verified;
        let sources = self.preferences.learn;
        let with_hints =
            matches!(task, Task::Load | Task::Edit(_)) && self.models.page == Some(Page::Taste);
        let auto = matches!(task, Task::Sync(Mode::Auto, _));
        let sync = matches!(task, Task::Sync(..) | Task::Disconnect);
        let rename = matches!(task, Task::Rename(_));
        let local_edit = matches!(task, Task::Edit(_));
        self.personal.busy = true;
        self.personal.job += 1;
        let ticket = self.personal.job;
        self.personal.status = if sync {
            "Checking sync files…"
        } else {
            "Reading local files…"
        }
        .into();
        let job = cx.background_spawn(async move {
            let work = || -> anyhow::Result<_> {
                let mut review = None;
                let mut note = String::new();
                let mut directory = None;
                match task {
                    Task::Load => {}
                    Task::Edit(edit) => {
                        note = match edit {
                            Edit::Forget(_) => "Forgotten. This choice will stay forgotten.",
                            Edit::Save(_) => "Saved to your skills.",
                            _ => "Saved on this computer.",
                        }
                        .into();
                        directory = Some(lib.edit(&cwd, edit)?)
                    }
                    Task::Sync(mode, create) => {
                        if !auto && repo.is_empty() && lib.connected()?.is_none() {
                            note = "Choose a private GitHub repository to start.".into();
                        } else if !auto || lib.connected()?.is_some() {
                            let result = lib.sync(
                                if auto { "" } else { &repo },
                                mode,
                                !auto && verified,
                                create,
                            )?;
                            note = if result.done {
                                "Synced. New threads use these preferences."
                            } else if result.changes.is_empty() {
                                "Up to date."
                            } else {
                                "Review the changes before syncing."
                            }
                            .into();
                            review = Some(result);
                        }
                    }
                    Task::Rename(name) => {
                        lib.rename(&name)?;
                        note = "Computer name saved.".into();
                    }
                    Task::Disconnect => {
                        lib.disconnect()?;
                        note = "Sync is off. The local clone remains.".into();
                    }
                    Task::Export(folder) => {
                        note = format!("Exported to {}", lib.export(None, &folder)?.display());
                    }
                }
                let dir = if let Some(d) = directory {
                    d
                } else {
                    lib.thread().inspect(&cwd)?
                };
                let hints = if with_hints {
                    lib.hints(&cwd, sources, &dir)
                } else {
                    Default::default()
                };
                Ok((lib.connected()?, dir, review, note, hints))
            };
            let result = work();
            (result, lib)
        });
        cx.spawn(async move |this, cx| {
            let (result, lib) = job.await;
            let _ = this.update(cx, |this, cx| {
                let p = &mut this.personal;
                if p.job != ticket {
                    return;
                }
                p.busy = false;
                match result {
                    Ok((connection, data, review, note, hints)) => {
                        p.hints = hints;
                        p.known = connection.is_some();
                        if let Some((repo, _)) = connection {
                            p.repo = repo
                        }
                        if sync {
                            if let Some(r) = &review {
                                p.repo = r.repo.clone()
                            } else {
                                p.repo.clear()
                            }
                            p.review = review;
                            if auto
                                && p.review
                                    .as_ref()
                                    .is_some_and(|r| !r.done && !r.changes.is_empty())
                            {
                                this.error = Some("New sync changes · review with /sync".into());
                            }
                        }
                        p.status = note;
                        p.data = data;
                        if let Some(page) = this.models.page {
                            p.selected = p.selected.min(p.count(page).saturating_sub(1))
                        }
                        if rename {
                            this.library = Some(lib.clone());
                            this.listen_for_drafts(cx);
                        }
                        if rename || local_edit {
                            for pane in this.panes.values() {
                                pane.update(cx, |s, _| s.library = Some(lib.thread()));
                            }
                        }
                    }
                    Err(e) => {
                        p.status = e.to_string();
                        if sync {
                            p.review = None;
                        }
                        if auto {
                            this.error = Some(format!("Sync paused · {}", p.status))
                        }
                    }
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn composer_text(&self, text: String, hint: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.active().update(cx, |s, cx| {
            s.composer.set(text, w, cx);
            s.composer.message = Some(hint.into());
            s.composer.focus(w, cx);
        });
    }
    fn write_field(
        &mut self,
        field: Field,
        text: String,
        hint: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.personal.writing = Some(field);
        self.composer_text(text, hint, w, cx);
    }
    pub(super) fn learned(&mut self, verb: &str, h: Habit, w: &mut Window, cx: &mut Context<Self>) {
        self.models.page = Some(Page::Taste);
        self.personal.filter.clear();
        self.personal.selected = 0;
        match verb {
            "reword" => {
                self.personal_task(Task::Load, cx);
                self.write_field(
                    Field::Note(h.id),
                    h.note,
                    "Reword this habit · Enter saves",
                    w,
                    cx,
                )
            }
            "global" => self.personal_task(Task::Edit(Edit::Everywhere(h.id)), cx),
            _ => self.personal_task(Task::Edit(Edit::Forget(h.id)), cx),
        }
    }
    pub(super) fn open_personal(
        &mut self,
        name: &str,
        query: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = match name {
            "/sync" => Page::Sync,
            "/memory" => Page::Memory,
            _ => Page::Taste,
        };
        self.models.page = Some(page);
        self.personal.selected = 0;
        self.personal.writing = None;
        self.personal.verified = false;
        self.personal.filter = if page == Page::Taste && name != "/learn" {
            query.to_lowercase()
        } else {
            String::new()
        };
        self.composer_text(
            String::new(),
            match name {
                "/sync" => "Review what leaves · enter owner/repo to connect",
                "/memory" => "Edit facts with Tab · Enter saves",
                "/forget" => "Choose with ↑ ↓ · F forgets permanently",
                _ => "Filter habits · ↑ ↓ to select · N to teach · Esc returns",
            },
            w,
            cx,
        );
        if name == "/sync" {
            self.personal.repo = query.to_string();
            self.personal.review = None;
            self.personal_task(Task::Sync(Mode::Preview, false), cx)
        } else {
            self.personal_task(Task::Load, cx);
            if name == "/learn" {
                self.write_field(
                    Field::Teach,
                    query.into(),
                    "Enter two alternatives · npm install > pnpm install",
                    w,
                    cx,
                )
            }
        }
    }
    pub(super) fn personal_key(
        &mut self,
        page: Page,
        k: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = k.key.as_str();
        if key == "escape" {
            self.personal_action("Esc", w, cx);
            return true;
        }
        let line = self
            .active()
            .read(cx)
            .composer
            .input
            .read(cx)
            .value()
            .to_string();
        if key == "enter" && !k.modifiers.shift {
            self.personal_action("Enter", w, cx);
            return true;
        }
        if self.personal.writing.is_some()
            || !line.is_empty()
            || k.modifiers.control
            || k.modifiers.alt
            || k.modifiers.platform
        {
            return false;
        }
        let key = match key {
            "up" => "↑".to_string(),
            "down" => "↓".to_string(),
            "tab" => "Tab".to_string(),
            _ => key.to_ascii_uppercase(),
        };
        let allowed = match page {
            Page::Taste => "↑ ↓ Tab G F P N K M 1 2 3 4 5 6",
            Page::Memory => "Tab",
            Page::Routine => "↑ ↓ S",
            Page::Sync => "↑ ↓ X D R Y C H 1 2",
            _ => "",
        };
        if !allowed.split_whitespace().any(|v| v == key) {
            return false;
        }
        self.personal_action(&key, w, cx);
        true
    }
    fn personal_action(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.models.page else { return };
        if key == "Esc" {
            let editing = self.personal.writing.take().is_some();
            self.composer_text(String::new(), "", w, cx);
            if !editing {
                self.models.page = None;
                self.active().update(cx, |s, _| s.composer.message = None);
            }
            cx.notify();
            return;
        }
        if self.personal.busy {
            return;
        }
        let line = self
            .active()
            .read(cx)
            .composer
            .input
            .read(cx)
            .value()
            .to_string();
        if key == "Enter" && (self.personal.writing.is_some() || !line.trim().is_empty()) {
            let field = self.personal.writing.take();
            let text = line.trim().to_string();
            self.composer_text(String::new(), "", w, cx);
            let action = match field {
                Some(Field::Teach) => Task::Edit(Edit::Teach(
                    text.split('>').map(str::trim).collect::<Vec<_>>().join(">"),
                )),
                Some(Field::Memory) => {
                    Task::Edit(Edit::Memory(self.personal.data.memory.clone(), line))
                }
                Some(Field::Note(id)) => Task::Edit(Edit::Reword(id, text)),
                Some(Field::Device) => Task::Rename(text),
                Some(Field::Export) => Task::Export(PathBuf::from(text)),
                Some(Field::Repo) | None if page == Page::Sync => {
                    self.personal.verified = false;
                    self.personal.review = None;
                    self.personal.repo = text;
                    Task::Sync(Mode::Preview, false)
                }
                _ => {
                    self.personal.filter = text.to_lowercase();
                    self.personal.selected = 0;
                    cx.notify();
                    return;
                }
            };
            self.personal_task(action, cx);
            return;
        }
        let p = &mut self.personal;
        if matches!(key, "↑" | "↓") {
            let n = p.count(page).max(1);
            p.selected = (p.selected + if key == "↓" { 1 } else { n - 1 }) % n;
            cx.notify();
            return;
        }
        let h = if matches!(key, "1" | "2" | "3") {
            p.conflict().cloned()
        } else {
            p.items().get(p.selected).copied().cloned()
        };
        let mut action = None;
        match (page, key) {
            (Page::Taste, "N") => self.write_field(
                Field::Teach,
                String::new(),
                "Enter two alternatives · npm install > pnpm install",
                w,
                cx,
            ),
            (Page::Taste, "P") => {
                self.preferences.learn[0] = !self.preferences.learn[0];
                if let Some(writer) = &self.writer {
                    let _ = writer.send(Some(self.preferences));
                }
                for pane in self.panes.values() {
                    pane.update(cx, |s, _| s.learning = self.preferences.learn[0])
                }
            }
            (Page::Taste, "4" | "5" | "6") => {
                if let Some((swap, _)) = p.hints.pairs.get(usize::from(key.as_bytes()[0] - b'4')) {
                    let pair = swap.clone();
                    self.write_field(
                        Field::Teach,
                        pair,
                        "Review this suggestion · Enter teaches it",
                        w,
                        cx,
                    );
                }
            }
            (Page::Taste, "M") => self.open_personal("/memory", "", w, cx),
            (Page::Taste, "K") => {
                p.selected = 0;
                self.models.page = Some(Page::Routine);
                self.composer_text(
                    String::new(),
                    "Enter reviews a selected skill · S saves the suggested routine",
                    w,
                    cx,
                )
            }
            (Page::Taste, "Enter") => {
                p.filter.clear();
                p.selected = 0
            }
            (Page::Taste, _) => {
                if let Some(h) = h {
                    match key {
                        "Tab" => self.write_field(
                            Field::Note(h.id),
                            h.note,
                            "Reword this habit · Enter saves",
                            w,
                            cx,
                        ),
                        "F" => action = Some(Task::Edit(Edit::Forget(h.id))),
                        "G" if !h.global => action = Some(Task::Edit(Edit::Everywhere(h.id))),
                        "1" | "2" | "3" => {
                            action = Some(Task::Edit(Edit::Resolve(
                                h.id,
                                match key {
                                    "1" => h.swap,
                                    "2" => taste::reverse(&h.swap),
                                    _ => "each".into(),
                                },
                            )))
                        }
                        _ => {}
                    }
                }
            }
            (Page::Memory, "Tab") => {
                let memory = p.data.memory.clone();
                self.write_field(
                    Field::Memory,
                    memory,
                    "One fact per line · Shift Enter adds a line · Enter saves",
                    w,
                    cx,
                )
            }
            (Page::Routine, "S") => {
                if let Some(draft) = &p.data.draft {
                    action = Some(Task::Edit(Edit::Save(draft.clone())))
                }
            }
            (Page::Routine, "Enter") => {
                if let Some(skill) = p.data.personal.get(p.selected) {
                    let request = format!("/skill {}", skill.id);
                    self.models.page = None;
                    self.active()
                        .update(cx, |s, cx| s.request(request, None, w, cx))
                }
            }
            (Page::Sync, "X") => self.write_field(
                Field::Export,
                String::new(),
                "Export into a new folder · type its full path",
                w,
                cx,
            ),
            (Page::Sync, "R") => {
                let name = p.data.device.clone();
                self.write_field(Field::Device, name, "Computer name · Enter saves", w, cx)
            }
            (Page::Sync, "D") if p.known => action = Some(Task::Disconnect),
            (Page::Sync, "Y") if p.status.contains("GitHub CLI is missing") => {
                p.verified = true;
                action = Some(Task::Sync(Mode::Preview, false))
            }
            (Page::Sync, "C") if p.status.contains("Cannot verify") => {
                action = Some(Task::Sync(Mode::Preview, true))
            }
            (Page::Sync, "1" | "2") => {
                if let Some(change) = p
                    .review
                    .as_mut()
                    .and_then(|r| r.changes.get_mut(p.selected))
                    && change.conflict
                {
                    change.choice = Some(key == "1");
                }
            }
            (Page::Sync, "Enter") => {
                if let Some(review) = &p.review
                    && !review.done
                {
                    if review
                        .changes
                        .iter()
                        .any(|c| c.conflict && c.choice.is_none())
                    {
                        p.status = "Choose a version for each conflict before syncing.".into()
                    } else {
                        action = Some(Task::Sync(Mode::Approve(review.clone()), false))
                    }
                } else if !p.repo.is_empty() || p.known {
                    action = Some(Task::Sync(Mode::Preview, false))
                } else {
                    self.write_field(
                        Field::Repo,
                        String::new(),
                        "Private GitHub repo · owner/repo",
                        w,
                        cx,
                    )
                }
            }
            _ => {}
        }
        if let Some(job) = action {
            self.personal_task(job, cx)
        }
        cx.notify()
    }
}
