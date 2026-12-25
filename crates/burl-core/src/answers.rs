use regex::{Captures, Regex};
use serde_json::{Value, json};
use std::sync::LazyLock;

pub(crate) fn weight(days: u32) -> f64 {
    (-f64::from(days) / 180.).exp2()
}
pub fn taste(positive: &[u32], negative: &[u32]) -> Value {
    let total = |ages: &[u32]| ages.iter().copied().map(weight).sum::<f64>();
    let (score, status) = score(total(positive), total(negative));
    json!({"score":score,"status":status})
}
pub(crate) fn score(yes: f64, no: f64) -> (f64, &'static str) {
    let score = (yes + 1.) / (yes + no + 2.);
    let round = |n: f64, m: f64| (n * m).round_ties_even() / m;
    let (yes, no) = (round(yes, 1e6), round(no, 1e6));
    let status = if yes.min(no) >= 2. {
        "conflict"
    } else if yes >= 4. && round(score, 1e4) >= 0.8 {
        "active"
    } else if yes >= 2. && score > 0.5 {
        "hint"
    } else {
        "none"
    };
    (round(score, 100.), status)
}

fn mask_rules() -> &'static [(&'static str, Regex)] {
    static RULES: LazyLock<Vec<(&str, Regex)>> = LazyLock::new(|| {
        [
        ("a private key",r"(?s)-----BEGIN [A-Z ]*PRIVATE KEY-----.*?(?:-----END [A-Z ]*PRIVATE KEY-----|$)"),
        ("a value",r#"(?i)\b[A-Z0-9_]*(?:SECRET|TOKEN|PASSWORD|PASSWD|API_?KEY|PRIVATE_KEY|ACCESS_KEY)[A-Z0-9_]*["']?\s*[=:]\s*(\[a value\]|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|[^\s"']+)"#),
        ("a token",r"\b(?:gh[pousr]_[A-Za-z0-9]{20,}|github_pat_\w{20,}|sk-(?:or-v1-|ant-|proj-)?[A-Za-z0-9_-]{16,}|xox[abpr]-[\w-]{10,}|AKIA[0-9A-Z]{16}|AIza[\w-]{30,}|npm_[A-Za-z0-9]{30,}|hf_[A-Za-z0-9]{20,}|eyJ[\w-]{8,}\.[\w-]{8,}\.[\w-]{8,})"),
        ("a password",r"://([^\s:/@]+:[^\s@/]+)@"),
        ("a password",r"(?i)bearer\s+([\w.~+/-]{12,}=*)"),
        ("an email",r"\b[\w.+-]+@[\w-]+(?:\.[\w-]+)+\b")
    ].into_iter().map(|(label,pat)|(label,Regex::new(pat).unwrap())).collect()
    });
    &RULES
}

fn home_patterns(home: &str) -> impl Iterator<Item = Regex> + '_ {
    [
        home.replace('\\', "\\\\"),
        home.replace('\\', "/"),
        home.to_string(),
    ]
    .into_iter()
    .filter(|_| !home.is_empty())
    .map(|path| Regex::new(&format!("(?i){}", regex::escape(&path))).unwrap())
}

/// Locate sensitive bytes before cutting out any rows or columns. A selection
/// can start after a password label or in the middle of a multiline key.
pub fn sensitive_ranges(text: &str, home: &str) -> Vec<std::ops::Range<usize>> {
    let mut ranges = Vec::new();
    for (_, rx) in mask_rules() {
        ranges.extend(
            rx.captures_iter(text)
                .map(|c| c.get(1).or_else(|| c.get(0)).unwrap().range()),
        );
    }
    for rx in home_patterns(home) {
        ranges.extend(rx.find_iter(text).map(|m| m.range()));
    }
    ranges.sort_unstable_by_key(|r| r.start);
    ranges
}

pub fn mask(text: &str, home: &str) -> (String, Vec<&'static str>) {
    let mut result = text.to_owned();
    let mut hidden = Vec::new();
    for &(label, ref rx) in mask_rules() {
        result = rx
            .replace_all(&result, |c: &Captures| {
                let m = c.get(0).unwrap();
                let secret = c.get(1).unwrap_or(m);
                if label == "a value" && secret.as_str() == "[a value]" {
                    return m.as_str().to_owned();
                }
                hidden.push(label);
                format!(
                    "{}[{label}]{}",
                    &c[0][..secret.start() - m.start()],
                    &c[0][secret.end() - m.start()..]
                )
            })
            .into_owned();
    }
    for rx in home_patterns(home) {
        if rx.is_match(&result) {
            hidden.push("a home folder");
            result = rx.replace_all(&result, "~").into_owned();
        }
    }
    (result, hidden)
}

