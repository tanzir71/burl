use super::*;
use Action::*;

fn age(t: &Thread) -> String {
    let elapsed = now().saturating_sub(t.updated);
    match elapsed {
        0..60 => "now".into(),
        60..3600 => format!("{} min", elapsed / 60),
        3600..86400 => format!("{} h", elapsed / 3600),
        _ => format!("{} d", elapsed / 86400),
    }
}
fn project(t: &Thread) -> String {
    let name = t.project();
    let branch = t.focused().branch.split(',').next().unwrap_or_default();
    if branch.is_empty() {
        name
    } else {
        format!("{name}, {branch}")
    }
}
fn icon(path: &'static str, color: u32, size: f32) -> impl IntoElement {
    svg().path(path).size(px(size)).text_color(rgb(color))
}
fn rect(a: Area) -> gpui::Div {
    div()
        .absolute()
        .left(px(a.x))
        .top(px(a.y))
        .w(px(a.w))
        .h(px(a.h))
}
struct Tip(&'static str, Theme);
impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .rounded(px(5.))
            .bg(rgb(self.1.raised))
            .text_color(rgb(self.1.muted))
            .text_size(px(self.1.small))
            .font_family("Lilex")
            .px(px(8.))
            .py(px(4.))
            .child(self.0)
    }
}

