use super::*;
use burl_core::release::Release;
use burl_harness::updates;
use std::time::Instant;

#[derive(Default)]
pub(super) struct Notice {
    checked: Option<Instant>,
    ready: Option<Release>,
    busy: bool,
    message: Option<&'static str>,
}

fn directory() -> anyhow::Result<std::path::PathBuf> {
    window::storage()
        .map(|p| p.with_file_name("updates"))
        .ok_or_else(|| anyhow::anyhow!("No update folder"))
}
impl Workspace {
    pub(super) fn check_updates(&mut self, cx: &mut Context<Self>) {
        if !cfg!(windows) || !self.preferences.updates || !self.preferences.welcomed {
            if !self.update.busy {
                self.update = Notice::default();
            }
            return;
        }
        if self.update.busy
            || self
                .update
                .checked
                .is_some_and(|time| time.elapsed() < Duration::from_secs(86400))
        {
            return;
        }
        self.update.checked = Some(Instant::now());
        let task = cx.background_spawn(async { updates::check(&directory()?) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if !this.preferences.updates || this.update.busy {
                    return;
                }
                match result {
                    Ok(data) => {
                        this.update.ready = data;
                        this.update.message = None;
                    }
                    Err(_) => this.update.message = Some("Couldn’t check for updates"),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn install_update(&mut self, cx: &mut Context<Self>) {
        if !self.preferences.updates || self.update.busy {
            return;
        }
        let Some(release) = self.update.ready.clone() else {
            return;
        };
        self.update.busy = true;
        self.update.message = Some("Checking download…");
        let task = cx.background_spawn(async move { updates::install(&directory()?, &release) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.update.busy = false;
                if result.is_ok() {
                    this.update.ready = None;
                    this.update.message = Some("Installer opened");
                } else {
                    this.update.message = Some("Download failed. Retry");
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn update_row(&self, cx: &Context<Self>) -> Option<gpui::AnyElement> {
        if !self.preferences.updates {
            return None;
        }
        let t = self.theme;
        let name = if let Some(message) = self.update.message {
            message.to_string()
        } else {
            format!("{} is out", self.update.ready.as_ref()?.version)
        };
        let clickable = self.update.ready.is_some() && !self.update.busy;
        Some(
            div()
                .id("update")
                .flex_none()
                .h(px(32.))
                .flex()
                .items_center()
                .px(px(10.))
                .gap(px(4.))
                .text_size(px(t.small))
                .text_color(rgb(t.muted))
                .child(div().flex_1().truncate().child(name))
                .when(clickable, |d| {
                    d.role(gpui::Role::Button)
                        .aria_label("Download and start update Alt Shift U")
                        .cursor_pointer()
                        .rounded(px(6.))
                        .hover(move |d| d.bg(rgb(t.hover)))
                        .text_color(rgb(t.colors.cursor))
                        .child(
                            div()
                                .text_color(rgb(t.faint))
                                .font_family("Lilex")
                                .child("Alt Shift U"),
                        )
                        .on_click(cx.listener(|this, _, w, cx| this.action(Action::Update, w, cx)))
                })
                .into_any_element(),
        )
    }
}
