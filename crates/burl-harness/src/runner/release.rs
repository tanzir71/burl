//! Prepared tags stay local until approved. Edits and deletion bind to the
//! reviewed release id, title, body and tag. npm publishes the inspected tarball.
use super::*;
use git::{idle, oid};
use project::github_repo;
use semver::Version;
use sha2::{Digest, Sha256};

fn stable(tag: &str) -> Result<Version> {
    let v = Version::parse(tag.strip_prefix('v').unwrap_or(tag))?;
    ensure!(
        v.pre.is_empty() && v.build.is_empty(),
        "Start from a stable version tag"
    );
    Ok(v)
}

fn bump(mut v: Version, choice: &str) -> Result<Version> {
    let part = match choice {
        "patch" => &mut v.patch,
        "minor" => {
            v.patch = 0;
            &mut v.minor
        }
        "major" => {
            v.patch = 0;
            v.minor = 0;
            &mut v.major
        }
        _ => bail!("Choose patch, minor or major"),
    };
    *part = part.checked_add(1).context("Version too large")?;
    Ok(v)
}

fn manifest(root: &Path) -> Result<V> {
    let file = root.join("package.json");
    ensure!(
        !file.is_symlink() && file.is_file() && file.metadata()?.len() < 1024 * 1024,
        "Expected a regular package.json"
    );
    let m: V = serde_json::from_slice(&fs::read(file)?)?;
    ensure!(
        m["workspaces"].is_null()
            && m["scripts"]["test"].is_string()
            && m["scripts"]["build"].is_string(),
        "Choose a single npm package with test and build scripts"
    );
    ensure!(
        string(&m, "name")
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"@._-/".contains(&b))
            && !string(&m, "name").is_empty(),
        "Invalid npm package name"
    );
    Ok(m)
}

fn default_matches(raw: &str, branch: &str, head: &str) -> Result<()> {
    let mut lines = raw.lines();
    ensure!(
        lines.next() == Some(format!("ref: refs/heads/{branch}\tHEAD").as_str())
            && lines.next() == Some(format!("{head}\tHEAD").as_str())
            && lines.next().is_none(),
        "Switch to the default branch and sync it with origin first"
    );
    Ok(())
}

pub(super) fn artifact(path: &Path) -> Result<String> {
    ensure!(
        path.is_file() && !path.is_symlink(),
        "Expected a regular archive"
    );
    let mut digest = Sha256::new();
    let mut file = fs::File::open(path)?;
    let mut buffer = [0; 32768];
    loop {
        let n = std::io::Read::read(&mut file, &mut buffer)?;
        if n == 0 {
            break;
        }
        digest.update(&buffer[..n]);
    }
    Ok(burl_core::release::hex(&digest.finalize()))
}

fn notes(raw: &str, tag: &str, draft: bool) -> Result<V> {
    let data: V = serde_json::from_str(raw)?;
    ensure!(
        data["tagName"] == tag
            && data["isDraft"] == draft
            && !string(&data, "id").is_empty()
            && data["body"].is_string()
            && data["assets"].as_array().is_some_and(Vec::is_empty),
        "The release, its assets or the draft status changed. Review it on GitHub."
    );
    let preview = format!("{}\n\n{}", string(&data, "name"), string(&data, "body"));
    ensure!(
        !preview.trim().is_empty() && preview.len() <= 64 * 1024,
        "Review the release notes on GitHub"
    );
    Ok(
        json!({"preview":preview,"id":data["id"],"name":data["name"],"body":data["body"],"mutable":data["isImmutable"]==false}),
    )
}

impl Worker {
    fn release_destination(&mut self) -> Result<String> {
        let fetch = self.git_read("origin")?;
        let push = self.git_read("push_origin")?;
        ensure!(
            github_repo(&fetch)? == github_repo(&push)?,
            "Origin must fetch from and push to the same GitHub repository"
        );
        Ok(github_repo(&fetch)?.to_owned())
    }

