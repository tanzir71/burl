use super::*;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
};

// Windows can pass the listener's nonblocking mode on to an accepted stream.
// Poll for connections, then allow a bounded wait for the client to send data.
fn accept_request(listener: &TcpListener) -> Option<TcpStream> {
    match listener.accept() {
        Ok((socket, _)) => {
            socket.set_nonblocking(false).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            socket
                .set_write_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            Some(socket)
        }
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
            thread::sleep(Duration::from_millis(20));
            None
        }
        Err(e) => panic!("Failed to accept a loopback connection: {e}"),
    }
}

fn command(dir: &Path, id: &str, request: &str, undo: bool) -> Sheet {
    let matched = burl_core::catalog::match_request(request).expect(request);
    assert_eq!(matched["skill"], id, "{request}");
    let run = drive(Request::new(request, dir), |_| true, undo);
    assert_eq!(run.completed, Some(true), "{id} {run:?}");
    run
}

#[test]
#[ignore = "uses a disposable Git repo, pwsh, ffmpeg, ImageMagick and a loopback server"]
fn everyday() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    repo(dir);
    let run = |id: &str, line: &str| command(dir, id, line, false);
    fs::create_dir(dir.join("reports")).unwrap();
    fs::write(dir.join("reports/test.log"), "error: sample\n").unwrap();
    assert!(
        run("find-file", "find file named test.log")
            .output
            .contains("test.log")
    );
    assert!(
        run("big-folders", "largest folders")
            .output
            .contains("reports")
    );
    assert!(
        run("find-text", "search for sample")
            .output
            .contains("test.log")
    );
    assert!(
        run("what-changed", "show my changes")
            .output
            .contains("reports")
    );
    everyday_tools(dir);
}

#[test]
#[ignore = "uses a disposable Git repo to edit files, switch branches and produce a real conflict"]
fn everyday_git() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    repo(dir);
    let run = |id: &str, line: &str| command(dir, id, line, false);
    fs::write(dir.join("file.txt"), "draft").unwrap();
    git(dir, &["add", "file.txt"]);
    command(dir, "unstage", "unstage file.txt", true);
    assert_eq!(git(dir, &["diff", "--cached", "--name-only"]), "file.txt");
    git(dir, &["restore", "--staged", "file.txt"]);
    command(dir, "discard-edits", "discard edits to file.txt", true);
    assert_eq!(fs::read_to_string(dir.join("file.txt")).unwrap(), "draft");
    git(dir, &["commit", "-am", "draft"]);
    command(dir, "new-branch", "create a branch called topic", true);
    run("switch-branch", "switch to branch topic");
    fs::write(dir.join("file.txt"), "topic").unwrap();
    git(dir, &["commit", "-am", "topic"]);
    git(dir, &["switch", "main"]);
    fs::write(dir.join("file.txt"), "main").unwrap();
    git(dir, &["commit", "-am", "main"]);
    let merge = Process::new("git")
        .current_dir(dir)
        .args(["merge", "topic"])
        .output()
        .unwrap();
    assert!(!merge.status.success());
    let mut conflict = Request::new("Review the merge conflicts", dir);
    conflict.error = Some((
        String::from_utf8_lossy(&merge.stdout).into_owned(),
        1,
        "git merge topic".into(),
    ));
    let before = fs::read(dir.join("file.txt")).unwrap();
    let mut prompted = false;
    let result = respond(
        conflict,
        |q| {
            if q.preview {
                return Command::Run;
            }
            assert!(q.input);
            assert_eq!(q.target, "file.txt");
            prompted = true;
            Command::No
        },
        false,
    );
    assert!(prompted && result.completed == Some(false));
    assert_eq!(fs::read(dir.join("file.txt")).unwrap(), before);
    run("cancel-merge", "abort merge");
    assert!(!dir.join(".git/MERGE_HEAD").exists());
}

fn everyday_tools(dir: &Path) {
    let run = |id: &str, line: &str| command(dir, id, line, false);
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    assert!(
        run("port-owner", &format!("who is using port {port}"))
            .output
            .contains(&std::process::id().to_string())
    );
    let http = thread::spawn(move || {
        let (mut client, _) = server.accept().unwrap();
        let mut buffer = [0; 4096];
        assert!(client.read(&mut buffer).unwrap() > 0);
        client
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
            .unwrap();
    });
    assert!(
        run("is-it-up", &format!("is http://127.0.0.1:{port}/ up"))
            .output
            .contains("200")
    );
    http.join().unwrap();
    assert!(!run("top-memory", "show memory use").output.is_empty());
    assert!(!run("top-cpu", "why is my laptop slow").output.is_empty());
    fs::write(
        dir.join("package.json"),
        r#"{"name":"burl-check","private":true}"#,
    )
    .unwrap();
    fs::write(
        dir.join(".npmrc"),
        "offline=true\naudit=false\nfund=false\nupdate-notifier=false\ncache=./npm-cache\n",
    )
    .unwrap();
    run("install-packages", "install dependencies");
    assert!(dir.join("package-lock.json").exists());
    assert!(
        run("log-errors", "show errors in reports/test.log")
            .output
            .contains("sample")
    );
    for name in ["clip.mov", "photo.png"] {
        assert!(
            Process::new("ffmpeg")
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
                    if name.ends_with("mov") { "5" } else { "1" },
                    name
                ])
                .status()
                .unwrap()
                .success()
        );
    }
    run("video-mp4", "convert clip.mov to mp4");
    run("video-gif", "make a gif from clip.mov");
    run("resize-image", "resize photo.png to 80 pixels");
    run("zip-folder", "zip folder reports");
    fs::rename(dir.join("reports.zip"), dir.join("copy.zip")).unwrap();
    run("unpack", "unzip copy.zip");
    assert!(dir.join("copy/reports/test.log").is_file());
    assert!(
        !run("free-space", "how much space is left")
            .output
            .is_empty()
    );
    assert!(
        run("which-version", "where is git installed")
            .output
            .contains("git.exe")
    );
}

