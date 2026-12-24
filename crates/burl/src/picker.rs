use super::*;
use burl_core::{Programs, catalog::SKILLS, risk::Risk};
use serde_json::Value;

#[derive(Clone, Copy)]
enum Pick {
    Slash(&'static str),
    Skill(&'static Value),
}

impl Pick {
    fn name(self) -> &'static str {
        match self {
            Self::Slash(n) => n,
            Self::Skill(s) => s["id"].as_str().unwrap(),
        }
    }
    fn group(self) -> &'static str {
        match self {
            Self::Skill(s) if s["group"] == "chain" => "Chains",
            Self::Skill(_) => "Everyday",
            Self::Slash(n) => match n {
                "fix" | "skill" | "undo" | "explain" => "Do",
                "split" | "resume" | "context" | "compact" => "Session",
                "model" | "local" | "usage" => "Models",
                "trust" | "redact" => "Safety",
                _ => "Learning",
            },
        }
    }
    fn detail(self) -> &'static str {
        if let Self::Skill(s) = self {
            return s["title"].as_str().unwrap();
        }
        match self.name() {
            "fix" => "Work on the last error",
            "skill" => "Pick a ready-made chain",
            "undo" => "Put back what the last run changed",
            "split" => "Open a pane beside this one",
            "resume" => "Reopen a past session",
            "explain" => "Explain a command without running it",
            "context" => "See exactly what the model would read",
            "compact" => "Shorten old outputs",
            "model" => "Select a local model or connect OpenRouter",
            "local" => "Only use this computer",
            "taste" => "Review habits and saved skills",
            "learn" => "Teach a command preference",
            "forget" => "Select a habit to forget permanently",
            "memory" => "Review the facts for this project",
            "sync" => "Review global habits and skills before sync",
            "usage" => "See tokens, spend and remaining credit",
            "trust" => "See when Burl asks",
            "redact" => "Known secrets are hidden automatically",
            _ => "Not available in this version",
        }
    }
}

struct Menu {
    full: bool,
    selected: usize,
    rows: Vec<Pick>,
}
fn menu(line: &str, index: usize) -> Option<Menu> {
    let input = line.strip_prefix('/')?;
    if input.contains(['/', '\\', '\n', '\r']) {
        return None;
    }
    let full = input.starts_with("skill ");
    let query = input
        .strip_prefix("skill ")
        .unwrap_or(input)
        .trim()
        .to_lowercase();
    let mut rows = Vec::new();
    if !full {
        rows.extend(
            Programs::slash_commands()
                .filter(|name| name.starts_with(&query))
                .map(Pick::Slash),
        );
    }
    if full || !query.is_empty() {
        let mut skills: Vec<_> = SKILLS
            .iter()
            .filter(|s| {
                s["id"].as_str().unwrap().contains(&query)
                    || s["title"].as_str().unwrap().to_lowercase().contains(&query)
            })
            .map(Pick::Skill)
            .collect();
        skills.sort_by_key(|p| {
            (
                p.name() != query,
                p.group() != "Chains",
                p.name() != "free-port",
            )
        });
        if full || !rows.iter().any(|p| p.name() == query) {
            rows.extend(skills);
        }
    }
    if !full && rows.is_empty() {
        return None;
    }
    Some(Menu {
        full,
        selected: index.min(rows.len().saturating_sub(1)),
        rows,
    })
}
fn steps(skill: &Value) -> Vec<&Value> {
    match skill["steps"].as_array() {
        Some(steps) => steps.iter().filter(|s| s["hidden"] != true).collect(),
        None => vec![skill],
    }
}

impl Workspace {
    fn menu(&self, cx: &App) -> Option<Menu> {
        let pane = self.active();
        let shell = pane.read(cx);
        let c = &shell.composer;
        if shell.editing_plan.is_some()
            || self.models.page.is_some()
            || self.draft.is_some()
            || self.dialog.is_some()
            || shell.direct
            || shell.frame.modes.alternate
            || shell.pending_delete.is_some()
            || shell.submitting
            || shell.running.is_some()
            || shell.task.as_ref().is_some_and(run_sheet::RunView::active)
            || c.filter.is_some()
            || c.forced == Some(false)
            || c.input.read(cx).is_composing()
        {
            return None;
        }
        menu(&c.input.read(cx).value(), c.menu_index)
    }
    pub(super) fn open_skills(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.activate(w, cx);
        self.active().update(cx, |s, cx| {
            if s.direct
                || s.running.is_some()
                || s.submitting
                || s.pending_delete.is_some()
                || s.composer.filter.is_some()
                || s.task.as_ref().is_some_and(run_sheet::RunView::active)
            {
                s.composer.message = Some("Finish the current step first".into());
                return;
            }
            let text = s.composer.input.read(cx).value().to_string();
            if !text.starts_with("/skill ") {
                s.composer.return_draft = Some(if text == "/skill" || text == "/" {
                    String::new()
                } else {
                    text
                });
            }
            s.composer.set("/skill ".into(), w, cx);
            cx.notify();
        });
    }

