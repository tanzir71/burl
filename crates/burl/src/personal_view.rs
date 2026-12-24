use super::*;
impl Workspace {
    pub(in crate::workspace) fn personal_view(
        &self,
        page: Page,
        a: Area,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let p = &self.personal;
        let t = self.theme;
        let wide = a.w >= 810.;
        let primary = t.colors.cursor;
        let button = |name: &str, key: &'static str| {
            let accent = key == "Enter" && page == Page::Sync;
            div()
                .id(key)
                .role(gpui::Role::Button)
                .aria_label(format!("{name} {key}"))
                .flex()
                .flex_none()
                .gap(px(9.))
                .items_center()
                .px(px(11.))
                .min_h(px(28.))
                .border_1()
                .border_color(rgb(t.strong))
                .rounded(px(6.))
                .cursor_pointer()
                .hover(move |v| v.bg(rgb(t.hover)))
                .when(accent, |v| v.bg(rgb(primary)).text_color(rgb(t.ink)))
                .when(key == "F", |v| v.text_color(rgb(t.hard)))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(name.to_string()),
                )
                .child(
                    div()
                        .font_family("Lilex")
                        .text_size(px(t.small))
                        .text_color(rgb(if accent { t.ink } else { t.faint }))
                        .child(key),
                )
                .on_click(cx.listener(move |this, _, w, cx| this.personal_action(key, w, cx)))
        };
        let row = || div().flex().items_center().flex_wrap().gap(px(9.));
        let muted = |text: String| {
            div()
                .text_size(px(t.small))
                .text_color(rgb(t.muted))
                .child(text)
        };
        let label = |txt: String| {
            div()
                .mt(px(20.))
                .mb(px(9.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(txt)
        };
        let code = |s: String| div().text_size(px(t.small)).font_family("Lilex").child(s);
        let title = |txt: String| {
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(t.font * 1.6))
                .child(txt)
        };
        let boxed = || {
            div()
                .bg(rgb(t.colors.background))
                .rounded(px(8.))
                .border_1()
                .border_color(rgb(t.soft))
                .p(px(12.))
        };
        let item = |i: usize| {
            row()
                .id(("preference-row", i))
                .min_h(px(36.))
                .px(px(10.))
                .py(px(6.))
                .rounded(px(6.))
                .cursor_pointer()
                .hover(move |v| v.bg(rgb(t.hover)))
                .when(i == p.selected, |v| v.bg(rgb(t.hover)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.personal.selected = i;
                    cx.notify()
                }))
        };
        let mut body = div()
            .min_w_0()
            .p(px(if wide { 24. } else { 14. }))
            .when(wide, |v| v.flex_1());
        let mut aside = div()
            .min_w_0()
            .min_h(px(if wide { a.h } else { 0. }))
            .p(px(22.))
            .bg(rgb(t.sunken))
            .border_color(rgb(t.soft))
            .when(wide, |v| {
                v.w(px(a.w * if page == Page::Sync { 0.36 } else { 0.41 }))
                    .border_l_1()
            });
        if !p.status.is_empty() {
            body = body.child(
                div()
                    .mb(px(10.))
                    .text_color(rgb(if p.busy { t.faint } else { primary }))
                    .child(p.status.clone()),
            );
        }
        match page {
            Page::Taste => {
                let habits = p.items();
                let day = (now() / 86400) as u32;
                let count = habits
                    .iter()
                    .filter(|h| h.active(&p.data.device, day).is_some())
                    .count();
                body =
                    body.child(
                        row()
                            .child(div().flex_1().child(title("Taste".into())).child(muted(
                                format!("{count} apply here · {} saved", habits.len()),
                            )))
                            .child(button("Teach it", "N"))
                            .child(button(
                                if self.preferences.learn[0] {
                                    "Pause learning"
                                } else {
                                    "Resume learning"
                                },
                                "P",
                            )),
                    );
                if let Some(h) = habits.get(p.selected) {
                    let (yes, no) = h.totals();
                    let (score, _) = h.score(day);
                    if let Some(conflict) = p.conflict()
                        && let Some((first, second)) = conflict.swap.split_once('>')
                    {
                        let (yes, no) = conflict.totals();
                        body=body.child(div().mt(px(14.)).bg(rgb(t.tint)).rounded(px(8.)).p(px(12.))
                        .child(format!("{yes} choices for {second}, {no} for {first}. Which should Burl use?"))
                        .child(row().mt(px(10.)).child(button(second,"1")).child(button(first,"2")).child(button("Each its own","3"))))
                    }
                    let path = if h.global { "~/.burl" } else { ".burl" };
                    aside = aside
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(t.font * 1.2))
                                .child(h.note.clone()),
                        )
                        .child(muted(if h.global {
                            "Applies everywhere, subject to the project rules.".into()
                        } else {
                            format!(
                                "Applies in {}. Risk and approval rules still apply.",
                                self.book.current().project()
                            )
                        }))
                        .child(label("What taught it".into()));
                    let mut seen = 0;
                    for event in p
                        .data
                        .evidence
                        .iter()
                        .rev()
                        .filter(|e| {
                            e.success && (e.swap == h.swap || e.swap == taste::reverse(&h.swap))
                        })
                        .take(5)
                    {
                        let ago = now().saturating_sub(event.when) / 86400;
                        aside = aside.child(
                            row()
                                .border_t_1()
                                .border_color(rgb(t.soft))
                                .py(px(7.))
                                .child(
                                    code(event.offered.clone())
                                        .flex_1()
                                        .truncate()
                                        .text_color(rgb(t.muted)),
                                )
                                .child(code(event.ran.clone()).flex_1().truncate())
                                .child(muted(if ago == 0 {
                                    "Today".into()
                                } else {
                                    format!("{ago} d")
                                })),
                        );
                        seen += 1;
                    }
                    if seen == 0 {
                        aside = aside.child(muted("No local examples in this folder.".into()))
                    }
                    for (device, c) in &h.counts {
                        aside = aside
                            .child(muted(format!("{device} · {} for, {} against", c.yes, c.no)))
                    }
                    aside = aside
                        .child(label("How it is stored".into()))
                        .child(
                            boxed()
                                .child(muted(format!("{path}/taste/{}.md", topic(h))))
                                .child(code(format!(
                                    "- {}\n  score {score:.2}, for {yes}, against {no}",
                                    h.note
                                ))),
                        )
                        .child(
                            row()
                                .mt(px(18.))
                                .when(!h.global, |v| v.child(button("Everywhere", "G")))
                                .child(button("Reword", "Tab"))
                                .child(button("Forget", "F")),
                        )
                        .child(
                            muted("Forgetting also stops it being learned again.".into())
                                .mt(px(16.)),
                        );
                    if p.data.suggestions.contains(&h.id) {
                        aside = aside.child(muted(
                            "Seen in three projects. Use it everywhere with G.".into(),
                        ))
                    }
                } else {
                    body = body.child(div().my(px(24.)).child(if p.filter.is_empty() {
                        "No habits yet. Edit a suggested command, or teach a preference with N."
                    } else {
                        "No match. Press Enter to clear the filter."
                    }));
                    aside=aside.child(label("How Burl learns".into())).child("After four successful edits and a score of at least 0.80, Burl can use a preference. Your request and project rules come first.");
                }
                let mut group = "";
                for (i, h) in habits.iter().enumerate() {
                    if group != topic(h) {
                        group = topic(h);
                        body = body.child(label(format!(
                            "{}{}",
                            group[..1].to_uppercase(),
                            &group[1..]
                        )));
                    }
                    let (yes, no) = h.totals();
                    let (_, state) = h.score(day);
                    let active = h.active(&p.data.device, day).is_some();
                    let bars = if active { 4 } else { yes.min(3) };
                    let hint = if h.decision == "each" {
                        "By computer".into()
                    } else if !h.decision.is_empty() {
                        "You said so".into()
                    } else if state == "conflict" {
                        "Choose".into()
                    } else {
                        format!("{yes} of {}", yes + no)
                    };
                    body = body.child(
                        item(i)
                            .child(div().flex().gap(px(3.)).children((0..4).map(|j| {
                                div().w(px(4.)).h(px(10.)).bg(rgb(if j < bars {
                                    primary
                                } else {
                                    t.faint
                                }))
                            })))
                            .child(div().min_w_0().flex_1().truncate().child(h.note.clone()))
                            .child(
                                muted(if h.global {
                                    "Everywhere".into()
                                } else {
                                    self.book.current().project()
                                })
                                .w(px(92.))
                                .truncate(),
                            )
                            .child(muted(hint)),
                    );
                }
                body = body.child(muted(p.data.rate()).mt(px(20.))).child(
                    row()
                        .mt(px(16.))
                        .child(button("Project memory", "M"))
                        .child(button(
                            if p.data.draft.is_some() {
                                "Save as skill"
                            } else {
                                "Your skills"
                            },
                            "K",
                        )),
                );
                if !p.hints.pairs.is_empty() || !p.hints.style.is_empty() {
                    body = body.child(label("Suggestions from other sources".into()));
                    for (i, (pair, n)) in p.hints.pairs.iter().enumerate() {
                        body = body.child(
                            row()
                                .my(px(4.))
                                .child(button(&taste::wording(pair), ["4", "5", "6"][i]))
                                .child(muted(format!("Seen {n} times"))),
                        )
                    }
                    for style in &p.hints.style {
                        body = body.child(muted(style.clone()))
                    }
                }
            }
            Page::Memory => {
                body = body
                    .child(
                        row()
                            .child(title("Project memory".into()))
                            .child(button("Edit", "Tab")),
                    )
                    .child(label(".burl/memory.md".into()))
                    .child(boxed().child(code(if p.data.memory.is_empty() {
                        "No facts yet.".into()
                    } else {
                        p.data.memory.clone()
                    })));
                aside=aside.child(label("Facts for this folder".into())).child("One line per fact. Burl can add a server or test command after three successes. Handwritten facts stay in place.")
                    .child(label("Examples".into())).child(code("Dev server is pnpm dev on port 3000\nTests run with cargo test".into()));
            }
            Page::Routine => {
                body = body.child(title("Your skills".into()));
                if let Some(d) = &p.data.draft {
                    body = body
                        .child(
                            row()
                                .my(px(12.))
                                .child(button("Save as skill", "S"))
                                .child(muted("Five repetitions · review the files first".into())),
                        )
                        .child(code(d.toml.clone()))
                        .child(label("SKILL.md".into()))
                        .child(code(d.markdown.clone()))
                } else {
                    body=body.child(label("Saved routines".into())).child(muted("After five runs of the same sequence of at least three commands, review the proposed steps here.".into()))
                }
                for (i, s) in p.data.personal.iter().enumerate() {
                    body = body.child(item(i).child(s.title.clone()).child(muted(if s.project {
                        "Project".into()
                    } else {
                        "Everywhere".into()
                    })));
                }
                if let Some(s) = p.data.personal.get(p.selected) {
                    aside = aside
                        .child(label(s.id.clone()))
                        .child(code(s.markdown.clone()));
                    if s.recipe.is_some() {
                        aside =
                            aside.child(row().mt(px(18.)).child(button("Review steps", "Enter")))
                    }
                } else {
                    aside=aside.child(label("Personal skills".into())).child("Your files live in ~/.burl/skills. A project can supply its own version. Always check the command and arguments before running it.")
                }
            }
            Page::Sync => {
                let review = p.review.as_ref();
                let ready = review.is_some_and(|r| !r.done);
                let name = if p.repo.is_empty() {
                    "owner/burl-sync"
                } else {
                    &p.repo
                };
                body = body.child(
                    row()
                        .child(
                            div()
                                .flex_1()
                                .child(title("Sync".into()))
                                .child(muted("Taste and skills in a private GitHub repo".into())),
                        )
                        .child(button("Export a copy", "X"))
                        .child(button(
                            if ready {
                                "Sync now"
                            } else if p.known {
                                "Review changes"
                            } else {
                                "Connect"
                            },
                            "Enter",
                        )),
                );
                if p.status.contains("GitHub CLI is missing") {
                    body = body.child(button("I confirm it is private", "Y"))
                }
                if p.status.contains("Cannot verify") {
                    body = body.child(button("Create private repo", "C"))
                }
                let mut changes = boxed().mt(px(18.)).child(
                    row()
                        .child(
                            svg()
                                .path("github-logo.svg")
                                .size(px(15.))
                                .text_color(rgb(t.muted)),
                        )
                        .child(code(name.into()).flex_1().truncate())
                        .child(muted(if let Some(r) = review.filter(|r| r.last != 0) {
                            format!("Synced {} min ago", now().saturating_sub(r.last) / 60)
                        } else {
                            "First sync".into()
                        })),
                );
                if let Some(review) = review {
                    for (i, c) in review.changes.iter().enumerate() {
                        let direction = if c.conflict {
                            "Choose"
                        } else if c.local.as_ref() == c.result() {
                            "↑ Send"
                        } else if c.remote.as_ref() == c.result() {
                            "↓ Fetch"
                        } else {
                            "↕ Merge"
                        };
                        changes = changes.child(
                            item(i)
                                .child(div().flex_1().truncate().child(c.path.clone()))
                                .child(muted(direction.into())),
                        )
                    }
                    if let Some(c) = review.changes.get(p.selected) {
                        changes = changes.child(label(c.path.clone()));
                        if c.conflict {
                            changes = changes.child(
                                row()
                                    .child(button(
                                        if c.choice == Some(true) {
                                            "✓ This PC"
                                        } else {
                                            "This PC"
                                        },
                                        "1",
                                    ))
                                    .child(button(
                                        if c.choice == Some(false) {
                                            "✓ Remote"
                                        } else {
                                            "Remote"
                                        },
                                        "2",
                                    )),
                            );
                        }
                        let version = |title: &str, s: Option<&String>| {
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(label(title.into()))
                                .child(code(s.cloned().unwrap_or_else(|| "Absent".into())))
                        };
                        changes = changes.child(
                            div()
                                .when(wide, |v| v.flex().gap(px(12.)))
                                .child(version("This computer", c.local.as_ref()))
                                .child(version("On GitHub", c.remote.as_ref())),
                        );
                        if !c.conflict {
                            changes = changes.child(version("After sync", c.result()))
                        }
                    }
                } else {
                    changes=changes.child(muted("Enter a repository as owner/repo. Review changes before the first push and each new file. Then Burl checks at startup and hourly.".into()).mt(px(10.)))
                }
                body = body.child(changes).child(label("What goes".into()));
                for (key, status) in [
                    (
                        "Taste used everywhere",
                        format!("{} habits, with counts", p.data.global.habits.len()),
                    ),
                    (
                        "Your skills",
                        format!(
                            "{} personal folders",
                            p.data.personal.iter().filter(|s| !s.project).count()
                        ),
                    ),
                    ("Project habits and memory", "Stay in the project".into()),
                    ("History, keys and settings", "Stay on this computer".into()),
                ] {
                    body = body.child(
                        row()
                            .py(px(8.))
                            .border_t_1()
                            .border_color(rgb(t.soft))
                            .child(div().flex_1().child(key))
                            .child(muted(status)),
                    );
                }
                if p.known {
                    body = body.child(row().mt(px(12.)).child(button("Disconnect", "D")))
                }
                aside=aside.child(label("In the repo".into())).child(code("taste/\n  packages.md\n  git.md\nskills/\n  <skill>/\n    SKILL.md\n    steps.toml\ncomputers.md".into()))
                    .child(label("On another computer".into())).child(boxed().child(code(format!("burl sync {name}")))).child(label("Computers".into()));
                if let Some(r) = review {
                    for name in &r.computers {
                        aside = aside.child(muted(name.clone()))
                    }
                }
                aside = aside.child(
                    row()
                        .mt(px(12.))
                        .child(p.data.device.clone())
                        .child(button("Rename", "R")),
                );
            }
            _ => {}
        }
        div()
            .id("personal-page")
            .absolute()
            .left(px(a.x))
            .top(px(a.y))
            .w(px(a.w))
            .h(px(a.h))
            .occlude()
            .overflow_y_scroll()
            .bg(rgb(t.colors.background))
            .child(
                div()
                    .when(wide, |v| v.flex().items_start())
                    .child(body)
                    .child(aside),
            )
    }
}
