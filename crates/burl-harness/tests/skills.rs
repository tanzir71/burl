//! End-to-end checks touch only disposable repositories and our own listener.
#[cfg(windows)]
#[path = "checks/live.rs"]
mod live;
#[cfg(windows)]
#[path = "checks/windows.rs"]
mod windows;
use burl_core::risk::Level;
use burl_harness::runner::*;
use std::{
    fs,
    path::Path,
    process::Command as Process,
    thread,
    time::{Duration, Instant},
};

fn drive(req: Request, mut answer: impl FnMut(&Question) -> bool, undo: bool) -> Sheet {
    let (send, events) = start(req);
    let mut undoing = false;
    let start = Instant::now();
    loop {
        assert!(start.elapsed() < Duration::from_secs(120), "Timeout");
        let Ok(event) = events.try_recv() else {
            assert!(!events.is_closed(), "Worker closed");
            thread::sleep(Duration::from_millis(10));
            continue;
        };
        let Event::Sheet(sheet) = event else {
            panic!("Unexpected request to launch a program")
        };
        if let Some(success) = sheet.completed {
            println!("{} · {success} · {}", sheet.title, sheet.message);
            if success && undo && !undoing {
                assert!(sheet.undo);
                undoing = true;
                send.try_send(Command::Undo).unwrap();
            } else {
                return sheet;
            }
        } else if let Some(q) = &sheet.question {
            let choice = if !answer(q) {
                Command::No
            } else if q.preview {
                Command::Run
            } else if !q.choices.is_empty() {
                Command::Pick(
                    q.choices
                        .iter()
                        .enumerate()
                        .filter(|(_, v)| v.checked)
                        .map(|(i, _)| i)
                        .collect(),
                )
            } else if q.risk.level == Level::H {
                Command::ConfirmHard
            } else {
                Command::Approve
            };
            send.try_send(choice).unwrap();
        }
    }
}

#[test]
fn listener_child() {
    let Some(path) = std::env::var_os("BURL_TEST_LISTEN") else {
        return;
    };
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    fs::write(path, server.local_addr().unwrap().port().to_string()).unwrap();
    thread::sleep(Duration::from_secs(70));
}
#[test]
#[ignore = "starts a disposable TCP listener and asks to stop that PID only"]
fn free_port() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("port");
    let mut child = Process::new(std::env::current_exe().unwrap())
        .args(["--exact", "listener_child"])
        .current_dir(temp.path())
        .env("BURL_TEST_LISTEN", &file)
        .spawn()
        .unwrap();
    let start = Instant::now();
    while !file.exists() {
        assert!(start.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(20));
    }
    let port = fs::read_to_string(file).unwrap();
    let req = Request::new(format!("free port {port}"), temp.path());
    let no = drive(req.clone(), |q| q.preview, false);
    assert_eq!(no.completed, Some(false));
    assert!(child.try_wait().unwrap().is_none());
    let pid = child.id().to_string();
    let yes = drive(
        req,
        |q| {
            q.preview
                || q.risk.level == Level::H
                    && q.target.ends_with(&pid)
                    && q.text.contains(&format!("({pid})"))
        },
        false,
    );
    let stopped = child.try_wait().unwrap().is_some();
    if !stopped {
        let _ = child.kill();
    }
    let _ = child.wait();
    assert!(stopped && yes.completed == Some(true), "{yes:?}");
    assert!(std::net::TcpListener::bind(format!("127.0.0.1:{port}")).is_ok());
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Process::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?} {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().into()
}
fn repo(dir: &Path) {
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "user.email", "burl@example.invalid"]);
    git(dir, &["config", "user.name", "Burl Test"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    for i in 0..2 {
        fs::write(dir.join("file.txt"), format!("{i}")).unwrap();
        git(dir, &["add", "file.txt"]);
        git(dir, &["commit", "-qm", &format!("Commit {i}")]);
    }
}
fn remote(dir: &Path) {
    git(dir, &["init", "-q", "--bare", "../hub.git"]);
    git(dir, &["remote", "add", "origin", "../hub.git"]);
    git(dir, &["push", "-qu", "origin", "main"]);
}
#[test]
#[ignore = "real git in a temporary folder"]
fn undo_commit() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("site");
    fs::create_dir(&dir).unwrap();
    repo(&dir);
    let old = git(&dir, &["rev-parse", "HEAD"]);
    let req = Request::new("undo my last commit", &dir);
    let no = drive(req.clone(), |_| false, false);
    assert_eq!(no.completed, Some(false));
    assert_eq!(git(&dir, &["rev-parse", "HEAD"]), old);
    let yes = drive(req.clone(), |_| true, true);
    assert_eq!(yes.completed, Some(true), "{yes:?}");
    assert_eq!(git(&dir, &["rev-parse", "HEAD"]), old);
    remote(&dir);
    let no = drive(req.clone(), |q| q.preview, false);
    assert_eq!(no.completed, Some(false));
    assert_eq!(git(&dir, &["rev-parse", "HEAD"]), old);
    let yes = drive(req.clone(), |_| true, false);
    assert_eq!(yes.completed, Some(true), "{yes:?}");
    assert_eq!(git(&dir, &["rev-parse", "HEAD~1"]), old);
    assert_eq!(
        git(&dir, &["rev-parse", "HEAD"]),
        git(&dir, &["rev-parse", "origin/main"])
    );

    // A declined optional push leaves the successful reversal local.
    git(&dir, &["switch", "-c", "topic"]);
    fs::write(dir.join("topic.txt"), "content").unwrap();
    git(&dir, &["add", "topic.txt"]);
    git(&dir, &["commit", "-qm", "topic"]);
    git(&dir, &["switch", "main"]);
    git(&dir, &["merge", "--no-ff", "-m", "merge topic", "topic"]);
    git(&dir, &["push"]);
    let merge = git(&dir, &["rev-parse", "HEAD"]);
    let declined = drive(req.clone(), |q| !q.text.contains("is a merge"), false);
    assert_eq!(declined.completed, Some(false));
    assert_eq!(git(&dir, &["rev-parse", "HEAD"]), merge);
    let reverted = drive(req, |q| !q.text.starts_with("Push the reversal"), false);
    assert_eq!(reverted.completed, Some(true), "{reverted:?}");
    assert!(!dir.join("topic.txt").exists());
    assert_eq!(git(&dir, &["rev-parse", "origin/main"]), merge);
}

