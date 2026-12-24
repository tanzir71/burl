//! Build a private, per-session copy of the shipped hooks, including when
//! Burl is run outside the source tree. All I/O happens on the PTY worker.
use anyhow::{Result, ensure};
use portable_pty::CommandBuilder;
use std::{fs, path::PathBuf};
use tempfile::TempDir;

pub(crate) struct Scripts {
    dir: TempDir,
    line: PathBuf,
    powershell: bool,
    bash: bool,
    pub nonce: String,
}

impl Scripts {
    pub fn new() -> Result<Self> {
        let mut random = [0u8; 24];
        getrandom::fill(&mut random).map_err(|e| anyhow::anyhow!("shell nonce: {e}"))?;
        let mut builder = tempfile::Builder::new();
        builder.prefix("burl-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(fs::Permissions::from_mode(0o700));
        }
        let dir = builder.tempdir()?;
        let line = dir.path().join("input");
        fs::write(&line, "")?;
        Ok(Self {
            dir,
            line,
            powershell: false,
            bash: false,
            nonce: random.iter().map(|b| format!("{b:02x}")).collect(),
        })
    }

    pub fn configure(&mut self, name: &str, cmd: &mut CommandBuilder) -> Result<bool> {
        let root = self.dir.path();
        match name {
            "powershell.exe" | "pwsh.exe" => {
                self.powershell = true;
                let script = root.join("burl.ps1");
                fs::write(&script, include_bytes!("../../../shell/burl.ps1"))?;
                cmd.arg("-NoLogo");
                if name == "powershell.exe" {
                    cmd.args(["-ExecutionPolicy", "Bypass"]);
                }
                cmd.args(["-NoExit", "-Command"]);
                cmd.arg(format!(
                    ". '{}'",
                    script.to_string_lossy().replace('\'', "''")
                ));
            }
            "/bin/bash" | "git-bash" | "wsl.exe" => {
                self.bash = true;
                let script = root.join("burl.bash");
                fs::write(&script, include_bytes!("../../../shell/burl.bash"))?;
                let mut path = script.to_string_lossy().to_string();
                if name == "git-bash" {
                    path = path.replace('\\', "/");
                    cmd.env("BURL_HOST_PATH", "git");
                } else if name == "wsl.exe" {
                    let distro = std::env::var("BURL_WSL_DISTRO").unwrap_or_default();
                    ensure!(
                        !distro.is_empty()
                            && !distro.starts_with('-')
                            && distro
                                .chars()
                                .all(|c| c.is_ascii_alphanumeric() || "._- ".contains(c)),
                        "Set BURL_WSL_DISTRO to a distribution name"
                    );
                    cmd.args(["-d", &distro]);
                    if let Some(cwd) = cmd.get_cwd().cloned() {
                        cmd.arg("--cd");
                        cmd.arg(cwd);
                    }
                    // Use --exec, never a login shell interpreting a file path.
                    cmd.args(["--exec", "/bin/bash"]);
                    let mut vars = String::from(
                        "BURL_NONCE/u:BURL_HOST_PATH/u:BURL_LINE_FILE/up:TERM_PROGRAM/u:COLORTERM/u",
                    );
                    if let Ok(existing) = std::env::var("WSLENV") {
                        vars.push(':');
                        vars.push_str(&existing);
                    }
                    cmd.env("WSLENV", vars);
                    cmd.env("BURL_HOST_PATH", "wsl");
                    path = path.replace('\\', "/");
                    ensure!(
                        path.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
                            && path.get(1..3) == Some(":/"),
                        "WSL needs a local temporary drive"
                    );
                    path = format!("/mnt/{}{}", path[..1].to_ascii_lowercase(), &path[2..]);
                }
                cmd.arg("--rcfile");
                cmd.arg(path);
                cmd.arg("-i");
            }
            "/bin/zsh" | "/usr/bin/zsh" => {
                fs::write(
                    root.join("burl.zsh"),
                    include_bytes!("../../../shell/burl.zsh"),
                )?;
                fs::write(root.join(".zshrc"), include_bytes!("../../../shell/zshrc"))?;
                if let Some(zdot) = std::env::var_os("ZDOTDIR") {
                    cmd.env("BURL_ZDOTDIR", zdot);
                }
                cmd.env("ZDOTDIR", root);
                cmd.arg("-i");
            }
            "/bin/fish" | "/usr/bin/fish" => {
                fs::write(
                    root.join("burl.fish"),
                    include_bytes!("../../../shell/burl.fish"),
                )?;
                cmd.env("BURL_FISH", root.join("burl.fish"));
                cmd.args(["-i", "-C", "source \"$BURL_FISH\"; set -e BURL_FISH"]);
            }
            _ => return Ok(false),
        }
        cmd.env("BURL_NONCE", &self.nonce);
        cmd.env("BURL_LINE_FILE", &self.line);
        cmd.env_remove("BURL_KEEP_PROMPT");
        Ok(true)
    }

    pub fn submit(&self, line: &str) -> Result<Vec<u8>> {
        let line = line.replace("\r\n", "\n").replace('\r', "\n");
        ensure!(!line.trim().is_empty(), "Empty command");
        ensure!(
            !line
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\t')),
            "Control character in command"
        );
        // A literal Tab sent to the line editor would invoke completion.
        if !line.contains(['\n', '\t']) {
            return Ok(format!("{line}\r").into_bytes());
        }
        if self.powershell {
            fs::write(&self.line, line)?;
            Ok(b"\x1b[24;3~".to_vec())
        } else if self.bash {
            // Bash can split a single bracketed paste into multiple commands.
            // Source the same private file in the current interactive shell.
            fs::write(&self.line, line)?;
            Ok(b"builtin source \"$__burl_line\"\r".to_vec())
        } else {
            Ok(format!("\x1b[200~{line}\x1b[201~\r").into_bytes())
        }
    }
}
