//! The model never supplies a template, a risk label or a completion check.
use crate::{
    answers::mask,
    catalog::{self, SKILLS},
    template::text,
};
use anyhow::{Result, ensure};
use serde_json::{Value as V, json};
use std::sync::LazyLock;
pub const WINDOW: usize = 8192;
pub const ANSWER: usize = 1792;
pub const LIMITS: [usize; 7] = [500, 600, 1000, 100, 250, 1700, 2250];
pub const LABELS: [&str; 7] = [
    "Rules",
    "Skill index",
    "Worked examples",
    "This computer",
    "Taste",
    "Conversation",
    "Right now",
];
pub const SLOW_SECS: u64 = 10;
pub const MAX_STEPS: usize = 3;
pub const DEFAULT_MODEL: &str = "qwen3.5:4b";

#[derive(Clone, Debug, Default)]
pub struct Turn {
    pub request: String,
    pub command: String,
    pub output: String,
}
#[derive(Clone, Debug, Default)]
pub struct Context {
    pub pwsh: bool,
    pub shell: String,
    pub programs: Vec<String>,
    pub folder: String,
    pub home: String,
    pub git: String,
    pub last: String,
    pub exit: Option<i32>,
    pub output: String,
    pub conversation: Vec<Turn>,
    pub habits: Vec<String>,
}
#[derive(Clone, Debug)]
pub struct Prompt {
    pub parts: [String; 7],
    pub sizes: [usize; 7],
    pub hidden: usize,
    pub trimmed: bool,
    pub shortlist: Vec<&'static str>,
    pub request: String,
    pub state: String,
    pub output: String,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ask {
    Pick,
    Write,
    Explain,
}
impl Prompt {
    pub fn system(&self) -> String {
        self.parts[..6]
            .iter()
            .filter(|s| !s.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join("\n\n")
    }
    pub fn messages(&self) -> V {
        json!([{"role":"system","content":self.system()},{"role":"user","content":self.parts[6]}])
    }
    pub fn schema(&self) -> V {
        let mut schema: V =
            serde_json::from_str(include_str!("../../../schemas/model-answer.schema.json"))
                .unwrap();
        let mut ids = self.shortlist.clone();
        ids.push("none");
        schema["properties"]["skill"]["enum"] = json!(ids);
        schema
    }
}
/// Estimates only. Servers report actual prompt and prefix counts after inference.
fn tokens(s: &str) -> usize {
    let mut n = 0;
    let mut word = 0usize;
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            word += 1;
        } else {
            n += word.div_ceil(4usize);
            word = 0;
            if c != ' ' {
                n += if c.is_ascii() { 1 } else { c.len_utf8() };
            }
        }
    }
    n + word.div_ceil(4)
}
fn fit(s: &str, n: usize) -> String {
    if tokens(s) <= n {
        return s.into();
    }
    let mut kept = String::new();
    let mut left = n;
    for line in s.lines() {
        let cost = tokens(line) + 1;
        if cost > left {
            break;
        }
        left -= cost;
        kept.push_str(line);
        kept.push('\n');
    }
    kept.trim_end().into()
}
fn fit_output(s: &str, n: usize) -> String {
    let selected = trim_output(s);
    if tokens(&selected) <= n {
        return selected;
    }
    if n < 8 {
        return String::new();
    }
    // Save room for the end even if the log begins with a very long line.
    let first = fit(&selected, n / 3);
    let mut tail = Vec::new();
    let mut left = n.saturating_sub(tokens(&first) + 6);
    for line in selected.lines().rev() {
        let cost = tokens(line) + 1;
        if cost <= left {
            tail.push(line);
            left -= cost;
        }
    }
    tail.reverse();
    format!("{first}\n…\n{}", tail.join("\n"))
}
pub fn trim_output(s: &str) -> String {
    let lines: Vec<_> = s.lines().collect();
    if lines.len() <= 30 {
        return s.into();
    }
    let mut show = vec![false; lines.len()];
    show[..10].fill(true);
    show[lines.len() - 20..].fill(true);
    for (i, line) in lines.iter().enumerate() {
        let line = line.to_lowercase();
        if ["error", "fatal", "failed", "exception", "panic"]
            .iter()
            .any(|s| line.contains(s))
        {
            show[i.saturating_sub(2)..(i + 3).min(lines.len())].fill(true)
        }
    }
    lines
        .into_iter()
        .zip(show)
        .filter_map(|(line, show)| show.then_some(line))
        .collect::<Vec<_>>()
        .join("\n")
}
fn index() -> String {
    static INDEX: LazyLock<String> = LazyLock::new(|| {
        let mut lines = vec!["Skills (id, title, blanks)".to_owned()];
        for s in SKILLS.iter() {
            let slots = s["slots"]
                .as_object()
                .into_iter()
                .flatten()
                .filter(|(_, v)| v["type"] != "command")
                .map(|(k, _)| k.as_str())
                .collect::<Vec<_>>()
                .join(",");
            lines.push(
                format!("{}: {} {}", text(&s["id"]), text(&s["title"]), slots)
                    .trim_end()
                    .to_owned(),
            )
        }
        lines.join("\n")
    });
    INDEX.clone()
}
fn examples(pwsh: bool) -> String {
    let file = if pwsh {
        include_str!("../../../prompts/examples-pwsh.jsonl")
    } else {
        include_str!("../../../prompts/examples-sh.jsonl")
    };
    let mut lines = vec!["Examples".to_owned()];
    for line in file.lines() {
        let e: V = serde_json::from_str(line).unwrap();
        let plan = if e["planned"].is_array() {
            format!(" Planned so far: {}", text(&e["planned"]))
        } else {
            String::new()
        };
        lines.push(format!(
            "{}{plan} {} → {}",
            text(&e["say"]),
            text(&e["ask"]),
            text(&e["answer"])
        ))
    }
    lines.join("\n")
}
fn render(template: &str, fields: &[(&str, &str)]) -> String {
    // Replace once. Braces in program output and user text are literal.
    static SLOT: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"\{([^{}]+)\}").unwrap());
    template
        .lines()
        .filter(|s| !s.starts_with("<!--"))
        .filter_map(|line| {
            let mut empty = false;
            let value = SLOT.replace_all(line, |c: &regex::Captures| {
                let value = fields
                    .iter()
                    .find(|(key, _)| *key == &c[1])
                    .map_or("", |(_, v)| *v);
                empty |= value.is_empty();
                value.to_string()
            });
            (!empty).then(|| value.into_owned())
        })
        .collect::<Vec<_>>()
        .join("\n")
}
impl Context {
    pub fn prompt(
        &self,
        line: &str,
        ask: Ask,
        plan: &[String],
        correction: &str,
    ) -> Result<Prompt> {
        let mut hidden = 0;
        let mut clean = |v: &str| {
            let (s, m) = mask(v, &self.home);
            hidden += m.len();
            s
        };
        let mut parts: [String; 7] = Default::default();
        parts[0] = include_str!("../../../prompts/rules.md").trim_end().into();
        parts[1] = index();
        parts[2] = examples(self.pwsh);
        let programs = self
            .programs
            .iter()
            .take(25)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        let (shell, version) = self.shell.split_once(' ').unwrap_or((&self.shell, ""));
        parts[3] = clean(&render(
            include_str!("../../../prompts/computer.md"),
            &[
                ("os", std::env::consts::OS),
                ("shell", shell),
                (
                    "shell_version",
                    if version.is_empty() {
                        "(local)"
                    } else {
                        version
                    },
                ),
                ("programs found, at most 25 names", &programs),
            ],
        ));
        if !self.habits.is_empty() {
            parts[4] = fit(
                &clean(&format!(
                    "Taste\n{}",
                    self.habits
                        .iter()
                        .take(8)
                        .cloned()
                        .collect::<Vec<_>>()
                        .join("\n")
                )),
                LIMITS[4],
            );
        }
        let mut history: Vec<_> = self
            .conversation
            .iter()
            .map(|t| {
                (
                    clean(&format!("Request: {}\nRan: {}", t.request, t.command)),
                    trim_output(&clean(&t.output)),
                )
            })
            .collect();
        let mut trimmed = false;
        let mut used: usize = history
            .iter()
            .map(|(head, out)| tokens(head) + tokens(out) + 6)
            .sum();
        for (_, out) in &mut history {
            if used <= LIMITS[5] {
                break;
            }
            used -= tokens(out);
            out.clear();
            trimmed = true;
        }
        let mut kept = Vec::new();
        let mut left = LIMITS[5];
        for (head, out) in history.into_iter().rev() {
            let entry = if out.is_empty() {
                head
            } else {
                format!("{head}\nOutput:\n{out}")
            };
            let cost = tokens(&entry) + 1;
            if cost > left {
                trimmed = true;
                break;
            }
            kept.push(entry);
            left -= cost;
        }
        kept.reverse();
        parts[5] = kept.join("\n");
        let request = clean(line);
        let shortlist = catalog::shortlist(&request);
        let folder = clean(&self.folder);
        let git = clean(&self.git);
        let last = clean(&self.last);
        let exit = self.exit.map(|v| v.to_string()).unwrap_or_default();
        let history = clean(&plan.join("\n"));
        let feedback = clean(correction);
        let output_raw = clean(&self.output);
        let suffix = match ask {
            Ask::Pick => {
                let mut options = String::from(
                    "Choose only a listed id that does the entire job, or none. Examples of what each skill covers:",
                );
                for id in &shortlist {
                    let s = catalog::skill(id).unwrap();
                    options.push_str(&format!(
                        "\n{}: {}. {}",
                        id,
                        text(&s["title"]),
                        text(&s["phrases"][0])
                    ));
                }
                format!("{options}\nPICK")
            }
            Ask::Write => "WRITE".into(),
            Ask::Explain => include_str!("../../../prompts/explain.md").trim().into(),
        };
        let mode = if feedback.is_empty() {
            suffix
        } else {
            format!("{feedback}\n{suffix}")
        };
        let make = |out: &str| {
            let template = include_str!("../../../prompts/request.md");
            let source = if out.is_empty() {
                template.replace("Output:\n", "").replace("Output:\r\n", "")
            } else {
                template.to_owned()
            };
            render(
                &source,
                &[
                    ("folder", &folder),
                    ("git_state", &git),
                    ("last_command", &last),
                    ("last_exit", &exit),
                    ("output", out),
                    ("request", &request),
                    ("commands already written for this request", &history),
                    ("PICK or WRITE", &mode),
                ],
            )
        };
        let fixed = tokens(&make(""));
        ensure!(fixed <= LIMITS[6], "Request too long for the local model");
        let output = fit_output(&output_raw, LIMITS[6].saturating_sub(fixed + 8));
        trimmed |= output != output_raw;
        parts[6] = make(&output);
        let state = format!(
            "{folder}\n{git}\n{}\n{output}",
            if self.exit.is_some() {
                last.as_str()
            } else {
                ""
            }
        );
        let sizes = parts.each_ref().map(|s| tokens(s));
        ensure!(
            sizes.iter().sum::<usize>() + ANSWER <= WINDOW,
            "Context too large. Shorten the request or conversation."
        );
        Ok(Prompt {
            parts,
            sizes,
            hidden,
            trimmed,
            shortlist,
            request,
            state,
            output,
        })
    }
}
/// Match whole values. In particular, 3000 must never validate against 13000.
pub fn present(value: &str, source: &str) -> bool {
    if value.is_empty() {
        return false;
    }
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    source.match_indices(value).any(|(i, _)| {
        !source[..i].chars().next_back().is_some_and(is_word)
            && !source[i + value.len()..]
                .chars()
                .next()
                .is_some_and(is_word)
    })
}
#[derive(Clone, Debug)]
pub struct Pick {
    pub id: String,
    pub slots: V,
    pub dropped: usize,
    pub from_output: Vec<String>,
}
pub fn pick(prompt: &Prompt, answer: &V) -> Result<Option<Pick>> {
    if answer["none"] == true {
        return Ok(None);
    }
    let id = answer["skill"].as_str().unwrap_or_default();
    ensure!(
        prompt.shortlist.contains(&id),
        "Choose one of the listed skills or none."
    );
    let skill = catalog::skill(id).unwrap();
    let mut picked = Pick {
        id: id.into(),
        slots: json!({}),
        dropped: 0,
        from_output: vec![],
    };
    for (name, raw) in answer["slots"].as_object().into_iter().flatten() {
        let s = &skill["slots"][name];
        let v = text(raw);
        let choice = s["choices"]
            .as_array()
            .is_some_and(|list| list.contains(raw));
        let in_request = present(&v, &prompt.request)
            || (s["type"] == "ext" && {
                let source = prompt.request.to_ascii_lowercase();
                let ext = v.to_ascii_lowercase();
                present(&ext, &source) || present(&format!("{ext}s"), &source)
            });
        if !s.is_null()
            && (raw.is_string() || raw.is_u64())
            && (choice || in_request || present(&v, &prompt.state))
            && let Some(parsed) = catalog::input_value(s, &v)
        {
            if !choice && !in_request && present(&v, &prompt.output) {
                picked.from_output.push(v);
            }
            picked.slots[name] = parsed;
        } else {
            picked.dropped += 1
        }
    }
    Ok(Some(picked))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stable_and_redacted() {
        let mut c = Context {
            pwsh: true,
            folder: "/home/zed/src".into(),
            home: "/home/zed".into(),
            output: "token=private".into(),
            ..Default::default()
        };
        let a = c.prompt("free 13000", Ask::Pick, &[], "").unwrap();
        let b = c.prompt("free 13000", Ask::Write, &[], "").unwrap();
        assert_eq!(a.system(), b.system());
        assert!(!a.messages().to_string().contains("private"));
        assert_eq!(a.hidden, 2);
        assert_eq!(a.parts[2].lines().count(), 26);
        assert!(a.parts[2].contains("Planned so far: New-Item"));
        assert!(a.sizes[2] <= LIMITS[2]);
        let p = c
            .prompt("convert all MOVs to mp4", Ask::Pick, &[], "")
            .unwrap();
        let result = pick(
            &p,
            &json!({"skill":"batch-convert","slots":{"from":"mov","to":"mp4"}}),
        )
        .unwrap()
        .unwrap();
        assert_eq!(result.dropped, 0);
        assert_eq!(
            a.schema()["properties"]["skill"]["enum"]
                .as_array()
                .unwrap()
                .last()
                .unwrap(),
            "none"
        );
        let answer = json!({"skill":"free-port","slots":{"port":3000,"start_cmd":"restart"}});
        assert_eq!(pick(&a, &answer).unwrap().unwrap().dropped, 2);
        c.output = "busy 3000".into();
        let p = pick(
            &c.prompt("free 13000", Ask::Pick, &[], "").unwrap(),
            &answer,
        )
        .unwrap()
        .unwrap();
        assert_eq!(p.from_output, ["3000"]);
        assert_eq!(p.slots, json!({"port":3000}));
        assert!(pick(&a, &json!({"skill":"other"})).is_err());
    }
    #[test]
    fn data_never_becomes_a_template() {
        let c = Context {
            last: "unseen".into(),
            output: format!("{}\n{{request}}\nlast line", "verbose ".repeat(5000)),
            ..Default::default()
        };
        let p = c.prompt("asked", Ask::Pick, &[], "").unwrap();
        assert!(p.parts[6].contains("{request}\nlast line"));
        assert!(!p.state.contains("unseen"));
        assert!(p.sizes[6] <= LIMITS[6]);
    }
    #[test]
    fn shorten_before_dropping_commands() {
        let c = Context {
            output: (0..120)
                .map(|n| {
                    if n == 50 {
                        "fatal: problem".into()
                    } else {
                        n.to_string()
                    }
                })
                .collect::<Vec<_>>()
                .join("\n"),
            conversation: vec![
                Turn {
                    request: "show".into(),
                    command: "echo short".into(),
                    output: "a ".repeat(2000),
                },
                Turn {
                    request: "two".into(),
                    command: "echo 2".into(),
                    output: "short".into(),
                },
            ],
            ..Default::default()
        };
        let p = c.prompt("read it", Ask::Write, &[], "").unwrap();
        assert!(
            p.trimmed && p.parts[5].contains("echo short") && p.parts[5].contains("Output:\nshort")
        );
        assert!(p.output.contains("48\n49\nfatal: problem\n51\n52"));
        assert!(!p.output.contains("\n40\n"));
        assert!(p.output.ends_with("119"));
    }
}
