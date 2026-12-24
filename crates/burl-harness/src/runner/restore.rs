use super::*;
use std::time::SystemTime;

const LIMIT: u64 = 500_000_000;

#[derive(PartialEq)]
pub(super) struct Stamp {
    len: u64,
    modified: SystemTime,
}

pub(super) fn stamp(path: &Path) -> Result<Stamp> {
    let meta = fs::symlink_metadata(path)?;
    ensure!(meta.is_file(), "Not a regular file · {}", path.display());
    Ok(Stamp {
        len: meta.len(),
        modified: meta.modified()?,
    })
}

/// Each run owns its directory until the user closes the run sheet.
#[derive(Default)]
pub(super) struct Backups {
    pub root: Option<PathBuf>,
    dir: Option<tempfile::TempDir>,
    files: BTreeMap<PathBuf, PathBuf>,
    pub after: BTreeMap<PathBuf, Stamp>,
    bytes: u64,
}

impl Backups {
    pub fn save(&mut self, paths: &[PathBuf]) -> Result<bool> {
        let mut bytes = self.bytes;
        let mut files = vec![];
        for path in paths {
            if self.files.contains_key(path) || !path.try_exists()? {
                continue;
            }
            let before = stamp(path)?;
            bytes = bytes.saturating_add(before.len);
            if bytes > LIMIT {
                return Ok(false);
            }
            files.push((path, before));
        }
        if !files.is_empty() && self.dir.is_none() {
            self.dir = Some(if let Some(root) = &self.root {
                fs::create_dir_all(root)?;
                tempfile::tempdir_in(root)?
            } else {
                tempfile::tempdir()?
            });
        }
        for (path, before) in files {
            let saved = self
                .dir
                .as_ref()
                .unwrap()
                .path()
                .join(self.files.len().to_string());
            fs::copy(path, &saved)?;
            ensure!(stamp(path)? == before, "File changed during backup");
            self.files.insert(path.clone(), saved);
        }
        self.bytes = bytes;
        Ok(true)
    }
    pub fn finish(&mut self) -> Result<()> {
        for path in self.files.keys() {
            if path.try_exists()? {
                self.after.insert(path.clone(), stamp(path)?);
            }
        }
        Ok(())
    }
    pub fn undo(&self) -> Option<V> {
        if self.files.is_empty() {
            return None;
        }
        let names = self
            .files
            .keys()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>();
        Some(
            json!({"text":"Restore saved files", "do":"restore", "risk":"C","target":names.join("\n")}),
        )
    }
    pub fn restore(&self) -> Result<()> {
        for path in self.files.keys() {
            self.unchanged(path)?;
        }
        for (path, saved) in &self.files {
            let mut tmp =
                tempfile::NamedTempFile::new_in(path.parent().context("Missing folder")?)?;
            std::io::copy(&mut fs::File::open(saved)?, &mut tmp)?;
            tmp.as_file_mut().sync_all()?;
            tmp.as_file()
                .set_permissions(fs::metadata(saved)?.permissions())?;
            self.unchanged(path)?;
            tmp.persist(path)?;
        }
        Ok(())
    }
    pub fn unchanged(&self, path: &Path) -> Result<()> {
        let current = if path.try_exists()? {
            Some(stamp(path)?)
        } else {
            None
        };
        ensure!(
            !path.is_symlink() && current.as_ref() == self.after.get(path),
            "Changed since the run · {}",
            path.display()
        );
        Ok(())
    }
}
impl Worker {
    pub(super) fn save_before(&mut self, s: &V) -> Result<bool> {
        let mut files = vec![];
        for pattern in s["backup"].as_array().into_iter().flatten() {
            let path = self.cwd.join(
                self.b
                    .raw(pattern.as_str().context("Missing backup path")?)?,
            );
            if path.try_exists()? {
                ensure!(!path.is_symlink(), "Cannot back up a link");
                let path = path.canonicalize()?;
                ensure!(
                    path.starts_with(self.cwd.canonicalize()?),
                    "Backup outside this project"
                );
                files.push(path);
            }
        }
        self.backups.save(&files)
    }

    pub(super) fn guard(&mut self) -> Result<Option<String>> {
        let Some(line) = self.recipe["guard"].as_str() else {
            return Ok(None);
        };
        let line = line.to_owned();
        let risk = self.risk(&line);
        ensure!(
            !risk.blocked() && risk.level == Level::R && !risk.network && !risk.admin,
            "Undo needs a local read"
        );
        self.shell(&line, &json!({"ok_exits":[0,1]})).map(Some)
    }
}

#[test]
fn restore_rejects_later_edits_and_large_files() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("ignored");
    fs::write(&path, b"draft")?;
    let mut save = Backups::default();
    let files = std::slice::from_ref(&path);
    assert!(save.save(files)?);
    fs::write(&path, b"installed")?;
    save.finish()?;
    save.restore()?;
    assert_eq!(fs::read(&path)?, b"draft");
    fs::write(&path, b"later changes")?;
    assert!(save.restore().is_err());
    assert_eq!(fs::read(&path)?, b"later changes");
    let mut large = Backups {
        bytes: LIMIT,
        ..Backups::default()
    };
    assert!(!large.save(files)?);
    Ok(())
}
