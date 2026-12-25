use super::*;
use std::path::PathBuf;

struct Fork {
    _temp: tempfile::TempDir,
    work: PathBuf,
    upstream: PathBuf,
    origin: PathBuf,
}

fn commit(dir: &Path, file: &str) {
    fs::write(dir.join(file), file).unwrap();
    git(dir, &["add", file]);
    git(dir, &["commit", "-qm", file]);
}

fn head(dir: &Path) -> String {
    git(dir, &["rev-parse", "HEAD"])
}

fn fork(diverge: bool) -> Fork {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let work = root.join("work");
    fs::create_dir(&work).unwrap();
    repo(&work);
    git(&work, &["clone", "-q", "--bare", ".", "../origin.git"]);
    git(&work, &["clone", "-q", ".", "../original"]);
    let upstream = root.join("original");
    git(&upstream, &["config", "user.email", "test@example.invalid"]);
    git(&upstream, &["config", "user.name", "Fork Test"]);
    git(&upstream, &["config", "commit.gpgsign", "false"]);
    git(&work, &["remote", "add", "origin", "../origin.git"]);
    git(&work, &["remote", "add", "upstream", "../original"]);
    commit(&upstream, "incoming.txt");
    if diverge {
        commit(&work, "local.txt")
    }
    Fork {
        origin: root.join("origin.git"),
        work,
        upstream,
        _temp: temp,
    }
}

fn approve(q: &Question) -> Command {
    if q.preview {
        return Command::Run;
    }
    assert!(!q.input);
    if q.target.starts_with("git push") || q.target.starts_with("git fetch") {
        assert!(q.risk.network);
        assert!(!q.target.contains("--force"));
    }
    if q.risk.level == Level::H {
        Command::ConfirmHard
    } else {
        Command::Approve
    }
}

#[test]
fn fast_forward_reapply_stash_and_push() {
    let f = fork(false);
    fs::write(f.work.join("file.txt"), "my draft").unwrap();
    fs::write(f.work.join("new.txt"), "untracked").unwrap();
    let mut prompts = Vec::new();
    let result = respond(
        Request::new("update my fork", &f.work),
        |q| {
            prompts.push(q.target.clone());
            approve(q)
        },
        false,
    );
    assert_eq!(
        result.completed,
        Some(true),
        "{} {prompts:?}",
        result.message
    );
    assert!(result.message.contains("0 ahead, 0 behind") && result.message.contains("pushed"));
    assert!(!result.undo);
    assert_eq!(head(&f.work), head(&f.upstream));
    assert_eq!(head(&f.origin), head(&f.upstream));
    assert_eq!(fs::read(f.work.join("file.txt")).unwrap(), b"my draft");
    assert_eq!(fs::read(f.work.join("new.txt")).unwrap(), b"untracked");
    assert!(!git(&f.work, &["stash", "list"]).is_empty());
    for cmd in [
        "git fetch",
        "git stash push",
        "git merge --ff-only",
        "git push",
        "git stash apply",
    ] {
        assert!(prompts.iter().any(|p| p.starts_with(cmd)), "{prompts:?}");
    }
}

#[test]
fn decline_push_and_undo_before_publishing() {
    let f = fork(false);
    let old = head(&f.work);
    let mut asked = false;
    let result = respond(
        Request::new("sync this fork with upstream", &f.work),
        |q| {
            if q.target.starts_with("git push") {
                assert_eq!(head(&f.work), head(&f.upstream));
                asked = true;
                return Command::No;
            }
            if q.target.starts_with("git reset") {
                assert_eq!(q.risk.level, Level::H)
            }
            approve(q)
        },
        true,
    );
    assert_eq!(result.completed, Some(true), "{}", result.message);
    assert!(asked);
    assert_eq!(head(&f.work), old);
    assert_eq!(head(&f.origin), old);
}

#[test]
fn diverged_backup_keeps_local_history() {
    let f = fork(true);
    let old = head(&f.work);
    let result = respond(
        Request::new("update my fork", &f.work),
        |q| {
            if q.input {
                assert!(q.target.contains("Local commits · 1\nIncoming commits · 1"));
                return Command::Fill("backup".into());
            }
            if q.target.starts_with("git push") {
                return Command::No;
            }
            approve(q)
        },
        false,
    );
    assert_eq!(result.completed, Some(true), "{}", result.message);
    assert!(result.message.contains("0 ahead, 0 behind"));
    assert_eq!(head(&f.work), head(&f.upstream));
    assert_eq!(
        git(
            &f.work,
            &["rev-parse", &format!("burl-backup-{}", &old[..12])]
        ),
        old
    );
}