    fn release_project(&mut self, line: &str, s: &V) -> Result<V> {
        self.git_root()?;
        let dir = self.git_read("directory")?;
        idle(Path::new(&dir))?;
        ensure!(
            self.shell(line, s)?.is_empty(),
            "Commit or set aside local work first"
        );
        let reference = self.git_read("branch")?;
        let branch = reference
            .strip_prefix("refs/heads/")
            .context("Expected a checked-out branch")?;
        ensure!(
            branch
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_./".contains(&b)),
            "Unsupported branch name"
        );
        let slug = self.release_destination()?;
        let base = oid(self.git_read("head")?)?;
        let mut meta = json!({"base":base,"dir":dir,"slug":slug,"host":format!("github.com/{slug}"),
            "branch":branch,"reference":reference,"folder":self._temp.path(),"kind":"rust","npm":false});
        let cargo = self.cwd.join("Cargo.toml").is_file();
        let node = self.cwd.join("package.json").is_file();
        ensure!(cargo != node, "Open a single Cargo or npm project");
        if node {
            let m = manifest(&self.cwd)?;
            meta["kind"] = "node".into();
            meta["name"] = m["name"].clone();
            meta["npm"] = json!(
                (m["private"].is_null() || m["private"] == false) && m["publishConfig"].is_null()
            );
        }
        Ok(meta)
    }

    fn check_release(&mut self, expected: &str) -> Result<()> {
        let project = self.b.vars["project"].clone();
        idle(Path::new(string(&project, "dir")))?;
        ensure!(
            self.git_read("branch")? == project["reference"]
                && self.git_read("head")? == expected
                && self.git_read("status")?.is_empty()
                && self.release_destination()? == project["slug"],
            "Branch, working files or origin changed. Review the release again."
        );
        Ok(())
    }

    fn local_tag(&mut self) -> Result<V> {
        let head = oid(self.git_read("head")?)?;
        self.check_release(&head)?;
        ensure!(
            self.git_read("tag_type")? == "tag" && self.git_read("tag_commit")? == head,
            "The annotated tag must point at the release commit"
        );
        let hash = oid(self.git_read("tag_oid")?)?;
        let project = self.b.vars["project"].clone();
        if project["kind"] == "node" {
            let m = manifest(&self.cwd)?;
            let changed = self.git_read("version_files")?;
            ensure!(
                self.git_read("previous")? == project["base"]
                    && changed.lines().any(|v| v == "package.json")
                    && changed.lines().all(|v| matches!(
                        v,
                        "package.json" | "package-lock.json" | "npm-shrinkwrap.json"
                    ))
                    && m["version"] == self.b.vars["next"]["version"]
                    && m["name"] == project["name"],
                "Unexpected changes in the version commit"
            );
        } else {
            ensure!(head == project["base"], "The tested commit changed");
        }
        Ok(json!({"head":head,"oid":hash}))
    }

    // Only repeat a completed, explicitly approved read of the same public
    // target while the user is approving a recheck and publication/deletion.
    fn release_read(&mut self, id: &str) -> Result<String> {
        let (i, step) = steps(&self.recipe)
            .iter()
            .enumerate()
            .find(|(_, st)| st["id"] == id)
            .context("Missing release check")?;
        let step = step.clone();
        let line = self.command(&step)?.context("Missing release read")?;
        let risk = self.risk(&line);
        ensure!(
            self.sheet.rows[i].state == State::Passed
                && self.sheet.rows[i].detail == line
                && risk.level == Level::R
                && risk.network
                && !risk.admin
                && !risk.blocked(),
            "Expected a previously approved release read"
        );
        self.shell(&line, &step)
    }

    fn remote_tag(&self, raw: &str) -> Result<()> {
        let expected = format!(
            "{}\trefs/tags/{}",
            string(&self.b.vars["release"], "oid"),
            string(&self.b.vars["next"], "tag")
        );
        ensure!(raw == expected, "The remote tag is missing or changed");
        Ok(())
    }