    fn close_menu(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.active().update(cx, |s, cx| {
            let original = s.composer.return_draft.take().unwrap_or_default();
            s.composer.set(original, w, cx);
            s.composer.focus(w, cx);
            cx.notify();
        });
    }
    fn choose(&mut self, pick: Pick, w: &mut Window, cx: &mut Context<Self>) {
        if self.menu(cx).is_none() {
            return;
        }
        let name = pick.name();
        if matches!(
            name,
            "model"
                | "context"
                | "compact"
                | "local"
                | "usage"
                | "taste"
                | "learn"
                | "forget"
                | "memory"
                | "sync"
        ) {
            self.close_menu(w, cx);
            self.open_models(&format!("/{name}"), w, cx);
            return;
        }
        if name == "skill" {
            self.open_skills(w, cx);
            return;
        }
        if matches!(name, "split" | "resume") {
            self.close_menu(w, cx);
            self.action(
                if name == "split" {
                    Action::Split(Axis::Right)
                } else {
                    Action::Show(Dialog::Search)
                },
                w,
                cx,
            );
            return;
        }
        self.active().update(cx, |s, cx| {
            s.composer.return_draft = None;
            s.composer.set(String::new(), w, cx);
            s.composer.focus(w, cx);
            match pick {
                Pick::Skill(_) => s.request(format!("/skill {name}"), None, w, cx),
                Pick::Slash("fix" | "undo") => {
                    if !s.handle_submit(&format!("/{name}"), w, cx) {
                        if name == "fix" {
                            s.request("/fix".into(), None, w, cx);
                        } else {
                            s.composer.message = Some("Nothing to put back".into());
                        }
                    }
                }
                Pick::Slash("trust") => {
                    s.composer.message = Some(
                        "Changes and network steps ask first. Refused steps stay blocked.".into(),
                    )
                }
                Pick::Slash("explain") => s.request(format!("/{name}"), None, w, cx),
                _ => s.composer.message = Some(pick.detail().into()),
            }
            cx.notify();
        });
        cx.notify();
    }
    fn select(&self, n: usize, cx: &mut Context<Self>) {
        self.active().update(cx, |s, cx| {
            s.composer.menu_index = n;
            s.composer.detail_scroll.set_offset(Default::default());
            cx.notify();
        });
        cx.notify();
    }
    fn copy_skill(&self, skill: &'static Value, cx: &mut Context<Self>) {
        let text = if skill["group"] == "chain" {
            burl_core::SKILL_FILES
                .iter()
                .find(|source| {
                    source
                        .lines()
                        .any(|line| line == format!("id = \"{}\"", skill["id"].as_str().unwrap()))
                })
                .map(|s| s.to_string())
        } else {
            toml::to_string_pretty(&serde_json::json!({"command":[skill]})).ok()
        };
        if let Some(text) = text {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            self.active().update(cx, |s, cx| {
                s.composer.message = Some("Skill file copied".into());
                cx.notify();
            });
        }
    }
    pub(super) fn picker_key(
        &mut self,
        k: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if k.modifiers.control || k.modifiers.platform || k.modifiers.shift {
            return false;
        }
        if !matches!(
            k.key.as_str(),
            "up" | "down" | "escape" | "enter" | "tab" | "c" | "pageup" | "pagedown"
        ) {
            return false;
        }
        let Some(menu) = self.menu(cx) else {
            return false;
        };
        let n = menu.selected;
        let count = menu.rows.len().max(1);
        let pick = menu.rows.get(n).copied();
        match k.key.as_str() {
            "pageup" | "pagedown" if menu.full => {
                let scroll = &self.active().read(cx).composer.detail_scroll;
                let mut point = scroll.offset();
                let page = scroll.bounds().size.height * 0.85;
                point.y = (point.y + if k.key == "pageup" { page } else { -page })
                    .clamp(-scroll.max_offset().y, px(0.));
                scroll.set_offset(point);
                cx.notify();
            }
            "up" => self.select((n + count - 1) % count, cx),
            "down" => self.select((n + 1) % count, cx),
            "escape" => self.close_menu(w, cx),
            "tab" if !menu.full => {
                if let Some(p) = pick {
                    self.active()
                        .update(cx, |s, cx| s.composer.set(format!("/{}", p.name()), w, cx));
                }
            }
            "enter" | "tab" => {
                if k.key.as_str() == "enter" && menu.full && pick.is_none() {
                    let line = self
                        .active()
                        .read(cx)
                        .composer
                        .input
                        .read(cx)
                        .value()
                        .to_string();
                    if line.trim() != "/skill" {
                        self.active()
                            .update(cx, |s, cx| s.request(line, None, w, cx));
                        return true;
                    }
                }
                if let Some(p) = pick {
                    self.choose(p, w, cx);
                }
            }
            "c" if k.modifiers.alt && menu.full => {
                if let Some(Pick::Skill(skill)) = pick {
                    self.copy_skill(skill, cx);
                }
            }
            _ => return false,
        }
        true
    }

