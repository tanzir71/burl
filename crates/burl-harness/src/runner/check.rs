//! Preflight untrusted WRITE answers and recalled plans on the runner thread.
use super::*;
use crate::history::{Cache, Store};
use burl_core::{
    Programs,
    model::{Prompt, present},
    template::quote,
    written::{self, listed},
};
use regex::Regex;
use std::{collections::BTreeSet, sync::LazyLock, time::UNIX_EPOCH};

#[derive(Default, Debug, Clone)]
pub(super) struct Plan {
    pub lines: Vec<String>,
    pub proposals: Vec<String>,
    pub pick: Option<V>,
    pub steps: Vec<V>,
    pub tools: BTreeMap<String, String>,
    pub created: BTreeSet<PathBuf>,
    pub notes: Vec<String>,
}
fn executable(name: &str, path: Option<&str>) -> Option<PathBuf> {
    let search = path
        .map(std::ffi::OsString::from)
        .or_else(|| std::env::var_os("PATH"))?;
    std::env::split_paths(&search)
        .filter(|p| p.is_absolute())
        .map(|p| p.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)))
        .find(|p| p.is_file())
}
pub(super) fn version(name: &str, path: Option<&str>) -> Option<String> {
    let file = executable(name, path)
        .or_else(|| executable(if cfg!(windows) { "pwsh" } else { "bash" }, path))?;
    let meta = file.metadata().ok()?;
    let time = meta
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_nanos();
    Some(format!("{}:{}:{time}", file.display(), meta.len()))
}
fn help(req: &Request, name: &str, version: &str) -> Option<String> {
    if !listed("help", name) {
        return None;
    }
    let key = format!("{name}/{version}");
    let store = req.store.as_ref()?;
    if let Some(hit) = store.lookup(Cache::Help, key.clone()) {
        return Some(hit);
    }
    let file = executable(name, req.path.as_deref())?.canonicalize().ok()?;
    if file.starts_with(req.cwd.canonicalize().ok()?) {
        return None;
    }
    // Probe only a known executable with a fixed argument in an empty folder.
    let dir = tempfile::tempdir().ok()?;
    let path = quote(
        file.to_str()?,
        if cfg!(windows) {
            Mode::PowerShell
        } else {
            Mode::Bash
        },
    )
    .ok()?;
    let line = if cfg!(windows) {
        format!("& {path} --help")
    } else {
        format!("{path} --help")
    };
    let o = process::run(
        dir.path(),
        &Env::new(),
        &line,
        Duration::from_secs(3),
        false,
        |_| Ok(()),
    )
    .ok()?;
    let output = format!("{}\n{}", o.out, o.err);
    if o.code != 0 || !output.contains("--") || output.len() > 1024 * 1024 {
        return None;
    }
    store.cache(Cache::Help, key, Some(output.clone()));
    Some(output)
}
fn cmdlet_flags(args: &[String], help: &str, name: &str) -> Result<()> {
    for arg in args.iter().take_while(|v| v.as_str() != "--") {
        let flag = arg.split(':').next().unwrap().to_ascii_lowercase();
        if flag.starts_with('-') && flag.as_bytes().get(1).is_some_and(u8::is_ascii_alphabetic) {
            let mut matches = help
                .split_whitespace()
                .map(str::to_ascii_lowercase)
                .filter(|p| p.starts_with(&flag));
            ensure!(
                help.split_whitespace()
                    .any(|p| p.eq_ignore_ascii_case(&flag))
                    || matches.next().is_some() && matches.next().is_none(),
                "{arg} is not a parameter of {name}"
            );
        }
    }
    Ok(())
}
fn flags(args: &[String], help: &str, name: &str) -> Result<()> {
    static FLAG: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?:^|[\s,|\[])(--?[a-zA-Z][\w-]*)").unwrap());
    let found: BTreeSet<_> = FLAG.captures_iter(help).map(|m| m[1].to_string()).collect();
    if found.len() < 2 {
        return Ok(());
    }
    for arg in args.iter().take_while(|v| v.as_str() != "--") {
        let flag = arg.split('=').next().unwrap();
        if flag.starts_with("--") && flag.len() > 2
            || flag.len() == 2 && flag.starts_with('-') && flag.as_bytes()[1].is_ascii_alphabetic()
        {
            ensure!(found.contains(flag), "{flag} is not a flag of {name}");
        }
    }
    Ok(())
}
fn path_like(value: &str) -> bool {
    value.contains(['/', '\\'])
        || value.starts_with('.')
        || Path::new(value)
            .extension()
            .is_some_and(|ext| ext.to_string_lossy().chars().any(char::is_alphabetic))
}
fn glob_files(cwd: &Path, word: &str) -> Result<Vec<String>> {
    ensure!(
        !word.contains("**")
            && !Path::new(word).is_absolute()
            && !word.split(['/', '\\']).any(|p| p == ".."),
        "Choose a glob in the project folder"
    );
    let prefix = glob::Pattern::escape(cwd.to_str().context("Invalid folder")?);
    let mut files = vec![];
    for path in glob::glob_with(
        &format!("{prefix}/{word}"),
        glob::MatchOptions {
            case_sensitive: !cfg!(windows),
            require_literal_separator: true,
            require_literal_leading_dot: true,
        },
    )? {
        let path = path?;
        let name = path
            .strip_prefix(cwd)?
            .to_str()
            .context("Invalid file name")?;
        ensure!(
            !name.starts_with('-') && !name.chars().any(char::is_control),
            "Invalid filename for expansion"
        );
        files.push(name.to_string());
        ensure!(files.len() <= 256, "Too many matches. Narrow the pattern.");
    }
    ensure!(!files.is_empty(), "Nothing matches {word}");
    Ok(files)
}
impl Plan {
    pub(super) fn add(
        &mut self,
        req: &Request,
        programs: &Programs,
        p: &Prompt,
        raw: &str,
    ) -> Result<()> {
        let home = std::env::home_dir().unwrap_or_default();
        let gate = Gate::new(
            cfg!(windows),
            req.cwd.to_str().unwrap_or(""),
            home.to_str().unwrap_or(""),
        );
        let swap = if req.edited.is_none() {
            req.directory
                .as_ref()
                .and_then(|prefs| prefs.apply(&gate, raw, &req.line))
        } else {
            None
        };
        let raw = if let Some((line, why, _)) = &swap {
            self.notes.push(why.clone());
            line.as_str()
        } else {
            raw
        };
        let mut pieces = written::parse(&gate, raw)?;
        let mut lines = vec![];
        let mut questions = vec![];
        let mut inputs = vec![];
        let mut outputs = vec![];
        let mut backups = vec![];
        let mut before = gate.check(raw);
        for part in &mut pieces {
            let name = gate.name(&part.name);
            let program = if cfg!(windows) {
                part.name.trim_end_matches(".exe").to_lowercase()
            } else {
                part.name.clone()
            };
            if !programs.contains(&program) && !programs.contains(&name) {
                let hint = programs.closest(&program).map_or_else(
                    || format!("Install {program}"),
                    |v| format!("Did you mean {v}?"),
                );
                bail!("{program} is not installed. {hint}")
            }
            ensure!(!listed("indirect", &name), "Choose a direct program");
            let ver = version(&program, req.path.as_deref())
                .context("Could not identify the program version")?;
            if let Some(help) = programs.parameters.get(&name) {
                cmdlet_flags(&part.args, help, &name)?;
            } else if part.args.iter().any(|s| s.starts_with('-'))
                && let Some(help) = help(req, &program, &ver)
            {
                // Program-level help cannot validate options of a subcommand.
                if !part.args.first().is_some_and(|a| {
                    !a.starts_with('-')
                        && help.lines().any(|l| l.split_whitespace().next() == Some(a))
                }) {
                    flags(&part.args, &help, &program)?;
                }
            }
            self.tools.insert(program.clone(), ver);
            let mut commas = vec![];
            let args = std::mem::take(&mut part.args);
            for (i, word) in args.iter().enumerate() {
                let prev = i.checked_sub(1).map_or("", |n| args[n].as_str());
                let val = word
                    .split_once('=')
                    .filter(|_| word.starts_with('-'))
                    .map_or(word.as_str(), |(_, v)| v);
                ensure!(
                    !val.starts_with("\\\\") && !val.starts_with("//"),
                    "Use a local path"
                );
                let host = val
                    .split_once("://")
                    .map(|(_, v)| v.split(['/', ':', '?', '#']).next().unwrap_or_default());
                for target in std::iter::once(val).chain(host) {
                    if !target.starts_with('-')
                        && present(target, &p.output)
                        && !present(target, &p.request)
                    {
                        questions.push(target.to_owned());
                    }
                }
                let flag = word
                    .split_once('=')
                    .filter(|_| word.starts_with('-'))
                    .map_or(prev, |(key, _)| key);
                if val.starts_with('-') || val.contains("://") || listed("patterns", flag) {
                    part.args.push(word.clone());
                    continue;
                }
                let output = listed("output_flag", flag)
                    || listed("outputs", &name)
                        && (!prev.starts_with('-')
                            || prev.eq_ignore_ascii_case("-path")
                            || prev.eq_ignore_ascii_case("-literalpath")
                            || i + 1 == args.len() && !prev.eq_ignore_ascii_case("-itemtype"))
                    || listed("last_output", &name)
                        && i + 1 == args.len()
                        && !args.iter().any(|a| a == "mogrify");
                let input = listed("input_flag", flag)
                    || listed("inputs", &name)
                        && (!prev.starts_with('-') || prev.eq_ignore_ascii_case("-path"))
                    || path_like(val)
                    || listed("last_output", &name) && i == 0;
                let glob = val.contains(['*', '?']);
                if glob && !output && val == word {
                    let files = glob_files(&req.cwd, word)?;
                    self.notes
                        .push(format!("{} files match {word}", files.len()));
                    if cfg!(windows) && name.contains('-') {
                        let offset = part.args.len();
                        commas.extend(offset + 1..offset + files.len());
                    }
                    inputs.extend(files.iter().cloned());
                    part.args.extend(files);
                    continue;
                }
                if output || input {
                    ensure!(!glob, "Use a single output path");
                    let path = req.cwd.join(val);
                    if output {
                        ensure!(
                            !path.try_exists()?
                                && !path.is_symlink()
                                && !self.created.contains(&path),
                            "Output already exists · {val}"
                        );
                        let parent = path.parent().context("Missing output folder")?;
                        ensure!(
                            (parent.is_dir() && !parent.is_symlink())
                                || self.created.contains(parent),
                            "Missing output folder · {}",
                            parent.display()
                        );
                        outputs.push(val.to_owned());
                        self.notes.push(format!("{val} does not exist yet"));
                    } else {
                        ensure!(
                            path.try_exists()? || self.created.contains(&path),
                            "Missing input · {val}"
                        );
                        inputs.push(val.to_owned());
                    }
                }
                part.args.push(word.clone());
            }
            self.notes.push(format!("{program} is installed"));
            lines.push(part.with_arrays(cfg!(windows), &commas)?);
        }
        let line = lines.join(" | ");
        ensure!(line.len() <= 12000, "Too many matches to preview");
        ensure!(
            !self.lines.contains(&line),
            "The same command was proposed twice"
        );
        before.raise(gate.check(&line));
        ensure!(!before.blocked(), "Refused an unsafe or invalid command");
        if before.level >= Level::C {
            for name in &inputs {
                if req.cwd.join(name).is_file() {
                    backups.push(name.clone());
                }
            }
        }
        let mut step = json!({"title":line,"written":line,"risk":format!("{:?}",before.level),"inputs":inputs,"outputs":outputs,"backup":backups});
        if !questions.is_empty() {
            step["ask"] = format!(
                "Use this value from program output? {}",
                questions.join(", ")
            )
            .into();
        }
        for item in &outputs {
            self.created.insert(req.cwd.join(item));
        }
        if let Some((_, _, pair)) = &swap {
            step["habit"] = pair.clone().into();
        }
        self.steps.push(step);
        self.lines.push(line);
        self.proposals.push(raw.to_string());
        Ok(())
    }
    pub(super) fn recipe(&self) -> V {
        json!({"title":"Written commands","written":true,"steps":self.steps,"done":[{"check":"last_step_ok","text":"All commands exited successfully"}]})
    }
}
pub(super) fn remember(store: &Store, key: String, plan: &Plan) {
    store.cache(
        Cache::Recall,
        key,
        Some(json!({"lines":plan.proposals,"tools":plan.tools,"pick":plan.pick}).to_string()),
    );
}
#[derive(Debug, PartialEq)]
pub(super) enum Hit {
    Written(Vec<String>),
    Picked(V),
}
pub(super) fn recall(req: &Request, key: &str) -> Option<Hit> {
    let hit = req.store.as_ref()?.lookup(Cache::Recall, key.into())?;
    let value: V = serde_json::from_str(&hit).ok()?;
    for (name, ver) in value["tools"].as_object()? {
        if version(name, req.path.as_deref())? != ver.as_str()? {
            return None;
        }
    }
    if value["pick"].is_object() {
        return Some(Hit::Picked(value["pick"].clone()));
    }
    let lines: Vec<String> = serde_json::from_value(value["lines"].clone()).ok()?;
    (1..=burl_core::model::MAX_STEPS)
        .contains(&lines.len())
        .then_some(Hit::Written(lines))
}

