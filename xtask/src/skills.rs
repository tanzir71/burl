use super::{Site, escape, slug};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::Value;
use std::{collections::BTreeMap, fs};

#[derive(Serialize)]
struct Skill {
    id: String,
    title: String,
    group: String,
    version: Option<u64>,
    steps: usize,
    tested: Value,
    ran: Value,
    examples: Vec<String>,
    url: String,
    #[serde(skip)]
    source: String,
    #[serde(skip)]
    spec: Value,
}

fn list(data: &Value) -> &[Value] {
    data.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn string(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn visible(v: &Value) -> bool {
    v["hidden"] != true
}

fn collect() -> Result<Vec<Skill>> {
    let mut specs = Vec::new();
    for entry in fs::read_dir("skills")? {
        let path = entry?.path().join("steps.toml");
        if path.is_file() {
            let data = fs::read_to_string(&path)?;
            let spec: Value = toml::from_str(&data)?;
            ensure!(
                path.parent().unwrap().ends_with(string(&spec["id"])),
                "Skill folder mismatch"
            );
            specs.push((spec, data));
        }
    }
    let file: Value = toml::from_str(&fs::read_to_string("skills/everyday.toml")?)?;
    for command in file["command"]
        .as_array()
        .context("Missing everyday commands")?
    {
        let single = serde_json::json!({"command": [command]});
        specs.push((command.clone(), toml::to_string_pretty(&single)?));
    }
    let mut examples = BTreeMap::<String, Vec<String>>::new();
    let mut order = BTreeMap::new();
    for (position, line) in fs::read_to_string("fixtures/match.jsonl")?
        .lines()
        .enumerate()
    {
        let case: Value = serde_json::from_str(line)?;
        if let Some(id) = case["expect"]["skill"].as_str() {
            order.entry(id.to_owned()).or_insert(position);
            examples
                .entry(id.to_string())
                .or_default()
                .push(string(&case["say"]).to_owned());
        }
    }
    let mut skills = Vec::new();
    for (spec, source) in specs {
        let id = string(&spec["id"]).to_string();
        ensure!(
            slug(&id) && !skills.iter().any(|s: &Skill| s.id == id),
            "Bad or duplicate skill {id}"
        );
        let title = spec["title"].as_str().context("Missing title")?.to_string();
        let group = spec["group"].as_str().context("Missing group")?.to_string();
        let steps = if group == "chain" {
            list(&spec["steps"]).iter().filter(|s| visible(s)).count()
        } else {
            1
        };
        let examples = examples.remove(&id).unwrap_or_else(|| {
            list(&spec["phrases"])
                .iter()
                .map(|v| string(v).to_string())
                .collect()
        });
        skills.push(Skill {
            title,
            group,
            steps,
            examples,
            version: spec["version"].as_u64(),
            tested: spec["tested"].clone(),
            ran: spec["ran"].clone(),
            url: format!("skills/{id}/"),
            id,
            source,
            spec,
        });
    }
    // Use the order of the phrase fixtures for the featured chains.
    skills.sort_by_key(|s| {
        (
            s.group != "chain",
            order.get(&s.id).copied().unwrap_or(usize::MAX),
            s.id.clone(),
        )
    });
    Ok(skills)
}

fn tests(skill: &Skill) -> String {
    let mut ran = Vec::new();
    let mut missing = Vec::new();
    for (key, name) in [
        ("linux", "Linux"),
        ("windows", "Windows"),
        ("macos", "macOS"),
    ] {
        let date = string(&skill.tested[key]);
        if !date.is_empty() {
            ran.push(format!("{name}, {}", escape(date)));
        } else if key == "windows" && list(&skill.ran).iter().any(|v| v == "windows") {
            ran.push("Windows (PowerShell)".into());
        } else if key == "linux" && list(&skill.ran).iter().any(|v| v == "sh" || v == "pwsh") {
            let shells = list(&skill.ran)
                .iter()
                .filter(|v| *v == "sh" || *v == "pwsh")
                .map(|v| if v == "sh" { "bash" } else { "PowerShell" })
                .collect::<Vec<_>>();
            ran.push(format!("Linux ({})", shells.join(", ")));
        } else {
            missing.push(name);
        }
    }
    let mut html = String::new();
    if !ran.is_empty() {
        html.push_str(&format!("<dt>Tested on</dt><dd>{}</dd>", ran.join("<br>")));
    }
    if !missing.is_empty() {
        html.push_str(&format!(
            "<dt>Not tested yet</dt><dd>{}</dd>",
            missing.join(", ")
        ));
    }
    if let Some(note) = skill.tested["note"].as_str() {
        html.push_str(&format!("<dt>Test notes</dt><dd>{}</dd>", escape(note)));
    }
    html
}

fn command(text: &str) -> String {
    format!(
        r#"<button class="copy" data-copy title="Copy template"><code>{}</code>@icon:copy@</button>"#,
        escape(text)
    )
}

fn step_html(step: &Value) -> String {
    let (label, class) = match string(&step["risk"]) {
        "R" => ("Reads only", ""),
        "C" => ("Changes state", "warn"),
        "H" => ("Hard to undo", "danger"),
        "X" => ("Refused", "danger"),
        _ => ("", ""),
    };
    let mut labels = format!(r#"<span class="{class}">{label}</span>"#);
    for flag in list(&step["flags"]) {
        if flag == "N" {
            labels.push_str(r#"<span class="leaves">Leaves this machine</span>"#);
        }
        if flag == "P" {
            labels.push_str(r#"<span class="warn">Needs admin</span>"#);
        }
    }
    if step["ask"].is_string() {
        labels.push_str("<span>Asks you</span>");
    }
    let mut html = format!(
        r#"<li><div class="step-title"><strong>{}</strong>{labels}</div>"#,
        escape(string(&step["title"]))
    );
    if let Some(condition) = step["if"].as_str() {
        html.push_str(&format!("<small>If {}</small>", escape(condition)));
    }
    for shell in ["sh", "pwsh"] {
        let mut lines = String::new();
        for field in [shell, "both", "command", "then"] {
            if let Some(text) = step[field].as_str() {
                lines.push_str(&command(text));
            }
        }
        if lines.is_empty()
            && let Some(action) = step["do"].as_str()
        {
            lines = format!("<small>Built-in action · {}</small>", escape(action));
        }
        html.push_str(&format!(r#"<div class="{shell}">{lines}</div>"#));
    }
    if let Some(until) = step["until"].as_str() {
        html.push_str(&format!(
            "<small>Until {}, up to {} s</small>",
            escape(until),
            step["max_s"]
        ));
    }
    html.push_str("</li>");
    html
}

fn details(skill: &Skill) -> Result<String> {
    let spec = &skill.spec;
    let chain = skill.group == "chain";
    let file = if chain {
        format!("skills/{}/steps.toml", skill.id)
    } else {
        "skills/everyday.toml".to_string()
    };
    let desc = if chain {
        let md = fs::read_to_string(format!("skills/{}/SKILL.md", skill.id))?;
        escape(
            md.lines()
                .find_map(|s| s.strip_prefix("description: "))
                .unwrap_or_default()
                .split(" Use ")
                .next()
                .unwrap(),
        )
    } else {
        format!("{} · One command", escape(&skill.group))
    };
    let mut meta = String::new();
    for (key, label) in [("done", "Finished when"), ("undo", "Way back")] {
        let mut rows = Vec::new();
        if let Some(value) = spec[key].as_str() {
            rows.push(escape(value));
        }
        for row in list(&spec[key]) {
            rows.push(escape(string(&row["text"])));
        }
        if !rows.is_empty() {
            meta.push_str(&format!("<dt>{label}</dt><dd>{}</dd>", rows.join("<br>")));
        }
    }
    if let Some(slots) = spec["slots"].as_object() {
        let names = slots
            .keys()
            .map(|s| escape(&s.replace('_', " ")))
            .collect::<Vec<_>>();
        meta.push_str(&format!("<dt>Fills in</dt><dd>{}</dd>", names.join(", ")));
    }
    let examples = skill
        .examples
        .iter()
        .take(2)
        .map(|s| format!("<code>{}</code>", escape(s)))
        .collect::<String>();
    let steps = if chain {
        list(&spec["steps"])
    } else {
        std::slice::from_ref(spec)
    };
    let rows = steps
        .iter()
        .filter(|s| visible(s))
        .map(step_html)
        .collect::<String>();
    let hidden = steps
        .iter()
        .filter(|s| !visible(s))
        .map(step_html)
        .collect::<String>();
    let extra = if hidden.is_empty() {
        String::new()
    } else {
        format!(
            "<details><summary>Internal and fallback steps</summary><ol>{hidden}</ol></details>"
        )
    };
    Ok(format!(
        r#"<section class="detail" data-shell="sh">
<h1 class="site-headline">{}</h1><p class="site-lead">{desc}</p>
<div class="actions"><a class="button primary" href="@repo@/blob/main/{file}">View source</a>
<button class="button" data-copy data-target="source">@icon:copy@ Copy skill file</button></div>
<pre id="source" hidden>{}</pre>
<h2>Say any of these</h2><div class="examples">{examples}</div>
<div class="switch"><h2>What it runs</h2><div><button data-shell="sh" aria-pressed="true">bash and zsh</button><button data-shell="pwsh" aria-pressed="false">PowerShell</button></div></div>
<p class="muted">{} · Templates only. Replace the values in braces before use.</p>
<ol>{rows}</ol>{extra}
</section><dl>{meta}{}<dt>File</dt><dd><a href="@repo@/blob/main/{file}">{file}</a></dd></dl>"#,
        escape(&skill.title),
        escape(&skill.source),
        count(skill),
        tests(skill)
    ))
}

fn count(s: &Skill) -> String {
    let mut label = format!("{} step{}", s.steps, if s.steps == 1 { "" } else { "s" });
    if s.spec["source_only"] == true {
        label.push_str(" · Source build only");
    }
    label
}

pub(super) fn generate(site: &Site) -> Result<String> {
    let skills = collect()?;
    fs::write("docs/skills.json", serde_json::to_string_pretty(&skills)?)?;
    let mut nav = String::from(
        r#"<aside><label>@icon:magnifying-glass@<input type="search" placeholder="Find a skill" aria-label="Find a skill"></label><nav aria-label="Skills">"#,
    );
    let mut catalogue = String::from(
        r#"<section class="catalogue"><h1 class="site-headline">Skills</h1><p class="site-lead">Browse the steps and shell commands Burl uses. Test notes show where each skill ran and which services were simulated.</p>"#,
    );
    let mut group = "";
    for skill in &skills {
        if group != skill.group {
            group = &skill.group;
            let label = if group == "chain" {
                "Chains".into()
            } else {
                escape(group)
            };
            nav.push_str(&format!("<h2>{label}</h2>"));
            catalogue.push_str(&format!("<h2>{label}</h2>"));
        }
        let link = format!(
            r#"<a href="@base@{}" data-skill>{}"#,
            skill.url,
            escape(&skill.title)
        );
        nav.push_str(&format!("{link}</a>"));
        catalogue.push_str(&format!("{link}<small>{}</small></a>", count(skill)));
    }
    nav.push_str(r#"</nav><p hidden>No matching skills</p><a href="@base@docs/skills/">The skill file</a></aside>"#);
    let wrap = |detail: &str| format!(r#"<div class="skills">{nav}{detail}</div>"#);
    catalogue.push_str("</section>");
    site.page("skills", "Skills · Burl", &wrap(&catalogue))?;
    for skill in &skills {
        let page = wrap(&details(skill)?).replace(
            &format!("href=\"@base@{}\" data-skill", skill.url),
            &format!(
                "href=\"@base@{}\" aria-current=\"page\" data-skill",
                skill.url
            ),
        );
        site.page(
            skill.url.trim_end_matches('/'),
            &format!("{} · Burl", skill.title),
            &page,
        )?;
    }
    println!("Generated {} skill pages.", skills.len());
    let mut featured = String::new();
    for id in [
        "free-port",
        "undo-last-commit",
        "set-up-repo",
        "batch-convert",
        "clean-disk",
        "publish-pages",
    ] {
        let skill = skills
            .iter()
            .find(|s| s.id == id)
            .with_context(|| format!("Missing featured skill {id}"))?;
        featured.push_str(&format!(
            r#"<a href="{}">{}<small>{}</small></a>"#,
            skill.url,
            escape(&skill.title),
            count(skill)
        ));
    }
    Ok(featured)
}
