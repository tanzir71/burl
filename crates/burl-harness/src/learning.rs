//! Background-only personal state. Evidence, project memory and global
//! preferences have distinct stores. Sync never reads the evidence table.
use crate::{
    history::{Cache, Store},
    threads::now,
};
use anyhow::{Context, Result, ensure};
use burl_core::{
    answers::mask,
    risk::Gate,
    taste::{self, Habit, Ledger},
    written,
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value as V, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
pub(crate) mod files;
mod observe;
mod sources;
pub use sources::Hints;
mod skills;
pub mod sync;
pub use skills::{Draft, Personal};
pub(crate) static LOCK: Mutex<()> = Mutex::new(());
fn day() -> u32 {
    (now() / 86400) as u32
}
#[derive(Default, Debug, Clone, Serialize, Deserialize)]
pub struct Event {
    pub when: u64,
    pub offered: String,
    pub ran: String,
    pub success: bool,
    #[serde(default)]
    pub exit: i32,
    pub swap: String,
}
#[derive(Default, Serialize, Deserialize)]
struct Log {
    events: Vec<Event>,
    recent: Vec<String>,
    known: Ledger,
    #[serde(default)]
    facts: BTreeMap<String, usize>,
    #[serde(default)]
    shown: Vec<String>,
}
#[derive(Default, Debug, Clone)]
pub struct Directory {
    pub global: Ledger,
    pub project: Ledger,
    pub memory: String,
    pub evidence: Vec<Event>,
    pub personal: Vec<Personal>,
    pub draft: Option<Draft>,
    pub suggestions: Vec<String>,
    pub device: String,
    pub rules: String,
    pub locked: Vec<String>,
}
fn known_server(cmd: &str) -> bool {
    ["npm run dev", "pnpm dev"]
        .iter()
        .any(|base| taste::topic(&format!("{base}>{cmd}")).is_some())
}
impl Directory {
    pub fn habits(&self) -> impl Iterator<Item = &Habit> {
        self.project.habits.iter().chain(&self.global.habits)
    }
    pub fn apply(
        &self,
        gate: &Gate<'_>,
        line: &str,
        request: &str,
    ) -> Option<(String, String, String)> {
        for habit in self.habits() {
            let Some(swap) = habit.active(&self.device, day()) else {
                continue;
            };
            if habit.global
                && (self.project.ignored(&swap)
                    || self
                        .project
                        .habits
                        .iter()
                        .any(|h| h.swap == swap || h.swap == taste::reverse(&swap)))
            {
                continue;
            }
            let Some(replacement) = taste::substitute(gate, &swap, line, request) else {
                continue;
            };
            let tool = replacement.split_whitespace().next()?;
            if taste::topic(&swap) == Some("packages")
                && (self.locked.iter().any(|l| l != tool)
                    || taste::locks().values().any(|alt| {
                        alt != tool
                            && self.rules.lines().any(|l| {
                                l.contains(alt)
                                    && ["use ", "prefer ", "only "]
                                        .iter()
                                        .any(|word| l.contains(&format!("{word}{alt}")))
                            })
                    }))
            {
                return None;
            }
            if self.rules.contains(&format!("use {line}"))
                || self.rules.contains(&format!("avoid {replacement}"))
            {
                return None;
            }
            let why = format!(
                "{} · {}",
                habit.note,
                if habit.global {
                    "Everywhere"
                } else {
                    "This project"
                }
            );
            return Some((replacement, why, swap));
        }
        None
    }
    pub fn server(&self) -> Option<(String, u16)> {
        let re = Regex::new(r"(?i)^Dev server is (.+) on port (\d+)\.?$").ok()?;
        let c = self
            .memory
            .lines()
            .find_map(|line| re.captures(line.trim_start_matches(['-', ' '])))?;
        let cmd = c[1].trim();
        if !known_server(cmd)
            || self
                .locked
                .iter()
                .any(|l| Some(l.as_str()) != cmd.split_whitespace().next())
        {
            return None;
        }
        let gate = Gate::new(cfg!(windows), "", "");
        let parts = written::parse(&gate, cmd).ok()?;
        if parts.len() != 1 || gate.check(cmd).blocked() {
            return None;
        }
        let port = c[2].parse::<u16>().ok().filter(|p| *p != 0)?;
        Some((parts[0].line(cfg!(windows)).ok()?, port))
    }
    pub fn rate(&self) -> String {
        let mut weeks = [(0, 0); 2];
        for e in &self.evidence {
            if e.offered.is_empty() {
                continue;
            }
            let ago = (now().saturating_sub(e.when) / 604800) as usize;
            if let Some((n, total)) = weeks.get_mut(ago) {
                *total += 1;
                if e.ran != e.offered {
                    *n += 1
                }
            }
        }
        format!(
            "Edits per offer · {} of {} this week · {} of {} last week",
            weeks[0].0, weeks[0].1, weeks[1].0, weeks[1].1
        )
    }
}
#[derive(Debug, Clone)]
pub struct Library {
    pub home: PathBuf,
    pub device: String,
    pub db: Store,
    snapshot: Arc<Mutex<Option<Ledger>>>,
}
#[derive(Clone, Debug)]
pub enum Edit {
    Teach(String),
    Forget(String),
    Everywhere(String),
    Reword(String, String),
    Resolve(String, String),
    Memory(String, String),
    Save(Draft),
}
impl Library {
    pub fn new(home: PathBuf, device: String, db: Store) -> Self {
        Self {
            home,
            device,
            db,
            snapshot: Default::default(),
        }
    }
    pub fn system(db: Store) -> Result<Self> {
        let home = std::env::home_dir()
            .context("Missing home folder")?
            .join(".burl");
        let name = files::read(&home, "computer.txt")?.trim().to_string();
        let device = if files::label(&name) {
            name
        } else {
            let host = sysinfo::System::host_name().unwrap_or_else(|_| "computer".into());
            let suffix = host
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
                .take(60)
                .collect::<String>();
            format!("pc-{suffix}")
        };
        Ok(Self::new(home, device, db))
    }
    pub fn thread(&self) -> Self {
        Self {
            snapshot: Default::default(),
            ..self.clone()
        }
    }
    fn log(&self, root: &Path) -> Result<Log> {
        self.db
            .lookup(Cache::Events, root.display().to_string())
            .map(|v| serde_json::from_str(&v))
            .transpose()
            .map(|x| x.unwrap_or_default())
            .map_err(Into::into)
    }
    fn save_log(&self, root: &Path, log: &Log) -> Result<()> {
        self.db.cache(
            Cache::Events,
            root.display().to_string(),
            Some(serde_json::to_string(log)?),
        );
        Ok(())
    }
    pub(crate) fn ledger(&self, root: &Path, global: bool) -> Result<Ledger> {
        let mut current = files::load(root, global)?;
        let mut log = self.log(root)?;
        let previous = &log.known;
        let mut changed = false;
        for h in &previous.habits {
            if !current
                .habits
                .iter()
                .any(|v| v.id == h.id || v.swap == h.swap)
                && !current.ignored(&h.swap)
            {
                current.forgotten.extend([h.id.clone(), h.swap.clone()]);
                changed = true;
            }
        }
        current.forgotten.extend(previous.forgotten.clone());
        current.merge(&Ledger::default());
        if changed {
            files::save(root, &current)?
        }
        if current != *previous {
            log.known = current.clone();
            self.save_log(root, &log)?
        }
        Ok(current)
    }
    pub fn inspect(&self, cwd: &Path) -> Result<Directory> {
        let _lock = LOCK.lock().unwrap();
        self.inspect_inner(cwd)
    }
    fn project(&self, cwd: &Path) -> Option<PathBuf> {
        if cwd.join(".burl") == self.home {
            return None;
        }
        cwd.ancestors()
            .find(|dir| {
                dir.join(".burl") != self.home
                    && [
                        ".git",
                        "package.json",
                        "Cargo.toml",
                        "go.mod",
                        "pyproject.toml",
                        ".burl",
                    ]
                    .iter()
                    .any(|file| dir.join(file).exists())
            })
            .map(|dir| dir.join(".burl"))
    }
    fn inspect_inner(&self, cwd: &Path) -> Result<Directory> {
        let mut dir = Directory {
            device: self.device.clone(),
            ..Default::default()
        };
        let state = self.ledger(&self.home, true)?;
        let mut snapshot = self.snapshot.lock().unwrap();
        let global = snapshot.get_or_insert_with(|| state.clone());
        global.forgotten.extend(state.forgotten);
        global.merge(&Ledger::default());
        dir.global = global.clone();
        drop(snapshot);
        let project = self.project(cwd);
        if project.is_none() {
            dir.evidence = self.log(&self.home)?.events;
        }
        if let Some(root) = &project {
            dir.project = self.ledger(root, false)?;
            dir.memory = files::read(root, "memory.md")?;
            let log = self.log(root)?;
            dir.evidence = log.events;
            dir.draft = skills::suggest(&log.recent);
            let reach = self.reach()?;
            dir.suggestions = dir
                .project
                .habits
                .iter()
                .filter(|h| reach.get(&h.swap).is_some_and(|r| r.len() >= 3))
                .map(|h| h.id.clone())
                .collect();
            let parent = root.parent().unwrap();
            for name in ["AGENTS.md", "CLAUDE.md"] {
                if let Ok(text) = files::read(parent, name) {
                    dir.rules.push_str(&text.to_lowercase());
                    dir.rules.push('\n')
                }
            }
            for (file, tool) in taste::locks() {
                if parent.join(file).is_file() {
                    dir.locked.push(tool.clone());
                }
            }
        }
        dir.personal = skills::list(&self.home, project.as_deref())?;
        dir.draft = dir
            .draft
            .filter(|d| !dir.personal.iter().any(|s| s.id == d.id));
        Ok(dir)
    }
    fn save_habits(&self, root: &Path, state: &Ledger) -> Result<()> {
        files::save(root, state)?;
        let mut log = self.log(root)?;
        log.known = state.clone();
        self.save_log(root, &log)?;
        if root == self.home {
            *self.snapshot.lock().unwrap() = Some(state.clone())
        }
        Ok(())
    }
    pub fn edit(&self, cwd: &Path, edit: Edit) -> Result<Directory> {
        let _lock = LOCK.lock().unwrap();
        let project = self.project(cwd);
        let mut global = self.ledger(&self.home, true)?;
        let mut local = if let Some(root) = &project {
            self.ledger(root, false)?
        } else {
            Ledger::default()
        };
        let root = || project.as_deref().context("Open a project first");
        match edit {
            Edit::Memory(before, after) => {
                let root = root()?;
                ensure!(
                    files::read(root, "memory.md")? == before,
                    "Memory changed. Open it again."
                );
                ensure!(
                    mask(&after, "").1.is_empty(),
                    "Remove secrets before saving memory"
                );
                files::write(root, "memory.md", &after)?;
            }
            Edit::Save(draft) => skills::save(&self.home, &draft)?,
            Edit::Teach(swap) => {
                ensure!(
                    taste::topic(&swap).is_some(),
                    "Use two supported alternatives, such as npm install > pnpm install"
                );
                let anywhere = project.is_none();
                let state = if anywhere { &mut global } else { &mut local };
                let h = get_or_add(state, &swap, anywhere)?;
                h.choose(&swap, now());
                self.save_habits(project.as_deref().unwrap_or(&self.home), state)?;
            }
            Edit::Everywhere(id) => {
                let mut h = local
                    .habits
                    .iter()
                    .find(|h| h.id == id)
                    .context("Select a project habit")?
                    .clone();
                h.global = true;
                h.choose(&h.swap.clone(), now());
                ensure!(
                    !global.ignored(&h.swap),
                    "This choice was forgotten everywhere"
                );
                global.merge(&Ledger {
                    habits: vec![h],
                    ..Default::default()
                });
                self.save_habits(&self.home, &global)?;
                local.habits.retain(|h| h.id != id);
                self.save_habits(root()?, &local)?;
            }
            ref action => {
                let id = match action {
                    Edit::Reword(id, _) | Edit::Resolve(id, _) | Edit::Forget(id) => id,
                    _ => unreachable!(),
                };
                let (state, path) = if local.habits.iter().any(|h| h.id == *id) {
                    (&mut local, root()?)
                } else {
                    (&mut global, self.home.as_path())
                };
                let h = state
                    .habits
                    .iter_mut()
                    .find(|h| h.id == *id)
                    .context("Habit changed")?;
                match action {
                    Edit::Reword(_, note) => {
                        let note = note.trim();
                        ensure!(
                            !note.is_empty()
                                && !note.contains(['\r', '\n', '<'])
                                && note.len() <= 200
                                && mask(note, "").1.is_empty(),
                            "Use one short line without secrets"
                        );
                        h.note = note.into();
                        h.changed = now();
                    }
                    Edit::Resolve(_, choice) => h.choose(choice, now()),
                    Edit::Forget(_) => state.forget(id),
                    _ => unreachable!(),
                }
                self.save_habits(path, state)?;
            }
        }
        self.inspect_inner(cwd)
    }
}
fn get_or_add<'a>(state: &'a mut Ledger, swap: &str, global: bool) -> Result<&'a mut Habit> {
    ensure!(!state.ignored(swap), "Forgotten habit");
    let inverse = taste::reverse(swap);
    let i = if let Some(i) = state
        .habits
        .iter()
        .position(|h| h.swap == swap || h.swap == inverse)
    {
        i
    } else {
        let mut random = [0u8; 6];
        getrandom::fill(&mut random).map_err(|_| anyhow::anyhow!("Could not create a habit ID"))?;
        let id = format!(
            "h-{:x}",
            u64::from_le_bytes([
                random[0], random[1], random[2], random[3], random[4], random[5], 0, 0
            ])
        );
        state.habits.push(Habit::new(id, now(), swap, global));
        state.habits.len() - 1
    };
    Ok(&mut state.habits[i])
}
#[cfg(test)]
mod tests;
