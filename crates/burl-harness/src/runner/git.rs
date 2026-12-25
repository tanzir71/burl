//! Shared read-only probes. A probe can never acquire write or network privileges.
use super::*;
use std::sync::LazyLock;

impl Worker {
    pub(super) fn git_read(&mut self, name: &str) -> Result<String> {
        static COMMANDS: LazyLock<BTreeMap<String, String>> = LazyLock::new(|| {
            toml::from_str(include_str!("../../../../rules/git.toml")).expect("Git probes")
        });
        let line = &self.b.fill(
            COMMANDS.get(name).context("Missing Git probe")?,
            self.mode(),
        )?;
        let risk = self.risk(line);
        ensure!(
            risk.level == Level::R && !risk.blocked() && !risk.network && !risk.admin,
            "Expected a local Git read"
        );
        let out = self.shell(line, &json!({"title":name}))?;
        ensure!(
            !out.contains('\u{fffd}'),
            "Git reported a name outside UTF-8"
        );
        Ok(out)
    }

    pub(super) fn git_root(&mut self) -> Result<()> {
        ensure!(
            Path::new(&self.git_read("root")?).canonicalize()? == self.cwd.canonicalize()?,
            "Open the root of this repository to continue"
        );
        self.env.insert("GIT_TERMINAL_PROMPT".into(), "0".into());
        Ok(())
    }
}
pub(super) fn oid(value: String) -> Result<String> {
    ensure!(
        matches!(value.len(), 40 | 64) && value.bytes().all(|b| b.is_ascii_hexdigit()),
        "Expected a single commit"
    );
    Ok(value)
}

pub(super) fn idle(dir: &Path) -> Result<()> {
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
        "Finish the current Git operation before continuing"
    );
    Ok(())
}
