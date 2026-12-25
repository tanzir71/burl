//! Resolve ordinary two-parent text merges. Keep file contents out of shell
//! templates, project memory and model replies. Only the user's choice applies.
use super::*;
use std::io::Write;

struct File {
    name: String,
    before: String,
    after: String,
}

pub(super) struct Review {
    git_dir: PathBuf,
    branch: String,
    incoming: String,
    index: String,
    files: Vec<File>,
    committed: String,
}

fn read_file(root: &Path, name: &str) -> Result<String> {
    ensure!(
        !name.is_empty() && !name.contains(['\\', ':']) && !name.chars().any(char::is_control),
        "Unsupported file name"
    );
    let mut path = root.to_owned();
    for part in name.split('/') {
        ensure!(
            !matches!(part, "" | "." | "..") && !part.eq_ignore_ascii_case(".git"),
            "Invalid merge path"
        );
        path.push(part);
        ensure!(!path.is_symlink(), "Cannot resolve a link · {name}");
    }
    let meta = fs::symlink_metadata(&path)?;
    ensure!(
        meta.is_file()
            && meta.len() <= 1024 * 1024
            && path.canonicalize()?.starts_with(root.canonicalize()?),
        "Expected a regular text file up to 1 MiB · {name}"
    );
    let contents =
        fs::read_to_string(path).with_context(|| format!("Expected UTF-8 text · {name}"))?;
    ensure!(!contents.contains('\0'), "Binary conflict · {name}");
    Ok(contents)
}

fn marker(line: &str) -> Option<char> {
    ["<<<<<<<", "|||||||", "=======", ">>>>>>>"]
        .into_iter()
        .find(|m| line.starts_with(m))
        .and_then(|m| m.chars().next())
}

// A decision applies only inside conflict markers. Preserve line endings,
// unchanged lines, and any changes that Git already combined automatically.
fn resolve_text(source: &str, choice: &str) -> Result<(String, String)> {
    #[derive(PartialEq)]
    enum Part {
        Shared,
        Mine,
        Base,
        Theirs,
    }
    use Part::*;
    let mut part = Shared;
    let mut output = String::new();
    let mut preview = String::new();
    let mut count = 0;
    for line in source.split_inclusive('\n') {
        let bare = line.trim_end_matches(['\r', '\n']);
        match (marker(line), &part) {
            (Some('<'), Shared) if bare.starts_with("<<<<<<< ") => {
                count += 1;
                preview.push_str(&format!("\nBlock {count} · Mine (current branch)\n"));
                part = Mine;
            }
            (Some('|'), Mine) if bare.starts_with("||||||| ") => part = Base,
            (Some('='), Mine | Base) if bare == "=======" => {
                preview.push_str("Theirs (incoming branch)\n");
                part = Theirs;
            }
            (Some('>'), Theirs) if bare.starts_with(">>>>>>> ") => part = Shared,
            (Some(_), _) => bail!("Ambiguous conflict markers. Resolve this file in your editor."),
            (None, side) => {
                if matches!(side, Mine | Theirs) {
                    preview.push_str("  ");
                    preview.push_str(line);
                }
                if *side == Shared
                    || (*side == Mine && matches!(choice, "mine" | "both"))
                    || (*side == Theirs && matches!(choice, "theirs" | "both"))
                {
                    output.push_str(line);
                }
            }
        }
    }
    ensure!(
        part == Shared && count > 0,
        "Expected complete text conflict markers"
    );
    Ok((output, preview))
}

fn regular_conflict(index: &str, name: &str) -> Result<()> {
    let mut sides = [false; 2];
    let mut mode = None;
    for row in index.split_terminator('\0') {
        let (meta, path) = row.split_once('\t').context("Incomplete Git index")?;
        if path != name {
            continue;
        }
        let mut parts = meta.split_whitespace();
        let current = parts.next().context("Missing file mode")?;
        ensure!(
            matches!(current, "100644" | "100755") && *mode.get_or_insert(current) == current,
            "Handle type or mode changes manually · {name}"
        );
        match parts.nth(1) {
            Some("2") => sides[0] = true,
            Some("3") => sides[1] = true,
            Some("1") => (),
            _ => bail!("Unexpected index entry · {name}"),
        }
    }
    ensure!(
        sides == [true, true],
        "Handle delete or rename conflicts manually · {name}"
    );
    Ok(())
}

