use super::*;
#[path = "models_router.rs"]
mod models_router;
use burl_core::{
    InputMode,
    model::{ANSWER, Ask, DEFAULT_MODEL, LABELS, Prompt, WINDOW},
};
use burl_harness::models::{self, Kind, Model, Server};
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Page {
    Models,
    Context,
    Exact,
    Taste,
    Memory,
    Sync,
    Routine,
}
impl Page {
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Models => "Models",
            Self::Taste => "Taste",
            Self::Memory => "Project memory",
            Self::Sync => "Sync",
            Self::Routine => "Your skills",
            _ => "/context",
        }
    }
}
#[derive(Default)]
pub(super) struct Local {
    pub(super) router: burl_harness::router::Router,
    paste: Option<burl_harness::router::SignIn>,
    auth_id: u64,
    signing: bool,
    usage: Option<String>,
    pub(super) page: Option<Page>,
    pub(super) current: Option<Model>,
    servers: Vec<Server>,
    downloads: Vec<(&'static str, &'static str)>,
    pub(super) prompt: Option<Arc<Prompt>>,
    query: String,
    status: String,
    loading: bool,
    warming: bool,
    warmed: bool,
    revision: u64,
}
impl Workspace {
    fn select_model(&mut self, model: Option<Model>, cx: &mut Context<Self>) {
        self.models.warmed = false;
        self.models.current = model;
        for pane in self.panes.values() {
            pane.update(cx, |s, cx| {
                s.local = self.models.current.clone();
                s.cached = None;
                cx.notify()
            });
        }
        cx.notify();
    }
    pub(super) fn look_again(&mut self, cx: &mut Context<Self>) {
        if self.models.loading {
            return;
        }
        self.models.loading = true;
        self.models.status = "Looking for local servers…".into();
        let other = self
            .models
            .servers
            .iter()
            .find(|s| s.kind == Kind::Other)
            .map(|s| s.addr);
        let job = cx.background_spawn(async move {
            let mut servers = models::discover();
            if let Some(addr) = other
                && let Ok(s) = models::probe(Kind::Other, &addr.to_string())
            {
                servers.push(s)
            }
            (servers, models::downloads())
        });
        cx.spawn(async move |this, cx| {
            let (servers, downloads) = job.await;
            let _ = this.update(cx, |this, cx| {
                let previous = this.models.current.as_ref();
                let model = servers
                    .iter()
                    .flat_map(|s| &s.models)
                    .find(|m| previous.is_some_and(|p| p.addr == m.addr && p.name == m.name))
                    .cloned()
                    .or_else(|| models::preferred(&servers));
                this.models.loading = false;
                this.models.servers = servers;
                this.models.downloads = downloads;
                this.models.status = if this.models.servers.iter().any(|s| !s.models.is_empty()) {
                    "Select a server to cycle through its models, or type /model and a name."
                } else {
                    "Shell and skills are ready. Start a local server, then choose Look again."
                }
                .into();
                this.select_model(model, cx);
            });
        })
        .detach()
    }
    pub(super) fn warm_if_needed(&mut self, cx: &mut Context<Self>) {
        if self.models.warming || self.models.warmed || self.models.page.is_some() {
            return;
        }
        let Some(mut model) = self.models.current.clone() else {
            return;
        };
        let pane = self.active().read(cx);
        let value = pane.composer.input.read(cx).value();
        if pane.editing_plan.is_some()
            || pane.task.as_ref().is_some_and(run_sheet::RunView::active)
            || pane.composer.mode(&value) != InputMode::Request
        {
            return;
        }
        self.models.warming = true;
        let job = cx.background_spawn(async move {
            let result = model.warm();
            (model, result)
        });
        cx.spawn(async move |this, cx| {
            let (model, result) = job.await;
            let _ = this.update(cx, |this, cx| {
                this.models.warming = false;
                if this
                    .models
                    .current
                    .as_ref()
                    .is_some_and(|m| m.addr == model.addr && m.name == model.name)
                {
                    this.models.warmed = true;
                    if result.is_ok() {
                        for pane in this.panes.values() {
                            pane.update(cx, |s, cx| {
                                s.local = Some(model.clone());
                                cx.notify()
                            });
                        }
                        this.models.current = Some(model);
                    } else {
                        this.models.status =
                            "Could not warm the model. Check the server and look again.".into();
                    }
                    cx.notify();
                }
            });
        })
        .detach()
    }
    pub(super) fn open_models(&mut self, line: &str, w: &mut Window, cx: &mut Context<Self>) {
        let (name, query) = line.split_once(' ').unwrap_or((line, ""));
        let query = query.trim();
        self.dialog = None;
        self.overlay = false;
        if matches!(name, "/taste" | "/memory" | "/sync" | "/learn" | "/forget") {
            self.open_personal(name, query, w, cx);
            return;
        }
        if name == "/context" || name == "/compact" {
            self.models.query = query.into();
            self.models.page = Some(Page::Context);
            self.refresh_context(if name == "/compact" { "S" } else { "" }, cx);
        } else {
            self.models.page = Some(Page::Models);
            if name == "/local" {
                if !self.preferences.local_only {
                    self.remote_action("B", cx);
                }
                self.models.status = "Stay on this machine is on. No OpenRouter requests.".into();
            } else if name == "/usage" {
                self.remote_action("U", cx);
            } else if !query.is_empty() {
                if let Some(m) = self
                    .models
                    .servers
                    .iter()
                    .flat_map(|s| &s.models)
                    .find(|m| m.name.eq_ignore_ascii_case(query))
                    .cloned()
                {
                    self.select_model(Some(m), cx);
                    self.models.status = "Model selected for this session.".into();
                } else if self.models.router.choose(query) {
                    self.models.status =
                        format!("OpenRouter will offer {query} for one reviewed step.");
                } else if ["http://", "localhost:", "127.", "[::1]:"]
                    .iter()
                    .any(|p| query.starts_with(p))
                {
                    let addr = query.to_owned();
                    let job = cx.background_spawn(async move { models::probe(Kind::Other, &addr) });
                    cx.spawn(async move|this,cx|{
              let found=job.await;
              let _=this.update(cx,|this,cx|{
                match found{
                  Ok(s) if !s.models.is_empty()=>{
                    this.select_model(s.models.first().cloned(),cx);
                    this.models.servers.retain(|v|v.kind!=Kind::Other);
                    this.models.servers.push(s);this.models.status="Local server added for this session.".into();
                  }
                  _=>this.models.status="No models found. Use a loopback address such as 127.0.0.1:8080.".into(),
                }
                cx.notify();
              });
            }).detach();
                } else {
                    self.models.status =
                        "No local model with that name. Choose a server or look again.".into();
                }
            }
        }
        self.active().update(cx, |s, cx| {
            s.composer.message = Some(
                if self.models.page == Some(Page::Models) {
                    "Type a model name to switch · Enter"
                } else {
                    "Type a request to preview it · Enter"
                }
                .into(),
            );
            s.focus(w, cx);
        });
        cx.notify()
    }
    fn refresh_context(&mut self, key: &str, cx: &mut Context<Self>) {
        self.models.revision += 1;
        let revision = self.models.revision;
        let line = self.models.query.clone();
        let mut req = self.active().update(cx, |s, _| {
            if key == "C" {
                s.turns.clear();
            } else if key == "S" {
                for turn in &mut s.turns {
                    turn.output.clear();
                }
            }
            s.model_request(&line)
        });
        self.models.prompt = None;
        let job = cx.background_spawn(async move {
            req.populate_context();
            req.context.prompt(&line, Ask::Pick, &[], "")
        });
        cx.spawn(async move |this, cx| {
            let prompt = job.await;
            let _ = this.update(cx, |this, cx| {
                if this.models.revision == revision {
                    match prompt {
                        Ok(p) => this.models.prompt = Some(Arc::new(p)),
                        Err(e) => this.models.status = e.to_string(),
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }
    pub(super) fn model_key(
        &mut self,
        k: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(page) = self.models.page else {
            return false;
        };
        let key = k.key.as_str();
        let input = self.active().read(cx).composer.input.read(cx);
        if input.is_composing() {
            return false;
        }
        if matches!(
            page,
            Page::Taste | Page::Sync | Page::Memory | Page::Routine
        ) {
            return self.personal_key(page, k, w, cx);
        }
        if key == "escape" {
            self.model_action("Esc", w, cx);
            return true;
        }
        if key == "enter" && input.value().is_empty() {
            return true;
        }
        if key == "enter" && !input.value().is_empty() {
            let line = input.value().to_string();
            self.active()
                .update(cx, |s, cx| s.composer.set(String::new(), w, cx));
            if matches!(line.as_str(), "/local" | "/usage")
                || line.starts_with("/model")
                || line.starts_with("/context")
            {
                self.open_models(&line, w, cx);
            } else if page == Page::Models {
                self.open_models(&format!("/model {line}"), w, cx);
            } else {
                self.open_models(&format!("/context {line}"), w, cx);
            }
            return true;
        }
        if input.value().is_empty()
            && page == Page::Models
            && k.modifiers.alt
            && matches!(
                key,
                "d" | "5" | "6" | "7" | "8" | "o" | "k" | "p" | "x" | "u" | "t" | "b" | "m"
            )
        {
            self.model_action(&key.to_ascii_uppercase(), w, cx);
            return true;
        }
        if !input.value().is_empty() || k.modifiers.control || k.modifiers.alt {
            return false;
        }
        let key = key.to_ascii_uppercase();
        if (page == Page::Models && matches!(key.as_str(), "1" | "2" | "3" | "4" | "L"))
            || (page != Page::Models && matches!(key.as_str(), "R" | "S" | "C" | "F" | "A"))
        {
            self.model_action(&key, w, cx);
            return true;
        }
        false
    }
    fn model_action(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) {
        match key {
            "O" | "K" | "P" | "X" | "U" | "T" | "B" | "M" => self.remote_action(key, cx),
            "Esc" => {
                self.cancel_login();
                self.models.page = None;
                self.active().update(cx, |s, cx| {
                    s.composer.message = None;
                    s.focus(w, cx)
                });
            }
            "L" => self.look_again(cx),
            "1" | "2" | "3" | "4" => {
                let kind = match key {
                    "1" => Kind::Ollama,
                    "2" => Kind::Studio,
                    "3" => Kind::Llama,
                    _ => Kind::Other,
                };
                let server = self.models.servers.iter().find(|s| s.kind == kind);
                if let Some(server) = server.filter(|s| !s.models.is_empty()) {
                    let next = server
                        .models
                        .iter()
                        .position(|m| {
                            self.models
                                .current
                                .as_ref()
                                .is_some_and(|p| p.addr == m.addr && p.name == m.name)
                        })
                        .map_or(0, |i| (i + 1) % server.models.len());
                    let m = server.models[next].clone();
                    self.models.status = format!("Selected {} for this session.", m.name);
                    self.select_model(Some(m), cx);
                } else if kind == Kind::Other {
                    self.models.status =
                        "Enter a loopback address and port, for example 127.0.0.1:8080.".into();
                    self.active().update(cx, |s, cx| {
                        s.composer.set("/model ".into(), w, cx);
                        s.focus(w, cx);
                    });
                } else {
                    self.look_again(cx)
                }
            }
            "R" => {
                self.models.page = Some(if self.models.page == Some(Page::Exact) {
                    Page::Context
                } else {
                    Page::Exact
                })
            }
            "A" => {
                if let Some(p) = self
                    .active()
                    .read(cx)
                    .task
                    .as_ref()
                    .and_then(|v| v.sheet.prompt.clone())
                {
                    self.models.prompt = Some(p);
                    self.models.revision += 1;
                    self.models.page = Some(Page::Exact);
                }
            }
            "S" | "C" => {
                self.models.page = Some(Page::Context);
                self.refresh_context(key, cx);
            }
            "F" => {
                self.models.page = None;
                self.active().update(cx, |s, cx| {
                    if let Some(i) = s.blocks.entries.len().checked_sub(1) {
                        s.blocks.select(i, s.theme.line, s.height);
                        cx.notify();
                    }
                });
            }
            "D" | "5" | "6" | "7" | "8" if !self.models.loading => {
                if let Some(server) = self
                    .models
                    .servers
                    .iter()
                    .find(|s| s.kind == Kind::Ollama)
                    .cloned()
                {
                    let i = key.parse::<usize>().unwrap_or(4) - 4;
                    let Some(&(model, _)) = self.models.downloads.get(i) else {
                        return;
                    };
                    if server.models.iter().any(|m| m.name == model) {
                        return;
                    }
                    self.models.status = format!("Downloading {model} through Ollama…");
                    self.models.loading = true;
                    let job = cx.background_spawn(async move { server.pull(model) });
                    cx.spawn(async move |this, cx| {
                        let result = job.await;
                        let _ = this.update(cx, |this, cx| {
                            this.models.loading = false;
                            match result {
                                Ok(()) => this.look_again(cx),
                                Err(e) => this.models.status = format!("Download failed · {e}"),
                            }
                            cx.notify();
                        });
                    })
                    .detach()
                } else if key == "D" {
                    cx.open_url("https://ollama.com/download")
                }
            }
            _ => {}
        }
        cx.notify()
    }
    pub(super) fn model_view(
        &self,
        page: Page,
        a: Area,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let local = &self.models;
        let shell = self.active().read(cx);
        let t = self.theme;
        let wide = a.w >= 810.;
        let button = |label: String, key: &'static str| {
            let hint = if matches!(
                key,
                "D" | "5" | "6" | "7" | "8" | "O" | "K" | "P" | "X" | "U" | "T" | "B" | "M"
            ) {
                format!("Alt {key}")
            } else {
                key.into()
            };
            div()
                .id(key)
                .role(gpui::Role::Button)
                .aria_label(format!("{label} {hint}"))
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(12.))
                .border_1()
                .border_color(rgb(t.strong))
                .rounded(px(6.))
                .px(px(12.))
                .min_h(px(28.))
                .hover(move |v| v.bg(rgb(t.hover)))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(label))
                .child(
                    div()
                        .font_family("Lilex")
                        .text_color(rgb(t.muted))
                        .child(hint),
                )
                .on_click(cx.listener(move |this, _, w, cx| this.model_action(key, w, cx)))
        };
        let muted = |v: String| div().text_color(rgb(t.muted)).child(v);
        let heading = |v: &'static str| {
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(t.font * 1.23))
                .child(v)
        };
        let mut body = div()
            .id("model-page")
            .absolute()
            .left(px(a.x))
            .top(px(a.y))
            .w(px(a.w))
            .h(px(a.h))
            .occlude()
            .overflow_y_scroll()
            .bg(rgb(t.colors.background))
            .p(px(if wide { 26. } else { 14. }));
        let mut top = div().flex().items_center().gap(px(10.)).mb(px(14.));
        if page == Page::Models {
            top = top
                .child(
                    div()
                        .flex_1()
                        .child(
                            div()
                                .text_size(px(t.font * 1.7))
                                .line_height(px(34.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("Models"),
                        )
                        .child(muted(
                            "Each request stops at the first layer that can settle it".into(),
                        )),
                )
                .child(button("Look again".into(), "L"));
        } else {
            top = top
                .child(div().flex_1().child(heading("/context")))
                .when(wide, |v| {
                    v.child(muted(if page == Page::Exact {
                        "The exact messages, after masking".into()
                    } else {
                        "What the next request would send".into()
                    }))
                });
        }
        body = body.child(top.child(button("Close".into(), "Esc")));
        let panel = || {
            div()
                .rounded(px(10.))
                .bg(rgb(t.raised))
                .border_1()
                .border_color(rgb(t.soft))
                .overflow_hidden()
        };
        let row = || {
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .min_h(px(43.))
                .py(px(6.))
                .border_b_1()
                .border_color(rgb(t.soft))
        };
        if page == Page::Models {
            let selected = local.current.as_ref();
            let account = local.router.account();
            let remote_on = !account.local && account.balance.is_some();
            let mut table = panel();
            for (title, reason, detail, cost, icon) in [
                (
                    "Shell",
                    "It is already a command",
                    if shell.composer.programs.shell.is_empty() {
                        shell.title.clone()
                    } else {
                        shell.composer.programs.shell.clone()
                    },
                    "No model".into(),
                    "shell",
                ),
                (
                    "Skills",
                    "It matches something ready-made",
                    format!("{} built in", burl_core::catalog::SKILLS.len()),
                    "No model".into(),
                    "skill",
                ),
                (
                    "Local model",
                    "It needs blanks filled, or one command written",
                    selected
                        .map(|m| format!("{} on {}", m.name, m.kind.label()))
                        .unwrap_or_else(|| "No model selected".into()),
                    selected.and_then(|m| m.bytes).map_or_else(
                        || "On this computer".into(),
                        |bytes| format!("Free, {:.1} GB", bytes as f64 / 1e9),
                    ),
                    "local",
                ),
                (
                    "OpenRouter",
                    "After two local tries, or by request",
                    if remote_on {
                        account
                            .selected
                            .as_ref()
                            .map_or_else(|| "No model".into(), |m| m.name.clone())
                    } else {
                        "Off".into()
                    },
                    if account.free {
                        "Free only".into()
                    } else {
                        "Ask first".into()
                    },
                    "remote",
                ),
            ] {
                let asset = match (icon, t.light) {
                    ("remote", true) => "remote-light.svg",
                    ("remote", false) => "remote.svg",
                    ("local", true) => "local-light.svg",
                    ("local", false) => "local.svg",
                    ("skill", true) => "skill-light.svg",
                    ("skill", false) => "skill.svg",
                    (_, true) => "ring-light.svg",
                    _ => "ring.svg",
                };
                table = table.child(
                    row()
                        .px(px(16.))
                        .child(
                            svg()
                                .path(asset)
                                .size(px(16.))
                                .text_color(rgb(t.colors.cursor)),
                        )
                        .child(
                            div()
                                .w(px(130.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title),
                        )
                        .when(wide, |d| {
                            d.child(div().flex_1().text_color(rgb(t.muted)).child(reason))
                        })
                        .child(
                            div()
                                .when(wide, |d| d.w(px(215.)))
                                .when(!wide, |d| d.flex_1())
                                .child(detail),
                        )
                        .when(wide, |d| {
                            d.child(
                                div()
                                    .w(px(118.))
                                    .text_right()
                                    .text_color(rgb(t.faint))
                                    .child(cost),
                            )
                        }),
                );
            }
            let mut servers = div().flex_1().min_w_0().child(heading("On this computer"));
            for (kind, addr, key) in [
                (Kind::Ollama, "127.0.0.1:11434", "1"),
                (Kind::Studio, "localhost:1234", "2"),
                (Kind::Llama, "127.0.0.1:9931 or 8080", "3"),
                (Kind::Other, "Local OpenAI format", "4"),
            ] {
                let hit = local.servers.iter().find(|s| s.kind == kind);
                let label = hit.map_or_else(
                    || {
                        if kind == Kind::Other {
                            addr.into()
                        } else {
                            format!("{addr}, not running")
                        }
                    },
                    |s| {
                        format!(
                            "{}, {} model{}",
                            s.addr,
                            s.models.len(),
                            if s.models.len() == 1 { "" } else { "s" }
                        )
                    },
                );
                let action = if hit.is_some_and(|s| !s.models.is_empty()) {
                    "Choose"
                } else if kind == Kind::Other {
                    "Add"
                } else {
                    "Look again"
                };
                servers = servers.child(
                    row()
                        .child(div().w(px(122.)).child(kind.label()))
                        .child(div().flex_1().min_w_0().child(muted(label)))
                        .child(button(action.into(), key)),
                );
            }
            let window = selected.and_then(|m| m.window);
            let size = window.map_or_else(
                || "Window unknown".to_string(),
                |n| format!("{} tokens in use", number(n)),
            );
            let max = selected
                .and_then(|m| m.maximum)
                .map_or_else(String::new, |m| format!(", {} at most", number(m)));
            if selected.is_some_and(|m| m.kind == Kind::Ollama) {
                servers = servers.child(
                    row()
                        .child(div().w(px(122.)).child("Keep it loaded"))
                        .child(muted("15 minutes after the last request".into())),
                );
            }
            servers = servers.child(
                row()
                    .child(div().w(px(122.)).child("Window"))
                    .child(muted(format!("{size}{max}"))),
            );
            if window.is_some_and(|n| n < WINDOW) {
                servers=servers.child(div().pt(px(8.)).text_color(rgb(t.warning)).child("Reload with context length 8,192 in LM Studio or start llama.cpp with -c 8192. Then look again."));
            }
            let mut choices = div().flex_1().min_w_0().child(heading("Local models"));
            let ollama = local.servers.iter().find(|s| s.kind == Kind::Ollama);
            if ollama.is_none() {
                choices = choices
                    .child(
                        row()
                            .child(div().flex_1().child(format!("{DEFAULT_MODEL} · 4.0 GB")))
                            .child(button("Get Ollama".into(), "D")),
                    )
                    .child(div().mt(px(8.)).child(muted(
                        "Install and start Ollama, then look again to download this model.".into(),
                    )));
            } else {
                for (i, &(name, size)) in local.downloads.iter().enumerate() {
                    let here = ollama.is_some_and(|s| s.models.iter().any(|m| m.name == name));
                    choices = choices.child(
                        row()
                            .child(div().flex_1().child(name))
                            .child(muted(size.into()))
                            .when(!here && !local.loading, |d| {
                                d.child(button("Download".into(), ["D", "5", "6", "7", "8"][i]))
                            })
                            .when(here, |d| {
                                d.child(div().text_color(rgb(t.colors.cursor)).child("Installed"))
                            }),
                    );
                }
            }
            if let Some(model) = selected {
                choices = choices
                    .child(
                        div()
                            .mt(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Selected model"),
                    )
                    .child(muted(format!("{} · {}", model.name, model.addr)));
            }
            let mut remote = div().flex_1().min_w_0().child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(heading("OpenRouter"))
                    .child(
                        div()
                            .flex_1()
                            .text_color(rgb(t.colors.cursor))
                            .child(if remote_on { "Connected" } else { "Off" }),
                    )
                    .when(account.balance.is_some(), |d| {
                        d.child(button("Disconnect".into(), "X"))
                    }),
            );
            if !account.local {
                if let Some(b) = account.balance.as_ref() {
                    remote = remote.child(
                        row()
                            .child(div().flex_1().child(format!(
                                "USD {:.3} of {:.2} used · ends {}",
                                b.usage, b.limit, b.expires
                            )))
                            .child(button("Refresh".into(), "K")),
                    );
                    if let Some(p) = account.selected.as_ref() {
                        remote = remote.child(
                            row()
                                .child(div().flex_1().child(p.name.clone()).child(muted(format!(
                                    "USD {:.3} in / {:.3} out per million",
                                    p.input * 1e6,
                                    p.output * 1e6
                                ))))
                                .child(button("Next".into(), "M")),
                        );
                    } else {
                        remote = remote.child(muted("No eligible model is available.".into()));
                    }
                } else {
                    remote = remote
                        .child(
                            row()
                                .child(div().flex_1().child("USD 10 limit · 90 days"))
                                .child(button("Sign in".into(), "O")),
                        )
                        .child(
                            row()
                                .flex_wrap()
                                .child(button(
                                    if local.paste.is_some() {
                                        "Paste code"
                                    } else {
                                        "Use a code"
                                    }
                                    .into(),
                                    "P",
                                ))
                                .child(button("Use saved key".into(), "K")),
                        );
                }
                remote = remote
                    .child(
                        row()
                            .child(div().flex_1().child("Never train on my data"))
                            .child(muted("Always on".into())),
                    )
                    .child(
                        row()
                            .child(div().flex_1().child("Ask before sending"))
                            .child(muted("Every time".into())),
                    )
                    .child(
                        row()
                            .child(div().flex_1().child("Keep it free"))
                            .child(button(if account.free { "On" } else { "Off" }.into(), "T")),
                    );
            }
            remote = remote
                .child(
                    row()
                        .child(div().flex_1().child("Stay on this machine"))
                        .child(button(if account.local { "On" } else { "Off" }.into(), "B")),
                )
                .child(
                    row()
                        .child(div().flex_1().child("Tokens and spend"))
                        .child(button("Usage".into(), "U")),
                );
            if let Some(usage) = &local.usage {
                remote = remote.child(div().pt(px(8.)).child(muted(usage.clone())));
            }
            body = body
                .child(table)
                .child(
                    div()
                        .mt(px(26.))
                        .flex()
                        .when(!wide, |d| d.flex_col())
                        .gap(px(if wide { 40. } else { 18. }))
                        .child(servers.child(div().mt(px(16.)).child(choices)))
                        .child(remote),
                )
                .child(
                    div()
                        .pt(px(18.))
                        .text_color(rgb(t.muted))
                        .child(local.status.clone()),
                );
        } else if let Some(p) = &local.prompt {
            let total = p.sizes.iter().sum::<usize>();
            let cached = shell.cached.map_or_else(
                || "Estimates before tokenization".into(),
                |n| format!("{} tokens reused on the last call", number(n as usize)),
            );
            let mut buttons = div()
                .flex()
                .items_center()
                .flex_wrap()
                .gap(px(8.))
                .mt(px(12.))
                .border_t_1()
                .border_color(rgb(t.soft))
                .pt(px(12.))
                .child(button(
                    if page == Page::Exact {
                        "Show sizes"
                    } else {
                        "Read it exactly"
                    }
                    .into(),
                    "R",
                ))
                .child(button("Shorten".into(), "S"))
                .child(button("Clear conversation".into(), "C"));
            if shell
                .task
                .as_ref()
                .is_some_and(|v| v.sheet.prompt.is_some())
            {
                buttons = buttons.child(button("Last send".into(), "A"));
            }
            if !shell.blocks.entries.is_empty() {
                buttons = buttons.child(button("Full output".into(), "F"));
            }
            let notes = format!(
                "{} hidden · {} tokens reserved for the answer{}",
                p.hidden,
                number(ANSWER),
                if p.trimmed { " · Shortened" } else { "" }
            );
            if page == Page::Exact {
                body = body.child(
                    panel()
                        .p(px(16.))
                        .child(buttons)
                        .child(div().mt(px(16.)).font_family("Lilex").child("System"))
                        .child(
                            div()
                                .text_color(rgb(t.muted))
                                .font_family("Lilex")
                                .child(p.system()),
                        )
                        .child(div().mt(px(16.)).font_family("Lilex").child("User"))
                        .child(
                            div()
                                .text_color(rgb(t.muted))
                                .font_family("Lilex")
                                .child(p.parts[6].clone()),
                        ),
                );
            } else {
                let colors = [
                    t.muted,
                    t.strong,
                    t.muted,
                    t.strong,
                    t.colors.cursor,
                    t.strong,
                    t.colors.foreground,
                ];
                let mut bar = div()
                    .flex()
                    .h(px(14.))
                    .mt(px(10.))
                    .mb(px(8.))
                    .rounded(px(4.))
                    .overflow_hidden()
                    .bg(rgb(t.raised));
                let mut parts = panel().p(px(16.));
                for (i, (name, desc)) in LABELS
                    .iter()
                    .zip([
                        "How to answer, and what it may never do",
                        "One line for each skill",
                        "25 good answers for this shell",
                        "Operating system, shell and tools found",
                        "Habits for this project",
                        "Your requests and what ran",
                        "Folder, branch, last exit code and output",
                    ])
                    .enumerate()
                {
                    let n = p.sizes[i];
                    if n > 0 {
                        bar = bar.child(
                            div()
                                .h_full()
                                .w(gpui::relative(n as f32 / WINDOW as f32))
                                .bg(rgb(colors[i]))
                                .border_r_1()
                                .border_color(rgb(t.colors.background)),
                        );
                    }
                    let frequency = match i {
                        0..=2 => "Same every time",
                        3 | 4 => "Same this session",
                        5 => "Added to each turn",
                        _ => "New each time",
                    };
                    parts = parts.child(
                        div()
                            .flex()
                            .items_center()
                            .min_h(px(34.))
                            .gap(px(12.))
                            .child(div().size(px(10.)).rounded(px(2.)).bg(rgb(colors[i])))
                            .child(
                                div()
                                    .w(px(150.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(*name),
                            )
                            .child(div().flex_1().text_color(rgb(t.muted)).child(desc))
                            .when(wide, |d| {
                                d.child(div().w(px(176.)).text_color(rgb(t.faint)).child(frequency))
                            })
                            .child(
                                div()
                                    .w(px(66.))
                                    .text_right()
                                    .font_family("Lilex")
                                    .child(number(n)),
                            ),
                    );
                }
                body = body
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap(px(12.))
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(t.font * 1.25))
                                    .child(format!("About {} of 8,192 tokens", number(total))),
                            )
                            .child(muted(cached)),
                    )
                    .child(bar)
                    .child(parts.child(buttons))
                    .child(div().pt(px(10.)).text_color(rgb(t.muted)).child(notes));
            }
        } else {
            body = body.child(local.status.clone());
        }
        body
    }
}
fn number(n: usize) -> String {
    if n < 1000 {
        n.to_string()
    } else {
        format!("{},{:03}", number(n / 1000), n % 1000)
    }
}
