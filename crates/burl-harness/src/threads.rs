//! The thread list has a stable identity independent of sort order and GPUI.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{SystemTime, UNIX_EPOCH};

pub type Id = u64;
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub enum Axis {
    Right,
    Down,
}
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum Tree {
    Pane(Id),
    Split(Axis, Box<Tree>, Box<Tree>),
}
impl Tree {
    pub fn split(&mut self, at: Id, new: Id, axis: Axis) -> bool {
        match self {
            Self::Pane(id) if *id == at => {
                *self = Self::Split(axis, Box::new(Self::Pane(at)), Box::new(Self::Pane(new)));
                true
            }
            Self::Split(_, a, b) => a.split(at, new, axis) || b.split(at, new, axis),
            _ => false,
        }
    }
    pub fn remove(&mut self, id: Id) {
        if let Self::Split(_, a, b) = self {
            if **a == Self::Pane(id) {
                *self = (**b).clone();
            } else if **b == Self::Pane(id) {
                *self = (**a).clone();
            } else {
                a.remove(id);
                b.remove(id);
            }
        }
    }
    pub fn layout(&self, r: Area, out: &mut Vec<(Id, Area)>) {
        match self {
            Self::Pane(id) => out.push((*id, r)),
            Self::Split(axis, a, b) => {
                let (mut first, mut second) = (r, r);
                match axis {
                    Axis::Right => {
                        first.w = (r.w * 0.6).round();
                        second.x += first.w + 1.;
                        second.w = (r.w - first.w - 1.).max(1.);
                    }
                    Axis::Down => {
                        first.h = (r.h * 0.5).round();
                        second.y += first.h + 1.;
                        second.h = (r.h - first.h - 1.).max(1.);
                    }
                }
                a.layout(first, out);
                b.layout(second, out);
            }
        }
    }
    pub fn neighbor(&self, id: Id, key: &str) -> Option<Id> {
        let mut rects = vec![];
        self.layout(
            Area {
                x: 0.,
                y: 0.,
                w: 4096.,
                h: 4096.,
            },
            &mut rects,
        );
        let origin = rects.iter().find(|(n, _)| *n == id)?.1;
        let project = |r: Area| match key {
            "right" => (r.x, r.y, r.w, r.h),
            "left" => (-r.x - r.w, r.y, r.w, r.h),
            "down" => (r.y, r.x, r.h, r.w),
            _ => (-r.y - r.h, r.x, r.h, r.w),
        };
        let (x, y, w, h) = project(origin);
        rects
            .iter()
            .filter_map(|(n, r)| {
                let (u, v, _, k) = project(*r);
                (u >= x + w && v < y + h && v + k > y)
                    .then_some((*n, (u - x - w, (v + k * 0.5 - y - h * 0.5).abs())))
            })
            .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap())
            .map(|(n, _)| n)
    }
}

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
pub struct Pane {
    pub id: Id,
    pub folder: String,
    pub branch: String,
    pub last: String,
    pub exit: Option<i32>,
    pub bookmarks: Vec<usize>,
    pub folded: Vec<usize>,
    #[serde(skip)]
    pub running: Option<String>,
}
impl Pane {
    fn new(id: Id, folder: String) -> Self {
        Self {
            id,
            folder,
            ..Self::default()
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Thread {
    pub id: Id,
    #[serde(default)]
    pub tab_group: String,
    pub title: String,
    pub named: bool,
    pub updated: u64,
    pub pinned: bool,
    pub archived: Option<u64>,
    pub snooze: u64,
    pub stopped: Option<String>,
    pub tree: Tree,
    pub panes: Vec<Pane>,
    pub focus: Id,
    #[serde(skip)]
    pub question: Option<String>,
}
#[derive(Debug, PartialOrd, Ord, PartialEq, Eq, Clone, Copy)]
pub enum Group {
    Needs,
    Stopped,
    Open,
    Running,
    Done,
}
impl Thread {
    pub fn focused(&self) -> &Pane {
        self.panes.iter().find(|p| p.id == self.focus).unwrap()
    }
    pub fn busy(&self) -> bool {
        self.panes.iter().any(|p| p.running.is_some())
    }
    pub fn group(&self, active: Id) -> Group {
        if self.question.is_some() {
            Group::Needs
        } else if self.archived.is_some() {
            Group::Done
        } else if self.stopped.is_some() {
            Group::Stopped
        } else if self.id != active && self.busy() {
            Group::Running
        } else {
            Group::Open
        }
    }
    pub fn name_from(&mut self, cmd: &str) {
        let cmd = cmd.trim();
        let Some(first) = cmd.split_whitespace().next() else {
            return;
        };
        if !self.named && !matches!(first.to_ascii_lowercase().as_str(), "cd" | "ls") {
            self.title = cmd.lines().next().unwrap().chars().take(120).collect();
            self.named = true;
        }
    }
    pub fn rename(&mut self, title: &str) {
        if !title.trim().is_empty() {
            self.title = title.trim().into();
            self.named = true;
        }
    }
    pub fn project(&self) -> String {
        let path = &self.focused().folder;
        std::path::Path::new(path)
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.clone())
    }
    pub fn matches(&self, needle: &str) -> bool {
        self.title.to_lowercase().contains(needle)
            || self.tab_group.to_lowercase().contains(needle)
            || self.panes.iter().any(|p| {
                [&p.folder, &p.branch, &p.last]
                    .iter()
                    .any(|v| v.to_lowercase().contains(needle))
            })
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Book {
    pub list: Vec<Thread>,
    pub active: Id,
    pub hide_list: bool,
    #[serde(default)]
    pub zoom_steps: i8,
    pub running_open: bool,
    pub done_open: bool,
    #[serde(default)]
    pub folded_groups: BTreeSet<String>,
    next: Id,
}
impl Book {
    fn id(&mut self) -> Id {
        self.next += 1;
        self.next
    }
    pub fn thread(&self, id: Id) -> &Thread {
        self.list.iter().find(|t| t.id == id).unwrap()
    }
    pub fn thread_mut(&mut self, id: Id) -> &mut Thread {
        self.list.iter_mut().find(|t| t.id == id).unwrap()
    }
    pub fn current(&self) -> &Thread {
        self.thread(self.active)
    }
    pub fn new_thread(&mut self, folder: String) -> Id {
        let id = self.id();
        self.list.push(Thread {
            id,
            tab_group: String::new(),
            title: "New thread".into(),
            named: false,
            updated: now(),
            pinned: false,
            archived: None,
            snooze: 0,
            stopped: None,
            tree: Tree::Pane(id),
            panes: vec![Pane::new(id, folder)],
            focus: id,
            question: None,
        });
        self.active = id;
        id
    }
    pub fn new_in_group(&mut self, folder: String) -> Id {
        let group = self.current().tab_group.clone();
        let id = self.new_thread(folder);
        self.set_group(id, &group);
        id
    }

    pub fn groups(&self) -> BTreeMap<&str, Id> {
        self.list
            .iter()
            .filter(|t| !t.tab_group.is_empty())
            .map(|t| (t.tab_group.as_str(), t.id))
            .collect()
    }

    pub fn set_group(&mut self, id: Id, name: &str) {
        let name = self.group_name(name);
        self.folded_groups.remove(&name);
        let old = std::mem::replace(&mut self.thread_mut(id).tab_group, name);
        if !self.list.iter().any(|t| t.tab_group == old) {
            self.folded_groups.remove(&old);
        }
    }

    fn group_name(&self, name: &str) -> String {
        let clean = name.split_whitespace().collect::<Vec<_>>().join(" ");
        let name = clean
            .chars()
            .filter(|c| !c.is_control())
            .take(48)
            .collect::<String>();
        self.list
            .iter()
            .find(|t| t.tab_group.eq_ignore_ascii_case(&name))
            .map_or(name, |t| t.tab_group.clone())
    }

    pub fn rename_group(&mut self, id: Id, name: &str) {
        let old = self.thread(id).tab_group.clone();
        let name = self.group_name(name);
        if old.is_empty() || name.is_empty() {
            return;
        }
        for thread in &mut self.list {
            if thread.tab_group == old {
                thread.tab_group.clone_from(&name)
            }
        }
        self.folded_groups.remove(&old);
        self.folded_groups.remove(&name);
    }

    pub fn toggle_group(&mut self, id: Id) {
        let name = self.thread(id).tab_group.clone();
        if !name.is_empty() && !self.folded_groups.remove(&name) {
            self.folded_groups.insert(name);
        }
    }
    pub fn split(&mut self, axis: Axis) -> Id {
        let id = self.id();
        let t = self.thread_mut(self.active);
        let folder = t.focused().folder.clone();
        assert!(t.tree.split(t.focus, id, axis));
        t.panes.push(Pane::new(id, folder));
        t.focus = id;
        id
    }
    pub fn open(&mut self, id: Id) {
        let t = self.thread_mut(id);
        t.archived = None;
        t.snooze = 0;
        t.stopped = None;
        t.updated = now();
        let group = t.tab_group.clone();
        self.folded_groups.remove(&group);
        self.active = id;
    }
    pub fn order(&self, query: &str) -> Vec<Id> {
        let q = query.trim().to_lowercase();
        let at = now();
        let mut items = self
            .list
            .iter()
            .filter(|t| {
                (t.snooze <= at || t.question.is_some() || !q.is_empty())
                    && (q.is_empty() || t.matches(&q))
            })
            .collect::<Vec<_>>();
        items.sort_by_key(|t| {
            (
                t.group(self.active),
                !t.pinned,
                std::cmp::Reverse(t.archived.unwrap_or(t.id)),
                std::cmp::Reverse(t.id),
            )
        });
        if !items.iter().any(|t| !t.tab_group.is_empty()) {
            return items.into_iter().map(|t| t.id).collect();
        }
        // Only group open rows. A pending answer or a failure always rises
        // above the named groups, even when the group is folded.
        let mut groups = BTreeMap::new();
        let mut rows = Vec::<Vec<Id>>::new();
        for t in items {
            let index = if t.group(self.active) == Group::Open && !t.tab_group.is_empty() {
                *groups.entry(t.tab_group.as_str()).or_insert(rows.len())
            } else {
                rows.len()
            };
            if index == rows.len() {
                rows.push(Vec::new());
            }
            rows[index].push(t.id);
        }
        rows.into_iter().flatten().collect()
    }
    pub fn visible(&self) -> Vec<Id> {
        self.order("")
            .into_iter()
            .filter(|id| self.thread(*id).archived.is_none())
            .collect()
    }
    pub fn away(&mut self, id: Id, until: Option<u64>) {
        let folder = self.thread(id).focused().folder.clone();
        let last = self
            .last_archived()
            .and_then(|n| self.thread(n).archived)
            .unwrap_or_default();
        let t = self.thread_mut(id);
        if let Some(until) = until {
            t.snooze = until;
        } else {
            t.archived = Some(now().max(last.saturating_add(1)));
            t.stopped = None;
            t.question = None;
            for pane in &mut t.panes {
                pane.running = None;
            }
        }
        if self.active == id {
            if let Some(other) = self.visible().first() {
                self.open(*other)
            } else {
                self.new_thread(folder);
            }
        }
    }
    pub fn last_archived(&self) -> Option<Id> {
        self.list
            .iter()
            .filter(|t| t.archived.is_some())
            .max_by_key(|t| (t.archived, t.id))
            .map(|t| t.id)
    }
    pub fn archive_idle(&mut self) {
        let at = now();
        for t in &mut self.list {
            if self.active != t.id
                && !t.pinned
                && t.group(self.active) == Group::Open
                && t.snooze <= at
                && at.saturating_sub(t.updated) >= 7 * 86400
            {
                t.archived = Some(at);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn named_groups_keep_priority_search_and_archive_state() {
        let mut b = Book::default();
        let a = b.new_thread("first".into());
        b.set_group(a, "  Web   Tools ");
        let other = b.new_thread("second".into());
        let c = b.new_thread("third".into());
        b.set_group(c, "web tools");
        assert_eq!(b.order(""), [c, a, other]);
        b.toggle_group(c);
        let mut b: Book = serde_json::from_str(&serde_json::to_string(&b).unwrap()).unwrap();
        assert!(b.folded_groups.contains("Web Tools"));
        assert_eq!(b.order("tools"), [c, a]);
        b.thread_mut(a).question = Some("Approve?".into());
        b.thread_mut(other).stopped = Some("Failed".into());
        assert_eq!(b.order(""), [a, other, c]);
        b.thread_mut(a).question = None;
        b.open(a);
        assert!(b.folded_groups.is_empty());
        let d = b.new_in_group("fourth".into());
        b.away(c, None);
        b.rename_group(a, "Services");
        for id in [a, c, d] {
            assert_eq!(b.thread(id).tab_group, "Services");
        }
        b.open(c);
        b.set_group(c, "");
        assert_eq!(b.order("services"), [d, a]);
        assert!(b.thread(c).tab_group.is_empty());
    }
    #[test]
    fn pre_group_books_still_load() {
        let mut b = Book::default();
        b.new_thread("old".into());
        let mut previous = serde_json::to_value(b).unwrap();
        previous.as_object_mut().unwrap().remove("folded_groups");
        previous["list"][0]
            .as_object_mut()
            .unwrap()
            .remove("tab_group");
        let b: Book = serde_json::from_value(previous).unwrap();
        assert!(b.current().tab_group.is_empty() && b.groups().is_empty());
    }
    #[test]
    fn priorities_and_titles() {
        let mut b = Book::default();
        for _ in 0..6 {
            b.new_thread("project".into());
        }
        b.thread_mut(1).question = Some("Continue?".into());
        b.thread_mut(2).stopped = Some("exit 2".into());
        b.thread_mut(3).panes[0].running = Some("dev".into());
        b.away(4, None);
        assert_eq!(b.order(""), [1, 2, 6, 5, 3, 4]);
        b.away(5, Some(now() + 300));
        assert!(!b.order("").contains(&5));
        let t = b.thread_mut(5);
        t.name_from("cd ..");
        t.name_from("ls -l");
        t.name_from("git status");
        t.name_from("git log");
        assert_eq!(t.title, "git status");
        t.rename("First");
        t.name_from("more");
        t.question = Some("allow?".into());
        assert_eq!(b.order("first"), [5]);
        assert!(b.order("").contains(&5));
    }
    #[test]
    fn pinned_idle_threads_and_quick_archive() {
        let mut b = Book::default();
        for i in 0..5 {
            let id = b.new_thread(format!("project-{i}"));
            b.thread_mut(id).updated = now() - 8 * 86400;
        }
        b.thread_mut(2).pinned = true;
        b.thread_mut(3).panes[0].running = Some("server".into());
        b.thread_mut(4).stopped = Some("exit 1".into());
        b.archive_idle();
        assert_eq!(b.visible(), [4, 2, 5, 3]);
        b.away(5, None);
        b.away(2, None);
        assert_eq!(b.last_archived(), Some(2));
        assert_eq!(b.order("PROJECT-1"), [2]);
        b.open(2);
        assert!(b.current().pinned);
        assert_eq!(b.last_archived(), Some(5));
    }
    #[test]
    fn navigate_nested_splits() {
        let mut b = Book::default();
        let a = b.new_thread("work".into());
        let right = b.split(Axis::Right);
        let below = b.split(Axis::Down);
        let tree = &b.current().tree;
        assert_eq!(tree.neighbor(right, "down"), Some(below));
        assert_eq!(tree.neighbor(below, "left"), Some(a));
        assert_eq!(tree.neighbor(a, "right"), Some(right));
        assert_eq!(tree.neighbor(a, "up"), None);
    }
}
