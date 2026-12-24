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
    pub learn: [bool; 4],
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            welcomed: false,
            appearance: Appearance::System,
            updates: false,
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

pub type Writer = mpsc::Sender<Option<Preferences>>;
pub struct Settings {
    pub prefs: Preferences,
    pub writer: Writer,
    pub errors: async_channel::Receiver<String>,
    pub flushed: async_channel::Receiver<()>,
}

pub fn start() -> anyhow::Result<Settings> {
    let root = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .ok_or_else(|| anyhow::anyhow!("No home folder"))?;
    let path = PathBuf::from(root).join(".burl/settings.toml");
    let prefs = toml::from_str(&contents(&path)?)?;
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
        writer,
        errors,
        flushed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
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
