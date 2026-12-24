//! Only fast-forward the user's clean checkout. Publish from a temporary
//! clone so a lost push cannot strand an unreviewed commit in the next sync.
use super::*;
use std::process::{Command, Output, Stdio};
fn tool(name: &str) -> Command {
    let mut c = Command::new(name);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000);
    }
    c.env("GIT_TERMINAL_PROMPT", "0")
        .env("GH_PROMPT_DISABLED", "1")
        .stdin(Stdio::null());
    c
}
fn git(dir: &Path, args: &[&str]) -> Result<Output> {
    tool("git")
        .current_dir(dir)
        .args([
            "-c",
            "core.hooksPath=.git/no-hooks",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.autocrlf=false",
            "-c",
            "user.name=Burl",
            "-c",
            "user.email=burl@localhost",
            "-c",
            "protocol.ext.allow=never",
        ])
        .args(args)
        .output()
        .context("Install Git to sync")
}
fn checked(dir: &Path, args: &[&str]) -> Result<String> {
    let result = git(dir, args)?;
    ensure!(
        result.status.success(),
        "Git {} failed. Check the repository, local changes and Git sign-in.",
        args[0]
    );
    Ok(String::from_utf8(result.stdout)?.trim().to_string())
}
pub(super) fn validate(repo: &str) -> Result<()> {
    let (owner, name) = repo.split_once('/').context("Enter owner/repo")?;
    ensure!(
        files::label(owner)
            && !owner.starts_with('-')
            && files::label(name)
            && !name.starts_with('-'),
        "Enter owner/repo"
    );
    Ok(())
}
pub(super) fn private(repo: &str, confirmed: bool, create: bool) -> Result<String> {
    validate(repo)?;
    let check = || {
        tool("gh")
            .args([
                "api",
                "--hostname",
                "github.com",
                &format!("repos/{repo}"),
                "--jq",
                ".private",
            ])
            .output()
    };
    let mut status = match check() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            ensure!(
                confirmed,
                "GitHub CLI is missing. Confirm that {repo} is private."
            );
            return Ok(format!("https://github.com/{repo}.git"));
        }
        result => result?,
    };
    if !status.status.success() && create && String::from_utf8_lossy(&status.stderr).contains("404")
    {
        ensure!(
            tool("gh")
                .env("GH_HOST", "github.com")
                .args(["repo", "create", repo, "--private"])
                .output()?
                .status
                .success(),
            "Could not create a private repository"
        );
        status = check()?;
    }
    ensure!(
        status.status.success(),
        "Cannot verify {repo}. Check gh sign-in or create a private repository."
    );
    ensure!(
        String::from_utf8_lossy(&status.stdout).trim() == "true",
        "Sync stopped. {repo} is public."
    );
    Ok(format!("https://github.com/{repo}.git"))
}
pub(super) struct Checkout {
    pub root: PathBuf,
    pub remote: Files,
    url: String,
}
fn tree(root: &Path, rev: &str) -> Result<Vec<String>> {
    let mut paths = vec![];
    for line in checked(root, &["ls-tree", "-rl", rev])?.lines() {
        let (header, name) = line.split_once('\t').context("Invalid sync entry")?;
        ensure!(
            header.starts_with("100644 blob ")
                && header
                    .split_whitespace()
                    .last()
                    .and_then(|n| n.parse::<usize>().ok())
                    .is_some_and(|n| n <= 512 * 1024),
            "Unsafe or oversized file in sync"
        );
        if matches!(name, "README.md" | "LICENSE" | ".gitignore") {
            continue;
        }
        ensure!(allowed(name), "Unexpected file in sync · {name}");
        ensure!(paths.len() < 520, "Too many files in sync");
        paths.push(name.to_string());
    }
    Ok(paths)
}
impl Checkout {
    pub(super) fn open(home: &Path, url: &str) -> Result<Self> {
        let root = files::path(home, "sync")?;
        if !root.exists() {
            fs::create_dir_all(home)?;
            checked(
                home,
                &["clone", "--no-checkout", "--no-tags", "--", url, "sync"],
            )?;
            if git(&root, &["rev-parse", "--verify", "HEAD"])?
                .status
                .success()
            {
                tree(&root, "HEAD")?;
                checked(&root, &["checkout", "main"])?;
            } else {
                checked(&root, &["symbolic-ref", "HEAD", "refs/heads/main"])?;
            }
        }
        ensure!(
            files::path(&root, ".git")?.is_dir(),
            "Expected a dedicated sync clone"
        );
        ensure!(
            checked(&root, &["remote", "get-url", "origin"])? == url
                && checked(&root, &["remote", "get-url", "--push", "origin"])? == url,
            "Sync folder points to another repository"
        );
        ensure!(
            checked(&root, &["symbolic-ref", "--short", "HEAD"])? == "main"
                && checked(&root, &["status", "--porcelain", "--untracked-files=all"])?.is_empty(),
            "Keep the sync checkout clean and on main"
        );
        checked(&root, &["fetch", "--no-tags", "origin"])?;
        let branch = "refs/remotes/origin/main";
        let mut remote = Files::new();
        if git(&root, &["rev-parse", "--verify", branch])?
            .status
            .success()
        {
            let paths = tree(&root, branch)?;
            if git(&root, &["rev-parse", "--verify", "HEAD"])?
                .status
                .success()
            {
                ensure!(
                    git(&root, &["merge-base", "--is-ancestor", "HEAD", branch])?
                        .status
                        .success(),
                    "Local sync commits need review"
                );
                checked(
                    &root,
                    &[
                        "pull",
                        "--rebase",
                        "--ff-only",
                        "--no-tags",
                        "origin",
                        "main",
                    ],
                )?;
            } else {
                checked(&root, &["checkout", "-B", "main", branch])?;
            }
            ensure!(
                tree(&root, "HEAD")? == paths,
                "The sync files changed. Review again."
            );
            for path in paths {
                let body = files::read(&root, &path)?;
                remote.insert(path, body);
            }
        } else {
            ensure!(
                checked(&root, &["branch", "-r"])?.is_empty()
                    && !git(&root, &["rev-parse", "--verify", "HEAD"])?
                        .status
                        .success(),
                "Use an empty private repo or one with a main branch"
            );
        }
        Ok(Self {
            root,
            remote,
            url: url.to_string(),
        })
    }
    pub(super) fn publish(&self, next: &Files) -> Result<bool> {
        if next == &self.remote {
            return Ok(true);
        }
        let tmp = tempfile::tempdir_in(self.root.parent().unwrap())?;
        let dir = tmp.path();
        let src = self.root.to_str().context("Invalid sync folder")?;
        checked(dir, &["clone", "--no-local", "--no-tags", "--", src, "."])?;
        checked(dir, &["symbolic-ref", "HEAD", "refs/heads/main"])?;
        for (name, body) in next {
            if self.remote.get(name) == Some(body) {
                continue;
            }
            ensure!(allowed(name), "Unsupported sync file");
            files::write(dir, name, body)?;
            checked(dir, &["add", "--", name])?;
        }
        for name in self.remote.keys().filter(|k| !next.contains_key(*k)) {
            ensure!(allowed(name), "Unsupported sync file");
            checked(dir, &["rm", "--", name])?;
        }
        checked(dir, &["commit", "-m", "Sync Burl preferences"])?;
        // Compare the staged blobs as well, before contacting the server.
        for name in tree(dir, "HEAD")? {
            let blob = git(dir, &["show", &format!("HEAD:{name}")])?;
            ensure!(
                blob.status.success()
                    && next.get(&name).is_some_and(|s| s.as_bytes() == blob.stdout),
                "Git changed {name}. Check filters."
            );
        }
        let push = git(dir, &["push", "--", &self.url, "HEAD:refs/heads/main"])?;
        if push.status.success() {
            return Ok(true);
        }
        let error = String::from_utf8_lossy(&push.stderr);
        ensure!(
            error.contains("rejected")
                || error.contains("non-fast-forward")
                || error.contains("failed to update ref"),
            "Push failed. Check Git sign-in."
        );
        Ok(false)
    }
}
