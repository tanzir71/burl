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
            "/bin/bash" => {
                let script = root.join("burl.bash");
                fs::write(&script, include_bytes!("../../../shell/burl.bash"))?;
                cmd.arg("--rcfile");
                cmd.arg(script);
                cmd.arg("-i");
            }
            "/bin/zsh" => {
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
        } else {
            Ok(format!("\x1b[200~{line}\x1b[201~\r").into_bytes())
        }
    }
}
