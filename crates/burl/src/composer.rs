use crate::window::Theme;
use burl_core::{InputMode, Programs};
use gpui::{App, Context, Entity, FontFeatures, FontWeight, Window, div, prelude::*, px, rgb, svg};
use gpui_base::input::{InputAccessibility, Textarea, TextareaState};
use std::{env, fs, path::Path, process::Command, sync::Arc};

// Start before the first frame. PowerShell discovery can take several
// seconds, so publish the PATH snapshot as soon as it is ready.
pub fn index_programs() -> async_channel::Receiver<Arc<Programs>> {
    let (send, updates) = async_channel::bounded(2);
    std::thread::spawn(move || {
        let mut programs = Arc::new(installed());
        if send.try_send(programs.clone()).is_err() {
            return;
        }
        std::sync::LazyLock::force(&burl_core::catalog::SKILLS);
        if cfg!(windows) {
            burl_harness::models::shell_inventory(Arc::make_mut(&mut programs));
            let _ = send.try_send(programs);
        }
    });
    updates
}

fn installed() -> Programs {
    Programs::prepare();
    let mut result = Programs::new();
    for dir in env::split_paths(&env::var_os("PATH").unwrap_or_default()) {
        let Ok(files) = fs::read_dir(dir) else {
            continue;
        };
        for entry in files.flatten() {
            let file = entry.file_name();
            let Some(name) = file.to_str() else { continue };
            if cfg!(windows) {
                if let Some((base, ext)) = name.rsplit_once('.')
                    && ["exe", "ps1", "cmd", "bat", "com"].contains(&ext.to_lowercase().as_str())
                {
                    result.add(base);
                }
            } else {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    if entry
                        .metadata()
                        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
                    {
                        result.add(name);
                    }
                }
            }
        }
    }
    result
}

pub fn repository(folder: &str) -> String {
    let mut git = Command::new("git");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        git.creation_flags(0x08000000);
    }
    let Ok(out) = git
        .current_dir(folder)
        .args([
            "--no-optional-locks",
            "-c",
            "core.fsmonitor=false",
            "status",
            "--porcelain=v2",
            "--branch",
            "--untracked-files=normal",
        ])
        .output()
    else {
        return String::new();
    };
    if !out.status.success() {
        return String::new();
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let branch = text
        .lines()
        .find_map(|s| s.strip_prefix("# branch.head "))
        .unwrap_or_default();
    let changed = text.lines().filter(|l| !l.starts_with('#')).count();
    let mut label = branch.to_owned();
    if let Some(ahead) = text
        .lines()
        .find_map(|l| l.strip_prefix("# branch.ab +"))
        .and_then(|v| v.split_whitespace().next())
        .filter(|n| *n != "0")
    {
        label.push_str(&format!(", {ahead} ahead"));
    }
    if changed > 0 {
        label.push_str(&format!(", {changed} changed"));
        let mut diff = Command::new("git");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            diff.creation_flags(0x08000000);
        }
        if let Ok(out) = diff
            .current_dir(folder)
            .args([
                "--no-optional-locks",
                "-c",
                "core.fsmonitor=false",
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                "--numstat",
                "HEAD",
                "--",
            ])
            .output()
            && out.status.success()
        {
            let mut sizes = [0_u64; 2];
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                for (size, n) in sizes.iter_mut().zip(line.split('\t')) {
                    *size += n.parse::<u64>().unwrap_or_default();
                }
            }
            if sizes != [0, 0] {
                label.push_str(&format!(" +{} −{}", sizes[0], sizes[1]));
            }
        }
    }
    label
}

