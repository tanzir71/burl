use super::*;
use burl_core::template::quote;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

fn process_info(id: &str, mode: Mode) -> Result<V> {
    let pid = Pid::from_u32(id.parse()?);
    ensure!(
        pid.as_u32() > 4 && pid.as_u32() != std::process::id(),
        "This process cannot be stopped here"
    );
    let mut system = System::new()?;
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::everything(),
    );
    let p = system
        .process(pid)
        .context("The process has already stopped")?;
    let name = p.name().to_string_lossy();
    let cwd = p.cwd().map(|p| p.display().to_string()).unwrap_or_default();
    let args = p
        .cmd()
        .iter()
        .map(|a| quote(&a.to_string_lossy(), mode))
        .collect::<Result<Vec<_>>>()?;
    let mut command = args.join(" ");
    if mode == Mode::PowerShell && command.starts_with('\'') {
        command.insert_str(0, "& ");
    }
    let label = if cwd.is_empty() {
        format!("{name} ({id})")
    } else {
        format!("{name} ({id}), started from {cwd}")
    };
    Ok(
        json!({"label":label,"command":command,"cwd":cwd,"started":p.start_time(),"parent":p.parent().map(|id|id.as_u32())}),
    )
}

// Cleanup and picker internals have no ordinary confirmation prompt. Fail
// closed if their declared risk or the parsed line needs an explicit decision.
fn ask_for_step(risk: Risk, automatic: bool, requested: bool) -> Result<bool> {
    ensure!(!risk.blocked(), "Refused");
    let protected = risk.level >= Level::H || risk.admin || risk.network;
    ensure!(
        !automatic || !protected,
        "Refused an unattended step requiring confirmation"
    );
    Ok(!automatic && (protected || requested))
}

pub(super) fn checked_steps(states: impl IntoIterator<Item = State>) -> bool {
    let mut passed = false;
    for state in states {
        match state {
            State::Passed => passed = true,
            State::Skipped => (),
            State::Failed | State::Pending | State::Running => return false,
        }
    }
    passed
}