#[test]
#[ignore = "uses ffmpeg to make throwaway test patterns"]
fn batch_convert() {
    for (src, dst) in [("png", "webp"), ("mov", "mp4")] {
        for allow in [false, true] {
            let temp = tempfile::tempdir().unwrap();
            let dir = temp.path();
            for name in ["one two", "three's"] {
                let status = Process::new("ffmpeg")
                    .current_dir(dir)
                    .args([
                        "-nostdin",
                        "-v",
                        "error",
                        "-f",
                        "lavfi",
                        "-i",
                        "testsrc=s=161x121:d=0.2",
                        "-frames:v",
                        "1",
                        &format!("{name}.{src}"),
                    ])
                    .status()
                    .unwrap();
                assert!(status.success());
            }
            let run = drive(
                Request::new(format!("convert all {src} files to {dst}"), dir),
                |q| q.preview || allow,
                false,
            );
            assert_eq!(run.completed, Some(allow), "{run:?}");
            assert!(dir.join(format!("converted/one two.{dst}")).is_file());
            assert_eq!(
                dir.join(format!("converted/three's.{dst}")).is_file(),
                allow
            );
        }
    }
}

#[test]
#[ignore = "prunes only branches in a throwaway local repository"]
fn tidy_branches() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("site");
    fs::create_dir(&dir).unwrap();
    repo(&dir);
    remote(&dir);
    git(&dir, &["branch", "finished", "HEAD~1"]);
    let sha = git(&dir, &["rev-parse", "finished"]);
    let req = Request::new("tidy branches", &dir);
    for decline in ["fetch", "pick"] {
        let no = drive(
            req.clone(),
            |q| q.preview || (decline == "pick" && q.choices.is_empty()),
            false,
        );
        assert_eq!(no.completed, Some(false));
        assert_eq!(git(&dir, &["rev-parse", "finished"]), sha);
    }
    let no = drive(req.clone(), |q| !q.text.starts_with("Delete"), false);
    assert_eq!(no.completed, Some(false));
    assert_eq!(git(&dir, &["rev-parse", "finished"]), sha);
    let yes = drive(req, |_| true, true);
    assert_eq!(yes.completed, Some(true), "{yes:?}");
    assert_eq!(git(&dir, &["rev-parse", "finished"]), sha);
}

