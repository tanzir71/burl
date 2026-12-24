use super::*;
use burl_core::{risk::Level, template::validate, written::Part};

#[derive(Debug, Clone)]
pub struct Draft {
    pub id: String,
    pub toml: String,
    pub markdown: String,
}
#[derive(Debug, Clone)]
pub struct Personal {
    pub id: String,
    pub project: bool,
    pub title: String,
    pub recipe: Option<V>,
    pub markdown: String,
}
pub fn valid_id(s: &str) -> bool {
    files::label(s)
        && !s.contains("--")
        && !s.starts_with('-')
        && !s.ends_with('-')
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
pub fn list(home: &Path, project: Option<&Path>) -> Result<Vec<Personal>> {
    let mut out = BTreeMap::new();
    for root in std::iter::once(home).chain(project) {
        let dir = files::path(root, "skills")?;
        if !dir.try_exists()? {
            continue;
        }
        for entry in fs::read_dir(dir)?.take(256) {
            let entry = entry?;
            let id = entry.file_name().to_string_lossy().to_string();
            if !valid_id(&id) || !entry.file_type()?.is_dir() {
                continue;
            }
            let body = files::read(root, &format!("skills/{id}/steps.toml"))?;
            let markdown = files::read(root, &format!("skills/{id}/SKILL.md"))?;
            let recipe = if body.is_empty() {
                None
            } else {
                let Ok(data) = toml::from_str::<toml::Value>(&body) else {
                    continue;
                };
                let v = serde_json::to_value(data)?;
                // Imported skills are always visible. Privileged built-in
                // actions and guards are reserved for the shipped catalogue.
                if v["id"] != id || !supported(&v) {
                    continue;
                }
                Some(v)
            };
            let title = recipe
                .as_ref()
                .and_then(|v| v["title"].as_str())
                .unwrap_or(&id)
                .to_owned();
            out.insert(
                id.clone(),
                Personal {
                    id,
                    project: project == Some(root),
                    title,
                    recipe,
                    markdown,
                },
            );
        }
    }
    Ok(out.into_values().collect())
}
pub(super) fn supported(v: &V) -> bool {
    let Some(steps) = v["steps"].as_array() else {
        return false;
    };
    let regular = |step: &V| {
        step.as_object().is_some_and(|m| {
            m.keys().all(|k| {
                matches!(
                    k.as_str(),
                    "id" | "title"
                        | "risk"
                        | "flags"
                        | "sh"
                        | "pwsh"
                        | "both"
                        | "ask"
                        | "timeout_s"
                )
            })
        })
    };
    !steps.is_empty()
        && steps.len() <= 32
        && steps.iter().all(regular)
        && v.as_object().is_some_and(|m| {
            m.keys().all(|k| {
                matches!(
                    k.as_str(),
                    "id" | "title"
                        | "version"
                        | "group"
                        | "phrases"
                        | "tested"
                        | "slots"
                        | "steps"
                        | "done"
                        | "undo"
                )
            })
        })
        && v["slots"]
            .as_object()
            .into_iter()
            .flatten()
            .all(|(_, slot)| slot["type"] != "command" && slot.get("default").is_none())
        && v["done"].as_array().is_some_and(|a| {
            a.len() == 1
                && a[0]["check"] == "last_step_ok"
                && a[0]
                    .as_object()
                    .is_some_and(|obj| obj.keys().all(|k| matches!(k.as_str(), "text" | "check")))
        })
        && v["undo"].as_array().is_none_or(Vec::is_empty)
        && validate(v).is_ok()
}
pub fn save(root: &Path, draft: &Draft) -> Result<()> {
    ensure!(valid_id(&draft.id), "Invalid skill name");
    let dir = files::path(root, &format!("skills/{}", draft.id))?;
    ensure!(!dir.try_exists()?, "A skill with that name already exists");
    let recipe: V = serde_json::to_value(toml::from_str::<toml::Value>(&draft.toml)?)?;
    ensure!(
        recipe["id"] == draft.id && supported(&recipe) && mask(&draft.toml, "").1.is_empty(),
        "Cannot save this skill"
    );
    let parent = dir.parent().unwrap();
    fs::create_dir_all(parent)?;
    let tmp = tempfile::tempdir_in(parent)?;
    files::write(tmp.path(), "steps.toml", &draft.toml)?;
    files::write(tmp.path(), "SKILL.md", &draft.markdown)?;
    fs::rename(tmp.path(), dir)?;
    Ok(())
}
fn parsed(gate: &Gate<'_>, s: &str) -> Option<Part> {
    if s.len() > 512 || s.contains(['{', '}', '\n', '\r', '*', '?']) {
        return None;
    }
    let mut parts = written::parse(gate, s).ok()?;
    if parts.len() != 1 {
        return None;
    }
    parts.pop()
}
fn similar(a: &Part, b: &Part) -> bool {
    a.name == b.name
        && a.args.len() == b.args.len()
        && a.args.iter().zip(&b.args).enumerate().all(|(i, (a, b))| {
            a == b
                || (!a.starts_with('-')
                    && !b.starts_with('-')
                    && (i > 0 || a.contains(['.', '/', '\\']) && b.contains(['.', '/', '\\'])))
        })
}
pub fn suggest(history: &[String]) -> Option<Draft> {
    if history.len() < 15 {
        return None;
    }
    let gate = Gate::new(cfg!(windows), "", "");
    let runs = history.iter().map(|s| parsed(&gate, s)).collect::<Vec<_>>();
    for n in (3..=8.min(runs.len() / 5)).rev() {
        let Some(last) = runs[runs.len() - n..]
            .iter()
            .cloned()
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        let mut hits = vec![];
        let mut i = runs.len();
        while i >= n && hits.len() < 5 {
            let window = &runs[i - n..i];
            if last
                .iter()
                .zip(window)
                .all(|(a, b)| b.as_ref().is_some_and(|b| similar(a, b)))
            {
                hits.push(i - n);
                i -= n
            } else {
                i -= 1
            }
        }
        if hits.len() < 5 {
            continue;
        }
        let id = format!("{}-routine", last[0].name.to_lowercase());
        if !valid_id(&id) || id.len() > 40 {
            continue;
        }
        let title = format!("{} routine", last[0].name);
        let mut slots = json!({});
        let mut steps = vec![];
        let mut markdown =
            format!("# {title}\n\nRun these steps in order. Check each exit before continuing.\n");
        for (i, part) in last.iter().enumerate() {
            let mut risk = gate.check(&history[hits[0] + i]);
            for start in &hits {
                risk.raise(gate.check(&history[start + i]))
            }
            if risk.level == Level::X || risk.blocked() {
                return None;
            }
            let mut cmd = part.name.clone();
            for (idx, arg) in part.args.iter().enumerate() {
                if hits
                    .iter()
                    .any(|start| &runs[start + i].as_ref().unwrap().args[idx] != arg)
                {
                    let key = format!("value_{}_{}", i + 1, idx + 1);
                    slots[&key] = json!({"type":"text","from":["ask"],"ask":format!("Value for step {}, argument {}?",i+1,idx+1)});
                    cmd.push_str(&format!(" {{{key}}}"));
                } else {
                    let tail = Part {
                        name: part.name.clone(),
                        args: vec![arg.clone()],
                    }
                    .line(cfg!(windows))
                    .ok()?;
                    cmd.push_str(&tail[part.name.len()..]);
                }
            }
            let mut flags = vec![];
            if risk.network {
                flags.push("N")
            }
            if risk.admin {
                flags.push("P")
            }
            let mut step = json!({"id":format!("step_{}",(b'a'+i as u8) as char),"title":format!("Run {}",part.name),"risk":format!("{:?}",risk.level),"flags":flags});
            step[if cfg!(windows) { "pwsh" } else { "sh" }] = cmd.clone().into();
            markdown.push_str(&format!("\n{}. {}\n", i + 1, cmd));
            steps.push(step)
        }
        let recipe = json!({"id":id,"group":"yours","version":1,"title":title,"phrases":[title],"slots":slots,
          "tested":{"windows":"","linux":"","macos":""},"steps":steps,"undo":[],"done":[{"check":"last_step_ok","text":"Every command exited successfully"}]});
        if !supported(&recipe) {
            return None;
        }
        let toml = toml::to_string_pretty(&recipe).ok()?;
        return Some(Draft { id, toml, markdown });
    }
    None
}
