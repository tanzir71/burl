use super::*;
use std::{
    io::{Read, Write},
    net::TcpListener,
};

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
    let mut conflict = Request::new("Show files", dir);
    conflict.error = Some((
        String::from_utf8_lossy(&merge.stdout).into_owned(),
        1,
        "git merge topic".into(),
    ));
    assert_eq!(drive(conflict, |_| true, false).output, "file.txt");
    run("cancel-merge", "abort merge");
    assert!(!dir.join(".git/MERGE_HEAD").exists());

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
        let Ok((mut socket, _)) = server.accept() else {
            thread::sleep(Duration::from_millis(20));
            continue;
        };
        let mut buf = [0; 4096];
        let n = socket.read(&mut buf).unwrap();
        let req = String::from_utf8_lossy(&buf[..n]);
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
        if let Some(q) = sheet.question {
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
