//! Test committed history in a private clone. No checkout, bisect state,
//! stash or revert touches the active worktree.
use super::*;
use fix::suite::Suite;
use git::{idle, oid};

fn earlier_tags(raw: &str, bad: &str) -> Result<V> {
    let mut tags = Vec::new();
    for row in raw.lines() {
        let commit = oid(row
            .split_whitespace()
            .last()
            .context("Missing tagged commit")?
            .to_owned())?;
        if commit != bad && !tags.contains(&commit) {
            tags.push(commit)
        }
        if tags.len() == 100 {
            break;
        }
    }
    tags.reverse();
    let first = tags
        .pop()
        .context("No earlier reachable release tag. Cannot establish a passing baseline.")?;
    Ok(json!({"candidate":first,"remaining":tags}))
}

impl Worker {
    pub(super) fn bisect_command(&self, s: &V) -> Result<String> {
        let test = string(&self.b.vars["project"], "test");
        ensure!(
            !test.is_empty() && test == Suite::detect(&self.cwd)?.command,
            "The project test command changed"
        );
        let risk = self.risk(test);
        ensure!(
            !risk.blocked() && !risk.admin && !risk.network,
            "Expected a supported local test command"
        );
        self.b.raw(string(s, "command"))
    }

    fn check_original(&mut self) -> Result<()> {
        let project = self.b.vars["project"].clone();
        ensure!(
            self.git_read("branch")? == project["reference"]
                && self.git_read("head")? == project["bad"],
            "Your original branch changed. Stopped."
        );
        Ok(())
    }

    fn bisect_project(&mut self, s: &V, line: &str) -> Result<V> {
        self.git_root()?;
        idle(Path::new(&self.git_read("directory")?))?;
        let reference = self.git_read("branch")?;
        let bad = oid(self.git_read("head")?)?;
        let notice = if self.shell(line, s)?.is_empty() {
            "The original branch stays checked out."
        } else {
            "Current edits and untracked files stay in your checkout. They will not be tested."
        };
        let test = Suite::detect(&self.cwd)?.command;
        Ok(json!({"bad":bad,"reference":reference,"test":test,"source":self.cwd,"notice":notice}))
    }

    pub(super) fn bisect_step(&mut self, s: &V, line: &str) -> Result<V> {
        let id = string(s, "id");
        if self.undoing {
            self.check_original()?;
            ensure!(
                self.git_read("revert_branch")? == self.b.vars["revert"]["head"],
                "Revert branch changed. Kept it."
            );
            self.shell(line, s)?;
            self.check_original()?;
            return Ok(V::Null);
        }
        match id {
            "inspect" => return self.bisect_project(s, line),
            "clone" => {
                self.check_original()?;
                self.env.insert("GIT_ALLOW_PROTOCOL".into(), "file".into());
                self.env
                    .insert("PYTHONDONTWRITEBYTECODE".into(), "1".into());
                self.shell(line, s)?;
                return Ok(V::Null);
            }
            "import" | "branch" | "original" => {
                self.check_original()?;
                let out = self.shell(line, s)?;
                if id == "branch" {
                    ensure!(
                        self.git_read("revert_branch")? == self.b.vars["revert"]["head"],
                        "Could not verify the new branch"
                    );
                } else if id == "original" {
                    ensure!(
                        out == self.b.vars["project"]["reference"],
                        "Original branch changed"
                    );
                }
                return Ok(true.into());
            }
            _ => {}
        }

        let path = PathBuf::from(string(&self.b.vars, "temp"));
        let dir = path.join(".git");
        ensure!(
            dir.is_dir()
                && !path.is_symlink()
                && !dir.is_symlink()
                && dir
                    .canonicalize()?
                    .starts_with(self._temp.path().canonicalize()?),
            "Missing private Git checkout"
        );
        let suite = if s["command"].is_string() {
            Some(Suite::detect(&self.cwd)?)
        } else {
            None
        };
        let env = self.env.clone();
        if id == "revert" {
            let author = self.git_read("author")?;
            let email = self.git_read("email")?;
            for prefix in ["GIT_AUTHOR", "GIT_COMMITTER"] {
                self.env
                    .insert(format!("{prefix}_NAME").into(), author.clone().into());
                self.env
                    .insert(format!("{prefix}_EMAIL").into(), email.clone().into());
            }
        }
        let original = std::mem::replace(&mut self.cwd, path);
        let result = self.in_history(s, line, suite);
        self.cwd = original;
        self.env = env;
        result
    }

