//! Outside history has no trustworthy exit status. Show aggregate suggestions
//! for explicit review only. Do not persist these commands or send them to a model.
use super::*;
use std::process::Command;
#[derive(Default, Debug)]
pub struct Hints {
    pub pairs: Vec<(String, usize)>,
    pub style: Vec<String>,
}
fn history_files(home: &Path) -> Vec<PathBuf> {
    let mut paths = vec![];
    for rel in [
        ".bash_history",
        ".zsh_history",
        ".local/share/fish/fish_history",
        "AppData/Roaming/Microsoft/Windows/PowerShell/PSReadLine/ConsoleHost_history.txt",
        ".local/share/powershell/PSReadLine/ConsoleHost_history.txt",
    ] {
        if let Ok(path) = files::path(home, rel)
            && small(&path)
        {
            paths.push(path)
        }
    }
    paths
}
fn small(p: &Path) -> bool {
    p.symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= 2 * 1024 * 1024)
}
fn sessions(home: &Path) -> Vec<PathBuf> {
    fn visit(dir: &Path, depth: usize, paths: &mut Vec<PathBuf>) {
        if depth == 0 || dir.is_symlink() || paths.len() >= 32 {
            return;
        }
        if let Ok(entries) = fs::read_dir(dir) {
            for e in entries.flatten().take(1024) {
                if paths.len() >= 32 {
                    return;
                }
                let path = e.path();
                if path.is_symlink() {
                    continue;
                }
                if path.is_dir() {
                    visit(&path, depth - 1, paths)
                } else if path.extension().is_some_and(|s| s == "jsonl") && small(&path) {
                    paths.push(path)
                }
            }
        }
    }
    let mut result = vec![];
    for folder in [".codex/sessions", ".claude/projects"] {
        if let Ok(dir) = files::path(home, folder) {
            visit(&dir, 6, &mut result)
        }
    }
    result
}
fn git(cwd: &Path, args: &[&str]) -> String {
    let mut command = Command::new("git");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command
        .current_dir(cwd)
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .arg("--no-pager")
        .args(args)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}
fn commits(cwd: &Path) -> usize {
    git(cwd, &["rev-list", "--max-count=200", "--count", "HEAD"])
        .trim()
        .parse()
        .unwrap_or(0)
}
fn branches(cwd: &Path) -> String {
    git(
        cwd,
        &[
            "for-each-ref",
            "--count=100",
            "--format=%(refname:short)",
            "refs/heads",
        ],
    )
}
impl Library {
    pub fn source_count(&self, cwd: &Path, index: usize) -> usize {
        let Some(home) = self.home.parent() else {
            return 0;
        };
        match index {
            1 => history_files(home)
                .into_iter()
                .filter_map(|p| fs::read(p).ok())
                .map(|b| {
                    b.split(|c| *c == b'\n')
                        .filter(|s| !s.is_empty())
                        .count()
                        .min(1000)
                })
                .sum(),
            2 => commits(cwd) + branches(cwd).lines().count(),
            3 => sessions(home).len(),
            _ => 0,
        }
    }
    pub fn hints(&self, cwd: &Path, enabled: [bool; 4], dir: &Directory) -> Hints {
        let Some(home) = self.home.parent() else {
            return Hints::default();
        };
        let mut hints = Hints::default();
        let mut counts = BTreeMap::new();
        let gate = Gate::new(cfg!(windows), "", "");
        let mut observe = |cmd: &str| {
            if cmd.len() > 512 {
                return;
            }
            if let Some(pair) = taste::observed(&gate, cmd)
                && !dir.project.ignored(&pair)
                && !dir.global.ignored(&pair)
                && !dir
                    .habits()
                    .any(|h| h.swap == pair || h.swap == taste::reverse(&pair))
            {
                *counts.entry(pair).or_insert(0usize) += 1;
            }
        };
        if enabled[1] {
            for path in history_files(home) {
                let content = fs::read_to_string(path).unwrap_or_default();
                for line in content.lines().rev().take(1000) {
                    let line = if line.starts_with(": ") {
                        line.split_once(';').map_or("", |(_, cmd)| cmd)
                    } else {
                        line.strip_prefix("- cmd: ").unwrap_or(line)
                    };
                    observe(line);
                }
            }
        }
        if enabled[2] {
            let subjects = git(
                cwd,
                &["log", "-200", "--format=%s", "--no-show-signature", "HEAD"],
            );
            let branches = branches(cwd);
            for (label, seen, total) in [
                (
                    "commit subjects start with a type",
                    subjects
                        .lines()
                        .filter(|l| {
                            l.split_once(':')
                                .is_some_and(|(word, _)| word.len() < 24 && !word.contains(' '))
                        })
                        .count(),
                    subjects.lines().count(),
                ),
                (
                    "branches use a group/name",
                    branches.lines().filter(|s| s.contains('/')).count(),
                    branches.lines().count(),
                ),
            ] {
                if total != 0 {
                    hints.style.push(format!("{seen} of {total} {label}"))
                }
            }
        }
        if enabled[3] {
            for path in sessions(home) {
                let content = fs::read_to_string(path).unwrap_or_default();
                for line in content.lines().filter(|l| l.len() <= 65536) {
                    let Ok(v) = serde_json::from_str::<V>(line) else {
                        continue;
                    };
                    let call = &v["payload"];
                    if call["type"] == "function_call"
                        && call["name"] == "exec_command"
                        && let Some(args) = call["arguments"]
                            .as_str()
                            .and_then(|s| serde_json::from_str::<V>(s).ok())
                        && let Some(cmd) = args["cmd"].as_str()
                    {
                        observe(cmd)
                    }
                    for part in v["message"]["content"].as_array().into_iter().flatten() {
                        if part["type"] == "tool_use"
                            && part["name"] == "Bash"
                            && let Some(cmd) = part["input"]["command"].as_str()
                        {
                            observe(cmd)
                        }
                    }
                }
            }
        }
        hints.pairs = counts.into_iter().filter(|(_, n)| *n >= 2).collect();
        hints.pairs.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        hints.pairs.truncate(3);
        hints
    }
}
#[cfg(test)]
#[test]
fn only_opted_in_aggregates() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let db = Store::start(&tmp.path().join("history.db"))?.0;
    let lib = Library::new(tmp.path().join(".burl"), "pc".into(), db);
    files::write(
        tmp.path(),
        ".bash_history",
        "pnpm install\npnpm install\necho private\n",
    )?;
    let event = json!({"payload":{"type":"function_call","name":"exec_command","arguments":json!({"cmd":"git status -s"}).to_string()}});
    files::write(
        tmp.path(),
        ".codex/sessions/example.jsonl",
        &format!("{event}\n{event}"),
    )?;
    let dir = Directory::default();
    assert_eq!(lib.source_count(tmp.path(), 1), 3);
    assert_eq!(lib.source_count(tmp.path(), 3), 1);
    assert!(
        lib.hints(tmp.path(), [true, false, false, false], &dir)
            .pairs
            .is_empty()
    );
    let hints = lib.hints(tmp.path(), [true, true, false, true], &dir);
    assert_eq!(hints.pairs.len(), 2);
    assert!(dir.habits().next().is_none());
    Ok(())
}
