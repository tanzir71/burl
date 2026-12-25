//! Direct, public-key-only OpenSSH checks. Only ssh-keygen and ssh-add
//! run interactively. No private key or passphrase enters this worker.
use super::deploy::{RULES, valid_target, word};
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{
    io::Write,
    process::{Child, Command as Process, Stdio},
};

const LIMIT: u64 = 1024 * 1024;

fn regular(path: &Path) -> Result<()> {
    let info = fs::symlink_metadata(path)?;
    ensure!(info.is_file(), "Expected a regular file");
    Ok(())
}

fn read_text(path: &Path) -> Result<String> {
    regular(path)?;
    ensure!(path.metadata()?.len() <= LIMIT, "File exceeds 1 MiB");
    let data = fs::read_to_string(path)?;
    ensure!(!data.contains('\0'), "Expected a text file");
    Ok(data)
}

fn public_key(line: &str) -> Result<(&str, &str)> {
    ensure!(line.lines().count() == 1, "Expected one public key");
    let mut parts = line.split_whitespace();
    let kind = parts.next().context("No key type")?;
    let value = parts.next().context("No public key")?;
    ensure!(
        matches!(
            kind,
            "ssh-ed25519"
                | "ssh-rsa"
                | "ecdsa-sha2-nistp256"
                | "ecdsa-sha2-nistp384"
                | "ecdsa-sha2-nistp521"
        ) && STANDARD.decode(value)?.len() > 24,
        "Unsupported public key"
    );
    Ok((kind, value))
}

fn prepare_lists(original: &str, old: &str, new_key: &str) -> Result<(String, String)> {
    let (old_kind, old_blob) = public_key(old)?;
    let (kind, blob) = public_key(new_key)?;
    ensure!(
        old_blob != blob && kind == "ssh-ed25519",
        "Expected a fresh Ed25519 key"
    );
    let mut kept = String::new();
    let mut found = false;
    for line in original.split_inclusive('\n') {
        let parts = line.split_whitespace().collect::<Vec<_>>();
        if !line.trim_start().starts_with('#') {
            ensure!(!parts.contains(&blob), "The new key is already authorized");
            if parts.contains(&old_blob) {
                ensure!(
                    !found && parts.starts_with(&[old_kind, old_blob]),
                    "Expected one unrestricted old key. Refused a duplicate or restricted entry."
                );
                found = true;
                continue;
            }
        }
        kept.push_str(line);
    }
    ensure!(found, "The chosen old key is absent from authorized_keys");
    let append = |txt: &str| {
        format!(
            "{txt}{}{kind} {blob} burl\n",
            if txt.is_empty() || txt.ends_with('\n') {
                ""
            } else {
                "\n"
            }
        )
    };
    Ok((append(original), append(&kept)))
}

fn config(path: &Path) -> Result<Option<String>> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        _ => Ok(Some(read_text(path)?)),
    }
}

// Preserve unrelated hosts. Fail closed on ambiguous host patterns, includes,
// or a destination whose normal login would use a different route.
fn revise_config(original: &str, target: &str, old: &str, new_name: &str) -> Result<String> {
    let (user, host) = target.split_once('@').context("Use user@hostname")?;
    let mut inside = false;
    let mut in_block = false;
    let mut seen = false;
    let mut identity = false;
    let mut out = String::new();
    let newline = if original.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    for line in original.split_inclusive('\n') {
        let data = line.split('#').next().unwrap().trim();
        let mut fields = data.split_whitespace();
        let option = fields.next().unwrap_or("").to_ascii_lowercase();
        let value = fields.next().unwrap_or("");
        ensure!(
            !option.contains('=') && !matches!(option.as_str(), "match" | "include"),
            "Complex SSH config. Update it manually."
        );
        if option == "host" {
            in_block = true;
            ensure!(
                word(value) && fields.next().is_none(),
                "Use a simple one-host SSH config"
            );
            inside = host.eq_ignore_ascii_case(value);
            if inside {
                ensure!(!seen, "Duplicate Host block");
                seen = true;
            }
        } else if !in_block && !option.is_empty() {
            bail!("Global SSH options require a manual config review.");
        } else if inside {
            match option.as_str() {
                "identityfile" => {
                    ensure!(
                        !identity && value == format!("~/.ssh/{old}") && fields.next().is_none(),
                        "The configured identity does not match the selected old key"
                    );
                    identity = true;
                    out.push_str(&line.replacen(value, &format!("~/.ssh/{new_name}"), 1));
                    continue;
                }
                "hostname" if value.eq_ignore_ascii_case(host) => {}
                "user" if value == user => {}
                "port" if value == "22" => {}
                "identitiesonly" if value.eq_ignore_ascii_case("yes") => {}
                "" => {}
                _ => bail!(
                    "The existing host has additional settings. Kept the SSH config unchanged."
                ),
            }
        }
        out.push_str(line);
    }
    if seen {
        ensure!(identity, "Expected the old IdentityFile in this Host block");
    } else {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push_str(newline);
        }
        out.push_str(&format!("Host {host}{newline}    User {user}{newline}    IdentityFile ~/.ssh/{new_name}{newline}    IdentitiesOnly yes{newline}"));
    }
    Ok(out)
}

