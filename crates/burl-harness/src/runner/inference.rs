use super::check::Plan;
use super::*;
use crate::{history::Cache, models::Reply};
use burl_core::{
    answers::{mask, read_answer},
    model::{self, Ask, MAX_STEPS, Prompt},
};
use std::sync::{Arc, mpsc};

const FAILED: &str = "Could not work this out. Try other words, or /skill.";
pub(super) struct Session<'a> {
    pub request: &'a Request,
    pub events: &'a Sender<Event>,
    pub commands: &'a Receiver<Command>,
    pub sheet: Sheet,
    pub plan: Plan,
    pub key: String,
    start: Instant,
}
impl<'a> Session<'a> {
    pub fn new(
        request: &'a Request,
        events: &'a Sender<Event>,
        commands: &'a Receiver<Command>,
    ) -> Self {
        let key = json!([
            request.line.trim().to_lowercase(),
            request.cwd,
            request.context.shell
        ])
        .to_string();
        Self {
            request,
            events,
            commands,
            sheet: Sheet {
                line: request.line.clone(),
                ..Default::default()
            },
            plan: Plan::default(),
            key,
            start: Instant::now(),
        }
    }
    fn send(&mut self) -> Result<()> {
        self.sheet.elapsed = self.start.elapsed();
        self.events
            .try_send(Event::Sheet(Box::new(self.sheet.clone())))?;
        Ok(())
    }
    fn ask(&mut self, line: &str, mode: Ask, correction: &str) -> Result<(V, Arc<Prompt>)> {
        let model = self.request.model.as_ref().ok_or(NeedsModel)?;
        let prompt = Arc::new(self.request.context.prompt(
            line,
            mode,
            &self.plan.lines,
            correction,
        )?);
        self.sheet.source = format!("Asking {}", model.name);
        self.sheet.prompt = Some(prompt.clone());
        self.send()?;
        let mut paused = false;
        for attempt in 0..2 {
            let (tx, rx) = mpsc::channel::<Result<Reply>>();
            let client = model.clone();
            let p = prompt.clone();
            thread::spawn(move || {
                if attempt != 0 {
                    thread::sleep(Duration::from_secs(1))
                }
                let _ = tx.send(client.ask(&p, mode));
            });
            let mut result = None;
            loop {
                ensure!(!self.commands.is_closed(), "Closed");
                while let Ok(cmd) = self.commands.try_recv() {
                    match cmd {
                        Command::Cancel | Command::No => bail!("Stopped"),
                        Command::Pause => paused = true,
                        Command::Resume => paused = false,
                        _ => {}
                    }
                }
                if self.sheet.paused != paused
                    || self.sheet.elapsed.as_secs() != self.start.elapsed().as_secs()
                {
                    self.sheet.paused = paused;
                    self.send()?;
                }
                if result.is_none() {
                    match rx.recv_timeout(Duration::from_millis(80)) {
                        Ok(v) => result = Some(v),
                        Err(mpsc::RecvTimeoutError::Timeout) => continue,
                        Err(_) => bail!("Model stopped"),
                    }
                } else if paused {
                    thread::sleep(Duration::from_millis(80));
                }
                if !paused {
                    break;
                }
            }
            match result.unwrap() {
                Ok(reply) => {
                    self.sheet.cached = reply.cached;
                    self.sheet.source = format!(
                        "{} by {} in {:.1} s",
                        match mode {
                            Ask::Pick => "Picked",
                            Ask::Write => "Written",
                            Ask::Explain => "Explained",
                        },
                        model.name,
                        self.start.elapsed().as_secs_f32()
                    );
                    let value = if mode == Ask::Explain {
                        reply.content.into()
                    } else {
                        read_answer(&reply.content)
                    };
                    return Ok((value, prompt));
                }
                Err(_) if attempt == 0 => continue,
                Err(e) => bail!("The local server did not answer twice. {e}"),
            }
        }
        unreachable!()
    }
    pub fn explain(&mut self, line: &str) -> Result<()> {
        ensure!(!line.is_empty(), "Use /explain followed by a command");
        let (answer, _) = self.ask(line, Ask::Explain, "")?;
        let text = answer.as_str().context(FAILED)?.trim();
        ensure!(!text.is_empty(), "{FAILED}");
        self.sheet.output = text.into();
        self.sheet.message = "Explanation only. No command ran.".into();
        self.sheet.completed = Some(true);
        self.send()
    }
    fn add(&mut self, p: &Prompt, raw: &str) -> Result<()> {
        let mut next = self.plan.clone();
        next.add(self.request, &self.request.programs, p, raw)?;
        self.plan = next;
        Ok(())
    }
    fn written(&mut self) -> Result<(V, V)> {
        self.sheet.written = true;
        self.sheet.edit = Some(self.plan.proposals.join("\n"));
        self.sheet.checks = self.plan.notes.join("  ·  ");
        Ok((self.plan.recipe(), json!({})))
    }
    fn edit(&mut self, line: &str, why: &str) -> Result<(V, V)> {
        self.sheet.edit = Some(
            self.plan
                .proposals
                .iter()
                .map(String::as_str)
                .chain([line])
                .collect::<Vec<_>>()
                .join("\n"),
        );
        self.sheet.message = why.into();
        self.sheet.output = line.into();
        self.sheet.completed = Some(false);
        self.send()?;
        bail!(Handled)
    }
    pub fn resolve(&mut self) -> Result<(V, V)> {
        let req = self.request;
        if req.error.is_none()
            && req.edited.is_none()
            && let Some(skill) = req.directory.as_ref().and_then(|d| {
                d.personal.iter().find(|skill| {
                    req.line
                        .strip_prefix("/skill ")
                        .is_some_and(|name| name.trim() == skill.id)
                        || skill
                            .recipe
                            .as_ref()
                            .and_then(|r| r["phrases"].as_array())
                            .is_some_and(|a| {
                                a.iter().any(|s| {
                                    s.as_str()
                                        .is_some_and(|p| p.eq_ignore_ascii_case(req.line.trim()))
                                })
                            })
                })
            })
        {
            let recipe = skill.recipe.clone().context(
                "This skill has instructions only. Review SKILL.md before running any commands.",
            )?;
            self.sheet.personal = true;
            self.sheet.source = format!(
                "{} skill · review every step",
                if skill.project { "Project" } else { "Personal" }
            );
            return Ok((recipe, json!({})));
        }
        if req.error.is_some() || req.line.starts_with("/skill ") && req.edited.is_none() {
            return super::resolve(req);
        }
        if let Some(lines) = &req.edited {
            ensure!(
                (1..=MAX_STEPS).contains(&lines.len()),
                "Use one to three commands"
            );
            let p = req.context.prompt(&req.line, Ask::Write, &[], "")?;
            for line in lines {
                if let Err(e) = self.add(&p, line) {
                    return self.edit(line, &e.to_string());
                }
            }
            self.sheet.source = "Edited and checked".into();
            return self.written();
        }
        if req.line.starts_with('/') {
            bail!(NeedsModel)
        }
        if let Some(hit) = check::recall(req, &self.key) {
            let p = req.context.prompt(&req.line, Ask::Pick, &[], "")?;
            let source = "Recalled and checked · no model used";
            match hit {
                check::Hit::Written(lines)
                    if lines.iter().all(|line| self.add(&p, line).is_ok()) =>
                {
                    self.sheet.source = source.into();
                    return self.written();
                }
                check::Hit::Picked(answer) => {
                    if let Ok(Some(choice)) = model::pick(&p, &answer)
                        && choice.dropped == 0
                        && choice.from_output.is_empty()
                        && let Some(skill) = catalog::skill(&choice.id)
                    {
                        self.sheet.source = source.into();
                        self.plan.pick = Some(answer);
                        return Ok((skill.clone(), choice.slots));
                    }
                }
                _ => {}
            }
            self.plan = Plan::default();
            req.store
                .as_ref()
                .unwrap()
                .cache(Cache::Recall, self.key.clone(), None);
        }
        match super::resolve(req) {
            Err(e) if e.is::<NeedsModel>() => {}
            v => return v,
        }
        let mut choice = None;
        for attempt in 0..2 {
            let (answer, p) = self.ask(
                &req.line,
                Ask::Pick,
                if attempt == 0 {
                    ""
                } else {
                    "Answer with the JSON object only."
                },
            )?;
            if let Ok(v) = model::pick(&p, &answer) {
                choice = Some(v);
                break;
            }
        }
        if let Some(choice) = choice.context(FAILED)? {
            let skill = catalog::skill(&choice.id).context(FAILED)?;
            if !choice.from_output.is_empty() {
                self.sheet.question = Some(Question {
                    input: false,
                    text: "Use these values from program output?".into(),
                    target: choice.from_output.join(", "),
                    risk: Risk::default(),
                    preview: false,
                    choices: vec![],
                });
                self.send()?;
                ensure!(
                    matches!(self.commands.recv_blocking()?, Command::Approve),
                    "Stopped"
                );
                self.sheet.question = None;
            } else if choice.dropped == 0
                && choice.slots.as_object().is_some_and(|slots| {
                    slots.values().all(|v| model::present(&text(v), &req.line))
                })
            {
                self.plan.pick = Some(json!({"skill":choice.id,"slots":choice.slots}));
            }
            return Ok((skill.clone(), choice.slots));
        }
        let mut correction = String::new();
        loop {
            let (answer, p) = self.ask(&req.line, Ask::Write, &correction)?;
            if answer["done"] == true && !self.plan.lines.is_empty() {
                return self.written();
            }
            if self.plan.lines.len() >= MAX_STEPS {
                bail!("This needs more than three steps. Try a skill or a larger model.")
            }
            let Some(line) = answer["command"].as_str() else {
                ensure!(correction.is_empty(), "{FAILED}");
                correction =
                    "Answer with just one fenced command, or DONE after the last command.".into();
                continue;
            };
            if let Err(error) = self.add(&p, line) {
                if !correction.is_empty() {
                    return self.edit(line, &error.to_string());
                }
                correction = error.to_string();
                continue;
            }
            correction.clear();
        }
    }
    pub fn cache(&self) -> Option<Recall> {
        let req = self.request;
        if self.plan.steps.iter().any(|step| step["habit"].is_string())
            || self.plan.steps.is_empty() && self.plan.pick.is_none()
            || self.plan.steps.iter().any(|s| s["ask"].is_string())
            || !mask(&req.line, "").1.is_empty()
            || !mask(&self.plan.lines.join("\n"), "").1.is_empty()
        {
            return None;
        }
        Some(Recall {
            store: req.store.clone()?,
            key: self.key.clone(),
            plan: self.plan.clone(),
            path: req.path.clone(),
        })
    }
}
pub(super) struct Recall {
    store: crate::history::Store,
    key: String,
    plan: Plan,
    path: Option<String>,
}
impl Recall {
    pub(super) fn record(&self, ok: bool, sheet: &Sheet) {
        if ok {
            let mut plan = self.plan.clone();
            if plan.pick.is_some() {
                let gate = Gate::new(cfg!(windows), "", "");
                for row in sheet
                    .rows
                    .iter()
                    .filter(|r| r.state == State::Passed && !r.detail.is_empty())
                {
                    let Some(programs) = gate.programs(&row.detail) else {
                        return;
                    };
                    for program in programs {
                        let Some(version) = check::version(&program, self.path.as_deref()) else {
                            return;
                        };
                        plan.tools.insert(program, version);
                    }
                }
            }
            check::remember(&self.store, self.key.clone(), &plan)
        } else {
            self.store.cache(Cache::Recall, self.key.clone(), None)
        }
    }
}
#[derive(Debug)]
pub(super) struct Handled;
impl std::fmt::Display for Handled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(FAILED)
    }
}
impl std::error::Error for Handled {}
