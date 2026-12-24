//! Optional ConPTY integration checks. Run with cargo test -p burl-term --test programs -- --ignored
#![cfg(windows)]
use burl_term::{Frame, Notice, Palette, Session, Size};
use std::{
    fs::File,
    io::Write,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

const SIZE: Size = Size {
    cols: 120,
    rows: 36,
    cell_width: 8,
    cell_height: 21,
};
fn shell() -> Session {
    let (s, _, events) = Session::launch(SIZE, Palette::default());
    let until = Instant::now() + Duration::from_secs(15);
    loop {
        match events.try_recv() {
            Ok(Notice::Failed(e)) => panic!("{e}"),
            Ok(Notice::Started(name)) => {
                println!("Started {name}");
                break;
            }
            _ => assert!(Instant::now() < until, "Shell did not start"),
        }
        thread::sleep(Duration::from_millis(10));
    }
    s.write(b"Write-Host ('Burl' + 'Ready')\r".to_vec());
    wait(&s, "BurlReady");
    s
}
fn text(f: &Frame) -> String {
    f.rows
        .iter()
        .map(|row| row.iter().map(|s| s.text.as_str()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}
fn wait(s: &Session, needle: &str) {
    let until = Instant::now() + Duration::from_secs(25);
    while Instant::now() < until {
        if s.try_frame().is_some_and(|f| text(&f).contains(needle)) {
            return;
        }
        thread::sleep(Duration::from_millis(40));
    }
    panic!("Timed out waiting for {needle:?}");
}
fn returned(s: &Session) {
    s.write(b"Write-Host ('Back' + 'AtPrompt')\r".to_vec());
    wait(s, "BackAtPrompt");
    s.write(b"exit\r".to_vec());
}

#[test]
#[ignore = "needs Vim on PATH"]
fn vim() {
    let s = shell();
    s.write(b"vim -Nu NONE -i NONE -n\r".to_vec());
    wait(&s, "Vi IMproved");
    thread::sleep(Duration::from_millis(650));
    s.resize(Size {
        cols: 91,
        rows: 25,
        ..SIZE
    });
    thread::sleep(Duration::from_millis(500));
    s.write(b"iBurl editor test".to_vec());
    wait(&s, "Burl editor test");
    s.write(b"\x1b:q!\r".to_vec());
    thread::sleep(Duration::from_millis(500));
    returned(&s);
}

#[test]
#[ignore = "needs lazygit on PATH and a Git checkout"]
fn lazygit() {
    // Isolate state from the user's checkout settings and avoid background fetches.
    let dir = format!("../../target/term-check/lg-{}", std::process::id());
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        format!("{dir}/config.yml"),
        "disableStartupPopups: true\ngit:\n  autoFetch: false\nupdate:\n  method: never\n",
    )
    .unwrap();
    let s = shell();
    s.write(format!("lazygit --use-config-dir {dir}\r").into_bytes());
    wait(&s, "Worktrees");
    s.resize(Size {
        cols: 110,
        rows: 31,
        ..SIZE
    });
    s.write(b"\x1b".to_vec());
    thread::sleep(Duration::from_millis(300));
    s.write(b"q".to_vec());
    thread::sleep(Duration::from_millis(500));
    returned(&s);
}

#[test]
#[ignore = "needs Node.js"]
fn dev_server() {
    let s = shell();
    s.write(br#"node -e "const h=require('http'); const s=h.createServer((q,r)=>r.end('Burl'+'ServerOK')); s.listen(0,'127.0.0.1',()=>h.get('http://127.0.0.1:'+s.address().port,r=>r.pipe(process.stdout)))""#.to_vec());
    s.write(vec![13]);
    wait(&s, "BurlServerOK");
    s.copy(true);
    thread::sleep(Duration::from_millis(500));
    returned(&s);
}

#[test]
#[ignore = "needs a WSL distro with htop, specify BURL_TEST_WSL"]
fn htop() {
    let distro = std::env::var("BURL_TEST_WSL").expect("BURL_TEST_WSL");
    assert!(
        distro
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    );
    let s = shell();
    s.write(format!("wsl.exe -d {distro} --exec env TERM=xterm-256color htop\r").into_bytes());
    wait(&s, "Tasks");
    s.resize(Size {
        cols: 101,
        rows: 29,
        ..SIZE
    });
    wait(&s, "Uptime");
    s.write(b"q".to_vec());
    thread::sleep(Duration::from_millis(500));
    returned(&s);
}

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[test]
#[ignore = "streams 100 MiB through cat.exe while resizing the PTY"]
fn large_file() {
    let s = shell();
    s.write(
        b"if (Get-Command cat.exe -ErrorAction Ignore) { Write-Host ('Cat' + 'Available') }\r"
            .to_vec(),
    );
    wait(&s, "CatAvailable");
    std::fs::create_dir_all("../../target/term-check").unwrap();
    let name = format!(
        "../../target/term-check/burl-cat-{}.txt",
        std::process::id()
    );
    let mut file = File::create_new(&name).unwrap();
    let _guard = Scratch(PathBuf::from(&name));
    let mut line = [b'x'; 80];
    line[79] = b'\n';
    let batch = line.repeat(16384);
    for _ in 0..80 {
        file.write_all(&batch).unwrap();
    }
    assert_eq!(file.metadata().unwrap().len(), 100 * 1024 * 1024);
    drop(file);
    s.write(
        format!("cat.exe {name}; if ($LASTEXITCODE -eq 0) {{ Write-Host ('Cat' + 'Complete') }}\r")
            .into_bytes(),
    );
    let start = Instant::now();
    let mut frames = 0;
    let mut resized = 0;
    let mut slowest = Duration::ZERO;
    let mut next_resize = Instant::now();
    loop {
        let now = Instant::now();
        let snapshot = s.try_frame();
        slowest = slowest.max(now.elapsed());
        if let Some(f) = snapshot {
            if f.history > 0 {
                frames += 1;
            }
            if text(&f).contains("CatComplete") {
                assert!(f.history > 0);
                break;
            }
        }
        if now >= next_resize {
            s.resize(Size {
                cols: 100 + (resized % 15),
                rows: 32 + (resized % 5),
                ..SIZE
            });
            resized += 1;
            next_resize = now + Duration::from_millis(250);
        }
        assert!(start.elapsed() < Duration::from_secs(360), "cat timed out");
        thread::sleep(Duration::from_millis(16));
    }
    println!(
        "100 MiB in {:?}, {frames} visible frames, {resized} resizes, longest snapshot {slowest:?}",
        start.elapsed()
    );
    assert!(frames > 1 && resized > 1);
    returned(&s);
}
