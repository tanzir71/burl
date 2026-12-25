//! A worker owns all process, file and network I/O for a request. The UI can
//! answer only the current question. A decline never authorizes another step.
#[cfg(feature = "field-check")]
use crate::field_check::{self, Event as Count, Trial};
use crate::process::{self, Env};
use anyhow::{Context, Result, bail, ensure};
use async_channel::{Receiver, Sender};
use burl_core::{
    catalog,
    risk::{Gate, Level, Risk},
    template::{Bindings, Mode, repeat_range, text, validate},
};
use serde_json::{Value as V, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

mod actions;
mod bisect;
mod check;
mod cleanup;
mod container;
mod deploy;
mod fix;
mod fork;
mod git;
mod inference;
mod merge;
mod migrate;
mod project;
mod release;
mod restore;
mod rotate;

/// A line typed directly belongs to the shell. Only a protected target
/// requires the extra typed acknowledgment. Harness steps never use it.
pub fn typed_warning(line: &str, cwd: &str) -> bool {
    let home = std::env::home_dir().unwrap_or_default();
    let mut gate = Gate::new(cfg!(windows), cwd, home.to_str().unwrap_or_default());
    gate.env = std::env::vars_os()
        .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
        .collect();
    gate.check(line).level == Level::X
}

#[derive(Clone, Debug)]
pub struct Request {
    pub library: Option<crate::learning::Library>,
    pub learning: bool,
    pub offered: Vec<String>,
    pub directory: Option<std::sync::Arc<crate::learning::Directory>>,
    pub router: crate::router::Router,
    pub thread_id: u64,
    pub last_block: Option<std::sync::Arc<burl_term::Block>>,
    pub model: Option<crate::models::Model>,
    pub store: Option<crate::history::Store>,
    pub programs: std::sync::Arc<burl_core::Programs>,
    pub context: burl_core::model::Context,
    pub edited: Option<Vec<String>>,
    pub line: String,
    pub cwd: PathBuf,
    pub backup_root: Option<PathBuf>,
    pub path: Option<String>,
    pub error: Option<(String, i32, String)>,
}
impl Request {
    /// Take the potentially large transcript off the input path.
    pub fn populate_context(&mut self) {
        if let Some(b) = self.last_block.take() {
            self.context.last = b.command.clone();
            self.context.output = b.output.text();
            self.context.exit = b.exit;
        }
        self.context.home = std::env::home_dir()
            .unwrap_or_default()
            .display()
            .to_string();
        self.context.folder = self.cwd.display().to_string();
        self.context.pwsh = cfg!(windows);
        if !self.programs.shell.is_empty() {
            self.context.shell.clone_from(&self.programs.shell);
        }
        self.context.programs = self
            .programs
            .completions("")
            .into_iter()
            .filter(|s| burl_core::written::listed("help", s))
            .take(25)
            .collect();
    }
    pub fn new(line: impl Into<String>, cwd: impl Into<PathBuf>) -> Self {
        Self {
            router: Default::default(),
            thread_id: 0,
            library: None,
            learning: false,
            offered: vec![],
            directory: None,
            last_block: None,
            model: None,
            store: None,
            programs: std::sync::Arc::new(burl_core::Programs::new()),
            context: Default::default(),
            edited: None,
            line: line.into(),
            cwd: cwd.into(),
            backup_root: None,
            path: None,
            error: None,
        }
    }
}
#[derive(Debug)]
pub enum Command {
    Another,
    Run,
    Fill(String),
    Review(Vec<usize>),
    Single,
    Approve,
    ConfirmHard,
    No,
    Cancel,
    Pause,
    Resume,
    Pick(Vec<usize>),
    Undo,
}
#[derive(Clone, Debug)]
pub struct Choice {
    pub group: String,
    pub label: String,
    pub detail: String,
    pub after: String,
    pub extra_confirmation: bool,
    pub checked: bool,
    pub bytes: u64,
}
#[derive(Clone, Debug)]
pub struct Question {
    pub input: bool,
    pub text: String,
    pub risk: Risk,
    pub target: String,
    pub choices: Vec<Choice>,
    pub preview: bool,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum State {
    Pending,
    Running,
    Skipped,
    Passed,
    Failed,
}
#[derive(Debug, Clone)]
pub struct Row {
    pub title: String,
    pub detail: String,
    pub risk: Risk,
    pub state: State,
    pub hidden: bool,
    pub asks: bool,
}
#[derive(Debug, Clone, Default)]
pub struct Sheet {
    pub learned: Option<burl_core::taste::Habit>,
    pub personal: bool,
    pub patch: bool,
    pub another_patch: bool,
    pub source: String,
    pub prompt: Option<std::sync::Arc<burl_core::model::Prompt>>,
    pub cached: Option<u64>,
    pub checks: String,
    pub edit: Option<String>,
    pub written: bool,
    pub needs_model: bool,
    pub line: String,
    pub title: String,
    pub rows: Vec<Row>,
    pub question: Option<Question>,
    pub paused: bool,
    pub message: String,
    pub completed: Option<bool>,
    pub undo: bool,
    pub elapsed: Duration,
    pub output: String,
    pub goal: String,
    pub free: Option<u64>,
}
#[derive(Debug)]
pub enum Event {
    Sheet(Box<Sheet>),
    NewTab {
        command: String,
        cwd: PathBuf,
        path: Option<String>,
    },
    Runtime(String),
}
#[derive(Debug)]
struct NeedsModel;
impl std::fmt::Display for NeedsModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("This needs a model. Choose a local server or download a model.")
    }
}
impl std::error::Error for NeedsModel {}