#[test]
fn merge_preserves_both_parents_and_stale_push_stops() {
    let f = fork(true);
    let old = head(&f.work);
    let original = head(&f.origin);
    let result = respond(
        Request::new("sync my fork", &f.work),
        |q| {
            if q.input {
                return Command::Fill("merge".into());
            }
            if q.target.starts_with("git push") {
                git(
                    &f.work,
                    &["remote", "set-url", "--push", "origin", "../original"],
                );
            }
            approve(q)
        },
        false,
    );
    assert_eq!(result.completed, Some(false));
    assert!(
        result.message.contains("destination changed"),
        "{}",
        result.message
    );
    assert_eq!(head(&f.origin), original);
    assert_eq!(git(&f.work, &["rev-parse", "HEAD^1"]), old);
    assert_eq!(git(&f.work, &["rev-parse", "HEAD^2"]), head(&f.upstream));
}

#[test]
fn already_current_leaves_edits_alone() {
    let f = fork(false);
    git(&f.work, &["fetch", "-q", "upstream"]);
    git(&f.work, &["merge", "--ff-only", "upstream/main"]);
    fs::write(f.work.join("draft"), "my note").unwrap();
    let result = respond(
        Request::new("sync my fork", &f.work),
        |q| {
            assert!(q.preview || q.target.starts_with("git fetch"), "{q:?}");
            approve(q)
        },
        false,
    );
    assert_eq!(result.completed, Some(true), "{}", result.message);
    assert!(result.message.contains("0 ahead, 0 behind"));
    assert!(!result.undo);
    assert_eq!(fs::read(f.work.join("draft")).unwrap(), b"my note");
    assert!(git(&f.work, &["stash", "list"]).is_empty());
}

#[test]
fn rejected_push_never_rewrites_origin() {
    let f = fork(true);
    let original = head(&f.work);
    git(&f.work, &["push", "-q", "origin", "main"]);
    let mut attempts = 0;
    let result = respond(
        Request::new("update my fork", &f.work),
        |q| {
            if q.input {
                return Command::Fill("backup".into());
            }
            if q.target.starts_with("git push") {
                attempts += 1;
            }
            approve(q)
        },
        false,
    );
    assert_eq!(result.completed, Some(false), "{}", result.message);
    assert_eq!(attempts, 1);
    assert_eq!(head(&f.origin), original);
    assert_eq!(head(&f.work), head(&f.upstream));
    assert_eq!(
        git(
            &f.work,
            &["rev-parse", &format!("burl-backup-{}", &original[..12])]
        ),
        original
    );
}

#[cfg(windows)]
#[test]
fn discover_add_and_decline_fetch() {
    let f = fork(false);
    let tools = f._temp.path().join("tools");
    fs::create_dir(&tools).unwrap();
    fs::write(tools.join("gh.ps1"),r#"
if (($args -join ' ') -ne 'repo view https://github.com/example/fork --json parent') { throw 'Unexpected request' }
'{"parent":{"owner":{"login":"example"},"name":"original"}}'
"#).unwrap();
    git(&f.work, &["remote", "remove", "upstream"]);
    git(
        &f.work,
        &[
            "remote",
            "set-url",
            "origin",
            "https://github.com/example/fork.git",
        ],
    );
    let mut req = Request::new("sync my fork", &f.work);
    let path = std::env::var_os("PATH").unwrap();
    req.path = Some(
        std::env::join_paths(
            std::iter::once(tools)
                .chain(std::env::split_paths(&path).filter(|p| !p.join("gh.exe").exists())),
        )
        .unwrap()
        .into_string()
        .unwrap(),
    );
    let mut prompts = 0;
    let result = respond(
        req,
        |q| {
            if q.preview {
                return Command::Run;
            }
            prompts += 1;
            match prompts {
                1 => assert!(q.risk.network && q.target.starts_with("gh repo view")),
                2 => assert_eq!(
                    q.target,
                    "git remote add upstream https://github.com/example/original.git"
                ),
                3 => {
                    assert!(q.risk.network && q.target.starts_with("git fetch"));
                    assert!(q.text.contains("https://github.com/example/original.git"));
                    return Command::No;
                }
                _ => panic!("Unexpected prompt"),
            }
            Command::Approve
        },
        false,
    );
    assert_eq!(prompts, 3, "{}", result.message);
    assert_eq!(result.completed, Some(false));
    assert_eq!(
        git(&f.work, &["remote", "get-url", "upstream"]),
        "https://github.com/example/original.git"
    );
    assert!(git(&f.work, &["branch", "--remotes"]).is_empty());
}
