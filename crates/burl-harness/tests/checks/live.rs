//! Opt-in integration checks against disposable resources. Never use the default engine.
use super::*;
use std::io::Write;

fn docker(args: &[&str]) -> String {
    let out = Process::new("docker.exe").args(args).output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().into()
}

#[test]
#[ignore = "requires a dedicated Docker Engine with a matching private pipe, daemon label, volume and scratch build"]
fn disposable_engine() {
    let id = std::env::var("BURL_TEST_ENGINE").expect("Name of disposable engine");
    assert!(
        id.starts_with("BurlM4Check")
            && id.len() > 15
            && id.bytes().all(|c| c.is_ascii_alphanumeric())
    );
    assert_eq!(
        std::env::var("DOCKER_HOST").unwrap(),
        format!("npipe:////./pipe/{id}")
    );
    for key in ["DOCKER_CONTEXT", "BUILDX_BUILDER"] {
        assert!(std::env::var_os(key).is_none());
    }
    let temp = tempfile::tempdir().unwrap();
    if std::env::var_os("BURL_ENGINE_CHILD").is_none() {
        let cache = temp.path().join("cache");
        let data = cache.join("_cacache");
        fs::create_dir_all(&data).unwrap();
        let dir = temp.path().join("site");
        fs::create_dir(&dir).unwrap();
        {
            let mut file = fs::File::create_new(data.join("fixture")).unwrap();
            let block = vec![1u8; 1024 * 1024];
            for _ in 0..128 {
                file.write_all(&block).unwrap();
            }
            file.sync_all().unwrap();
        }
        let status = Process::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "live::disposable_engine",
                "--ignored",
                "--nocapture",
            ])
            .current_dir(&dir)
            .env("BURL_ENGINE_CHILD", "1")
            .env("NPM_CONFIG_CACHE", &cache)
            .env("NPM_CONFIG_OFFLINE", "true")
            .env("NPM_CONFIG_UPDATE_NOTIFIER", "false")
            .status()
            .unwrap();
        assert!(status.success());
        temp.close().unwrap();
        return;
    }
    let dir = std::env::current_dir().unwrap();
    assert!(dir.starts_with(std::env::temp_dir()));
    let cache = dir.parent().unwrap().join("cache");
    let fixture = cache.join("_cacache/fixture");
    assert!(fixture.is_file());
    assert_eq!(std::env::var_os("NPM_CONFIG_CACHE").unwrap(), cache);
    let volume = format!("burl-check-{}", id.to_ascii_lowercase());
    let check_engine = || {
        let labels = docker(&["info", "--format", "{{json .Labels}}"]);
        assert_eq!(
            serde_json::from_str::<Vec<String>>(&labels).unwrap(),
            [format!("burl.fixture={id}")]
        );
        assert!(docker(&["ps", "-aq"]).is_empty());
        assert_eq!(docker(&["volume", "ls", "-q"]), volume);
        assert_eq!(
            docker(&[
                "volume",
                "inspect",
                &volume,
                "--format",
                r#"{{index .Labels "burl.fixture"}}"#
            ]),
            id
        );
    };
    check_engine();
    let list = drive(
        Request::new("show docker containers", &dir),
        |_| true,
        false,
    );
    assert_eq!(list.completed, Some(true), "{list:?}");
    for allow in [false, true] {
        let (send, events) = start(Request::new("clean up disk space", &dir));
        let mut confirmations = 0;
        loop {
            let Event::Sheet(sheet) = events.recv_blocking().unwrap() else {
                panic!()
            };
            if let Some(done) = sheet.completed {
                println!("Allow {allow} · {}", sheet.message);
                assert_eq!(confirmations, 2);
                assert_eq!(fixture.exists(), !allow);
                assert_eq!(done, allow, "{} {}", sheet.message, sheet.output);
                break;
            }
            if let Some(q) = sheet.question {
                let response = if q.preview {
                    Command::Run
                } else if !q.choices.is_empty() {
                    let mut selected = vec![];
                    for target in [
                        "docker builder prune -f",
                        cache.to_str().unwrap(),
                        volume.as_str(),
                    ] {
                        let i = q
                            .choices
                            .iter()
                            .position(|item| item.detail.split(" · ").nth(1) == Some(target))
                            .expect("Missing disposable resource");
                        let item = &q.choices[i];
                        assert_eq!(item.checked, target != volume);
                        assert!(item.bytes > 0, "{}", item.detail);
                        println!("{} · {} bytes", item.label, item.bytes);
                        selected.push(i);
                    }
                    Command::Pick(selected)
                } else {
                    assert_eq!(q.risk.level, Level::H);
                    confirmations += 1;
                    if confirmations == 1 {
                        assert_eq!(
                            q.target.lines().collect::<Vec<_>>(),
                            [
                                "docker builder prune -f",
                                cache.to_str().unwrap(),
                                volume.as_str()
                            ]
                        );
                    } else {
                        assert_eq!(q.target, volume);
                    }
                    check_engine();
                    if confirmations == 1 || allow {
                        Command::ConfirmHard
                    } else {
                        Command::No
                    }
                };
                send.try_send(response).unwrap();
            }
        }
        if allow {
            assert!(docker(&["volume", "ls", "-q"]).is_empty());
            let data = docker(&["system", "df", "--format", "json"]);
            let cache = data
                .lines()
                .map(|s| serde_json::from_str::<serde_json::Value>(s).unwrap())
                .find(|r| r["Type"] == "Build Cache")
                .unwrap();
            assert_eq!(cache["Reclaimable"], "0B");
        } else {
            check_engine();
        }
    }
}

