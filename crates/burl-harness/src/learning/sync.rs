//! Private, opt-in Git sync. Evidence and project data never enter the file set.
use super::*;
use anyhow::bail;
use std::collections::BTreeSet;
mod git;
#[cfg(test)]
mod tests;
type Files = BTreeMap<String, String>;
static SYNC: Mutex<()> = Mutex::new(());
const PCS: &str = "computers.md";
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Review {
    pub repo: String,
    pub changes: Vec<Change>,
    pub done: bool,
    pub computers: Vec<String>,
    pub last: u64,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub path: String,
    pub local: Option<String>,
    pub remote: Option<String>,
    pub merged: Option<String>,
    pub conflict: bool,
    pub choice: Option<bool>,
}
impl Change {
    pub fn result(&self) -> Option<&String> {
        if self.conflict {
            if self.choice? {
                self.local.as_ref()
            } else {
                self.remote.as_ref()
            }
        } else {
            self.merged.as_ref()
        }
    }
}
#[derive(Default, Clone)]
pub enum Mode {
    #[default]
    Preview,
    Auto,
    Approve(Review),
}
#[derive(Serialize, Deserialize, Default)]
struct Last {
    repo: String,
    at: u64,
    shared: Files,
}
fn allowed(s: &str) -> bool {
    if s == PCS {
        return true;
    }
    if let Some(t) = s.strip_prefix("taste/").and_then(|s| s.strip_suffix(".md")) {
        return files::TOPICS.contains(&t) || t == "forgotten";
    }
    s.strip_prefix("skills/")
        .and_then(|s| s.split_once('/'))
        .is_some_and(|(id, file)| skills::valid_id(id) && matches!(file, "steps.toml" | "SKILL.md"))
}
fn validate(skills: &Files) -> Result<()> {
    for (name, data) in skills {
        ensure!(
            allowed(name) && data.len() <= 512 * 1024,
            "Unexpected or oversized file · {name}"
        );
        if name.ends_with("/steps.toml") {
            let v = serde_json::to_value(
                toml::from_str::<toml::Value>(data).with_context(|| format!("Check {name}"))?,
            )?;
            ensure!(
                v["id"] == name.split('/').nth(1).unwrap() && skills::supported(&v),
                "Cannot sync this recipe · {name}"
            );
        }
    }
    Ok(())
}
impl Library {
    fn last(&self) -> Result<Last> {
        let text = files::read(&self.home, "sync.json")?;
        if text.is_empty() {
            Ok(Last::default())
        } else {
            Ok(serde_json::from_str(&text)?)
        }
    }
    pub fn connected(&self) -> Result<Option<(String, u64)>> {
        let s = self.last()?;
        Ok((!s.repo.is_empty()).then_some((s.repo, s.at)))
    }
    pub fn disconnect(&self) -> Result<()> {
        let _lock = SYNC.lock().unwrap();
        files::write(&self.home, "sync.json", "")
    }
    pub fn rename(&mut self, device: &str) -> Result<()> {
        ensure!(
            files::label(device)
                && !device.starts_with("w-")
                && !matches!(
                    device,
                    "id" | "scope"
                        | "status"
                        | "score"
                        | "for"
                        | "against"
                        | "last"
                        | "source"
                        | "swap"
                        | "created"
                        | "changed"
                        | "pick"
                ),
            "Choose a computer name using letters, digits or hyphens"
        );
        ensure!(
            mask(device, "").1.is_empty(),
            "Choose another computer name"
        );
        files::write(&self.home, "computer.txt", device)?;
        self.device = device.to_string();
        Ok(())
    }
    fn clean(&self, path: &str, text: &str) -> Result<String> {
        let home = self
            .home
            .parent()
            .and_then(Path::to_str)
            .unwrap_or_default();
        let masked = mask(text, home).0;
        if !mask(&masked, home).1.is_empty() {
            let number = masked
                .lines()
                .position(|line| !mask(line, home).1.is_empty())
                .unwrap_or(0)
                + 1;
            bail!("Sync stopped · check {path} line {number} for private data")
        }
        Ok(masked)
    }
    fn collect(&self) -> Result<Files> {
        let _lock = LOCK.lock().unwrap();
        self.collect_locked()
    }
    fn collect_locked(&self) -> Result<Files> {
        let mut out = files::encode(&self.ledger(&self.home, true)?);
        let dir = files::path(&self.home, "skills")?;
        if dir.exists() {
            for entry in fs::read_dir(dir)? {
                let entry = entry?;
                let id = entry.file_name().to_string_lossy().to_string();
                if !skills::valid_id(&id) || !entry.file_type()?.is_dir() {
                    continue;
                }
                for name in ["steps.toml", "SKILL.md"] {
                    let path = format!("skills/{id}/{name}");
                    let content = files::read(&self.home, &path)?;
                    if !content.is_empty() {
                        out.insert(path, content);
                    }
                }
            }
        }
        for (path, text) in &mut out {
            *text = self.clean(path, text)?
        }
        validate(&out)?;
        Ok(out)
    }
    pub fn export(&self, skill: Option<&str>, dest: &Path) -> Result<PathBuf> {
        let mut all = self.collect()?;
        if let Some(id) = skill {
            ensure!(skills::valid_id(id), "Invalid skill name");
            all = all
                .into_iter()
                .filter_map(|(path, text)| {
                    Some((
                        path.strip_prefix(&format!("skills/{id}/"))?.to_string(),
                        text,
                    ))
                })
                .collect();
            ensure!(!all.is_empty(), "No such personal skill");
        }
        ensure!(!dest.try_exists()?, "Choose a new folder");
        let parent = dest.parent().context("Choose a folder")?;
        fs::create_dir_all(parent)?;
        let tmp = tempfile::tempdir_in(parent)?;
        for (name, body) in all {
            files::write(tmp.path(), &name, &body)?;
        }
        fs::rename(tmp.path(), dest)?;
        Ok(dest.to_path_buf())
    }
    /// No network call happens until a repository is named or a previous
    /// setup was approved. Automatic runs cannot confirm privacy on behalf of a user.
    pub fn sync(&self, repo: &str, mode: Mode, confirmed: bool, create: bool) -> Result<Review> {
        let _sync = SYNC.lock().unwrap();
        let last = self.last()?;
        let repo = if repo.trim().is_empty() {
            last.repo.as_str()
        } else {
            repo.trim()
        };
        if repo.is_empty() && matches!(mode, Mode::Auto) {
            return Ok(Review::default());
        }
        ensure!(
            !repo.is_empty(),
            "Enter a private GitHub repository as owner/repo"
        );
        ensure!(
            last.repo.is_empty() || last.repo == repo,
            "Disconnect before changing repositories"
        );
        let url = git::private(repo, confirmed, create)?;
        self.transfer(repo, &url, mode, confirmed)
    }
    fn transfer(&self, repo: &str, url: &str, mode: Mode, confirmed: bool) -> Result<Review> {
        let base = self.last()?;
        for _ in 0..3 {
            let checkout = git::Checkout::open(&self.home, url)?;
            let local = self.collect()?;
            let mut remote = checkout.remote.clone();
            for (path, text) in &mut remote {
                ensure!(
                    *text == self.clean(path, text)?,
                    "Remove private data from the remote file · {path}"
                );
            }
            validate(&remote)?;
            let mut state = files::decode(&local, true)?;
            state.merge(&files::decode(&remote, true)?);
            let mut merged = files::encode(&state);
            let mut pcs = BTreeSet::new();
            for line in remote
                .get(PCS)
                .into_iter()
                .flat_map(|s| s.lines())
                .filter_map(|s| s.strip_prefix("- "))
            {
                ensure!(files::label(line), "Check computers.md");
                pcs.insert(line.to_string());
            }
            ensure!(
                self.clean(PCS, &self.device)? == self.device,
                "Check your computer name"
            );
            pcs.insert(self.device.clone());
            merged.insert(
                PCS.into(),
                format!(
                    "## Computers\n{}",
                    pcs.iter().map(|s| format!("- {s}\n")).collect::<String>()
                ),
            );
            let mut review = Review {
                repo: repo.to_string(),
                computers: pcs.into_iter().collect(),
                last: base.at,
                ..Default::default()
            };
            let keys = local
                .keys()
                .chain(remote.keys())
                .chain(merged.keys())
                .cloned()
                .collect::<BTreeSet<_>>();
            let mut automatic = base.repo == repo && base.at > 0;
            let approval = if let Mode::Approve(old) = &mode {
                Some(old)
            } else {
                None
            };
            for path in keys {
                let before = base.shared.get(&path);
                let left = if path == PCS {
                    before
                } else {
                    local.get(&path)
                };
                let right = remote.get(&path);
                let mut conflict = false;
                if path.starts_with("skills/") {
                    let winner = if left == right || right == before {
                        left
                    } else if left == before {
                        right
                    } else {
                        conflict = true;
                        None
                    };
                    if let Some(body) = winner {
                        merged.insert(path.clone(), body.clone());
                    }
                }
                let result = merged.get(&path);
                if left == right && right == result {
                    continue;
                }
                if before.is_none()
                    || conflict
                    || result.is_none()
                    || left.is_none()
                    || right.is_none()
                {
                    automatic = false
                }
                let mut change = Change {
                    path: path.clone(),
                    local: left.cloned(),
                    remote: right.cloned(),
                    merged: result.cloned(),
                    conflict,
                    choice: None,
                };
                if conflict
                    && let Some(chosen) =
                        approval.and_then(|old| old.changes.iter().find(|c| c.path == path))
                {
                    change.choice = chosen.choice;
                    if let Some(body) = change.result() {
                        merged.insert(path, body.clone());
                    }
                }
                review.changes.push(change);
            }
            let allowed = match &mode {
                Mode::Auto => automatic,
                Mode::Preview => false,
                Mode::Approve(previous) => {
                    previous == &review
                        && review
                            .changes
                            .iter()
                            .all(|c| !c.conflict || c.choice.is_some())
                }
            };
            if !allowed {
                return Ok(review);
            }
            validate(&merged)?;
            for (path, text) in &merged {
                ensure!(
                    self.clean(path, text)? == *text,
                    "Check {path} before pushing"
                );
            }
            if url.starts_with("https://") {
                git::private(repo, confirmed, false)?;
            }
            if !checkout.publish(&merged)? {
                continue;
            }
            // Refresh the dedicated clone. Never overwrite an edit made during I/O.
            if merged != checkout.remote {
                git::Checkout::open(&self.home, url)?;
            }
            let _lock = LOCK.lock().unwrap();
            ensure!(
                self.collect_locked()? == local,
                "Local changes during sync. Review again."
            );
            let mut state = files::decode(&merged, true)?;
            for h in self.ledger(&self.home, true)?.habits {
                if let Some(current) = state.habits.iter_mut().find(|m| m.id == h.id)
                    && self.clean("taste", &h.note)? == current.note
                {
                    current.note = h.note
                }
            }
            self.thread().save_habits(&self.home, &state)?;
            for c in &review.changes {
                if !c.path.starts_with("skills/") || c.result() == c.local.as_ref() {
                    continue;
                }
                if let Some(body) = c.result() {
                    files::write(&self.home, &c.path, body)?;
                } else if c.local.is_some() {
                    let original = files::path(&self.home, &c.path)?;
                    let backup = files::path(&self.home, &format!("backups/{}-{}", now(), c.path))?;
                    fs::create_dir_all(backup.parent().unwrap())?;
                    ensure!(!backup.exists(), "Existing backup");
                    fs::rename(original, backup)?;
                }
            }
            review.last = now();
            review.done = true;
            let last = Last {
                repo: repo.into(),
                at: review.last,
                shared: merged,
            };
            files::write(&self.home, "sync.json", &serde_json::to_string(&last)?)?;
            return Ok(review);
        }
        bail!("The repository changed three times. Sync again.")
    }
}
