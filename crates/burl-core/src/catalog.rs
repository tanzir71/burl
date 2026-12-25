//! Compile the shipped phrase grammar once, off the input path.
use regex::Regex;
use serde_json::{Value as V, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::LazyLock,
};

fn data(source: &str) -> V {
    serde_json::to_value(toml::from_str::<toml::Value>(source).expect("shipped TOML")).unwrap()
}
pub static SKILLS: LazyLock<Vec<V>> = LazyLock::new(|| {
    let mut out = Vec::new();
    for source in crate::SKILL_FILES {
        let table = data(source);
        if let Some(commands) = table["command"].as_array() {
            out.extend_from_slice(commands);
        } else {
            out.push(table);
        }
    }
    out
});
pub fn skill(id: &str) -> Option<&'static V> {
    SKILLS.iter().find(|s| s["id"] == id)
}
static ERRORS: LazyLock<Vec<(Regex, V)>> = LazyLock::new(|| {
    data(include_str!("../../../skills/errors.toml"))["error"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                Regex::new(&format!("(?i){}", r["pattern"].as_str().unwrap())).unwrap(),
                r.clone(),
            )
        })
        .collect()
});
pub fn route_error(output: &str, exit: i32, os: &str) -> Option<(&'static V, V)> {
    let tail = output
        .rmatch_indices('\n')
        .nth(199)
        .map_or(output, |(i, _)| &output[i + 1..]);
    ERRORS.iter().find_map(|(rx, r)| {
        if r["os"].as_str().is_some_and(|v| v != os)
            || r["exit"].as_i64().is_some_and(|v| v != i64::from(exit))
        {
            return None;
        }
        let capture = rx.captures(tail)?;
        let mut slots = json!({});
        for name in rx.capture_names().flatten() {
            if let Some(value) = capture.name(name) {
                slots[name] = value.as_str().into();
            }
        }
        Some((r, slots))
    })
}

fn pattern(slot: &V) -> String {
    match slot["type"].as_str().unwrap_or("text"){
        "port"=>r"\d{2,5}",
        "int"=>r"\d{1,6}",
        "ext"=>"mov|mp4|m4v|avi|mkv|webm|png|jpg|jpeg|gif|webp|avif|heic|bmp|tiff|svg|wav|mp3|flac|m4a|ogg|pdf",
        "branch"|"new_branch"|"ref"=>r#"[^\s"']+"#,
        "path"=>r#""[^"]+"|'[^']+'|\S+"#,
        "program"=>r"[A-Za-z][\w.+-]*",
        "url"=>r"https?://\S+|localhost(?::\d+)?(?:/\S*)?|(?:[\w-]+\.)+[a-z]{2,}(?::\d+)?(?:/\S*)?",
        "choice"=>return slot["choices"].as_array().unwrap().iter().map(|s|regex::escape(s.as_str().unwrap())).collect::<Vec<_>>().join("|"),
        "text"=>r#""[^"]+"|'[^']+'|.+"#,
        _=>r"\S+",
    }.into()
}
/// The skill picker asks for one missing value at a time. Give those
/// values the same constraints and types as captures from a phrase.
pub fn input_value(slot: &V, raw: &str) -> Option<V> {
    let value = raw.trim();
    if value.is_empty() || value.chars().any(char::is_control) || slot["type"] == "command" {
        return None;
    }
    if matches!(slot["type"].as_str(), Some("text" | "path")) {
        return Some(value.into());
    }
    let rx = Regex::new(&format!("(?i)^(?P<value>{})$", pattern(slot))).ok()?;
    let parsed = extract(&rx, value, &json!({"value": slot}))?;
    Some(parsed["value"].clone())
}

#[test]
fn prompted_values_follow_slot_types() {
    let parse = |kind, value: &str| input_value(&json!({"type":kind}), value);
    assert_eq!(parse("port", "3000"), Some(json!(3000)));
    assert_eq!(parse("port", "65536"), None);
    assert_eq!(parse("ext", "JPG"), Some(json!("jpg")));
    assert_eq!(parse("ext", "jpg *"), None);
    assert_eq!(parse("program", "git status"), None);
    assert_eq!(parse("command", "ls"), None);
    assert_eq!(parse("path", "a b"), Some(json!("a b")));
}