    fn history_test(&mut self, s: &V, line: &str, suite: &Suite) -> Result<V> {
        let id = string(s, "id");
        ensure!(
            line == suite.command && !self.risk(line).blocked(),
            "Test command changed"
        );
        let (cwd, env) = (self.cwd.clone(), self.env.clone());
        let out = process::run(
            &cwd,
            &env,
            line,
            seconds(s, "timeout_s", 300),
            false,
            |_| self.poll(),
        )?;
        ensure!(
            (0..=125).contains(&out.code),
            "The test process stopped unexpectedly"
        );
        let report = suite.report(&format!("{}\n{}", out.out, out.err));
        if id == "baseline" {
            if out.code == 0 {
                let report = report?;
                ensure!(
                    report.passed > 0 && report.failed == 0,
                    "No confirmed passing tests"
                );
                let candidate = self.git_read("head")?;
                ensure!(
                    candidate == self.b.vars["search"]["candidate"],
                    "Test changed the candidate commit"
                );
                return Ok(candidate.into());
            }
            let next = self.b.vars["search"]["remaining"]
                .as_array_mut()
                .and_then(Vec::pop)
                .context("No passing tag found. Stopped without naming a commit.")?;
            self.b.vars["search"]["candidate"] = next;
            return Ok(V::Null);
        }
        let report = report?;
        if id == "verify" {
            ensure!(
                out.code == 0
                    && report.failed == 0
                    && report.passed
                        >= self.b.vars["failure"]["count"]
                            .as_u64()
                            .context("Missing original test count")?
                            as usize,
                "The revert did not pass the complete suite. Kept it out of your project."
            );
            ensure!(
                self.git_read("head")? == self.b.vars["revert"]["head"]
                    && self.git_read("status")?.is_empty(),
                "Revert checkout changed during testing"
            );
            return Ok(true.into());
        }
        ensure!(
            out.code != 0 && out.code != 125 && report.failed > 0 && !report.name.is_empty(),
            "No reproducible failing test at the selected commit"
        );
        let failure =
            json!({"name":report.name,"signature":report.fingerprint(),"count":report.count});
        let head = self.git_read("head")?;
        if id == "confirm" {
            let original = &self.b.vars["failure"];
            ensure!(
                head == self.b.vars["culprit"]
                    && failure["name"] == original["name"]
                    && failure["signature"] == original["signature"],
                "This commit failed differently. No confirmed culprit."
            );
        } else {
            ensure!(
                head == self.b.vars["project"]["bad"],
                "Test changed the checked-out commit"
            );
        }
        Ok(failure)
    }

    fn in_history(&mut self, s: &V, line: &str, suite: Option<Suite>) -> Result<V> {
        let id = string(s, "id");
        let state = self.cwd.join(".git/BISECT_START");
        match id {
            "failure" | "baseline" | "confirm" | "verify" => {
                return self.history_test(s, line, &suite.context("Missing suite")?);
            }
            "tags" => {
                let tags = self.shell(line, s)?;
                return earlier_tags(&tags, string(&self.b.vars["project"], "bad"));
            }
            "start" => {
                self.b.vars["started"] = true.into();
                self.shell(line, s)?;
                return Ok(true.into());
            }
            "run" => {
                ensure!(state.exists(), "No active search");
                self.shell(line, s)?;
            }
            "culprit" => {
                ensure!(
                    self.git_read("bisect_count")? == "1",
                    "Ambiguous bisect. No single bad commit."
                );
                return Ok(oid(self.shell(line, s)?)?.into());
            }
            "reset" | "cleanup" => {
                if state.exists() {
                    self.shell(line, s)?;
                }
                ensure!(!state.exists(), "Could not reset the temporary search");
            }
            "show" => {
                let summary = self.shell(line, s)?;
                self.sheet.output = summary.clone();
                return Ok(summary.into());
            }
            "revert" => {
                ensure!(
                    self.git_read("head")? == self.b.vars["project"]["bad"]
                        && self.git_read("status")?.is_empty(),
                    "The temporary checkout changed"
                );
                self.shell(line, s)?;
                let head = oid(self.git_read("head")?)?;
                ensure!(
                    self.git_read("previous")? == self.b.vars["project"]["bad"],
                    "Invalid revert parent"
                );
                return Ok(json!({"head":head,"branch":format!("burl-revert-{}",&head[..12])}));
            }
            "checkout" | "older" | "suspect" | "return" => {
                self.shell(line, s)?;
            }
            _ => bail!("Unknown bisect step"),
        }
        Ok(V::Null)
    }
}
