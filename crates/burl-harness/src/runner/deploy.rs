//! Approved remote operations use a fixed list of separate commands.
//! SSH interprets arguments again on the server, so shell quoting alone
//! would be insufficient. Remote names must be single plain words.
use super::*;
use sha2::{Digest, Sha256};
use std::{io::Read, sync::LazyLock};

pub(super) fn word(s: &str) -> bool {
    s.len() <= 255
        && s.as_bytes()
            .first()
            .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

pub(super) fn valid_target(target: &str) -> bool {
    target
        .split_once('@')
        .map_or_else(|| word(target), |(user, host)| word(user) && word(host))
}

fn directory(path: &str) -> bool {
    path.len() <= 2048
        && path
            .strip_prefix('/')
            .is_some_and(|p| p.split('/').all(word))
}

pub(super) fn health_address(s: &str) -> Result<String> {
    let url = url::Url::parse(s)?;
    ensure!(
        matches!(url.scheme(), "http" | "https")
            && url.has_host()
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && !s.contains(['\n', '\r', '\\']),
        "Use an HTTP(S) health URL without credentials, query or fragment"
    );
    Ok(url.to_string())
}

fn available(raw: &str) -> Result<u64> {
    let fields = raw
        .lines()
        .last()
        .context("No space information")?
        .split_whitespace()
        .collect::<Vec<_>>();
    ensure!(
        fields.len() >= 6 && fields[4].ends_with('%'),
        "Unrecognized disk space report"
    );
    Ok(fields[3].parse::<u64>()?.saturating_mul(1024))
}

fn ordinary(path: &Path) -> Result<fs::Metadata> {
    let m = fs::symlink_metadata(path)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            m.file_attributes() & 0x400 == 0,
            "Refused a Windows link or junction"
        );
    }
    ensure!(
        m.is_file() || m.is_dir(),
        "Only ordinary build files can be uploaded"
    );
    Ok(m)
}

#[derive(Default)]
struct Bundle {
    files: BTreeMap<String, (u64, String)>,
    bytes: u64,
}

impl Bundle {
    fn scan(root: &Path, mut poll: impl FnMut() -> Result<()>) -> Result<Self> {
        let mut bundle = Self::default();
        let mut stack = vec![root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            ensure!(ordinary(&dir)?.is_dir(), "Expected a build directory");
            for file in fs::read_dir(dir)? {
                poll()?;
                let path = file?.path();
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .context("Non-UTF-8 filename")?
                    .to_lowercase();
                ensure!(
                    !name.chars().any(char::is_control)
                        && !matches!(
                            name.as_str(),
                            ".git"
                                | ".ssh"
                                | ".aws"
                                | ".npmrc"
                                | ".netrc"
                                | "id_rsa"
                                | "id_ed25519"
                                | "id_ecdsa"
                        )
                        && !name.starts_with(".env")
                        && ![".key", ".pem", ".pfx", ".p12", ".ppk"]
                            .iter()
                            .any(|ext| name.ends_with(ext)),
                    "Refused a sensitive or invalid build filename"
                );
                let meta = ordinary(&path)?;
                if meta.is_dir() {
                    stack.push(path);
                    continue;
                }
                let mut input = fs::File::open(&path)?;
                let mut digest = Sha256::new();
                let mut buf = [0u8; 32768];
                let mut size = 0u64;
                loop {
                    let n = input.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    digest.update(&buf[..n]);
                    size += n as u64;
                    poll()?;
                }
                ensure!(size == meta.len(), "Build changed while reading");
                bundle.bytes += size;
                bundle.files.insert(
                    path.strip_prefix(root)?.to_string_lossy().to_string(),
                    (size, burl_core::release::hex(&digest.finalize())),
                );
            }
        }
        ensure!(bundle.bytes > 0, "No build output to deploy");
        Ok(bundle)
    }
    fn digest(&self) -> String {
        let mut sum = Sha256::new();
        for (path, (_, hash)) in &self.files {
            sum.update(path);
            sum.update([0]);
            sum.update(hash);
        }
        burl_core::release::hex(&sum.finalize())
    }
}

pub(super) static RULES: LazyLock<BTreeMap<String, BTreeMap<String, String>>> =
    LazyLock::new(|| {
        toml::from_str(include_str!("../../../../rules/ssh.toml")).expect("SSH commands")
    });

