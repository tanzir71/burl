//! Opt-in Windows load check, using real independent ConPTY sessions.
#![cfg(windows)]
use burl_harness::threads::Book;
use burl_term::{Notice, Palette, Session, Size};
use std::time::{Duration, Instant};

#[test]
#[ignore = "starts 40 local PowerShell sessions"]
fn forty_threads() {
    let cwd = tempfile::tempdir().unwrap();
    let mut sessions = Vec::new();
    let mut book = Book::default();
    let size = Size {
        cols: 114,
        rows: 30,
        cell_width: 8,
        cell_height: 21,
    };
    for batch in 0..8 {
        for _ in 0..5 {
            book.new_thread(cwd.path().display().to_string());
            sessions.push(Session::in_folder(
                size,
                Palette::default(),
                cwd.path().to_path_buf(),
            ));
        }
        let start = Instant::now();
        for (_, _, rx) in &sessions[batch * 5..] {
            loop {
                assert!(start.elapsed() < Duration::from_secs(45), "prompt timeout");
                match rx.try_recv() {
                    Ok(Notice::Prompt(folder)) => {
                        assert_eq!(std::path::Path::new(&folder), cwd.path());
                        break;
                    }
                    Ok(Notice::Failed(e)) => panic!("{e}"),
                    _ => std::thread::sleep(Duration::from_millis(5)),
                }
            }
        }
    }
    let mut done = [false; 3];
    for (i, (session, _, _)) in sessions[..3].iter().enumerate() {
        session.submit(format!(
            "1..120 | ForEach-Object {{ \"worker{i}-$_\"; Start-Sleep -Milliseconds 20 }}"
        ));
    }
    let mut samples = Vec::new();
    let mut frames = 0;
    let mut parallel = 0;
    let start = Instant::now();
    while !done.iter().all(|v| *v) {
        assert!(start.elapsed() < Duration::from_secs(30));
        for (i, (_, _, rx)) in sessions[..3].iter().enumerate() {
            while let Ok(n) = rx.try_recv() {
                let t = &mut book.list[i];
                match n {
                    Notice::Running(cmd) => t.panes[0].running = Some(cmd),
                    Notice::Finished(block) => {
                        assert_eq!(block.exit, Some(0));
                        let out = block.output.text();
                        for n in 1..=120 {
                            assert!(out.contains(&format!("worker{i}-{n}")))
                        }
                        t.panes[0].running = None;
                        done[i] = true;
                    }
                    Notice::Failed(e) | Notice::Rejected(e) => panic!("{e}"),
                    _ => {}
                }
            }
        }
        if book.list.iter().filter(|t| t.busy()).count() == 3 {
            parallel += 1;
        }
        let at = Instant::now();
        let i = samples.len() % 40;
        book.open(book.list[i].id);
        assert_eq!(book.order("").len(), 40);
        if sessions[i].0.try_frame().is_some() {
            frames += 1;
        }
        samples.push(at.elapsed());
        std::thread::sleep(Duration::from_millis(8));
    }
    samples.sort();
    let p99 = samples[samples.len() * 99 / 100];
    println!(
        "{frames}/{} snapshots, {parallel} ticks with three printing, p99 for switching, sorting and reading a frame {p99:?}",
        samples.len()
    );
    assert!(parallel > 50 && frames > 100 && p99 < Duration::from_millis(16));
}
