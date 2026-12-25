//! A repair owns only the proposed source file. Everything else, including
//! which commands to run and when to stop, is decided here.
use super::*;
use crate::router::{Excerpt, Text};
use patch::{Change, Source};
use std::sync::mpsc;
use suite::{Report, Suite};

mod patch;
pub(super) mod suite;

struct Fix<'a> {
    #[cfg(feature = "field-check")]
    trial: Trial,
    req: &'a Request,
    commands: &'a Receiver<Command>,
    events: &'a Sender<Event>,
    sheet: Sheet,
    start: Instant,
    undo: Option<(Source, Change)>,
}
pub(super) fn run(
    req: &Request,
    commands: &Receiver<Command>,
    events: &Sender<Event>,
    explain: bool,
) -> Result<()> {
    let mut f = Fix {
        #[cfg(feature = "field-check")]
        trial: Trial::default(),
        req,
        commands,
        events,
        sheet: Sheet {
            line: req.line.clone(),
            source: if explain {
                "Explain a command"
            } else {
                "Fix the failing test"
            }
            .into(),
            ..Default::default()
        },
        start: Instant::now(),
        undo: None,
    };
    let result = if explain { f.explain() } else { f.execute() };
    #[cfg(feature = "field-check")]
    if !explain {
        f.trial.finish(result.is_ok())?;
    }
    f.sheet.needs_model = result.as_ref().is_err_and(|e| e.is::<NeedsModel>());
    f.finish(result)?;
    if let Some((source, change)) = f.undo.take() {
        while let Ok(cmd) = commands.recv_blocking() {
            match cmd {
                Command::Undo => {
                    let restored = source
                        .restore(&change)
                        .map(|_| format!("Put back {} from the restore point", source.file));
                    #[cfg(feature = "field-check")]
                    {
                        if restored.is_ok() {
                            f.trial.passed();
                        }
                        f.trial.finish(restored.is_ok())?;
                    }
                    f.finish(restored)?;
                    break;
                }
                Command::Cancel => break,
                _ => {}
            }
        }
    }
    Ok(())
}
impl Fix<'_> {
    fn notify(&mut self) -> Result<()> {
        self.sheet.elapsed = self.start.elapsed();
        self.events
            .try_send(Event::Sheet(Box::new(self.sheet.clone())))
            .map_err(|_| anyhow::anyhow!("Closed"))
    }
    fn finish(&mut self, result: Result<String>) -> Result<()> {
        self.sheet.question = None;
        self.sheet.patch = false;
        self.sheet.paused = false;
        self.sheet.completed = Some(result.is_ok());
        self.sheet.undo = self.undo.is_some();
        self.sheet.message = result.unwrap_or_else(|e| e.to_string());
        self.notify()
    }
    fn poll(&mut self) -> Result<()> {
        ensure!(!self.commands.is_closed(), "Closed");
        while let Ok(c) = self.commands.try_recv() {
            match c {
                Command::Cancel | Command::No => bail!("Stopped"),
                Command::Pause => self.sheet.paused = true,
                Command::Resume => self.sheet.paused = false,
                _ => {}
            }
        }
        if self.sheet.paused {
            self.notify()?;
            loop {
                match self.commands.recv_blocking()? {
                    Command::Cancel | Command::No => bail!("Stopped"),
                    Command::Resume => break,
                    _ => {}
                }
            }
            self.sheet.paused = false;
            self.notify()?;
        }
        if self.start.elapsed().as_secs() != self.sheet.elapsed.as_secs() {
            self.notify()?;
        }
        Ok(())
    }
    fn waiting<T: Send + 'static>(
        &mut self,
        work: impl FnOnce() -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let _ = tx.send(work());
        });
        loop {
            self.poll()?;
            match rx.recv_timeout(Duration::from_millis(80)) {
                Ok(v) => return v,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(_) => bail!("Server stopped"),
            }
        }
    }
    fn row(&mut self, title: &str, detail: &str, state: State, risk: Risk) -> Result<usize> {
        let index = self.sheet.rows.len();
        self.sheet.rows.push(Row {
            title: title.into(),
            detail: detail.into(),
            risk,
            state,
            hidden: false,
            asks: false,
        });
        self.notify()?;
        Ok(index)
    }
    fn ask(&mut self, text: &str, target: &str, risk: Risk) -> Result<Command> {
        ensure!(!risk.blocked(), "Refused");
        self.poll()?;
        self.sheet.question = Some(Question {
            text: text.into(),
            target: target.into(),
            risk,
            input: false,
            preview: false,
            choices: vec![],
        });
        self.notify()?;
        #[cfg(feature = "field-check")]
        field_check::note(risk, Count::Asked)?;
        let answer = loop {
            let c = self.commands.recv_blocking()?;
            #[cfg(feature = "field-check")]
            if matches!(c, Command::Cancel | Command::No) {
                field_check::note(risk, Count::Declined)?;
            }
            match c {
                Command::Cancel | Command::No => bail!("Stopped"),
                Command::Approve if risk.level < Level::H => break c,
                Command::ConfirmHard if risk.level == Level::H => break c,
                Command::Fill(_) | Command::Another if self.sheet.patch => break c,
                _ => {}
            }
        };
        #[cfg(feature = "field-check")]
        if matches!(answer, Command::ConfirmHard) {
            self.trial.confirm(risk)?;
        }
        self.sheet.question = None;
        self.sheet.patch = false;
        self.notify()?;
        Ok(answer)
    }
    fn remote(&mut self, t: &Text, explain: bool) -> Result<String> {
        let r = self.req.router.clone();
        let x = r.preview(t, self.req.thread_id, explain)?;
        let risk = Risk {
            network: true,
            ..Default::default()
        };
        let row = self.row(
            if explain {
                "Explain through OpenRouter"
            } else {
                "Patch through OpenRouter"
            },
            &x.description,
            State::Pending,
            risk,
        )?;
        self.ask(
            &format!("Send to openrouter.ai? {}", x.description),
            &x.preview,
            risk,
        )?;
        self.sheet.rows[row].state = State::Running;
        self.notify()?;
        let store = self.req.store.clone();
        let receipt = self.waiting(move || r.send(x, store.as_ref()))?;
        self.sheet.cached = receipt.cached;
        self.sheet.rows[row].detail = receipt.details;
        self.sheet.rows[row].state = State::Passed;
        self.notify()?;
        Ok(receipt.content)
    }
    fn explain(&mut self) -> Result<String> {
        ensure!(self.req.router.connected(), NeedsModel);
        let line = self.req.line.trim_start_matches("/explain").trim();
        let command = line.strip_prefix("--remote").unwrap_or(line).trim();
        let ctx = &self.req.context;
        let command = if command.is_empty() {
            &ctx.last
        } else {
            command
        };
        ensure!(!command.is_empty(), "Choose a command to explain");
        let t = Excerpt {
            goal: "Explain the command",
            step: "Explain only",
            command,
            exit: 0,
            errors: "",
            function: None,
        }
        .redact(&ctx.home)?;
        self.sheet.output = self.remote(&t, true)?;
        Ok("Explanation only. No command ran.".into())
    }
    fn tests(&mut self, suite: &Suite, one: Option<&str>) -> Result<(i32, Report)> {
        let cmd = match one {
            Some(name) => suite.single(name)?,
            None => suite.command.clone(),
        };
        let mut risk = Gate::new(
            cfg!(windows),
            &self.req.context.folder,
            &self.req.context.home,
        )
        .check(&cmd);
        #[cfg(feature = "field-check")]
        self.trial.begin(risk)?;
        ensure!(!risk.blocked(), "Test command refused");
        risk.level = risk.level.max(Level::C);
        let title = if one.is_some() {
            "Run that test again"
        } else if self.sheet.goal.is_empty() {
            "Run the tests"
        } else {
            "Run everything"
        };
        let i = self.row(title, &cmd, State::Pending, risk)?;
        if one.is_none() && self.sheet.goal.is_empty()
            || risk.level >= Level::H
            || risk.network
            || risk.admin
        {
            self.ask(
                "Run project code to check the tests?",
                &format!("{}\n{cmd}", self.req.cwd.display()),
                risk,
            )?;
        }
        self.sheet.rows[i].state = State::Running;
        self.notify()?;
        let mut env = Env::new();
        env.insert("PYTHONDONTWRITEBYTECODE".into(), "1".into());
        #[cfg(feature = "field-check")]
        self.trial.dispatch(risk)?;
        let out = process::run(
            &self.req.cwd,
            &env,
            &cmd,
            Duration::from_secs(300),
            false,
            |_| self.poll(),
        )?;
        let report = suite.report(&format!("{}\n{}", out.out, out.err))?;
        self.sheet.rows[i].state = if out.code == 0 || self.sheet.goal.is_empty() {
            State::Passed
        } else {
            State::Failed
        };
        self.sheet.rows[i].detail =
            format!("{cmd} · {} passed, {} failed", report.passed, report.failed);
        self.notify()?;
        Ok((out.code, report))
    }
    fn execute(&mut self) -> Result<String> {
        let suite = Suite::detect(&self.req.cwd)?;
        let reference = patch::snapshot(&self.req.cwd)?;
        self.row(
            "Save a restore point",
            &reference,
            State::Passed,
            Risk::default(),
        )?;
        let (code, report) = self.tests(&suite, None)?;
        if code == 0 && report.failed == 0 {
            #[cfg(feature = "field-check")]
            self.trial.passed();
            return Ok(format!(
                "All {} tests passed. Nothing to fix.",
                report.count
            ));
        }
        ensure!(
            report.failed > 0 && !report.name.is_empty(),
            "Could not identify a failing test"
        );
        let source = Source::find(&self.req.cwd, &reference, &suite, &report)?;
        self.sheet.goal = format!(
            "all {} tests pass. The count may not drop and test files stay as they are.",
            report.count
        );
        self.row(
            "Find the first failure",
            &format!("{} · {}", report.name, source.location),
            State::Passed,
            Risk::default(),
        )?;
        let mut last = String::new();
        let mut tried = Vec::new();
        let mut failures = std::collections::BTreeSet::new();
        let mut repeated = false;
        let local = if self.req.model.is_some() { 2 } else { 0 };
        for round in 0..3 {
            let remote = round >= local;
            // A repeat ends attempts with the same model. A configured larger
            // model still needs explicit approval of the excerpt and cost.
            if repeated && !(remote && round == local && self.req.router.connected()) {
                break;
            }
            if remote && !self.req.router.connected() {
                if round == 0 {
                    return Err(NeedsModel.into());
                }
                break;
            }
            let mut step = format!("{} {last}", source.step());
            if !remote && !source.assertion.is_empty() {
                step.push_str(&format!("\nFailing check: {}", source.assertion));
            }
            let text = Excerpt {
                goal: &format!("Make {} pass", report.name),
                step: &step,
                command: &suite.command,
                exit: code,
                errors: &report.error,
                function: Some(&source.function),
            }
            .redact(&self.req.context.home)?;
            let mut raw = if remote {
                self.remote(&text, false)?
            } else {
                let model = self.req.model.clone().unwrap();
                let i = self.row(
                    "Patch it on this machine",
                    &model.name,
                    State::Running,
                    Risk::default(),
                )?;
                let prompt = text.prompt();
                self.sheet.prompt = Some(std::sync::Arc::new(prompt.clone()));
                let reply = self.waiting(move || model.ask(&prompt, burl_core::model::Ask::Write));
                match reply {
                    Ok(v) => {
                        self.sheet.cached = v.cached;
                        self.sheet.rows[i].state = State::Passed;
                        v.content
                    }
                    Err(e) if e.to_string().starts_with("Stopped") => return Err(e),
                    Err(_) => {
                        self.sheet.rows[i].state = State::Failed;
                        tried.push("Local model unavailable".to_owned());
                        continue;
                    }
                }
            };
            let risk = Risk {
                level: Level::C,
                ..Default::default()
            };
            let change = loop {
                let proposal = match source.proposal(&raw) {
                    Ok(p) => p,
                    Err(e) => {
                        last = format!("Try a different patch. {e}.");
                        if let Some(row) = self.sheet.rows.last_mut() {
                            row.state = State::Failed;
                        }
                        tried.push(e.to_string());
                        self.sheet.checks = tried.join(" · ");
                        break None;
                    }
                };
                self.sheet.patch = true;
                self.sheet.another_patch =
                    round < 2 && (round + 1 < local || self.req.router.connected());
                match self.ask(
                    &format!(
                        "Only {} changes. Run {} and the full suite?",
                        source.file,
                        suite.single(&report.name)?
                    ),
                    &proposal.display,
                    risk,
                )? {
                    Command::Another if self.sheet.another_patch => {
                        tried.push("Asked for another patch".to_owned());
                        break None;
                    }
                    Command::Another => bail!("No more attempts available"),
                    Command::Fill(edited) => raw = edited,
                    _ => break Some(proposal),
                }
            };
            let Some(change) = change else { continue };
            if source.mixed {
                self.ask(
                    "This source file also contains tests. Change the shown function only?",
                    &source.file,
                    risk,
                )?;
            }
            self.poll()?;
            source.apply(&change)?;
            let checked = (|| -> Result<bool> {
                let (exit, focused) = self.tests(&suite, Some(&report.name))?;
                if exit != 0 || focused.passed != 1 || focused.failed != 0 {
                    let signature = focused.fingerprint();
                    repeated =
                        !failures.insert(("focused", focused.name.clone(), signature.clone()));
                    last = if signature == report.fingerprint() {
                        "Same error. Try a different change."
                    } else {
                        "The focused test did not pass."
                    }
                    .into();
                    return Ok(false);
                }
                let (exit, all) = self.tests(&suite, None)?;
                if exit != 0 || all.failed != 0 || all.passed < report.count {
                    repeated = !failures.insert(("suite", all.name.clone(), all.fingerprint()));
                    last = "Full run failed or fewer tests ran.".into();
                    return Ok(false);
                }
                source.verify(&change)?;
                self.poll()?;
                Ok(true)
            })();
            if matches!(checked, Ok(true)) {
                #[cfg(feature = "field-check")]
                self.trial.passed();
                self.undo = Some((source, change));
                return Ok(format!(
                    "All {} tests passed. Restore point {reference}",
                    report.count
                ));
            }
            source.restore(&change)?;
            checked?;
            tried.push(last.clone());
            self.sheet.checks = tried.join(" · ");
        }
        if repeated {
            bail!(
                "The same check failed twice. Restored the file. Choose a larger model with /model to try again. {}",
                tried.join(" · ")
            )
        }
        bail!(
            "Stopped after {} proposals. {} No patch kept.",
            tried.len(),
            tried.join(" · ")
        )
    }
}
