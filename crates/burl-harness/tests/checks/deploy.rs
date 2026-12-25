//! Real npm project and HTTP responses. SSH and SCP see only temporary files.
use super::*;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

const SSH: &str = r#"
$ErrorActionPreference='Stop'
$at=[array]::IndexOf($args,'web@burl.invalid')
if ($at -lt 0 -or 'BatchMode=yes' -notin $args -or 'StrictHostKeyChecking=yes' -notin $args) {throw 'Bad SSH options'}
$verb=$args[$at+1]
Add-Content -LiteralPath ./trace -Value $verb
switch ($verb) {
 'test' {if ($args[-2] -eq '-L' -and $args[-1] -ne '/srv/Test/current') {throw 'Wrong link'}}
 'realpath' {Get-Content -LiteralPath ./current}
 'df' {if (Test-Path ./full) {'disk 1024 1024 0 100% /'} else {'disk 1024 0 1024 0% /'}}
 'mkdir' {Set-Content -LiteralPath ./new -Value $args[-1]}
 'ln' {Set-Content -LiteralPath ./pending -Value $args[-2]}
 'mv' {
   if ($args[-1] -ne '/srv/Test/current' -or $args[$at+2] -ne '-Tf') {throw 'Not an atomic swap'}
   Move-Item -LiteralPath ./pending -Destination ./current -Force
 }
 'systemctl' {
   if ($args[-1] -ne 'Site.service') {throw 'Wrong service'}
   if ((Test-Path ./broken) -and (Get-Content ./current) -ne '/srv/Test/releases/old') {throw 'Fixture restart failed'}
 }
 default {throw 'Unexpected command'}
}
"#;
const SCP: &str = r#"
$ErrorActionPreference='Stop'
if ($args[-1] -ne ('web@burl.invalid:'+(Get-Content ./new)+'/')) {throw 'Wrong upload directory'}
if ('-r' -notin $args -or 'BatchMode=yes' -notin $args) {throw 'Wrong upload options'}
if ((Get-Content -LiteralPath (Join-Path $args[-2] 'index.html')) -ne 'deployed') {throw 'Wrong build'}
Add-Content -LiteralPath ./trace -Value 'uploaded'
"#;

const OLD: &str = "/srv/Test/releases/old";
const OTHER: &str = "/srv/Test/releases/newer";