    fn archive(&self, raw: &str) -> Result<V> {
        let result: V = serde_json::from_str(raw)?;
        let package = &result[0];
        ensure!(
            result.as_array().is_some_and(|p| p.len() == 1)
                && package["name"] == self.b.vars["project"]["name"]
                && package["version"] == self.b.vars["next"]["version"],
            "Unexpected npm package"
        );
        let leaf = string(package, "filename");
        ensure!(
            leaf.ends_with(".tgz") && !leaf.contains(['/', '\\', ':']) && !leaf.starts_with('-'),
            "Invalid archive name"
        );
        let path = self._temp.path().join(leaf);
        let hash = artifact(&path)?;
        let files = package["files"]
            .as_array()
            .context("Missing npm file list")?;
        let mut preview = String::new();
        for f in files {
            let name = f["path"].as_str().context("Missing file name")?;
            ensure!(
                !name.chars().any(char::is_control)
                    && !name
                        .split('/')
                        .any(|p| p == ".npmrc" || p == ".env" || p.starts_with(".env.")),
                "Review sensitive package files before publishing"
            );
            preview.push_str(name);
            preview.push('\n');
        }
        ensure!(
            !preview.is_empty() && preview.len() <= 65536,
            "Review the package contents manually"
        );
        Ok(json!({"archive":path,"hash":hash,"preview":preview}))
    }

    fn check_release_tag(&mut self) -> Result<()> {
        self.check_release(&text(&self.b.vars["release"]["head"]))?;
        ensure!(
            self.git_read("tag_oid")? == self.b.vars["release"]["oid"],
            "The local tag changed"
        );
        Ok(())
    }

    fn check_release_remote(&mut self) -> Result<()> {
        let raw = self.release_read("remote")?;
        self.remote_tag(&raw)
    }

    fn undo_release(&mut self, s: &V, line: &str, tag: &str, base: &str) -> Result<V> {
        if self.b.vars["pushed"] == true {
            self.check_release_tag()?;
            self.check_release_remote()?;
            let remote = notes(
                &self.release_read("view")?,
                tag,
                self.b.vars["published"] != true,
            )?;
            ensure!(
                remote == self.b.vars["verified"]
                    && remote["mutable"] == true
                    && self.b.vars["npm"] != true,
                "The release changed or is immutable. Nothing deleted."
            );
            self.shell(line, s)?;
            ensure!(
                self.release_read("remote")?.is_empty(),
                "Remote tag still exists"
            );
        } else if self.b.vars["release"]["tag_removed"] == true {
            self.check_release(&text(&self.b.vars["release"]["head"]))?;
            ensure!(
                self.git_read("tag_list")?.is_empty() && self.git_read("previous")? == base,
                "Commit history changed. Kept the version commit."
            );
            self.shell(line, s)?;
            self.check_release(base)?;
        } else {
            self.check_release_tag()?;
            self.shell(line, s)?;
            ensure!(
                self.git_read("tag_list")?.is_empty(),
                "Local tag still exists"
            );
            self.b.vars["release"]["tag_removed"] = true.into();
        }
        Ok(V::Null)
    }

