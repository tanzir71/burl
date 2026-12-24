use burl_term::Palette;
use gpui::{
    App, AssetSource, Bounds, SharedString, Window, WindowBounds, WindowControlArea, div, point,
    prelude::*, px, rgb, size, svg,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    borrow::Cow, collections::BTreeMap, fs, path::PathBuf, sync::mpsc, thread, time::Duration,
};

#[derive(Clone, Copy)]
pub struct Theme {
    pub colors: Palette,
    pub light: bool,
    pub muted: u32,
    pub faint: u32,
    pub hover: u32,
    pub danger: u32,
    pub hard: u32,
    pub raised: u32,
    pub soft: u32,
    pub strong: u32,
    pub radius: f32,
    pub small: f32,
    pub failed_bar: f32,
    pub font: f32,
    pub line: f32,
    pub bar: f32,
    pub control: f32,
    pub width: f32,
    pub height: f32,
    pub sunken: u32,
    pub pane_bg: u32,
    pub warning: u32,
    pub leaves: u32,
    pub ink: u32,
    pub tint: u32,
    pub sidebar: f32,
    pub row: f32,
    pub shelf: f32,
}
impl Theme {
    pub fn zoomed(self, steps: i8) -> Self {
        let mut t = self;
        let scale = 1. + f32::from(steps.clamp(-2, 10)) * 0.1;
        t.font *= scale;
        t.small *= scale;
        t.line *= scale;
        let extra = (t.small - self.small).max(0.);
        t.shelf += extra;
        t.sidebar += extra * 6.;
        t.row += extra * 6.;
        t
    }
    pub fn editor(self) -> gpui_base::input::InputEditorStyle {
        gpui_base::input::InputEditorStyle {
            foreground: rgb(self.colors.foreground).into(),
            muted_foreground: rgb(self.faint).into(),
            background: rgb(self.raised).into(),
            border: rgb(self.soft).into(),
            selection: rgb(self.strong).into(),
            caret: rgb(self.colors.cursor).into(),
            ..Default::default()
        }
    }
    pub fn load() -> Self {
        Self::appearance(false)
    }
    pub fn appearance(light: bool) -> Self {
        let t: Value = serde_json::from_str(include_str!("../../../assets/tokens.json")).unwrap();
        let parse = |v: &Value| {
            u32::from_str_radix(v.as_str().unwrap().trim_start_matches('#'), 16).unwrap()
        };
        let color = |k: &str| parse(&t["color"][k][if light { "light" } else { "dark" }]);
        let number = |v: &Value| v.as_f64().unwrap() as f32;
        let mut ansi = std::array::from_fn(|i| parse(&t["terminal"]["ansi_dark"][i]));
        if light {
            // The token set has no separate light ANSI table.
            for (index, token) in [
                "text/main",
                "risk/hard",
                "accent/glass",
                "risk/changes",
                "risk/leaves",
                "risk/hard",
                "accent/glass",
                "bg/sunken",
            ]
            .iter()
            .enumerate()
            {
                ansi[index] = color(token);
                ansi[index + 8] = color(token);
            }
            ansi[8] = color("text/faint");
            ansi[15] = color("bg/raised");
        }
        Self {
            light,
            colors: Palette {
                ansi,
                foreground: color("text/main"),
                background: color("bg/window"),
                cursor: color("accent/glass"),
            },
            muted: color("text/muted"),
            faint: color("text/faint"),
            hover: color("bg/hover"),
            danger: color("bg/danger"),
            hard: color("risk/hard"),
            raised: color("bg/raised"),
            soft: color("line/soft"),
            strong: color("line/strong"),
            radius: number(&t["radius"]["window"]),
            small: number(&t["type"]["ui-small"]["size"]),
            failed_bar: number(&t["size"]["failed_bar"]),
            font: number(&t["type"]["code-body"]["size"]),
            line: number(&t["type"]["code-body"]["line"]),
            bar: number(&t["size"]["top_bar"]),
            control: number(&t["size"]["window_button"]),
            width: number(&t["size"]["window"][0]),
            height: number(&t["size"]["window"][1]),
            sunken: color("bg/sunken"),
            pane_bg: color("bg/window"),
            warning: color("risk/changes"),
            leaves: color("risk/leaves"),
            ink: color("text/on-accent"),
            tint: color("bg/tint"),
            sidebar: number(&t["size"]["thread_list"]),
            row: number(&t["size"]["thread_row_width"]),
            shelf: number(&t["size"]["shelf_row"]),
        }
    }
}

