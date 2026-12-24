//! Learn a substitution only between known equivalent argv forms. Neither
//! explanatory prose nor a synced swap is shell input.
use crate::{
    answers,
    risk::Gate,
    written::{self, Part},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::LazyLock,
};

#[derive(Deserialize)]
struct Rules {
    choice: Vec<Choice>,
    pub locks: BTreeMap<String, String>,
}
#[derive(Deserialize)]
struct Choice {
    topic: String,
    forms: Vec<String>,
    #[serde(default)]
    tail: bool,
}
static RULES: LazyLock<Rules> =
    LazyLock::new(|| toml::from_str(include_str!("../../../rules/taste.toml")).unwrap());
pub fn locks() -> &'static BTreeMap<String, String> {
    &RULES.locks
}
fn part(gate: &Gate<'_>, line: &str) -> Option<Part> {
    let mut v = written::parse(gate, line).ok()?;
    if v.len() != 1 {
        return None;
    }
    v.pop()
}
fn rest<'a>(p: &'a Part, form: &str, tail: bool) -> Option<&'a [String]> {
    let mut words = form.split_whitespace();
    if words.next()? != p.name {
        return None;
    }
    let mut rest = p.args.as_slice();
    for word in words {
        if word != rest.first()? {
            return None;
        }
        rest = &rest[1..]
    }
    if tail == rest.is_empty() || rest.iter().any(|w| w.starts_with('-')) {
        return None;
    }
    Some(rest)
}
/// History has no recorded offer or exit. It can suggest a known alternative
/// for review, but it never counts as a vote.
pub fn observed(gate: &Gate<'_>, line: &str) -> Option<String> {
    let part = part(gate, line)?;
    RULES
        .choice
        .iter()
        .filter_map(|choice| {
            let first = choice.forms.first()?;
            let actual = choice
                .forms
                .iter()
                .skip(1)
                .find(|form| rest(&part, form, choice.tail).is_some())?;
            Some((actual.len(), format!("{first}>{actual}")))
        })
        .max()
        .map(|(_, swap)| swap)
}
pub fn difference(gate: &Gate<'_>, before: &str, after: &str) -> Option<String> {
    let a = part(gate, before)?;
    let b = part(gate, after)?;
    for f in &RULES.choice {
        for from in &f.forms {
            if let Some(args) = rest(&a, from, f.tail) {
                for to in &f.forms {
                    if to != from && rest(&b, to, f.tail) == Some(args) {
                        return Some(format!("{from}>{to}"));
                    }
                }
            }
        }
    }
    None
}
pub fn topic(swap: &str) -> Option<&'static str> {
    let (a, b) = swap.split_once('>')?;
    RULES
        .choice
        .iter()
        .find(|r| a != b && r.forms.iter().any(|x| x == a) && r.forms.iter().any(|x| x == b))
        .map(|c| c.topic.as_str())
}
pub fn reverse(swap: &str) -> String {
    let (a, b) = swap.split_once('>').unwrap_or_default();
    format!("{b}>{a}")
}
pub fn wording(swap: &str) -> String {
    let (a, b) = swap.split_once('>').unwrap_or_default();
    format!("Prefer {b} over {a}")
}
pub fn substitute(gate: &Gate<'_>, swap: &str, raw: &str, request: &str) -> Option<String> {
    topic(swap)?;
    let (from, to) = swap.split_once('>')?;
    let p = part(gate, raw)?;
    if request
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != '-')
        .any(|w| w == p.name.to_lowercase())
    {
        return None;
    }
    let mut dest = part(gate, to)?;
    for choice in &RULES.choice {
        if !choice.forms.iter().any(|f| f == from) || !choice.forms.iter().any(|f| f == to) {
            continue;
        }
        if let Some(args) = rest(&p, from, choice.tail) {
            dest.args.extend_from_slice(args);
            let out = dest.line(gate.pwsh).ok()?;
            if difference(gate, raw, &out).as_deref() != Some(swap) {
                return None;
            }
            let risk = gate.check(raw);
            let mut updated = gate.check(&out);
            let actual = updated;
            updated.raise(risk);
            return (actual == updated && !updated.blocked()).then_some(out);
        }
    }
    None
}