fn update_config(path: &Path, expected: Option<&str>, next: Option<&str>) -> Result<()> {
    ensure!(
        config(path)?.as_deref() == expected,
        "SSH config changed since review"
    );
    if let Some(data) = next {
        let mut file = tempfile::NamedTempFile::new_in(path.parent().context("Missing .ssh")?)?;
        file.write_all(data.as_bytes())?;
        file.as_file().sync_all()?;
        if expected.is_some() {
            ensure!(config(path)?.as_deref() == expected, "SSH config changed");
            file.persist(path)?;
        } else {
            file.persist_noclobber(path)?;
        }
    } else if expected.is_some() {
        fs::remove_file(path)?;
    }
    Ok(())
}

// One authenticated SFTP channel stays open for the second login test and
// rollback. A local mkdir acknowledges a completed batch operation. In batch
// mode OpenSSH stops on transfer, chmod or rename failure before the marker.
struct Channel {
    child: Child,
    dir: PathBuf,
    bindings: Bindings,
    serial: usize,
}
impl Drop for Channel {
    fn drop(&mut self) {
        self.child.stdin.take();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Channel {
    fn connect(mut cmd: Process, dir: &Path, key: &V) -> Result<Self> {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        let child = cmd
            .current_dir(dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(Self {
            child,
            dir: dir.to_owned(),
            bindings: Bindings::new(json!({"key":key})),
            serial: 0,
        })
    }

    fn op(&mut self, code: &str) -> Result<()> {
        let template = RULES["transfer"]
            .get(code)
            .context("Unknown SFTP operation")?;
        let command = self.bindings.raw(template)?;
        self.checked(&command)
    }
    fn checked(&mut self, line: &str) -> Result<()> {
        ensure!(
            !line.contains(['\n', '\r', '\0']) && !line.starts_with('!'),
            "Expected one SFTP operation"
        );
        self.serial += 1;
        let marker = format!("ready-{}", self.serial);
        let done = self.dir.join(&marker);
        ensure!(!done.try_exists()?, "Unexpected SFTP marker");
        self.bindings.vars["marker"] = marker.into();
        let ack = self.bindings.raw(&RULES["transfer"]["ack"])?;
        let input = self.child.stdin.as_mut().context("SFTP session closed")?;
        writeln!(input, "{line}")?;
        writeln!(input, "{ack}")?;
        input.flush()?;
        let start = Instant::now();
        while !done.is_dir() {
            ensure!(
                self.child.try_wait()?.is_none(),
                "SFTP operation failed or recovery connection closed"
            );
            ensure!(
                start.elapsed() < Duration::from_secs(20),
                "SFTP timed out. Check the server before retrying."
            );
            thread::sleep(Duration::from_millis(25));
        }
        Ok(())
    }
    fn read(&mut self) -> Result<String> {
        self.op("read")?;
        read_text(&self.dir.join("observed"))
    }
    fn backup(&mut self, original: &str) -> Result<()> {
        fs::write(self.dir.join("original"), original)?;
        for code in ["save", "secure_copy", "check_copy"] {
            self.op(code)?;
        }
        ensure!(
            read_text(&self.dir.join("saved"))? == original,
            "The backup does not match authorized_keys"
        );
        Ok(())
    }
    fn replace(&mut self, expected: &str, next: &str) -> Result<()> {
        ensure!(
            self.read()? == expected,
            "Server keys changed. Refused to overwrite them."
        );
        fs::write(self.dir.join("proposed"), next)?;
        self.op("upload")?;
        self.op("secure_stage")?;
        ensure!(
            self.read()? == expected,
            "Server keys changed during review"
        );
        self.op("install")?;
        ensure!(
            self.read()? == next,
            "Could not confirm authorized_keys after the change"
        );
        Ok(())
    }
}

pub(super) struct Rotation {
    session: Channel,
    before: String,
    both: String,
    after: String,
    previous: Option<String>,
    config: String,
    retired: bool,
}

impl Worker {
    fn key_directory(&self) -> Result<PathBuf> {
        let path = self.home.join(".ssh");
        let m = fs::symlink_metadata(&path).context("No .ssh directory")?;
        ensure!(m.is_dir(), "Expected a regular .ssh directory");
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            ensure!(
                m.file_attributes() & 0x400 == 0,
                "Refused a linked .ssh directory"
            );
        }
        Ok(path)
    }

    fn key_details(&mut self) -> Result<V> {
        let target = self.ask_value(
            "Which account on your server?".into(),
            "Known user@hostname on port 22, with your old key loaded in ssh-agent".into(),
        )?;
        ensure!(
            target.contains('@') && valid_target(&target),
            "Expected user@hostname"
        );
        let dir = self.key_directory()?;
        let old = self.ask_value(
            "Which existing key should be retired?".into(),
            "Filename in .ssh, without .pub. Never paste a key.".into(),
        )?;
        ensure!(
            word(&old) && !old.ends_with(".pub"),
            "Expected one filename"
        );
        let current = read_text(&dir.join(format!("{old}.pub")))?;
        public_key(&current)?;
        let name = self.ask_value(
            "What name should the new key have?".into(),
            "Choose a new filename in .ssh, without .pub".into(),
        )?;
        ensure!(
            word(&name)
                && !name.ends_with(".pub")
                && !matches!(
                    name.to_ascii_lowercase().as_str(),
                    "config" | "known_hosts" | "authorized_keys" | "environment" | "rc"
                ),
            "Use a new key filename"
        );
        for file in [name.clone(), format!("{name}.pub")] {
            ensure!(
                fs::symlink_metadata(dir.join(file))
                    .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound),
                "The new key name is already in use"
            );
        }
        let previous = config(&dir.join("config"))?;
        revise_config(
            previous.as_deref().unwrap_or_default(),
            &target,
            &old,
            &name,
        )?;
        let mut nonce = [0; 16];
        getrandom::fill(&mut nonce).map_err(|_| anyhow::anyhow!("Could not name the backup"))?;
        let tag = format!("burl-{:032x}", u128::from_le_bytes(nonce));
        fs::write(self._temp.path().join("old.pub"), current)?;
        Ok(json!({"target":target,"file":format!("./{name}"),"old":old,"name":name,"tag":tag}))
    }

    fn key_tab(&mut self, line: &str, generate: bool) -> Result<V> {
        let dir = self.key_directory()?;
        let name = self.b.raw("{key.name}")?;
        let public = dir.join(format!("{name}.pub"));
        let private = dir.join(&name);
        if generate {
            for k in [private, public] {
                ensure!(
                    fs::symlink_metadata(k)
                        .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound),
                    "Stopped before overwriting an existing key"
                );
            }
        } else {
            regular(&private).context("Finish ssh-keygen in its tab first")?;
            let contents = read_text(&public)?;
            ensure!(
                public_key(&contents)?.0 == "ssh-ed25519",
                "Expected the new public key"
            );
            fs::write(self._temp.path().join("new.pub"), contents)?;
        }
        self.events.try_send(Event::NewTab {
            command: line.into(),
            cwd: dir,
            path: None,
        })?;
        Ok(V::Null)
    }