impl Review {
    fn unchanged(&self, root: &Path, applied: bool) -> Result<()> {
        for f in &self.files {
            let expected = if applied { &f.after } else { &f.before };
            ensure!(
                &read_file(root, &f.name)? == expected,
                "File changed after review · {}",
                f.name
            );
        }
        Ok(())
    }

    fn apply(&self, root: &Path) -> Result<()> {
        self.unchanged(root, false)?;
        for f in &self.files {
            if f.before == f.after {
                continue;
            }
            let path = root.join(&f.name);
            let mut tmp = tempfile::NamedTempFile::new_in(path.parent().context("No folder")?)?;
            tmp.write_all(f.after.as_bytes())?;
            tmp.as_file()
                .set_permissions(path.metadata()?.permissions())?;
            ensure!(
                read_file(root, &f.name)? == f.before,
                "File changed · {}",
                f.name
            );
            tmp.persist(path)?;
        }
        Ok(())
    }
}

fn incoming(dir: &Path) -> Result<String> {
    let file = dir.join("MERGE_HEAD");
    ensure!(
        file.is_file()
            && !file.is_symlink()
            && ![
                "rebase-apply",
                "rebase-merge",
                "CHERRY_PICK_HEAD",
                "REVERT_HEAD",
                "MERGE_AUTOSTASH"
            ]
            .iter()
            .any(|n| dir.join(n).exists()),
        "Expected a regular merge in progress. Rebases, cherry-picks and autostash need manual review."
    );
    let value = fs::read_to_string(file)?;
    let oid = value.trim();
    ensure!(
        matches!(oid.len(), 40 | 64) && oid.bytes().all(|b| b.is_ascii_hexdigit()),
        "Only two-parent merges are supported"
    );
    Ok(oid.into())
}

