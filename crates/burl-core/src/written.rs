//! Accept a literal argv pipeline, never shell source from a model.
//! The runner resolves paths before re-quoting each argument and rechecking
//! the final line with the same parser and risk gate as a hand-written skill.
use crate::{
    risk::Gate,
    template::{Mode, quote},
};
use anyhow::{Result, ensure};
use std::sync::LazyLock;

static CHECKS: LazyLock<toml::Value> =
    LazyLock::new(|| toml::from_str(include_str!("../../../rules/written.toml")).unwrap());
pub fn listed(key: &str, word: &str) -> bool {
    CHECKS[key]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v.as_str().unwrap().eq_ignore_ascii_case(word))
}
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub name: String,
    pub args: Vec<String>,
}
impl Part {
    pub fn line(&self, pwsh: bool) -> Result<String> {
        self.with_arrays(pwsh, &[])
    }
    pub fn with_arrays(&self, pwsh: bool, commas: &[usize]) -> Result<String> {
        let mut line = self.name.clone();
        for (i, word) in self.args.iter().enumerate() {
            let arg = if pwsh && (commas.contains(&i) || commas.contains(&(i + 1))) {
                let literal = quote(word, Mode::PowerShell)?;
                if literal.starts_with('\'') {
                    literal
                } else {
                    format!("'{literal}'")
                }
            } else if word.starts_with('-')
                && word.len() > 1
                && word
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_=:./+".contains(&b))
            {
                word.clone()
            } else {
                quote(word, if pwsh { Mode::PowerShell } else { Mode::Bash })?
            };
            line.push(if pwsh && commas.contains(&i) {
                ','
            } else {
                ' '
            });
            line.push_str(&arg);
        }
        Ok(line)
    }
}
pub fn parse(gate: &Gate<'_>, raw: &str) -> Result<Vec<Part>> {
    ensure!(
        !raw.is_empty() && raw.len() < 8192 && !raw.chars().any(char::is_control),
        "Expected one line"
    );
    let risk = gate.check(raw);
    ensure!(!risk.invalid, "Could not parse the command");
    ensure!(
        !risk.blocked(),
        "Refused a protected target or a step hiding errors"
    );
    let mut parts = vec![];
    let mut words = vec![];
    let mut word = String::new();
    let mut quoted = None;
    let mut started = false;
    for c in raw.chars().chain(['|']) {
        if quoted == Some(c) {
            quoted = None;
            continue;
        }
        if let Some(q) = quoted {
            ensure!(
                q == '\'' || !matches!(c, '$' | '\x60'),
                "Use literal values"
            );
            word.push(c);
            continue;
        }
        if matches!(c, '\'' | '"') {
            ensure!(!started, "Quote the full argument");
            quoted = Some(c);
            started = true;
            continue;
        }
        if c.is_whitespace() || c == '|' {
            if started {
                words.push(std::mem::take(&mut word));
                started = false;
            }
            if c == '|' {
                ensure!(!words.is_empty(), "Missing command");
                let name = words.remove(0);
                ensure!(
                    name.starts_with(|c: char| c.is_ascii_alphanumeric())
                        && name
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || b"._+-".contains(&c)),
                    "Use an installed program name"
                );
                let canonical = gate.name(&name);
                let info_only = listed("help", &canonical)
                    && matches!(words.as_slice(),[arg] if matches!(arg.as_str(),"--version"|"--help"));
                ensure!(
                    info_only
                        || !crate::risk::indirect(&canonical) && !listed("indirect", &canonical),
                    "Use a direct program, without a shell or interpreter"
                );
                parts.push(Part {
                    name,
                    args: std::mem::take(&mut words),
                });
            }
        } else {
            ensure!(
                !";&<>(){}$\x60#@".contains(c) && (gate.pwsh || c != '\\'),
                "Only literal arguments and one pipeline are allowed"
            );
            started = true;
            word.push(c)
        }
    }
    ensure!(quoted.is_none() && !parts.is_empty(), "Unclosed quote");
    Ok(parts)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn literal_argv() {
        let gate = Gate::new(false, "/tmp/work", "/home/test");
        for line in [
            "echo hi && ls",
            "ls; pwd",
            "echo $(date)",
            "echo hi | sh",
            "echo hi > out",
            "ls 'unclosed",
            "ls\npwd",
            "ls || pwd",
            "git status &",
        ] {
            assert!(parse(&gate, line).is_err(), "{line}");
        }
        assert!(parse(&gate, "python --version").is_ok());
        assert!(parse(&gate, "python -c 'print(1)'").is_err());
        let parts = parse(&gate, "cat 'my file' | head -n 3").unwrap();
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].line(false).unwrap(), "cat 'my file'");
        let gate = Gate::new(true, "C:/work", "C:/home");
        assert!(parse(&gate, "Get-Content 'my file.txt' | Select-Object -First 1").is_ok());
        assert!(parse(&gate, "Get-Item .; Get-Process").is_err());
        let list = Part {
            name: "cat".into(),
            args: vec!["first note.txt".into(), "second.txt".into()],
        }
        .with_arrays(true, &[1])
        .unwrap();
        assert!(!gate.check(&list).blocked(), "{list}");
        assert!(parse(&gate, "Invoke-Expression 'dir'").is_err());
        assert!(parse(&gate, "Remove-Item -Recurse C:/").is_err());
        assert!(parse(&gate, "Remove-Item ./file -ea SilentlyContinue").is_err());
        assert!(parse(&gate, "Remove-Item ./file -ErrorAction:SilentlyContinue").is_err());
        assert_eq!(
            gate.programs("Get-Process | Select-Object -First 1")
                .unwrap()
                .len(),
            2
        );
    }
}