    fn identity(&self, name: &str) -> Result<String> {
        let line = self.b.fill(&RULES["rotation"][name], self.mode())?;
        let risk = self.risk(&line);
        ensure!(
            !risk.blocked() && !risk.admin && risk.network != name.ends_with("_agent"),
            "Invalid key check"
        );
        Ok(line)
    }

    fn agent_identity(&mut self, key: &str) -> Result<()> {
        let dir = self._temp.path().to_owned();
        regular(&dir.join(format!("{key}.pub")))?;
        let env = self.env.clone();
        let line = self.identity(&format!("{key}_agent"))?;
        let agent = process::run(&dir, &env, &line, Duration::from_secs(15), false, |_| {
            self.poll()
        })?;
        ensure!(
            agent.code == 0,
            "The {key} identity is not available in ssh-agent"
        );
        Ok(())
    }
    fn check_key(&mut self, key: &str, refused: bool) -> Result<()> {
        self.agent_identity(key)?;
        let dir = self._temp.path().to_owned();
        let env = self.env.clone();
        let line = self.identity(key)?;
        let result = process::run(&dir, &env, &line, Duration::from_secs(15), false, |_| {
            self.poll()
        })?;
        if refused {
            ensure!(
                login_refused(result.code, &result.err),
                "Could not confirm that the old identity was refused"
            );
        } else {
            ensure!(
                result.code == 0,
                "Identity check {key} failed. Check your agent and server access."
            );
        }
        Ok(())
    }

