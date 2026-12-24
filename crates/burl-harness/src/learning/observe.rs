use super::*;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    sync::{LazyLock, mpsc},
    thread,
};

type Reach = BTreeMap<String, BTreeSet<String>>;
fn fact(cmd: &str, output: &str) -> Option<(String, String)> {
    static SUITES: LazyLock<V> =
        LazyLock::new(|| toml::from_str(include_str!("../../../../rules/tests.toml")).unwrap());
    if SUITES["suite"].as_array()?.iter().any(|suite| {
        suite["command"] == cmd
            || suite["aliases"]
                .as_array()
                .is_some_and(|a| a.iter().any(|c| c == cmd))
    }) {
        return Some(("Tests run with ".into(), format!("Tests run with {cmd}")));
    }
    if !known_server(cmd) {
        return None;
    }
    let port = Regex::new(r"(?i)\blocalhost:(\d+)\b")
        .ok()?
        .captures(output)?[1]
        .parse::<u16>()
        .ok()?;
    (port != 0).then(|| {
        (
            "Dev server is ".into(),
            format!("Dev server is {cmd} on port {port}"),
        )
    })
}
impl Library {
    fn masked(&self, cmd: &str) -> String {
        mask(
            cmd,
            self.home
                .parent()
                .and_then(Path::to_str)
                .unwrap_or_default(),
        )
        .0
    }
    pub(super) fn reach(&self) -> Result<Reach> {
        Ok(self
            .db
            .lookup(Cache::Events, "reach".into())
            .map(|v| serde_json::from_str(&v))
            .transpose()?
            .unwrap_or_default())
    }
    /// Only completed steps have an exit code. Declining a preview is not an edit.
    pub fn record(
        &self,
        cwd: &Path,
        offered: &str,
        ran: &str,
        exit: i32,
        applied: Option<&str>,
    ) -> Result<Option<Habit>> {
        let _lock = LOCK.lock().unwrap();
        let gate = Gate::new(cfg!(windows), cwd.to_str().unwrap_or_default(), "");
        let offered = self.masked(offered);
        let ran = self.masked(ran);
        let swap = if offered == ran {
            applied
                .filter(|s| taste::topic(s).is_some())
                .map(str::to_owned)
        } else {
            taste::difference(&gate, &offered, &ran)
        };
        let project = self.project(cwd);
        let root = project.as_deref().unwrap_or(&self.home);
        let mut global = self.ledger(&self.home, true)?;
        let mut local = if project.is_some() {
            self.ledger(root, false)?
        } else {
            Ledger::default()
        };
        let swap = swap.or_else(|| {
            if offered != ran {
                return None;
            }
            local.habits.iter().chain(&global.habits).find_map(|h| {
                let reverse = taste::reverse(&h.swap);
                taste::substitute(&gate, &reverse, &ran, "").map(|_| h.swap.clone())
            })
        });
        let mut log = self.log(root)?;
        if log.events.len() >= 512 {
            log.events.remove(0);
        }
        log.events.push(Event {
            when: now(),
            offered,
            ran,
            success: exit == 0,
            exit,
            swap: swap.clone().unwrap_or_default(),
        });
        self.save_log(root, &log)?;
        let Some(swap) = swap else { return Ok(None) };
        if exit != 0 || local.ignored(&swap) || global.ignored(&swap) {
            return Ok(None);
        }
        let known = |ledger: &Ledger| {
            ledger
                .habits
                .iter()
                .any(|h| h.swap == swap || h.swap == taste::reverse(&swap))
        };
        let anywhere = known(&global) && !known(&local);
        if project.is_none() && !anywhere {
            return Ok(None);
        }
        let state = if anywhere { &mut global } else { &mut local };
        let habit = get_or_add(state, &swap, anywhere)?;
        habit.vote(&self.device, day(), habit.swap == swap);
        let mut learned = None;
        if !anywhere {
            let mut reach = self.reach()?;
            reach.entry(swap.clone()).or_default().insert(format!(
                "{:x?}",
                Sha256::digest(root.to_string_lossy().as_bytes()).as_slice()
            ));
            self.db.cache(
                Cache::Events,
                "reach".into(),
                Some(serde_json::to_string(&reach)?),
            );
        }
        if habit.active(&self.device, day()).is_some()
            && habit.decision.is_empty()
            && !log.shown.contains(&habit.id)
        {
            log.shown.push(habit.id.clone());
            self.save_log(root, &log)?;
            learned = Some(habit.clone())
        }
        self.save_habits(if anywhere { &self.home } else { root }, state)?;
        Ok(learned)
    }
    pub fn observe(&self, cwd: &Path, cmd: &str, output: &str, exit: Option<i32>) -> Result<()> {
        let _lock = LOCK.lock().unwrap();
        let Some(root) = self.project(cwd) else {
            return Ok(());
        };
        let mut log = self.log(&root)?;
        let cmd = cmd.trim();
        let valid = exit == Some(0) && cmd.len() <= 512 && self.masked(cmd) == cmd;
        if log.recent.len() >= 256 {
            log.recent.remove(0);
        }
        log.recent
            .push(if valid { cmd.to_owned() } else { String::new() });
        if valid && let Some((prefix, fact)) = fact(cmd, output) {
            let hits = log.facts.entry(fact.clone()).or_default();
            *hits += 1;
            if *hits == 3 {
                let mut memory = files::read(&root, "memory.md")?;
                if !memory
                    .lines()
                    .any(|l| l.trim_start_matches(['-', ' ']).starts_with(&prefix))
                {
                    if !memory.is_empty() && !memory.ends_with('\n') {
                        memory.push('\n')
                    }
                    memory.push_str(&format!("- {fact}\n"));
                    files::write(&root, "memory.md", &memory)?;
                }
            }
        }
        self.save_log(&root, &log)
    }
    /// One consumer keeps shell completions in order even with multiple panes.
    pub fn observer(
        &self,
        notify: async_channel::Sender<String>,
    ) -> mpsc::Sender<Arc<burl_term::Block>> {
        let (tx, rx) = mpsc::channel::<Arc<burl_term::Block>>();
        let library = self.clone();
        thread::spawn(move || {
            for b in rx {
                let cwd = Path::new(&b.folder);
                if library
                    .observe(cwd, &b.command, &b.output.text(), b.exit)
                    .is_ok()
                    && b.exit == Some(0)
                    && let Some(root) = library.project(cwd)
                    && let Ok(log) = library.log(&root)
                    && log.recent.len() >= 15
                    && let Some(draft) = skills::suggest(&log.recent)
                    && !library.home.join("skills").join(&draft.id).exists()
                {
                    let _ = notify.try_send(b.folder.clone());
                }
            }
        });
        tx
    }
}