    pub(super) fn picker(&self, area: Area, cx: &Context<Self>) -> Option<gpui::AnyElement> {
        let menu = self.menu(cx)?;
        let t = self.theme;
        if menu.full {
            return Some(self.skills_view(&menu, area, cx).into_any_element());
        }
        let height = t.font + 17.;
        let two = menu.rows.iter().all(|p| matches!(p, Pick::Slash(_)))
            && area.w > 760.
            && menu.rows.len() > 7
            && area.h > height * 14. + 24.;
        let pages = if two { 2 } else { 1 };
        let mut panel = div()
            .id("slash")
            .role(gpui::Role::List)
            .aria_label("Slash commands")
            .absolute()
            .left(px(area.x + 16.))
            .bottom(px(area.y + 4.))
            .w(px((area.w - 32.).min(966.)))
            .occlude()
            .shadow_lg()
            .rounded(px(t.radius))
            .border_1()
            .border_color(rgb(t.strong))
            .bg(rgb(t.raised))
            .p(px(8.))
            .flex()
            .gap(px(8.));
        for page in 0..pages {
            let mut col = div().flex_1().min_w_0().flex().flex_col();
            let mut group = "";
            let cap = ((area.h - 24.) / (2. * height)).max(1.) as usize;
            let start = if two {
                0
            } else {
                (menu.selected + 1).saturating_sub(cap)
            };
            for (i, pick) in menu
                .rows
                .iter()
                .copied()
                .enumerate()
                .skip(start)
                .take(if two { usize::MAX } else { cap })
            {
                let right = matches!(pick.group(), "Session" | "Models" | "Safety");
                if two && usize::from(right) != page {
                    continue;
                }
                if group != pick.group() {
                    group = pick.group();
                    col = col.child(
                        div()
                            .px(px(12.))
                            .h(px(height))
                            .flex()
                            .items_center()
                            .text_size(px(t.small))
                            .text_color(rgb(t.faint))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(group),
                    );
                }
                let name = format!("/{}", pick.name());
                col = col.child(
                    div()
                        .id(("slash-entry", i))
                        .role(gpui::Role::Button)
                        .aria_label(name.clone())
                        .h(px(height))
                        .rounded(px(6.))
                        .px(px(12.))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .when(i == menu.selected, |d| d.bg(rgb(t.hover)))
                        .hover(move |d| d.bg(rgb(t.hover)))
                        .child(
                            div()
                                .font_family("Lilex")
                                .w(px(136.))
                                .truncate()
                                .child(name),
                        )
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .text_color(rgb(t.muted))
                                .child(pick.detail()),
                        )
                        .when(i == menu.selected || pick.name() == "split", |d| {
                            d.child(
                                div()
                                    .px(px(5.))
                                    .border_1()
                                    .border_color(rgb(t.strong))
                                    .rounded(px(4.))
                                    .text_color(rgb(t.muted))
                                    .text_size(px(t.small))
                                    .font_family("Lilex")
                                    .child(if i == menu.selected {
                                        "Enter"
                                    } else {
                                        "Ctrl Shift D"
                                    }),
                            )
                        })
                        .on_click(cx.listener(move |this, _, w, cx| this.choose(pick, w, cx))),
                );
            }
            panel = panel.child(col);
        }
        Some(panel.into_any_element())
    }
}