    pub(super) fn rotation_review(&self, s: &V) -> Result<String> {
        let risk = Risk::declared(s);
        ensure!(
            risk.level == Level::H && risk.network && s["always"] != true,
            "A key change requires review"
        );
        let mut lines=vec![self.b.raw("Server · {key.target}\nBackup · .ssh/authorized_keys.{key.tag}\nOld identity · {key.old}\nNew identity · {key.name}")?];
        if self.undoing {
            lines.push(
                "Use the open SFTP session to restore the verified backup. Check the old login."
                    .into(),
            );
        } else if s["id"] == "append" {
            lines.push(self.remote_command("rotation", "transfer")?);
            lines.push(
                "Keep the recovery session open. Restore the original file if verification fails."
                    .into(),
            );
        } else {
            lines.push(self.b.raw("Update ~/.ssh/config · IdentityFile ~/.ssh/{key.name}\nRestore the original server keys if verification fails.")?);
        }
        for op in ["old_agent", "old", "new_agent", "new"] {
            if !self.undoing || op.starts_with("old") {
                lines.push(self.identity(op)?);
            }
        }
        Ok(lines.join("\n"))
    }

    fn open_keys(&mut self) -> Result<Box<Rotation>> {
        self.agent_identity("new")?;
        self.check_key("old", false)?;
        let line = self.remote_command("rotation", "transfer")?;
        let mut args = line.split_ascii_whitespace();
        let mut client = Process::new(args.next().context("Missing sftp")?);
        client.args(args).envs(&self.env);
        let session = Channel::connect(client, self._temp.path(), &self.b.vars["key"])?;
        self.read_keys(session)
    }

    fn read_keys(&self, mut session: Channel) -> Result<Box<Rotation>> {
        let dir = self.key_directory()?;
        let old = self.b.raw("{key.old}")?;
        let name = self.b.raw("{key.name}")?;
        let previous = config(&dir.join("config"))?;
        let config = revise_config(
            previous.as_deref().unwrap_or_default(),
            &self.b.raw("{key.target}")?,
            &old,
            &name,
        )?;
        let key = |name: &str, label: &str| -> Result<String> {
            let value = read_text(&dir.join(format!("{name}.pub")))?;
            ensure!(
                value == read_text(&self._temp.path().join(format!("{label}.pub")))?,
                "Public key changed"
            );
            Ok(value)
        };
        let before = session.read()?;
        let (both, after) = prepare_lists(&before, &key(&old, "old")?, &key(&name, "new")?)?;
        session.backup(&before)?;
        Ok(Box::new(Rotation {
            session,
            before,
            both,
            after,
            previous,
            config,
            retired: false,
        }))
    }

