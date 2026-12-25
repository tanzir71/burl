use super::{Shell, composer, timeline::Action};
use burl_core::InputMode;
use gpui::{ClipboardItem, Context, Keystroke, Window, prelude::*};
use gpui_base::input::InputEvent;
use std::sync::Arc;

impl Shell {
    pub fn more(&self, cx: &mut Context<Self>) {
        if self.before > 0 && !self.loading && self.blocks.at_start(self.theme.line, self.height) {
            cx.emit(super::PaneEvent::More);
        }
    }
    pub fn focus(&self, w: &mut Window, cx: &mut gpui::App) {
        if self.direct || self.frame.modes.alternate {
            w.focus(&self.focus, cx);
        } else {
            self.composer.focus(w, cx);
        }
    }
    pub fn prompt(&mut self, folder: String, w: &mut Window, cx: &mut Context<Self>) {
        self.hooked = true;
        self.direct = false;
        self.running = None;
        self.submitting = false;
        self.pending_paste = None;
        self.composer.folder = folder.clone();
        if self.active.get() {
            self.composer.focus(w, cx);
        }
        if let Some(line) = self.queued.take()
            && self.composer.input.read(cx).value().as_ref() == line
        {
            self.submit(line, cx);
        }
        self.revision += 1;
        let revision = self.revision;
        let work = cx.background_spawn(async move { composer::repository(&folder) });
        cx.spawn(async move |this, cx| {
            let status = work.await;
            let _ = this.update(cx, |this, cx| {
                if this.revision == revision {
                    this.composer.repo = status;
                    cx.emit(super::PaneEvent::State);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn input_event(&mut self, event: &InputEvent, w: &mut Window, cx: &mut Context<Self>) {
        match event {
            InputEvent::Change => {
                self.queued = None;
                self.composer.changed();
                cx.emit(super::PaneEvent::Typing);
                if self.pending_delete.is_some() {
                    self.composer.message =
                        Some("Protected target. Type delete to continue or press Esc.".into());
                }
                self.blocks.selection = None;
                if let Some((i, _)) = self.composer.filter {
                    self.blocks.entries[i].filter(&self.composer.input.read(cx).value());
                    self.blocks.select(i, self.theme.line, self.height);
                }
            }
            InputEvent::PressEnter { shift: false, .. } => {
                if self.composer.filter.is_some() {
                    self.end_filter(false, w, cx);
                } else if self.running.is_some() {
                    self.composer.message = Some("Wait for the program or use Ctrl .".into());
                } else if !self.submitting {
                    let line = self.composer.input.read(cx).value();
                    if self.handle_submit(&line, w, cx) {
                        return;
                    }
                    match self.composer.mode(&line) {
                        InputMode::Empty => {}
                        InputMode::Request | InputMode::Slash => {
                            self.request(line.to_string(), None, w, cx)
                        }
                        _ => self.submit(line.to_string(), cx),
                    }
                }
            }
            InputEvent::Focus => self.direct = false,
            _ => {}
        }
        cx.notify();
    }
    pub fn submit(&mut self, cmd: String, cx: &mut Context<Self>) {
        if self.starting {
            self.queued = Some(cmd);
            return;
        }
        if self.running.is_none() && self.hooked && !self.submitting && !cmd.trim().is_empty() {
            self.submitting = true;
            let cwd = self.composer.folder.clone();
            let job = cx.background_spawn(async move {
                let warning = burl_harness::runner::typed_warning(&cmd, &cwd);
                (cmd, warning)
            });
            cx.spawn(async move|this,cx|{
                let (cmd,warning)=job.await;
                let _=this.update(cx,|this,cx|{
                    if warning{
                        this.pending_delete=Some(cmd);
                        this.submitting=false;
                        this.composer.message=Some("Protected target. Replace the command with delete to continue or press Esc.".into());
                    }else{this.session.submit(cmd);}
                    cx.emit(super::PaneEvent::View);
                    cx.notify();
                });
            }).detach();
            cx.notify();
        }
    }
    fn end_filter(&mut self, cancel: bool, w: &mut Window, cx: &mut Context<Self>) {
        if let Some((i, draft)) = self.composer.filter.take() {
            if cancel {
                self.blocks.entries[i].filter("");
            }
            self.composer.set(draft, w, cx);
            self.composer.input.update(cx, |input, cx| {
                input.set_placeholder("Type a command, or say what you want", w, cx)
            });
        }
    }
    pub fn block_action(
        &mut self,
        i: usize,
        action: Action,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if i >= self.blocks.entries.len() {
            return;
        }
        self.blocks.current = Some(i);
        let entry = &self.blocks.entries[i];
        match action {
            Action::Offer => self.accept_offer(i, w, cx),
            Action::Link => {
                cx.emit(super::PaneEvent::Snippet(self.blocks.excerpt(i)));
                return;
            }
            Action::Copy => {
                let text = entry.copy();
                cx.write_to_clipboard(ClipboardItem::new_string(if text.is_empty() {
                    entry.block.command.clone()
                } else {
                    text
                }));
                self.composer.message = Some("Copied".into());
            }
            Action::Again => {
                let cmd = entry.block.command.clone();
                self.end_filter(false, w, cx);
                self.submit(cmd, cx);
            }
            Action::Filter => {
                self.end_filter(false, w, cx);
                let draft = self.composer.input.read(cx).value().to_string();
                self.composer.filter = Some((i, draft));
                self.composer
                    .set(self.blocks.entries[i].query.clone(), w, cx);
                self.composer.input.update(cx, |input, cx| {
                    input.set_placeholder("Filter output", w, cx);
                    input.focus(w, cx);
                    input.select_all(w, cx);
                });
            }
            _ => self.blocks.toggle(i, action, self.theme.line, self.height),
        }
        cx.emit(super::PaneEvent::State);
        cx.notify();
    }

    fn complete(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(next) = self.composer.cycle.first().cloned() {
            self.composer.cycle.rotate_left(1);
            self.composer.set(next, w, cx);
            cx.notify();
            return;
        }
        let input = self.composer.input.read(cx);
        let line = input.value();
        let cursor = input.cursor();
        let prefix = line[..cursor].to_string();
        let programs = Arc::clone(&self.composer.programs);
        let folder = self.composer.folder.clone();
        let revision = self.revision;
        let work =
            cx.background_spawn(async move { composer::suggestions(&programs, &folder, &prefix) });
        cx.spawn_in(w, async move |this, cx| {
            let list = work.await;
            let _ = this.update_in(cx, |this, w, cx| {
                let c = &mut this.composer;
                let input = c.input.read(cx);
                if input.value() != line || input.cursor() != cursor || revision != this.revision {
                    return;
                }
                if let Some(first) = list.first() {
                    let n = first.len();
                    c.set(format!("{}{}", first, &line[cursor..]), w, cx);
                    c.input
                        .update(cx, |input, cx| input.set_selected_range(n..n, cx));
                    if cursor == line.len() && list.len() > 1 {
                        c.cycle = list;
                        c.cycle.rotate_left(1);
                    }
                } else {
                    c.message = Some("No completions".into());
                }
                cx.emit(super::PaneEvent::View);
                cx.notify();
            });
        })
        .detach();
    }

    /// Intercept only Burl shortcuts before gpui-base dispatches editor bindings.
    pub fn shortcut(&mut self, k: &Keystroke, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if (!self.hooked && !self.starting) || self.frame.modes.alternate {
            return false;
        }
        let m = k.modifiers;
        let ctrl = m.control || cfg!(target_os = "macos") && m.platform;
        let key = k.key.as_str();
        if self.task_key(k, w, cx) {
            return true;
        }
        if ctrl && key == "." && self.running.is_some() {
            self.direct = !self.direct;
            self.composer.message = None;
            if self.direct {
                w.focus(&self.focus, cx)
            } else {
                self.composer.focus(w, cx)
            }
            return true;
        }
        if self.direct {
            return false;
        }
        let input = self.composer.input.read(cx);
        if input.is_composing() {
            return false;
        }
        let line = input.value();
        let pos = input.cursor();
        if ctrl && key == "c" && input.selected_range().is_empty() {
            if let Some(text) = self.blocks.selected() {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
            } else {
                self.session.copy(!m.shift && !m.platform);
            }
            return true;
        }
        if key == "escape" && self.composer.filter.is_some() {
            self.end_filter(true, w, cx);
            return true;
        }
        if self.composer.filter.is_some() {
            return false;
        }
        if ctrl && key == "i" {
            self.queued = None;
            self.composer.message = None;
            self.composer.forced = Some(!matches!(
                self.composer.mode(&line),
                InputMode::Request | InputMode::Slash
            ));
            return true;
        }
        if self.running.is_none() {
            if ctrl && matches!(key, "up" | "down") {
                self.blocks
                    .step(key == "up", m.shift, self.theme.line, self.height);
                self.more(cx);
                return true;
            }
            if m.alt && !ctrl && !self.blocks.entries.is_empty() {
                let action = match key {
                    "a" => Action::Offer,
                    "c" => Action::Copy,
                    "k" => Action::Link,
                    "r" => Action::Again,
                    "b" => Action::Bookmark,
                    "l" => Action::Fold,
                    "m" => Action::More,
                    "f" => Action::Filter,
                    _ => return false,
                };
                let mut index = self.blocks.current.unwrap_or(self.blocks.entries.len() - 1);
                if matches!(action, Action::Link)
                    && let Some((i, _, _)) = self.blocks.selection
                {
                    index = i;
                }
                self.block_action(index, action, w, cx);
                return true;
            }
            if m.shift && matches!(key, "pageup" | "pagedown") {
                self.blocks.scroll(
                    if key == "pageup" {
                        self.height
                    } else {
                        -self.height
                    },
                    self.theme.line,
                    self.height,
                );
                self.more(cx);
                return true;
            }
        }
        if ctrl || m.shift || m.alt || m.platform || !input.selected_range().is_empty() {
            return false;
        }
        match key {
            "up" | "down"
                if (key == "up" && !line[..pos].contains('\n'))
                    || (key == "down" && !line[pos..].contains('\n')) =>
            {
                if let Some(s) = self.composer.history.walk(key == "up", &line) {
                    self.composer.cycle.clear();
                    self.composer.set(s, w, cx);
                }
            }
            "right" if pos == line.len() => {
                let Some(s) = self.composer.history.ghost(&line) else {
                    return false;
                };
                if matches!(
                    self.composer.mode(&line),
                    InputMode::Request | InputMode::Slash
                ) {
                    return false;
                }
                self.composer.set(format!("{line}{s}"), w, cx);
            }
            "tab" => self.complete(w, cx),
            _ => return false,
        }
        true
    }
}