/// Check the actual three-commit head and its single-parent squash from cli/cli#15428.
/// No files are checked out. The origin used by the skill is a bare local repo.
#[test]
#[ignore = "fetches two shallow public Git commits and queries GitHub with gh"]
fn squash_merged() {
    const HEAD: &str = "e5ed7d8badb8fe15fe1bde17911c8343b7a46060";
    const MERGE: &str = "0c8853fe5d5b5ec65e967daaf026b1f8ea130771";
    const BRANCH: &str = "bagtoad/tui-test-migration";
    const REPO: &str = "cli/cli";
    let temp = tempfile::tempdir().unwrap();
    if std::env::var_os("BURL_SQUASH_CASE").is_none() {
        let dir = temp.path().join("work");
        fs::create_dir(&dir).unwrap();
        git(&dir, &["init", "-q", "-b", "main"]);
        git(&dir, &["init", "-q", "--bare", "../fixture.git"]);
        git(&dir, &["remote", "add", "origin", "../fixture.git"]);
        git(
            &dir,
            &[
                "fetch",
                "--no-tags",
                "--depth=1",
                "https://github.com/cli/cli.git",
                HEAD,
                MERGE,
            ],
        );
        git(&dir, &["update-ref", "refs/heads/main", MERGE]);
        git(&dir, &["branch", BRANCH, HEAD]);
        git(
            &dir,
            &["config", &format!("branch.{BRANCH}.remote"), "origin"],
        );
        git(
            &dir,
            &[
                "config",
                &format!("branch.{BRANCH}.merge"),
                &format!("refs/heads/{BRANCH}"),
            ],
        );
        let status = Process::new(std::env::current_exe().unwrap())
            .current_dir(&dir)
            .args(["--exact", "live::squash_merged", "--ignored", "--nocapture"])
            .env("BURL_SQUASH_CASE", "1")
            .env("GH_REPO", REPO)
            .env("GIT_ALLOW_PROTOCOL", "file")
            .status()
            .unwrap();
        assert!(status.success());
        assert_eq!(git(&dir, &["rev-parse", BRANCH]), HEAD);
        temp.close().unwrap();
        return;
    }
    let dir = std::env::current_dir().unwrap();
    assert!(dir.starts_with(std::env::temp_dir()));
    assert_eq!(
        git(&dir, &["remote", "get-url", "origin"]),
        "../fixture.git"
    );
    assert_eq!(git(&dir, &["rev-parse", "HEAD"]), MERGE);
    assert_eq!(git(&dir, &["rev-parse", BRANCH]), HEAD);
    assert_eq!(std::env::var("GH_REPO").unwrap(), REPO);
    for allow in [false, true] {
        let (send, events) = start(Request::new("tidy branches", &dir));
        let mut undoing = false;
        let mut confirmed = false;
        loop {
            let Event::Sheet(s) = events.recv_blocking().unwrap() else {
                panic!()
            };
            if let Some(done) = s.completed {
                println!("Allow {allow} · {}", s.message);
                assert_eq!(done, allow, "{s:?}");
                assert!(confirmed);
                if !done || undoing {
                    break;
                }
                assert!(git(&dir, &["branch", "--list", BRANCH]).is_empty());
                send.try_send(Command::Undo).unwrap();
                undoing = true;
            } else if let Some(q) = s.question {
                let answer = if q.preview {
                    Command::Run
                } else if !q.choices.is_empty() {
                    assert_eq!(q.choices.len(), 1);
                    assert!(!q.choices[0].checked);
                    assert_eq!(q.choices[0].label, BRANCH);
                    Command::Pick(vec![0])
                } else if q.risk.level == Level::H {
                    assert_eq!(q.target, format!("git branch -D {BRANCH}"));
                    confirmed = true;
                    if allow {
                        Command::ConfirmHard
                    } else {
                        Command::No
                    }
                } else {
                    Command::Approve
                };
                send.try_send(answer).unwrap();
            }
        }
        assert_eq!(git(&dir, &["rev-parse", BRANCH]), HEAD);
    }
}
