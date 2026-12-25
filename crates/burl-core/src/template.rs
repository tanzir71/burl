use anyhow::{Context, Result, bail, ensure};
use regex::Regex;
use serde_json::{Value as V, json};
use std::{collections::BTreeSet, path::Path, sync::LazyLock};

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Text,
    Bash,
    PowerShell,
}
pub fn quote(text: &str, mode: Mode) -> Result<String> {
    if mode == Mode::Text {
        return Ok(text.into());
    }
    ensure!(
        !text.contains(['\n', '\r', '\0']),
        "A command value cannot contain a line break or NUL"
    );
    if !text.is_empty()
        && !text.starts_with(['-', '@'])
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_./:=+%-".contains(&b))
    {
        return Ok(text.into());
    }
    let escaped = if mode == Mode::PowerShell {
        ensure!(
            !text.contains(['\u{2018}', '\u{2019}', '\u{201a}', '\u{201b}']),
            "Unsupported PowerShell quotation mark"
        );
        text.replace('\'', "''")
    } else {
        text.replace('\'', "'\\''")
    };
    Ok(format!("'{escaped}'"))
}
pub fn text(v: &V) -> String {
    match v {
        V::String(s) => s.clone(),
        V::Null => String::new(),
        V::Array(a) => a.iter().map(text).collect::<Vec<_>>().join(", "),
        _ => v.to_string(),
    }
}
fn holes(s: &str) -> impl Iterator<Item = (std::ops::Range<usize>, &str)> {
    static HOLE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\{[a-z][a-z0-9_]*(?:\.[a-z_]+)?\}").unwrap());
    HOLE.find_iter(s)
        .filter(|m| !s[..m.start()].ends_with(|c: char| c.is_alphanumeric() || "@$%_{".contains(c)))
        .map(|m| (m.range(), &s[m.start() + 1..m.end() - 1]))
}
/// A loop can only revisit earlier, ordinary steps. It cannot nest another
/// loop or trigger cleanup in the middle of the plan.
pub fn repeat_range(earlier: &[V], step: &V) -> Result<std::ops::RangeInclusive<usize>> {
    let first = step["repeat"].as_str().context("Missing repeat target")?;
    let last = step["through"].as_str().unwrap_or(first);
    let find = |id: &str| {
        earlier
            .iter()
            .position(|p| p["id"] == id)
            .with_context(|| format!("Unknown or forward repeat target {id}"))
    };
    let range = find(first)?..=find(last)?;
    ensure!(
        !range.is_empty()
            && earlier[range.clone()]
                .iter()
                .all(|p| p["repeat"].is_null() && p["always"] != true),
        "Reversed, recursive or cleanup step in repeat"
    );
    Ok(range)
}
pub fn validate(skill: &V) -> Result<()> {
    let mut names: BTreeSet<&str> = "item temp picked first files pages downloads trash_name count"
        .split_whitespace()
        .collect();
    if let Some(slots) = skill["slots"].as_object() {
        names.extend(slots.keys().map(String::as_str));
    }
    let steps = skill["steps"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(std::slice::from_ref(skill));
    for (index, s) in steps
        .iter()
        .chain(skill["done"].as_array().into_iter().flatten())
        .chain(
            skill["undo"]
                .as_array()
                .into_iter()
                .flatten()
                .flat_map(|step| {
                    std::iter::once(step).chain(step.get("then").filter(|v| v.is_object()))
                }),
        )
        .enumerate()
    {
        if let Some(key) = s["save"].as_str() {
            names.insert(key);
        }
        if !s["repeat"].is_null() || !s["through"].is_null() {
            repeat_range(&steps[..index.min(steps.len())], s)?;
        }
        let known = |name: &str| {
            let root = name.split('.').next().unwrap();
            names.contains(root) || s["let"].get(root).is_some()
        };
        if let Some(cond) = s["if"].as_str() {
            for expr in cond.split(" and ") {
                ensure!(
                    known(expr.split_whitespace().next().unwrap_or("")),
                    "Unknown condition value in {expr}"
                );
            }
        }
        let fields = [
            "title", "ask", "command", "both", "sh", "pwsh", "url", "text", "source", "target",
            "cwd", "expect", "base", "glob", "undo", "then", "guard", "makes",
        ];
        for v in fields
            .iter()
            .map(|k| &s[*k])
            .chain(s["let"].as_object().into_iter().flat_map(|m| m.values()))
            .chain(s["drop"].as_array().into_iter().flatten())
            .chain(s["backup"].as_array().into_iter().flatten())
        {
            for (_, key) in holes(v.as_str().unwrap_or("")) {
                ensure!(known(key), "Unknown blank {key}");
            }
        }
    }
    Ok(())
}
#[derive(Clone, Debug)]
pub struct Bindings {
    pub vars: V,
    pub attached: V,
    pub local: V,
}
impl Bindings {
    pub fn new(vars: V) -> Self {
        Self {
            vars,
            attached: json!({}),
            local: json!({}),
        }
    }
    pub fn get(&self, key: &str) -> V {
        let (head, field) = key.split_once('.').unwrap_or((key, ""));
        let v = self.local.get(head).unwrap_or(&self.vars[head]);
        if field.is_empty() {
            return v.clone();
        }
        if head == "item"
            && let Some(attr) = self.attached[text(v)].get(field)
        {
            return attr.clone();
        }
        if v.is_object() {
            return v[field].clone();
        }
        let len = v.as_array().map_or(0, Vec::len);
        let name = text(v).replace('\\', "/");
        let path = Path::new(&name);
        let part = match field {
            "count" => return len.into(),
            "rest" => return len.saturating_sub(1).into(),
            "name" => path.file_name(),
            "stem" => path.file_stem(),
            "ext" => path.extension(),
            _ => None,
        };
        part.and_then(|v| v.to_str()).unwrap_or_default().into()
    }
    pub fn fill(&self, raw: &str, mode: Mode) -> Result<String> {
        let mut out = String::new();
        let mut from = 0;
        for (range, key) in holes(raw) {
            let v = self.get(key);
            ensure!(!v.is_null(), "Missing value for {key}");
            if mode != Mode::Text {
                ensure!(
                    !v.is_array() && !v.is_object(),
                    "Expected one argument for {key}"
                );
            }
            out.push_str(&raw[from..range.start]);
            out.push_str(&quote(&text(&v), mode)?);
            from = range.end;
        }
        out.push_str(&raw[from..]);
        Ok(out)
    }
    pub fn raw(&self, s: &str) -> Result<String> {
        self.fill(s, Mode::Text)
    }
    pub fn condition(&self, cond: &str) -> Result<bool> {
        for part in cond.split(" and ").filter(|s| !s.is_empty()) {
            let (key, op) = part.split_once(' ').context("Invalid condition")?;
            let val = self.get(key);
            let empty = match &val {
                V::Null => true,
                V::Array(v) => v.is_empty(),
                V::String(v) => v.is_empty(),
                V::Bool(b) => !*b,
                _ => false,
            };
            let ok = if op == "is set" {
                !empty
            } else if op == "is empty" {
                empty
            } else if let Some(rhs) = op.strip_prefix("= ") {
                text(&val) == rhs
            } else if let Some(rhs) = op.strip_prefix("!= ") {
                text(&val) != rhs
            } else {
                bail!("Invalid condition {part}")
            };
            if !ok {
                return Ok(false);
            }
        }
        Ok(true)
    }
    pub fn prepare(&mut self, step: &V, item: Option<&str>) -> Result<()> {
        self.local = json!({"item":item});
        if let Some(locals) = step["let"].as_object() {
            for (k, v) in locals {
                self.local[k] = self.raw(v.as_str().context("Invalid binding")?)?.into();
            }
        }
        Ok(())
    }
    pub fn items(&self, spec: &str) -> Vec<String> {
        let mut items = vec![];
        for key in spec.split(" + ") {
            if let Some(values) = self.vars[key].as_array() {
                for v in values {
                    let name = text(v);
                    if !items.contains(&name) {
                        items.push(name);
                    }
                }
            }
        }
        items
    }
    pub fn lines(&self, step: &V, raw: &str) -> Result<V> {
        let keep = step["keep"].as_str().map(Regex::new).transpose()?;
        let mut drop = BTreeSet::new();
        for key in step["drop"].as_array().into_iter().flatten() {
            let v = self.get(key.as_str().unwrap().trim_matches(['{', '}']));
            if let Some(a) = v.as_array() {
                drop.extend(a.iter().map(text));
            } else {
                drop.insert(text(&v));
            }
        }
        let mut values = vec![];
        for line in raw.lines().map(str::trim).filter(|s| !s.is_empty()) {
            let val = if let Some(rx) = &keep {
                let Some(m) = rx.captures(line) else { continue };
                m.get(1).map_or(line, |v| v.as_str())
            } else {
                line
            };
            if !drop.contains(val) {
                values.push(val.to_owned());
            }
        }
        Ok(json!(values))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shipped_names() {
        for s in crate::catalog::SKILLS.iter() {
            validate(s).unwrap_or_else(|e| panic!("{} {e}", s["id"]));
        }
        assert!(validate(&json!({"both":"ls {missing}"})).is_err());
    }
    #[test]
    fn repeat_requires_an_earlier_non_recursive_range() {
        let mut plan = json!({"steps":[{"id":"a"},{"id":"b"},{"id":"c"},
            {"id":"again","repeat":"a","through":"c"}]});
        validate(&plan).unwrap();
        for middle in [
            json!({"id":"b","always":true}),
            json!({"id":"b","repeat":"a"}),
        ] {
            plan["steps"][1] = middle;
            assert!(validate(&plan).is_err());
        }
        for step in [
            json!({"repeat":"c","through":"a"}),
            json!({"through":"a"}),
            json!({"repeat":"a","through":"c"}),
            json!({"repeat":"c"}),
        ] {
            assert!(validate(&json!({"steps":[{"id":"a"},step,{"id":"c"}]})).is_err());
        }
    }
    #[test]
    fn templates() {
        let mut b = Bindings::new(json!({"value":"a'b; $env:PATH","files":["z","y"]}));
        b.prepare(
            &json!({"let":{"out":"converted/{item.stem}.webp"}}),
            Some("one two.png"),
        )
        .unwrap();
        assert_eq!(
            b.raw("{out} {files.rest} @{x} {{.x}} %{x}").unwrap(),
            "converted/one two.webp 1 @{x} {{.x}} %{x}"
        );
        assert!(
            b.condition("files is set and other is empty and item != z")
                .unwrap()
        );
        assert_eq!(
            b.fill("{value}", Mode::PowerShell).unwrap(),
            "'a''b; $env:PATH'"
        );
        assert_eq!(
            b.fill("{value}", Mode::Bash).unwrap(),
            "'a'\\''b; $env:PATH'"
        );
        assert!(quote("first\nsecond", Mode::Bash).is_err());
    }
}