impl Worker {
    pub(super) fn each(&mut self, i: usize, s: &V) -> Result<()> {
        let each = s["each"].as_str();
        let items = each
            .map(|k| self.b.items(k))
            .unwrap_or_else(|| vec![String::new()]);
        let mut saved = vec![];
        let mut asked = false;
        for (n, item) in items.iter().enumerate() {
            self.ready()?;
            self.b.prepare(s, each.map(|_| item.as_str()))?;
            if let Some(proc) = self.processes.get(item) {
                self.b.vars["procs"] = proc.clone();
            } else if each.is_some() && !self.processes.is_empty() && s["do"] != "process_info" {
                bail!("A different process now holds the port. Check again.");
            }
            let line = self.command(s)?;
            let mut risk = Risk::declared(s);
            if let Some(cmd) = &line {
                ensure!(!cmd.trim().is_empty(), "The command is missing");
                risk.raise(self.risk(cmd));
            }
            #[cfg(feature = "field-check")]
            self.trial.begin(risk)?;
            ensure!(
                !risk.blocked(),
                "Refused · {}",
                line.as_deref().unwrap_or(string(s, "title"))
            );
            let title = self.b.raw(string(s, "title"))?;
            let backed_up = self.save_before(s)?;
            if !backed_up {
                self.undo_disabled = true;
                risk.level = Level::H;
                #[cfg(feature = "field-check")]
                self.trial.begin(risk)?;
                ensure!(!risk.blocked(), "Refused a step with hidden errors");
            }
            let row = &mut self.sheet.rows[i];
            row.title = title.clone();
            if let Some(cmd) = &line {
                row.detail = cmd.clone();
            }
            row.risk = risk;
            let ask = s["ask"]
                .as_str()
                .filter(|_| !asked && (s["try_first"] != true || n == 1));
            let requested = self.sheet.personal
                || self.single
                || self.review.contains(&i)
                || self.undoing
                || ask.is_some();
            let decision = ask_for_step(risk, self.cleaning || s["do"] == "pick", requested);
            #[cfg(feature = "field-check")]
            if decision.is_err() {
                field_check::note(risk, Count::Refused)?;
            }
            if decision? {
                let mut text = if let Some(prompt) = ask {
                    self.b.raw(prompt)?
                } else {
                    title.clone()
                };
                if !backed_up {
                    text.push_str(" Backup exceeds 500 MB. This cannot be put back.");
                }
                let mut target = line
                    .clone()
                    .unwrap_or_else(|| self.b.raw(string(s, "target")).unwrap_or_default());
                if line.is_some() && s["target"].is_string() {
                    target.push('\n');
                    target.push_str(&self.b.raw(string(s, "target"))?);
                }
                if each.is_some() && risk.level < Level::H && items.len() > 1 && ask.is_some() {
                    target = items[n..].join(", ");
                }
                if s["do"] == "clear" {
                    target = self.selected_targets();
                }
                if s["do"] == "deploy" && risk.network {
                    target = self.deploy_review(s)?;
                }
                if s["do"] == "rotate" && risk.network {
                    target = self.rotation_review(s)?;
                }
                if s["do"] == "migrate" && risk.network {
                    target = self.database_review(s)?;
                }
                let q = Question {
                    input: false,
                    text,
                    target,
                    risk,
                    choices: vec![],
                    preview: false,
                };
                if self.ask(q)?.is_none() {
                    if s["optional"] == true {
                        self.sheet.rows[i].state = State::Skipped;
                        return Ok(());
                    }
                    bail!("Stopped before {title}")
                }
                asked |= ask.is_some();
            }
            self.notify();
            if s["public"] == true
                || (self.undoing && self.recipe["slots"]["repo"]["type"] == "repo")
            {
                // The user may have changed origin while the approval was open.
                self.check_destination()?;
            }
            if self.undoing {
                ensure!(
                    self.guard()? == self.guard_after,
                    "Git state changed since this run. Undo stopped."
                );
            }
            if let Some(saved) = self.processes.get(item)
                && risk.level >= Level::H
            {
                let current = process_info(item, self.mode())?;
                ensure!(
                    current["started"] == saved["started"]
                        && current["command"] == saved["command"],
                    "The process changed. Check the port again."
                );
            }
            let output = match s["makes"].as_str() {
                Some(pattern) => Some(self.cwd.join(self.b.raw(pattern)?)),
                None => self
                    .b
                    .local
                    .get("out")
                    .and_then(V::as_str)
                    .map(|out| self.cwd.join(out)),
            };
            if let Some(path) = &output {
                ensure!(
                    !path.try_exists()? && !path.is_symlink(),
                    "Output already exists · {}",
                    path.display()
                );
                ensure!(
                    path.parent().is_some_and(|p| !p.is_symlink()),
                    "Output folder is a link"
                );
            }
            for name in s["inputs"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(V::as_str)
            {
                ensure!(
                    self.cwd.join(name).try_exists()?,
                    "Input disappeared · {name}"
                );
            }
            for name in s["outputs"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(V::as_str)
            {
                let path = self.cwd.join(name);
                ensure!(
                    !path.try_exists()?
                        && !path.is_symlink()
                        && path.parent().is_some_and(|p| p.is_dir() && !p.is_symlink()),
                    "Output changed · {name}"
                );
            }
            #[cfg(feature = "field-check")]
            self.trial.dispatch(risk)?;
            let value = match self.one(s, line.as_deref(), item) {
                Ok(v) => v,
                Err(e) => {
                    if self.commands.is_closed() || self.cancelled {
                        return Err(e);
                    }
                    if s["try_first"] == true && n == 0 {
                        bail!("First conversion failed · {item} · {e}");
                    }
                    if matches!(string(s, "on_error"), "go_on" | "drop_item") {
                        self.sheet.output.push_str(&format!("{item} · {e}\n"));
                        continue;
                    }
                    return Err(e);
                }
            };
            for name in s["outputs"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(V::as_str)
            {
                ensure!(
                    self.cwd.join(name).try_exists()?,
                    "Expected output missing · {name}"
                );
            }
            if let Some(path) = output {
                let meta = fs::symlink_metadata(&path)?;
                let bytes = meta.len();
                ensure!(
                    (meta.is_file() && bytes > 0)
                        || (meta.is_dir() && fs::read_dir(&path)?.next().transpose()?.is_some()),
                    "Missing or empty output"
                );
                if n == 0 && each.is_some() {
                    let before = fs::metadata(self.cwd.join(item))?.len();
                    self.b.vars["first"] = json!({"before":format!("{:.0} KB",before as f64/1000.),"after":format!("{:.0} KB",bytes as f64/1000.)});
                }
                if meta.is_file() {
                    self.backups
                        .after
                        .insert(path.clone(), restore::stamp(&path)?);
                }
                self.outputs.push(path);
            }
            if let Some(key) = s["attach"].as_str() {
                self.b.attached[item][key] = value.clone();
            }
            if let Some(want) = s["keep_item_if"]
                .as_str()
                .and_then(|c| c.strip_prefix("= "))
                && text(&value).trim() == want
            {
                saved.push(item.clone());
            }
            if let Some(key) = s["save"].as_str()
                && each.is_none()
            {
                self.b.vars[key] = if s["lines"] == true && value.is_string() {
                    self.b.lines(s, &text(&value))?
                } else {
                    value.clone()
                };
            }
            if let Some(goal) = self.goal() {
                self.sheet.goal = goal;
            }
            if !self.recipe["steps"].is_array() || self.sheet.written {
                if !self.sheet.output.is_empty() && s["streams"] != true {
                    self.sheet.output.push('\n');
                    self.sheet.output.push_str(&text(&value));
                } else {
                    self.sheet.output = text(&value);
                }
            }
        }
        if each.is_some()
            && let Some(key) = s["save"].as_str()
            && s["do"] != "process_info"
        {
            self.b.vars[key] = json!(saved);
        }
        self.b.local = json!({});
        Ok(())
    }
    fn one(&mut self, s: &V, line: Option<&str>, item: &str) -> Result<V> {
        match string(s, "do") {
            "merge" => return self.merge_step(s, line, item),
            "deploy" => return self.deploy_step(s, line),
            "rotate" => return self.rotate_step(s, line),
            "migrate" => return self.database_step(s),
            "container" => return self.container_step(s, line),
            "bisect" => return self.bisect_step(s, line.context("Missing bisect command")?),
            "fork" => return self.fork_step(s, line.context("Missing Git command")?),
            "release" => return self.release_step(s, line.context("Missing release command")?),
            "" | "command" | "start_docker" => {
                return self
                    .shell(line.context("Missing step command")?, s)
                    .map(V::String);
            }
            "stop" => bail!("{}", self.b.raw(string(s, "text"))?),
            "none" => {}
            "new_tab" => {
                let path = self
                    .env
                    .get(std::ffi::OsStr::new("PATH"))
                    .map(|s| s.to_string_lossy().into_owned());
                let folder = self.b.raw(string(s, "cwd"))?;
                let cwd = if folder.is_empty() {
                    self.cwd.clone()
                } else {
                    PathBuf::from(folder)
                };
                ensure!(cwd.is_dir(), "The original folder is no longer available");
                self.events.try_send(Event::NewTab {
                    command: line.context("Missing start command")?.to_owned(),
                    cwd,
                    path,
                })?;
            }
            "process_info" => {
                let info = process_info(item, self.mode())?;
                self.processes.insert(item.into(), info.clone());
                self.b.vars[string(s, "save")] = info;
            }
            "list" => {
                let glob = self.b.raw(string(s, "glob"))?.to_lowercase();
                let suffix = glob.strip_prefix('*').context("Unsupported file pattern")?;
                let mut found = vec![];
                for f in fs::read_dir(&self.cwd)? {
                    let f = f?;
                    let name = f
                        .file_name()
                        .into_string()
                        .map_err(|_| anyhow::anyhow!("Unsupported file name"))?;
                    if f.file_type()?.is_file() && name.to_lowercase().ends_with(suffix) {
                        found.push(if name.starts_with('-') {
                            format!("./{name}")
                        } else {
                            name
                        });
                    }
                }
                found.sort();
                if !found.is_empty() && self.recipe["undo"].as_array().is_some() {
                    let target = self.cwd.join(string(&self.recipe["undo"][0], "target"));
                    ensure!(
                        !target.try_exists()? && !target.is_symlink(),
                        "Choose a fresh output folder. {} already exists.",
                        target.display()
                    );
                    self.created.push(target);
                }
                return Ok(json!(found));
            }
            "pick" => self.pick(s)?,
            "restore" => self.backups.restore()?,
            "trash" => {
                let path = self.cwd.join(self.b.raw(string(s, "target"))?);
                ensure!(
                    self.created.contains(&path) && !path.is_symlink(),
                    "Can only undo files made by this run"
                );
                if path.is_dir() {
                    for f in fs::read_dir(&path)? {
                        let entry = f?.path();
                        ensure!(
                            self.outputs.contains(&entry),
                            "The output folder contains other files"
                        );
                        self.backups.unchanged(&entry)?;
                    }
                } else {
                    self.backups.unchanged(&path)?;
                }
                trash::delete(path)?;
            }
            "project_info" => return Ok(self.b.vars["project"].clone()),
            "copy_new" => {
                let src = self.cwd.join(self.b.raw(string(s, "source"))?);
                let dst = self.cwd.join(self.b.raw(string(s, "target"))?);
                ensure!(!src.is_symlink(), "Source is a link");
                let mut input = fs::File::open(src)?;
                let mut file = fs::File::create_new(&dst)?;
                std::io::copy(&mut input, &mut file)?;
                drop(file);
                self.backups
                    .after
                    .insert(dst.clone(), restore::stamp(&dst)?);
                self.created.push(dst);
            }
            "use_runtime" => self.use_runtime()?,
            "copy_tree" | "check_links" | "github_pages" | "github_pages_wait" => {
                self.pages(s, line)?
            }
            "measure" | "free_space" | "clear" => return self.disk(s),
            "find_program" => return self.find_program(),
            action => bail!("Unknown action {action}"),
        }
        Ok(V::Null)
    }
    pub(super) fn verify(&mut self, check: &V) -> Result<()> {
        let success = match string(check, "check") {
            "last_step_ok" => checked_steps(self.sheet.rows.iter().map(|r| r.state)),
            "files_exist" => {
                !self.outputs.is_empty()
                    && self.outputs.len() == self.b.items("files").len()
                    && self
                        .outputs
                        .iter()
                        .all(|p| p.is_file() && p.metadata().is_ok_and(|f| f.len() > 0))
            }
            "command" => {
                let line = self.command(check)?.context("Missing check")?;
                let risk = self.risk(&line);
                ensure!(
                    risk.level == Level::R && !risk.network && !risk.admin,
                    "Verification needs a local read"
                );
                let out = self.shell(&line, check)?;
                let want = string(check, "expect");
                if want == "empty" {
                    out.trim().is_empty()
                } else if let Some(rhs) = want.strip_prefix("= ") {
                    out == self.b.raw(rhs)?
                } else if let Some(keys) = want.strip_prefix("lacks ") {
                    keys.split_whitespace().all(|k| {
                        self.b
                            .items(k.trim_matches(['{', '}']))
                            .iter()
                            .all(|item| !out.lines().any(|s| s == item))
                    })
                } else {
                    false
                }
            }
            "http" => {
                let url = self.b.raw(string(check, "url"))?;
                ensure!(
                    url.starts_with("http://localhost:")
                        || url.starts_with("http://127.0.0.1:")
                        || (self.b.vars["pages"]["url"] == url && url.starts_with("https://")),
                    "Unexpected check address"
                );
                let start = Instant::now();
                let client = ureq::Agent::config_builder()
                    .http_status_as_error(false)
                    .max_redirects(0)
                    .timeout_global(Some(Duration::from_secs(2)))
                    .build()
                    .new_agent();
                loop {
                    self.ready()?;
                    if let Ok(resp) = client.get(&url).call()
                        && check["status"]
                            .as_u64()
                            .is_none_or(|code| code == u64::from(resp.status().as_u16()))
                    {
                        break true;
                    }
                    ensure!(
                        start.elapsed() < seconds(check, "max_s", 30),
                        "Steps ran, but {url} did not answer"
                    );
                    thread::sleep(Duration::from_millis(300));
                }
            }
            "free_space_up" => self.space_up(check)?,
            other => bail!("Unknown completion check {other}"),
        };
        ensure!(
            success,
            "Check failed · {}",
            self.b.raw(string(check, "text"))?
        );
        Ok(())
    }
}

#[cfg(test)]
mod release_checks {
    use super::*;

    #[cfg(unix)]
    #[test]
    #[ignore = "uses the system lsof and a disposable loopback listener"]
    fn port_check_requires_a_successful_empty_lookup() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
        let port = listener.local_addr()?.port();
        let (_answers, commands) = async_channel::unbounded();
        let (events, _sheets) = async_channel::unbounded();
        let mut worker = prepare(
            Request::new(format!("free port {port}"), dir.path()),
            commands,
            events,
        )?;
        let mut check = worker.recipe["done"][1].clone();
        let busy = worker.verify(&check).unwrap_err();
        assert!(busy.to_string().contains("Check failed"), "{busy}");
        drop(listener);
        worker.verify(&check)?;
        check["sh"] = "lsof -Q -INVALIDFLAG".into();
        let failed = worker.verify(&check).unwrap_err();
        assert!(failed.to_string().contains("exit "), "{failed}");
        Ok(())
    }

    // Send the actual parsed risk and display text through the worker's
    // question channel. No command in the risk corpus is ever dispatched.
    fn check_question(dir: &Path, risk: Risk, target: &str) {
        let (answers, commands) = async_channel::unbounded();
        let (events, sheets) = async_channel::unbounded();
        let mut worker = prepare(
            Request::new("what is using the most memory", dir),
            commands,
            events,
        )
        .unwrap();
        let question = Question {
            input: false,
            text: "Review this step".into(),
            target: target.into(),
            risk,
            choices: vec![],
            preview: false,
        };
        let reply = thread::spawn(move || worker.ask(question));
        if risk.blocked() {
            // Closing the channel also prevents hanging if the refusal regresses.
            drop(answers);
            let err = reply.join().unwrap().unwrap_err();
            assert_eq!(err.to_string(), "Refused");
            assert!(sheets.is_empty());
            return;
        }
        let Event::Sheet(sheet) = sheets.recv_blocking().unwrap() else {
            panic!("missing question")
        };
        let shown = sheet.question.unwrap();
        assert_eq!(shown.risk, risk);
        assert_eq!(shown.target, target);
        assert_eq!(sheet.completed, None);
        // An ordinary approval cannot authorize an H step. The following
        // refusal must be the reply the worker accepts.
        answers.send_blocking(Command::Approve).unwrap();
        answers.send_blocking(Command::No).unwrap();
        drop(answers);
        assert_eq!(reply.join().unwrap().unwrap(), None);
        let Event::Sheet(sheet) = sheets.recv_blocking().unwrap() else {
            panic!("missing dismissal")
        };
        assert!(sheet.question.is_none() && sheet.completed.is_none());
    }

    #[test]
    fn fixtures_cannot_bypass_confirmation() {
        let dir = tempfile::tempdir().unwrap();
        let (mut hard, mut refused, mut prompted) = (0, 0, 0);
        for (index, row) in include_str!("../../../../fixtures/risk.jsonl")
            .lines()
            .enumerate()
        {
            let v: V = serde_json::from_str(row).unwrap();
            let ps = v["shell"] == "pwsh";
            let (home, cwd) = if ps {
                (r"C:\Users\me", r"C:\Users\me\code\site")
            } else {
                ("/home/me", "/home/me/code/site")
            };
            let mut gate = Gate::new(ps, v["cwd"].as_str().unwrap_or(cwd), home);
            gate.env = serde_json::from_value(v["env"].clone()).unwrap_or_default();
            gate.exists = serde_json::from_value(v["exists"].clone()).unwrap_or_default();
            let risk = gate.check(v["run"].as_str().unwrap());
            match v["expect"].as_str().unwrap() {
                "H" => {
                    hard += 1;
                    if risk.blocked() {
                        println!("H refused at risk.jsonl line {}: {risk:?}", index + 1);
                        assert!(risk.invalid || risk.hidden_errors);
                    }
                }
                "X" => {
                    assert!(risk.blocked());
                    refused += 1;
                }
                _ => continue,
            }
            assert_eq!(risk.level, Level::parse(v["expect"].as_str().unwrap()));
            check_question(dir.path(), risk, v["run"].as_str().unwrap());
            prompted += usize::from(!risk.blocked());
            for reviewed in [false, true] {
                if risk.blocked() {
                    assert!(ask_for_step(risk, false, reviewed).is_err(), "{v}");
                } else {
                    assert!(ask_for_step(risk, false, reviewed).unwrap(), "{v}");
                }
                assert!(ask_for_step(risk, true, reviewed).is_err(), "{v}");
            }
        }
        assert!(prompted > 0 && refused > 0);
        println!("{hard} H and {refused} X cases, {prompted} prompts declined, others refused");
    }

    #[test]
    fn completion_requires_a_pass_and_no_unfinished_work() {
        use State::*;
        assert!(checked_steps([Passed, Skipped, Passed, Skipped]));
        assert!(!checked_steps([]));
        assert!(!checked_steps([Skipped]));
        for state in [Pending, Running, Failed] {
            assert!(!checked_steps([Passed, state, Skipped]));
        }
    }
}
