//! Sync only the checked-out branch. Bind approvals to a single destination
//! and immutable commit IDs. A declined push always leaves the update local.
use super::*;
use project::github_repo;

fn parent_name(output: &str) -> Result<String> {
    let data: V = serde_json::from_str(output)?;
    let parent = &data["parent"];
    let name = parent["nameWithOwner"]
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| {
            format!(
                "{}/{}",
                string(&parent["owner"], "login"),
                string(parent, "name")
            )
        });
    ensure!(
        github_repo(&format!("https://github.com/{name}"))? == name,
        "GitHub did not return a valid parent"
    );
    Ok(name)
}

fn counts(output: &str) -> Result<(usize, usize)> {
    let mut parts = output.split_whitespace();
    let ahead = parts
        .next()
        .context("Missing local commit count")?
        .parse()?;
    let behind = parts
        .next()
        .context("Missing upstream commit count")?
        .parse()?;
    ensure!(parts.next().is_none(), "Unexpected commit counts");
    Ok((ahead, behind))
}

fn oid(value: String) -> Result<String> {
    ensure!(
        matches!(value.len(), 40 | 64) && value.bytes().all(|b| b.is_ascii_hexdigit()),
        "Expected a single commit"
    );
    Ok(value)
}

fn idle(dir: &Path) -> Result<()> {
    ensure!(
        dir.is_dir()
            && ![
                "MERGE_HEAD",
                "REVERT_HEAD",
                "CHERRY_PICK_HEAD",
                "BISECT_START",
                "rebase-apply",
                "rebase-merge",
                "sequencer",
                "index.lock"
            ]
            .iter()
            .any(|s| dir.join(s).exists()),
        "Finish the current Git operation before syncing"
    );
    Ok(())
}

impl Worker {
    // Restrict automatic discovery to GitHub. Local remotes must already
    // exist and resolve to an ordinary repository on this computer.
    fn fork_remote(&mut self, key: &str) -> Result<String> {
        let url = self.git_read(key)?;
        ensure!(
            !url.is_empty()
                && !url.starts_with(['-', '\\'])
                && !url.starts_with("//")
                && !url.chars().any(char::is_control),
            "Expected a single remote address"
        );
        if github_repo(&url).is_ok() {
            return Ok(url);
        }
        let path = Path::new(&url);
        ensure!(
            !url.contains("://") && (!url.contains(':') || path.is_absolute()),
            "Expected a GitHub address without credentials or a local Git repository"
        );
        let folder = self
            .cwd
            .join(path)
            .canonicalize()
            .context("Local Git remote unavailable")?;
        ensure!(
            folder.join("HEAD").is_file() || folder.join(".git/HEAD").is_file(),
            "Expected a local Git repository"
        );
        Ok(url)
    }

    fn inspect_fork(&mut self, line: &str, s: &V) -> Result<V> {
        self.git_root()?;
        let dir = self.git_read("directory")?;
        idle(Path::new(&dir))?;
        let reference = self.git_read("branch")?;
        let branch = reference
            .strip_prefix("refs/heads/")
            .context("Switch to a local branch first")?;
        ensure!(
            !branch.is_empty()
                && !branch.starts_with('-')
                && branch
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-._/".contains(&b)),
            "Choose a branch with a simple name"
        );
        let base = oid(self.git_read("head")?)?;
        let status = self.shell(line, s)?;
        let remotes = self.git_read("remotes")?;
        let mut repo = String::new();
        let origin = if remotes.lines().any(|v| v == "origin") {
            let url = self.fork_remote("origin")?;
            repo = github_repo(&url).unwrap_or_default().into();
            self.fork_remote("push_origin")?
        } else {
            String::new()
        };
        let upstream = if remotes.lines().any(|v| v == "upstream") {
            self.fork_remote("upstream")?
        } else {
            ensure!(
                !repo.is_empty(),
                "Configure upstream or a GitHub origin first"
            );
            String::new()
        };
        Ok(
            json!({"dir":dir,"branch":branch,"reference":reference,"base":base,
            "dirty":!status.is_empty(),"status":status,"repo":repo,"origin":origin,"upstream":upstream}),
        )
    }

