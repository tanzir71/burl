use super::*;
use sysinfo::Disks;

pub(super) struct Candidate {
    data: V,
    label: String,
    target: String,
    bytes: u64,
    picked: bool,
    #[cfg(any(windows, target_os = "linux"))]
    trash: Vec<trash::TrashItem>,
}
impl Candidate {
    fn new(data: &V, target: String, bytes: u64) -> Self {
        Self {
            data: data.clone(),
            label: string(data, "title").replace("{count}", "1"),
            target,
            bytes,
            picked: false,
            #[cfg(any(windows, target_os = "linux"))]
            trash: vec![],
        }
    }
}
fn size(n: u64) -> String {
    if n >= 1_000_000_000 {
        format!("{:.1} GB", n as f64 / 1e9)
    } else {
        format!("{:.1} MB", n as f64 / 1e6)
    }
}
fn disk_free(cwd: &Path) -> Result<u64> {
    let disks = Disks::new_with_refreshed_list()?;
    disks
        .iter()
        .filter(|d| cwd.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(|d| d.available_space())
        .context("Cannot measure this drive")
}
fn bytes(path: &Path) -> Result<u64> {
    let mut stack = vec![path.to_owned()];
    let mut total = 0;
    while let Some(p) = stack.pop() {
        let meta = fs::symlink_metadata(&p)?;
        if meta.is_symlink() {
            continue;
        }
        if meta.is_dir() {
            for f in fs::read_dir(p)? {
                stack.push(f?.path());
            }
        } else if meta.is_file() {
            total += meta.len();
        }
    }
    Ok(total)
}
fn docker_size(s: &str) -> u64 {
    let s = s.split_whitespace().next().unwrap_or("");
    let parts = s.trim_end_matches(|c: char| c.is_alphabetic());
    let multiplier = match s[parts.len()..].to_lowercase().as_str() {
        "gb" => 1e9,
        "mb" => 1e6,
        "kb" => 1e3,
        "tb" => 1e12,
        _ => 1.,
    };
    (parts.parse::<f64>().unwrap_or_default() * multiplier) as u64
}

impl Worker {
    pub(super) fn selected_targets(&self) -> String {
        self.candidates
            .iter()
            .filter(|c| c.picked)
            .map(|c| c.target.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }
    pub(super) fn pick(&mut self, s: &V) -> Result<()> {
        let mut choices = vec![];
        let mut keys = vec![];
        let disk = self.recipe["candidates"].is_array();
        if disk {
            self.sheet.free = self.b.vars["free"].as_u64();
        }
        for group in s["groups"].as_array().context("Missing selection group")? {
            let name = string(group, "of");
            let checked = group["checked"] == true;
            if disk {
                for (i, c) in self
                    .candidates
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| c.data["group"] == name)
                {
                    choices.push(Choice {
                        group: text(&group["title"]),
                        label: c.label.clone(),
                        bytes: c.bytes,
                        detail: c.target.clone(),
                        after: self.b.raw(string(&c.data, "after"))?,
                        extra_confirmation: c.data["ask"].is_string(),
                        checked,
                    });
                    keys.push((name, i.to_string()));
                }
            } else {
                for item in self.b.items(name) {
                    choices.push(Choice {
                        group: text(&group["title"]),
                        label: item.clone(),
                        bytes: 0,
                        detail: String::new(),
                        after: String::new(),
                        extra_confirmation: false,
                        checked,
                    });
                    keys.push((name, item));
                }
            }
        }
        ensure!(!choices.is_empty(), "{}", string(s, "if_none"));
        let picked = self
            .ask(Question {
                input: false,
                text: text(&s["title"]),
                target: String::new(),
                choices,
                preview: false,
                risk: Risk::default(),
            })?
            .context("Stopped")?;
        ensure!(!picked.is_empty(), "Nothing selected");
        if disk {
            for i in picked {
                self.candidates[keys[i].1.parse::<usize>()?].picked = true;
            }
            let bytes = self
                .candidates
                .iter()
                .filter(|c| c.picked)
                .map(|c| c.bytes)
                .sum::<u64>();
            self.b.vars["picked"] = json!({"size":size(bytes),"bytes":bytes});
        } else {
            for g in s["groups"].as_array().unwrap() {
                let name = string(g, "of");
                self.b.vars[name] = V::Array(
                    keys.iter()
                        .enumerate()
                        .filter(|(i, (k, _))| picked.contains(i) && *k == name)
                        .map(|(_, (_, v))| V::String(v.clone()))
                        .collect(),
                );
            }
        }
        Ok(())
    }
    pub(super) fn space_up(&self, s: &V) -> Result<bool> {
        let before = self.b.vars["free"]
            .as_u64()
            .context("Unknown initial free space")?;
        let expected = self.b.vars["picked"]["bytes"]
            .as_u64()
            .context("No selection")?;
        let minimum = expected as f64 * (1. - s["tolerance"].as_f64().unwrap_or(0.));
        let start = Instant::now();
        loop {
            let delta = disk_free(&self.cwd)?.saturating_sub(before);
            if delta > 0 && delta as f64 >= minimum {
                return Ok(true);
            }
            ensure!(
                start.elapsed() < Duration::from_secs(4),
                "Expected about {} more space. Measured {}.",
                size(expected),
                size(delta)
            );
            thread::sleep(Duration::from_millis(350));
        }
    }
    fn safe_path(&self, path: &Path) -> Result<()> {
        ensure!(
            path.is_absolute() && !path.is_symlink(),
            "Refused an unresolved path"
        );
        let canonical = path.canonicalize()?;
        let resolved = canonical.to_string_lossy();
        let gate = Gate::new(
            cfg!(windows),
            self.cwd.to_str().unwrap_or_default(),
            self.home.to_str().unwrap_or_default(),
        );
        ensure!(
            !gate.bad_target(resolved.trim_start_matches(r"\\?\")),
            "Refused protected target"
        );
        Ok(())
    }
    fn measure(&mut self, c: &V) -> Result<()> {
        if let Some(dir) = c["find"]["under"].as_str() {
            let root = PathBuf::from(self.b.raw(dir)?);
            if root.is_symlink() || !root.is_dir() {
                return Ok(());
            }
            for entry in fs::read_dir(root)?.flatten() {
                self.ready()?;
                let mut path = entry.path();
                if path.is_symlink() {
                    continue;
                }
                if let Some(days) = c["find"]["project_untouched_days"].as_u64() {
                    if !path.is_dir() || path == self.cwd || !path.join("package.json").is_file() {
                        continue;
                    }
                    let age = entry.metadata()?.modified()?.elapsed().unwrap_or_default();
                    if age < Duration::from_secs(days * 86400) {
                        continue;
                    }
                    path.push(string(&c["find"], "name"));
                    if !path.is_dir() {
                        continue;
                    }
                } else if !path.is_file()
                    || entry.metadata()?.len()
                        <= c["find"]["files_over_mb"].as_u64().unwrap_or(200) * 1_000_000
                {
                    continue;
                }
                if self.safe_path(&path).is_ok() {
                    let total = bytes(&path)?;
                    if total > 0 {
                        self.candidates
                            .push(Candidate::new(c, path.display().to_string(), total));
                    }
                }
            }
        } else if let Some(cmd) = c["folder_from"].as_str() {
            let path = PathBuf::from(self.shell(cmd, &json!({}))?);
            self.safe_path(&path)?;
            let total = bytes(&path)?;
            if total > 0 {
                self.candidates
                    .push(Candidate::new(c, path.display().to_string(), total));
            }
        } else if let Some(cmd) = c["measure"].as_str() {
            for line in self.shell(cmd, &json!({}))?.lines() {
                let Ok(row) = serde_json::from_str::<V>(line) else {
                    continue;
                };
                if row["Type"] == "Build Cache" && !string(c, "clear").contains("{item}") {
                    let total = docker_size(string(&row, "Reclaimable"));
                    if total > 0 {
                        self.candidates
                            .push(Candidate::new(c, text(&c["clear"]), total));
                    }
                }
                if let Some(volumes) = row["Volumes"].as_array() {
                    for v in volumes {
                        let id = string(v, "Name");
                        if id.is_empty() || id.starts_with('-') || text(&v["Links"]) != "0" {
                            continue;
                        }
                        self.candidates.push(Candidate::new(
                            c,
                            id.into(),
                            docker_size(string(v, "Size")),
                        ));
                    }
                }
            }
        } else if c["find"]["trash"] == true {
            #[cfg(any(windows, target_os = "linux"))]
            self.add_trash(c, trash::os_limited::list()?)?;
        }
        Ok(())
    }
    #[cfg(any(windows, target_os = "linux"))]
    fn add_trash(&mut self, c: &V, items: Vec<trash::TrashItem>) -> Result<()> {
        if items.is_empty() {
            return Ok(());
        }
        let total = items
            .iter()
            .filter_map(|i| trash::os_limited::metadata(i).ok()?.size.size())
            .sum();
        let count = items.len();
        let noun = if count == 1 { "item" } else { "items" };
        let mut entry = Candidate::new(c, format!("{count} {noun}"), total);
        entry.label = self.b.raw(&entry.label)?;
        entry.trash = items;
        self.candidates.push(entry);
        Ok(())
    }
    pub(super) fn disk(&mut self, s: &V) -> Result<V> {
        match string(s, "do") {
            "free_space" => return Ok(disk_free(&self.cwd)?.into()),
            "measure" => {
                for candidate in self.recipe["candidates"].as_array().unwrap().clone() {
                    if let Err(e) = self.measure(&candidate) {
                        self.sheet
                            .output
                            .push_str(&format!("{} · {e}\n", string(&candidate, "id")));
                    }
                    self.ready()?;
                }
                return Ok(json!(self.candidates.len()));
            }
            _ => {}
        }
        // Collect every extra confirmation before making the first change.
        let selected = std::mem::take(&mut self.candidates)
            .into_iter()
            .filter(|c| c.picked)
            .collect::<Vec<_>>();
        for c in &selected {
            self.ready()?;
            if let Some(q) = c.data["ask"].as_str() {
                let prompt = Question {
                    input: false,
                    text: self.b.raw(q)?,
                    target: c.target.clone(),
                    risk: Risk::declared(s),
                    choices: vec![],
                    preview: false,
                };
                ensure!(self.ask(prompt)?.is_some(), "Stopped")
            }
        }
        // Disk activity while the user answers must not count toward the gain.
        self.ready()?;
        self.b.vars["free"] = disk_free(&self.cwd)?.into();
        for c in selected {
            self.ready()?;
            match string(&c.data, "clear") {
                "trash" => {
                    let target = PathBuf::from(&c.target);
                    self.safe_path(&target)?;
                    ensure!(
                        bytes(&target)? == c.bytes,
                        "Target changed since the preview"
                    );
                    trash::delete(target)?;
                }
                "empty_trash" => {
                    #[cfg(any(windows, target_os = "linux"))]
                    trash::os_limited::purge_all(c.trash)?;
                    #[cfg(not(any(windows, target_os = "linux")))]
                    bail!("Trash is unavailable");
                }
                line => {
                    if let Some(cmd) = c.data["folder_from"].as_str() {
                        let current = self.shell(cmd, &json!({}))?;
                        ensure!(current == c.target, "Cache location changed");
                        self.safe_path(Path::new(&current))?;
                    }
                    self.b.prepare(s, Some(&c.target))?;
                    let line = self.b.fill(line, self.mode())?;
                    self.shell(&line, s)?;
                }
            }
        }
        Ok(V::Null)
    }
}

#[cfg(windows)]
#[test]
#[ignore = "moves a generated file to the Recycle Bin and purges only its exact shell item"]
fn recycle_bin_snapshot() -> Result<()> {
    use std::io::Write;
    use trash::os_limited;
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("burl-discardable.bin");
    let items = || -> Result<Vec<trash::TrashItem>> {
        Ok(os_limited::list()?
            .into_iter()
            .filter(|item| item.original_path() == path)
            .collect())
    };
    assert!(items()?.is_empty());
    {
        let mut file = fs::File::create_new(&path)?;
        let block = vec![1u8; 1024 * 1024];
        for _ in 0..128 {
            file.write_all(&block)?;
        }
        file.sync_all()?;
    }
    trash::delete(&path)?;
    assert!(!path.exists());
    let mut snapshot = items()?;
    assert_eq!(snapshot.len(), 1);
    let id = snapshot.pop().unwrap().id;
    // A failed assertion also returns our sole file to its disposable folder.
    struct Restore<'a>(&'a dyn Fn() -> Result<Vec<trash::TrashItem>>);
    impl Drop for Restore<'_> {
        fn drop(&mut self) {
            if let Ok(files) = (self.0)()
                && !files.is_empty()
            {
                let _ = os_limited::restore_all(files);
            }
        }
    }
    let _restore = Restore(&items);
    for approve in [false, true] {
        let (send, commands) = async_channel::unbounded();
        let (events, recv) = async_channel::unbounded();
        let mut worker = prepare(
            Request::new("clean up disk space", temp.path()),
            commands,
            events,
        )?;
        let candidates = worker.recipe["candidates"].take();
        let trash = candidates
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["find"]["trash"] == true)
            .unwrap();
        // Never enumerate the rest of the machine for this run.
        worker.recipe["candidates"] = json!([]);
        let only = items()?;
        assert_eq!(only.len(), 1);
        assert_eq!(only[0].id, id);
        worker.add_trash(trash, only)?;
        assert_eq!(worker.candidates.len(), 1);
        assert_eq!(worker.candidates[0].bytes, 128 * 1024 * 1024);
        let run = thread::spawn(move || worker.execute());
        let mut asks = 0;
        while let Ok(event) = recv.recv_blocking() {
            let Event::Sheet(s) = event else { panic!() };
            let Some(q) = s.question else { continue };
            let cmd = if q.preview {
                Command::Run
            } else if !q.choices.is_empty() {
                assert_eq!(q.choices.len(), 1);
                assert!(!q.choices[0].checked);
                assert_eq!(q.choices[0].label, "Recycle Bin");
                Command::Pick(vec![0])
            } else {
                asks += 1;
                assert_eq!(q.risk.level, Level::H);
                assert_eq!(q.target, "1 item");
                if asks == 2 && !approve {
                    Command::No
                } else {
                    Command::ConfirmHard
                }
            };
            send.send_blocking(cmd)?;
        }
        let result = run.join().unwrap();
        println!("Allow {approve} · {result:?}");
        assert_eq!(asks, 2);
        assert_eq!(result.is_ok(), approve);
        assert_eq!(items()?.len(), usize::from(!approve));
    }
    Ok(())
}
