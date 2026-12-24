use super::*;
use burl_core::risk::{Level, Risk};
use burl_harness::runner::{self, Command, Event, Request, Sheet, State};
use gpui::{FontWeight, Keystroke, svg};

pub struct RunView {
    id: Arc<()>,
    pub sheet: Sheet,
    send: async_channel::Sender<Command>,
    expanded: bool,
    editing: bool,
    editing_patch: bool,
    review: Vec<usize>,
    checks: Vec<bool>,
    cursor: usize,
}
impl RunView {
    pub(super) fn new(sheet: Sheet, send: async_channel::Sender<Command>) -> Self {
        let mut view = Self {
            id: Arc::new(()),
            sheet: Sheet::default(),
            send,
            expanded: false,
            editing: false,
            editing_patch: false,
            review: vec![],
            checks: vec![],
            cursor: 0,
        };
        view.receive(sheet);
        view
    }
    fn choosing_space(&self) -> bool {
        self.sheet.free.is_some()
            && self
                .sheet
                .question
                .as_ref()
                .is_some_and(|q| !q.choices.is_empty())
    }
    fn selected_bytes(&self) -> u64 {
        self.sheet
            .question
            .iter()
            .flat_map(|q| &q.choices)
            .zip(&self.checks)
            .filter(|(_, checked)| **checked)
            .map(|(item, _)| item.bytes)
            .sum()
    }
    pub fn active(&self) -> bool {
        self.sheet.completed.is_none()
    }
    pub fn row_reply(&self) -> bool {
        self.sheet.question.as_ref().is_some_and(|q| {
            !self.sheet.patch
                && self.sheet.line != "/fix"
                && !self.sheet.line.starts_with("/explain")
                && !q.preview
                && q.choices.is_empty()
                && !q.risk.admin
                && q.risk.level <= Level::C
                && (q.risk.level == Level::C || q.risk.network)
        })
    }
    pub fn answer(&mut self, reply: Command) {
        if self.send.try_send(reply).is_ok() {
            self.sheet.question = None;
        }
    }
    fn accept(&mut self, ctrl: bool) {
        let Some(q) = self.sheet.question.as_ref() else {
            return;
        };
        if q.input || self.choosing_space() && (!ctrl || !self.checks.contains(&true)) {
            return;
        }
        let cmd = if q.preview {
            if self.review.is_empty() {
                Command::Run
            } else {
                Command::Review(self.review.clone())
            }
        } else if !q.choices.is_empty() {
            Command::Pick(
                self.checks
                    .iter()
                    .enumerate()
                    .filter(|(_, v)| **v)
                    .map(|(i, _)| i)
                    .collect(),
            )
        } else if q.risk.level == Level::H {
            if !ctrl {
                return;
            }
            Command::ConfirmHard
        } else {
            Command::Approve
        };
        self.editing = false;
        self.expanded = false;
        self.answer(cmd);
    }
    fn toggle_stop(&mut self, i: usize) {
        let row = &self.sheet.rows[i];
        if !row.asks && row.state == State::Pending {
            if self.review.contains(&i) {
                self.review.retain(|n| *n != i);
            } else {
                self.review.push(i);
            }
        }
    }
    fn receive(&mut self, sheet: Sheet) {
        if let Some(q) = &sheet.question {
            self.checks = q.choices.iter().map(|c| c.checked).collect();
            self.cursor = 0;
        }
        if sheet.completed.is_some() {
            self.expanded = false;
        }
        self.sheet = sheet;
    }
    fn rows(&self) -> impl Iterator<Item = (usize, &runner::Row)> {
        self.sheet.rows.iter().enumerate().filter(|(_, r)| {
            self.expanded
                || self.editing
                || !r.hidden && r.state != State::Skipped
                || r.state == State::Failed
        })
    }
    pub fn height(&self, h: f32, t: Theme) -> f32 {
        let choices = self.sheet.question.as_ref().map_or(0, |q| q.choices.len());
        let n = if choices != 0 {
            choices
        } else if self.active() || self.expanded {
            self.rows().count()
        } else {
            0
        };
        let extra = if self.sheet.output.is_empty() {
            0.
        } else {
            96.
        };
        let base = match &self.sheet.question {
            Some(q) if !q.choices.is_empty() => 260.,
            Some(q) if q.target.contains('\n') => 410.,
            Some(q) if !q.preview => 256.,
            _ if self.active() || self.expanded => 174.,
            _ if self.sheet.learned.is_some() => 230.,
            _ => 94.,
        };
        let scale = (t.font / 13.).max(1.);
        ((base + n as f32 * 36. + extra) * scale).min((h - 12.).max(44.))
    }
}
impl Shell {
    pub fn find_offer(&self, block: Arc<burl_term::Block>, cx: &mut Context<Self>) {
        if block.exit == Some(0) {
            return;
        }
        let programs = self.composer.programs.clone();
        let b = block.clone();
        let job = cx.background_spawn(async move {
            if let Some((rule, _)) = burl_core::catalog::route_error(
                &b.output.text(),
                b.exit.unwrap_or(-1),
                std::env::consts::OS,
            ) {
                rule["offer"].as_str().map(String::from)
            } else {
                (programs.classify(&b.command) == burl_core::InputMode::Hint)
                    .then(|| "Ask instead".into())
            }
        });
        cx.spawn(async move |this, cx| {
            let label = job.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(entry) = this
                    .blocks
                    .entries
                    .iter_mut()
                    .find(|e| Arc::ptr_eq(&e.block, &block))
                {
                    entry.offer = label;
                    cx.notify();
                }
            });
        })
        .detach();
    }
    pub fn accept_offer(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let entry = &self.blocks.entries[index];
        let Some(offer) = entry.offer.clone() else {
            return;
        };
        let b = entry.block.clone();
        if offer == "Ask instead" {
            self.request(b.command.clone(), None, w, cx);
        } else {
            self.request(offer, Some(b), w, cx);
        }
    }
    pub(super) fn model_request(&self, line: &str) -> Request {
        let mut req = Request::new(line, &self.composer.folder);
        req.store = self.history.clone();
        req.library = self.library.clone();
        req.learning = self.learning;
        req.model = self.local.clone();
        req.router = self.router.clone();
        req.thread_id = self.thread_id;
        req.programs = self.composer.programs.clone();
        req.last_block = self.blocks.entries.last().map(|b| b.block.clone());
        req.context.shell = self.title.clone();
        req.context.git = self.composer.repo.clone();
        req.context.conversation = self.turns.clone();
        req
    }
    fn edit_written(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(v) = self.task.as_mut()
            && v.sheet.patch
            && let Some(q) = &v.sheet.question
        {
            v.editing_patch = true;
            self.composer.set(q.target.clone(), w, cx);
            self.composer.message =
                Some("Edit this diff · Enter reviews it again · Esc cancels".into());
            self.composer.focus(w, cx);
            cx.notify();
            return;
        }
        let Some(v) = self.task.take() else { return };
        self.editing_plan = Some(v.sheet.line.clone());
        let text = v.sheet.edit.clone().unwrap_or_else(|| {
            v.sheet
                .rows
                .iter()
                .map(|r| r.detail.as_str())
                .collect::<Vec<_>>()
                .join("\n")
        });
        self.offers = text.lines().map(str::to_owned).collect();
        let _ = v.send.try_send(Command::Cancel);
        self.composer.set(text, w, cx);
        self.composer.message =
            Some("Edit commands · Enter checks them again · Esc cancels".into());
        self.composer.focus(w, cx);
        cx.emit(PaneEvent::State);
        cx.notify();
    }
    pub fn request(
        &mut self,
        line: String,
        error: Option<Arc<burl_term::Block>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.task.as_ref().is_some_and(RunView::active) {
            return;
        }
        if matches!(
            line.split_whitespace().next(),
            Some(
                "/context"
                    | "/model"
                    | "/compact"
                    | "/local"
                    | "/usage"
                    | "/taste"
                    | "/learn"
                    | "/forget"
                    | "/memory"
                    | "/sync"
            )
        ) {
            self.composer.set(String::new(), w, cx);
            cx.emit(PaneEvent::Models(line));
            return;
        }
        let mut req = self.model_request(&line);
        if let Some(original) = self.editing_plan.take() {
            req.offered = std::mem::take(&mut self.offers);
            req.edited = Some(line.lines().map(str::to_owned).collect());
            req.line = original;
        }
        req.path = self.runtime_path.clone();
        req.backup_root = window::storage().map(|p| p.with_file_name("backups"));
        if let Some(b) = error {
            req.cwd = b.folder.clone().into();
            req.error = Some((b.output.text(), b.exit.unwrap_or(-1), b.command.clone()));
        } else {
            self.composer.set(String::new(), w, cx);
        }
        let (send, events) = runner::start(req);
        let view = RunView::new(
            Sheet {
                line,
                ..Sheet::default()
            },
            send,
        );
        let id = view.id.clone();
        self.task = Some(view);
        cx.emit(PaneEvent::State);
        cx.notify();
        cx.spawn(async move |this, cx| {
            while let Ok(event) = events.recv().await {
                if this
                    .update(cx, |this, cx| {
                        let Some(view) = this.task.as_mut() else {
                            return;
                        };
                        if !Arc::ptr_eq(&id, &view.id) {
                            return;
                        }
                        match event {
                            Event::Sheet(sheet) => {
                                this.composer.message = if sheet.paused {
                                    Some("You took over. Ctrl . to hand back".into())
                                } else if sheet.question.is_some() {
                                    Some("Waiting for you above".into())
                                } else {
                                    None
                                };
                                if let Some(cached)=sheet.cached{this.cached=Some(cached);}
                                if sheet.completed==Some(true)&&!sheet.rows.is_empty(){
                                   let command=sheet.rows.iter().filter(|r|r.state==State::Passed).map(|r|r.detail.as_str()).collect::<Vec<_>>().join("\n");
                                   this.turns.push(burl_core::model::Turn{request:sheet.line.clone(),command,output:sheet.output.chars().take(8192).collect()});
                                   if this.turns.len()>48{this.turns.remove(0);}
                                }
                                if view.sheet.source.starts_with("Asking ")&&view.sheet.elapsed.as_secs()>=burl_core::model::SLOW_SECS&&!sheet.source.starts_with("Asking "){
                                   this.slow+=1;
                                   if this.slow>=3{this.composer.message=Some("Three slow replies. Choose a smaller model with /model.".into());}
                                }
                                view.receive(*sheet);
                                cx.emit(PaneEvent::State);
                            }
                            Event::NewTab { command, cwd, path } => {
                                cx.emit(PaneEvent::Launch(command, cwd, path))
                            }
                            Event::Runtime(path) => {
                                this.runtime_path = Some(path);
                                this.composer.message =
                                    Some("Runtime selected for guided steps in this pane".into())
                            }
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
    }
    pub fn handle_submit(&mut self, line: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(v) = self.task.as_mut()
            && v.editing_patch
        {
            if !line.trim().is_empty() {
                v.editing_patch = false;
                v.answer(Command::Fill(line.into()));
                self.composer.set(String::new(), w, cx);
            }
            return true;
        }
        if self.editing_plan.is_some() {
            if !line.trim().is_empty() {
                self.request(line.to_owned(), None, w, cx);
            }
            return true;
        }
        if let Some(v) = self.task.as_mut()
            && v.sheet.question.as_ref().is_some_and(|q| q.input)
        {
            if !line.trim().is_empty() {
                v.answer(Command::Fill(line.to_owned()));
                self.composer.set(String::new(), w, cx);
            }
            return true;
        }
        if let Some(cmd) = self.pending_delete.take() {
            self.composer.set(String::new(), w, cx);
            if line == "delete" {
                self.submitting = true;
                self.session.submit(cmd);
            }
            return true;
        }
        if line.trim() == "/undo"
            && let Some(v) = self.task.as_mut()
            && v.sheet.undo
        {
            self.composer.set(String::new(), w, cx);
            v.answer(Command::Undo);
            return true;
        }
        if line.trim() == "/fix"
            && let Some(i) = self.blocks.entries.len().checked_sub(1)
            && self.blocks.entries[i].offer.is_some()
        {
            self.composer.set(String::new(), w, cx);
            self.accept_offer(i, w, cx);
            return true;
        }
        if let Some(task) = &mut self.task
            && task.active()
        {
            if line.is_empty() {
                task.accept(false);
            }
            return true;
        }
        if !line.is_empty() {
            self.task = None;
        }
        false
    }
    fn learned_action(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let Some(sheet) = self.task.as_mut().map(|v| &mut v.sheet) else {
            return false;
        };
        if sheet.completed != Some(true) || sheet.learned.is_none() {
            return false;
        }
        let verb = match key {
            "g" | "G" => "global",
            "f" | "F" => "forget",
            "tab" | "Tab" => "reword",
            _ => return false,
        };
        let h = sheet.learned.take().unwrap();
        cx.emit(PaneEvent::Habit(verb, h));
        cx.notify();
        true
    }
    pub fn task_key(&mut self, k: &Keystroke, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let m = k.modifiers;
        let ctrl = m.control || cfg!(target_os = "macos") && m.platform;
        let key = k.key.as_str();
        if !ctrl
            && !m.alt
            && self.composer.input.read(cx).value().is_empty()
            && self.learned_action(key, cx)
        {
            return true;
        }
        if self.pending_delete.is_some() && key == "escape" {
            self.pending_delete = None;
            self.composer.set(String::new(), w, cx);
            return true;
        }
        if self.editing_plan.is_some() && key == "escape" {
            self.offers.clear();
            self.editing_plan = None;
            self.composer.set(String::new(), w, cx);
            return true;
        }
        if let Some(v) = self.task.as_mut()
            && v.editing_patch
        {
            if key == "escape" {
                v.editing_patch = false;
                self.composer.set(String::new(), w, cx);
                self.composer.message = Some("Waiting for you above".into());
                cx.notify();
                return true;
            }
            return false;
        }
        if key == "tab"
            && self.task.as_ref().is_some_and(|v| {
                v.sheet.patch
                    || v.sheet.edit.is_some() && v.sheet.completed == Some(false)
                    || v.sheet.written && v.sheet.question.as_ref().is_some_and(|q| q.preview)
            })
        {
            self.edit_written(w, cx);
            return true;
        }
        let Some(v) = self.task.as_mut() else {
            return false;
        };
        let empty = self.composer.input.read(cx).value().is_empty();
        let waiting = v.sheet.question.is_some();
        if waiting
            && empty
            && v.sheet.patch
            && v.sheet.another_patch
            && key == "r"
            && !ctrl
            && !m.alt
        {
            v.answer(Command::Another);
            cx.notify();
            return true;
        }
        if key == "enter" && v.sheet.question.as_ref().is_some_and(|q| q.input) {
            return false;
        }
        if !v.active() {
            if empty && key == "enter" && !m.shift && v.sheet.needs_model {
                cx.emit(PaneEvent::Models("/model".into()));
            } else if empty && m.alt && key == "u" && v.sheet.undo {
                v.answer(Command::Undo);
            } else if empty && m.alt && key == "v" && !v.sheet.needs_model {
                v.expanded = !v.expanded;
            } else if key == "escape" {
                self.task = None;
            } else {
                return false;
            }
        } else if empty
            && waiting
            && key == "e"
            && !ctrl
            && !m.alt
            && v.sheet.question.as_ref().is_some_and(|q| q.preview)
        {
            v.editing = !v.editing;
        } else if v.editing && matches!(key, "space" | "up" | "down" | "escape") {
            match key {
                "up" => v.cursor = v.cursor.saturating_sub(1),
                "down" => v.cursor = (v.cursor + 1).min(v.sheet.rows.len().saturating_sub(1)),
                "escape" => v.editing = false,
                _ => v.toggle_stop(v.cursor),
            }
        } else if key == "escape" || ctrl && key == "c" {
            v.answer(if waiting && key == "escape" {
                Command::No
            } else {
                Command::Cancel
            });
        } else if ctrl && key == "." {
            let _ = v.send.try_send(if v.sheet.paused {
                Command::Resume
            } else {
                Command::Pause
            });
        } else if waiting && key == "enter" && !m.shift {
            if empty {
                v.accept(ctrl);
            }
        } else if empty
            && waiting
            && key == "s"
            && !ctrl
            && !m.alt
            && v.sheet.question.as_ref().is_some_and(|q| q.preview)
        {
            v.answer(Command::Single);
        } else if empty && v.choosing_space() && key == "space" {
            v.expanded = !v.expanded;
        } else if empty
            && waiting
            && !v.checks.is_empty()
            && (matches!(key, "space" | "up" | "down") || key == "x" && !ctrl && !m.alt)
        {
            match key {
                "up" => v.cursor = v.cursor.saturating_sub(1),
                "down" => v.cursor = (v.cursor + 1).min(v.checks.len() - 1),
                _ => v.checks[v.cursor] = !v.checks[v.cursor],
            }
        } else if m.alt && key == "v" {
            v.expanded = !v.expanded;
        } else {
            if !waiting && !v.sheet.paused && !ctrl && !m.alt && k.key_char.is_some() {
                let _ = v.send.try_send(Command::Pause);
            }
            return false;
        }
        cx.emit(PaneEvent::State);
        cx.notify();
        true
    }
}
fn space_label(bytes: u64) -> String {
    if bytes >= 1_000_000_000 {
        format!("{:.1} GB", bytes as f64 / 1e9)
    } else {
        format!("{:.1} MB", bytes as f64 / 1e6)
    }
}
pub(super) fn risk_label(r: Risk, t: Theme) -> (String, u32) {
    let mut label = r.level.label().to_owned();
    let mut color = match r.level {
        Level::R => t.faint,
        Level::C => t.warning,
        _ => t.hard,
    };
    if r.network {
        if r.level < Level::H {
            label = "Leaves this machine".into();
            color = t.leaves;
        } else {
            label.push_str(" · network");
        }
    }
    if r.admin {
        label.push_str(" · needs admin");
    }
    (label, color)
}
impl RunView {
    fn spoken_question(&self, q: &runner::Question, t: Theme) -> String {
        if self.sheet.paused {
            return "Paused. Control period to hand back.".into();
        }
        if let Some(item) = q.choices.get(self.cursor) {
            let checked = if self.checks[self.cursor] {
                "selected"
            } else {
                "not selected"
            };
            let keys = if self.choosing_space() {
                "X to toggle. Control Enter to review selected items."
            } else {
                "Space to toggle. Enter to use selection."
            };
            return format!(
                "{}. {} of {}. {}. {}. {}. {}. {checked}. Up or down to move. {keys} Escape to decline.",
                q.text,
                self.cursor + 1,
                q.choices.len(),
                item.group,
                item.label,
                item.detail,
                item.after
            );
        }
        if q.preview {
            let mut plan = Vec::new();
            for (i, row) in self.rows() {
                if self.editing && i != self.cursor {
                    continue;
                }
                let pause = if row.asks || self.review.contains(&i) {
                    ", asks first"
                } else {
                    ""
                };
                if plan.is_empty()
                    && !self.editing
                    && !row.title.eq_ignore_ascii_case(&self.sheet.line)
                {
                    plan.push(self.sheet.line.clone());
                }
                plan.push(format!(
                    "{}, {}{pause}",
                    row.title,
                    risk_label(row.risk, t).0
                ));
            }
            if plan.is_empty() {
                plan.push(self.sheet.line.clone());
            }
            plan.push(if self.editing {
                "Space to toggle a stop. Escape to go back.".into()
            } else {
                "Enter to run. Escape to cancel.".into()
            });
            return plan.join(". ");
        }
        let action = if q.input {
            "Type a reply and press Enter."
        } else if q.risk.level == Level::H {
            "Control Enter to confirm."
        } else {
            "Enter to confirm."
        };
        format!(
            "{}. {} {}. {action} Escape to decline.",
            risk_label(q.risk, t).0,
            q.text,
            q.target
        )
    }

    pub fn view(
        &self,
        t: Theme,
        height: f32,
        width: f32,
        reader: &mut Reader,
        cx: &Context<Shell>,
    ) -> impl IntoElement + use<> {
        let s = &self.sheet;
        let scale = (t.font / 13.).max(1.);
        let wide = width >= (if self.choosing_space() { 880. } else { 720. }) * scale.sqrt();
        let q = s.question.as_ref();
        let choose = q.is_some_and(|q| !q.choices.is_empty());
        let disk = self.choosing_space();
        let button = |label: &str, key: &'static str, primary: bool, hard: bool| {
            div()
                .id(key)
                .role(gpui::Role::Button)
                .aria_label(format!("{label} {key}"))
                .h(px((t.line + 7.).max(28.)))
                .whitespace_nowrap()
                .px(px(10.))
                .rounded(px(6.))
                .flex()
                .items_center()
                .gap(px(8.))
                .border_1()
                .border_color(rgb(if hard {
                    t.hard
                } else if primary {
                    t.colors.cursor
                } else {
                    t.strong
                }))
                .when(primary && !hard, |v| {
                    v.bg(rgb(t.colors.cursor)).text_color(rgb(t.ink))
                })
                .when(hard, |v| v.text_color(rgb(t.hard)))
                .cursor_pointer()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(label.to_owned()),
                )
                .child(
                    div()
                        .font_family("Lilex")
                        .text_size(px(t.small))
                        .text_color(rgb(if primary && !hard { t.ink } else { t.muted }))
                        .child(key),
                )
                .on_click(cx.listener(move |this, _, w, cx| {
                    if this.learned_action(key, cx) {
                        return;
                    }
                    if key == "Tab" {
                        this.edit_written(w, cx);
                        return;
                    }
                    if key == "Enter" && this.task.as_ref().is_some_and(|v| v.sheet.needs_model) {
                        cx.emit(PaneEvent::Models("/model".into()));
                        return;
                    }
                    if key == "Enter"
                        && this
                            .task
                            .as_ref()
                            .and_then(|v| v.sheet.question.as_ref())
                            .is_some_and(|q| q.input)
                    {
                        let value = this.composer.input.read(cx).value();
                        this.handle_submit(&value, w, cx);
                        return;
                    }
                    let Some(view) = &mut this.task else { return };
                    match key {
                        "Alt V" | "Space" => view.expanded = !view.expanded,
                        "Alt U" => view.answer(Command::Undo),
                        "R" => view.answer(Command::Another),
                        "S" => {
                            view.editing = false;
                            view.answer(Command::Single)
                        }
                        "E" => view.editing = !view.editing,
                        "Esc" if view.editing => view.editing = false,
                        "Esc" => view.answer(if view.sheet.question.is_some() {
                            Command::No
                        } else {
                            Command::Cancel
                        }),
                        "Ctrl ." => view.answer(Command::Resume),
                        "Ctrl Enter" => {
                            this.composer.message = Some("Press Ctrl Enter to confirm".into())
                        }
                        _ => view.accept(false),
                    }
                    cx.emit(PaneEvent::State);
                    cx.notify();
                }))
        };
        let mut actions = div().flex().flex_wrap().items_center().gap(px(8.));
        if s.paused {
            actions = actions.child(button("Hand back", "Ctrl .", true, false));
        } else if disk {
            actions = actions
                .child(button(
                    &format!("Review {}", space_label(self.selected_bytes())),
                    "Ctrl Enter",
                    false,
                    true,
                ))
                .child(button(
                    if self.expanded {
                        "Collapse paths"
                    } else {
                        "Show every path"
                    },
                    "Space",
                    false,
                    false,
                ));
        } else if let Some(q) = q {
            let hard = q.risk.level == Level::H;
            let label = if s.patch {
                "Apply this change"
            } else if q.risk.network && (s.line == "/fix" || s.line.starts_with("/explain")) {
                "Send once"
            } else if q.preview && s.written {
                "Run"
            } else if q.input {
                "Continue"
            } else if q.preview {
                "Run, stop where marked"
            } else if choose {
                "Use selection"
            } else if hard {
                "Confirm"
            } else {
                "Yes"
            };
            actions = actions.child(button(
                label,
                if hard { "Ctrl Enter" } else { "Enter" },
                true,
                hard,
            ));
            if s.patch {
                actions = actions
                    .child(button("Edit it", "Tab", false, false))
                    .when(s.another_patch, |d| {
                        d.child(button("Ask for another", "R", false, false))
                    });
            } else if q.preview && s.written {
                actions = actions.child(button("Edit", "Tab", false, false));
            } else if q.preview {
                actions = actions
                    .child(button("One step at a time", "S", false, false))
                    .child(button(
                        if self.editing {
                            "Finish editing"
                        } else {
                            "Edit steps"
                        },
                        "E",
                        false,
                        false,
                    ));
            }
        }
        if s.needs_model {
            actions = actions.child(button("Choose a model", "Enter", true, false));
        } else if s.edit.is_some() && s.completed == Some(false) {
            actions = actions.child(button("Edit", "Tab", true, false));
        } else if !s.patch
            && !s.source.starts_with("Asking ")
            && !disk
            && !q.is_some_and(|v| v.preview)
        {
            actions = actions.child(button(
                if self.expanded {
                    "Hide details"
                } else {
                    "Show steps"
                },
                "Alt V",
                false,
                false,
            ));
        }
        if s.undo {
            actions = actions.child(button("Put it back", "Alt U", false, false));
        }
        if self.active() {
            actions = actions.child(div().flex_1()).child(button(
                if self.editing {
                    "Back"
                } else if q.is_some_and(|q| !q.preview) {
                    "No"
                } else {
                    if s.source.starts_with("Asking ") {
                        "Stop"
                    } else {
                        "Cancel"
                    }
                },
                "Esc",
                false,
                false,
            ));
        }
        let summary = if s.needs_model {
            "No command ran".to_owned()
        } else if s.source.starts_with("Asking ") {
            format!("{} · {} s", s.source, s.elapsed.as_secs())
        } else if !s.source.is_empty() {
            s.source.clone()
        } else if self.active() {
            format!("{} · no model used", s.title)
        } else {
            format!(
                "{} steps in {:.1} s",
                s.rows.iter().filter(|r| r.state == State::Passed).count(),
                s.elapsed.as_secs_f32()
            )
        };
        let mut body = div()
            .id("run-sheet")
            .role(gpui::Role::Group)
            .aria_label("Run sheet")
            .when_some(q.filter(|_| reader.connected), |d, q| {
                let text = self.spoken_question(q, t);
                if reader.speak {
                    reader.question = Some(text.clone());
                }
                d.aria_description(text)
            })
            .w_full()
            .flex_none()
            .h(px(height))
            .overflow_y_scroll()
            .px(px(if wide { 24. } else { 16. }))
            .py(px(8.))
            .font_family("SUSE")
            .text_size(px(t.font))
            .text_color(rgb(t.colors.foreground))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .mb(px(8.))
                    .child(
                        svg()
                            .path(if t.light {
                                "skill-light.svg"
                            } else {
                                "skill.svg"
                            })
                            .size(px(16.))
                            .text_color(rgb(t.colors.cursor)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(s.line.clone()),
                    )
                    .when(wide, |d| {
                        d.child(
                            div()
                                .text_color(rgb(t.faint))
                                .text_size(px(t.small))
                                .child(summary),
                        )
                    }),
            );
        if s.source.starts_with("Asking ") && s.question.is_none() {
            return body.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child("Working on this computer")
                    .child(actions),
            );
        }
        if self.active() || self.expanded {
            let count = self.rows().count();
            let input = q.is_some_and(|q| q.input);
            let stops = self.rows().filter(|(_, r)| r.asks).count()
                + self.review.iter().filter(|i| !s.rows[**i].asks).count();
            let space = s.free.filter(|_| disk);
            let estimate = space.map(|free| {
                let selected = self.selected_bytes();
                format!(
                    "About {:.1} GB free after this",
                    free.saturating_add(selected) as f64 / 1e9
                )
            });
            let mut card = div()
                .w_full()
                .rounded(px(8.))
                .bg(rgb(t.raised))
                .border_1()
                .border_color(rgb(t.soft))
                .overflow_hidden()
                .child(
                    div()
                        .flex()
                        .px(px(16.))
                        .items_center()
                        .gap(px(12.))
                        .min_h(px(44_f32.max(t.line + 10.)))
                        .border_b_1()
                        .border_color(rgb(t.soft))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(if s.patch {
                            "Check the change".into()
                        } else if s.written {
                            "Command preview".into()
                        } else if input {
                            "One detail needed".into()
                        } else if let Some(free) = space {
                            format!("{:.1} GB free now", free as f64 / 1e9)
                        } else if choose {
                            "Choose what to include".to_owned()
                        } else if count == 1 {
                            "1 step".to_owned()
                        } else {
                            format!("{count} steps")
                        }))
                        .child(div().truncate().text_color(rgb(t.muted)).child(if input {
                            "Type your answer below".into()
                        } else if let Some(estimate) = estimate {
                            estimate
                        } else if self.editing {
                            "Click a step or press Space to add a stop. Required checks stay on."
                                .into()
                        } else if choose {
                            "Space toggles a row".to_owned()
                        } else if stops == 0 {
                            "Runs after your approval".into()
                        } else if count == 1 {
                            "Asks first".into()
                        } else {
                            format!("Stops for you at {stops} of them")
                        })),
                );
            if let Some(q) = q.filter(|_| choose) {
                let mut last = "";
                for (i, item) in q.choices.iter().enumerate() {
                    if last != item.group {
                        last = &item.group;
                        let selected = q
                            .choices
                            .iter()
                            .zip(&self.checks)
                            .skip(i)
                            .take_while(|(v, _)| v.group == item.group)
                            .filter(|(_, picked)| **picked)
                            .count();
                        let note = if selected == 0 {
                            "Nothing picked. Look before you choose".into()
                        } else if item.checked
                            && q.choices
                                .iter()
                                .zip(&self.checks)
                                .filter(|(v, _)| v.group == item.group)
                                .all(|(v, c)| v.checked == *c)
                        {
                            "Picked for you".into()
                        } else {
                            format!("{selected} selected")
                        };
                        card = card.child(
                            div()
                                .px(px(16.))
                                .pt(px(12.))
                                .pb(px(6.))
                                .when(i > 0, |d| {
                                    d.mt(px(6.)).border_t_1().border_color(rgb(t.soft))
                                })
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(item.group.clone()),
                                )
                                .when(disk, |d| {
                                    d.child(
                                        div()
                                            .text_color(rgb(t.muted))
                                            .text_size(px(t.small))
                                            .child(note),
                                    )
                                }),
                        );
                    }
                    card = card.child(
                        div()
                            .id(("choice", i))
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .min_h(px(36.))
                            .px(px(16.))
                            .when(i == self.cursor, |d| d.bg(rgb(t.hover)))
                            .cursor_pointer()
                            .child(
                                div()
                                    .size(px(14.))
                                    .border_1()
                                    .border_color(rgb(t.strong))
                                    .rounded(px(3.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .when(self.checks[i], |d| {
                                        d.bg(rgb(t.colors.cursor)).child(
                                            svg()
                                                .path("check.svg")
                                                .size(px(10.))
                                                .text_color(rgb(t.ink)),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .gap(px(12.))
                                    .when(!wide, |d| d.flex_col().gap(px(2.)).py(px(6.)))
                                    .child(
                                        div()
                                            .when(wide && disk, |d| d.w(px(257.)))
                                            .child(item.label.clone()),
                                    )
                                    .when(disk, |d| {
                                        d.child(
                                            div()
                                                .font_family("Lilex")
                                                .text_color(rgb(t.muted))
                                                .text_size(px(t.small))
                                                .when(wide, |v| v.flex_1().min_w_0())
                                                .when(!self.expanded, |v| v.truncate())
                                                .child(item.detail.clone()),
                                        )
                                        .child(
                                            div()
                                                .when(wide, |v| v.w(px(84.)).text_right())
                                                .font_family("Lilex")
                                                .child(space_label(item.bytes)),
                                        )
                                        .child(
                                            div()
                                                .when(wide, |v| v.w(px(182.)).text_right())
                                                .text_color(rgb(if item.extra_confirmation {
                                                    t.hard
                                                } else {
                                                    t.faint
                                                }))
                                                .text_size(px(t.small))
                                                .child(item.after.clone()),
                                        )
                                    }),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(v) = &mut this.task
                                    && let Some(checked) = v.checks.get_mut(i)
                                {
                                    *checked = !*checked;
                                    v.cursor = i;
                                    cx.notify();
                                }
                            })),
                    );
                }
            } else {
                for (i, row) in self.rows() {
                    let asks = row.asks || self.review.contains(&i);
                    let (label, color) = risk_label(row.risk, t);
                    let (state, tone) = match row.state {
                        State::Failed => ("stopped", t.hard),
                        State::Passed => ("done", t.colors.cursor),
                        State::Skipped => ("skipped", t.faint),
                        State::Running => ("now", t.colors.cursor),
                        State::Pending if asks => ("asks first", t.warning),
                        _ => ("waiting", t.faint),
                    };
                    let glyph = if row.state == State::Passed {
                        "check.svg"
                    } else if asks {
                        "hand.svg"
                    } else {
                        "right.svg"
                    };
                    card = card.child(
                        div()
                            .id(("step", i))
                            .role(gpui::Role::Group)
                            .aria_label(format!("{} · {label} · {state}", row.title))
                            .aria_description(row.detail.clone())
                            .when(self.editing && self.cursor == i, |v| v.bg(rgb(t.hover)))
                            .when(
                                self.editing && !row.asks && row.state == State::Pending,
                                |v| {
                                    v.cursor_pointer().on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            if let Some(view) = &mut this.task {
                                                view.toggle_stop(i);
                                                view.cursor = i;
                                                cx.notify();
                                            }
                                        },
                                    ))
                                },
                            )
                            .px(px(16.))
                            .min_h(px(36.))
                            .py(px(6.))
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(svg().path(glyph).size(px(14.)).text_color(rgb(tone)))
                            .child(
                                div()
                                    .when(wide && !s.written, |d| d.w(px(258. * scale.sqrt())))
                                    .when(!wide || s.written, |d| d.flex_1())
                                    .when(s.written, |d| {
                                        d.font_family("Lilex").font_weight(FontWeight::SEMIBOLD)
                                    })
                                    .child(row.title.clone()),
                            )
                            .when(!s.written && (wide || self.expanded), |d| {
                                d.child(
                                    div()
                                        .flex_1()
                                        .text_size(px(t.small))
                                        .font_family("Lilex")
                                        .text_color(rgb(t.muted))
                                        .when(!self.expanded, |v| v.truncate())
                                        .child(row.detail.clone()),
                                )
                            })
                            .child(
                                div()
                                    .w(px(if wide { 158. * scale } else { 96. * scale }))
                                    .text_size(px(t.small))
                                    .text_color(rgb(color))
                                    .flex()
                                    .gap(px(5.))
                                    .items_center()
                                    .when(row.risk.level != Level::R || row.risk.network, |v| {
                                        let icon = if row.risk.level >= Level::H {
                                            "warning.svg"
                                        } else if row.risk.network {
                                            "network.svg"
                                        } else {
                                            "pencil.svg"
                                        };
                                        v.child(
                                            svg().path(icon).size(px(12.)).text_color(rgb(color)),
                                        )
                                    })
                                    .child(label),
                            )
                            .when(wide, |v| {
                                v.child(
                                    div()
                                        .w(px(66. * scale))
                                        .text_right()
                                        .text_size(px(t.small))
                                        .text_color(rgb(t.faint))
                                        .child(state),
                                )
                            }),
                    );
                }
            }
            if let Some(q) = q.filter(|_| s.patch) {
                let mut diff = div()
                    .id("patch")
                    .max_h(px(180.))
                    .overflow_y_scroll()
                    .font_family("Lilex")
                    .text_size(px(t.small));
                for line in q.target.lines().skip(2) {
                    let color = if line.starts_with('+') {
                        t.colors.cursor
                    } else if line.starts_with('-') {
                        t.hard
                    } else {
                        t.muted
                    };
                    diff = diff.child(
                        div()
                            .px(px(16.))
                            .text_color(rgb(color))
                            .bg(gpui::rgba((color << 8) | 20))
                            .child(line.to_owned()),
                    );
                }
                card = card.child(diff).child(
                    div()
                        .px(px(16.))
                        .py(px(8.))
                        .text_size(px(t.small))
                        .text_color(rgb(t.muted))
                        .child(q.text.clone()),
                );
            } else if let Some(q) = q.filter(|q| !q.preview && !choose) {
                let (label, color) = risk_label(q.risk, t);
                card = card.child(
                    div()
                        .p(px(14.))
                        .bg(rgb(t.tint))
                        .child(div().text_color(rgb(color)).child(label))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(q.text.clone()),
                        )
                        .child(
                            div()
                                .font_family("Lilex")
                                .text_size(px(t.small))
                                .id("review-text")
                                .max_h(px(240.))
                                .overflow_y_scroll()
                                .child(q.target.clone()),
                        ),
                );
            }
            if !s.checks.is_empty() {
                card = card.child(
                    div()
                        .px(px(16.))
                        .py(px(8.))
                        .text_size(px(t.small))
                        .text_color(rgb(t.muted))
                        .child(s.checks.clone()),
                );
            }
            body = body.child(
                card.child(
                    div()
                        .border_t_1()
                        .border_color(rgb(t.soft))
                        .p(px(12.))
                        .child(actions),
                ),
            );
            if self.active() && !s.goal.is_empty() {
                let hint = if disk && !self.checks.contains(&true) {
                    "Use ↑ and ↓ to move. Press X to select something to review.".into()
                } else if disk {
                    "↑ and ↓ move. X toggles a row. Ctrl Enter reviews the targets. Plain Enter does nothing.".into()
                } else if q.is_some_and(|q| q.risk.level == Level::H) {
                    "Check the target above. Only Ctrl Enter confirms.".into()
                } else if choose {
                    "Use ↑ and ↓ to move. Space toggles a row.".into()
                } else {
                    format!("Finished when {}", s.goal)
                };
                body = body.child(
                    div()
                        .mt(px(8.))
                        .text_size(px(t.small))
                        .text_color(rgb(t.muted))
                        .child(hint),
                );
            }
        } else {
            body = body.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .items_center()
                    .when(s.completed == Some(true), |d| {
                        d.child(
                            svg()
                                .path("check.svg")
                                .size(px(14.))
                                .text_color(rgb(t.colors.cursor)),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .text_color(rgb(if s.completed == Some(true) {
                                t.colors.cursor
                            } else {
                                t.hard
                            }))
                            .child(s.message.clone()),
                    )
                    .child(actions),
            );
        }
        if s.completed == Some(true)
            && let Some(h) = &s.learned
        {
            let (votes, _) = h.totals();
            let path = burl_core::taste::topic(&h.swap).unwrap_or("other");
            body = body.child(
                div()
                    .mt(px(14.))
                    .bg(rgb(t.tint))
                    .p(px(16.))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("Learned · {}", h.note)),
                    )
                    .child(div().my(px(10.)).text_color(rgb(t.muted)).child(format!(
                        "{votes} successful choices in this project. Saved to .burl/taste/{path}.md"
                    )))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(10.))
                            .child(button("Use it everywhere", "G", false, false))
                            .child(button("Reword", "Tab", false, false))
                            .child(button("Forget it", "F", false, false)),
                    ),
            );
        }
        if self.expanded && s.completed.is_some() {
            body = body.child(s.message.clone());
        }
        if !s.output.is_empty() {
            body = body.child(
                div()
                    .text_color(rgb(t.muted))
                    .font_family("Lilex")
                    .child(s.output.clone()),
            );
        }
        body
    }
}