pub struct Icons;
impl AssetSource for Icons {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        let data: &[u8] = match path {
            "github-logo.svg" => include_bytes!("../../../assets/icons/github-logo.svg"),
            "check.svg" => include_bytes!("../../../assets/icons/check.svg"),
            "hand.svg" => include_bytes!("../../../assets/icons/hand-pointing.svg"),
            "pencil.svg" => include_bytes!("../../../assets/icons/pencil-simple.svg"),
            "network.svg" => include_bytes!("../../../assets/icons/arrow-up-right.svg"),
            "warning.svg" => include_bytes!("../../../assets/icons/warning.svg"),
            "mark.svg" => include_bytes!("../../../assets/mark/mark.svg"),
            "search.svg" => include_bytes!("../../../assets/icons/magnifying-glass.svg"),
            "sidebar.svg" => include_bytes!("../../../assets/icons/sidebar-simple.svg"),
            "plus.svg" => include_bytes!("../../../assets/icons/plus.svg"),
            "columns.svg" => include_bytes!("../../../assets/icons/columns.svg"),
            "more.svg" => include_bytes!("../../../assets/icons/dots-three.svg"),
            "right.svg" => include_bytes!("../../../assets/icons/caret-right.svg"),
            "down.svg" => include_bytes!("../../../assets/icons/caret-down.svg"),
            "minus.svg" => include_bytes!("../../../assets/icons/minus.svg"),
            "square.svg" => include_bytes!("../../../assets/icons/square.svg"),
            "x.svg" => include_bytes!("../../../assets/icons/x.svg"),
            "folder.svg" => include_bytes!("../../../assets/icons/folder-simple.svg"),
            "branch.svg" => include_bytes!("../../../assets/icons/git-branch.svg"),
            "ring-light.svg" => include_bytes!("../../../assets/mark/ring-shell-light.svg"),
            "skill-light.svg" => include_bytes!("../../../assets/mark/ring-skill-light.svg"),
            "remote.svg" => include_bytes!("../../../assets/mark/ring-openrouter-dark.svg"),
            "remote-light.svg" => include_bytes!("../../../assets/mark/ring-openrouter-light.svg"),
            "local.svg" => include_bytes!("../../../assets/mark/ring-local-dark.svg"),
            "local-light.svg" => include_bytes!("../../../assets/mark/ring-local-light.svg"),
            "skill.svg" => include_bytes!("../../../assets/mark/ring-skill-dark.svg"),
            "ring.svg" => include_bytes!("../../../assets/mark/ring-shell-dark.svg"),
            _ => return Ok(None),
        };
        Ok(Some(Cow::Borrowed(data)))
    }
    fn list(&self, _: &str) -> anyhow::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

#[cfg(test)]
#[allow(dead_code)]
pub fn title_bar(t: Theme, title: String) -> impl IntoElement {
    let mut bar = div()
        .w_full()
        .h(px(t.bar))
        .flex_none()
        .flex()
        .items_center()
        .text_color(rgb(t.colors.foreground))
        .font_family("SUSE")
        .text_size(px(t.font));
    let label = div()
        .flex_1()
        .h_full()
        .flex()
        .items_center()
        .gap(px(12.))
        .pl(px(18.))
        .window_control_area(WindowControlArea::Drag)
        .child(
            svg()
                .path("mark.svg")
                .size(px(20.))
                .text_color(rgb(t.colors.foreground)),
        )
        .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child("Burl"))
        .child(div().text_color(rgb(t.faint)).child("/"))
        .child(div().text_color(rgb(t.muted)).child(title));
    bar = bar.child(label);
    controls(bar, t)
}
pub fn controls(mut bar: gpui::Div, t: Theme) -> gpui::Div {
    if cfg!(windows) {
        // GPUI maps these hitboxes to HTMINBUTTON, HTMAXBUTTON and HTCLOSE.
        for (icon, area, hover) in [
            ("minus.svg", WindowControlArea::Min, t.hover),
            ("square.svg", WindowControlArea::Max, t.hover),
            ("x.svg", WindowControlArea::Close, t.danger),
        ] {
            bar = bar.child(
                div()
                    .w(px(t.control))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .window_control_area(area)
                    .hover(move |s| s.bg(rgb(hover)))
                    .child(svg().path(icon).size(px(14.)).text_color(rgb(t.muted))),
            );
        }
    }
    bar
}