    pub(super) fn release_step(&mut self, s: &V, line: &str) -> Result<V> {
        let id = string(s, "id");
        if id == "inspect" {
            return self.release_project(line, s);
        }
        let project = self.b.vars["project"].clone();
        let base = string(&project, "base");
        let tag = text(&self.b.vars["next"]["tag"]);
        if self.undoing {
            return self.undo_release(s, line, &tag, base);
        }
        match id {
            "default" => {
                self.check_release(base)?;
                default_matches(&self.shell(line, s)?, string(&project, "branch"), base)?;
            }
            "last" => {
                let last = self.shell(line, s)?;
                let v = stable(&last)?;
                if project["kind"] == "node" {
                    ensure!(
                        manifest(&self.cwd)?["version"] == v.to_string(),
                        "The package version and last tag differ"
                    );
                }
                return Ok(last.into());
            }
            "version" => {
                let history = self.shell(line, s)?;
                ensure!(!history.is_empty(), "No commits since the last version");
                let last = text(&self.b.vars["last"]);
                let answer = self.ask_text(
                    format!("Since {last} · Type patch, minor or major."),
                    history,
                )?;
                let version = bump(stable(&last)?, &answer)?;
                return Ok(json!({"tag":format!("v{version}"),"version":version.to_string()}));
            }
            "rust_tests" | "rust_build" | "node_tests" | "node_build" | "node_tag" | "rust_tag" => {
                self.check_release(base)?;
                ensure!(
                    self.git_read("tag_list")?.is_empty(),
                    "Version tag already exists"
                );
                let result = self.shell(line, s)?;
                if id == "rust_tests" {
                    let suite = fix::suite::Suite::detect(&self.cwd)?;
                    ensure!(
                        suite.kind == "rust" && suite.report(&result)?.failed == 0,
                        "Could not verify the Rust test suite"
                    );
                }
            }
            "record" => return self.local_tag(),
            "push" => {
                self.check_release_tag()?;
                self.shell(line, s)?;
                return Ok(true.into());
            }
            "remote" => {
                self.check_release_tag()?;
                let raw = self.shell(line, s)?;
                self.remote_tag(&raw)?;
            }
            "draft" => {
                self.check_release_tag()?;
                self.shell(line, s)?;
            }
            "notes" => return notes(&self.shell(line, s)?, &tag, true),
            "publish" => {
                self.check_release_tag()?;
                self.check_release_remote()?;
                let now = notes(&self.release_read("notes")?, &tag, true)?;
                ensure!(
                    now == self.b.vars["draft"],
                    "Draft changed after review. Kept it unpublished."
                );
                self.shell(line, s)?;
                return Ok(true.into());
            }
            "view" => {
                let now = notes(
                    &self.shell(line, s)?,
                    &tag,
                    self.b.vars["published"] != true,
                )?;
                let reviewed = &self.b.vars["draft"];
                ensure!(
                    now["id"] == reviewed["id"] && now["preview"] == reviewed["preview"],
                    "The release differs from the reviewed notes"
                );
                return Ok(now);
            }
            "pack" => {
                self.check_release_tag()?;
                let raw = self.shell(line, s)?;
                return self.archive(&raw);
            }
            "npm" => {
                self.check_release_tag()?;
                let package = &self.b.vars["package"];
                let path = Path::new(string(package, "archive"));
                ensure!(
                    artifact(path)? == package["hash"],
                    "Package changed after review"
                );
                self.shell(line, s)?;
                self.undo_disabled = true;
                return Ok(true.into());
            }
            _ => bail!("Unknown release step"),
        }
        Ok(V::Null)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_versions_and_exact_default_branch() -> Result<()> {
        let v = stable("v2.4.9")?;
        for (choice, want) in [("patch", "2.4.10"), ("minor", "2.5.0"), ("major", "3.0.0")] {
            assert_eq!(bump(v.clone(), choice)?.to_string(), want);
        }
        assert!(bump(v, "latest").is_err());
        assert!(stable("v1.0.0-rc.1").is_err());
        assert!(stable("-not-a-tag").is_err());
        let refs = "ref: refs/heads/main\tHEAD\r\nabc123\tHEAD";
        default_matches(refs, "main", "abc123")?;
        assert!(default_matches(refs, "other", "abc123").is_err());
        assert!(default_matches(refs, "main", "different").is_err());
        Ok(())
    }

    #[test]
    fn reject_changed_assets_and_withhold_immutable_undo() -> Result<()> {
        let mut data = json!({"id":"one","tagName":"v1.2.3","body":"Approved notes","assets":[],"isImmutable":true,"isDraft":false});
        let verified = notes(&data.to_string(), "v1.2.3", false)?;
        assert_eq!(verified["mutable"], false);
        assert!(notes(&data.to_string(), "v1.2.3", true).is_err());
        data["assets"] = json!([{"name":"new.zip"}]);
        assert!(notes(&data.to_string(), "v1.2.3", false).is_err());
        Ok(())
    }
}