    fn check_fork(&mut self, expected: &str, clean: bool) -> Result<()> {
        let fork = self.b.vars["fork"].clone();
        idle(Path::new(string(&fork, "dir")))?;
        ensure!(
            self.git_read("branch")? == fork["reference"] && self.git_read("head")? == expected,
            "Branch changed since review. Stopped."
        );
        if clean {
            ensure!(
                self.git_read("status")?.is_empty(),
                "Local changes need review before continuing"
            );
        }
        Ok(())
    }

    fn compare_fork(&mut self, line: &str, s: &V, base: &str) -> Result<V> {
        self.check_fork(base, false)?;
        let (ahead, behind) = counts(&self.shell(line, s)?)?;
        let backup = format!("burl-backup-{}", &base[..12]);
        let action = match (ahead, behind) {
            (_, 0) => "current".into(),
            (0, _) => "fast".into(),
            _ => {
                let answer = self.ask_text(
                    "Type backup to keep your commits on another branch, or merge to keep both histories here. Esc stops.".into(),
                    format!("Local commits · {ahead}\nIncoming commits · {behind}\nBackup branch · {backup}"),
                )?;
                ensure!(
                    matches!(answer.as_str(), "backup" | "merge"),
                    "Stopped. Choose backup or merge."
                );
                answer
            }
        };
        Ok(json!({"action":action,"ahead":ahead,"behind":behind,"change":behind>0,"backup":backup}))
    }

    fn verify_fork(&mut self, line: &str, s: &V, base: &str) -> Result<V> {
        let tip = text(&self.b.vars["tip"]);
        let head = oid(self.git_read("head")?)?;
        let changed = self.b.vars["plan"]["change"] == true;
        self.check_fork(&head, changed)?;
        ensure!(
            self.git_read("tracking")? == tip,
            "Upstream changed. Compare again."
        );
        let (ahead, behind) = counts(&self.shell(line, s)?)?;
        ensure!(behind == 0, "The branch still lacks upstream commits");
        match string(&self.b.vars["plan"], "action") {
            "current" => ensure!(
                head == base && ahead == self.b.vars["plan"]["ahead"],
                "Local commits changed"
            ),
            "merge" => ensure!(
                self.git_read("parents")?.replace('\r', "") == format!("{base}\n{tip}")
                    && ahead > 0,
                "Unexpected merge parents"
            ),
            "fast" | "backup" => ensure!(
                head == tip && ahead == 0,
                "This branch does not match upstream"
            ),
            _ => bail!("Missing sync decision"),
        }
        let branch = string(&self.b.vars["fork"], "branch");
        let push = changed && !string(&self.b.vars["fork"], "origin").is_empty();
        let summary = format!("{branch} · {ahead} ahead, {behind} behind upstream");
        Ok(json!({"head":head,"push":push,"summary":summary}))
    }