pub fn start(request: Request) -> (Sender<Command>, Receiver<Event>) {
    let (send, commands) = async_channel::unbounded();
    let (events, recv) = async_channel::unbounded();
    thread::spawn(move || {
        let line = request.line.clone();
        if let Err(e) = run(request, commands, events.clone()) {
            if e.is::<inference::Handled>() {
                return;
            }
            let _ = events.try_send(Event::Sheet(Box::new(Sheet {
                line,
                completed: Some(false),
                needs_model: e.is::<NeedsModel>(),
                message: e.to_string(),
                ..Sheet::default()
            })));
        }
    });
    (send, recv)
}
fn resolve(req: &Request) -> Result<(V, V)> {
    let mut from_error = None;
    if let Some((output, code, failed)) = &req.error {
        let (rule, mut slots) =
            catalog::route_error(output, *code, std::env::consts::OS).context("Unknown error")?;
        if let Some(id) = rule["skill"].as_str().or_else(|| rule["command"].as_str()) {
            let skill = catalog::skill(id).context("Missing skill")?;
            if skill["slots"]["start_cmd"]["from"]
                .as_array()
                .is_some_and(|a| a.iter().any(|v| v == "failed_command"))
            {
                slots["start_cmd"] = failed.clone().into();
            }
            from_error = Some((skill.clone(), slots));
        } else {
            let mut step = rule.clone();
            step["title"] = rule["offer"].clone();
            return Ok((step, slots));
        }
    }
    if let Some(data) = from_error {
        return Ok(data);
    }
    if let Some(id) = req.line.strip_prefix("/skill ") {
        let skill = catalog::skill(id.trim()).context("No such skill")?;
        return Ok((skill.clone(), json!({})));
    }
    let found = catalog::match_request(&req.line).ok_or(NeedsModel)?;
    let skill = catalog::skill(string(&found, "skill")).context("Missing skill")?;
    Ok((skill.clone(), found["slots"].clone()))
}
fn string<'a>(v: &'a V, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}
fn seconds(v: &V, key: &str, n: u64) -> Duration {
    Duration::from_secs(v[key].as_u64().unwrap_or(n))
}
fn steps(recipe: &V) -> &[V] {
    recipe["steps"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(std::slice::from_ref(recipe))
}
fn prepare(req: Request, commands: Receiver<Command>, events: Sender<Event>) -> Result<Worker> {
    let mut session = inference::Session::new(&req, &events, &commands);
    let (recipe, mut slots) = session.resolve()?;
    let recall = session.cache();
    let mut sheet = session.sheet;
    let picked = !sheet.source.is_empty();
    if req.error.is_none() || recipe["steps"].is_array() {
        validate(&recipe)?;
    }
    let cwd = req
        .cwd
        .canonicalize()
        .context("The thread folder is missing")?;
    let cwd = if cfg!(windows) {
        PathBuf::from(cwd.to_string_lossy().trim_start_matches(r"\\?\"))
    } else {
        cwd
    };
    let home = std::env::home_dir().context("No home directory")?;
    let temp = tempfile::Builder::new().prefix("burl-").tempdir()?;
    // The first Pages worktree uses the folder name as its unborn branch.
    let name = temp
        .path()
        .file_name()
        .context("Missing temporary folder name")?;
    slots["temp"] = json!(temp.path().join(name));
    slots["projects"] = json!(cwd.parent().unwrap_or(&cwd));
    slots["downloads"] = json!(home.join("Downloads"));
    slots["trash_name"] = json!(if cfg!(windows) {
        "Recycle Bin"
    } else {
        "Trash"
    });
    for (key, s) in recipe["slots"].as_object().into_iter().flatten() {
        if slots[key].is_null() && !s["default"].is_null() {
            slots[key] = s["default"].clone();
        }
        if slots[key].is_null()
            && s["optional"] != true
            && s["type"] != "command"
            && (s["ask"].is_string()
                || ((picked || req.line.starts_with("/skill "))
                    && (recipe["group"] != "chain"
                        || s["from"].as_array().is_some_and(|a| {
                            a.iter().any(|v| v == "ask") && !a.iter().any(|v| v == "project")
                        }))))
        {
            let prompt = s["ask"].as_str().map(str::to_owned).unwrap_or_else(|| {
                let choices = s["choices"].as_array().map(|a| {
                    a.iter()
                        .filter_map(V::as_str)
                        .collect::<Vec<_>>()
                        .join(" or ")
                });
                format!(
                    "Enter {}{}",
                    key.replace('_', " "),
                    choices.map(|list| format!(" ({list})")).unwrap_or_default()
                )
            });
            let question = Question {
                input: true,
                text: prompt,
                preview: false,
                choices: vec![],
                target: String::new(),
                risk: Risk::default(),
            };
            events.try_send(Event::Sheet(Box::new(Sheet {
                title: text(&recipe["title"]),
                line: req.line.clone(),
                question: Some(question),
                ..sheet.clone()
            })))?;
            loop {
                match commands.recv_blocking()? {
                    Command::Fill(value) if !value.trim().is_empty() => {
                        slots[key] = catalog::input_value(s, &value)
                            .with_context(|| format!("Invalid value for {key}"))?;
                        break;
                    }
                    Command::No | Command::Cancel => bail!("Stopped"),
                    _ => {}
                }
            }
        }
        if s["type"] == "port" && !slots[key].is_null() {
            ensure!(
                text(&slots[key]).parse::<u16>().is_ok_and(|n| n != 0),
                "Invalid port"
            );
        }
        if matches!(
            string(s, "type"),
            "branch" | "new_branch" | "ref" | "path" | "url"
        ) && !slots[key].is_null()
        {
            let input = text(&slots[key]);
            ensure!(
                !input.starts_with('-') && !input.trim().is_empty(),
                "Expected a name, not an option"
            );
        }
    }
    let mut backups = restore::Backups::default();
    backups.root = req.backup_root;
    let mut env = Env::new();
    if let Some(path) = req.path {
        env.insert("PATH".into(), path.into());
    }
    sheet.title = text(&recipe["title"]);
    Ok(Worker {
        #[cfg(feature = "field-check")]
        trial: Trial::default(),
        directory: req.directory,
        model: req.model,
        merge: None,
        rotation: None,
        offered: req.offered,
        observer: req.library.filter(|_| req.learning),
        substituted: None,
        recall,
        _temp: temp,
        backups,
        guard_after: None,
        undo_disabled: false,
        undo_after_error: None,
        cwd,
        home,
        env,
        commands,
        events,
        recipe: recipe.clone(),
        b: Bindings::new(slots),
        sheet,
        start: Instant::now(),
        single: false,
        review: vec![],
        cancelled: false,
        cleaning: false,
        undoing: false,
        outputs: vec![],
        processes: BTreeMap::new(),
        candidates: vec![],
        created: vec![],
    })
}
fn run(mut req: Request, commands: Receiver<Command>, events: Sender<Event>) -> Result<()> {
    if req.error.is_none() && req.edited.is_none() && catalog::repair_request(&req.line) {
        // Keep the same composer and sidebar approval rules as explicit /fix.
        req.line = "/fix".into();
    }
    if req.line == "/fix"
        || req.router.connected()
        || req.model.is_some()
        || req.edited.is_some()
        || req.store.is_some()
    {
        req.populate_context();
    }
    if req.line == "/fix" && req.error.is_none() {
        return fix::run(&req, &commands, &events, false);
    }
    if req.line == "/explain" || req.line.starts_with("/explain ") {
        let line = req.line.trim_start_matches("/explain").trim();
        if line == "--remote"
            || line.starts_with("--remote ")
            || req.model.is_none() && req.router.connected()
        {
            return fix::run(&req, &commands, &events, true);
        }
        return inference::Session::new(&req, &events, &commands).explain(if line.is_empty() {
            &req.context.last
        } else {
            line
        });
    }
    if let Some(lib) = &req.library {
        match lib.inspect(&req.cwd) {
            Ok(directory) => req.directory = Some(std::sync::Arc::new(directory)),
            Err(e) if req.line.starts_with("/skill ") => return Err(e),
            Err(_) => {}
        }
    }
    let mut worker = prepare(req, commands, events)?;
    let result = worker.execute().and_then(|message| {
        worker.backups.finish()?;
        Ok(message)
    });
    if let Some(recall) = &worker.recall {
        recall.record(result.is_ok(), &worker.sheet)
    }
    worker.finish(result)?;
    if worker.sheet.undo {
        while let Ok(c) = worker.commands.recv_blocking() {
            if matches!(c, Command::Undo) {
                worker.sheet.undo = false;
                worker.sheet.completed = None;
                worker.sheet.message.clear();
                worker.undoing = true;
                if let Some(recall) = &worker.recall {
                    recall.record(false, &worker.sheet)
                }
                worker.start = Instant::now();
                let result = worker.undo();
                worker.finish(result)?;
                break;
            }
            if matches!(c, Command::Cancel) {
                break;
            }
        }
    }
    Ok(())
}

struct Worker {
    #[cfg(feature = "field-check")]
    trial: Trial,
    directory: Option<std::sync::Arc<crate::learning::Directory>>,
    model: Option<crate::models::Model>,
    merge: Option<merge::Review>,
    rotation: Option<Box<rotate::Rotation>>,
    offered: Vec<String>,
    observer: Option<crate::learning::Library>,
    substituted: Option<(String, String)>,
    recall: Option<inference::Recall>,
    _temp: tempfile::TempDir,
    backups: restore::Backups,
    guard_after: Option<String>,
    undo_disabled: bool,
    undo_after_error: Option<&'static str>,
    cwd: PathBuf,
    home: PathBuf,
    env: Env,
    commands: Receiver<Command>,
    events: Sender<Event>,
    recipe: V,
    b: Bindings,
    sheet: Sheet,
    start: Instant,
    single: bool,
    review: Vec<usize>,
    cancelled: bool,
    cleaning: bool,
    undoing: bool,
    outputs: Vec<PathBuf>,
    processes: BTreeMap<String, V>,
    candidates: Vec<cleanup::Candidate>,
    created: Vec<PathBuf>,
}
impl Worker {
    fn mode(&self) -> Mode {
        if cfg!(windows) {
            Mode::PowerShell
        } else {
            Mode::Bash
        }
    }
    fn notify(&mut self) {
        self.sheet.elapsed = self.start.elapsed();
        let _ = self
            .events
            .try_send(Event::Sheet(Box::new(self.sheet.clone())));
    }
    fn finish(&mut self, result: Result<String>) -> Result<()> {
        #[cfg(feature = "field-check")]
        self.trial.finish(result.is_ok())?;
        self.sheet.question = None;
        self.sheet.paused = false;
        self.sheet.completed = Some(result.is_ok());
        self.sheet.undo = !self.undo_disabled
            && !self.undoing
            && (result.is_ok() || self.undo_after_error.is_some())
            && self.undo_spec().is_some_and(|u| u["do"] != "none");
        self.sheet.message = result.unwrap_or_else(|e| e.to_string());
        if self.sheet.completed == Some(false)
            && self.sheet.undo
            && let Some(message) = self.undo_after_error
        {
            self.sheet.message.push_str(message);
        }
        self.notify();
        Ok(())
    }
    fn poll(&mut self) -> Result<()> {
        if self.cleaning {
            return Ok(());
        }
        while let Ok(c) = self.commands.try_recv() {
            match c {
                Command::Cancel | Command::No => {
                    self.cancelled = true;
                    bail!("Stopped")
                }
                Command::Pause => {
                    self.sheet.paused = true;
                    self.notify();
                }
                Command::Resume => {
                    self.sheet.paused = false;
                    self.notify();
                }
                _ => {}
            }
        }
        ensure!(!self.commands.is_closed(), "Closed");
        Ok(())
    }
    fn ready(&mut self) -> Result<()> {
        self.poll()?;
        while self.sheet.paused && !self.cleaning {
            match self.commands.recv_blocking()? {
                Command::Resume => {
                    self.sheet.paused = false;
                    self.notify();
                }
                Command::Cancel | Command::No => {
                    self.cancelled = true;
                    bail!("Stopped")
                }
                _ => {}
            }
        }
        Ok(())
    }
    fn ask_text(&mut self, text: String, target: String) -> Result<String> {
        Ok(self.ask_value(text, target)?.to_ascii_lowercase())
    }
    fn ask_value(&mut self, text: String, target: String) -> Result<String> {
        self.ready()?;
        self.sheet.question = Some(Question {
            input: true,
            text,
            target,
            risk: Risk::default(),
            choices: vec![],
            preview: false,
        });
        self.notify();
        let value = loop {
            match self.commands.recv_blocking()? {
                Command::Fill(value) => break value,
                Command::No | Command::Cancel => {
                    self.sheet.question = None;
                    bail!("Stopped")
                }
                _ => {}
            }
        };
        self.sheet.question = None;
        self.notify();
        Ok(value.trim().to_owned())
    }
    fn ask(&mut self, q: Question) -> Result<Option<Vec<usize>>> {
        ensure!(!q.risk.blocked(), "Refused");
        self.ready()?;
        self.sheet.question = Some(q.clone());
        self.notify();
        #[cfg(feature = "field-check")]
        if !q.preview {
            field_check::note(q.risk, Count::Asked)?;
        }
        let result = loop {
            let c = self.commands.recv_blocking()?;
            #[cfg(feature = "field-check")]
            if !q.preview && matches!(c, Command::No | Command::Cancel) {
                field_check::note(q.risk, Count::Declined)?;
            }
            match c {
                Command::No => break None,
                Command::Cancel => bail!("Stopped"),
                Command::Review(rows) if q.preview => {
                    for &i in &rows {
                        if let Some(row) = self.sheet.rows.get_mut(i) {
                            row.asks = true;
                        }
                    }
                    self.review = rows;
                    break Some(vec![]);
                }
                Command::Run | Command::Single if q.preview => {
                    self.single = matches!(c, Command::Single);
                    break Some(vec![]);
                }
                Command::Pick(items)
                    if !q.choices.is_empty() && items.iter().all(|i| *i < q.choices.len()) =>
                {
                    break Some(items);
                }
                Command::ConfirmHard if !q.preview && q.risk.level == Level::H => {
                    #[cfg(feature = "field-check")]
                    self.trial.confirm(q.risk)?;
                    break Some(vec![]);
                }
                Command::Approve
                    if !q.preview && q.choices.is_empty() && q.risk.level < Level::H =>
                {
                    break Some(vec![]);
                }
                _ => {}
            }
        };
        self.sheet.question = None;
        self.notify();
        Ok(result)
    }
    fn execute(&mut self) -> Result<String> {
        let mut from_memory = false;
        if !self.sheet.personal {
            self.prepare_project()?;
            if let Some((start, port)) = self.directory.as_ref().and_then(|d| d.server()) {
                let allowed = |key: &str| {
                    self.recipe["slots"][key]["from"]
                        .as_array()
                        .is_some_and(|a| a.iter().any(|v| v == "project"))
                };
                let consistent = self.b.vars["port"].is_null() || self.b.vars["port"] == port;
                let mut used = false;
                if allowed("start_cmd") && self.b.vars["start_cmd"].is_null() && consistent {
                    self.b.vars["start_cmd"] = start.clone().into();
                    from_memory = true;
                    used = true;
                }
                if allowed("port")
                    && self.b.vars["port"].is_null()
                    && self.b.vars["start_cmd"] == start
                {
                    self.b.vars["port"] = port.into();
                    used = true;
                }
                if used {
                    self.sheet
                        .checks
                        .push_str(&format!("  ·  Project memory · {start} on port {port}"))
                }
            }
        }
        let mut recipe = self.recipe.clone();
        if from_memory && let Some(steps) = recipe["steps"].as_array_mut() {
            for s in steps
                .iter_mut()
                .filter(|s| s["command"] == "{start_cmd}" && s["ask"].is_null())
            {
                s["ask"] = "Run this command from project memory?".into();
            }
        }
        if let Some(then) = recipe["then"].as_str() {
            let next = json!({"title":self.b.raw(then)?,"both":then,"risk":"R"});
            recipe["steps"] = json!([self.recipe, next]);
        }
        // A virtual environment and its pip invocation need separate processes.
        if let Some(line) = self.b.vars["after_install"].as_str() {
            let mut plan = steps(&recipe).to_vec();
            if let Some(i) = plan.iter().position(|s| s["command"] == "{install_cmd}") {
                let mut next = plan[i].clone();
                next["command"] = line.into();
                next["title"] = "Install requirements in the new environment".into();
                plan.insert(i + 1, next);
                recipe["steps"] = plan.into();
            }
        }
        let plan = steps(&recipe);
        for step in plan {
            // Conditions depending on previous output are still pending.
            let condition = string(step, "if");
            let fixed = condition.split(" and ").all(|part| {
                let name = part.split([' ', '.']).next().unwrap_or("");
                self.b.vars.get(name).is_some() || recipe["slots"].get(name).is_some()
            });
            let skip = fixed && !self.b.condition(condition)?;
            // A binding can use an earlier step's output (for example the
            // exact commit to publish). Resolve it again, strictly, in each().
            if !step["each"].is_null() || self.b.prepare(step, None).is_err() {
                self.b.prepare(&json!({}), None)?;
            }
            let line = if self.sheet.personal {
                self.command(step)?.context("Missing skill command")?
            } else {
                self.command(step).ok().flatten().unwrap_or_default()
            };
            let mut risk = Risk::declared(step);
            if !line.is_empty() {
                risk.raise(self.risk(&line));
            }
            let read_project = step["do"] == "project_info";
            let detail = match string(step, "do") {
                "project_info" => text(&self.b.vars["project"]["files"]),
                "copy_new" => text(&self.b.vars["project"]["env_missing"]),
                "use_runtime" if !skip => format!(
                    "{} → {}",
                    text(&self.b.vars["project"]["have"]),
                    text(&self.b.vars["wanted"])
                ),
                _ => line,
            };
            let title = self
                .b
                .raw(string(step, "title"))
                .unwrap_or_else(|_| "No runtime change needed".into());
            self.sheet.rows.push(Row {
                title,
                detail,
                risk,
                state: if skip {
                    State::Skipped
                } else if read_project {
                    State::Passed
                } else {
                    State::Pending
                },
                hidden: step["hidden"] == true,
                asks: self.sheet.personal
                    || step["id"] == "setup"
                        && matches!(string(step, "do"), "deploy" | "rotate" | "migrate")
                    || step["id"] == "review" && step["do"] == "merge"
                    || step["id"] == "compare" && step["do"] == "fork"
                    || step["id"] == "version" && step["do"] == "release"
                    || step["do"] == "container" && matches!(string(step, "id"), "list" | "edit")
                    || step["do"] == "pick"
                    || !step["ask"].is_null()
                    || risk.level >= Level::H
                    || risk.network
                    || risk.admin,
            });
        }
        self.b.prepare(&json!({}), None)?;
        self.sheet.goal = self
            .goal()
            .unwrap_or_else(|| "Every command exits successfully".into());
        let preview = Question {
            input: false,
            text: "Run, stop where marked".into(),
            risk: Risk::default(),
            target: String::new(),
            choices: vec![],
            preview: true,
        };
        ensure!(self.ask(preview)?.is_some(), "Stopped");
        self.start = Instant::now();
        let before = self.guard()?;
        let mut result = Ok(());
        for (i, s) in plan.iter().enumerate() {
            if s["always"] == true {
                continue;
            }
            result = self.step(i, s);
            if result.is_err() {
                break;
            }
        }
        self.cleaning = true;
        for (i, s) in plan.iter().enumerate() {
            if s["always"] == true
                && let Err(e) = self.step(i, s)
                && result.is_ok()
            {
                result = Err(e);
            }
        }
        self.cleaning = false;
        result?;
        self.ready()?;
        self.guard_after = self.guard()?;
        if before.is_some() && before == self.guard_after {
            self.undo_disabled = true;
        }
        if !self.recipe["steps"].is_array() {
            ensure!(
                actions::checked_steps(self.sheet.rows.iter().map(|r| r.state)),
                "No successful command check"
            );
            #[cfg(feature = "field-check")]
            self.trial.passed();
            return Ok("Command finished".into());
        }
        for check in recipe["done"].as_array().into_iter().flatten() {
            if self.b.condition(string(check, "if"))? {
                self.verify(check)?;
                #[cfg(feature = "field-check")]
                self.trial.passed();
                return self.b.raw(string(check, "text"));
            }
        }
        bail!("No completion check applied")
    }
    fn goal(&self) -> Option<String> {
        let checks = self.recipe["done"].as_array()?;
        let check = checks
            .iter()
            .find(|c| self.b.condition(string(c, "if")).unwrap_or(false))?;
        self.b.raw(string(check, "text")).ok()
    }
    fn undo_spec(&self) -> Option<V> {
        let spec = &self.recipe["undo"];
        if spec.is_null() {
            return self.backups.undo();
        }
        if let Some(line) = spec.as_str() {
            return Some(json!({"both":line,"text":"Put it back","risk":"C"}));
        }
        spec.as_array()?
            .iter()
            .find(|s| self.b.condition(string(s, "if")).unwrap_or(false))
            .cloned()
    }
    fn undo(&mut self) -> Result<String> {
        let mut spec = self.undo_spec().context("No way back was saved")?;
        let next = spec["then"].take();
        self.undo_step(spec)?;
        if next.is_object() && self.b.condition(string(&next, "if"))? {
            self.undo_step(next)?;
        }
        #[cfg(feature = "field-check")]
        self.trial.passed();
        Ok("Put back".into())
    }
    fn undo_step(&mut self, mut s: V) -> Result<()> {
        if s["risk"].is_null() {
            s["risk"] = json!("C");
        }
        s["title"] = s["text"].clone();
        if s["ask"].is_null() {
            s["ask"] = s["text"].clone();
        }
        let i = self.sheet.rows.len();
        self.sheet.rows.push(Row {
            title: self.b.raw(string(&s, "title"))?,
            detail: String::new(),
            state: State::Pending,
            risk: Risk::declared(&s),
            hidden: false,
            asks: true,
        });
        self.step(i, &s)?;
        ensure!(
            self.sheet.rows[i].state == State::Passed,
            "Undo was skipped"
        );
        Ok(())
    }
    fn risk(&self, line: &str) -> Risk {
        let cwd = self.cwd.to_string_lossy();
        let home = self.home.to_string_lossy();
        let mut gate = Gate::new(cfg!(windows), &cwd, &home);
        if line.contains('>') {
            for part in line.split('>').skip(1) {
                let path = part.trim().trim_matches(['\'', '"']);
                if self.cwd.join(path).exists() {
                    gate.exists.insert(path.into());
                }
            }
        }
        gate.check(line)
    }
    fn command(&self, s: &V) -> Result<Option<String>> {
        if let Some(line) = s["written"].as_str() {
            return Ok(Some(line.to_string()));
        }
        match string(s, "do") {
            "merge" if s["id"] == "tests" => {
                return Ok(Some(fix::suite::Suite::detect(&self.cwd)?.command));
            }
            "bisect" if s["command"].is_string() => return self.bisect_command(s).map(Some),
            "merge" | "fork" | "release" | "bisect" | "deploy" | "rotate" | "container"
                if s["both"].is_string() => {}
            "github_pages" => {
                let key = if s["branch"].is_string() {
                    "enable_pages"
                } else {
                    "pages"
                };
                return self.tool_line(key).map(Some);
            }
            "github_pages_wait" => return self.tool_line("build").map(Some),
            "start_docker" => return self.tool_line("docker").map(Some),
            "command" | "new_tab" => return self.b.raw(string(s, "command")).map(Some),
            "" => {}
            _ => return Ok(None),
        }
        let key = if cfg!(windows) { "pwsh" } else { "sh" };
        let raw = s["both"]
            .as_str()
            .or_else(|| s[key].as_str())
            .context("No command for this shell")?;
        let line = self.b.fill(raw, self.mode())?;
        if self.sheet.personal {
            let gate = Gate::new(cfg!(windows), "", "");
            let parts = burl_core::written::parse(&gate, &line)?;
            ensure!(
                parts.len() == 1
                    && !burl_core::written::listed("indirect", &gate.name(&parts[0].name))
                    && !self.risk(&line).blocked(),
                "Choose a single safe, direct program"
            );
            return Ok(Some(parts[0].line(cfg!(windows))?));
        }
        Ok(Some(line))
    }
    fn shell(&mut self, line: &str, s: &V) -> Result<String> {
        ensure!(
            !self.risk(line).blocked(),
            "Refused an unsafe or invalid command"
        );
        let (cwd, env) = (self.cwd.clone(), self.env.clone());
        let stream = s["streams"] == true;
        let timeout = if stream {
            Duration::MAX
        } else {
            seconds(s, "timeout_s", 60)
        };
        let mut tail = Vec::new();
        let out = process::run(&cwd, &env, line, timeout, stream, |chunk| {
            self.poll()?;
            if !chunk.is_empty() {
                tail.extend_from_slice(chunk);
                let excess = tail.len().saturating_sub(65536);
                tail.drain(..excess);
                self.sheet.output = String::from_utf8_lossy(&tail).into_owned();
                self.notify();
            }
            Ok(())
        })?;
        if let Some(lib) = &self.observer
            && !self.undoing
            && !self.cleaning
            && !self.sheet.personal
        {
            let picked = self
                .substituted
                .as_ref()
                .filter(|(cmd, _)| cmd == line)
                .map(|(_, swap)| swap.as_str());
            if s["written"].is_string() || picked.is_some() {
                let offer = self
                    .sheet
                    .rows
                    .iter()
                    .position(|r| r.state == State::Running)
                    .and_then(|i| self.offered.get(i))
                    .map_or(line, String::as_str);
                if let Ok(Some(h)) =
                    lib.record(&cwd, offer, line, out.code, s["habit"].as_str().or(picked))
                {
                    self.sheet.learned = Some(h)
                }
            }
        }
        let ok = s["ok_exits"]
            .as_array()
            .map_or(out.code == 0, |codes| codes.iter().any(|c| *c == out.code));
        ensure!(
            ok,
            "{} · exit {} · {}",
            string(s, "title"),
            out.code,
            if out.err.is_empty() { out.out } else { out.err }
        );
        Ok(
            if s["do"] == "merge" && s["id"] == "tests"
                || s["do"] == "container" && s["id"] == "logs"
            {
                format!("{}\n{}", out.out, out.err)
            } else if stream {
                self.sheet.output.clone()
            } else {
                out.out
            },
        )
    }
    fn step(&mut self, i: usize, s: &V) -> Result<()> {
        self.ready()?;
        if !self.b.condition(string(s, "if"))? {
            self.sheet.rows[i].state = State::Skipped;
            return Ok(());
        }
        self.sheet.rows[i].state = State::Running;
        self.notify();
        let res = if s["repeat"].is_string() {
            self.repeat(i, s)
        } else {
            self.each(i, s)
        };
        self.sheet.rows[i].state = if self.sheet.rows[i].state == State::Skipped {
            State::Skipped
        } else if res.is_ok() {
            State::Passed
        } else {
            State::Failed
        };
        self.notify();
        res
    }
    fn repeat(&mut self, i: usize, s: &V) -> Result<()> {
        let earlier = steps(&self.recipe)
            .get(..i)
            .context("Repeat outside plan")?;
        let range = repeat_range(earlier, s)?;
        let target = *range.start();
        let group = earlier[range].to_vec();
        let start = Instant::now();
        loop {
            for (offset, step) in group.iter().enumerate() {
                self.step(target + offset, step)?;
            }
            if self.b.condition(string(s, "until"))? {
                return Ok(());
            }
            if start.elapsed() >= seconds(s, "max_s", 5) {
                ensure!(
                    s["on_timeout"] == "go_on",
                    "Timed out waiting for {}",
                    string(s, "title")
                );
                return Ok(());
            }
            thread::sleep(Duration::from_millis(s["every_ms"].as_u64().unwrap_or(500)));
        }
    }
}

#[cfg(test)]
mod picker_tests {
    use super::*;

    // Exercise the same request path the composer uses after entering request
    // mode. Stop before execute() so no fixture can touch real files or ports.
    #[test]
    fn requests_reach_the_worker_with_their_values() {
        let dir = tempfile::tempdir().unwrap();
        let (mut count, mut filled) = (0, 0);
        for row in include_str!("../../../fixtures/requests.jsonl").lines() {
            let case: V = serde_json::from_str(row).unwrap();
            let line = case["say"].as_str().unwrap();
            let expected = &case["expect"];
            let (events, output) = async_channel::unbounded();
            let (answers, commands) = async_channel::unbounded();
            // Fail immediately if preparation asks for a supplied value again.
            drop(answers);
            let worker = prepare(Request::new(line, dir.path()), commands, events)
                .unwrap_or_else(|err| panic!("{line:?}: {err}"));
            assert!(output.is_empty(), "unexpected prompt for {line:?}");
            assert_eq!(worker.recipe["id"], expected["skill"], "{line:?}");
            let slots = expected["slots"].as_object().unwrap();
            for (key, value) in slots {
                assert_eq!(worker.b.get(key), *value, "{line:?} lost {key}");
            }
            count += 1;
            filled += usize::from(!slots.is_empty());
        }
        assert_eq!(count, catalog::SKILLS.len() * 10);
        assert!(filled > 0);
        println!("{count} requests prepared, {filled} with supplied values");
    }

    #[test]
    fn direct_pick_asks_for_required_fields_and_stops_on_no() {
        let dir = tempfile::tempdir().unwrap();
        for skill in ["free-port", "batch-convert", "find-file"] {
            let (tx, rx) = start(Request::new(format!("/skill {skill}"), dir.path()));
            let Event::Sheet(sheet) = rx.recv_blocking().unwrap() else {
                panic!()
            };
            assert!(sheet.question.unwrap().input);
            tx.send_blocking(Command::No).unwrap();
            let Event::Sheet(sheet) = rx.recv_blocking().unwrap() else {
                panic!()
            };
            assert_eq!(sheet.completed, Some(false));
            assert!(!sheet.needs_model);
        }
    }
    #[test]
    fn unmatched_request_does_not_run_a_command() {
        let dir = tempfile::tempdir().unwrap();
        let (_, rx) = start(Request::new("explain the failing test", dir.path()));
        let Event::Sheet(sheet) = rx.recv_blocking().unwrap() else {
            panic!()
        };
        assert!(sheet.needs_model && sheet.rows.is_empty() && sheet.question.is_none());
    }
}