#[test]
fn cleanup_requires_review_before_confirmation() {
    let (send, replies) = async_channel::unbounded();
    let mut question = runner::Question {
        input: false,
        preview: false,
        risk: Risk::default(),
        target: String::new(),
        text: "Choose what to clear".into(),
        choices: vec![runner::Choice {
            group: "Your files".into(),
            label: "Recycle Bin".into(),
            bytes: 2_400_000_000,
            checked: false,
            detail: "3 items".into(),
            after: "Cannot be brought back".into(),
            extra_confirmation: true,
        }],
    };
    let sheet = Sheet {
        free: Some(42),
        question: Some(question.clone()),
        ..Sheet::default()
    };
    let mut view = RunView::new(sheet, send);
    let speech =
        |view: &RunView| view.spoken_question(view.sheet.question.as_ref().unwrap(), Theme::load());
    let initial = speech(&view);
    assert!(
        initial.contains("Recycle Bin")
            && initial.contains("not selected")
            && initial.contains("Control Enter to review")
    );
    view.accept(true);
    assert!(replies.is_empty());
    view.checks[0] = true;
    assert!(!speech(&view).contains("not selected"));
    assert_eq!(space_label(view.selected_bytes()), "2.4 GB");
    view.accept(false);
    assert!(replies.is_empty());
    view.accept(true);
    assert!(matches!(replies.try_recv(), Ok(Command::Pick(items)) if items == [0]));
    assert!(replies.is_empty());
    question.choices.clear();
    question.risk.level = Level::H;
    view.receive(Sheet {
        question: Some(question),
        ..Sheet::default()
    });
    assert!(speech(&view).contains("Control Enter to confirm"));
    view.accept(false);
    assert!(replies.is_empty());
    view.accept(true);
    assert!(matches!(replies.try_recv(), Ok(Command::ConfirmHard)));
}
