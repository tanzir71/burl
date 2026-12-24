use super::*;
use std::sync::mpsc;
const SIZE: Size = Size {
    cols: 80,
    rows: 6,
    cell_width: 8,
    cell_height: 21,
};
fn grid() -> engine::Grid {
    engine::Grid::new(SIZE, Palette::default(), mpsc::channel().0)
}

#[test]
fn grid_cells_and_styles() {
    let mut g = grid();
    let input = "\x1b[4;9;38;5;196;48;2;1;2;3m界🚀│e\u{301}\x1b[0mZ\x1b[4 q";
    for byte in input.as_bytes() {
        g.advance(&[*byte]);
    }
    let frame = g.frame();
    let row = &frame.rows[0];
    assert_eq!(row[0].width, 2);
    assert_eq!(row[0].style.fg, 0xff0000);
    assert_eq!(row[0].style.bg, 0x010203);
    assert!(row[0].style.strike && row[0].style.underline.is_some());
    assert_eq!(row[1].col, 2);
    assert_eq!(row[2].col, 4);
    assert_eq!(row[3].text, "e\u{301}");
    assert_eq!(row[4].col, 6);
    assert_eq!(
        frame.cursor,
        Some((Position { row: 0, col: 7 }, CursorShape::Underline))
    );
    g.advance(b"\x1b[?25l");
    assert!(g.frame().cursor.is_none());
}

#[test]
fn scroll_select_and_link() {
    let mut g = grid();
    g.advance(b"see https://example.org/test.\r\n\x1b]8;;https://example.org/\x07label\x1b]8;;\x07\r\n2\r\n3\r\n4\r\n5\r\n6");
    g.update(Update::Scroll(1));
    let frame = g.frame();
    assert_eq!(frame.offset, 1);
    assert_eq!(
        frame.link(Position { row: 0, col: 8 }).as_deref(),
        Some("https://example.org/test")
    );
    assert_eq!(
        frame.link(Position { row: 1, col: 2 }).as_deref(),
        Some("https://example.org/")
    );
    g.update(Update::Select(Position::default(), false, 1));
    g.update(Update::Drag(Position { row: 0, col: 2 }, true));
    assert_eq!(g.copy().as_deref(), Some("see"));
    g.update(Update::Bottom);
    assert!(g.copy().is_none());
    assert_eq!(g.frame().offset, 0);
}
#[test]
fn links_follow_soft_wraps_and_only_match_their_cells() {
    let url = "https://example.org/a_(b)/界?q=1";
    let frame = Frame::transcript(
        Size { cols: 16, ..SIZE },
        Palette::default(),
        " (https://\x1b[1mexample.org/a_(b)/界\x1b[0m?q=1).\r\nmore".as_bytes(),
    );
    for (row, col) in [(0, 2), (0, 15), (1, 0), (1, 15), (2, 1)] {
        assert_eq!(frame.link(Position { row, col }).as_deref(), Some(url));
    }
    for (row, col) in [(0, 1), (2, 2), (2, 3), (2, 4), (3, 0)] {
        assert_eq!(frame.link(Position { row, col }), None);
    }
    let frame = Frame::transcript(SIZE, Palette::default(), b"https://host/a_(b) next");
    assert_eq!(
        frame.link(Position::default()).as_deref(),
        Some("https://host/a_(b)")
    );
    assert_eq!(frame.link(Position { row: 0, col: 18 }), None);
}

#[test]
fn clipped_links_are_not_opened_as_shorter_addresses() {
    let mut g = grid();
    g.resize(Size {
        cols: 16,
        rows: 2,
        ..SIZE
    });
    g.advance(b"https://example.org/really-long/path");
    g.update(Update::Scroll(1));
    let frame = g.frame();
    assert_eq!(frame.link(Position::default()), None);
}