fn exercise(case: &str) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::write(root.join("current"), OLD).unwrap();
    fs::write(root.join(case), "fixture").unwrap();
    fs::write(
        root.join(".npmrc"),
        "offline=true\naudit=false\nupdate-notifier=false\n",
    )
    .unwrap();
    fs::write(
        root.join("package.json"),
        r#"{"scripts":{"build":"node build.js"}}"#,
    )
    .unwrap();
    fs::write(
        root.join("build.js"),
        "const fs=require('fs');fs.mkdirSync('Out');fs.writeFileSync('Out/index.html','deployed');",
    )
    .unwrap();
    let bin = root.join("tools");
    fs::create_dir(&bin).unwrap();
    fs::write(bin.join("ssh.ps1"), SSH).unwrap();
    fs::write(bin.join("scp.ps1"), SCP).unwrap();
    let paths = std::env::var_os("PATH").unwrap();
    let mut req = Request::new("deploy to my server", root);
    req.path = Some(
        std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(&paths)))
            .unwrap()
            .into_string()
            .unwrap(),
    );
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let health = format!("http://{}/Health", listener.local_addr().unwrap());
    let done = Arc::new(AtomicBool::new(false));
    let count = Arc::new(AtomicUsize::new(0));
    let (stop, seen, unhealthy) = (done.clone(), count.clone(), case == "timeout");
    let server = thread::spawn(move || {
        listener.set_nonblocking(true).unwrap();
        while !stop.load(Ordering::Relaxed) {
            let Ok((mut c, _)) = listener.accept() else {
                thread::sleep(Duration::from_millis(10));
                continue;
            };
            c.set_nonblocking(false).unwrap();
            c.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            let mut buf = [0; 12];
            c.read_exact(&mut buf).unwrap();
            assert_eq!(&buf, b"GET /Health ");
            let mut end = [0; 4];
            while &end != b"\r\n\r\n" {
                end.rotate_left(1);
                c.read_exact(&mut end[3..]).unwrap();
            }
            let index = seen.fetch_add(1, Ordering::Relaxed);
            let code = if unhealthy || index == 1 {
                "503 Unavailable"
            } else {
                "200 OK"
            };
            write!(
                c,
                "HTTP/1.1 {code}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
        }
    });
    let mut inputs = [
        "Out",
        "web@burl.invalid",
        "/srv/Test",
        &health,
        "Site.service",
    ]
    .into_iter();
    let mut reviewed = 0;
    let mut answer = |q: &Question| {
        if q.preview {
            return Command::Run;
        }
        if q.input {
            return Command::Fill(inputs.next().unwrap().to_string());
        }
        assert_eq!(q.risk.level, Level::H);
        if q.risk.network {
            reviewed += 1;
            assert!(q.target.contains("web@burl.invalid"));
            if q.text.starts_with("Upload ") {
                assert!(q.target.contains("index.html") && q.target.contains("scp "));
                if case == "decline" {
                    return Command::No;
                }
            }
            if q.text.starts_with("Switch ") {
                assert!(
                    q.target.contains("mv -Tf")
                        && q.target.contains(OLD)
                        && q.target.contains(&health)
                );
                if case == "moved" {
                    fs::write(root.join("current"), OTHER).unwrap();
                }
                if case == "keep" {
                    return Command::No;
                }
            }
            if q.text.starts_with("Point ") && case == "stale" {
                fs::write(root.join("current"), OTHER).unwrap();
            }
        }
        Command::ConfirmHard
    };
    let sheet = if case == "cancel" {
        let (input, events) = start(req);
        let mut cancelled = false;
        loop {
            let Event::Sheet(state) = events.recv_blocking().unwrap() else {
                panic!("Unexpected event")
            };
            if state.completed.is_some() {
                break *state;
            }
            if let Some(q) = &state.question {
                input.try_send(answer(q)).unwrap();
            } else if !cancelled && state.output.contains("1/3 consecutive") {
                input.try_send(Command::Cancel).unwrap();
                cancelled = true;
            }
        }
    } else {
        respond(req, answer, matches!(case, "success" | "stale"))
    };
    done.store(true, Ordering::Relaxed);
    server.join().unwrap();
    let log = fs::read_to_string(root.join("trace")).unwrap_or_default();
    let current = fs::read_to_string(root.join("current")).unwrap();
    assert_eq!(
        sheet.completed,
        Some(case == "success"),
        "{case} · {} · {log}",
        sheet.message
    );
    assert_eq!(
        current.trim(),
        if matches!(case, "moved" | "stale") {
            OTHER
        } else {
            OLD
        },
        "{case} · {}",
        sheet.message
    );
    match case {
        "success" => {
            assert_eq!(reviewed, 4);
            assert_eq!(count.load(Ordering::Relaxed), 8);
            assert_eq!(log.matches("systemctl").count(), 2);
        }
        "broken" | "timeout" | "cancel" => {
            assert!(
                sheet.message.contains("Previous release verified"),
                "{}",
                sheet.message
            );
            assert_eq!(log.matches("mv").count(), 2);
            if case == "timeout" {
                assert!(count.load(Ordering::Relaxed) > 10)
            }
        }
        "decline" | "full" => {
            assert!(
                log.contains("df") && !log.contains("mkdir") && !log.contains("uploaded"),
                "{}",
                sheet.message
            );
            assert_eq!(reviewed, if case == "full" { 1 } else { 2 });
        }
        "moved" | "stale" | "keep" => {
            assert!(log.contains("uploaded"));
            assert_eq!(log.matches("mv").count(), usize::from(case == "stale"));
        }
        _ => unreachable!(),
    }
}

#[test]
#[ignore = "cancel the health check after an approved switch in a disposable fixture"]
fn cancellation_restores_link() {
    exercise("cancel")
}
#[test]
#[ignore = "temporary npm project and SSH shims"]
fn decline_switch_keeps_current() {
    exercise("keep")
}

#[test]
#[ignore = "temporary npm project, SSH shims and local HTTP server"]
fn health_then_undo() {
    exercise("success")
}
#[test]
#[ignore = "temporary npm project, SSH shims and local HTTP server"]
fn restart_failure_restores_link() {
    exercise("broken")
}
#[test]
#[ignore = "temporary npm project, SSH shims and local HTTP server"]
fn declines_before_upload() {
    exercise("decline")
}
#[test]
#[ignore = "temporary npm project, SSH shims and local HTTP server"]
fn low_space_stops_upload() {
    exercise("full")
}
#[test]
#[ignore = "temporary npm project, SSH shims and local HTTP server"]
fn changed_before_switch() {
    exercise("moved")
}
#[test]
#[ignore = "temporary npm project, SSH shims and local HTTP server"]
fn changed_before_undo() {
    exercise("stale")
}
#[test]
#[ignore = "real minute-long health timeout on localhost and simulated SSH"]
fn failed_health_restores_link() {
    exercise("timeout")
}