    fn restore_keys(&mut self, r: &mut Rotation) -> Result<()> {
        let now = r.session.read()?;
        if now != r.before {
            ensure!(
                now == r.both || now == r.after,
                "Other server keys changed. Kept the current file."
            );
            r.session.replace(&now, &r.before)?;
        }
        self.check_key("old", false)
    }

    fn apply_keys(&mut self, r: &mut Rotation, retire: bool) -> Result<()> {
        let dir = self.key_directory()?;
        let path = dir.join("config");
        ensure!(
            config(&path)? == r.previous,
            "Local SSH configuration changed"
        );
        for (local, label) in [
            (self.b.raw("{key.old}")?, "old"),
            (self.b.raw("{key.name}")?, "new"),
        ] {
            ensure!(
                read_text(&dir.join(format!("{local}.pub")))?
                    == read_text(&self._temp.path().join(format!("{label}.pub")))?,
                "Public key changed"
            );
        }
        if retire {
            self.check_key("new", false)?;
            self.check_key("old", false)?;
        }
        let (expected, change) = if retire {
            (&r.both, &r.after)
        } else {
            (&r.before, &r.both)
        };
        self.ready()?;
        ensure!(
            r.session.read()? == *expected,
            "Server keys changed. Refused to overwrite them."
        );
        let result = (|| -> Result<()> {
            r.session.replace(expected, change)?;
            self.check_key("new", false)?;
            self.check_key("old", retire)?;
            ensure!(
                r.session.read()? == *change,
                "Server keys changed during login checks"
            );
            if retire {
                update_config(&path, r.previous.as_deref(), Some(&r.config))?;
                r.retired = true;
            }
            Ok(())
        })();
        if let Err(reason) = result {
            self.cleaning = true;
            let restoration = self.restore_keys(r);
            self.cleaning = false;
            match restoration {
                Ok(()) => bail!("{reason}. Original access restored and tested."),
                Err(e) => bail!(
                    "{reason}. Recovery could not be verified · {e}. Check the server backup · {}",
                    self.b.raw(".ssh/authorized_keys.{key.tag}")?
                ),
            }
        }
        Ok(())
    }

    pub(super) fn rotate_step(&mut self, s: &V, line: Option<&str>) -> Result<V> {
        if self.undoing {
            let mut r = self.rotation.take().context("Missing recovery session")?;
            let path = self.key_directory()?.join("config");
            if r.retired {
                ensure!(
                    config(&path)?.as_ref() == Some(&r.config),
                    "Local SSH config changed. Undo stopped."
                );
            }
            ensure!(
                r.session.read()? == if r.retired { &r.after } else { &r.both }.as_str(),
                "Server keys changed. Undo stopped."
            );
            self.restore_keys(&mut r)?;
            if r.retired {
                update_config(&path, Some(&r.config), r.previous.as_deref())?;
            }
            return Ok(V::Null);
        }
        match string(s, "id") {
            "setup" => return self.key_details(),
            "generate" | "load" => {
                return self.key_tab(
                    line.context("Missing OpenSSH command")?,
                    s["id"] == "generate",
                );
            }
            "append" | "retire" => {}
            _ => bail!("Unknown key operation"),
        }
        let retire = s["id"] == "retire";
        let mut r = if retire {
            self.rotation.take().context("Missing recovery session")?
        } else {
            self.open_keys()?
        };
        self.apply_keys(&mut r, retire)?;
        self.sheet.output = self
            .b
            .raw("Verified backup · .ssh/authorized_keys.{key.tag}")?;
        self.rotation = Some(r);
        Ok(true.into())
    }
}

fn login_refused(exit: i32, err: &str) -> bool {
    exit == 255
        && err
            .lines()
            .any(|l| l.contains("Permission denied (publickey") && l.trim_end().ends_with(")."))
}

#[cfg(test)]
mod tests;