#[cfg(test)]
mod tests {
    use super::*;
    use burl_core::model::{Ask, Context};
    #[test]
    #[cfg(windows)]
    fn installed_powershell_inventory() {
        let mut programs = Programs::new();
        crate::models::shell_inventory(&mut programs);
        assert!(programs.shell.starts_with("PowerShell 7"));
        assert!(programs.contains("Sort-Object"));
        let help = &programs.parameters["get-childitem"];
        assert!(cmdlet_flags(&["-File".into(), "-r".into()], help, "Get-ChildItem").is_ok());
        assert!(cmdlet_flags(&["-madeup".into()], help, "Get-ChildItem").is_err());
    }
    #[test]
    fn paths_flags_output_and_recall() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        fs::write(tmp.path().join("one.txt"), "1")?;
        fs::write(tmp.path().join("two.txt"), "2")?;
        let mut req = Request::new("show the contents", tmp.path());
        req.store = Some(Store::start(&tmp.path().join("history.db"))?.0);
        let p = Context {
            output: "one.txt".into(),
            ..Default::default()
        }
        .prompt(&req.line, Ask::Write, &[], "")?;
        let programs = Programs::new();
        let mut plan = Plan::default();
        plan.add(&req, &programs, &p, "cat *.txt")?;
        assert!(plan.notes[0].contains("2 files"));
        assert!(plan.lines[0].contains("one.txt"));
        plan.add(&req, &programs, &p, "cat one.txt")?;
        assert!(plan.steps[1]["ask"].is_string());
        for cmd in [
            "cat missing.txt",
            "cat *.zzz",
            "gti status",
            "cat one.txt; pwd",
        ] {
            assert!(
                Plan::default().add(&req, &programs, &p, cmd).is_err(),
                "{cmd}"
            );
        }
        assert!(flags(&["--bad".into()], "-a --one --two", "example").is_err());
        remember(req.store.as_ref().unwrap(), "key".into(), &plan);
        assert_eq!(recall(&req, "key"), Some(Hit::Written(plan.proposals)));
        assert_eq!(recall(&req, "other"), None);
        Ok(())
    }
}