impl Worker {
    pub(super) fn remote_command(&self, section: &str, key: &str) -> Result<String> {
        let template = RULES
            .get(section)
            .and_then(|r| r.get(key))
            .context("Missing remote operation")?;
        let line = self.b.fill(template, self.mode())?;
        let risk = self.risk(&line);
        ensure!(
            risk.network && !risk.admin && !risk.blocked(),
            "Refused remote operation"
        );
        Ok(line)
    }

    fn deployment(&mut self) -> Result<V> {
        let folder = self.ask_value(
            "Which build folder should be uploaded?".into(),
            "A folder inside this project, for example dist or build".into(),
        )?;
        let mut root = self.cwd.clone();
        for component in folder.replace('\\', "/").split('/') {
            ensure!(
                word(component),
                "Enter a relative build folder without .. or options"
            );
            root.push(component);
            ensure!(ordinary(&root)?.is_dir(), "Expected a build folder");
        }
        let bundle = Bundle::scan(&root, || self.poll())?;
        let temp = PathBuf::from(string(&self.b.vars, "temp"));
        fs::create_dir(&temp)?;
        for name in bundle.files.keys() {
            self.poll()?;
            let out = temp.join(name);
            fs::create_dir_all(out.parent().context("Invalid upload path")?)?;
            fs::copy(root.join(name), out)?;
        }
        let target = self.ask_value(
            "Which SSH server?".into(),
            "A known host alias or user@host. Use key-based access.".into(),
        )?;
        ensure!(valid_target(&target), "Enter an SSH alias or user@host");
        let app = self.ask_value(
            "Which absolute app directory on the server?".into(),
            "For example /srv/site, with current pointing inside releases".into(),
        )?;
        ensure!(
            directory(&app),
            "Use an absolute directory of plain names, without a trailing slash"
        );
        let health = health_address(&self.ask_value(
            "Which health URL should return 200?".into(),
            "Enter the full HTTP or HTTPS URL without credentials".into(),
        )?)?;
        let service = self.ask_value(
            "Which systemd user service should restart?".into(),
            "Enter a unit such as web.service, or none for static files".into(),
        )?;
        ensure!(
            service == "none" || (word(&service) && service.ends_with(".service")),
            "Expected a .service name or none"
        );
        let mut nonce = [0u8; 16];
        getrandom::fill(&mut nonce)
            .map_err(|_| anyhow::anyhow!("Could not create a release name"))?;
        let id = format!("burl-{:032x}", u128::from_le_bytes(nonce));
        let next = format!("{app}/releases/{id}");
        let upload = format!("{target}:{next}/");
        let source = format!("{}/.", temp.display());
        let listing = bundle
            .files
            .iter()
            .map(|(p, (n, _))| format!("{p} · {n} bytes"))
            .collect::<Vec<_>>()
            .join("\n");
        Ok(
            json!({"target":target,"folder":folder,"source":source,"health":health,"service":service,
          "current":format!("{app}/current"),"releases":format!("{app}/releases"),"next":next,
          "upload":upload,"staged":format!("{app}/current.{id}"),"rollback":format!("{app}/rollback.{id}"),
          "count":bundle.files.len(),"bytes":bundle.bytes,"digest":bundle.digest(),"files":listing}),
        )
    }