#[test]
fn modes_and_replies() {
    let (tx, rx) = mpsc::channel();
    let mut g = engine::Grid::new(SIZE, Palette::default(), tx);
    g.resize(Size {
        rows: 20,
        cols: 42,
        ..SIZE
    });
    g.advance(b"\x1b[?1049h\x1b[?1h\x1b[?1002h\x1b[?1006h\x1b[?2004h\x1b[18t");
    let m = g.frame().modes;
    assert!(m.alternate && m.drag && m.mouse && m.paste && m.app_cursor);
    let key = Key {
        key: "up",
        text: None,
        modifiers: Modifiers::default(),
    };
    assert_eq!(key.encode(m), b"\x1bOA");
    let mouse = Mouse {
        button: 0,
        position: Position { row: 1, col: 4 },
        modifiers: Modifiers::default(),
        motion: true,
        release: false,
    };
    assert_eq!(mouse.encode(m), b"\x1b[<32;5;2M");
    assert_eq!(m.paste_bytes("x\r\ny"), b"\x1b[200~x\ny\x1b[201~");
    assert_eq!(rx.try_recv().unwrap(), b"\x1b[8;20;42t");
}
#[test]
fn mouse_drags_and_releases_require_a_reported_press() {
    let mut reporter = MouseReporter::default();
    let modes = Modes {
        mouse: true,
        drag: true,
        sgr: true,
        ..Default::default()
    };
    let mut send = |button, shift, motion, release| {
        reporter.report(
            Mouse {
                button,
                position: Position::default(),
                modifiers: Modifiers {
                    shift,
                    ..Default::default()
                },
                motion,
                release,
            },
            modes,
        )
    };
    // The title bar, links and Shift-selection own their own clicks.
    assert!(send(0, false, true, false).is_empty());
    assert!(send(0, false, false, true).is_empty());
    assert!(send(0, true, false, false).is_empty());
    assert!(send(0, false, false, true).is_empty());

    assert_eq!(send(0, false, false, false), b"\x1b[<0;1;1M");
    assert_eq!(send(0, false, true, false), b"\x1b[<32;1;1M");
    assert!(send(0, false, true, false).is_empty());
    assert!(send(2, false, false, true).is_empty());
    // Shift pressed mid-drag must not leave the program waiting for release.
    assert_eq!(send(0, true, false, true), b"\x1b[<4;1;1m");
    assert!(send(0, false, false, true).is_empty());
    assert_eq!(send(64, false, false, false), b"\x1b[<64;1;1M");
}

#[test]
fn paste_and_control_keys() {
    let m = Modes::default();
    assert_eq!(m.paste_bytes("one\r\ntwo\u{3}\u{1b}"), b"one\rtwo");
    let key = |name| {
        Key {
            key: name,
            text: None,
            modifiers: Modifiers {
                ctrl: true,
                ..Default::default()
            },
        }
        .encode(m)
    };
    assert_eq!(key("c"), [3]);
    assert_eq!(key("left"), b"\x1b[1;5D");
    let tmp = Frame::transcript(
        SIZE,
        Palette::default(),
        b"\x1b]8;;file:///etc/test\x07test\x1b]8;;\x07",
    );
    assert!(tmp.link(Position::default()).is_none());
}

#[test]
#[ignore = "starts the user's interactive shell"]
fn shell_smoke() {
    use std::time::{Duration, Instant};
    let (s, _, events) = Session::launch(SIZE, Palette::default());
    let until = Instant::now() + Duration::from_secs(20);
    let mut last = String::new();
    while Instant::now() < until {
        while let Ok(event) = events.try_recv() {
            match event {
                Notice::Failed(message) => panic!("{message}"),
                Notice::Started(shell) => {
                    println!("Started {shell}");
                    s.resize(Size {
                        cols: 100,
                        rows: 20,
                        ..SIZE
                    });
                    s.write(if cfg!(windows) {
                        b"Write-Output (132 * 417)\r".to_vec()
                    } else {
                        b"echo $((132 * 417))\r".to_vec()
                    });
                }
                _ => {}
            }
        }
        if let Some(frame) = s.try_frame() {
            last = frame
                .rows
                .iter()
                .map(|row| {
                    row.iter()
                        .map(|span| span.text.as_str())
                        .collect::<String>()
                })
                .collect::<Vec<_>>()
                .join("\n");
            if last.lines().any(|s| s.trim() == "55044") {
                s.write(b"exit\r".to_vec());
                while Instant::now() < until {
                    match events.try_recv() {
                        Ok(Notice::Closed) => return,
                        Ok(Notice::Failed(message)) => panic!("{message}"),
                        _ => std::thread::sleep(Duration::from_millis(20)),
                    }
                }
                panic!("The shell did not report a normal exit");
            }
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    panic!(
        "Did not see the expected output ({} bytes on screen)",
        last.len()
    );
}

#[test]
fn changing_theme_preserves_literal_rgb_and_indexed_colour() {
    let dark = Palette::default();
    let light = Palette {
        foreground: 1,
        background: 2,
        ansi: [3; 16],
        cursor: 4,
    };
    let frame = Frame::transcript(SIZE, dark, b"a\x1b[31mb\x1b[38;2;0;0;0mc\x1b[38;5;17md");
    let row = &frame.rows[0];
    let channel = |n: usize| light.restyle(row[n].style, &dark);
    assert_eq!(channel(0).fg, 1);
    assert_eq!(channel(1).fg, 3);
    assert_eq!(channel(1).bg, 2);
    assert_eq!(channel(2).fg, 0);
    assert_eq!(channel(3).fg, 95);
}
