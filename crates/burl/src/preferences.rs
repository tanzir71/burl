use super::*;
use crate::settings::{Appearance, Preferences, Settings};

#[derive(Clone, Copy)]
pub(super) enum Change {
    Theme,
    Updates,
    Source(usize),
    Save,
    Cancel,
}

impl Workspace {
    pub fn configure(
        &mut self,
        config: anyhow::Result<Settings>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match config {
            Ok(Settings {
                prefs,
                bindings,
                writer,
                errors,
                flushed,
            }) => {
                self.bindings = bindings;
                self.preferences = prefs;
                self.models.router.policy(prefs.local_only, prefs.free_only);
                self.writer = Some(writer.clone());
                cx.on_app_quit(move |_, _| {
                    let _ = writer.send(None);
                    let flushed = flushed.clone();
                    async move {
                        let _ = flushed.recv().await;
                    }
                })
                .detach();
                cx.spawn(async move |this, cx| {
                    while let Ok(error) = errors.recv().await {
                        if this
                            .update(cx, |this, cx| {
                                this.error = Some(error);
                                cx.notify()
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                })
                .detach();
            }
            Err(error) => self.error = Some(format!("Could not read settings.toml · {error}")),
        }
        if !self.preferences.welcomed {
            self.draft = Some(self.preferences);
        }
        self.appearance(w, cx);
        self.check_updates(cx);
        cx.observe_window_appearance(w, |this, w, cx| this.appearance(w, cx))
            .detach();
    }

    fn appearance(&mut self, w: &Window, cx: &mut Context<Self>) {
        let choice = self.draft.unwrap_or(self.preferences).appearance;
        let t = Theme::appearance(choice.light(w.appearance())).zoomed(self.book.zoom_steps);
        self.theme = t;
        self.input.update(cx, |field, cx| {
            field.set_editor_style(t.editor());
            cx.notify();
        });
        for pane in self.panes.values() {
            pane.update(cx, |shell, cx| {
                shell.theme = t;
                shell.learning = self.preferences.learn[0];
                shell.composer.input.update(cx, |field, cx| {
                    field.set_editor_style(t.editor());
                    cx.notify();
                });
                cx.notify();
            });
        }
        cx.notify();
    }
    pub(super) fn change(&mut self, change: Change, w: &mut Window, cx: &mut Context<Self>) {
        let Some(mut next) = self.draft else { return };
        match change {
            Change::Theme => next.appearance = next.appearance.next(),
            Change::Updates => next.updates = !next.updates,
            Change::Source(i) if i > 0 && !next.learn[i] && self.personal.counts[i].is_none() => {
                let Some(lib) = self.library.clone() else {
                    return;
                };
                let cwd = std::path::PathBuf::from(&self.active().read(cx).composer.folder);
                let job = cx.background_spawn(async move { lib.source_count(&cwd, i) });
                cx.spawn(async move |this, cx| {
                    let count = job.await;
                    let _ = this.update(cx, |this, cx| {
                        if this.draft.is_some() {
                            this.personal.counts[i] = Some(count);
                            cx.notify()
                        }
                    });
                })
                .detach();
                return;
            }
            Change::Source(i) => next.learn[i] = !next.learn[i],
            Change::Save | Change::Cancel => {
                self.draft = None;
                self.personal.counts = Default::default();
                if matches!(change, Change::Cancel) {
                    next = self.preferences;
                    if !next.welcomed {
                        next.learn = [false; 4];
                    }
                }
                next.welcomed = true;
                if next != self.preferences {
                    self.preferences = next;
                    self.check_updates(cx);
                    if let Some(writer) = &self.writer {
                        let _ = writer.send(Some(next));
                    }
                }
                self.appearance(w, cx);
                self.active().update(cx, |shell, cx| shell.focus(w, cx));
                return;
            }
        }
        self.draft = Some(next);
        if matches!(change, Change::Theme) {
            self.appearance(w, cx);
        }
        cx.notify();
    }
    pub(super) fn preferences_key(
        &mut self,
        k: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.draft.is_none() {
            return false;
        }
        let action = match k.key.as_str() {
            "enter" => Change::Save,
            "escape" => Change::Cancel,
            "1" => Change::Theme,
            "2" if cfg!(windows) => Change::Updates,
            "3" | "4" | "5" | "6" => Change::Source(usize::from(k.key.as_bytes()[0] - b'3')),
            _ => return true,
        };
        self.change(action, w, cx);
        true
    }
    fn pref_button(
        &self,
        text: &'static str,
        key: &'static str,
        change: Change,
        on: Option<bool>,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = self.theme;
        let primary = matches!(change, Change::Save);
        let color = if primary { t.ink } else { t.colors.foreground };
        div()
            .id(key)
            .role(gpui::Role::Button)
            .aria_label(format!("{text} {key}"))
            .cursor_pointer()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .h(px(t.font + 15.))
            .px(px(12.))
            .gap(px(8.))
            .rounded(px(6.))
            .text_color(rgb(color))
            .when(primary, |d| d.bg(rgb(t.colors.cursor)))
            .when(!primary, |d| d.hover(move |d| d.bg(rgb(t.hover))))
            .when(
                on.is_none() && !primary && !matches!(change, Change::Cancel),
                |d| d.border_1().border_color(rgb(t.strong)),
            )
            .when(on.is_none(), |d| {
                d.child(div().font_weight(FontWeight::SEMIBOLD).child(text))
            })
            .child(
                div()
                    .font_family("Lilex")
                    .text_size(px(t.small))
                    .text_color(rgb(if primary { color } else { t.faint }))
                    .child(key),
            )
            .when_some(on, |d, enabled| {
                d.child(
                    div()
                        .w(px(28.))
                        .h(px(16.))
                        .p(px(2.))
                        .flex()
                        .rounded_full()
                        .when(enabled, |d| d.justify_end())
                        .bg(rgb(if enabled { t.colors.cursor } else { t.strong }))
                        .child(
                            div()
                                .size(px(12.))
                                .rounded_full()
                                .bg(rgb(t.colors.background)),
                        ),
                )
            })
            .on_click(cx.listener(move |this, _, w, cx| this.change(change, w, cx)))
    }

    pub(super) fn preferences_view(
        &self,
        p: Preferences,
        area: Area,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = self.theme;
        let first = !self.preferences.welcomed;
        let bold = |label: &'static str| div().font_weight(FontWeight::SEMIBOLD).child(label);
        let row = |label: &'static str, detail: String| {
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .py(px(4.))
                .min_h(px(t.font + 25.))
                .child(
                    div()
                        .w(px((area.w * 0.2).clamp(112., 196.)))
                        .flex_none()
                        .child(label),
                )
                .child(div().flex_1().text_color(rgb(t.muted)).child(detail))
        };
        let group = || {
            div()
                .px(px(16.))
                .py(px(8.))
                .border_b_1()
                .border_color(rgb(t.soft))
        };
        let info = |name, detail| row(name, detail).min_h(px(t.font + 33.));
        let active = self.active().read(cx);
        let mut found = group()
            .child(div().py(px(6.)).child(bold("Found on this computer")))
            .child(info(
                "Shell",
                match active.title.as_str() {
                    "pwsh" => "PowerShell 7".into(),
                    "powershell" => "Windows PowerShell".into(),
                    _ => active.title.clone(),
                },
            ))
            .child(info(
                "Skills",
                format!(
                    "{} built-in skills, no model needed",
                    burl_core::catalog::SKILLS.len()
                ),
            ))
            .child(
                info(
                    "Appearance",
                    match p.appearance {
                        Appearance::System => "Follow the system",
                        Appearance::Light => "Light",
                        Appearance::Dark => "Dark",
                    }
                    .into(),
                )
                .child(self.pref_button("Change", "1", Change::Theme, None, cx)),
            );
        if cfg!(windows) {
            found = found.child(
                info(
                    "Check for updates",
                    "Ask GitHub once a day. Download only when you choose.".into(),
                )
                .child(self.pref_button(
                    if p.updates {
                        "Disable update checks"
                    } else {
                        "Enable update checks"
                    },
                    "2",
                    Change::Updates,
                    Some(p.updates),
                    cx,
                )),
            );
        }
        let mut sources = group().child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(12.))
                .py(px(6.))
                .child(bold("What it may learn from"))
                .child(
                    div()
                        .text_color(rgb(t.muted))
                        .child("Check a source to see the count. Press again to enable it."),
                ),
        );
        for (i, (label, desc, key)) in [
            (
                "Commands you run here",
                "Successful edits and repeated steps",
                "3",
            ),
            ("Shell history", "Previous commands in other shells", "4"),
            ("Git history", "Branch names and commit wording", "5"),
            ("Other agents", "Sessions from other coding tools", "6"),
        ]
        .into_iter()
        .enumerate()
        {
            let description = if let Some(n) = self.personal.counts[i] {
                format!(
                    "{n} {} · {}",
                    if i == 3 { "sessions" } else { "entries" },
                    if p.learn[i] {
                        "on"
                    } else {
                        "press again to allow"
                    }
                )
            } else {
                desc.into()
            };
            sources = sources.child(row(label, description).child(self.pref_button(
                label,
                key,
                Change::Source(i),
                Some(p.learn[i]),
                cx,
            )));
        }
        let buttons = div()
            .px(px(16.))
            .py(px(12.))
            .flex()
            .flex_wrap()
            .gap(px(4.))
            .child(self.pref_button(
                if first { "Save and start" } else { "Save" },
                "Enter",
                Change::Save,
                None,
                cx,
            ))
            .child(self.pref_button(
                if first {
                    "Just give me the terminal"
                } else {
                    "Cancel"
                },
                "Esc",
                Change::Cancel,
                None,
                cx,
            ));
        div()
            .absolute()
            .left(px(area.x))
            .top(px(area.y))
            .w(px(area.w))
            .h(px(area.h))
            .occlude()
            .bg(rgb(t.colors.background))
            .flex()
            .flex_col()
            .justify_end()
            .px(px(24.))
            .py(px(20.))
            .child(
                div()
                    .id("settings")
                    .max_h_full()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .text_size(px(t.font * 22. / 13.))
                            .line_height(px(t.font * 32. / 13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(if first {
                                "Nothing to set up"
                            } else {
                                "Settings"
                            }),
                    )
                    .child(div().text_color(rgb(t.muted)).mb(px(20.)).child(if first {
                        "This is a working terminal already. The rest is optional."
                    } else {
                        "Saved on this computer in ~/.burl/settings.toml."
                    }))
                    .child(
                        div()
                            .rounded(px(t.radius))
                            .border_1()
                            .border_color(rgb(t.soft))
                            .bg(rgb(t.raised))
                            .child(found)
                            .child(sources)
                            .child(buttons),
                    ),
            )
    }
}