    fn deploy_keys(&self, s: &V) -> Result<Vec<&'static str>> {
        let risk = Risk::declared(s);
        ensure!(
            risk.level == Level::H && risk.network && s["always"] != true,
            "A deployment needs explicit confirmation"
        );
        let mut keys = if self.undoing {
            vec!["is_link", "read", "old_dir", "restore", "rollback"]
        } else {
            match string(s, "id") {
                "read" => vec!["is_link", "read", "space"],
                "upload" => vec!["is_link", "read", "create", "upload", "new_dir"],
                "switch" => vec!["is_link", "read", "new_dir", "link", "swap"],
                _ => bail!("Missing deployment plan"),
            }
        };
        let restart = self.b.vars["server"]["service"] != "none";
        if (self.undoing || s["id"] == "switch") && restart {
            keys.push("restart");
        }
        if s["id"] == "switch" && !self.undoing {
            keys.extend(["old_dir", "restore", "rollback"]);
            if restart {
                keys.push("restart");
            }
        }
        Ok(keys)
    }

    pub(super) fn deploy_review(&self, s: &V) -> Result<String> {
        let steps = self.deploy_keys(s)?;
        let mut lines = Vec::new();
        for key in steps {
            if key == "old_dir" && !self.undoing {
                lines.push("On failure, restore the previous release".into());
            }
            lines.push(self.remote_command("deploy", key)?);
        }
        if s["id"] == "upload" {
            lines.push(self.b.raw("Files in {server.folder}\n{server.files}")?);
        }
        if self.undoing || s["id"] == "switch" {
            lines.push(self.b.raw("Health check · {server.health}")?);
        }
        Ok(lines.join("\n"))
    }

    fn remote_deploy(&mut self, s: &V, key: &str) -> Result<String> {
        ensure!(
            self.deploy_keys(s)?.contains(&key),
            "Operation was not reviewed"
        );
        let line = self.remote_command("deploy", key)?;
        let timeout = if key == "upload" {
            seconds(s, "timeout_s", 600)
        } else {
            Duration::from_secs(20)
        };
        let (cwd, env) = (self.cwd.clone(), self.env.clone());
        // After a switch, recovery is covered by that switch's explicit
        // confirmation. A closed run sheet must not interrupt recovery.
        let out = process::run(&cwd, &env, &line, timeout, false, |_| self.poll())?;
        ensure!(
            out.code == 0,
            "Server operation {key} failed · exit {} · {}",
            out.code,
            out.err
        );
        Ok(out.out)
    }

    fn live_target(&mut self, s: &V) -> Result<String> {
        self.remote_deploy(s, "is_link")?;
        let path = self.remote_deploy(s, "read")?;
        let parent = self.b.raw("{server.releases}/")?;
        ensure!(
            path.strip_prefix(&parent).is_some_and(word),
            "Current must point to a release inside {parent}"
        );
        Ok(path)
    }

    fn health(&mut self, s: &V) -> Result<()> {
        let url = health_address(string(&self.b.vars["server"], "health"))?;
        self.verify_health(s, &url)
    }
    pub(super) fn verify_health(&mut self, s: &V, url: &str) -> Result<()> {
        let limit = seconds(s, "max_s", 60);
        let interval = Duration::from_millis(s["every_ms"].as_u64().unwrap_or(1000));
        let start = Instant::now();
        let client = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(3)))
            .build()
            .new_agent();
        let mut consecutive = 0;
        loop {
            self.poll()?;
            ensure!(start.elapsed() < limit, "Health check timed out");
            let ok = client
                .get(url)
                .call()
                .is_ok_and(|r| r.status().as_u16() == 200);
            consecutive = if ok { consecutive + 1 } else { 0 };
            self.sheet.output = format!("{url} · {consecutive}/3 consecutive HTTP 200 responses");
            self.notify();
            if consecutive == 3 && start.elapsed() <= limit {
                return Ok(());
            }
            let pause = Instant::now();
            while pause.elapsed() < interval && start.elapsed() < limit {
                self.poll()?;
                thread::sleep(Duration::from_millis(50));
            }
        }
    }

    fn check_target(&mut self, s: &V, expected: &str) -> Result<()> {
        ensure!(
            self.live_target(s)? == expected,
            "The live release changed. Stopped without replacing it."
        );
        Ok(())
    }

    fn restart(&mut self, s: &V) -> Result<()> {
        if self.b.vars["server"]["service"] != "none" {
            self.remote_deploy(s, "restart")?;
        }
        Ok(())
    }

    fn restore_release(&mut self, s: &V, previous: &str, next: &str) -> Result<()> {
        let current = self.live_target(s)?;
        if current == previous && !self.undoing {
            return Ok(());
        }
        ensure!(
            current == next,
            "A different release is live. Refused to overwrite it."
        );
        self.remote_deploy(s, "old_dir")?;
        self.remote_deploy(s, "restore")?;
        self.check_target(s, next)?;
        self.remote_deploy(s, "rollback")?;
        self.restart(s)?;
        self.check_target(s, previous)
    }

    fn switch_release(&mut self, s: &V, previous: &str, next: &str) -> Result<()> {
        self.check_target(s, previous)?;
        self.remote_deploy(s, "new_dir")?;
        self.remote_deploy(s, "link")?;
        self.ready()?;
        self.check_target(s, previous)?;
        let switched = (|| -> Result<()> {
            self.remote_deploy(s, "swap")?;
            self.check_target(s, next)?;
            self.restart(s)?;
            self.health(s)?;
            self.check_target(s, next)
        })();
        if let Err(cause) = switched {
            self.cleaning = true;
            let recovered = self.restore_release(s, previous, next);
            self.cleaning = false;
            match recovered {
                Ok(()) => bail!("{cause}. Previous release verified · {previous}"),
                Err(err) => bail!(
                    "{cause}. Could not verify rollback to {previous} · {err}. Check the server now."
                ),
            }
        }
        Ok(())
    }

    pub(super) fn deploy_step(&mut self, s: &V, line: Option<&str>) -> Result<V> {
        if !self.undoing {
            match string(s, "id") {
                "build" => {
                    let path = self.cwd.join("package.json");
                    ensure!(ordinary(&path)?.is_file(), "Open an npm project first");
                    let pkg: V = serde_json::from_slice(&fs::read(path)?)?;
                    ensure!(
                        pkg["scripts"]["build"]
                            .as_str()
                            .is_some_and(|v| !v.trim().is_empty()),
                        "Missing npm build script"
                    );
                    self.shell(line.context("Missing build command")?, s)?;
                    return Ok(V::Null);
                }
                "setup" => return self.deployment(),
                "read" => {
                    let previous = self.live_target(s)?;
                    let space = available(&self.remote_deploy(s, "space")?)?;
                    ensure!(
                        space
                            >= self.b.vars["server"]["bytes"]
                                .as_u64()
                                .context("No upload size")?,
                        "Insufficient disk space on the server"
                    );
                    return Ok(previous.into());
                }
                _ => {}
            }
        }
        let previous = self.b.raw("{previous}")?;
        let next = self.b.raw("{server.next}")?;
        if self.undoing {
            self.restore_release(s, &previous, &next)?;
            self.health(s)?;
            self.check_target(s, &previous)?;
            return Ok(V::Null);
        }
        match string(s, "id") {
            "upload" => {
                self.check_target(s, &previous)?;
                let path = PathBuf::from(string(&self.b.vars, "temp"));
                let expected = self.b.raw("{server.digest}")?;
                ensure!(
                    Bundle::scan(&path, || self.poll())?.digest() == expected,
                    "Staged files changed after review"
                );
                self.remote_deploy(s, "create")?;
                self.remote_deploy(s, "upload")?;
                self.remote_deploy(s, "new_dir")?;
                Ok(true.into())
            }
            "switch" => {
                self.switch_release(s, &previous, &next)?;
                Ok(next.into())
            }
            _ => bail!("Unknown deployment step"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn remote_inputs_are_plain_words() {
        for bad in [
            "host x",
            "-o",
            "user@@host",
            "alice@-flag",
            "foo;id",
            "a$HOME",
            "h\n",
            "foo:22",
            "*",
            "..",
        ] {
            assert!(!valid_target(bad), "{bad}")
        }
        assert!(valid_target("web@shop.example.org"));
        assert!(directory("/srv/My-App_1.2"));
        for bad in [
            "/",
            "/a/../b",
            "//etc",
            "home/me",
            "/srv/a;kill",
            "/srv/$(x)",
        ] {
            assert!(!directory(bad));
        }
        for bad in [
            "ftp://localhost/",
            "https://user@example.invalid/",
            "http://host/?key=test",
            "https://host/#hidden",
        ] {
            assert!(health_address(bad).is_err());
        }
        assert_eq!(available("Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/sdb 100 1 99 1% /app").unwrap(),99*1024);
        assert!(available("unrecognized").is_err());
    }
    #[test]
    fn review_detects_changes_and_excludes_private_files() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let scan = || Bundle::scan(dir.path(), || Ok(()));
        assert!(scan().is_err());
        fs::write(dir.path().join("file"), "A")?;
        let before = scan()?.digest();
        fs::write(dir.path().join("file"), "B")?;
        assert_ne!(before, scan()?.digest());
        for file in [".ENV.production", "id_ed25519", "server.pem", ".npmrc"] {
            let path = dir.path().join(file);
            fs::write(&path, "fixture")?;
            assert!(scan().is_err());
            fs::remove_file(path)?;
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.path(), dir.path().join("loop"))?;
            assert!(scan().is_err());
        }
        Ok(())
    }
}