impl Worker {
    fn suggest_merge(&mut self, preview: &str) -> Result<String> {
        use burl_core::model::{Ask, Prompt};
        use std::sync::mpsc;
        let Some(client) = self.model.clone().filter(|m| m.addr.ip().is_loopback()) else {
            return Ok(String::new());
        };
        if preview.len() > 4096
            || !burl_core::answers::mask(preview, &self.home.to_string_lossy())
                .1
                .is_empty()
        {
            return Ok(String::new());
        }
        let mut parts = [const { String::new() }; 7];
        parts[0] = include_str!("../../../../prompts/merge.md").trim().into();
        parts[6] = preview.into();
        let p = Prompt {
            sizes: std::array::from_fn(|i| parts[i].len()),
            parts,
            hidden: 0,
            trimmed: false,
            shortlist: vec![],
            request: preview.into(),
            state: String::new(),
            output: String::new(),
        };
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let _ = tx.send(client.ask(&p, Ask::Explain));
        });
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(15) {
            self.ready()?;
            match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(Ok(reply)) => {
                    let choice = reply.content.trim().to_ascii_lowercase();
                    if matches!(choice.as_str(), "mine" | "theirs" | "both" | "edited") {
                        return Ok(format!("Local suggestion · {choice}\n"));
                    }
                    break;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => (),
                _ => break,
            }
        }
        Ok(String::new())
    }

    fn review_merge(&mut self, line: &str, s: &V) -> Result<V> {
        self.git_root()?;
        // Only these per-file operations take paths. Git stash uses its own
        // internal pathspecs when removing untracked files after saving them.
        self.env.insert("GIT_LITERAL_PATHSPECS".into(), "1".into());
        let git_dir = PathBuf::from(self.git_read("directory")?);
        let incoming = incoming(&git_dir)?;
        let branch = self.git_read("branch")?;
        let raw = self.shell(line, s)?;
        ensure!(
            raw.ends_with('\0') && !raw.contains('\u{fffd}'),
            "No supported conflicts remain"
        );
        let names: Vec<_> = raw.split_terminator('\0').collect();
        ensure!(names.len() <= 32, "Review at most 32 conflicts at once");
        let index = self.git_read("index")?;
        let mut files = Vec::new();
        for name in &names {
            regular_conflict(&index, name)?;
            let before = read_file(&self.cwd, name)?;
            resolve_text(&before, "mine").with_context(|| {
                format!("Review {name} manually. Expected complete text conflict markers.")
            })?;
            files.push(File {
                name: name.to_string(),
                before,
                after: String::new(),
            });
        }
        let mut message = "Type resolve to work through these files or abort to cancel the merge. Esc leaves it open.".to_owned();
        let local = self
            .model
            .as_ref()
            .is_some_and(|m| m.addr.ip().is_loopback());
        if local {
            message.push_str(" Type suggest to ask the local model about each conflict.");
        }
        let choice = self.ask_text(message, names.join("\n"))?;
        let mut choices = Vec::new();
        let action = if choice == "abort" {
            "abort"
        } else {
            ensure!(
                choice == "resolve" || local && choice == "suggest",
                "Stopped. Choose resolve or abort."
            );
            for f in &mut files {
                let (_, preview) = resolve_text(&f.before, "mine")?;
                let hint = if choice == "suggest"
                    && burl_core::answers::mask(&f.before, "").1.is_empty()
                {
                    self.suggest_merge(&preview)?
                } else {
                    String::new()
                };
                let answer = self.ask_text(
                    format!("{} · Type mine, theirs, both, or save your edits in the file and type edited.",f.name),
                    format!("{hint}{preview}")
                )?;
                ensure!(
                    matches!(answer.as_str(), "mine" | "theirs" | "both" | "edited"),
                    "Expected mine, theirs, both or edited"
                );
                if answer == "edited" {
                    f.before = read_file(&self.cwd, &f.name)?;
                    ensure!(
                        !f.before.lines().any(|l| marker(l).is_some()),
                        "Conflict markers remain · {}",
                        f.name
                    );
                    f.after.clone_from(&f.before);
                } else {
                    f.after = resolve_text(&f.before, &answer)?.0;
                }
                choices.push(format!("{} · {answer}", f.name));
            }
            "resolve"
        };
        self.b.vars["files"] = json!(names);
        self.merge = Some(Review {
            git_dir,
            branch,
            incoming,
            index,
            files,
            committed: String::new(),
        });
        Ok(json!({"action":action,"choices":choices.join("\n")}))
    }

    fn verify_merge(&mut self, r: &Review, applied: bool) -> Result<()> {
        ensure!(
            incoming(&r.git_dir)? == r.incoming
                && self.git_read("branch")? == r.branch
                && self.git_read("head")? == self.b.vars["base"]
                && self.git_read("index")? == r.index,
            "The merge or index changed. Review it again."
        );
        r.unchanged(&self.cwd, applied)
    }

    fn verify_staged(&mut self, r: &Review) -> Result<()> {
        self.verify_merge(r, true)?;
        let status = self.git_read("status")?;
        ensure!(
            status
                .split_terminator('\0')
                .all(|row| row.as_bytes().get(1) == Some(&b' ')),
            "Unstaged changes or new files need review"
        );
        Ok(())
    }

    fn local_merge(&mut self) -> Result<bool> {
        Ok(self.git_read("remotes")?.is_empty() && self.git_read("published")?.is_empty())
    }

    pub(super) fn merge_step(&mut self, s: &V, cmd: Option<&str>, item: &str) -> Result<V> {
        let line = cmd.unwrap_or_default();
        let id = string(s, "id");
        if id == "review" {
            return self.review_merge(line, s);
        }
        let mut r = self.merge.take().context("Missing merge review")?;
        let mut result = V::Null;
        if self.undoing {
            ensure!(
                self.git_read("head")? == r.committed
                    && self.git_read("branch")? == r.branch
                    && !r.git_dir.join("MERGE_HEAD").exists()
                    && self.local_merge()?
                    && self.git_read("undo_status")?.is_empty(),
                "Undo needs the same clean local branch with no remotes or ignored files"
            );
            self.shell(line, s)?;
            ensure!(
                self.git_read("head")? == self.b.vars["base"]
                    && self.git_read("status")?.is_empty(),
                "Could not verify undo"
            );
            return Ok(result);
        }
        match id {
            "abort" => {
                self.verify_merge(&r, false)?;
                self.shell(line, s)?;
                ensure!(!r.git_dir.join("MERGE_HEAD").exists(), "Merge still open");
                self.undo_disabled = true;
            }
            "apply" => {
                self.verify_merge(&r, false)?;
                r.apply(&self.cwd)?;
            }
            "stage" => {
                self.verify_merge(&r, true)?;
                self.shell(line, s)?;
                let index = self.git_read("index")?;
                ensure!(
                    other_entries(&index, item) == other_entries(&r.index, item),
                    "Other files were staged. Review the index before continuing."
                );
                r.index = index;
            }
            "verify" => {
                ensure!(self.shell(line, s)?.is_empty(), "Conflicts remain");
                self.verify_staged(&r)?;
                result = V::String(self.git_read("staged")?);
            }
            "tests" => {
                let suite = fix::suite::Suite::detect(&self.cwd)?;
                ensure!(suite.command == line, "Test command changed");
                self.verify_staged(&r)?;
                self.env
                    .insert("PYTHONDONTWRITEBYTECODE".into(), "1".into());
                let raw = self.shell(line, s)?;
                let report = suite.report(&raw)?;
                ensure!(
                    report.passed > 0 && report.failed == 0,
                    "Tests did not pass"
                );
                self.verify_staged(&r)?;
                result = report.passed.into();
            }
            "commit" => {
                self.verify_staged(&r)?;
                self.shell(line, s)?;
                let parents = self.git_read("parents")?.replace('\r', "");
                ensure!(
                    parents == format!("{}\n{}", text(&self.b.vars["base"]), r.incoming)
                        && self.git_read("branch")? == r.branch
                        && self.git_read("index")? == r.index
                        && self.git_read("status")?.is_empty()
                        && !r.git_dir.join("MERGE_HEAD").exists(),
                    "Commit created. Its parents, index or working tree differ from the tested merge."
                );
                r.committed = self.git_read("head")?;
                self.undo_disabled =
                    !self.local_merge()? || !self.git_read("undo_status")?.is_empty();
            }
            _ => bail!("Unknown merge step"),
        }
        self.merge = Some(r);
        Ok(result)
    }
}