#[test]
#[ignore = "real docker client against a disposable loopback API, no daemon state"]
fn containers() {
    let temp = tempfile::tempdir().unwrap();
    if std::env::var_os("BURL_DOCKER_CHECK").is_some() {
        assert!(
            command(temp.path(), "containers", "show docker containers", false)
                .output
                .contains("NAMES")
        );
        return;
    }
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = server.local_addr().unwrap();
    let mut child = Process::new(std::env::current_exe().unwrap())
        .current_dir(temp.path())
        .args(["--exact", "windows::containers", "--ignored", "--nocapture"])
        .env("BURL_DOCKER_CHECK", "1")
        .env("DOCKER_HOST", format!("tcp://{addr}"))
        .env("DOCKER_CONFIG", temp.path())
        .env_remove("DOCKER_CONTEXT")
        .env_remove("DOCKER_TLS_VERIFY")
        .spawn()
        .unwrap();
    server.set_nonblocking(true).unwrap();
    let start = Instant::now();
    let mut listed = false;
    while child.try_wait().unwrap().is_none() {
        assert!(start.elapsed() < Duration::from_secs(20));
        let Some(mut socket) = accept_request(&server) else {
            continue;
        };
        let mut req = String::new();
        BufReader::new(&socket).read_line(&mut req).unwrap();
        let body = if req.contains("/containers/json") {
            listed = true;
            "[]"
        } else {
            "OK"
        };
        write!(socket,"HTTP/1.1 200 OK\r\nConnection: close\r\nAPI-Version: 1.48\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",body.len()).unwrap();
    }
    assert!(child.wait().unwrap().success() && listed);
}

#[test]
#[ignore = "follows a disposable file and stops the child with Cancel"]
fn follow_log() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("app.log");
    fs::write(&path, "first\n").unwrap();
    let (send, events) = start(Request::new("follow app.log", temp.path()));
    let start = Instant::now();
    let mut sent = false;
    let mut cancelled = false;
    loop {
        assert!(start.elapsed() < Duration::from_secs(15));
        let Ok(Event::Sheet(sheet)) = events.try_recv() else {
            thread::sleep(Duration::from_millis(20));
            continue;
        };
        if let Some(done) = sheet.completed {
            assert!(cancelled && !done, "{sheet:?}");
            assert_eq!(sheet.message, "Stopped");
            break;
        }
        if let Some(q) = &sheet.question {
            assert!(q.preview);
            send.try_send(Command::Run).unwrap();
        } else if sheet.output.contains("second") && !cancelled {
            send.try_send(Command::Cancel).unwrap();
            cancelled = true;
        } else if sheet.output.contains("first") && !sent {
            writeln!(
                fs::OpenOptions::new().append(true).open(&path).unwrap(),
                "second"
            )
            .unwrap();
            sent = true;
        }
    }
    temp.close().unwrap();
}

#[test]
#[ignore = "uses temporary global git settings, a local bare remote and an empty ACL sample"]
fn known_errors() {
    if std::env::var_os("BURL_FIXTURE_GIT").is_none() {
        let temp = tempfile::tempdir().unwrap();
        let status = Process::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "windows::known_errors",
                "--ignored",
                "--nocapture",
            ])
            .current_dir(temp.path())
            .env("BURL_FIXTURE_GIT", temp.path())
            .env("GIT_CONFIG_GLOBAL", temp.path().join("global.config"))
            .env("NPM_CONFIG_CACHE", temp.path().join("cache"))
            .env("NPM_CONFIG_OFFLINE", "true")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let root = std::env::current_dir().unwrap();
    assert!(root.starts_with(std::env::temp_dir()));
    assert_eq!(
        std::env::var_os("GIT_CONFIG_GLOBAL").unwrap(),
        root.join("global.config")
    );
    let dir = root.join("work");
    fs::create_dir(&dir).unwrap();
    repo(&dir);
    remote(&dir);
    fs::write(dir.join("sample.txt"), "").unwrap();
    fs::write(
        dir.join("package.json"),
        r#"{"name":"example","private":true,"scripts":{"example":"echo example"}}"#,
    )
    .unwrap();
    for msg in [
        "running scripts is disabled on this system",
        "Cannot connect to the Docker daemon",
        "Filename too long",
        "Permissions 0644 for 'sample.txt' are too open",
        "Missing script: example",
        "refusing to merge unrelated histories",
        "The term 'gti' is not recognized",
        "src refspec demo does not match any",
        "The current branch main has no upstream branch",
    ] {
        let mut req = Request::new("fix", &dir);
        req.error = Some((msg.into(), 1, "".into()));
        let no = drive(req.clone(), |_| false, false);
        assert_eq!(no.message, "Stopped", "{no:?}");
        if msg.contains("scripts is disabled") || msg.contains("Docker daemon") {
            // Inspect the actual target at the confirmation, then decline it.
            assert!(no.rows[0].asks);
            assert!(no.rows[0].risk.admin || no.rows[0].risk.level == Level::H);
            let mut target = None;
            let stopped = drive(
                req,
                |q| {
                    if q.preview {
                        return true;
                    }
                    target = Some(q.target.clone());
                    false
                },
                false,
            );
            assert_eq!(stopped.completed, Some(false), "{stopped:?}");
            let line = target.expect("Missing confirmation");
            if msg.contains("Docker daemon") {
                assert_eq!(line, "docker desktop start");
            } else {
                assert_eq!(line, "Set-ExecutionPolicy -Scope CurrentUser RemoteSigned");
                let script = format!(
                    r#"
$ErrorActionPreference = 'Stop'
$before = Get-ExecutionPolicy -Scope CurrentUser
$WhatIfPreference = $true
{line}
if ($before -ne (Get-ExecutionPolicy -Scope CurrentUser)) {{ throw 'Policy changed' }}
"#
                );
                let out = Process::new("pwsh")
                    .args(["-NoProfile", "-NonInteractive", "-Command", &script])
                    .current_dir(&dir)
                    .output()
                    .unwrap();
                assert!(
                    out.status.success(),
                    "{}",
                    String::from_utf8_lossy(&out.stderr)
                );
                assert!(!out.stdout.is_empty());
                println!("{}", String::from_utf8_lossy(&out.stdout));
            }
            continue;
        }
        let yes = drive(req, |_| true, false);
        assert_eq!(yes.completed, Some(true), "{yes:?}");
    }
    assert_eq!(git(&dir, &["config", "--global", "core.longpaths"]), "true");
}