pub fn suggestions(programs: &Programs, folder: &str, prefix: &str) -> Vec<String> {
    let split = prefix
        .rfind(char::is_whitespace)
        .map_or(0, |i| i + prefix[i..].chars().next().unwrap().len_utf8());
    let (before, token) = prefix.split_at(split);
    let mut list = if before.is_empty() {
        programs.completions(token)
    } else {
        Vec::new()
    };
    let cut = token.rfind(['/', '\\']).map_or(0, |n| n + 1);
    let (base, name) = token.split_at(cut);
    let lower = name.to_lowercase();
    let dir = if base.starts_with("~/") || base.starts_with("~\\") {
        env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
            .map(|home| Path::new(&home).join(&base[2..]))
            .unwrap_or_default()
    } else {
        Path::new(folder).join(base)
    };
    if let Ok(files) = fs::read_dir(dir) {
        for entry in files.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if !name.to_lowercase().starts_with(&lower) || name.chars().any(char::is_control) {
                continue;
            }
            let slash = if entry.path().is_dir() {
                std::path::MAIN_SEPARATOR_STR
            } else {
                ""
            };
            let path = format!("{base}{name}{slash}");
            if path.contains(['\'', '"', '$', ';', '&', '|', '<', '>', '(', ')', '\u{60}']) {
                continue;
            }
            let path = if path.contains(' ') {
                format!("'{path}'")
            } else {
                path
            };
            list.push(format!("{before}{path}"));
        }
    }
    list.sort();
    list.dedup();
    list
}

#[derive(Default)]
pub struct History {
    entries: Vec<String>,
    index: Option<usize>,
    saved: String,
}
impl History {
    pub fn prepend(&mut self, mut older: Vec<String>) {
        if let Some(i) = self.index.as_mut() {
            *i += older.len();
        }
        older.append(&mut self.entries);
        self.entries = older;
    }
    pub fn remember(&mut self, line: &str) {
        if !line.trim().is_empty() && self.entries.last().is_none_or(|s| s != line) {
            self.entries.push(line.into());
        }
        self.index = None;
    }
    pub fn walk(&mut self, older: bool, current: &str) -> Option<String> {
        if self.entries.is_empty() {
            return None;
        }
        let n = self.entries.len();
        let index = if older {
            if self.index.is_none() {
                self.saved = current.into();
            }
            self.index.unwrap_or(n).saturating_sub(1)
        } else {
            self.index? + 1
        };
        self.index = (index < n).then_some(index);
        Some(self.entries.get(index).unwrap_or(&self.saved).clone())
    }
    pub fn ghost<'a>(&'a self, line: &str) -> Option<&'a str> {
        if line.is_empty() || line.contains('\n') {
            return None;
        }
        self.entries
            .iter()
            .rev()
            .filter(|s| !s.contains('\n'))
            .find_map(|s| s.strip_prefix(line).filter(|tail| !tail.is_empty()))
    }
}