#[test]
#[ignore = "installs a package with no dependencies in a throwaway folder"]
fn setup() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(
        dir.join("package.json"),
        r#"{"name":"burl-test","version":"1.0.0","private":true}"#,
    )
    .unwrap();
    fs::write(dir.join(".env.example"), "EXAMPLE_NAME=\n").unwrap();
    fs::write(
        dir.join(".npmrc"),
        "offline=true\naudit=false\nfund=false\nupdate-notifier=false\ncache=./npm-cache\n",
    )
    .unwrap();
    let req = Request::new("get this project running", dir);
    let no = drive(req.clone(), |q| q.preview, false);
    assert_eq!(no.completed, Some(false));
    assert!(!dir.join("package-lock.json").exists());
    let copy_no = drive(req.clone(), |q| !q.text.starts_with("Copy"), false);
    assert_eq!(copy_no.completed, Some(false));
    assert!(!dir.join(".env").exists());
    let yes = drive(req, |_| true, false);
    assert_eq!(yes.completed, Some(true), "{yes:?}");
    assert_eq!(
        fs::read_to_string(dir.join(".env")).unwrap(),
        "EXAMPLE_NAME=\n"
    );
    assert!(dir.join("package-lock.json").is_file());
}

#[test]
#[ignore = "exercises git steps with a local bare remote and declines the external Pages API"]
fn pages_local() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("site");
    fs::create_dir(&dir).unwrap();
    repo(&dir);
    remote(&dir);
    let hub = tmp.path().join("hub.git");
    fs::create_dir(dir.join("dist")).unwrap();
    let html = dir.join("dist/index.html");
    let req = Request::new("publish this site to github pages", &dir);
    let main = git(&dir, &["rev-parse", "HEAD"]);
    let local = git(&dir, &["rev-parse", "HEAD~1"]);
    let mut first = String::new();
    for stage in ["Run, stop", "Look for an earlier version"] {
        fs::write(&html, "unpublished").unwrap();
        let declined = drive(req.clone(), |q| !q.text.starts_with(stage), false);
        assert_eq!(declined.completed, Some(false), "{declined:?}");
        assert_eq!(git(&dir, &["branch", "--list"]), "* main");
        assert!(git(&hub, &["branch", "--list", "gh-pages"]).is_empty());
        assert_eq!(git(&dir, &["worktree", "list"]).lines().count(), 1);
    }
    for (allow, value) in [
        (false, "no"),
        (true, "one"),
        (true, "two"),
        (false, "declined"),
    ] {
        if value == "one" {
            // A different local branch can even be checked out in another worktree.
            git(
                &dir,
                &["worktree", "add", "-b", "gh-pages", "../unrelated", &local],
            );
            fs::write(dir.join("../unrelated/file.txt"), "local edits").unwrap();
            fs::write(dir.join("dist/only-in-first.txt"), "old").unwrap();
        }
        if value == "two" {
            fs::remove_file(dir.join("dist/only-in-first.txt")).unwrap();
            let declined = drive(
                req.clone(),
                |q| !q.text.starts_with("Fetch the earlier version"),
                false,
            );
            assert_eq!(declined.completed, Some(false), "{declined:?}");
            assert_eq!(git(&hub, &["rev-parse", "gh-pages"]), first);
        }
        fs::write(&html, format!(r#"<a href="/hub/">{value}</a>"#)).unwrap();
        let mut offered = false;
        let mut api = false;
        let result = drive(
            req.clone(),
            |q| {
                if q.text.starts_with("Push gh-pages") {
                    assert!(q.target.ends_with(":refs/heads/gh-pages"));
                    offered = true;
                    return allow;
                }
                if q.text.starts_with("Check Pages settings") {
                    api = true;
                    return false;
                }
                true
            },
            false,
        );
        assert!(offered, "{result:?}");
        assert_eq!(result.completed, Some(false));
        assert_eq!(api, allow, "{result:?}");
        assert_eq!(git(&dir, &["rev-parse", "HEAD"]), main);
        if value == "no" {
            assert_eq!(git(&dir, &["worktree", "list"]).lines().count(), 1);
            assert_eq!(git(&dir, &["branch", "--list"]), "* main");
            assert!(git(&hub, &["branch", "--list", "gh-pages"]).is_empty());
        } else {
            assert_eq!(git(&dir, &["worktree", "list"]).lines().count(), 2);
            assert_eq!(git(&dir, &["rev-parse", "gh-pages"]), local);
            assert_eq!(
                fs::read_to_string(dir.join("../unrelated/file.txt")).unwrap(),
                "local edits"
            );
            let expect = if allow { value } else { "two" };
            assert!(git(&hub, &["show", "gh-pages:index.html"]).contains(expect));
            let files = git(&hub, &["ls-tree", "--name-only", "gh-pages"]);
            assert!(files.contains(".nojekyll"));
            if value == "one" {
                first = git(&hub, &["rev-parse", "gh-pages"]);
                assert_eq!(git(&hub, &["rev-list", "--parents", "gh-pages"]), first);
                assert!(files.contains("only-in-first.txt"));
            } else {
                assert_eq!(git(&hub, &["rev-parse", "gh-pages~1"]), first);
                assert!(!files.contains("only-in-first.txt"));
            }
        }
    }
}

#[cfg(windows)]
#[test]
#[ignore = "runs npm cache clean only on a disposable cache"]
fn cleanup_disposable() {
    if std::env::var_os("BURL_TEMP_CACHE_CASE").is_none() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("project");
        fs::create_dir(&dir).unwrap();
        let cache = temp.path().join("test-cache");
        let fake = cache.join("_cacache");
        fs::create_dir_all(&fake).unwrap();
        fs::write(fake.join("discardable"), vec![1u8; 64 * 1024 * 1024]).unwrap();
        let status = Process::new(std::env::current_exe().unwrap())
            .args(["--exact", "cleanup_disposable", "--ignored", "--nocapture"])
            .current_dir(dir)
            .env("BURL_TEMP_CACHE_CASE", &cache)
            .env("NPM_CONFIG_CACHE", &cache)
            .env("NPM_CONFIG_OFFLINE", "true")
            .env("NPM_CONFIG_UPDATE_NOTIFIER", "false")
            .env("DOCKER_HOST", "npipe:////./pipe/burl-test-missing")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let dir = std::env::current_dir().unwrap();
    let cache = std::path::PathBuf::from(std::env::var_os("BURL_TEMP_CACHE_CASE").unwrap());
    assert_eq!(dir.parent().unwrap().join("test-cache"), cache);
    assert!(cache.starts_with(std::env::temp_dir()));
    let file = cache.join("_cacache/discardable");
    assert!(file.is_file());
    for allow in [false, true] {
        let (send, events) = start(Request::new("clean up disk space", &dir));
        let mut approved = false;
        while let Ok(event) = events.recv_blocking() {
            let Event::Sheet(sheet) = event else { panic!() };
            if let Some(q) = sheet.question {
                let command = if q.preview {
                    Command::Run
                } else if !q.choices.is_empty() {
                    let pos = q
                        .choices
                        .iter()
                        .position(|c| c.detail.contains(cache.to_str().unwrap()))
                        .expect("temporary cache was not detected");
                    Command::Pick(vec![pos])
                } else {
                    assert_eq!(q.risk.level, Level::H);
                    assert_eq!(Path::new(&q.target), cache);
                    if allow {
                        approved = true;
                        Command::ConfirmHard
                    } else {
                        Command::No
                    }
                };
                send.try_send(command).unwrap();
            }
            if let Some(passed) = sheet.completed {
                println!("Clean disk · {}", sheet.message);
                assert_eq!(approved, allow);
                assert_eq!(file.exists(), !allow);
                assert_eq!(passed, allow);
                break;
            }
        }
    }
}

#[test]
fn missing_port_is_never_guessed() {
    let dir = tempfile::tempdir().unwrap();
    for input in ["65536", "3000; echo injected", "3000", ""] {
        let mut req = Request::new("Free it and start again", dir.path());
        req.error = Some(("EADDRINUSE".into(), 1, "npm run dev".into()));
        let (send, events) = start(req);
        let Event::Sheet(first) = events.recv_blocking().unwrap() else {
            panic!()
        };
        assert!(first.question.unwrap().input);
        send.try_send(if input.is_empty() {
            Command::No
        } else {
            Command::Fill(input.into())
        })
        .unwrap();
        let Event::Sheet(sheet) = events.recv_blocking().unwrap() else {
            panic!()
        };
        if input == "3000" {
            assert!(sheet.question.unwrap().preview);
            assert!(sheet.rows[0].detail.contains("3000"));
            send.try_send(Command::No).unwrap();
        } else {
            assert_eq!(sheet.completed, Some(false));
            assert!(sheet.rows.is_empty());
        }
    }
}
