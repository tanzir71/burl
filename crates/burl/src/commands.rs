use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Dialog {
    Search,
    Palette,
    Rename(Id),
    GroupThread(Id),
    RenameGroup(Id),
    Find,
    Confirm(Id),
    Snippet(u64),
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Action {
    Settings,
    Skills,
    Models,
    Taste,
    Sync,
    Update,
    New,
    Away(Id),
    BringBack,
    Open(Id),
    Split(Axis),
    Focus(Id),
    Toggle,
    Show(Dialog),
    Pin(Id),
    Snooze(Id),
    CreateGroup(Id),
    JoinGroup(Id, Id),
    LeaveGroup(Id),
    ToggleGroup(Id),
    Jump(Id, usize),
    Cancel,
    Accept,
}
use Action::*;

impl Workspace {
    pub(super) fn action(&mut self, a: Action, w: &mut Window, cx: &mut Context<Self>) {
        let id = self.book.active;
        self.hover = None;
        self.card = None;
        if self.draft.is_some() {
            return;
        }
        match a {
            Update => {
                self.install_update(cx);
                cx.notify();
                return;
            }
            Taste | Sync => {
                self.open_models(if a == Taste { "/taste" } else { "/sync" }, w, cx);
                return;
            }
            Models => {
                self.open_models("/model", w, cx);
                return;
            }
            Skills => {
                self.open_skills(w, cx);
                return;
            }
            Settings => {
                self.activate(w, cx);
                self.draft = Some(self.preferences);
                return;
            }
            New => {
                self.book
                    .new_in_group(self.book.current().focused().folder.clone());
            }
            Away(n) => {
                if self.book.thread(n).busy() && self.dialog != Some(Dialog::Confirm(n)) {
                    return self.action(Show(Dialog::Confirm(n)), w, cx);
                }
                self.book.away(n, None);
                self.release_archived();
            }
            BringBack => {
                if let Some(n) = self.book.last_archived() {
                    self.book.open(n);
                }
            }
            Open(n) => self.book.open(n),
            Split(axis) => {
                self.book.split(axis);
            }
            Focus(n) => self.book.thread_mut(id).focus = n,
            Jump(n, i) => {
                self.book.thread_mut(id).focus = n;
                self.jump = Some((n, i));
                self.reveal(cx);
            }
            Toggle => {
                self.order = None;
                if f32::from(w.viewport_size().width) < 760. {
                    self.overlay = !self.overlay;
                    self.dialog = None;
                    self.active().update(cx, |s, cx| {
                        s.active.set(true);
                        s.focus(w, cx);
                    });
                    cx.notify();
                    return;
                }
                self.book.hide_list = !self.book.hide_list;
            }
            Pin(n) => {
                let t = self.book.thread_mut(n);
                t.pinned = !t.pinned;
            }
            Snooze(n) => self.book.away(n, Some(now() + 3600)),
            CreateGroup(n) => {
                self.book.set_group(n, &self.input.read(cx).value());
                self.order = None;
            }
            JoinGroup(n, member) => {
                let group = self.book.thread(member).tab_group.clone();
                self.book.set_group(n, &group);
                self.order = None;
            }
            LeaveGroup(n) => {
                self.book.set_group(n, "");
                self.order = None;
            }
            ToggleGroup(n) => {
                self.book.toggle_group(n);
                if self.dialog.is_none() {
                    self.save();
                    cx.notify();
                    return;
                }
            }
            Show(d) => {
                self.snippet = None;
                self.dialog = Some(d);
                self.hits.clear();
                self.choice = 0;
                self.active().read(cx).active.set(false);
                if matches!(d, Dialog::Snippet(_)) {
                    let focus = self.active().read(cx).focus.clone();
                    w.focus(&focus, cx);
                    cx.notify();
                    return;
                }
                let value = match d {
                    Dialog::Rename(n) => self.book.thread(n).title.clone(),
                    Dialog::RenameGroup(n) => self.book.thread(n).tab_group.clone(),
                    _ => String::new(),
                };
                self.input.update(cx, |field, cx| {
                    field.set_placeholder(
                        if matches!(d, Dialog::GroupThread(_)) {
                            "Find or create a group"
                        } else {
                            ""
                        },
                        w,
                        cx,
                    );
                    field.set_value(value, w, cx);
                    field.focus(w, cx);
                    field.select_all(w, cx);
                });
                self.find(cx);
                cx.notify();
                return;
            }
            Cancel => {}
            Accept => match self.dialog {
                Some(Dialog::Snippet(_)) => {
                    let Some(Ok(snippet)) = &self.snippet else {
                        return;
                    };
                    cx.write_to_clipboard(ClipboardItem::new_string(snippet.link()));
                    self.active().update(cx, |s, cx| {
                        s.composer.message = Some("Output link copied".into());
                        cx.notify();
                    });
                }
                Some(Dialog::Rename(n)) => {
                    self.book.thread_mut(n).rename(&self.input.read(cx).value())
                }
                Some(Dialog::RenameGroup(n)) => {
                    self.book.rename_group(n, &self.input.read(cx).value());
                    self.order = None;
                }
                Some(Dialog::Confirm(n)) => return self.action(Away(n), w, cx),
                _ => {
                    if let Some((_, _, action)) = self.results(cx).get(self.choice) {
                        return self.action(*action, w, cx);
                    } else {
                        return;
                    }
                }
            },
        }
        self.activate(w, cx);
    }

    pub(super) fn shortcut(
        &mut self,
        k: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.preferences_key(k, w, cx) {
            return true;
        }
        let key = k.key.as_str();
        if let Some(d) = self.dialog {
            if self.input.read(cx).is_composing() {
                return false;
            }
            match key {
                "escape" => self.action(Cancel, w, cx),
                "enter" => self.action(Accept, w, cx),
                "up" => self.choice = self.choice.saturating_sub(1),
                "down" => {
                    self.choice = (self.choice + 1).min(self.results(cx).len().saturating_sub(1))
                }
                _ => return matches!(d, Dialog::Confirm(_) | Dialog::Snippet(_)),
            }
            return true;
        }
        if self.model_key(k, w, cx) {
            return true;
        }
        if self.picker_key(k, w, cx) {
            return true;
        }
        let Some(mapped) = self.bindings.map(k) else {
            return false;
        };
        let key = mapped.key.as_str();
        let m = mapped.modifiers;
        let mac = cfg!(target_os = "macos") && m.platform;
        let ctrl = m.control || mac;
        if self.active().read(cx).frame.modes.alternate
            && ctrl
            && !m.shift
            && matches!(key, "b" | "f")
        {
            return false;
        }
        if let Some((n, _)) = self.card
            && m.alt
            && !ctrl
            && matches!(key, "e" | "p" | "s")
        {
            let a = match key {
                "e" if self.book.thread(n).archived.is_some() => Open(n),
                "e" => Away(n),
                "s" => Snooze(n),
                _ => Pin(n),
            };
            self.action(a, w, cx);
            return true;
        }
        let t = self.book.current();
        let a = match key {
            "+" | "=" | "-" if ctrl => {
                self.book.zoom_steps =
                    (self.book.zoom_steps + if key == "-" { -1 } else { 1 }).clamp(-2, 10);
                self.theme = Theme::appearance(self.theme.light).zoomed(self.book.zoom_steps);
                for pane in self.panes.values() {
                    pane.update(cx, |s, cx| {
                        s.theme = self.theme;
                        cx.notify();
                    });
                }
                self.save();
                return true;
            }
            "escape" if self.overlay => Toggle,
            "t" if ctrl && m.alt => BringBack,
            "t" if ctrl && (m.shift || mac) => New,
            "w" if ctrl && (m.shift || mac) => Away(t.id),
            "d" if ctrl && (m.shift || mac) => Split(Axis::Right),
            "e" if ctrl && m.shift => Split(Axis::Down),
            "u" if m.alt && m.shift && self.preferences.updates => Update,
            "k" if ctrl && m.shift => Skills,
            "m" if ctrl && m.shift => Models,
            "l" if ctrl && m.shift => Taste,
            "s" if ctrl && m.shift => Sync,
            "," if ctrl => Settings,
            "p" if ctrl && m.shift => Show(Dialog::Palette),
            "g" if ctrl && m.shift => Show(Dialog::GroupThread(t.id)),
            "b" if ctrl && !m.alt => Toggle,
            "f" if ctrl && !m.alt => Show(Dialog::Find),
            "left" | "right" | "up" | "down" if ctrl && m.alt => {
                let Some(next) = t.tree.neighbor(t.focus, key) else {
                    return true;
                };
                Focus(next)
            }
            "pageup" | "pagedown" if ctrl => {
                let ids = self.book.visible();
                let at = ids.iter().position(|i| *i == t.id).unwrap_or(0);
                let delta = if key == "pageup" { ids.len() - 1 } else { 1 };
                Open(ids[(at + delta) % ids.len()])
            }
            "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" if ctrl => {
                let n = usize::from(key.as_bytes()[0] - b'1');
                let Some(id) = self.book.visible().get(n).copied() else {
                    return true;
                };
                Open(id)
            }
            _ => {
                return self.active().update(cx, |s, cx| {
                    let handled = s.shortcut(mapped, w, cx);
                    if handled {
                        cx.notify();
                    }
                    handled
                });
            }
        };
        self.action(a, w, cx);
        true
    }

    // Scan one page at a time off the UI thread. A new query cancels the old
    // search between pages, keeping writes and active scrolls responsive.
    pub(super) fn find(&mut self, cx: &mut Context<Self>) {
        self.search_id += 1;
        if self.dialog != Some(Dialog::Find) {
            return;
        }
        self.hits.clear();
        let token = self.search_id;
        let query = self.input.read(cx).value().trim().to_lowercase();
        let store = self.store.clone();
        let mut sources = Vec::new();
        for pane in &self.book.current().panes {
            let shell = self.panes[&pane.id].read(cx);
            let loaded = if store.is_none() {
                Some(burl_harness::history::Page {
                    before: shell.before,
                    blocks: shell
                        .blocks
                        .entries
                        .iter()
                        .map(|e| e.block.clone())
                        .collect(),
                })
            } else {
                None
            };
            sources.push((pane.id, loaded));
        }
        cx.spawn(async move |this, cx| {
            for (id, mut memory) in sources {
                let mut before = None;
                loop {
                    let page = if let Some(db) = &store {
                        let Ok(Ok(page)) = db.load(id, before).recv().await else {
                            break;
                        };
                        page
                    } else if let Some(page) = memory.take() {
                        page
                    } else {
                        break;
                    };
                    before = Some(page.before);
                    let q = query.clone();
                    let hits = cx
                        .background_executor()
                        .spawn(async move {
                            page.blocks
                                .iter()
                                .enumerate()
                                .rev()
                                .filter_map(|(i, b)| {
                                    let hit = if b.command.to_lowercase().contains(&q) {
                                        b.command.clone()
                                    } else {
                                        (0..b.output.rows.len())
                                            .map(|n| b.output.line(n))
                                            .find(|line| line.to_lowercase().contains(&q))?
                                    };
                                    Some((hit, b.command.clone(), Jump(id, page.before + i)))
                                })
                                .collect::<Vec<_>>()
                        })
                        .await;
                    if !this
                        .update(cx, |this, cx| {
                            if this.search_id != token || this.dialog != Some(Dialog::Find) {
                                return false;
                            }
                            this.hits.extend(hits);
                            cx.notify();
                            true
                        })
                        .unwrap_or(false)
                    {
                        return;
                    }
                    if before == Some(0) {
                        break;
                    }
                }
            }
        })
        .detach();
    }
    pub(super) fn reveal(&mut self, cx: &mut Context<Self>) {
        let Some((id, seq)) = self.jump else { return };
        let Some(entity) = self.panes.get(&id) else {
            self.jump = None;
            return;
        };
        let s = entity.read(cx);
        if s.loading {
            return;
        }
        if seq < s.before {
            if let Some(p) = self.book.current().panes.iter().find(|p| p.id == id) {
                self.load(p.clone(), Some(s.before), cx);
                return;
            }
        } else {
            entity.update(cx, |s, cx| {
                let index = seq - s.before;
                if index < s.blocks.entries.len() {
                    s.blocks.entries[index].folded = false;
                    s.blocks.select(index, s.theme.line, s.height);
                    cx.notify();
                }
            });
        }
        self.jump = None;
    }
    fn results(&self, cx: &App) -> Vec<(String, String, Action)> {
        let q = self.input.read(cx).value().trim().to_lowercase();
        let t = self.book.current();
        match self.dialog {
            Some(Dialog::Palette) => [
                ("New thread", "Ctrl Shift T", New),
                ("Skills", "Ctrl Shift K", Skills),
                ("Models", "Ctrl Shift M", Models),
                ("Taste", "Ctrl Shift L", Taste),
                ("Sync", "Ctrl Shift S", Sync),
                ("Settings", "Ctrl ,", Settings),
                ("Search threads", "", Show(Dialog::Search)),
                ("Rename thread", "", Show(Dialog::Rename(t.id))),
                (
                    "Group this thread",
                    "Ctrl Shift G",
                    Show(Dialog::GroupThread(t.id)),
                ),
                ("Rename group", "", Show(Dialog::RenameGroup(t.id))),
                ("Leave group", "", LeaveGroup(t.id)),
                (
                    if self.book.folded_groups.contains(&t.tab_group) {
                        "Expand group"
                    } else {
                        "Collapse group"
                    },
                    "",
                    ToggleGroup(t.id),
                ),
                ("Split right", "Ctrl Shift D", Split(Axis::Right)),
                ("Split down", "Ctrl Shift E", Split(Axis::Down)),
                ("Find in thread", "Ctrl F", Show(Dialog::Find)),
                ("Toggle thread list", "Ctrl B", Toggle),
                ("Put away", "Ctrl Shift W", Away(t.id)),
                ("Bring back", "Ctrl Alt T", BringBack),
                ("Snooze for an hour", "", Snooze(t.id)),
                (if t.pinned { "Unpin" } else { "Pin" }, "", Pin(t.id)),
            ]
            .into_iter()
            .filter(|(_, _, a)| {
                !t.tab_group.is_empty()
                    || !matches!(
                        a,
                        Show(Dialog::RenameGroup(_)) | LeaveGroup(_) | ToggleGroup(_)
                    )
            })
            .filter(|(label, _, _)| label.to_lowercase().contains(&q))
            .map(|(label, key, a)| (label.into(), key.into(), a))
            .collect(),
            Some(Dialog::Search) => self
                .book
                .order(&q)
                .into_iter()
                .map(|n| {
                    let thread = self.book.thread(n);
                    let mut detail = thread.project();
                    if !thread.tab_group.is_empty() {
                        detail = format!("{} · {detail}", thread.tab_group);
                    }
                    (thread.title.clone(), detail, Open(n))
                })
                .collect(),
            Some(Dialog::GroupThread(id)) => {
                let input = self.input.read(cx).value();
                let name = input.split_whitespace().collect::<Vec<_>>().join(" ");
                let current = &self.book.thread(id).tab_group;
                let groups = self.book.groups();
                let mut options = Vec::new();
                if !name.is_empty()
                    && name.chars().count() <= 48
                    && !groups.keys().any(|v| v.eq_ignore_ascii_case(&name))
                {
                    options.push((format!("Create “{name}”"), String::new(), CreateGroup(id)));
                }
                for (label, member) in groups {
                    if label.to_lowercase().contains(&q) {
                        let detail = if label == current {
                            "Current"
                        } else {
                            "Move here"
                        };
                        options.push((label.into(), detail.into(), JoinGroup(id, member)));
                    }
                }
                if !current.is_empty() && q.is_empty() {
                    options.push(("Leave group".into(), current.clone(), LeaveGroup(id)));
                }
                options
            }
            Some(Dialog::Find) => self.hits.clone(),
            _ => Vec::new(),
        }
    }

    pub(super) fn dialog_view(
        &self,
        d: Dialog,
        w: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = self.theme;
        let title = match d {
            Dialog::Rename(_) => "Rename thread".to_owned(),
            Dialog::GroupThread(_) => "Group this thread".into(),
            Dialog::RenameGroup(_) => "Rename group".into(),
            Dialog::Search => "Search threads".into(),
            Dialog::Find => "Find in this thread".into(),
            Dialog::Palette => "Command palette".into(),
            Dialog::Snippet(_) => "Review output link".into(),
            Dialog::Confirm(id) => format!(
                "Stop running programs and put away “{}”?",
                self.book.thread(id).title
            ),
        };
        let mut panel = div()
            .id("panel")
            .w(px(520.))
            .max_w_full()
            .p(px(14.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .occlude()
            .bg(rgb(t.raised))
            .border_1()
            .border_color(rgb(t.strong))
            .rounded(px(t.radius))
            .shadow_lg()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(title));
        let mut can_accept = true;
        if matches!(d, Dialog::Snippet(_)) {
            match &self.snippet {
                Some(Ok(snippet)) => {
                    panel = panel
                        .child(div().text_color(rgb(t.muted)).child("Anyone with the link can read this text. Check for secrets before copying."))
                        .child(div().id("snippet-preview")
                            .role(gpui::Role::Group)
                            .aria_label(snippet.text().to_owned())
                            .bg(rgb(t.sunken)).rounded(px(5.)).p(px(10.))
                            .font_family("Lilex").text_size(px(t.small)).line_height(px(t.line))
                            .max_h(px((f32::from(w.viewport_size().height) - 242.).clamp(60., 380.)))
                            .overflow_y_scroll()
                            .child(snippet.text().to_owned()))
                        .child(div().text_color(rgb(t.faint)).text_size(px(t.small)).child(
                            format!("{} bytes · Included in the link · No upload", snippet.text().len())));
                }
                result => {
                    can_accept = false;
                    panel = panel.child(match result {
                        Some(Err(message)) => *message,
                        _ => "Checking for sensitive text…",
                    });
                }
            }
        } else if !matches!(d, Dialog::Confirm(_)) {
            panel = panel.child(
                div()
                    .h(px(32.))
                    .line_height(px(21.))
                    .when(
                        matches!(d, Dialog::GroupThread(_) | Dialog::RenameGroup(_)),
                        |field| {
                            field
                                .bg(rgb(t.sunken))
                                .rounded(px(5.))
                                .px(px(8.))
                                .pt(px(4.))
                        },
                    )
                    .child(Input::new(&self.input)),
            );
            if !matches!(d, Dialog::Rename(_) | Dialog::RenameGroup(_)) {
                let results = self.results(cx);
                let count =
                    ((f32::from(w.viewport_size().height) - 200.) / 36.).clamp(1., 10.) as usize;
                let start = (self.choice + 1).saturating_sub(count);
                if results.is_empty() {
                    panel = panel.child(if matches!(d, Dialog::GroupThread(_)) {
                        "Type a group name of up to 48 characters"
                    } else {
                        "No matches"
                    });
                }
                for (i, (title, detail, action)) in
                    results.into_iter().enumerate().skip(start).take(count)
                {
                    panel = panel.child(
                        div()
                            .id(("option", i))
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .px(px(8.))
                            .h(px(30.))
                            .rounded(px(5.))
                            .cursor_pointer()
                            .when(i == self.choice, |v| v.bg(rgb(t.hover)))
                            .hover(move |v| v.bg(rgb(t.hover)))
                            .child(div().flex_1().truncate().child(title))
                            .child(
                                div()
                                    .max_w(px(180.))
                                    .truncate()
                                    .text_color(rgb(t.muted))
                                    .child(detail),
                            )
                            .on_click(
                                cx.listener(move |this, _, w, cx| this.action(action, w, cx)),
                            ),
                    );
                }
            }
        }
        let mut buttons = div().flex().items_center().gap(px(18.)).pt(px(6.));
        let accept = match d {
            Dialog::Rename(_) | Dialog::RenameGroup(_) => "Save",
            Dialog::GroupThread(_) => "Apply",
            Dialog::Confirm(_) => "Stop and put away",
            Dialog::Snippet(_) => "Copy link",
            _ => "Open",
        };
        for (name, key, a) in [(accept, "Enter", Accept), ("Cancel", "Esc", Cancel)] {
            if a == Accept && !can_accept {
                continue;
            }
            buttons = buttons.child(
                div()
                    .id(key)
                    .role(gpui::Role::Button)
                    .aria_label(format!("{name} {key}"))
                    .cursor_pointer()
                    .flex()
                    .gap(px(8.))
                    .child(name)
                    .child(
                        div()
                            .font_family("Lilex")
                            .text_color(rgb(t.faint))
                            .child(key),
                    )
                    .on_click(cx.listener(move |this, _, w, cx| this.action(a, w, cx))),
            );
        }
        div()
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .p(px(26.))
            .items_start()
            .occlude()
            .child(
                panel
                    .child(buttons)
                    .on_mouse_down_out(cx.listener(|this, _, w, cx| this.action(Cancel, w, cx))),
            )
    }
}