impl Workspace {
    fn skills_view(&self, menu: &Menu, area: Area, cx: &Context<Self>) -> impl IntoElement + use<> {
        let t = self.theme;
        let wide = area.w >= 800.;
        let y = area.y;
        let mut root = div()
            .absolute()
            .left(px(area.x))
            .bottom(px(y))
            .w(px(area.w))
            .h(px(area.h))
            .occlude()
            .flex()
            .bg(rgb(t.colors.background))
            .when(!wide, |d| d.flex_col());
        let mut list = div()
            .px(px(24.))
            .py(px(18.))
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .when(!wide, |d| d.flex_none().h(px(76.)).py(px(4.)))
            .child(
                div()
                    .pl(px(14.))
                    .text_size(px(t.font * 22. / 13.))
                    .line_height(px(t.font * 32. / 13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Skills"),
            )
            .when(wide, |d| {
                d.child(
                    div()
                        .pl(px(14.))
                        .mb(px(16.))
                        .text_color(rgb(t.muted))
                        .child("↑ and ↓ choose a skill. Page Up and Page Down scroll its steps."),
                )
            });
        if menu.rows.is_empty() {
            list = list.child("No matching skills. Try another name or press Esc.");
        }
        let row_h = t.font + 23.;
        let shown = if wide {
            ((area.h - 178.) / row_h).max(1.) as usize
        } else {
            1
        };
        let start = (menu.selected + 1).saturating_sub(shown);
        let mut group = "";
        for (i, pick) in menu
            .rows
            .iter()
            .copied()
            .enumerate()
            .skip(start)
            .take(shown)
        {
            let Pick::Skill(skill) = pick else {
                continue;
            };
            if wide && group != pick.group() {
                group = pick.group();
                list = list.child(
                    div()
                        .px(px(14.))
                        .pt(px(8.))
                        .pb(px(4.))
                        .text_size(px(t.small))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(t.faint))
                        .child(group),
                );
            }
            let n = steps(skill).len();
            list = list.child(
                div()
                    .id(("skill", i))
                    .role(gpui::Role::Button)
                    .aria_label(pick.detail())
                    .cursor_pointer()
                    .rounded(px(6.))
                    .h(px(row_h))
                    .px(px(14.))
                    .flex()
                    .items_center()
                    .when(i == menu.selected, |d| d.bg(rgb(t.hover)))
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .child(div().flex_1().truncate().child(pick.detail()))
                    .child(
                        div()
                            .text_size(px(t.small))
                            .text_color(rgb(if i == menu.selected { t.muted } else { t.faint }))
                            .child(if n == 1 {
                                "1 step".to_owned()
                            } else {
                                format!("{n} steps")
                            }),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.select(i, cx))),
            );
        }
        root = root.child(list);
        if let Some(Pick::Skill(skill)) = menu.rows.get(menu.selected).copied() {
            let id = skill["id"].as_str().unwrap();
            let container = div()
                .flex()
                .flex_col()
                .min_h_0()
                .when(wide, |d| d.w(px(440.)).flex_none().border_l_1())
                .when(!wide, |d| d.flex_1().min_h_0().border_t_1())
                .border_color(rgb(t.soft))
                .bg(rgb(t.sunken));
            let mut detail = div()
                .id(("skill-detail", menu.selected))
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.active().read(cx).composer.detail_scroll)
                .px(px(24.))
                .py(px(if wide { 24. } else { 8. }))
                .child(
                    div()
                        .text_size(px(t.font + 3.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(skill["title"].as_str().unwrap()),
                )
                .child(
                    div()
                        .text_color(rgb(t.muted))
                        .mt(px(6.))
                        .font_family("Lilex")
                        .child(format!("/{id}")),
                );
            let mut fields = div().flex().flex_wrap().gap(px(8.)).my(px(16.));
            for (name, spec) in skill["slots"].as_object().into_iter().flatten() {
                fields = fields.child(
                    div()
                        .border_1()
                        .border_color(rgb(t.strong))
                        .rounded(px(6.))
                        .px(px(10.))
                        .py(px(5.))
                        .flex()
                        .gap(px(8.))
                        .text_size(px(t.small))
                        .child(div().text_color(rgb(t.muted)).child(name.replace('_', " ")))
                        .child(div().font_family("Lilex").child(
                            if spec["type"] == name.as_str() {
                                "required"
                            } else {
                                spec["type"].as_str().unwrap_or("value")
                            },
                        )),
                );
            }
            detail = detail.child(fields);
            for (n, step) in steps(skill).iter().enumerate() {
                let (risk, color) = run_sheet::risk_label(Risk::declared(step), t);
                let cmd = [
                    if cfg!(windows) { "pwsh" } else { "sh" },
                    "both",
                    "command",
                    "do",
                    "until",
                ]
                .iter()
                .find_map(|&key| step[key].as_str())
                .unwrap_or_default();
                let condition = step["if"].as_str().unwrap_or_default();
                detail = detail.child(
                    div()
                        .border_t_1()
                        .border_color(rgb(t.soft))
                        .py(px(9.))
                        .flex()
                        .gap(px(12.))
                        .child(
                            div()
                                .text_color(rgb(t.faint))
                                .font_family("Lilex")
                                .child((n + 1).to_string()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(div().child(step["title"].as_str().unwrap_or_default()))
                                .when(!condition.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .text_size(px(t.small))
                                            .text_color(rgb(t.faint))
                                            .child(format!("If {condition}")),
                                    )
                                })
                                .child(
                                    div()
                                        .text_color(rgb(t.muted))
                                        .font_family("Lilex")
                                        .text_size(px(t.small))
                                        .child(cmd),
                                ),
                        )
                        .child(
                            div()
                                .text_color(rgb(color))
                                .text_size(px(t.small))
                                .child(risk),
                        ),
                );
            }
            for (key, prefix) in [("done", "Finished when"), ("undo", "Put it back")] {
                if let Some(checks) = skill[key].as_array() {
                    for check in checks {
                        if let Some(desc) = check["text"].as_str() {
                            detail = detail.child(
                                div()
                                    .text_size(px(t.small))
                                    .text_color(rgb(t.muted))
                                    .mt(px(6.))
                                    .child(format!("{prefix} · {desc}")),
                            );
                        }
                    }
                }
            }
            let mut actions = div()
                .flex_none()
                .border_t_1()
                .border_color(rgb(t.soft))
                .px(px(18.))
                .py(px(8.))
                .flex()
                .flex_wrap()
                .gap(px(8.));
            for (title, key) in [("Run", "Enter"), ("Copy file", "Alt C"), ("Close", "Esc")] {
                let primary = key == "Enter";
                actions = actions.child(
                    div()
                        .id(key)
                        .role(gpui::Role::Button)
                        .aria_label(title)
                        .border_1()
                        .border_color(rgb(if primary { t.colors.cursor } else { t.strong }))
                        .rounded(px(6.))
                        .px(px(10.))
                        .py(px(3.))
                        .flex()
                        .gap(px(8.))
                        .cursor_pointer()
                        .when(primary, |d| {
                            d.bg(rgb(t.colors.cursor)).text_color(rgb(t.ink))
                        })
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                        .child(
                            div()
                                .font_family("Lilex")
                                .text_size(px(t.small))
                                .text_color(rgb(if primary { t.ink } else { t.faint }))
                                .child(key),
                        )
                        .on_click(cx.listener(move |this, _, w, cx| match key {
                            "Enter" => this.choose(Pick::Skill(skill), w, cx),
                            "Alt C" => this.copy_skill(skill, cx),
                            _ => this.close_menu(w, cx),
                        })),
                );
            }
            root = root.child(container.child(detail).child(actions));
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paths_keep_the_shell_and_skills_filter() {
        assert!(menu("/usr/bin", 0).is_none());
        assert!(menu("/tmp/test.sh --help", 0).is_none());
        assert!(menu("/unknown", 0).is_none());
        assert_eq!(menu("/", 0).unwrap().rows[0].name(), "fix");
        assert_eq!(menu("/split", 0).unwrap().rows[0].name(), "split");
        assert_eq!(menu("/free-port", 0).unwrap().rows[0].name(), "free-port");
        assert_eq!(
            menu("/skill undo", 0).unwrap().rows[0].name(),
            "undo-last-commit"
        );
        assert_eq!(menu("/skill ", 0).unwrap().rows.len(), SKILLS.len());
        assert!(menu("/skill no such skill", 10).unwrap().rows.is_empty());
    }
}
