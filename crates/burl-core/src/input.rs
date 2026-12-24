use regex::Regex;
use std::{collections::BTreeSet, sync::LazyLock};

#[derive(Debug, PartialEq, Eq, Copy, Clone)]
pub enum InputMode {
    Empty,
    Command,
    Hint,
    Request,
    Slash,
}

static RULES: LazyLock<toml::Value> =
    LazyLock::new(|| toml::from_str(include_str!("../../../rules/input.toml")).unwrap());
static ASSIGN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z_]\w*=").unwrap());
static SHELL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(^|\s)--?[A-Za-z]|[|<>;\x60]|&&|\$[\w({]|\*\.|(^|\s)\.{0,2}/|=\S").unwrap()
});
pub(crate) fn words(key: &str) -> impl Iterator<Item = &'static str> {
    RULES[key].as_str().unwrap().split_whitespace()
}

static LITERALS: LazyLock<BTreeSet<String>> = LazyLock::new(|| {
    let mut phrases = BTreeSet::new();
    for source in crate::SKILL_FILES {
        let table: toml::Value = toml::from_str(source).unwrap();
        let entries = table
            .get("command")
            .and_then(|c| c.as_array())
            .map(Vec::as_slice)
            .unwrap_or(std::slice::from_ref(&table));
        for entry in entries {
            for phrase in entry["phrases"].as_array().unwrap() {
                let p = phrase.as_str().unwrap();
                if !p.contains(['{', '[', '(']) {
                    phrases.insert(p.to_lowercase());
                }
            }
        }
    }
    phrases
});

#[derive(Clone, Default, Debug)]
pub struct Programs {
    names: BTreeSet<String>,
    pub shell: String,
    pub parameters: std::collections::BTreeMap<String, String>,
}
impl Programs {
    pub fn slash_commands() -> impl Iterator<Item = &'static str> {
        words("slash")
    }
    /// Build the shared matchers off the UI thread when indexing PATH.
    pub fn prepare() {
        LazyLock::force(&RULES);
        LazyLock::force(&ASSIGN);
        LazyLock::force(&SHELL);
        LazyLock::force(&LITERALS);
    }
    pub fn new() -> Self {
        Self {
            names: words("builtins").map(String::from).collect(),
            ..Default::default()
        }
    }
    pub fn import_shell(&mut self, output: &str) {
        let mut lines = output.lines();
        let Some(shell) = lines.next().filter(|s| s.starts_with("PowerShell ")) else {
            return;
        };
        self.shell = shell.into();
        for line in lines {
            if let Some((name, args)) = line.split_once(' ') {
                self.add(name);
                self.parameters.insert(name.to_lowercase(), args.into());
            } else {
                self.add(line);
            }
        }
    }
    pub fn add(&mut self, name: &str) {
        self.names.insert(name.to_lowercase());
    }
    pub fn contains(&self, name: &str) -> bool {
        self.names.contains(&name.to_lowercase())
    }
    pub fn closest(&self, name: &str) -> Option<&str> {
        let name = name.to_lowercase();
        self.names
            .iter()
            .find(|s| near(name.as_bytes(), s.as_bytes()))
            .map(String::as_str)
    }
    pub fn completions(&self, prefix: &str) -> Vec<String> {
        let prefix = prefix.to_lowercase();
        self.names
            .range(prefix.clone()..)
            .take_while(|s| s.starts_with(&prefix))
            .cloned()
            .collect()
    }
    pub fn classify(&self, line: &str) -> InputMode {
        use InputMode::*;
        let line = line.trim();
        let Some(head) = line.split_whitespace().next() else {
            return Empty;
        };
        if let Some(slash) = head.strip_prefix('/')
            && words("slash").any(|s| s == slash)
        {
            return Slash;
        }
        let mut rest = line.split_whitespace().skip_while(|s| ASSIGN.is_match(s));
        let Some(first) = rest.next() else {
            return Command;
        };
        let first = first.to_lowercase();
        let syntax = SHELL.is_match(line);
        if self.names.contains(&first) {
            let prose = !syntax
                && rest.clone().nth(1).is_some()
                && rest.any(|s| {
                    let word = s.trim_matches(['?', '.', ',', '!']).to_lowercase();
                    words("prose").any(|p| p == word)
                });
            return if prose { Hint } else { Command };
        }
        if first.contains(['/', '\\'])
            || first.starts_with(['$', '&', '(', '.'])
            || [".exe", ".ps1", ".cmd", ".bat", ".sh"]
                .iter()
                .any(|ext| first.ends_with(ext))
        {
            return Command;
        }
        if LITERALS.contains(&line.to_lowercase()) {
            return Request;
        }
        if syntax
            || rest.next().is_none()
            || rest.next().is_none()
                && self
                    .names
                    .iter()
                    .any(|s| near(first.as_bytes(), s.as_bytes()))
        {
            Command
        } else {
            Request
        }
    }
}

fn near(a: &[u8], b: &[u8]) -> bool {
    let (a, b) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    if a.len() < 3 || b.len() - a.len() > 1 {
        return false;
    }
    let n = a.iter().zip(b).take_while(|(a, b)| a == b).count();
    if a.len() != b.len() {
        return a[n..] == b[n + 1..];
    }
    n < a.len()
        && (a[n + 1..] == b[n + 1..]
            || (n + 1 < a.len()
                && a[n] == b[n + 1]
                && a[n + 1] == b[n]
                && a[n + 2..] == b[n + 2..]))
}

#[cfg(test)]
#[test]
fn classify_fixtures() {
    let mut programs = Programs::new();
    for line in ["Write-Host hello", "get-childitem ."] {
        assert_eq!(programs.classify(line), InputMode::Command);
    }
    for p in "git ls cd pnpm npm node cargo docker find kill make sort who echo cat grep du df python3 rm ffmpeg magick".split_whitespace() { programs.add(p); }
    for case in include_str!("../../../fixtures/classify.jsonl").lines() {
        let case: serde_json::Value = serde_json::from_str(case).unwrap();
        let line = case["line"].as_str().unwrap();
        assert_eq!(
            format!("{:?}", programs.classify(line)).to_lowercase(),
            case["expect"],
            "{line}"
        );
    }
}
