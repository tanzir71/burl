use super::*;
use regex::Regex;
use std::io::Write;
use std::process::Stdio;

fn git(root: &Path, args: &[&str]) -> Result<String> {
    let mut c = std::process::Command::new("git");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000);
    }
    let out = c
        .current_dir(root)
        .stdin(Stdio::null())
        .args(args)
        .output()?;
    ensure!(
        out.status.success(),
        "Git could not {}. Open a repository with a commit.",
        args[0]
    );
    Ok(String::from_utf8(out.stdout)?)
}
pub(super) fn snapshot(root: &Path) -> Result<String> {
    ensure!(
        git(root, &["rev-parse", "--show-prefix"])?
            .trim()
            .is_empty(),
        "Run /fix at the project root"
    );
    let dirty = git(root, &["stash", "create"])?;
    let head = git(root, &["rev-parse", "--verify", "HEAD"])?;
    let hash = if dirty.trim().is_empty() {
        head.trim()
    } else {
        dirty.trim()
    };
    let mut id = [0u8; 8];
    getrandom::fill(&mut id).map_err(|_| anyhow::anyhow!("No restore point ID"))?;
    let name = format!("refs/burl/{:016x}", u64::from_le_bytes(id));
    git(root, &["update-ref", &name, hash, ""])?;
    Ok(name)
}
pub(super) struct Source {
    pub file: String,
    pub mixed: bool,
    pub location: String,
    pub assertion: String,
    pub function: String,
    original: String,
    start: usize,
    end: usize,
    root: PathBuf,
    reference: String,
}
pub(super) struct Change {
    pub display: String,
    after: String,
}
fn test_file(name: &str) -> bool {
    let leaf = name.rsplit('/').next().unwrap_or_default();
    name.split('/')
        .any(|p| matches!(p, "tests" | "test" | "__tests__"))
        || leaf.starts_with("test_")
        || leaf.ends_with("_test.py")
        || leaf.contains(".test.")
        || leaf.contains(".spec.")
}
fn file_path(root: &Path, file: &str) -> Result<PathBuf> {
    let path = root.join(file);
    ensure!(
        !path.is_symlink()
            && path.is_file()
            && path.metadata()?.len() <= 1_000_000
            && path.canonicalize()? == path
            && path.starts_with(root),
        "Only regular project source files can be patched"
    );
    Ok(path)
}
fn read(root: &Path, file: &str) -> Result<String> {
    Ok(fs::read_to_string(file_path(root, file)?)?)
}
fn lf(s: &str) -> String {
    s.replace("\r\n", "\n")
}
fn body_end(lines: &[&str], start: usize, py: bool) -> Option<usize> {
    let indent = lines[start].len() - lines[start].trim_start().len();
    if py {
        let mut end = (start + 1..lines.len())
            .find(|&i| {
                !lines[i].trim().is_empty()
                    && lines[i].len() - lines[i].trim_start().len() <= indent
            })
            .unwrap_or(lines.len());
        while end > start + 1 && lines[end - 1].trim().is_empty() {
            end -= 1
        }
        return Some(end);
    }
    let mut braces = 0;
    let mut opened = false;
    for (i, line) in lines.iter().enumerate().skip(start) {
        for c in line.chars() {
            if c == '{' {
                opened = true;
                braces += 1
            }
            if c == '}' {
                braces -= 1
            }
        }
        if opened && braces == 0 {
            return Some(i + 1);
        }
    }
    None
}
impl Source {
    pub fn find(
        root: &Path,
        reference: &str,
        suite: &suite::Suite,
        report: &suite::Report,
    ) -> Result<Self> {
        let root = root.canonicalize()?;
        let files = git(&root, &["ls-files", "-z"])?;
        let mut docs = vec![];
        let mut bytes = 0;
        for file in files.split('\0').filter(|f| {
            f.rsplit_once('.')
                .is_some_and(|(_, e)| suite.extensions.iter().any(|ext| ext == e))
        }) {
            if file
                .split('/')
                .any(|s| matches!(s, "vendor" | "node_modules" | "target" | ".venv"))
            {
                continue;
            }
            let Ok(src) = read(&root, file) else { continue };
            bytes += src.len();
            ensure!(bytes <= 32_000_000, "Select a smaller project for /fix");
            docs.push((file, src));
        }
        let test = report
            .name
            .rsplit([':', '.'])
            .next()
            .unwrap_or(&report.name);
        let location = report.location.replace('\\', "/");
        let path = location.rsplit_once(':').map_or("", |v| v.0);
        let (test_path, test_src) = docs
            .iter()
            .find(|(p, _)| path == *p || path.ends_with(&format!("/{p}")))
            .or_else(|| docs.iter().find(|(p, s)| test_file(p) && s.contains(test)))
            .context("Cannot locate the failing test in tracked files")?;
        let pos = test_src
            .find(test)
            .context("Test name missing from the reported file")?;
        let line = test_src[..pos].lines().count().max(1);
        let calls = Regex::new(r"\b([A-Za-z_]\w*)\s*\(")?;
        let test_code = test_src[pos..]
            .lines()
            .take(12)
            .collect::<Vec<_>>()
            .join("\n");
        let names = calls
            .captures_iter(&test_code)
            .map(|c| c[1].to_owned())
            .filter(|s| s != test)
            .collect::<Vec<_>>();
        let declaration = Regex::new(
            r"^\s*(?:(?:pub(?:\(crate\))?|export|async|const|unsafe)\s+)*(?:fn|def|function)\s+([A-Za-z_]\w*)\s*\(",
        )?;
        let mut candidates = vec![];
        for (file, src) in &docs {
            if test_file(file) {
                continue;
            }
            let lines = src.lines().collect::<Vec<_>>();
            for (start, code) in lines.iter().enumerate() {
                let Some(cap) = declaration.captures(code) else {
                    continue;
                };
                let Some(rank) = names.iter().position(|n| n == &cap[1]) else {
                    continue;
                };
                if start > 0 && lines[start - 1].contains("#[test]") {
                    continue;
                }
                let Some(end) = body_end(&lines, start, file.ends_with(".py")) else {
                    continue;
                };
                if end - start > 80 || (start == 0 && end == lines.len()) {
                    continue;
                }
                let function = lines[start..end].join("\n");
                if function.len() > 6000 || function.contains("#[test]") {
                    continue;
                }
                candidates.push((rank, *file, src, start, end, function));
            }
        }
        candidates.sort_by_key(|c| c.0);
        let (rank, file, original, start, end, function) = candidates
            .first()
            .context("Could not isolate a function called by this test. No file was sent.")?;
        ensure!(
            candidates.get(1).is_none_or(|v| v.0 != *rank),
            "More than one function matches the test"
        );
        let mixed = *file == *test_path
            || original.contains("#[test]")
            || original.contains("#[cfg(test)]");
        let source = Self {
            file: file.to_string(),
            location: format!("{test_path}:{line}"),
            assertion: test_code
                .lines()
                .find(|l| l.contains("assert") && l.contains(&names[*rank]) && l.len() < 250)
                .unwrap_or_default()
                .trim()
                .to_owned(),
            mixed,
            function: function.clone(),
            original: (*original).clone(),
            start: *start,
            end: *end,
            root,
            reference: reference.into(),
        };
        source.check_ref()?;
        Ok(source)
    }
    fn check_ref(&self) -> Result<()> {
        let saved = git(
            &self.root,
            &["show", &format!("{}:{}", self.reference, self.file)],
        )?;
        ensure!(
            lf(&saved) == lf(&self.original),
            "File changed after the restore point"
        );
        Ok(())
    }
    pub fn step(&self) -> String {
        format!(
            "Patch {} lines {} to {}.",
            self.file,
            self.start + 1,
            self.end
        )
    }
    /// The model cannot supply a write destination. Accept a single, uniquely
    /// anchored hunk, then regenerate the actual diff and line numbers locally.
    pub fn proposal(&self, raw: &str) -> Result<Change> {
        let raw = lf(raw);
        let text = if let Some((_, block)) = raw.split_once("\x60\x60\x60") {
            let (_, diff) = block.split_once('\n').context("Missing diff")?;
            diff.split_once("\x60\x60\x60")
                .context("Incomplete diff")?
                .0
        } else {
            &raw
        };
        let mut lines = text.lines().skip_while(|s| {
            s.starts_with("diff --git ") || s.starts_with("index ") || s.is_empty()
        });
        for (sign, dir) in [("--- ", "a/"), ("+++ ", "b/")] {
            let path = lines
                .next()
                .and_then(|s| s.strip_prefix(sign))
                .context("Expected a unified diff")?;
            ensure!(
                path.strip_prefix(dir).unwrap_or(path) == self.file,
                "Patch targets a different file"
            )
        }
        ensure!(
            lines.next().is_some_and(|l| l.starts_with("@@ ")),
            "No hunk header"
        );
        let mut old = vec![];
        let mut new = vec![];
        for line in lines {
            let (sign, content) = line.split_at_checked(1).context("Missing diff prefix")?;
            ensure!(
                !content.contains('\0') && !line.starts_with("--- ") && !line.starts_with("+++ "),
                "Unexpected patch header"
            );
            match sign {
                " " => {
                    old.push(content);
                    new.push(content);
                }
                "-" => old.push(content),
                "+" => new.push(content),
                _ => bail!("Use one hunk in one function"),
            }
        }
        ensure!(
            !old.is_empty() && !new.is_empty() && new != old && new.len() <= 100,
            "No bounded change"
        );
        let src = lf(&self.original);
        let mut lines = src.lines().collect::<Vec<_>>();
        let offsets = lines
            .windows(old.len())
            .enumerate()
            .filter_map(|(i, w)| (w == old).then_some(i))
            .collect::<Vec<_>>();
        ensure!(
            offsets.len() == 1 && offsets[0] >= self.start && offsets[0] + old.len() <= self.end,
            "Patch does not uniquely match the shown function"
        );
        let i = offsets[0];
        lines.splice(i..i + old.len(), new);
        let mut next = lines.join("\n");
        if src.ends_with('\n') {
            next.push('\n')
        }
        ensure!(
            next.len() <= src.len() + 8192 && !next.contains('\0'),
            "Change too large"
        );
        let mut options = diffy::DiffOptions::new();
        options.set_context_len(1);
        let patch = options.create_patch(&src, &next);
        let display = patch
            .to_string()
            .lines()
            .skip(2)
            .collect::<Vec<_>>()
            .join("\n");
        let after = if self.original.contains("\r\n") {
            next.replace('\n', "\r\n")
        } else {
            next
        };
        Ok(Change {
            display: format!("--- a/{}\n+++ b/{}\n{display}", self.file, self.file),
            after,
        })
    }
    fn replace(&self, expected: &str, content: &str) -> Result<()> {
        self.check_ref()?;
        let path = file_path(&self.root, &self.file)?;
        let mut write = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
        write.write_all(content.as_bytes())?;
        write
            .as_file()
            .set_permissions(path.metadata()?.permissions())?;
        ensure!(
            read(&self.root, &self.file)? == expected,
            "File has newer edits. Kept them. Restore point is {}",
            self.reference
        );
        write.persist(path)?;
        Ok(())
    }
    pub fn apply(&self, c: &Change) -> Result<()> {
        self.replace(&self.original, &c.after)
    }
    pub fn restore(&self, c: &Change) -> Result<()> {
        self.replace(&c.after, &self.original)
    }
    pub fn verify(&self, c: &Change) -> Result<()> {
        ensure!(
            read(&self.root, &self.file)? == c.after,
            "Source changed during the tests"
        );
        let diff = git(
            &self.root,
            &["diff", "--name-only", "-z", &self.reference, "--"],
        )?;
        ensure!(
            !diff.split('\0').any(|p| !p.is_empty() && p != self.file),
            "Another tracked file changed during the tests"
        );
        Ok(())
    }
}