#[derive(Default, Serialize, Deserialize)]
pub struct Placements {
    last: String,
    displays: BTreeMap<String, Placement>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Placement {
    monitor: String,
    rect: [f32; 4],
    maximized: bool,
}
impl Placement {
    pub fn capture(window: &Window, cx: &App) -> Option<Self> {
        let monitor = window.display(cx)?.uuid().ok()?.to_string();
        let state = window.window_bounds();
        let b = state.get_bounds();
        let rect = [
            b.origin.x.into(),
            b.origin.y.into(),
            b.size.width.into(),
            b.size.height.into(),
        ];
        if rect[2] < 320. || rect[3] < 180. {
            return None;
        }
        Some(Self {
            monitor,
            rect,
            maximized: matches!(state, WindowBounds::Maximized(_)),
        })
    }
}

impl Placements {
    pub fn record(&mut self, next: Placement) {
        self.last = next.monitor.clone();
        self.displays.insert(next.monitor.clone(), next);
    }

    pub fn restore(&self, cx: &App, t: Theme) -> WindowBounds {
        let displays = cx.displays();
        for display in displays
            .iter()
            .filter(|d| d.uuid().is_ok_and(|id| id.to_string() == self.last))
            .chain(&displays)
        {
            let Ok(id) = display.uuid() else { continue };
            let Some(p) = self.displays.get(&id.to_string()) else {
                continue;
            };
            let [x, y, w, h] = p.rect;
            let screen = display.bounds();
            let b = Bounds::new(point(px(x), px(y)), size(px(w), px(h)));
            if w >= 320. && h >= 180. && screen.contains(&point(px(x + w / 2.), px(y + 22.))) {
                return if p.maximized {
                    WindowBounds::Maximized(b)
                } else {
                    WindowBounds::Windowed(b)
                };
            }
        }
        let size = if let Some(d) = cx.primary_display() {
            let area = d.bounds().size;
            size(
                px(t.width).min(area.width * 0.9),
                px(t.height).min(area.height * 0.9),
            )
        } else {
            size(px(t.width), px(t.height))
        };
        WindowBounds::Windowed(Bounds::centered(None, size, cx))
    }
}

pub fn storage() -> Option<PathBuf> {
    let env = |key| std::env::var_os(key).map(PathBuf::from);
    let dir = if cfg!(windows) {
        env("LOCALAPPDATA")?.join("Burl")
    } else if cfg!(target_os = "macos") {
        env("HOME")?.join("Library/Application Support/Burl")
    } else {
        env("XDG_DATA_HOME")
            .or_else(|| env("HOME").map(|p| p.join(".local/share")))?
            .join("burl")
    };
    Some(dir.join("window.json"))
}

pub fn persistence() -> (Placements, mpsc::Sender<Placement>) {
    let (tx, rx) = mpsc::channel::<Placement>();
    let (ready, initial) = mpsc::channel();
    thread::spawn(move || {
        let path = storage();
        let mut state: Placements = path
            .as_ref()
            .and_then(|p| fs::read(p).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let _ = ready.send(Placements {
            last: state.last.clone(),
            displays: state.displays.clone(),
        });
        let Some(path) = path else { return };
        while let Ok(mut next) = rx.recv() {
            while let Ok(newer) = rx.recv_timeout(Duration::from_millis(100)) {
                next = newer;
            }
            state.record(next);
            if fs::create_dir_all(path.parent().unwrap()).is_ok()
                && let Ok(data) = serde_json::to_vec(&state)
            {
                let temp = path.with_extension("tmp");
                if fs::write(&temp, data).is_ok() {
                    let _ = fs::rename(temp, &path);
                }
            }
        }
    });
    // Before starting the UI event loop.
    (initial.recv().unwrap_or_default(), tx)
}