#[derive(Clone, Copy, Default, Serialize, Deserialize, Debug, PartialEq)]
pub struct Count {
    pub yes: u32,
    pub no: u32,
    pub support: f64,
    pub opposition: f64,
    pub day: u32,
}
impl Count {
    pub fn weighted(self, day: u32) -> (f64, f64) {
        let factor = answers::weight(day.saturating_sub(self.day));
        (self.support * factor, self.opposition * factor)
    }
    fn vote(&mut self, yes: bool, day: u32) {
        let (a, b) = self.weighted(day);
        self.support = a + f64::from(yes);
        self.opposition = b + f64::from(!yes);
        self.yes += u32::from(yes);
        self.no += u32::from(!yes);
        self.day = day;
    }
    fn reversed(self) -> Self {
        Self {
            yes: self.no,
            no: self.yes,
            support: self.opposition,
            opposition: self.support,
            ..self
        }
    }
    fn serial(self) -> (u64, u32, u32) {
        (u64::from(self.yes) + u64::from(self.no), self.day, self.yes)
    }
}
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct Habit {
    pub id: String,
    pub created: u64,
    pub swap: String,
    pub note: String,
    pub global: bool,
    pub counts: BTreeMap<String, Count>,
    /// Selected direction, "each" for a machine-local decision, or empty.
    pub decision: String,
    pub changed: u64,
}
impl Habit {
    pub fn new(id: String, created: u64, swap: &str, global: bool) -> Self {
        Self {
            id,
            created,
            swap: swap.into(),
            note: wording(swap),
            global,
            ..Default::default()
        }
    }
    pub fn vote(&mut self, device: &str, day: u32, yes: bool) {
        self.counts
            .entry(device.to_owned())
            .or_default()
            .vote(yes, day)
    }
    pub fn score(&self, day: u32) -> (f64, &'static str) {
        let (a, b) = self
            .counts
            .values()
            .map(|c| c.weighted(day))
            .fold((0., 0.), |(a, b), (x, y)| (a + x, b + y));
        let (score, status) = answers::score(a, b);
        if !self.decision.is_empty() && self.decision != "each" {
            (score, "active")
        } else {
            (score, status)
        }
    }
    pub fn active(&self, device: &str, day: u32) -> Option<String> {
        if self.decision == "each" {
            let c = self.counts.get(device)?;
            return if c.yes > c.no {
                Some(self.swap.clone())
            } else if c.no > c.yes {
                Some(reverse(&self.swap))
            } else {
                None
            };
        }
        if self.decision == self.swap || self.decision == reverse(&self.swap) {
            return Some(self.decision.clone());
        }
        (self.score(day).1 == "active").then(|| self.swap.clone())
    }
    pub fn totals(&self) -> (u64, u64) {
        self.counts.values().fold((0, 0), |(a, b), c| {
            (a + u64::from(c.yes), b + u64::from(c.no))
        })
    }
    pub fn choose(&mut self, choice: &str, now: u64) {
        if choice == self.swap || choice == reverse(&self.swap) || choice == "each" {
            self.decision = choice.into();
            self.changed = now.max(self.changed.saturating_add(1));
            if choice != "each" {
                self.note = wording(choice)
            }
        }
    }
    fn combine(&mut self, h: &Self) {
        let inverse = h.swap != self.swap;
        let independent = inverse
            && self.id != h.id
            && self.counts.keys().any(|k| !h.counts.contains_key(k))
            && h.counts.keys().any(|k| !self.counts.contains_key(k));
        for (device, count) in &h.counts {
            let next = if inverse { count.reversed() } else { *count };
            match self.counts.get(device) {
                Some(cur) if cur.serial() >= next.serial() => {}
                _ => {
                    self.counts.insert(device.clone(), next);
                }
            }
        }
        let (yes, no) = self.totals();
        if independent && yes.min(no) >= 2 {
            self.decision.clear();
            self.changed = self.changed.max(h.changed).saturating_add(1);
            return;
        }
        if (h.changed, &h.decision, &h.note) > (self.changed, &self.decision, &self.note)
            && (!inverse || h.changed > 0)
        {
            self.changed = h.changed;
            self.decision = h.decision.clone();
            self.note = h.note.clone();
        }
    }
}
#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ledger {
    pub habits: Vec<Habit>,
    pub forgotten: BTreeSet<String>,
}
impl Ledger {
    pub fn ignored(&self, swap: &str) -> bool {
        self.forgotten.contains(swap) || self.forgotten.contains(&reverse(swap))
    }
    pub fn forget(&mut self, id: &str) {
        if let Some(i) = self.habits.iter().position(|h| h.id == id) {
            let h = self.habits.remove(i);
            self.forgotten.extend([h.id, h.swap]);
        }
    }
    /// Merge from oldest to newest. A device contributes its latest pair of
    /// counters once, even when either clone is replayed after a lost push.
    pub fn merge(&mut self, other: &Self) {
        self.forgotten.extend(other.forgotten.iter().cloned());
        let mut all = std::mem::take(&mut self.habits);
        all.extend(other.habits.iter().cloned());
        all.sort_by(|a, b| (a.created, &a.id, &a.swap).cmp(&(b.created, &b.id, &b.swap)));
        for h in all {
            if self.forgotten.contains(&h.id) || self.ignored(&h.swap) {
                continue;
            }
            let duplicate = self
                .habits
                .iter_mut()
                .find(|e| e.swap == h.swap || e.swap == reverse(&h.swap));
            if let Some(e) = duplicate {
                e.combine(&h)
            } else {
                self.habits.push(h)
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn merge_and_forget() {
        let mut h = Habit::new("older".into(), 1, "npm install>pnpm install", true);
        let mut m = Habit::new("second".into(), 2, &h.swap, true);
        for _ in 0..4 {
            h.vote("pc", 12, true)
        }
        for _ in 0..3 {
            m.vote("mac", 12, true)
        }
        let left = Ledger {
            habits: vec![h],
            ..Default::default()
        };
        let right = Ledger {
            habits: vec![m],
            ..Default::default()
        };
        let mut a = left.clone();
        a.merge(&right);
        a.merge(&right);
        let mut b = right.clone();
        b.merge(&left);
        assert_eq!(a, b);
        assert_eq!(a.habits[0].score(12), (0.89, "active"));
        assert_eq!(a.habits[0].score(192).1, "hint");
        let mut reverse_habit = Habit::new("opposite".into(), 3, "pnpm install>npm install", true);
        for _ in 0..2 {
            reverse_habit.vote("wsl", 12, true)
        }
        a.merge(&Ledger {
            habits: vec![reverse_habit],
            ..Default::default()
        });
        assert_eq!(a.habits[0].score(12).1, "conflict");
        assert!(a.habits[0].active("pc", 12).is_none());
        a.forget("older");
        b.merge(&a);
        b.merge(&right);
        assert!(b.habits.is_empty());
    }
    #[test]
    fn independent_explicit_choices_ask_once() {
        let mut one = Habit::new("a".into(), 1, "git status>git status -s", true);
        let mut two = Habit::new("b".into(), 2, &reverse(&one.swap), true);
        for _ in 0..3 {
            one.vote("desktop", 3, true);
            two.vote("laptop", 3, true)
        }
        one.choose(&one.swap.clone(), 3);
        two.choose(&two.swap.clone(), 9);
        one.combine(&two);
        assert_eq!(one.score(3).1, "conflict");
        one.choose("each", 9);
        one.combine(&two);
        assert_eq!(one.active("desktop", 3).unwrap(), one.swap);
        assert_eq!(one.active("laptop", 3).unwrap(), two.swap);
        let gate = Gate::new(false, "", "");
        assert_eq!(
            observed(&gate, "pnpm install").as_deref(),
            Some("npm install>pnpm install")
        );
        assert_eq!(
            observed(&gate, "git status -s").as_deref(),
            Some("git status>git status -s")
        );
        assert!(observed(&gate, "git status -s | cat").is_none());
    }
    #[test]
    fn typed_request_wins() {
        let gate = Gate::new(false, "/work", "/home");
        let swap = "npm i>pnpm add";
        assert_eq!(
            substitute(&gate, swap, "npm i zod", "add zod").as_deref(),
            Some("pnpm add zod")
        );
        assert!(substitute(&gate, swap, "npm i zod", "use npm").is_none());
        assert!(substitute(&gate, "npm i>git push", "npm i zod", "").is_none());
    }
}
