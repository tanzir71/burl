//! Risk is computed from parsed commands. A higher level or an extra
//! permission on any nested node is retained by its parent.
use regex::{Captures, Regex};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::LazyLock,
};
use tree_sitter::{Node, Parser};

static RULES: LazyLock<Value> = LazyLock::new(|| {
    serde_json::to_value(
        toml::from_str::<toml::Value>(include_str!("../../../rules/risk.toml")).unwrap(),
    )
    .unwrap()
});
fn list(v: &Value) -> impl Iterator<Item = &str> {
    v.as_array().into_iter().flatten().filter_map(Value::as_str)
}
fn has(v: &Value, s: &str) -> bool {
    list(v).any(|n| n == s)
}
pub(crate) fn indirect(name: &str) -> bool {
    ["interpreters", "wrappers"]
        .iter()
        .any(|k| has(&RULES[*k], name))
}
fn syntax(k: &str, s: &str) -> bool {
    has(&RULES["syntax"][k], s)
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    #[default]
    R,
    C,
    H,
    X,
}
impl Level {
    pub fn parse(name: &str) -> Self {
        match name {
            "R" => Self::R,
            "C" => Self::C,
            "X" => Self::X,
            _ => Self::H,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::R => "Reads only",
            Self::C => "Changes files",
            Self::H => "Hard to undo",
            Self::X => "Refused",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Risk {
    pub level: Level,
    pub network: bool,
    pub admin: bool,
    pub invalid: bool,
    pub hidden_errors: bool,
}
impl Risk {
    pub fn declared(rule: &Value) -> Self {
        let name = rule["level"]
            .as_str()
            .or_else(|| rule["risk"].as_str())
            .unwrap_or("H");
        Self {
            level: Level::parse(name),
            network: has(&rule["add"], "N") || has(&rule["flags"], "N"),
            admin: has(&rule["add"], "P") || has(&rule["flags"], "P"),
            ..Self::default()
        }
    }
    pub fn raise(&mut self, other: Risk) {
        self.level = self.level.max(other.level);
        self.network |= other.network;
        self.admin |= other.admin;
        self.invalid |= other.invalid;
        self.hidden_errors |= other.hidden_errors;
    }
    pub fn blocked(self) -> bool {
        self.level == Level::X || self.invalid || (self.level >= Level::H && self.hidden_errors)
    }
    fn invalid() -> Self {
        Self {
            level: Level::H,
            invalid: true,
            ..Self::default()
        }
    }
}
pub struct Gate<'a> {
    pub pwsh: bool,
    pub cwd: &'a str,
    pub home: &'a str,
    pub env: BTreeMap<String, String>,
    pub exists: BTreeSet<String>,
}
impl<'a> Gate<'a> {
    pub fn new(pwsh: bool, cwd: &'a str, home: &'a str) -> Self {
        Self {
            pwsh,
            cwd,
            home,
            env: BTreeMap::new(),
            exists: BTreeSet::new(),
        }
    }
    pub fn check(&self, line: &str) -> Risk {
        self.parse(line, 0)
    }
    // Used only to invalidate recall when an executable changes. The
    // command must still go through check() again on every run.
    pub fn programs(&self, line: &str) -> Option<BTreeSet<String>> {
        let mut parser = Parser::new();
        let lang = if self.pwsh {
            tree_sitter_powershell::LANGUAGE
        } else {
            tree_sitter_bash::LANGUAGE
        };
        parser.set_language(&lang.into()).ok()?;
        let tree = parser.parse(line, None)?;
        let root = tree.root_node();
        if root.has_error() {
            return None;
        }
        let mut names = BTreeSet::new();
        let mut nodes = vec![root];
        while let Some(node) = nodes.pop() {
            if node.kind() == "command" {
                let args = arguments(node, line, self.pwsh);
                let name = self.name(args.first()?);
                if !name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-._+".contains(&c))
                {
                    return None;
                }
                names.insert(name);
            }
            nodes.extend(node.named_children(&mut node.walk()));
        }
        Some(names)
    }
    fn parse(&self, line: &str, depth: usize) -> Risk {
        if depth > 24 || line.len() > 262144 || line.contains('\0') {
            return Risk::invalid();
        }
        let mut parser = Parser::new();
        let lang = if self.pwsh {
            tree_sitter_powershell::LANGUAGE
        } else {
            tree_sitter_bash::LANGUAGE
        };
        parser.set_language(&lang.into()).expect("shipped grammar");
        let Some(tree) = parser.parse(line, None) else {
            return Risk::invalid();
        };
        let root = tree.root_node();
        let mut result = if root.has_error() {
            Risk::invalid()
        } else {
            Risk::default()
        };
        let mut in_pipeline = BTreeMap::new();
        let mut found = false;
        let mut visit = vec![root];
        while let Some(node) = visit.pop() {
            match node.kind() {
                "command" => {
                    found = true;
                    result.raise(
                        in_pipeline.remove(&node.id()).unwrap_or_else(|| {
                            self.simple(&arguments(node, line, self.pwsh), depth)
                        }),
                    );
                }
                "file_redirect" | "redirection" => {
                    let text = &line[node.byte_range()];
                    if let Some((stream, target)) = text.split_once('>') {
                        let path = unquote(target.trim_start_matches('>').trim(), self.pwsh);
                        if stream.trim() == "2"
                            || matches!(path.as_str(), "/dev/null" | "NUL" | "$null")
                            || path.starts_with('&')
                        {
                            result.hidden_errors = true;
                        } else {
                            let change = if !target.starts_with('>') && self.exists.contains(&path)
                            {
                                Level::H
                            } else {
                                Level::C
                            };
                            result.level = result.level.max(change);
                        }
                    }
                }
                "pipeline" => {
                    let mut net = false;
                    for child in node.named_children(&mut node.walk()) {
                        if child.kind() != "command" {
                            continue;
                        }
                        let words = arguments(child, line, self.pwsh);
                        let risk = self.simple(&words, depth);
                        in_pipeline.insert(child.id(), risk);
                        if net
                            && words
                                .first()
                                .is_some_and(|s| has(&RULES["interpreters"], &self.name(s)))
                        {
                            result.level = result.level.max(Level::H);
                            result.network = true;
                        }
                        net |= risk.network;
                    }
                }
                _ => {}
            }
            visit.extend(node.named_children(&mut node.walk()));
        }
        if !found {
            result.level = result.level.max(Level::H);
        }
        result
    }
    pub fn name(&self, raw: &str) -> String {
        let mut name = if self.pwsh {
            raw.to_lowercase()
        } else {
            raw.into()
        };
        if !["./", "../", ".\\", "..\\"]
            .iter()
            .any(|p| name.starts_with(p))
        {
            name = name.rsplit(['\\', '/']).next().unwrap().into();
        }
        if self.pwsh {
            if let Some(base) = name.strip_suffix(".exe") {
                name = base.into();
            } else if let Some(alias) = RULES["aliases"][&name].as_str() {
                name = alias.into();
            }
        }
        name
    }
    fn simple(&self, words: &[String], depth: usize) -> Risk {
        if depth > 24 || words.is_empty() {
            return Risk::invalid();
        }
        let name = self.name(&words[0]);
        let mut args = &words[1..];
        if has(&RULES["wrappers"], &name) {
            let admin = has(&RULES["admin_wrappers"], &name);
            while let Some(a) = args.first() {
                let assignment = a
                    .split_once('=')
                    .is_some_and(|(k, _)| k.chars().all(|c| c.is_alphanumeric() || c == '_'));
                if !(a.starts_with('-')
                    || assignment
                    || syntax("timed", &name) && a.starts_with(|c: char| c.is_ascii_digit()))
                {
                    break;
                }
                args = &args[if syntax("wrapper_values", a) && args.len() > 1 {
                    2
                } else {
                    1
                }..];
            }
            let mut risk = if args.is_empty() {
                Risk {
                    level: if admin { Level::C } else { Level::R },
                    ..Risk::default()
                }
            } else {
                self.simple(args, depth + 1)
            };
            risk.admin |= admin;
            return risk;
        }
        if args.len() == 1 && syntax("help", &args[0]) {
            return Risk::default();
        }
        if syntax("shells", &name)
            && let Some(pair) = args
                .windows(2)
                .find(|p| syntax("shell_flags", &p[0].to_ascii_lowercase()))
        {
            let ps = syntax("powershell", &name);
            if ps == self.pwsh {
                return self.parse(&pair[1], depth + 1);
            }
            let nested = Self {
                pwsh: ps,
                cwd: self.cwd,
                home: self.home,
                env: self.env.clone(),
                exists: self.exists.clone(),
            };
            return nested.parse(&pair[1], depth + 1);
        }
        let cmd = Command::new(&name, args, self.pwsh);
        let best = RULES["rule"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .filter_map(|(i, r)| {
                let mut score = cmd.specificity(r)?;
                if r["if_flags"].is_array() {
                    if !list(&r["if_flags"]).any(|f| cmd.at(f).is_some()) {
                        return None;
                    }
                    score += 3;
                }
                if r["bare"] == true {
                    if cmd.plain.split_whitespace().count() != 1 {
                        return None;
                    }
                    score += 3;
                }
                Some(((score, has(&r["program"], &name), std::cmp::Reverse(i)), r))
            })
            .max_by_key(|(score, _)| *score)
            .map(|(_, rule)| rule);
        let mut risk = Risk::declared(best.unwrap_or(&Value::Null));
        for up in RULES["raise"].as_array().unwrap() {
            if cmd.specificity(up).is_some() && cmd.raised(up) {
                risk.raise(Risk::declared(up));
            }
        }
        if best.is_some_and(|r| r["targets"] == true)
            && (risk.level >= Level::H
                || syntax("check_source", &name)
                || list(&RULES["syntax"]["recursive"]).any(|f| cmd.at(f).is_some()))
            && self.refused(&name, args)
        {
            risk.level = Level::X;
        }
        if self.pwsh
            && args.iter().enumerate().any(|(i, arg)| {
                let (flag, value) = arg
                    .split_once(':')
                    .unwrap_or((arg, args.get(i + 1).map_or("", String::as_str)));
                (flag.eq_ignore_ascii_case("-ea")
                    || (flag.len() >= 3 && "-erroraction".starts_with(&flag.to_lowercase())))
                    && value.eq_ignore_ascii_case("SilentlyContinue")
            })
        {
            risk.hidden_errors = true;
        }
        risk
    }
    fn refused(&self, name: &str, args: &[String]) -> bool {
        let mut targets = Vec::new();
        let mut skip = false;
        let mut end = false;
        for a in args {
            if skip {
                skip = false;
                continue;
            }
            if a == "--" {
                end = true;
                continue;
            }
            if !end && a.starts_with('-') && a.len() > 1 {
                skip = syntax("target_options", &a.to_lowercase());
                if self.pwsh
                    && let Some((_, t)) = a.split_once(':')
                {
                    targets.push(t);
                }
            } else {
                targets.push(a.as_str());
            }
        }
        if syntax("target_skip_first", name) && !targets.is_empty() {
            targets.remove(0);
        }
        if syntax("move_source", name) && targets.len() > 1 {
            targets.pop();
        }
        targets.into_iter().any(|t| self.bad_target(t))
    }
    pub fn bad_target(&self, raw: &str) -> bool {
        static VAR: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(?i)\$env:(\w+)|\$\{(\w+)[^}]*\}|\$(\w+)").unwrap());
        let target = VAR.replace_all(raw, |m: &Captures| {
            let k = m.iter().skip(1).flatten().next().unwrap().as_str();
            self.env
                .get(k)
                .map(String::as_str)
                .unwrap_or_else(|| {
                    if matches!(k.to_ascii_uppercase().as_str(), "HOME" | "USERPROFILE") {
                        self.home
                    } else {
                        ""
                    }
                })
                .to_owned()
        });
        if target.trim().is_empty() || target.contains("$(") || target.contains(['\x01', '\x60']) {
            return true;
        }
        let windows = self.cwd.as_bytes().get(1) == Some(&b':');
        let fold = |s: &str| {
            if windows {
                s.replace('\\', "/").to_lowercase()
            } else {
                s.to_owned()
            }
        };
        let (mut t, cwd, home) = (fold(&target), fold(self.cwd), fold(self.home));
        if t == "~" || t.starts_with("~/") {
            t.replace_range(..1, &home);
        }
        if windows && (t.starts_with("//") || t.contains(',')) {
            return true;
        }
        let star = matches!(t.rsplit('/').next(), Some("*" | ".*" | "{*,.*}"));
        if star {
            t.truncate(t.rfind('/').map_or(0, |i| i + 1));
        }
        let drive = if windows { &cwd[..2] } else { "" };
        let full = if windows && t.as_bytes().get(1) == Some(&b':') {
            t
        } else if t.starts_with('/') {
            format!("{drive}{t}")
        } else {
            format!("{cwd}/{t}")
        };
        let mut parts = Vec::new();
        for part in full[drive.len()..].split('/') {
            match part {
                "." | "" => {}
                ".." => {
                    parts.pop();
                }
                _ => parts.push(part),
            }
        }
        let path = format!("{}/{}", &full[..drive.len()], parts.join("/"));
        let rules = &RULES["refuse"];
        if parts.is_empty() || path == home {
            return true;
        }
        if path == cwd {
            return !star;
        }
        if cwd.starts_with(&format!("{path}/")) {
            return true;
        }
        let protected = list(&rules["system"]).any(|s| {
            let root = fold(s);
            path == root
                || (!list(&rules["exact_only"]).any(|p| fold(p) == root)
                    && path.starts_with(&format!("{root}/")))
        });
        protected
            && !path.starts_with(&format!("{home}/"))
            && !list(&rules["exceptions"]).any(|prefix| path.starts_with(&fold(prefix)))
    }
}
struct Command<'a> {
    name: &'a str,
    args: &'a [String],
    plain: String,
    raw: String,
    pwsh: bool,
}
impl<'a> Command<'a> {
    fn new(name: &'a str, args: &'a [String], pwsh: bool) -> Self {
        let mut plain = vec![];
        let mut it = args.iter();
        while let Some(arg) = it.next() {
            if plain.is_empty() && syntax("prefix_values", arg) {
                it.next();
            } else if arg == "--" || !arg.starts_with('-') {
                plain.push(arg.as_str());
            }
        }
        Self {
            name,
            args,
            plain: plain.join(" "),
            raw: args.join(" "),
            pwsh,
        }
    }
    fn specificity(&self, r: &Value) -> Option<usize> {
        if !list(&r["program"]).any(|p| {
            p == self.name
                || p.strip_suffix('*')
                    .is_some_and(|prefix| self.name.starts_with(prefix))
        }) {
            return None;
        }
        if !r["sub"].is_array() {
            return Some(0);
        }
        list(&r["sub"])
            .filter_map(|s| {
                let hay = if s.starts_with('-') {
                    &self.raw
                } else {
                    &self.plain
                };
                let len = s.split_whitespace().count() * 10;
                if s.contains(" -") {
                    let (sub, flag) = s.split_once(' ')?;
                    (self.plain.split_whitespace().next() == Some(sub)
                        && self.args.iter().any(|a| a == flag))
                    .then_some(len + 5)
                } else {
                    (hay == s || hay.strip_prefix(s).is_some_and(|v| v.starts_with(' ')))
                        .then_some(len)
                }
            })
            .max()
    }
    fn at(&self, flag: &str) -> Option<usize> {
        self.args.iter().enumerate().find_map(|(i, a)| {
            let hit = if self.pwsh && self.name.contains('-') {
                a.starts_with('-')
                    && a.len() > 1
                    && flag
                        .to_lowercase()
                        .starts_with(&a.split(':').next()?.to_lowercase())
            } else if a == flag
                || flag.starts_with("--")
                    && a.strip_prefix(flag).is_some_and(|s| s.starts_with('='))
            {
                true
            } else if let Some(short) = flag.strip_prefix('-').filter(|s| s.len() == 1) {
                (a.starts_with('-') && !a.starts_with("--") && !has(&RULES["long_dash"], self.name)
                    || i == 0 && syntax("dash_optional", self.name))
                    && a.trim_start_matches('-')
                        .chars()
                        .all(|c| c.is_ascii_alphabetic())
                    && a.contains(short)
            } else {
                false
            };
            hit.then_some(i)
        })
    }
    fn raised(&self, up: &Value) -> bool {
        if list(&up["unless"]).any(|u| self.args.iter().any(|v| v.eq_ignore_ascii_case(u))) {
            return false;
        }
        list(&up["flags"]).any(|f| {
            if f == "*" {
                return true;
            }
            let Some(i) = self.at(f) else { return false };
            let value = self.args[i]
                .split_once(['=', ':'])
                .map(|(_, v)| v)
                .or_else(|| self.args.get(i + 1).map(String::as_str))
                .unwrap_or("");
            !has(&up["unless_value"], value)
                && (!up["values"].is_array()
                    || list(&up["values"]).any(|v| v.eq_ignore_ascii_case(value)))
        })
    }
}

fn arguments(node: Node, line: &str, pwsh: bool) -> Vec<String> {
    let mut args = Vec::new();
    for child in node.named_children(&mut node.walk()) {
        match child.kind() {
            "command_elements" => {
                for token in child.named_children(&mut child.walk()) {
                    if !matches!(
                        token.kind(),
                        "command_argument_sep" | "redirection" | "comment"
                    ) {
                        args.push(unquote(&line[token.byte_range()], pwsh));
                    }
                }
            }
            "command_invokation_operator" | "variable_assignment" | "file_redirect" | "comment" => {
            }
            _ => args.push(unquote(&line[child.byte_range()], pwsh)),
        }
    }
    args
}
fn unquote(raw: &str, pwsh: bool) -> String {
    let mut result = String::new();
    let mut quote = None;
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if Some(c) == quote {
            if pwsh && chars.peek() == Some(&c) {
                chars.next();
                result.push(c);
            } else {
                quote = None;
            }
        } else if quote.is_none() && matches!(c, '\'' | '"') {
            quote = Some(c);
        } else if quote != Some('\'') && c == if pwsh { '\x60' } else { '\\' } {
            if let Some(next) = chars.next() {
                result.push(next);
            }
        } else {
            result.push(c);
        }
    }
    result
}

#[test]
fn everyday_commands_parse_in_their_target_shell() {
    use crate::{catalog, template::Bindings};
    use serde_json::json;
    let mut failures = Vec::new();
    for s in catalog::SKILLS.iter().filter(|s| s["steps"].is_null()) {
        let mut b = Bindings::new(json!({}));
        for key in s["slots"].as_object().into_iter().flatten().map(|(k, _)| k) {
            b.vars[key] = json!("123");
        }
        b.prepare(s, None).unwrap();
        for pwsh in [true, false] {
            let key = if pwsh { "pwsh" } else { "sh" };
            let mode = if pwsh {
                crate::template::Mode::PowerShell
            } else {
                crate::template::Mode::Bash
            };
            let Some(raw) = s["both"].as_str().or_else(|| s[key].as_str()) else {
                continue;
            };
            let line = b.fill(raw, mode).unwrap();
            let risk = Gate::new(pwsh, "/tmp/demo", "/home/demo").check(&line);
            if risk.blocked() {
                failures.push(format!("{key} {} · {risk:?}", s["id"]));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
