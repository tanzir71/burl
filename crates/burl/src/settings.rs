//! Settings are read before the window opens. The writer serializes changes
//! and re-reads the file to keep unrelated settings added by hand.
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
};

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    #[default]
    System,
    Dark,
    Light,
}

impl Appearance {
    pub fn light(self, system: gpui::WindowAppearance) -> bool {
        match self {
            Self::System => matches!(
                system,
                gpui::WindowAppearance::Light | gpui::WindowAppearance::VibrantLight
            ),
            Self::Dark => false,
            Self::Light => true,
        }
    }
    pub fn next(self) -> Self {
        match self {
            Self::System => Self::Dark,
            Self::Dark => Self::Light,
            Self::Light => Self::System,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Preferences {
    pub welcomed: bool,
    pub appearance: Appearance,
    pub updates: bool,
    pub local_only: bool,
    pub free_only: bool,
    pub learn: [bool; 4],
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            welcomed: false,
            appearance: Appearance::System,
            updates: false,
            local_only: false,
            free_only: false,
            learn: [true, false, false, false],
        }
    }
}

fn contents(path: &Path) -> anyhow::Result<String> {
    match fs::read_to_string(path) {
        Ok(data) => Ok(data),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(String::new()),
        Err(err) => Err(err.into()),
    }
}

fn save(path: &Path, prefs: Preferences) -> anyhow::Result<()> {
    let mut settings: toml::Table = toml::from_str(&contents(path)?)?;
    settings.extend(toml::Table::try_from(prefs)?);
    let new = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(&new, toml::to_string_pretty(&settings)?)?;
    fs::rename(new, path)?;
    Ok(())
}

/// Map a user's chord to a workspace shortcut. Never remap an approval,
/// an editor submission, or an unmodified character.
#[derive(Default)]
pub struct Bindings(Vec<(gpui::Keystroke, gpui::Keystroke)>);

impl Bindings {
    fn parse(text: &str) -> anyhow::Result<Self> {
        let table: toml::Table = toml::from_str(text)?;
        let Some(keys) = table.get("keys") else {
            return Ok(Self::default());
        };
        let os = if cfg!(target_os = "macos") {
            gpui::OperatingSystem::Mac
        } else if cfg!(windows) {
            gpui::OperatingSystem::Windows
        } else {
            gpui::OperatingSystem::Linux
        };
        let mut entries = Vec::new();
        for (original, new) in keys
            .as_table()
            .ok_or_else(|| anyhow::anyhow!("Expected a keys table"))?
        {
            let chord = |text: &str| -> anyhow::Result<gpui::Keystroke> {
                let key = gpui::Keystroke::parse_with_os(text, os)
                    .map_err(|_| anyhow::anyhow!("Invalid shortcut {text}"))?;
                anyhow::ensure!(
                    (key.modifiers.control || key.modifiers.platform)
                        && !matches!(key.key.as_str(), "enter" | "escape" | "space" | "tab"),
                    "Expected a modified shortcut, got {text}"
                );
                Ok(key)
            };
            let original = chord(original)?;
            let new = chord(
                new.as_str()
                    .ok_or_else(|| anyhow::anyhow!("Expected a key combination"))?,
            )?;
            anyhow::ensure!(
                !entries.iter().any(|(_, other)| Self::same(other, &new)),
                "Duplicate shortcut"
            );
            entries.push((original, new));
        }
        Ok(Self(entries))
    }

    fn same(a: &gpui::Keystroke, b: &gpui::Keystroke) -> bool {
        a.modifiers == b.modifiers && a.key == b.key
    }
    pub fn map<'a>(&'a self, key: &'a gpui::Keystroke) -> Option<&'a gpui::Keystroke> {
        if let Some((original, _)) = self.0.iter().find(|(_, new)| Self::same(key, new)) {
            return Some(original);
        }
        (!self.0.iter().any(|(original, _)| Self::same(key, original))).then_some(key)
    }
}
pub type Writer = mpsc::Sender<Option<Preferences>>;
pub struct Settings {
    pub prefs: Preferences,
    pub bindings: Bindings,
    pub writer: Writer,
    pub errors: async_channel::Receiver<String>,
    pub flushed: async_channel::Receiver<()>,
}

pub fn start() -> anyhow::Result<Settings> {
    let root = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .ok_or_else(|| anyhow::anyhow!("No home folder"))?;
    let path = PathBuf::from(root).join(".burl/settings.toml");
    let text = contents(&path)?;
    let prefs = toml::from_str(&text)?;
    let bindings = Bindings::parse(&text)?;
    let (writer, queue) = mpsc::channel::<Option<Preferences>>();
    let (tx, errors) = async_channel::unbounded();
    let (done, flushed) = async_channel::bounded(1);
    thread::spawn(move || {
        while let Ok(Some(data)) = queue.recv() {
            if let Err(err) = save(&path, data) {
                let _ = tx.try_send(format!("Settings could not be saved · {err}"));
            }
        }
        let _ = done.try_send(());
    });
    Ok(Settings {
        prefs,
        bindings,
        writer,
        errors,
        flushed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn custom_shortcuts_never_remap_confirmations() {
        let bindings = Bindings::parse("[keys]\nctrl-shift-t='ctrl-n'").unwrap();
        assert_eq!(
            bindings
                .map(&gpui::Keystroke::parse("ctrl-n").unwrap())
                .unwrap()
                .key,
            "t"
        );
        assert!(
            bindings
                .map(&gpui::Keystroke::parse("ctrl-shift-t").unwrap())
                .is_none()
        );
        assert!(Bindings::parse("[keys]\nctrl-enter='ctrl-t'").is_err());
    }
    #[test]
    fn defaults_and_existing_settings_survive() {
        let file = tempfile::tempdir().unwrap();
        let path = file.path().join("settings.toml");
        let mut p: Preferences = toml::from_str(&contents(&path).unwrap()).unwrap();
        assert_eq!(p.learn, [true, false, false, false]);
        assert!(!p.updates && !p.welcomed);
        fs::write(&path, "[keys]\nnew = 'ctrl-t'").unwrap();
        p.welcomed = true;
        p.appearance = Appearance::Light;
        save(&path, p).unwrap();
        let text = contents(&path).unwrap();
        assert_eq!(toml::from_str::<Preferences>(&text).unwrap(), p);
        assert!(text.contains("ctrl-t"));
        fs::write(&path, "[bad").unwrap();
        assert!(save(&path, p).is_err());
        assert_eq!(contents(&path).unwrap(), "[bad");
    }
}