    pub(super) fn fork_step(&mut self, s: &V, line: &str) -> Result<V> {
        let id = string(s, "id");
        if id == "inspect" {
            return self.inspect_fork(line, s);
        }
        let base = oid(text(&self.b.vars["fork"]["base"]))?;
        let head = text(&self.b.vars["updated"]["head"]);
        let upstream = text(&self.b.vars["fork"]["upstream"]);
        if self.undoing {
            self.check_fork(&head, true)?;
            ensure!(
                self.git_read("on_origin")?.is_empty(),
                "The update may already be on origin. Undo stopped."
            );
            self.shell(line, s)?;
            self.check_fork(&base, true)?;
            return Ok(V::Null);
        }
        match id {
            "discover" => {
                ensure!(
                    github_repo(&self.fork_remote("origin")?)? == self.b.vars["fork"]["repo"],
                    "Origin changed before discovery"
                );
                let parent = parent_name(&self.shell(line, s)?)?;
                ensure!(
                    self.b.vars["fork"]["repo"] != parent,
                    "The parent is the fork itself"
                );
                return Ok(parent.into());
            }
            "add" => {
                self.check_fork(&base, false)?;
                self.shell(line, s)?;
                let url = self.fork_remote("upstream")?;
                ensure!(
                    url == self.b.local["address"],
                    "Unexpected Git redirect. Check the upstream remote."
                );
                self.b.vars["fork"]["upstream"] = url.into();
            }
            "fetch" => {
                self.check_fork(&base, false)?;
                ensure!(
                    self.fork_remote("upstream")? == upstream,
                    "Upstream changed before fetch"
                );
                self.shell(line, s)?;
                return Ok(oid(self.git_read("tracking")?)?.into());
            }
            "compare" => return self.compare_fork(line, s, &base),
            "stash" => {
                self.check_fork(&base, false)?;
                ensure!(
                    self.git_read("status")? == self.b.vars["fork"]["status"],
                    "Local work changed before stashing"
                );
                let previous = self.git_read("stash")?;
                self.shell(line, s)?;
                let saved = oid(self.git_read("stash")?)?;
                ensure!(previous != saved, "No new stash was saved");
                self.sheet
                    .checks
                    .push_str(&format!("  ·  Saved work in stash {saved}"));
                ensure!(
                    self.git_read("status")?.is_empty(),
                    "Local changes remain after stashing"
                );
                return Ok(saved.into());
            }
            "backup" | "align" | "fast" | "merge" => {
                self.check_fork(&base, true)?;
                ensure!(
                    self.fork_remote("upstream")? == upstream
                        && self.git_read("tracking")? == self.b.vars["tip"],
                    "Upstream changed since review"
                );
                if id == "align" {
                    ensure!(
                        self.git_read("backup")? == base,
                        "Backup changed. Kept the original branch."
                    );
                }
                self.shell(line, s)?;
                if id == "backup" {
                    ensure!(
                        self.git_read("backup")? == base,
                        "Could not verify the backup branch"
                    );
                }
            }
            "verify" => return self.verify_fork(line, s, &base),
            "push" => {
                self.check_fork(&head, true)?;
                ensure!(
                    self.fork_remote("push_origin")? == self.b.vars["fork"]["origin"],
                    "Push destination changed. Kept the update local."
                );
                self.undo_disabled = true;
                self.shell(line, s)?;
                let summary = text(&self.b.vars["updated"]["summary"]);
                self.b.vars["updated"]["summary"] = format!("{summary} · pushed to origin").into();
            }
            "restore" => {
                self.check_fork(&head, true)?;
                self.undo_disabled = true;
                self.shell(line, s)?;
                let summary = text(&self.b.vars["updated"]["summary"]);
                self.b.vars["updated"]["summary"] =
                    format!("{summary} · local edits reapplied").into();
            }
            _ => bail!("Unknown fork step"),
        }
        Ok(V::Null)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validate_parent_and_divergence() -> Result<()> {
        assert_eq!(
            parent_name(r#"{"parent":{"owner":{"login":"team"},"name":"repo"}}"#)?,
            "team/repo"
        );
        assert_eq!(
            parent_name(r#"{"parent":{"nameWithOwner":"team/repo"}}"#)?,
            "team/repo"
        );
        for bad in [
            r#"{"parent":null}"#,
            r#"{"parent":{"nameWithOwner":"../foo"}}"#,
            r#"{"parent":{"nameWithOwner":"x/t;evil"}}"#,
        ] {
            assert!(parent_name(bad).is_err());
        }
        assert_eq!(counts("2\t13")?, (2, 13));
        assert!(counts("2 -1").is_err());
        assert!(counts("0 0 1").is_err());
        Ok(())
    }
}