#[test]
#[ignore = "runs local package managers against empty offline projects"]
fn projects() {
    if std::env::var_os("BURL_MANAGER_CASE").is_none() {
        let temp = tempfile::tempdir().unwrap();
        let status = Process::new(std::env::current_exe().unwrap())
            .args(["--exact", "windows::projects", "--ignored", "--nocapture"])
            .current_dir(temp.path())
            .env("BURL_MANAGER_CASE", "1")
            .env("CARGO_NET_OFFLINE", "true")
            .env("PIP_NO_INDEX", "1")
            .env("PIP_DISABLE_PIP_VERSION_CHECK", "1")
            .env("UV_OFFLINE", "1")
            .env("UV_PYTHON_DOWNLOADS", "never")
            .env("UV_CACHE_DIR", temp.path().join("uv-cache"))
            .env("NPM_CONFIG_OFFLINE", "true")
            .env("NPM_CONFIG_CACHE", temp.path().join("npm-cache"))
            .env("COREPACK_ENABLE_NETWORK", "0")
            .env("NPM_CONFIG_UPDATE_NOTIFIER", "false")
            .env("NPM_CONFIG_AUDIT", "false")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    for (file, content, prepare, expect) in [
        (
            "Cargo.toml",
            "[package]\nname=\"example\"\nversion=\"0.1.0\"\nedition=\"2021\"\n",
            "",
            "target",
        ),
        ("requirements.txt", "", "", ".venv/Scripts/python.exe"),
        (
            "pyproject.toml",
            "[project]\nname=\"example\"\nversion=\"0.1.0\"\nrequires-python=\">=3.11\"\n",
            "uv lock --offline",
            ".venv",
        ),
        (
            "package.json",
            r#"{"name":"example","private":true}"#,
            "pnpm install --lockfile-only --offline",
            "pnpm-lock.yaml",
        ),
        (
            "package.json",
            r#"{"name":"example","private":true}"#,
            "bun install --lockfile-only --offline",
            "bun.lock",
        ),
        (
            "package.json",
            r#"{"name":"example","private":true}"#,
            "yarn install --offline",
            "yarn.lock",
        ),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        fs::write(dir.join(file), content).unwrap();
        if file == "Cargo.toml" {
            fs::create_dir(dir.join("src")).unwrap();
            fs::write(dir.join("src/main.rs"), "fn main(){}").unwrap();
        }
        if prepare.starts_with("bun ") {
            fs::write(
                dir.join(file),
                r#"{"name":"example","private":true,"workspaces":["fixture"]}"#,
            )
            .unwrap();
            fs::create_dir(dir.join("fixture")).unwrap();
            fs::write(
                dir.join("fixture/package.json"),
                r#"{"name":"fixture","version":"1.0.0"}"#,
            )
            .unwrap();
        }
        println!("Installing {file} {prepare}");
        if !prepare.is_empty() {
            let out = Process::new("pwsh")
                .args(["-NoProfile", "-NonInteractive", "-Command", prepare])
                .current_dir(dir)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
        let run = command(dir, "install-packages", "install the packages", false);
        println!("{}", run.rows[0].detail);
        assert!(dir.join(expect).exists());
        temp.close().unwrap();
    }
}

/// Real Git pushes to a local bare repo. Only the endpoint is rewritten for gh.exe.
/// Check the request body sent over HTTP and serve the actual commit on loopback.
#[test]
#[ignore = "simulates the Pages API, using a local git transport and HTTP server"]
fn pages_round_trip() {
    if std::env::var_os("BURL_TEST_PAGES").is_none() {
        let root = tempfile::tempdir().unwrap();
        let bin = root.path().join("bin");
        fs::create_dir(&bin).unwrap();
        let dir = root.path().join("site");
        fs::create_dir(&dir).unwrap();
        repo(&dir);
        remote(&dir);
        fs::write(
            dir.join("transport"),
            r#"case "$*" in
  *git-upload-pack*) exec git upload-pack ../hub.git ;;
  *git-receive-pack*) exec git receive-pack ../hub.git ;;
  *) exit 2 ;;
esac
"#,
        )
        .unwrap();
        fs::write(bin.join("gh.ps1"), r#"
$endpoint = 'repos/burl-fixture/hub/pages'
if ($args[0] -ne 'api' -or $env:BURL_TEST_PAGES -notmatch '^http://127\.0\.0\.1:\d+/hub/$') { throw 'Unexpected command' }
$i = if ($args[1] -eq '-X') { 3 } else { 1 }
if ($args[$i] -notin @($endpoint, "$endpoint/builds/latest")) { throw 'Unexpected API path' }
$args[$i] = $env:BURL_TEST_PAGES.Replace('/hub/', '/') + $args[$i]
& gh.exe @args
exit $LASTEXITCODE
"#).unwrap();
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/hub/", server.local_addr().unwrap());
        let paths = std::env::var_os("PATH").unwrap();
        let path = std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(&paths)))
            .unwrap();
        let mut child = Process::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "windows::pages_round_trip",
                "--ignored",
                "--nocapture",
            ])
            .env("PATH", path)
            .env("BURL_TEST_PAGES", &url)
            .env("GIT_SSH_COMMAND", "sh ./transport")
            .env("GIT_SSH_VARIANT", "simple")
            .env("GIT_ALLOW_PROTOCOL", "ssh:file")
            .env("GIT_CONFIG_GLOBAL", root.path().join("global.config"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GH_CONFIG_DIR", root.path().join("gh-config"))
            .env("GH_HOST", server.local_addr().unwrap().to_string())
            .env("GH_ENTERPRISE_TOKEN", "loopback-fixture")
            .env("GH_TOKEN", "loopback-fixture")
            .env("GH_NO_UPDATE_NOTIFIER", "1")
            .env("NO_PROXY", "127.0.0.1")
            .env("HTTPS_PROXY", "http://127.0.0.1:1")
            .env("HTTP_PROXY", "http://127.0.0.1:1")
            .env_remove("GITHUB_TOKEN")
            .current_dir(&dir)
            .spawn()
            .unwrap();
        server.set_nonblocking(true).unwrap();
        let start = Instant::now();
        let mut served = Vec::new();
        let mut enabled = false;
        let hub = root.path().join("hub.git");
        while child.try_wait().unwrap().is_none() {
            assert!(start.elapsed() < Duration::from_secs(180));
            let Some(mut socket) = accept_request(&server) else {
                continue;
            };
            let mut stream = BufReader::new(&socket);
            let mut request = String::new();
            stream.read_line(&mut request).unwrap();
            let mut size = 0;
            for line in stream.by_ref().lines() {
                let line = line.unwrap();
                if line.is_empty() {
                    break;
                }
                if let Some(n) = line.to_lowercase().strip_prefix("content-length: ") {
                    size = n.parse::<usize>().unwrap();
                }
            }
            assert!(size < 1024);
            let mut data = vec![0; size];
            stream.read_exact(&mut data).unwrap();
            let mut status = "200 OK";
            let site =
                serde_json::json!({"html_url":url,"source":{"branch":"gh-pages","path":"/"}});
            let body = match request.trim_end() {
                "GET /repos/burl-fixture/hub/pages HTTP/1.1"
                    if dir.join("other-source").exists() =>
                {
                    serde_json::json!({"html_url":url,"source":{"branch":"main","path":"/docs"}})
                        .to_string()
                }
                "GET /repos/burl-fixture/hub/pages HTTP/1.1" if !enabled => {
                    status = "404 Not Found";
                    serde_json::json!({"message":"Not Found"}).to_string()
                }
                "GET /repos/burl-fixture/hub/pages HTTP/1.1" => site.to_string(),
                "POST /repos/burl-fixture/hub/pages HTTP/1.1" => {
                    assert!(!enabled);
                    assert_eq!(git(&hub, &["show", "gh-pages:index.html"]), "one");
                    assert_eq!(
                        serde_json::from_slice::<serde_json::Value>(&data).unwrap(),
                        serde_json::json!({"source":{"branch":"gh-pages","path":"/"}})
                    );
                    enabled = true;
                    status = "201 Created";
                    site.to_string()
                }
                "GET /repos/burl-fixture/hub/pages/builds/latest HTTP/1.1" if enabled => {
                    let sha = git(&hub, &["rev-parse", "gh-pages"]);
                    serde_json::json!({"status":"built","commit":sha}).to_string()
                }
                "GET /hub/ HTTP/1.1" if enabled => {
                    let text = git(&hub, &["show", "gh-pages:index.html"]);
                    served.push(text.clone());
                    text
                }
                _ => panic!("Unexpected request: {request}"),
            };
            write!(
                socket,
                "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
        assert!(child.wait().unwrap().success());
        assert_eq!(served, ["one", "two", "keep"]);
        root.close().unwrap();
        return;
    }
    let dir = std::env::current_dir().unwrap();
    assert!(dir.starts_with(std::env::temp_dir()));
    assert_eq!(std::env::var("GIT_SSH_COMMAND").unwrap(), "sh ./transport");
    let probe = Process::new("pwsh")
        .args(["-NoProfile", "-Command", "(Get-Command gh).Source"])
        .output()
        .unwrap();
    let gh = dir.parent().unwrap().join("bin/gh.ps1");
    assert_eq!(Path::new(String::from_utf8_lossy(&probe.stdout).trim()), gh);
    git(
        &dir,
        &[
            "remote",
            "set-url",
            "origin",
            "git@github.com:burl-fixture/hub.git",
        ],
    );
    fs::create_dir(dir.join("dist")).unwrap();
    let req = Request::new("publish this site to pages", &dir);
    let hub = dir.join("../hub.git");
    let main = git(&dir, &["rev-parse", "HEAD"]);
    let local = git(&dir, &["rev-parse", "HEAD~1"]);
    let html = dir.join("dist/index.html");
    fs::write(&html, "preview").unwrap();
    fs::write(dir.join("other-source"), "").unwrap();
    let blocked = drive(
        req.clone(),
        |q| q.preview || q.text.starts_with("Check Pages settings"),
        false,
    );
    assert_eq!(blocked.completed, Some(false));
    assert!(blocked.message.contains("main /docs"), "{blocked:?}");
    fs::remove_file(dir.join("other-source")).unwrap();
    for stage in [
        "Run, stop",
        "Look for an earlier version",
        "Push gh-pages",
        "changed origin",
    ] {
        let mut reached = false;
        let declined = drive(
            req.clone(),
            |q| {
                if q.text.starts_with(stage) {
                    reached = true;
                    return false;
                }
                if stage == "changed origin" && q.text.starts_with("Push gh-pages") {
                    reached = true;
                    git(
                        &dir,
                        &[
                            "config",
                            "remote.origin.pushurl",
                            "git@github.com:burl-fixture/other.git",
                        ],
                    );
                }
                true
            },
            false,
        );
        assert!(reached && declined.completed == Some(false), "{declined:?}");
        if stage == "changed origin" {
            assert!(
                declined.message.contains("destination differs"),
                "{declined:?}"
            );
            git(&dir, &["config", "--unset", "remote.origin.pushurl"]);
        }
        assert_eq!(git(&dir, &["branch", "--list"]), "* main");
        assert!(git(&hub, &["branch", "--list", "gh-pages"]).is_empty());
        assert_eq!(git(&dir, &["worktree", "list"]).lines().count(), 1);
    }
    // A user's own gh-pages checkout must keep its original tip and local edits.
    git(
        &dir,
        &["worktree", "add", "-b", "gh-pages", "../unrelated", &local],
    );
    let draft = dir.join("../unrelated/file.txt");
    fs::write(&draft, "local edits").unwrap();
    fs::write(dir.join("dist/old.txt"), "earlier version").unwrap();
    for version in ["cancel", "one", "two"] {
        if version == "one" {
            let first = git(&hub, &["rev-parse", "gh-pages"]);
            assert_eq!(git(&hub, &["rev-list", "--parents", "gh-pages"]), first);
            assert!(git(&hub, &["ls-tree", "--name-only", "gh-pages"]).contains("old.txt"));
            fs::remove_file(dir.join("dist/old.txt")).unwrap();
            for stage in ["Fetch the earlier version", "Push gh-pages"] {
                let declined = drive(req.clone(), |q| !q.text.starts_with(stage), false);
                assert_eq!(declined.completed, Some(false), "{declined:?}");
                assert!(declined.message.contains(stage), "{declined:?}");
                assert_eq!(git(&hub, &["rev-parse", "gh-pages"]), first);
                assert_eq!(git(&dir, &["worktree", "list"]).lines().count(), 2);
            }
        }
        fs::write(&html, version).unwrap();
        let mut activations = 0;
        let result = drive(
            req.clone(),
            |q| {
                if q.text.starts_with("Push gh-pages") {
                    assert!(q.text.contains("burl-fixture/hub"));
                    assert!(q.target.ends_with(":refs/heads/gh-pages"));
                }
                if q.text.starts_with("Turn on GitHub") {
                    assert_eq!(q.risk.level, Level::H);
                    assert!(q.target.contains("source[branch]=gh-pages"));
                    activations += 1;
                    return version != "cancel";
                }
                true
            },
            version == "two",
        );
        assert_eq!(result.completed, Some(version != "cancel"), "{result:?}");
        assert_eq!(activations, usize::from(version != "two"), "{result:?}");
        assert_eq!(git(&dir, &["worktree", "list"]).lines().count(), 2);
        assert_eq!(git(&dir, &["branch", "--show-current"]), "main");
        assert_eq!(git(&dir, &["rev-parse", "HEAD"]), main);
        assert_eq!(git(&dir, &["rev-parse", "gh-pages"]), local);
        assert_eq!(fs::read_to_string(&draft).unwrap(), "local edits");
    }
    assert_eq!(
        git(&hub, &["ls-tree", "--name-only", "gh-pages"]),
        ".nojekyll\nindex.html"
    );
    assert_eq!(git(&hub, &["show", "gh-pages~1:index.html"]), "cancel");
    assert_eq!(
        git(&dir.join("../hub.git"), &["show", "gh-pages:index.html"]),
        "one"
    );
    for (version, prompt) in [
        ("skip-check", "Wait for the build"),
        ("keep", "Put the earlier version back online?"),
    ] {
        fs::write(&html, version).unwrap();
        let mut declined = false;
        let result = drive(
            req.clone(),
            |q| {
                if q.text == prompt {
                    declined = true;
                    assert!(q.risk.network);
                    if version == "keep" {
                        assert_eq!(q.risk.level, Level::H);
                        assert!(q.target.contains("--force-with-lease=gh-pages:"));
                    }
                    return false;
                }
                true
            },
            version == "keep",
        );
        assert!(declined && result.completed == Some(false), "{result:?}");
        assert_eq!(git(&hub, &["show", "gh-pages:index.html"]), version);
        assert_eq!(git(&dir, &["worktree", "list"]).lines().count(), 2);
        assert_eq!(git(&dir, &["rev-parse", "gh-pages"]), local);
        assert_eq!(fs::read_to_string(&draft).unwrap(), "local edits");
    }
}

/// Exercise the destructive branches in a child with substitute tools. The
/// child has no Docker endpoint and never selects a real filesystem item.
#[test]
#[ignore = "uses local CLI fixtures for Docker and squash-merge detection"]
fn isolated_tools() {
    if std::env::var_os("BURL_ISOLATED_TOOLS").is_none() {
        let root = tempfile::tempdir().unwrap();
        let tools = root.path().join("tools");
        fs::create_dir(&tools).unwrap();
        fs::write(tools.join("docker.ps1"),r#"
$call = $args -join ' '
switch ($call) {
    'desktop start' { 'started' }
    'system df --format json' { '{"Type":"Build Cache","Reclaimable":"128MB"}' }
    'system df -v --format json' { '{"Volumes":[{"Name":"burl-test-volume","Links":0,"Size":"128MB"}]}' }
    'builder prune -f' { Set-Content -LiteralPath build.bin -Value '' }
    'volume rm burl-test-volume' { Set-Content -LiteralPath volume.bin -Value '' }
    default { throw 'Unexpected Docker call' }
}
"#).unwrap();
        fs::write(tools.join("gh.ps1"),r#"
if (($args -join ' ') -ne 'pr list --state merged --head finished --limit 1 --json number --jq length') { throw 'Unexpected gh call' }
'1'
"#).unwrap();
        let paths = std::env::var_os("PATH").unwrap();
        let path =
            std::env::join_paths(std::iter::once(tools).chain(std::env::split_paths(&paths)))
                .unwrap();
        let status = Process::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "windows::isolated_tools",
                "--ignored",
                "--nocapture",
            ])
            .env("PATH", path)
            .env("BURL_ISOLATED_TOOLS", root.path())
            .env("GIT_ALLOW_PROTOCOL", "file")
            .env("NPM_CONFIG_CACHE", root.path().join("cache"))
            .env("NPM_CONFIG_OFFLINE", "true")
            .env("DOCKER_HOST", "npipe:////./pipe/burl-test-missing")
            .env("DOCKER_CONFIG", root.path().join("docker-config"))
            .env_remove("DOCKER_CONTEXT")
            .env("GH_CONFIG_DIR", root.path().join("gh-config"))
            .env_remove("GH_TOKEN")
            .env_remove("GITHUB_TOKEN")
            .current_dir(root.path())
            .status()
            .unwrap();
        assert!(status.success());
        root.close().unwrap();
        return;
    }
    let root = std::env::current_dir().unwrap();
    assert!(root.starts_with(std::env::temp_dir()));
    assert_eq!(std::env::var_os("BURL_ISOLATED_TOOLS").unwrap(), root);
    for name in ["docker", "gh"] {
        let probe = Process::new("pwsh")
            .args([
                "-NoProfile",
                "-Command",
                &format!("(Get-Command {name}).Source"),
            ])
            .output()
            .unwrap();
        assert_eq!(
            Path::new(String::from_utf8_lossy(&probe.stdout).trim()),
            root.join(format!("tools/{name}.ps1"))
        );
    }
    let dir = root.join("site");
    fs::create_dir(&dir).unwrap();
    repo(&dir);
    remote(&dir);
    git(&dir, &["switch", "-c", "finished"]);
    fs::write(dir.join("feature"), "new").unwrap();
    git(&dir, &["add", "feature"]);
    git(&dir, &["commit", "-qm", "feature"]);
    let sha = git(&dir, &["rev-parse", "HEAD"]);
    git(&dir, &["push", "-u", "origin", "finished"]);
    git(&dir, &["switch", "main"]);
    git(&dir.join("../hub.git"), &["branch", "-D", "finished"]);
    for allow in [false, true] {
        let (send, events) = start(Request::new("tidy branches", &dir));
        let mut undoing = false;
        loop {
            let Event::Sheet(sheet) = events.recv_blocking().unwrap() else {
                panic!()
            };
            if let Some(done) = sheet.completed {
                assert_eq!(done, allow, "{sheet:?}");
                if !done || undoing {
                    break;
                }
                assert!(git(&dir, &["branch", "--list", "finished"]).is_empty());
                undoing = true;
                send.try_send(Command::Undo).unwrap();
            } else if let Some(q) = &sheet.question {
                send.try_send(if q.preview {
                    Command::Run
                } else if !q.choices.is_empty() {
                    assert_eq!(q.choices.len(), 1);
                    assert_eq!(q.choices[0].label, "finished");
                    assert!(!q.choices[0].checked);
                    Command::Pick(vec![0])
                } else if q.risk.level == Level::H {
                    assert!(q.target.contains("finished"));
                    if allow {
                        Command::ConfirmHard
                    } else {
                        Command::No
                    }
                } else {
                    Command::Approve
                })
                .unwrap();
            }
        }
        assert_eq!(git(&dir, &["rev-parse", "finished"]), sha);
    }
    let mut req = Request::new("fix", &dir);
    req.error = Some((
        "Cannot connect to the Docker daemon".into(),
        1,
        "docker ps".into(),
    ));
    assert_eq!(drive(req, |_| true, false).completed, Some(true));
    for (name, marker) in [
        ("Docker build cache", "build.bin"),
        ("Docker volumes", "volume.bin"),
    ] {
        let marker = dir.join(marker);
        // Use a realistic cache size so background disk writes are small next to the measured change.
        {
            let mut file = fs::File::create_new(&marker).unwrap();
            let block = vec![1u8; 1_000_000];
            for _ in 0..128 {
                file.write_all(&block).unwrap();
            }
            file.sync_all().unwrap();
        }
        for allow in [false, true] {
            let (send, events) = start(Request::new("clean up disk space", &dir));
            let mut asks = 0;
            loop {
                let Event::Sheet(sheet) = events.recv_blocking().unwrap() else {
                    panic!()
                };
                if let Some(done) = sheet.completed {
                    println!("{name} · {allow} · {}", sheet.message);
                    assert_eq!(done, allow, "{}", sheet.message);
                    assert_eq!(asks, if name == "Docker volumes" { 2 } else { 1 });
                    assert_eq!(fs::metadata(&marker).unwrap().len() < 128_000_000, allow);
                    break;
                }
                if let Some(q) = &sheet.question {
                    let cmd = if q.preview {
                        Command::Run
                    } else if !q.choices.is_empty() {
                        let i = q
                            .choices
                            .iter()
                            .position(|v| v.label.starts_with(name))
                            .unwrap();
                        Command::Pick(vec![i])
                    } else {
                        assert!(
                            q.target == "docker builder prune -f" || q.target == "burl-test-volume"
                        );
                        assert_eq!(q.risk.level, Level::H);
                        asks += 1;
                        if allow || (name == "Docker volumes" && asks == 1) {
                            Command::ConfirmHard
                        } else {
                            Command::No
                        }
                    };
                    send.try_send(cmd).unwrap();
                }
            }
        }
    }
}

#[test]
#[ignore = "runs the optional CIM lookup and forced stop against a second child owned by this test"]
fn force_stop() {
    let temp = tempfile::tempdir().unwrap();
    let mut child = Process::new(std::env::current_exe().unwrap())
        .args(["--exact", "listener_child"])
        .current_dir(temp.path())
        .env("BURL_TEST_LISTEN", temp.path().join("port"))
        .spawn()
        .unwrap();
    let steps = burl_core::catalog::skill("free-port").unwrap()["steps"]
        .as_array()
        .unwrap();
    let mut b = burl_core::template::Bindings::new(serde_json::json!({}));
    b.prepare(&serde_json::json!({}), Some(&child.id().to_string()))
        .unwrap();
    for id in ["show", "force"] {
        let step = steps.iter().find(|s| s["id"] == id).unwrap();
        let cmd = b
            .fill(
                step["pwsh"].as_str().unwrap(),
                burl_core::template::Mode::PowerShell,
            )
            .unwrap();
        assert!(child.try_wait().unwrap().is_none());
        if id == "force" {
            assert_eq!(cmd, format!("Stop-Process -Id {} -Force", child.id()))
        }
        let out = Process::new("pwsh")
            .args(["-NoProfile", "-NonInteractive", "-Command", &cmd])
            .current_dir(temp.path())
            .output()
            .unwrap();
        assert!(out.status.success());
        if id == "show" {
            assert!(String::from_utf8_lossy(&out.stdout).contains(&child.id().to_string()))
        }
    }
    assert!(!child.wait().unwrap().success());
}

#[test]
#[ignore = "checks the routed retry and HTTP verification against a loopback server"]
fn retry_port() {
    let temp = tempfile::tempdir().unwrap();
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let mut req = Request::new("Free it and start again", temp.path());
    req.error = Some((
        format!("EADDRINUSE: address already in use :{port}"),
        1,
        "npm run dev".into(),
    ));
    let (send, events) = start(req);
    let mut http = None;
    loop {
        match events.recv_blocking().unwrap() {
            Event::Sheet(sheet) => {
                if let Some(q) = &sheet.question {
                    assert!(!q.input);
                    send.try_send(if q.preview {
                        Command::Run
                    } else {
                        Command::Approve
                    })
                    .unwrap();
                }
                if let Some(done) = sheet.completed {
                    assert!(done, "{sheet:?}");
                    assert_eq!(sheet.message, format!("Port {port} answers"));
                    break;
                }
            }
            Event::NewTab { command, cwd, .. } => {
                assert_eq!(command, "npm run dev");
                assert_eq!(cwd, temp.path());
                let server = TcpListener::bind(("127.0.0.1", port)).unwrap();
                http = Some(thread::spawn(move || {
                    let (mut socket, _) = server.accept().unwrap();
                    let mut buf = [0; 2048];
                    assert!(socket.read(&mut buf).unwrap() > 0);
                    socket
                        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
                        .unwrap();
                }));
            }
            _ => panic!(),
        }
    }
    http.unwrap().join().unwrap();
}

#[test]
#[ignore = "uses an installed uv Python version different from the default, with no package downloads"]
fn runtime_switch() {
    if std::env::var_os("BURL_RUNTIME_CHECK").is_none() {
        let t = tempfile::tempdir().unwrap();
        let status = Process::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "windows::runtime_switch",
                "--ignored",
                "--nocapture",
            ])
            .current_dir(t.path())
            .env("BURL_RUNTIME_CHECK", "1")
            .env("PIP_NO_INDEX", "1")
            .env("PIP_DISABLE_PIP_VERSION_CHECK", "1")
            .status()
            .unwrap();
        assert!(status.success());
        t.close().unwrap();
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let python = |exe: &Path| {
        let out = Process::new(exe)
            .arg("--version")
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(out.status.success());
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    let before = python(Path::new("python"));
    let versions = Process::new("uv")
        .args(["python", "list", "--only-installed", "--offline"])
        .output()
        .unwrap();
    let list = String::from_utf8(versions.stdout).unwrap();
    let wanted = list
        .lines()
        .filter(|s| s.contains(r"\uv\python\"))
        .filter_map(|s| s.strip_prefix("cpython-")?.split('-').next())
        .find(|v| !before.ends_with(v))
        .unwrap();
    fs::write(dir.join(".python-version"), wanted).unwrap();
    fs::write(dir.join("requirements.txt"), "").unwrap();
    let req = Request::new("get this project running", dir);
    let no = drive(req.clone(), |q| q.preview, false);
    assert_eq!(no.completed, Some(false));
    assert!(!dir.join(".venv").exists());
    let (send, events) = start(req);
    let mut selected = false;
    loop {
        match events.recv_blocking().unwrap() {
            Event::Sheet(s) => {
                if let Some(done) = s.completed {
                    assert!(done && selected, "{s:?}");
                    break;
                }
                if let Some(q) = s.question {
                    send.try_send(if q.preview {
                        Command::Run
                    } else {
                        Command::Approve
                    })
                    .unwrap();
                }
            }
            Event::Runtime(path) => {
                assert!(
                    std::env::split_paths(&path)
                        .next()
                        .unwrap()
                        .to_string_lossy()
                        .contains(wanted)
                );
                selected = true;
            }
            _ => panic!(),
        }
    }
    assert!(python(&dir.join(".venv/Scripts/python.exe")).ends_with(wanted));
    assert_eq!(python(Path::new("python")), before);
    println!("Project Python {wanted}, default {before}");
}

#[test]
#[ignore = "needs Go, Poetry and Yarn 4 on PATH"]
fn additional_managers() {
    if std::env::var_os("BURL_MORE_MANAGERS").is_none() {
        let temp = tempfile::tempdir().unwrap();
        let status = Process::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "windows::additional_managers",
                "--ignored",
                "--nocapture",
            ])
            .current_dir(temp.path())
            .env("BURL_MORE_MANAGERS", "1")
            .env("POETRY_CACHE_DIR", temp.path().join("poetry-cache"))
            .env("POETRY_CONFIG_DIR", temp.path().join("poetry-config"))
            .env("POETRY_VIRTUALENVS_IN_PROJECT", "true")
            .env("POETRY_NO_INTERACTION", "1")
            .env("GOPROXY", "off")
            .env("GOTOOLCHAIN", "local")
            .env("GOTELEMETRY", "off")
            .env("GOPATH", temp.path().join("go-path"))
            .env("GOCACHE", temp.path().join("go-cache"))
            .env("YARN_ENABLE_TELEMETRY", "0")
            .env("YARN_ENABLE_NETWORK", "0")
            .env("YARN_GLOBAL_FOLDER", temp.path().join("yarn-cache"))
            .status()
            .unwrap();
        assert!(status.success());
        temp.close().unwrap();
        return;
    }
    for (file, contents, prepare, expected) in [
        (
            "go.mod",
            "module example.test/local\n\ngo 1.22\n",
            "",
            "go mod download",
        ),
        (
            "pyproject.toml",
            "[tool.poetry]\npackage-mode = false\n[tool.poetry.dependencies]\npython = \">=3.11,<4.0\"\n",
            "poetry lock",
            "poetry install",
        ),
        (
            "package.json",
            r#"{"name":"example","private":true}"#,
            "yarn install",
            "yarn install --immutable",
        ),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        fs::write(dir.join(file), contents).unwrap();
        if prepare == "yarn install" {
            // Keep Yarn inside this project even when a parent has a manifest.
            fs::write(dir.join("yarn.lock"), "").unwrap();
        }
        if !prepare.is_empty() {
            let out = Process::new("pwsh")
                .args(["-NoProfile", "-NonInteractive", "-Command", prepare])
                .current_dir(dir)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{prepare} {} {}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }
        let run = command(dir, "install-packages", "install dependencies", false);
        assert_eq!(run.rows[0].detail, expected);
        println!("{expected}");
        temp.close().unwrap();
    }
}