impl Workspace {
    fn button(
        &self,
        path: &'static str,
        tip: &'static str,
        a: Action,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = self.theme;
        div()
            .id(path)
            .role(gpui::Role::Button)
            .aria_label(tip)
            .size(px(32.))
            .rounded(px(5.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(move |d| d.bg(rgb(t.hover)))
            .child(icon(path, t.faint, 16.))
            .tooltip(move |_, cx| cx.new(|_| Tip(tip, t)).into())
            .on_click(cx.listener(move |this, _, w, cx| this.action(a, w, cx)))
    }
    fn header(&self, r: Area, cx: &Context<Self>) -> impl IntoElement + use<> {
        let t = self.theme;
        let thread = self.book.current();
        let bar = rect(r)
            .flex()
            .items_center()
            .px(px(4.))
            .gap(px(10.))
            .bg(rgb(t.colors.background))
            .when(r.x == 0., |v| {
                v.child(self.button("sidebar.svg", "Threads  Ctrl B", Toggle, cx))
            })
            .child(
                div()
                    .h_full()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .pl(px(if r.x == 0. { 0. } else { 20. }))
                    .gap(px(10.))
                    .items_center()
                    .window_control_area(WindowControlArea::Drag)
                    .child(
                        div()
                            .text_color(rgb(t.faint))
                            .max_w(px(170.))
                            .truncate()
                            .child(if self.models.page.is_some() {
                                String::from("Burl")
                            } else {
                                thread.project()
                            }),
                    )
                    .child(div().text_color(rgb(t.strong)).child("/"))
                    .child(
                        div().truncate().font_weight(FontWeight::SEMIBOLD).child(
                            self.models
                                .page
                                .map_or_else(|| thread.title.clone(), |p| p.title().into()),
                        ),
                    ),
            )
            .child(self.button(
                "columns.svg",
                "Split right  Ctrl Shift D",
                Split(Axis::Right),
                cx,
            ))
            .child(self.button(
                "more.svg",
                "Command palette  Ctrl Shift P",
                Show(Dialog::Palette),
                cx,
            ));
        window::controls(bar, t)
    }

    fn snapshot(&self) -> Vec<(Id, Group)> {
        self.book
            .order("")
            .into_iter()
            .map(|id| (id, self.book.thread(id).group(self.book.active)))
            .collect()
    }
    fn track(&mut self, id: Id, over: bool, w: &Window, cx: &mut Context<Self>) {
        if !over && self.hover != Some(id) {
            return;
        }
        self.hover = over.then_some(id);
        self.hover_epoch += 1;
        let epoch = self.hover_epoch;
        let top = f32::from(w.mouse_position().y) - 32.;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(if over { 350 } else { 180 }))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.hover_epoch == epoch && this.dialog.is_none() {
                    this.card = this.hover.map(|id| (id, top));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn row(&self, id: Id, g: Group, cx: &Context<Self>) -> impl IntoElement + use<> {
        let t = self.theme;
        let thread = self.book.thread(id);
        let selected = self.book.active == id;
        let compact = matches!(g, Group::Done | Group::Running);
        let (label, status, detail) = match thread.group(self.book.active) {
            Group::Needs => (
                "asks you".into(),
                t.warning,
                thread.question.clone().unwrap(),
            ),
            Group::Stopped => ("stopped".into(), t.hard, thread.stopped.clone().unwrap()),
            Group::Running => ("running".into(), t.faint, project(thread)),
            _ => (
                age(thread),
                if selected { t.muted } else { t.faint },
                project(thread),
            ),
        };
        let reply = thread.panes.iter().find_map(|p| {
            self.panes
                .get(&p.id)?
                .read(cx)
                .task
                .as_ref()?
                .row_reply()
                .then_some(p.id)
        });
        let head = div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(7.))
            .h(px(t.font + 7.))
            .when(g == Group::Running, |d| {
                d.child(
                    div()
                        .size(px(8.))
                        .rounded_full()
                        .border_2()
                        .border_color(rgb(t.colors.cursor)),
                )
            })
            .when(g == Group::Done, |d| {
                d.child(div().text_color(rgb(t.muted)).child("✓"))
            })
            .when(thread.pinned, |d| {
                d.child(div().size(px(4.)).rounded_full().bg(rgb(t.muted)))
            })
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .when(selected || g == Group::Needs, |d| {
                        d.font_weight(FontWeight::SEMIBOLD)
                    })
                    .child(thread.title.clone()),
            )
            .when(matches!(g, Group::Needs | Group::Stopped), |d| {
                d.child(
                    div()
                        .size(px(8.))
                        .bg(rgb(status))
                        .when(g == Group::Needs, |d| d.rounded_full()),
                )
            })
            .child(
                div()
                    .text_size(px(t.small))
                    .text_color(rgb(status))
                    .child(label),
            );
        div()
            .id(("thread", id))
            .role(gpui::Role::Button)
            .aria_label(format!("{} · {}", thread.title, project(thread)))
            .w(px(t.row))
            .h(px(if compact {
                t.shelf
            } else {
                53. + (t.font - 13.).max(0.) * 2. + if reply.is_some() { 30. } else { 0. }
            }))
            .flex_none()
            .rounded(px(6.))
            .px(px(10.))
            .when(g == Group::Open && !thread.tab_group.is_empty(), |v| {
                v.pl(px(26.))
            })
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(2.))
            .when(selected, |v| v.bg(rgb(t.hover)))
            .hover(move |v| v.bg(rgb(if selected { t.hover } else { t.raised })))
            .when(compact, |d| d.text_color(rgb(t.muted)))
            .cursor_pointer()
            .child(head)
            .when(!compact, |d| {
                d.child(
                    div()
                        .truncate()
                        .text_size(px(t.small))
                        .line_height(px(t.small + 4.))
                        .text_color(rgb(if selected || g == Group::Needs {
                            t.muted
                        } else {
                            t.faint
                        }))
                        .child(detail),
                )
            })
            .when_some(reply, |d, n| {
                let mut buttons = div().flex().gap(px(8.)).mt(px(2.));
                for (name, yes) in [("Yes  Enter", true), ("Not now  Esc", false)] {
                    buttons = buttons.child(
                        div()
                            .id((name, id))
                            .px(px(9.))
                            .h(px(24.))
                            .rounded(px(5.))
                            .text_size(px(t.small))
                            .border_1()
                            .border_color(rgb(t.strong))
                            .cursor_pointer()
                            .when(yes, |v| v.bg(rgb(t.warning)).text_color(rgb(t.ink)))
                            .child(name)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                if let Some(p) = this.panes.get(&n) {
                                    p.update(cx, |s, cx| {
                                        if let Some(v) = &mut s.task
                                            && v.row_reply()
                                        {
                                            v.answer(if yes {
                                                burl_harness::runner::Command::Approve
                                            } else {
                                                burl_harness::runner::Command::No
                                            });
                                            cx.emit(PaneEvent::State);
                                            cx.notify();
                                        }
                                    });
                                }
                            })),
                    );
                }
                d.child(buttons)
            })
            .when_some(self.moving.get(&id), |v, (start, delta)| {
                let f = (start.elapsed().as_secs_f32() / 0.12).min(1.);
                v.relative().top(px(*delta * (1. - f).powi(2)))
            })
            .on_hover(cx.listener(move |this, over, w, cx| this.track(id, *over, w, cx)))
            .on_click(cx.listener(move |this, e: &gpui::ClickEvent, w, cx| {
                let a = if e.click_count() == 2 {
                    Show(Dialog::Rename(id))
                } else {
                    Open(id)
                };
                this.action(a, w, cx);
            }))
    }
    fn sidebar(&self, height: f32, cx: &Context<Self>) -> impl IntoElement + use<> {
        let t = self.theme;
        let items = self.order.clone().unwrap_or_else(|| self.snapshot());
        let mut rows = div()
            .id("rows")
            .overflow_y_scroll()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(2.));
        let mut groups = std::collections::BTreeMap::new();
        for &(id, g) in &items {
            let name = &self.book.thread(id).tab_group;
            if g == Group::Open && !name.is_empty() {
                *groups.entry(name).or_insert(0usize) += 1;
            }
        }
        for &(id, g) in &items {
            if g >= Group::Running {
                continue;
            }
            let thread = self.book.thread(id);
            let name = &thread.tab_group;
            if g == Group::Open && !name.is_empty() {
                let folded = self.book.folded_groups.contains(name);
                if let Some(count) = groups.remove(name) {
                    let active = folded && self.book.current().tab_group == *name;
                    rows = rows.child(
                        div()
                            .id(("thread-group", id))
                            .role(gpui::Role::Button)
                            .aria_label(format!(
                                "{} {name}, {count} threads",
                                if folded { "Expand" } else { "Collapse" }
                            ))
                            .w(px(t.row))
                            .h(px(t.shelf))
                            .px(px(10.))
                            .flex_none()
                            .rounded(px(6.))
                            .flex()
                            .items_center()
                            .gap(px(7.))
                            .text_size(px(t.small))
                            .text_color(rgb(t.muted))
                            .when(active, |v| {
                                v.bg(rgb(t.hover)).text_color(rgb(t.colors.foreground))
                            })
                            .cursor_pointer()
                            .hover(move |v| v.bg(rgb(t.hover)))
                            .child(icon(
                                if folded { "right.svg" } else { "down.svg" },
                                t.faint,
                                12.,
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(name.clone()),
                            )
                            .child(count.to_string())
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.action(ToggleGroup(id), w, cx)
                            })),
                    );
                }
                if folded && thread.group(self.book.active) == Group::Open {
                    continue;
                }
            }
            rows = rows.child(self.row(id, g, cx));
        }
        let mut shelf = div()
            .id("shelf")
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .max_h(px((height * 0.43).max(62.)))
            .flex_none()
            .pb(px(6.));
        for (group, label, open) in [
            (Group::Running, "Running", self.book.running_open),
            (Group::Done, "Done", self.book.done_open),
        ] {
            let matching = items.iter().filter(|(_, g)| *g == group);
            let n = matching.clone().count();
            shelf = shelf.child(
                div()
                    .id(label)
                    .w(px(t.row))
                    .h(px(t.shelf))
                    .px(px(10.))
                    .flex_none()
                    .rounded(px(6.))
                    .flex()
                    .justify_between()
                    .items_center()
                    .text_color(rgb(t.muted))
                    .text_size(px(t.small))
                    .cursor_pointer()
                    .hover(move |v| v.bg(rgb(t.hover)))
                    .child(format!("{label}   {n}"))
                    .child(icon(
                        if open { "down.svg" } else { "right.svg" },
                        t.faint,
                        12.,
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if group == Group::Running {
                            this.book.running_open = !open;
                        } else {
                            this.book.done_open = !open;
                        }
                        this.save();
                        cx.notify();
                    })),
            );
            if open {
                for &(id, g) in matching {
                    shelf = shelf.child(self.row(id, g, cx));
                }
            }
        }
        rect(Area {
            x: 0.,
            y: 0.,
            w: t.sidebar,
            h: height,
        })
        .id("list")
        .bg(rgb(t.sunken))
        .occlude()
        .border_r_1()
        .border_color(rgb(t.soft))
        .flex()
        .flex_col()
        .pl(px(8.))
        .pr(px(7.))
        .on_hover(cx.listener(|this, inside: &bool, _, cx| {
            this.order = inside.then(|| this.snapshot());
            cx.notify();
        }))
        .child(
            div()
                .w_full()
                .h(px(t.bar))
                .flex_none()
                .flex()
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .h_full()
                        .flex()
                        .pl(px(8.))
                        .items_center()
                        .window_control_area(WindowControlArea::Drag)
                        .child(icon("mark.svg", t.colors.foreground, 20.)),
                )
                .child(self.button("sidebar.svg", "Threads  Ctrl B", Toggle, cx)),
        )
        .child(
            div()
                .w_full()
                .h(px(34.))
                .flex_none()
                .mb(px(6.))
                .flex()
                .items_center()
                .child(
                    div()
                        .id("search")
                        .cursor_pointer()
                        .flex_1()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .pl(px(10.))
                        .child(icon("search.svg", t.faint, 14.))
                        .child(div().text_color(rgb(t.faint)).child("Search"))
                        .on_click(
                            cx.listener(|this, _, w, cx| this.action(Show(Dialog::Search), w, cx)),
                        ),
                )
                .child(self.button("plus.svg", "New thread  Ctrl Shift T", New, cx)),
        )
        .child(rows)
        .child(shelf)
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .flex_wrap()
                .justify_between()
                .gap(px(5.))
                .px(px(12.))
                .py(px(6.))
                .border_t_1()
                .border_color(rgb(t.soft))
                .child(self.footer_link("Taste", "⇧⌃L", Taste, cx))
                .child(self.footer_link("Skills", "⇧⌃K", Skills, cx))
                .child(self.footer_link("Models", "⇧⌃M", Models, cx))
                .child(self.footer_link("Sync", "⇧⌃S", Sync, cx))
                .child(self.footer_link("Settings", "⌃,", Settings, cx)),
        )
        .children(self.update_row(cx))
    }

    fn footer_link(
        &self,
        name: &'static str,
        key: &'static str,
        action: Action,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = self.theme;
        div()
            .id(name)
            .role(gpui::Role::Button)
            .aria_label(format!("{name} {key}"))
            .cursor_pointer()
            .flex()
            .flex_col()
            .items_center()
            .line_height(px(t.small + 3.))
            .whitespace_nowrap()
            .text_color(rgb(t.muted))
            .text_size(px(t.small))
            .hover(move |d| d.text_color(rgb(t.colors.foreground)))
            .child(name)
            .child(
                div()
                    .text_color(rgb(t.faint))
                    .font_family("Lilex")
                    .child(key),
            )
            .on_click(cx.listener(move |this, _, w, cx| this.action(action, w, cx)))
    }

    fn card(
        &self,
        id: Id,
        y: f32,
        width: f32,
        height: f32,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = self.theme;
        let thread = self.book.thread(id);
        let p = thread.focused();
        let last = match (&p.running, p.exit) {
            (Some(cmd), _) => format!("{cmd}, running"),
            (_, Some(code)) if code != 0 => format!("{}, stopped with exit code {code}", p.last),
            _ => p.last.clone(),
        };
        let panes = thread
            .panes
            .iter()
            .map(|p| p.running.as_deref().unwrap_or("shell"))
            .collect::<Vec<_>>()
            .join(", ");
        let mut card = div()
            .id("thread-card")
            .absolute()
            .w(px(340.))
            .left(px((width - 348.).min(t.sidebar + 8.)))
            .top(px(y.clamp(6., (height - 212.).max(6.))))
            .rounded(px(8.))
            .bg(rgb(t.raised))
            .shadow_lg()
            .border_1()
            .border_color(rgb(t.strong))
            .occlude()
            .pt(px(14.))
            .flex()
            .flex_col()
            .on_hover(cx.listener(move |this, over, w, cx| {
                if *over {
                    this.hover = Some(id);
                    this.hover_epoch += 1;
                } else {
                    this.track(id, false, w, cx);
                }
            }))
            .child(
                div()
                    .px(px(16.))
                    .flex()
                    .justify_between()
                    .mb(px(8.))
                    .gap(px(8.))
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(thread.title.clone()),
                    )
                    .child(div().text_color(rgb(t.faint)).child(age(thread))),
            );
        for (label, value) in [
            ("Folder", &p.folder),
            ("Branch", &p.branch),
            ("Panes", &panes),
            ("Last", &last),
        ] {
            card = card.child(
                div()
                    .flex()
                    .items_start()
                    .text_size(px(t.small))
                    .min_h(px(24.))
                    .px(px(16.))
                    .child(
                        div()
                            .w(px(76.))
                            .flex_none()
                            .text_color(rgb(t.faint))
                            .child(label),
                    )
                    .child(div().flex_1().overflow_hidden().child(if value.is_empty() {
                        "—".into()
                    } else {
                        value.clone()
                    })),
            );
        }
        let mut actions = div()
            .flex()
            .gap(px(10.))
            .mt(px(12.))
            .h(px(46.))
            .px(px(12.))
            .items_center()
            .border_t_1()
            .border_color(rgb(t.soft));
        for (label, key, a) in [
            (
                if thread.archived.is_some() {
                    "Bring back"
                } else {
                    "Put away"
                },
                "E",
                if thread.archived.is_some() {
                    Open(id)
                } else {
                    Away(id)
                },
            ),
            ("Snooze", "S", Snooze(id)),
            (if thread.pinned { "Unpin" } else { "Pin" }, "P", Pin(id)),
        ] {
            actions = actions.child(
                div()
                    .id(key)
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .cursor_pointer()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(t.muted))
                            .child(label),
                    )
                    .child(
                        div()
                            .font_family("Lilex")
                            .text_size(px(t.small))
                            .text_color(rgb(t.faint))
                            .child(format!("Alt {key}")),
                    )
                    .on_click(cx.listener(move |this, _, w, cx| this.action(a, w, cx))),
            );
        }
        card.child(actions)
    }
}