fn loose_json(raw: &str) -> Option<Value> {
    let mut depth = 0_usize;
    let mut quote = None;
    let mut escape = false;
    let mut end = None;
    for (i, c) in raw.char_indices() {
        if let Some(q) = quote {
            if escape {
                escape = false;
            } else if c == '\\' {
                escape = true;
            } else if c == q {
                quote = None;
            }
        } else {
            match c {
                '"' | '\'' => quote = Some(c),
                '{' => depth += 1,
                '}' => {
                    depth = depth.checked_sub(1)?;
                    if depth == 0 {
                        end = Some(i + 1);
                        break;
                    }
                }
                _ => {}
            }
        }
    }
    if depth > 128 {
        return None;
    }
    let mut data = end.map_or_else(
        || {
            format!(
                "{}{}",
                raw.trim_end_matches(['\x60', ' ', '\n', '\r']),
                "}".repeat(depth)
            )
        },
        |end| raw[..end].to_owned(),
    );
    if let Ok(v) = serde_json::from_str(&data) {
        return Some(v);
    }
    for (rx, with) in [
        (r",\s*([}\]])", "$1"),
        (r"\bNone\b", "null"),
        (r"\bTrue\b", "true"),
        (r"\bFalse\b", "false"),
        (r"([{,]\s*)([A-Za-z_]\w*)\s*:", r#"$1"$2":"#),
        (r#"'([^'"]*)'"#, r#""$1""#),
        (r#"(["\d}])\s+(")"#, "$1, $2"),
    ] {
        data = Regex::new(rx)
            .unwrap()
            .replace_all(&data, with)
            .into_owned();
        if let Ok(v) = serde_json::from_str(&data) {
            return Some(v);
        }
    }
    None
}

/// Parsing an answer does not authorize it to run.
pub fn read_answer(raw: &str) -> Value {
    static THINK: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?s)<think>.*?(?:</think>|$)").unwrap());
    static PICK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"['"]?skill['"]?\s*:"#).unwrap());
    static BLOCK: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?s)\x60{3}[\w-]*\r?\n(.*?)(?:\x60{3}|$)").unwrap());
    static PROMPT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\$|PS[^>]*>|>)\s+").unwrap());
    let text = THINK.replace_all(raw, "");
    let text = text.trim();
    if text.trim_matches(['\x60', ' ', '.', '\n', '\r']) == "DONE" {
        return json!({"done":true});
    }
    if let Some(i) = text.find('{')
        && PICK.is_match(text)
    {
        let Some(obj) = loose_json(&text[i..]).filter(|v| v.get("skill").is_some()) else {
            return json!({"error":"bad json"});
        };
        let Some(name) = obj["skill"].as_str() else {
            return if obj["skill"].is_null() {
                json!({"none":true})
            } else {
                json!({"error":"bad json"})
            };
        };
        if matches!(name, "none" | "None" | "null" | "") {
            return json!({"none":true});
        }
        return json!({"skill":name.replace('_',"-"),"slots":obj["slots"].as_object().cloned().unwrap_or_default()});
    }
    let mut blocks = BLOCK.captures_iter(text);
    let block = blocks.next();
    if blocks.next().is_some() {
        return json!({"error":"more than one command"});
    }
    let body = block.as_ref().map_or(text, |c| &c[1]);
    let mut commands = Vec::new();
    let mut pending = String::new();
    let mut count = 0;
    for line in body.trim().lines() {
        let line = PROMPT.replace(line, "");
        let mut line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        count += 1;
        if block.is_none() {
            line = line.trim_matches('\x60');
        }
        if let Some(rest) = line.strip_suffix(['\\', '\x60', '|']) {
            pending.push_str(rest.trim_end());
            pending.push_str(if line.ends_with('|') { " | " } else { " " });
        } else {
            pending.push_str(line);
            commands.push(std::mem::take(&mut pending));
        }
    }
    if block.is_none() && count > 1 {
        return json!({"error":"no fence"});
    }
    if !pending.is_empty() {
        commands.push(pending.trim().into());
    }
    match commands.as_slice() {
        [] => json!({"error":"empty"}),
        [one] => json!({"command":one}),
        _ => json!({"error":"more than one command"}),
    }
}