fn sequence<'a>(tokens: &mut impl Iterator<Item = &'a str>, slots: &V, gap: bool) -> String {
    let mut body = String::new();
    let mut space = gap;
    while let Some(token) = tokens.next() {
        match token {
            ")" | "]" => break,
            "|" => {
                body.push('|');
                space = gap;
            }
            "(" | "[" => {
                body.push_str(&format!("(?:{})", sequence(tokens, slots, space)));
                if token == "[" {
                    body.push('?');
                }
                space = false;
            }
            _ if token.trim().is_empty() => space = true,
            word => {
                if space {
                    body.push(' ');
                }
                if let Some(name) = word.strip_prefix('{').and_then(|v| v.strip_suffix('}')) {
                    body.push_str(&format!("(?P<{name}>{})", pattern(&slots[name])));
                } else {
                    body.push_str(&regex::escape(word));
                }
                space = false;
            }
        }
    }
    body
}
struct Phrase {
    rx: Regex,
    fixed: usize,
}
static PHRASES: LazyLock<Vec<Vec<Phrase>>> = LazyLock::new(|| {
    let token = Regex::new(r"\{[a-z_]+\}|[\[\]()|]|\s+|[^\s\[\](){}|]+").unwrap();
    let blanks = Regex::new(r"\[[^\]]*\]|\{[a-z_]+\}|\|").unwrap();
    SKILLS
        .iter()
        .map(|s| {
            s["phrases"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| {
                    let text = p.as_str().unwrap();
                    let body = sequence(
                        &mut token.find_iter(text).map(|m| m.as_str()),
                        &s["slots"],
                        true,
                    );
                    let fixed = blanks.replace_all(text, " ").split_whitespace().count();
                    Phrase {
                        rx: Regex::new(&format!("(?i)^(?:{body})$")).unwrap(),
                        fixed,
                    }
                })
                .collect()
        })
        .collect()
});
fn extract(rx: &Regex, line: &str, slots: &V) -> Option<V> {
    static VAGUE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^(the|my|all|every|this|that|a|an|some)\b").unwrap());
    let found = rx.captures(line)?;
    let mut out = json!({});
    for name in rx.capture_names().flatten() {
        let Some(m) = found.name(name) else { continue };
        let raw = m.as_str();
        let quoted = raw.len() >= 2
            && raw.starts_with(['\'', '"'])
            && raw.as_bytes().first() == raw.as_bytes().last();
        let v = if quoted { &raw[1..raw.len() - 1] } else { raw };
        out[name] = match slots[name]["type"].as_str().unwrap_or("text") {
            "port" => {
                let n = v.parse::<u16>().ok()?;
                if n == 0 {
                    return None;
                };
                n.into()
            }
            "int" => v.parse::<u32>().ok()?.into(),
            "text" if !quoted && VAGUE.is_match(v) => return None,
            "path"
                if !quoted && crate::input::words("prose").any(|w| v.eq_ignore_ascii_case(w)) =>
            {
                return None;
            }
            "ext" | "choice" => v.to_lowercase().into(),
            _ => v.into(),
        };
    }
    Some(out)
}
fn clean_request(line: &str) -> String {
    static START: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(?:(?:please|hey|hi|ok|okay|burl|just|now)[, ]+|(?:can|could|would|will) you (?:please )?|(?:i want to|i need to|i'd like to|help me|let's) )+").unwrap()
    });
    static END: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:[ ,]+(?:please|for me|thanks|thank you|now|again))*[ .!?]*$").unwrap()
    });
    let text = line
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace(", ", " ");
    END.replace(&START.replace(&text, ""), "").into_owned()
}

/// Repair owns a separate approval loop. It is never a model-selectable skill.
pub fn repair_request(line: &str) -> bool {
    static TESTS: LazyLock<V> = LazyLock::new(|| data(include_str!("../../../rules/tests.toml")));
    let line = clean_request(line);
    TESTS["repair_requests"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| line.eq_ignore_ascii_case(p.as_str().unwrap()))
}

pub fn match_request(line: &str) -> Option<V> {
    let line = format!(" {}", clean_request(line));
    let mut best = None;
    let mut tie = false;
    for (s, phrases) in SKILLS.iter().zip(PHRASES.iter()) {
        for p in phrases {
            let Some(got) = extract(&p.rx, &line, &s["slots"]) else {
                continue;
            };
            let len = got
                .as_object()?
                .values()
                .map(|v| {
                    v.as_str()
                        .map_or_else(|| v.to_string().len(), |v| v.chars().count())
                })
                .sum::<usize>();
            let score = (std::cmp::Reverse(len), p.fixed);
            match &best {
                Some((old, id, _)) if *old == score => tie |= *id != &s["id"],
                Some((old, _, _)) if *old > score => {}
                _ => {
                    best = Some((score, &s["id"], got));
                    tie = false;
                }
            }
        }
    }
    let (_, id, slots) = best?;
    (!tie).then(|| json!({"skill":id,"slots":slots}))
}
fn terms(text: &str) -> BTreeSet<String> {
    static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new("[a-z0-9]+").unwrap());
    static END: LazyLock<Regex> = LazyLock::new(|| Regex::new("(ing|ed|es|s)$").unwrap());
    let stop =
        "the a an my me this that is are to in on of for from with it i you please can could";
    WORD.find_iter(&text.to_lowercase())
        .map(|m| m.as_str())
        .filter(|w| !stop.split_whitespace().any(|v| v == *w))
        .map(|w| {
            let stem = END.replace(w, "");
            if stem.is_empty() {
                w.into()
            } else {
                stem.into_owned()
            }
        })
        .collect()
}
pub fn shortlist(line: &str) -> Vec<&'static str> {
    static DOCS: LazyLock<BTreeMap<&str, BTreeSet<String>>> = LazyLock::new(|| {
        SKILLS
            .iter()
            .map(|s| {
                let words = terms(&format!("{} {}", s["title"], s["phrases"]));
                (s["id"].as_str().unwrap(), words)
            })
            .collect()
    });
    let query = terms(line);
    let mut scores = Vec::new();
    for (&id, words) in DOCS.iter() {
        let score = words
            .intersection(&query)
            .map(|word| {
                let count = DOCS.values().filter(|d| d.contains(word)).count();
                (DOCS.len() as f64 / count as f64).ln_1p()
            })
            .sum::<f64>();
        if score > 0. {
            scores.push((id, score));
        }
    }
    scores.sort_by(|a, b| b.1.total_cmp(&a.1));
    scores.into_iter().take(5).map(|(id, _)| id).collect()
}
pub static PROJECT: LazyLock<V> =
    LazyLock::new(|| data(include_str!("../../../skills/project.toml")));
pub fn project(has: impl Fn(&str) -> bool) -> Option<&'static V> {
    PROJECT["project"]
        .as_array()?
        .iter()
        .find(|item| has(item["file"].as_str().unwrap()))
}