impl Render for Workspace {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let size = w.viewport_size();
        let (width, height) = (f32::from(size.width), f32::from(size.height));
        let narrow = width < 760.;
        let left = if self.book.hide_list || narrow {
            0.
        } else {
            t.sidebar
        };
        let thread = self.book.current();
        let active = self.active().read(cx);
        let footer = (active.hooked || active.starting) && !active.frame.modes.alternate;
        let bottom = height
            - if footer {
                active.composer.height(t, cx)
            } else {
                0.
            };
        let mut root = div()
            .size_full()
            .relative()
            .overflow_hidden()
            .font_family("SUSE")
            .text_size(px(t.font))
            .line_height(px(t.font + 7.))
            .text_color(rgb(t.colors.foreground))
            .bg(rgb(t.soft))
            .child(self.header(
                Area {
                    x: left,
                    y: 0.,
                    w: width - left,
                    h: t.bar,
                },
                cx,
            ));
        if left > 0. || (narrow && self.overlay) {
            let visible = self
                .order
                .clone()
                .unwrap_or_else(|| self.snapshot())
                .into_iter()
                .filter(|(_, g)| *g < Group::Running)
                .map(|(id, _)| id)
                .collect::<Vec<_>>();
            if visible != self.last_order {
                self.moving.clear();
                if w.is_window_active() && !cx.reduce_motion() && self.order.is_none() {
                    for (i, id) in visible.iter().enumerate() {
                        if let Some(old) = self.last_order.iter().position(|n| n == id)
                            && old != i
                        {
                            self.moving.insert(
                                *id,
                                (
                                    std::time::Instant::now(),
                                    (old as f32 - i as f32) * (55. + (t.font - 13.).max(0.) * 2.),
                                ),
                            );
                        }
                    }
                }
                self.last_order = visible;
            }
            self.moving
                .retain(|_, (at, _)| at.elapsed() < Duration::from_millis(120));
            if !self.moving.is_empty() {
                w.request_animation_frame();
            }
        }
        let mut panes = vec![];
        thread.tree.layout(
            Area {
                x: left,
                y: t.bar,
                w: width - left,
                h: (bottom - t.bar).max(1.),
            },
            &mut panes,
        );
        for (id, mut r) in panes {
            let pane = self.panes[&id].clone();
            let shell = pane.read(cx);
            let focused = id == thread.focus;
            if thread.panes.len() > 1 {
                let label = shell.running.as_deref().unwrap_or(&shell.title).to_string();
                let status = if shell.running.is_some() {
                    "running".into()
                } else {
                    shell.composer.repo.clone()
                };
                root = root.child(
                    rect(Area { h: 32., ..r })
                        .id(("pane", id))
                        .flex()
                        .items_center()
                        .px(px(16.))
                        .gap(px(10.))
                        .overflow_hidden()
                        .text_size(px(t.small))
                        .cursor_pointer()
                        .bg(rgb(if focused {
                            t.colors.background
                        } else {
                            t.sunken
                        }))
                        .text_color(rgb(if focused {
                            t.colors.foreground
                        } else {
                            t.muted
                        }))
                        .child(
                            div()
                                .size(px(9.))
                                .border_2()
                                .border_color(rgb(if focused { t.colors.cursor } else { t.faint }))
                                .rounded_full(),
                        )
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(label),
                        )
                        .child(
                            div()
                                .truncate()
                                .max_w(px(105.))
                                .text_color(rgb(t.faint))
                                .child(status),
                        )
                        .on_click(cx.listener(move |this, _, w, cx| this.action(Focus(id), w, cx))),
                );
                r.y += 32.;
                r.h = (r.h - 32.).max(1.);
            }
            shell.area.set(r);
            root = root.child(rect(r).overflow_hidden().child(pane.clone()));
            if !thread.named
                && thread.panes.len() == 1
                && shell.blocks.entries.is_empty()
                && shell.running.is_none()
                && (shell.hooked || shell.starting)
                && !shell.loading
                && r.h > 130.
            {
                root=root.child(div().absolute().bottom(px(height-bottom+24.)).left(px(left+24.)).right(px(18.))
                    .child(div().text_size(px(t.font*22./13.)).line_height(px(t.font*32./13.)).font_weight(FontWeight::SEMIBOLD).child("New thread"))
                    .child(div().text_color(rgb(t.muted)).child("Starts in the folder you were in, and names itself after the first thing you do.")));
            }
        }
        if footer {
            root = root.child(
                rect(Area {
                    x: left,
                    y: bottom,
                    w: width - left,
                    h: height - bottom,
                })
                .bg(rgb(t.colors.background))
                .child(active.composer.view(
                    t,
                    active.local.as_ref().map_or(&active.title, |m| &m.name),
                    active.running.as_deref(),
                    width - left,
                    cx,
                )),
            );
        }
        if footer
            && let Some(picker) = self.picker(
                Area {
                    x: left,
                    y: height - bottom,
                    w: width - left,
                    h: bottom - t.bar,
                },
                cx,
            )
        {
            root = root.child(picker);
        }
        if let Some(page) = self.models.page {
            let area = Area {
                x: left,
                y: t.bar,
                w: width - left,
                h: bottom - t.bar,
            };
            root = match page {
                models::Page::Taste
                | models::Page::Memory
                | models::Page::Sync
                | models::Page::Routine => root.child(self.personal_view(page, area, cx)),
                _ => root.child(self.model_view(page, area, cx)),
            };
        }
        if let Some(p) = self.draft {
            root = root.child(self.preferences_view(
                p,
                Area {
                    x: left,
                    y: t.bar,
                    w: width - left,
                    h: bottom - t.bar,
                },
                cx,
            ));
        }
        if let Some(error) = &self.error {
            root = root.child(
                div()
                    .absolute()
                    .top(px(t.bar))
                    .left(px(left + 16.))
                    .bg(rgb(t.raised))
                    .text_color(rgb(t.hard))
                    .child(error.clone()),
            );
        }
        if narrow && self.overlay {
            root = root.child(div().absolute().inset_0().occlude().on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, w, cx| this.action(Toggle, w, cx)),
            ));
        }
        if left > 0. || narrow && self.overlay {
            root = root.child(self.sidebar(height, cx));
            if let Some((id, y)) = self.card {
                root = root.child(self.card(id, y, width, height, cx));
            }
        }
        if let Some(d) = self.dialog {
            root = root.child(self.dialog_view(d, w, cx));
        }
        root
    }
}
