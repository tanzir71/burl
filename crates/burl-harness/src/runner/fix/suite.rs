use super::*;
use regex::Regex;
use serde::Deserialize;

#[derive(Deserialize)]
struct Config {
    suite: Vec<Suite>,
}
#[derive(Deserialize)]
pub(in crate::runner) struct Suite {
    pub kind: String,
    markers: Vec<String>,
    pub command: String,
    #[serde(default)]
    aliases: Vec<String>,
    one: String,
    pub extensions: Vec<String>,
}
pub(in crate::runner) struct Report {
    pub count: usize,
    pub failed: usize,
    pub passed: usize,
    pub name: String,
    pub error: String,
    pub location: String,
}
fn total(output: &str, pattern: &str) -> usize {
    Regex::new(pattern)
        .unwrap()
        .captures_iter(output)
        .filter_map(|c| c[1].parse::<usize>().ok())
        .sum()
}
impl Suite {
    pub fn detect(root: &Path) -> Result<Self> {
        let config: Config = toml::from_str(include_str!("../../../../../rules/tests.toml"))?;
        let path = root.join(".burl/memory.md");
        let memory = if !path.is_symlink() && !root.join(".burl").is_symlink() {
            fs::read_to_string(path).unwrap_or_default()
        } else {
            String::new()
        };
        let known = memory
            .lines()
            .filter_map(|l| {
                l.trim_start_matches(['-', ' '])
                    .strip_prefix("Tests run with ")
            })
            .next()
            .map(|l| {
                l.split(',')
                    .next()
                    .unwrap()
                    .trim()
                    .trim_matches(['.', '\x60'])
            });
        let matches = |s: &Suite| {
            s.markers.iter().any(|m| {
                glob::Pattern::new(m).is_ok_and(|pat| {
                    fs::read_dir(root).is_ok_and(|mut list| {
                        list.any(|v| v.is_ok_and(|e| pat.matches_path(Path::new(&e.file_name()))))
                    })
                })
            })
        };
        let s = if let Some(cmd) = known {
            config
                .suite
                .into_iter()
                .find(|s| s.command == cmd || s.aliases.iter().any(|k| k == cmd))
                .context("Unsupported test command in project memory")?
        } else {
            config
                .suite
                .into_iter()
                .find(matches)
                .context("Open a Rust, Node or Python project with a known test command")?
        };
        if s.kind == "node"
            && let Ok(pkg) = fs::read_to_string(root.join("package.json"))
        {
            let package: V = serde_json::from_str(&pkg)?;
            if let Some(cmd) = package["scripts"]["test"].as_str() {
                ensure!(
                    cmd.trim() == "node --test" || cmd.trim() == s.command,
                    "This project needs a different JavaScript test runner"
                )
            }
        }
        Ok(s)
    }
    pub fn single(&self, name: &str) -> Result<String> {
        ensure!(
            !name.is_empty()
                && !name.starts_with('-')
                && name.len() < 256
                && !name.contains(['\n', '\r', '\0']),
            "Invalid test name"
        );
        let name = if self.kind == "node" {
            format!("^{}$", regex::escape(name))
        } else {
            name.into()
        };
        let arg = burl_core::template::quote(
            &name,
            if cfg!(windows) {
                Mode::PowerShell
            } else {
                Mode::Bash
            },
        )?;
        Ok(self.one.replace("{name}", &arg))
    }
    pub fn report(&self, raw: &str) -> Result<Report> {
        let out = Regex::new(r"\x1b\[[0-9;]*m")?
            .replace_all(raw, "")
            .replace('\r', "");
        let find = |pattern: &str| {
            Regex::new(pattern)
                .unwrap()
                .captures(&out)
                .map(|c| c[1].to_owned())
                .unwrap_or_default()
        };
        let (name, passed, failed, location) = match self.kind.as_str() {
            "rust" => (
                find(r"(?m)^test (\S+) \.\.\. FAILED$"),
                total(&out, r"(?m)^test result: [^ ]+ (\d+) passed;"),
                total(&out, r"passed; (\d+) failed;"),
                find(r"panicked at ([^\n]+?:\d+):\d+"),
            ),
            "node" => (
                find(r"(?m)^not ok \d+ - (.+)$"),
                total(&out, r"(?m)^# pass (\d+)"),
                total(&out, r"(?m)^# fail (\d+)"),
                find(r#"location: ['"]?(.+?:\d+):\d+"#),
            ),
            "pytest" => (
                find(r"(?m)^FAILED (\S+)"),
                total(&out, r"(\d+) passed"),
                total(&out, r"(\d+) failed"),
                find(r"(?m)^([^\n]+\.py:\d+): "),
            ),
            "unittest" => {
                let name = find(r"(?m)^(?:FAIL|ERROR): \S+ \(([^)]+)\)");
                let n = total(&out, r"(?m)^Ran (\d+) tests?");
                let fail = total(&out, r"(?:failures|errors)=(\d+)");
                let skipped = total(&out, r"skipped=(\d+)");
                let loc = find(r#"File "([^"\n]+\.py", line \d+)"#).replace("\", line ", ":");
                (name, n.saturating_sub(fail + skipped), fail, loc)
            }
            _ => bail!("Unknown test runner"),
        };
        let count = passed + failed;
        ensure!(count > 0, "Could not verify how many tests ran");
        let error=Regex::new(r"(?m)^(?:assertion | *left:| *right:| *error:| *expected:| *actual:| *E +|(?:Assertion|Value|Type|Index|Key|Runtime)Error:|.*panicked at ).*$")?
            .find_iter(&out).take(40).map(|m|m.as_str()).collect::<Vec<_>>().join("\n");
        Ok(Report {
            count,
            failed,
            passed,
            name,
            error,
            location,
        })
    }
}
impl Report {
    pub fn fingerprint(&self) -> String {
        Regex::new(r"([A-Za-z]:)?[^\s]*[/\\][^\s]*|\d+")
            .unwrap()
            .replace_all(&self.error, "")
            .into_owned()
    }
}