fn other_entries<'a>(index: &'a str, file: &str) -> Vec<&'a str> {
    index
        .split_terminator('\0')
        .filter(|row| row.split_once('\t').is_none_or(|(_, path)| path != file))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keep_shared_lines_and_file_endings() -> Result<()> {
        let hunk = "<<<<<<< HEAD\r\nred\r\n=======\r\nblue\r\n>>>>>>> topic\r\n";
        let raw = format!("top\r\n{hunk}middle\r\n{hunk}bottom");
        for (choice, kept) in [
            ("mine", "red\r\n"),
            ("theirs", "blue\r\n"),
            ("both", "red\r\nblue\r\n"),
        ] {
            let (out, preview) = resolve_text(&raw, choice)?;
            assert_eq!(out, format!("top\r\n{kept}middle\r\n{kept}bottom"));
            assert_eq!(preview.matches("Mine (current branch)").count(), 2);
        }
        assert!(resolve_text(&raw.replace("=======", "========"), "mine").is_err());
        assert!(resolve_text(&raw.replace(">>>>>>> topic", ""), "theirs").is_err());
        Ok(())
    }

    #[test]
    fn reject_rebase_binary_and_non_regular_entries() -> Result<()> {
        let root = tempfile::tempdir()?;
        fs::write(root.path().join("MERGE_HEAD"), "1".repeat(40))?;
        fs::create_dir(root.path().join("rebase-merge"))?;
        assert!(incoming(root.path()).is_err());
        fs::write(root.path().join("binary"), b"ab\0cd")?;
        assert!(read_file(root.path(), "binary").is_err());
        assert!(read_file(root.path(), "../binary").is_err());
        assert!(regular_conflict("100644 a 2\tx\0", "x").is_err());
        assert!(regular_conflict("120000 a 2\tx\x00120000 b 3\tx\0", "x").is_err());
        Ok(())
    }
}