pub struct Composer {
    pub input: Entity<TextareaState>,
    pub programs: Arc<Programs>,
    pub history: History,
    pub folder: String,
    pub repo: String,
    pub forced: Option<bool>,
    pub message: Option<String>,
    pub filter: Option<(usize, String)>,
    pub cycle: Vec<String>,
    pub menu_index: usize,
    pub detail_scroll: gpui::ScrollHandle,
    pub return_draft: Option<String>,
}
impl Composer {
    pub fn new<T: 'static>(t: Theme, window: &mut Window, cx: &mut Context<T>) -> Self {
        let input = cx.new(|cx| {
            let mut input = TextareaState::new(window, cx)
                .auto_grow(1, 8)
                .submit_on_enter(true)
                .placeholder("Type a command, or say what you want");
            input.set_editor_style(t.editor());
            input.set_accessibility(
                InputAccessibility::new(Some(gpui::Role::TextInput))
                    .with_label(Some("Command or request".into())),
            );
            input
        });
        Self {
            input,
            programs: Arc::new(Programs::new()),
            history: History::default(),
            forced: None,
            message: None,
            folder: String::new(),
            repo: String::new(),
            filter: None,
            cycle: Vec::new(),
            menu_index: 0,
            detail_scroll: Default::default(),
            return_draft: None,
        }
    }
    pub fn focus(&self, w: &mut Window, cx: &mut App) {
        self.input.update(cx, |input, cx| input.focus(w, cx));
    }
    pub fn set(&mut self, text: String, w: &mut Window, cx: &mut App) {
        self.message = None;
        self.forced = None;
        self.input.update(cx, |input, cx| {
            let n = text.len();
            input.set_value(text, w, cx);
            input.set_selected_range(n..n, cx);
        });
    }
    pub fn changed(&mut self) {
        self.menu_index = 0;
        self.detail_scroll.set_offset(Default::default());
        self.cycle.clear();
        self.history.index = None;
        self.message = None;
        self.forced = None;
    }
    pub fn update_programs(&mut self, index: Arc<Programs>, cx: &App) {
        // Keep the displayed request safe until the user edits it or presses Ctrl I.
        let draft = self.input.read(cx).value();
        if self.forced.is_none()
            && self.mode(&draft) == InputMode::Request
            && matches!(index.classify(&draft), InputMode::Command | InputMode::Hint)
        {
            self.forced = Some(true);
        }
        self.programs = index;
    }
    pub fn mode(&self, text: &str) -> InputMode {
        if self.filter.is_some() {
            return InputMode::Command;
        }
        if text.trim().is_empty() {
            return InputMode::Empty;
        }
        match self.forced {
            Some(true) => InputMode::Request,
            Some(false) => InputMode::Hint,
            None if text.contains('\n') => InputMode::Command,
            None => self.programs.classify(text),
        }
    }
    pub fn height(&self, t: Theme, cx: &App) -> f32 {
        let lines = self.input.read(cx).value().split('\n').count().clamp(1, 8);
        94. + (lines as f32 * t.line - 21.) + (t.small - 12.)
    }
    pub fn view(
        &self,
        t: Theme,
        shell: &str,
        running: Option<&str>,
        width: f32,
        cx: &App,
    ) -> impl IntoElement + use<> {
        let input = self.input.read(cx);
        let value = input.value();
        let mode = self.mode(&value);
        let request = matches!(mode, InputMode::Request | InputMode::Slash);
        let lines = value.split('\n').count();
        let (hint, key) = if let Some(msg) = &self.message {
            (msg.clone(), "")
        } else if self.filter.is_some() {
            ("Filter output · Clear with Esc".into(), "Enter")
        } else if let Some(cmd) = running {
            (
                format!(
                    "Keys go to {}",
                    cmd.split_whitespace().next().unwrap_or(shell)
                ),
                "Ctrl .",
            )
        } else if lines > 1 {
            (format!("{lines} lines"), "Enter")
        } else if value.starts_with("/skill ") {
            ("Type to filter".into(), "Enter")
        } else if value.starts_with('/') && !value[1..].contains('/') && self.forced.is_none() {
            ("Paths like /usr/bin still work".into(), "Enter")
        } else if request {
            (
                "Reads as a request. Ctrl I runs it as typed".into(),
                "Enter",
            )
        } else if mode == InputMode::Hint {
            ("Runs as a command. Ctrl I asks instead".into(), "Enter")
        } else if mode == InputMode::Empty {
            ("Slash for commands".into(), "/")
        } else {
            (String::new(), "Enter")
        };
        let ghost = (input.cursor() == value.len()
            && !request
            && self.filter.is_none()
            && input.selected_range().is_empty())
        .then(|| self.history.ghost(&value))
        .flatten()
        .map(str::to_owned);
        let family = if request || mode == InputMode::Empty {
            "SUSE"
        } else {
            "Lilex"
        };
        let height = self.height(t, cx);
        div()
            .w_full()
            .flex_none()
            .px(px(16.))
            .pt(px(6.))
            .pb(px(16.))
            .h(px(height))
            .font_family("SUSE")
            .text_size(px(t.font))
            .text_color(rgb(t.colors.foreground))
            .child(
                div()
                    .size_full()
                    .rounded(px(t.radius))
                    .border_1()
                    .border_color(rgb(t.soft))
                    .bg(rgb(t.raised))
                    .flex()
                    .flex_col()
                    .px(px(14.))
                    .py(px(10.))
                    .gap(px(6.))
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .flex_1()
                            .gap(px(10.))
                            .overflow_hidden()
                            .when(request, |d| {
                                d.child(
                                    svg()
                                        .path(if t.light {
                                            "ring-light.svg"
                                        } else {
                                            "ring.svg"
                                        })
                                        .text_color(rgb(t.colors.cursor))
                                        .size(px(16.))
                                        .mt(px(2.)),
                                )
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .relative()
                                    .font_family(family)
                                    .font_features(FontFeatures::disable_ligatures())
                                    .line_height(px(t.line))
                                    .child(Textarea::new(&self.input))
                                    .when_some(ghost, |d, suffix| {
                                        d.child(
                                            div()
                                                .absolute()
                                                .top_0()
                                                .left(px(0.))
                                                .flex()
                                                .whitespace_nowrap()
                                                .text_color(rgb(t.faint))
                                                .child(div().opacity(0.).child(value.clone()))
                                                .child(suffix),
                                        )
                                    }),
                            )
                            .when(
                                width > 710. || value.is_empty() || self.message.is_some(),
                                |d| {
                                    d.child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(9.))
                                            .max_w(px(width * 0.51))
                                            .h(px(t.line))
                                            .text_color(rgb(t.muted))
                                            .text_size(px(t.small))
                                            .child(div().truncate().child(hint))
                                            .when(!key.is_empty(), |d| {
                                                d.child(
                                                    div()
                                                        .flex_none()
                                                        .font_family("Lilex")
                                                        .border_1()
                                                        .border_color(rgb(t.strong))
                                                        .rounded(px(4.))
                                                        .px(px(5.))
                                                        .line_height(px(17.))
                                                        .child(key),
                                                )
                                            }),
                                    )
                                },
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(7.))
                            .text_size(px(t.small))
                            .line_height(px(t.small + 4.))
                            .text_color(rgb(t.muted))
                            .child(
                                svg()
                                    .path("folder.svg")
                                    .text_color(rgb(t.muted))
                                    .size(px(13.)),
                            )
                            .child(div().truncate().child(self.folder.clone()))
                            .when(!self.repo.is_empty(), |d| {
                                d.child(
                                    svg()
                                        .path("branch.svg")
                                        .text_color(rgb(t.muted))
                                        .size(px(13.)),
                                )
                                .child(div().truncate().child(self.repo.clone()))
                            })
                            .child(div().flex_1())
                            .child(
                                svg()
                                    .path(if t.light {
                                        "ring-light.svg"
                                    } else {
                                        "ring.svg"
                                    })
                                    .text_color(rgb(t.colors.cursor))
                                    .size(px(16.)),
                            )
                            .child(
                                div()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(shell.to_owned()),
                            ),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_keeps_draft_and_offers_latest_match() {
        let mut h = History::default();
        h.remember("git status");
        h.remember("git show");
        assert_eq!(h.ghost("git s"), Some("how"));
        assert_eq!(h.walk(true, "unfinished").unwrap(), "git show");
        assert_eq!(h.walk(true, "").unwrap(), "git status");
        h.walk(false, "");
        assert_eq!(h.walk(false, "").unwrap(), "unfinished");
        assert!(h.walk(false, "").is_none());
    }
    #[test]
    fn complete_files_and_commands() {
        let programs = Programs::new();
        assert!(
            suggestions(&programs, env!("CARGO_MANIFEST_DIR"), "get-ch")
                .contains(&"get-childitem".into())
        );
        assert_eq!(
            suggestions(&programs, env!("CARGO_MANIFEST_DIR"), "cat Cargo.t"),
            ["cat Cargo.toml"]
        );
    }
}
