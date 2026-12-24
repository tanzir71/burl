use super::*;
use burl_core::taste::{Count, topic};
use std::io::Write;
use time::OffsetDateTime;

pub const TOPICS: [&str; 5] = ["packages", "git", "files", "servers", "other"];
pub fn label(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 80
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
}
pub fn path(root: &Path, rel: &str) -> Result<PathBuf> {
    ensure!(!root.is_symlink(), "Refusing a linked Burl folder");
    let mut p = root.to_owned();
    for item in Path::new(rel).components() {
        ensure!(
            matches!(item, std::path::Component::Normal(_)),
            "Expected a relative path"
        );
        p.push(item);
        ensure!(!p.is_symlink(), "Refusing a linked file · {rel}");
    }
    Ok(p)
}
pub fn read(root: &Path, rel: &str) -> Result<String> {
    let file = path(root, rel)?;
    if !file.try_exists()? {
        return Ok(String::new());
    }
    ensure!(
        file.is_file() && file.metadata()?.len() <= 512 * 1024,
        "Invalid or oversized file · {rel}"
    );
    Ok(fs::read_to_string(file)?.replace("\r\n", "\n"))
}
pub fn write(root: &Path, rel: &str, contents: &str) -> Result<()> {
    let dest = path(root, rel)?;
    let dir = dest.parent().context("Missing parent")?;
    fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(contents.as_bytes())?;
    tmp.persist(dest)?;
    Ok(())
}
fn iso(day: u32) -> String {
    OffsetDateTime::from_unix_timestamp(i64::from(day) * 86400)
        .unwrap_or(OffsetDateTime::UNIX_EPOCH)
        .date()
        .to_string()
}
pub fn line(h: &Habit, today: u32) -> String {
    let (score, status) = h.score(today);
    let (yes, no) = h.totals();
    let last = h.counts.values().map(|v| v.day).max().unwrap_or(today);
    let source = if h.decision.is_empty() {
        "learned"
    } else {
        "user"
    };
    let scope = if h.global { "global" } else { "project" };
    let mut counters = String::new();
    for (device, v) in &h.counts {
        counters.push_str(&format!(
            " {device}={}/{} w-{device}={:.8}/{:.8}/{}",
            v.yes, v.no, v.support, v.opposition, v.day
        ))
    }
    format!(
        "- {}\n  <!-- id={} scope={scope} status={status} score={score:.2} for={yes} against={no} last={} source={source} swap=\"{}\" created={} changed={} pick=\"{}\"{counters} -->\n",
        h.note,
        h.id,
        iso(last),
        h.swap,
        h.created,
        h.changed,
        h.decision
    )
}
fn parse_line(meta: &str, note: &str, global: bool) -> Result<Habit> {
    let re = Regex::new(r#"([A-Za-z0-9_-]+)=(?:"([^"]*)"|(\S+))"#)?;
    let m = re
        .captures_iter(meta)
        .map(|c| {
            (
                c.get(1).unwrap().as_str(),
                c.get(2).or_else(|| c.get(3)).unwrap().as_str(),
            )
        })
        .collect::<BTreeMap<_, _>>();
    let attr = |name: &str| m.get(name).copied().unwrap_or_default();
    ensure!(
        attr("scope") == if global { "global" } else { "project" },
        "Incorrect habit scope"
    );
    let swap = attr("swap");
    ensure!(
        label(attr("id")) && topic(swap).is_some(),
        "Unknown habit or command pair"
    );
    let mut habit = Habit::new(
        attr("id").into(),
        attr("created").parse().unwrap_or(0),
        swap,
        global,
    );
    habit.note = note.to_string();
    habit.changed = attr("changed").parse().unwrap_or_default();
    habit.decision = attr("pick").into();
    ensure!(
        habit.decision.is_empty()
            || habit.decision == "each"
            || habit.decision == swap
            || habit.decision == taste::reverse(swap),
        "Invalid habit choice"
    );
    for (&device, &value) in &m {
        if device.starts_with("w-") {
            continue;
        }
        let Some((a, b)) = value.split_once('/') else {
            continue;
        };
        if !label(device) || !a.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let yes = a.parse::<u32>()?;
        let no = b.parse::<u32>()?;
        let mut c = Count {
            yes,
            no,
            support: yes.into(),
            opposition: no.into(),
            day: day(),
        };
        let field = format!("w-{device}");
        if let Some(weight) = m.get(field.as_str()) {
            let mut parts = weight.split('/');
            c.support = parts.next().unwrap_or_default().parse()?;
            c.opposition = parts.next().unwrap_or_default().parse()?;
            c.day = parts.next().unwrap_or_default().parse()?;
            ensure!(
                (0.0..=f64::from(yes)).contains(&c.support)
                    && (0.0..=f64::from(no)).contains(&c.opposition),
                "Invalid habit weight"
            )
        }
        habit.counts.insert(device.into(), c);
    }
    if habit.counts.is_empty() {
        let yes = attr("for").parse().unwrap_or(0u32);
        let no = attr("against").parse().unwrap_or(0u32);
        habit.counts.insert(
            "initial".into(),
            Count {
                yes,
                no,
                support: yes.into(),
                opposition: no.into(),
                day: day(),
            },
        );
    }
    Ok(habit)
}
pub fn decode(files: &BTreeMap<String, String>, global: bool) -> Result<Ledger> {
    let mut result = Ledger::default();
    for (name, content) in files {
        if name == "taste/forgotten.md" {
            for key in content.lines().filter_map(|l| l.strip_prefix("- ")) {
                ensure!(
                    label(key) || topic(key).is_some(),
                    "Invalid forgotten habit"
                );
                result.forgotten.insert(key.to_owned());
            }
            continue;
        }
        if !name.starts_with("taste/") {
            continue;
        }
        let mut note = None;
        for line in content.lines() {
            if let Some(text) = line.strip_prefix("- ") {
                note = Some(text.trim())
            } else if line.trim_start().starts_with("<!-- id=") {
                if let Some(text) = note.take() {
                    let h = parse_line(line, text, global)?;
                    ensure!(
                        format!("taste/{}.md", topic(&h.swap).unwrap()) == *name,
                        "Wrong habit topic"
                    );
                    result.habits.push(h)
                }
            } else {
                note = None
            }
        }
    }
    result.merge(&Ledger::default());
    Ok(result)
}
pub fn encode(state: &Ledger) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for h in &state.habits {
        let Some(t) = topic(&h.swap) else { continue };
        out.entry(format!("taste/{t}.md"))
            .or_insert_with(|| format!("## {t}\n"))
            .push_str(&line(h, day()));
    }
    if !state.forgotten.is_empty() {
        let mut content = "## Forgotten\n".to_owned();
        for key in &state.forgotten {
            content.push_str(&format!("- {key}\n"))
        }
        out.insert("taste/forgotten.md".into(), content);
    }
    out
}
pub fn load(root: &Path, global: bool) -> Result<Ledger> {
    let mut files = BTreeMap::new();
    for t in TOPICS.into_iter().chain(["forgotten"]) {
        let rel = format!("taste/{t}.md");
        files.insert(rel.clone(), read(root, &rel)?);
    }
    decode(&files, global)
}
pub fn save(root: &Path, ledger: &Ledger) -> Result<()> {
    let output = encode(ledger);
    for topic in TOPICS.into_iter().chain(["forgotten"]) {
        let rel = format!("taste/{topic}.md");
        let old = read(root, &rel)?;
        if old.is_empty() && !output.contains_key(&rel) {
            continue;
        }
        let mut next = output
            .get(&rel)
            .cloned()
            .unwrap_or_else(|| format!("## {topic}\n"));
        // Keep free-form notes and hand-written instructions.
        let mut iter = old.lines().peekable();
        while let Some(row) = iter.next() {
            if row.trim().is_empty()
                || row.starts_with("## ")
                || row.trim_start().starts_with("<!-- id=")
            {
                continue;
            }
            if row.starts_with("- ")
                && (topic == "forgotten"
                    || iter
                        .peek()
                        .is_some_and(|l| l.trim_start().starts_with("<!-- id=")))
            {
                continue;
            }
            next.push_str(row);
            next.push('\n');
        }
        if old != next {
            write(root, &rel, &next)?;
        }
    }
    Ok(())
}
