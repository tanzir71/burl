//! Diagnose one local container, then apply the user's reviewed edit to
//! the matching Compose service. Never send raw logs to the run sheet.
use super::*;
use std::sync::LazyLock;

static RULES: LazyLock<V> = LazyLock::new(|| {
    serde_json::to_value(
        toml::from_str::<toml::Value>(include_str!("../../../../rules/containers.toml"))
            .expect("Container rules"),
    )
    .unwrap()
});

fn valid_id(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

fn candidates(raw: &str) -> Result<Vec<V>> {
    let mut items = Vec::new();
    for row in raw.lines() {
        let fields = row.split_whitespace().collect::<Vec<_>>();
        ensure!(
            fields.len() == 3
                && valid_id(fields[0])
                && deploy::word(fields[1])
                && matches!(fields[2], "exited" | "restarting"),
            "Expected an exited or restarting container"
        );
        items.push(json!({"id":fields[0],"name":fields[1],"status":fields[2]}));
    }
    ensure!(!items.is_empty(), "No exited or restarting containers");
    Ok(items)
}

fn parse_state(line: &str, id: &str) -> Result<V> {
    let v = line.splitn(9, '|').collect::<Vec<_>>();
    ensure!(
        v.len() == 9
            && v[0] == id
            && valid_id(id)
            && v[1].strip_prefix("sha256:").is_some_and(valid_id),
        "Could not verify the selected container and image"
    );
    ensure!(
        v[7].is_empty() || deploy::word(v[7]),
        "Expected a plain service name"
    );
    let error: String = serde_json::from_str(v[8])?;
    let code = v[2].parse::<i32>()?;
    let oom = v[3].parse::<bool>()?;
    let restarts = v[4].parse::<u64>()?;
    let diagnosis = &RULES["diagnosis"];
    let key = if code == 137 && oom {
        "out_of_memory".into()
    } else {
        code.to_string()
    };
    let reason = diagnosis[&key]
        .as_str()
        .unwrap_or(string(diagnosis, "unknown"));
    Ok(
        json!({"image":v[1],"code":code,"oom":oom,"restarts":restarts,
        "status":v[5],"started":v[6],"service":v[7],"error":error,"reason":reason}),
    )
}

fn running(state: &V, prior: &V, service: &str) -> Result<()> {
    ensure!(
        state["status"] == "running"
            && state["service"] == service
            && !string(state, "started").is_empty(),
        "Service is not running"
    );
    ensure!(
        state["started"] == prior["started"]
            && state["restarts"] == prior["restarts"]
            && state["image"] == prior["image"],
        "Service restarted during the one-minute check"
    );
    Ok(())
}

fn masked(text: &str, home: &Path) -> String {
    let cleaned = text
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect::<String>();
    burl_core::answers::mask(&cleaned, &home.to_string_lossy()).0
}

fn source(root: &Path, name: &str) -> Result<(PathBuf, String)> {
    let mut path = root.to_owned();
    for part in name.replace('\\', "/").split('/') {
        ensure!(
            deploy::word(part),
            "Choose a project file without hidden or parent folders"
        );
        path.push(part);
        ensure!(!path.is_symlink(), "Cannot edit a link");
    }
    ensure!(
        path.canonicalize()?.starts_with(root.canonicalize()?)
            && path.is_file()
            && path.metadata()?.len() <= 1024 * 1024,
        "Choose a regular project text file up to 1 MiB"
    );
    let text = fs::read_to_string(&path)?;
    ensure!(!text.contains('\0'), "Expected a text file");
    Ok((path, text))
}

impl Worker {
    fn docker_read(&mut self, key: &str, id: &str) -> Result<String> {
        let b = Bindings::new(json!({"state":self.b.vars["state"],"item":id}));
        let line = b.fill(string(&RULES["commands"], key), self.mode())?;
        let risk = self.risk(&line);
        ensure!(
            !risk.blocked() && !risk.network && !risk.admin && risk.level == Level::R,
            "Expected a local Docker read"
        );
        self.shell(&line, &json!({"title":"Inspect Docker","timeout_s":15}))
    }
    fn engine(&mut self) -> Result<String> {
        let context = self.docker_read("context", "")?;
        ensure!(
            context.starts_with("unix:///") || context.starts_with("npipe:////./pipe/"),
            "Choose a local Docker context"
        );
        let id = self.docker_read("engine", "")?;
        ensure!(
            !id.is_empty() && !id.chars().any(char::is_control),
            "No Docker Engine identifier"
        );
        let key = format!("{context} · {id}");
        ensure!(
            self.b.vars["container"]["engine"].is_null()
                || self.b.vars["container"]["engine"] == key,
            "Docker Engine changed"
        );
        Ok(key)
    }
    fn choose_container(&mut self, line: &str, s: &V) -> Result<V> {
        let engine = self.engine()?;
        let list = self.shell(line, s)?;
        let choices = candidates(&list)?;
        let wanted = if choices.len() == 1 {
            0
        } else {
            let labels = choices
                .iter()
                .enumerate()
                .map(|(n, v)| {
                    format!(
                        "{} · {} · {}",
                        n + 1,
                        string(v, "name"),
                        string(v, "status")
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            let number = self.ask_value("Which container? Type its number.".into(), labels)?;
            number
                .parse::<usize>()?
                .checked_sub(1)
                .context("Choose a listed container")?
        };
        let mut value = choices
            .get(wanted)
            .context("Choose a listed container")?
            .clone();
        value["engine"] = engine.into();
        Ok(value)
    }
    fn service_id(&mut self) -> Result<String> {
        ensure!(
            deploy::word(string(&self.b.vars["state"], "service")),
            "Diagnosis complete. Rebuilding requires a Compose service."
        );
        let service = self.docker_read("service", "")?;
        ensure!(
            valid_id(&service),
            "Open the matching Compose project with one replica"
        );
        Ok(service)
    }
    fn confirm_service(&mut self, id: &str) -> Result<()> {
        self.engine()?;
        ensure!(
            self.service_id()? == id,
            "Compose service changed or belongs to a different project"
        );
        Ok(())
    }
    fn container_report(&mut self, line: &str, s: &V) -> Result<V> {
        self.engine()?;
        let logs = self.shell(line, s)?;
        let header=self.b.raw("{container.name} · exit {state.code} · OOM {state.oom} · restarts {state.restarts}\n{state.reason}\n{state.error}")?;
        let safe = masked(&format!("{header}\n{logs}"), &self.home);
        let preview = safe.chars().take(24000).collect::<String>();
        self.sheet.output = preview.clone();
        Ok(preview.into())
    }

    fn container_fix(&mut self) -> Result<V> {
        let id = self.b.raw("{container.id}")?;
        self.confirm_service(&id)?;
        let name = self.ask_value(
            "Which project file will you fix? Enter its path before editing.".into(),
            self.b.raw("{report}")?,
        )?;
        let (path, before) = source(&self.cwd, &name)?;
        ensure!(
            self.backups.save(std::slice::from_ref(&path))?,
            "No backup was made"
        );
        let answer = self.ask_text(
            format!("Backed up {name}. Make your fix in the editor, save it and type ready."),
            self.b.raw("{report}")?,
        )?;
        ensure!(answer == "ready", "Stopped before rebuilding");
        let (_, after) = source(&self.cwd, &name)?;
        ensure!(before != after, "The selected file did not change");
        let diff = diffy::create_patch(&before, &after).to_string();
        ensure!(diff.len() <= 24000, "Choose a smaller change to review");
        let preview = masked(&format!("{name}\n{diff}"), &self.home);
        self.backups
            .after
            .insert(path.clone(), restore::stamp(&path)?);
        Ok(json!({"file":name,"preview":preview,"digest":release::artifact(&path)?}))
    }
    fn rebuild(&mut self, s: &V, line: &str) -> Result<V> {
        let expected = self.b.raw(if self.undoing {
            "{rebuilt}"
        } else {
            "{container.id}"
        })?;
        self.confirm_service(&expected)?;
        let (path, _) = source(&self.cwd, &self.b.raw("{fix.file}")?)?;
        self.backups.unchanged(&path)?;
        ensure!(
            release::artifact(&path)? == self.b.vars["fix"]["digest"],
            "File changed since the review"
        );
        if self.undoing {
            self.backups.restore()?;
        }
        let result = self.shell(line, s);
        if !self.undoing {
            self.undo_after_error =
                Some(". Undo can restore the file and rebuild the previous version.");
            self.b.vars["rebuilt"] = expected.into();
        }
        result?;
        self.engine()?;
        let current = self.service_id()?;
        Ok(current.into())
    }

    fn inspect_container(&mut self, id: &str) -> Result<V> {
        ensure!(valid_id(id), "Missing container ID");
        parse_state(&self.docker_read("inspect", id)?, id)
    }
    fn watch_container(&mut self, s: &V) -> Result<()> {
        let id = self.b.raw("{rebuilt}")?;
        let service = self.b.raw("{state.service}")?;
        self.confirm_service(&id)?;
        let first = self.inspect_container(&id)?;
        running(&first, &first, &service)?;
        let start = Instant::now();
        let duration = seconds(s, "max_s", 60).max(Duration::from_secs(60));
        let every = Duration::from_millis(s["every_ms"].as_u64().unwrap_or(3000));
        while start.elapsed() < duration {
            let checkpoint = start.elapsed().saturating_add(every).min(duration);
            while start.elapsed() < checkpoint {
                self.ready()?;
                thread::sleep(Duration::from_millis(100));
            }
            let state = self.inspect_container(&id)?;
            running(&state, &first, &service)?;
            self.sheet.output = format!(
                "{}\n\n{} · running {} s · restarts {}",
                string(&self.b.vars, "report"),
                service,
                start.elapsed().as_secs(),
                text(&state["restarts"])
            );
            self.notify();
        }
        self.confirm_service(&id)?;
        running(&self.inspect_container(&id)?, &first, &service)
    }
    pub(super) fn container_step(&mut self, s: &V, line: Option<&str>) -> Result<V> {
        let command = || line.context("Missing Docker command");
        if self.undoing {
            return self.rebuild(s, command()?);
        }
        match string(s, "id") {
            "list" => self.choose_container(command()?, s),
            "inspect" => {
                self.engine()?;
                let state = self.inspect_container(&self.b.raw("{container.id}")?)?;
                ensure!(
                    matches!(string(&state, "status"), "exited" | "restarting"),
                    "The selected container is no longer stopped or restarting"
                );
                Ok(state)
            }
            "logs" => self.container_report(command()?, s),
            "shell" => {
                self.engine()?;
                let state = self.inspect_container(&self.b.raw("{container.id}")?)?;
                ensure!(
                    state["image"] == self.b.vars["state"]["image"],
                    "Container image changed"
                );
                self.events.try_send(Event::NewTab {
                    command: command()?.to_owned(),
                    cwd: self.cwd.clone(),
                    path: None,
                })?;
                Ok(V::Null)
            }
            "edit" => self.container_fix(),
            "rebuild" => self.rebuild(s, command()?),
            "wait" => {
                self.watch_container(s)?;
                Ok(true.into())
            }
            _ => bail!("Unknown container operation"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_stopped_choices_and_verified_states() -> Result<()> {
        let id = "a".repeat(64);
        assert!(candidates(&format!("{id} web running")).is_err());
        assert_eq!(candidates(&format!("{id} web restarting"))?.len(), 1);
        let sample = |code, oom| {
            parse_state(
                &format!(r#"{id}|sha256:{id}|{code}|{oom}|3|running|now|web|"problem|text""#),
                &id,
            )
        };
        for (code, oom, message) in [
            (137, true, "out-of-memory kill"),
            (137, false, "did not report"),
            (127, false, "not found"),
            (126, false, "not executable"),
            (1, false, "app failed"),
            (0, false, "finished"),
        ] {
            let state = sample(code, oom)?;
            assert!(string(&state, "reason").contains(message));
            assert_eq!(state["error"], "problem|text");
        }
        let first = sample(1, false)?;
        running(&first, &first, "web")?;
        for key in ["image", "restarts", "started", "service", "status"] {
            let mut state = first.clone();
            state[key] = "changed".into();
            assert!(running(&state, &first, "web").is_err());
        }
        assert!(parse_state("broken", &id).is_err());
        Ok(())
    }
}
