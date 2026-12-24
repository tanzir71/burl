//! M2 acceptance on a real Windows pseudoconsole. No mocked parser or UI input.
#![cfg(windows)]
use burl_term::{Notice, Palette, Session, Size};
use std::{
    thread,
    time::{Duration, Instant},
};
const SIZE: Size = Size {
    cols: 116,
    rows: 30,
    cell_width: 8,
    cell_height: 21,
};

fn take(events: &async_channel::Receiver<Notice>, s: &Session) -> Notice {
    let stop = Instant::now() + Duration::from_secs(12);
    loop {
        match events.try_recv() {
            Ok(Notice::Failed(e) | Notice::Rejected(e)) => panic!("{e}"),
            Ok(n) => return n,
            Err(_) if Instant::now() < stop => thread::sleep(Duration::from_millis(4)),
            _ => panic!(
                "timed out, last screen {:?}",
                s.try_frame().map(|f| f.text().trim_end().to_owned())
            ),
        }
    }
}

fn case(i: usize) -> (String, String, i32) {
    if i == 100 {
        return (
            r#"1..60 | ForEach-Object { "row$_"; Start-Sleep -Milliseconds 12 }"#.into(),
            (1..=60)
                .map(|j| format!("row{j}"))
                .collect::<Vec<_>>()
                .join("\n"),
            0,
        );
    }
    let token = format!("result-{i}");
    let (cmd, text, code) = match i % 12 {
        0 => (format!("Write-Output '{token}'"), token, 0),
        1 => (
            format!("Write-Host -ForegroundColor Green '{token}'"),
            token,
            0,
        ),
        2 => (
            format!("[Console]::Error.WriteLine('{token}'); cmd /c exit 7"),
            token,
            7,
        ),
        3 => (format!("cmd /c exit {i}"), String::new(), i as i32),
        4 => (format!("'{token} 界 🚀'"), format!("{token} 界 🚀"), 0),
        5 => (
            format!("'{token}'; 'a;b\\c'"),
            format!("{token}\na;b\\c"),
            0,
        ),
        6 => (format!("'{token}'\n'next'"), format!("{token}\nnext"), 0),
        7 => (format!("[Console]::Write('{token}')"), token, 0),
        8 => (
            format!("'{token}'; 1..45"),
            format!(
                "{token}\n{}",
                (1..=45)
                    .map(|n| n.to_string())
                    .collect::<Vec<_>>()
                    .join("\n")
            ),
            0,
        ),
        9 => (
            format!("if ($env:BURL_NONCE) {{ 'leak' }} else {{ '{token}' }}"),
            token,
            0,
        ),
        10 => (
            format!("[Console]::Write(\"$([char]27)]133;D;8;burl=fake$([char]7)\"); '{token}'"),
            token,
            0,
        ),
        _ => (
            format!("'{token}'; Get-Item ./burl-missing-{i} -ErrorAction SilentlyContinue"),
            token,
            1,
        ),
    };
    (cmd, text, code)
}

#[test]
#[ignore = "starts PowerShell on ConPTY and runs 200 commands"]
fn mixed_commands() {
    let (s, _, events) = Session::integrated(SIZE, Palette::default());
    let Notice::Started(shell) = take(&events, &s) else {
        panic!("shell start")
    };
    let Notice::Prompt(folder) = take(&events, &s) else {
        panic!("initial prompt")
    };
    assert!(!folder.is_empty());
    println!("Testing {shell}");
    // Keep synthetic commands out of interactive history.
    s.submit("Set-PSReadLineOption -HistorySaveStyle SaveNothing".into());
    assert!(matches!(take(&events, &s), Notice::Running(_)));
    assert!(matches!(take(&events,&s), Notice::Finished(b) if b.exit == Some(0)));
    assert!(matches!(take(&events, &s), Notice::Prompt(_)));
    for i in 0..200 {
        let (cmd, expected, code) = case(i);
        s.submit(cmd.clone());
        let Notice::Running(line) = take(&events, &s) else {
            panic!("start command {i}")
        };
        assert_eq!(line, cmd, "shell echo {i}");
        if i == 100 {
            let stop = Instant::now() + Duration::from_secs(4);
            while !s.try_frame().is_some_and(|f| f.text().contains("row14")) {
                assert!(Instant::now() < stop, "no live output");
                thread::sleep(Duration::from_millis(4));
            }
            s.resize(Size {
                cols: 89,
                rows: 23,
                ..SIZE
            });
        }
        let Notice::Finished(block) = take(&events, &s) else {
            panic!("finish command {i}")
        };
        assert_eq!(block.command, cmd);
        assert_eq!(block.folder, folder);
        assert_eq!(block.output.text(), expected, "output of {i}");
        assert_eq!(block.exit, Some(code), "exit of {i}");
        assert!(matches!(take(&events, &s), Notice::Prompt(_)), "prompt {i}");
    }
    println!("200/200 commands, exact output and exit codes, resized during command 101");
    s.submit("exit".into());
}

#[test]
#[ignore = "needs Vim on PATH and an interactive PowerShell host"]
fn keyboard_handoff() {
    let (s, _, events) = Session::integrated(SIZE, Palette::default());
    assert!(matches!(take(&events, &s), Notice::Started(_)));
    assert!(matches!(take(&events, &s), Notice::Prompt(_)));
    for (cmd, marker, input) in [
        (
            "$v = Read-Host -AsSecureString 'Secret'; $v.Length",
            "Secret:",
            "sample\r",
        ),
        ("vim -Nu NONE -i NONE -n", "Vi IMproved", ":q!\r"),
    ] {
        s.submit(cmd.into());
        assert!(matches!(take(&events,&s), Notice::Running(c) if c == cmd));
        let stop = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(frame) = s.try_frame()
                && frame.text().contains(marker)
            {
                if cmd.starts_with("vim") {
                    assert!(frame.modes.alternate);
                }
                break;
            }
            assert!(Instant::now() < stop, "missing {marker}");
            thread::sleep(Duration::from_millis(20));
        }
        s.write(input.as_bytes().to_vec());
        let Notice::Finished(b) = take(&events, &s) else {
            panic!("no block")
        };
        assert_eq!(b.exit, Some(0));
        if cmd.starts_with('$') {
            assert!(!b.output.text().contains("sample"));
            assert!(b.output.text().contains('6'));
        }
        assert!(matches!(take(&events, &s), Notice::Prompt(_)));
    }
}
