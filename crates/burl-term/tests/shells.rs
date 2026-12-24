//! Run independently per shell. See handover/09-proof.md for the environment.
use burl_term::{Notice, Palette, Session, Size};
use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};

const SIZE: Size = Size {
    cols: 100,
    rows: 30,
    cell_width: 8,
    cell_height: 20,
};

#[test]
#[ignore = "starts the selected interactive shell with a real PTY"]
fn command_blocks() {
    let expected = std::env::var(if cfg!(windows) { "BURL_SHELL" } else { "SHELL" }).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let child = dir.path().join("a b;c");
    std::fs::create_dir(&child).unwrap();
    let (s, _, events) = Session::in_folder(SIZE, Palette::default(), dir.path().to_owned());
    let take = || {
        let start = Instant::now();
        loop {
            match events.try_recv() {
                Ok(Notice::Failed(e) | Notice::Rejected(e)) => panic!("{e}"),
                Ok(Notice::Closed) => panic!("unexpected shell exit"),
                Ok(n) => return n,
                Err(_) if start.elapsed() < Duration::from_secs(16) => {
                    thread::sleep(Duration::from_millis(3))
                }
                _ => panic!(
                    "no shell mark, screen {:?}",
                    s.try_frame().map(|f| f.text())
                ),
            }
        }
    };
    let Notice::Started(shell) = take() else {
        panic!("launch")
    };
    assert_eq!(shell, expected);
    let Notice::Prompt(mut folder) = take() else {
        panic!("first prompt")
    };
    assert_eq!(
        Path::new(&folder).canonicalize().unwrap(),
        dir.path().canonicalize().unwrap(),
        "{folder}"
    );
    let ps = shell == "powershell.exe" || shell == "pwsh.exe";
    let cases = if ps {
        vec![
            ("Set-PSReadLineOption -HistorySaveStyle SaveNothing", "", 0),
            ("'a;b\\c'", "a;b\\c", 0),
            (
                "if ($env:BURL_NONCE) { 'leak' } else { 'private' }",
                "private",
                0,
            ),
            ("cmd /c exit 7", "", 7),
            ("'one'\n'two'", "one\ntwo", 0),
            ("Set-Location 'a b;c'", "", 0),
        ]
    } else {
        vec![
            ("printf '%s\\n' 'a;b\\c'", "a;b\\c", 0),
            (
                "sh -c 'test -z \"$BURL_NONCE\" && echo private'",
                "private",
                0,
            ),
            ("sh -c 'exit 7'", "", 7),
            ("echo one\necho two", "one\ntwo", 0),
            ("echo three\nsh -c 'exit 4'", "three", 4),
            ("cd 'a b;c'", "", 0),
        ]
    };
    for (line, stdout, exit) in cases {
        s.submit(line.into());
        let Notice::Running(echo) = take() else {
            panic!("no start for {line:?}")
        };
        assert_eq!(echo, line);
        let Notice::Finished(block) = take() else {
            panic!("no finish for {line:?}")
        };
        assert_eq!(block.command, line);
        assert_eq!(block.folder, folder);
        assert_eq!(block.output.text(), stdout, "output for {line:?}");
        assert_eq!(block.exit, Some(exit), "{line:?}");
        let Notice::Prompt(next) = take() else {
            panic!("no prompt")
        };
        folder = next;
    }
    assert_eq!(
        Path::new(&folder).canonicalize().unwrap(),
        child.canonicalize().unwrap(),
        "{folder}"
    );
    println!("{shell} passed, including multiline input and folder with a semicolon");
    s.submit("exit".into());
    assert!(matches!(take(), Notice::Running(_)));
}
