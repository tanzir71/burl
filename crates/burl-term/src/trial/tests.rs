use super::Ghost;
use crate::{Engine, Frame, Palette, Position, Size, Update, engine::Grid};
use std::{hint::black_box, sync::mpsc, time::Instant};

const SIZE: Size = Size {
    cols: 80,
    rows: 6,
    cell_width: 8,
    cell_height: 21,
};

fn engines(size: Size) -> [Box<dyn Engine>; 2] {
    let palette = Palette {
        foreground: 1,
        background: 2,
        ..Default::default()
    };
    [
        Box::new(Grid::new(size, palette, mpsc::channel().0)),
        Box::new(Ghost::new(size, palette, mpsc::channel().0)),
    ]
}

fn compare(grids: &[Box<dyn Engine>; 2]) -> Frame {
    let [a, b] = grids.each_ref().map(|g| g.frame());
    assert_eq!(b.text(), a.text());
    assert_eq!(b.modes, a.modes);
    assert_eq!(b.cursor.map(|c| c.0), a.cursor.map(|c| c.0));
    assert_eq!((b.offset, b.history), (a.offset, a.history));
    assert_eq!(b.wraps, a.wraps);
    for (row, other) in a.rows.iter().zip(&b.rows) {
        assert_eq!(row.len(), other.len());
        for (s, t) in row.iter().zip(other) {
            assert_eq!(
                (&s.text, s.width, s.col, &s.link),
                (&t.text, t.width, t.col, &t.link)
            );
            assert_eq!(s.style, t.style);
        }
    }
    b
}

#[test]
fn split_utf8_attributes_and_links() {
    let mut grids = engines(SIZE);
    for g in &mut grids {
        for byte in "\x1b[1;4;9;38;5;196;48;2;1;2;3m界🚀│e\u{301}\x1b[0mZ\r\n\x1b]8;;https://example.org/\x07label\x1b]8;;\x07".bytes() {
            g.advance(&[byte]);
        }
    }
    let f = compare(&grids);
    assert_eq!(f.line(0), "界🚀│e\u{301}Z");
    assert_eq!(
        f.link(Position { row: 1, col: 2 }).as_deref(),
        Some("https://example.org/")
    );
}

#[test]
fn modes_and_alternate_restore() {
    let mut grids = engines(SIZE);
    for g in &mut grids {
        g.advance(b"main\x1b[?1h\x1b[?2004h\x1b[?1004h\x1b[?1002h\x1b[?1006h\x1b[?1049h\x1b[Hfull\x1b[?25l");
    }
    let f = compare(&grids);
    assert!(f.cursor.is_none() && f.modes.alternate && f.modes.drag && f.modes.paste);
    for g in &mut grids {
        g.advance(b"\x1b[?25h\x1b[?1049l\x1b[?1l\x1b[?2004l\x1b[?1004l\x1b[?1002l\x1b[?1006l");
    }
    assert_eq!(compare(&grids).line(0), "main");
}

#[test]
fn scroll_copy_and_freeze() {
    let mut grids = engines(SIZE);
    for g in &mut grids {
        g.advance(b"see this\r\n1\r\n2\r\n3\r\n4\r\n5\r\n6");
        g.update(Update::Scroll(1));
    }
    assert_eq!(compare(&grids).line(0), "see this");
    for g in &mut grids {
        g.update(Update::Select(Position::default(), false, 1));
        g.update(Update::Drag(Position { row: 0, col: 2 }, true));
        assert_eq!(g.copy().as_deref(), Some("see"));
        g.update(Update::Bottom);
        assert!(g.copy().is_none());
        assert_eq!(g.freeze().text(), "see this\n1\n2\n3\n4\n5\n6");
    }
}

#[test]
fn reflow_and_progress_overwrite() {
    let mut grids = engines(Size { cols: 18, ..SIZE });
    for g in &mut grids {
        g.advance(b"1234567890abcdefghij\r\nwaiting\r\x1b[Kdone");
    }
    assert_eq!(compare(&grids).line(2), "done");
    // The same transcript lands on different physical rows when narrowed.
    // Assert each viewport and the common frozen output separately.
    let complete = "1234567890abcdefghij\ndone";
    for (cols, history, visible) in [
        (12, 0, complete),
        (24, 0, complete),
        (8, 2, "ghij\ndone"),
        (18, 1, "ij\ndone"),
    ] {
        for g in &mut grids {
            g.resize(Size { cols, ..SIZE });
        }
        let [a, b] = grids.each_ref().map(|g| g.frame());
        assert_eq!((a.history, a.text().trim_end()), (history, visible));
        assert_eq!((b.history, b.text().trim_end()), (0, complete));
    }
    for g in &mut grids {
        assert_eq!(g.freeze().text(), complete);
    }
}

#[test]
fn conpty_cursor_query() {
    let (tx, rx) = mpsc::channel();
    let mut current = Grid::new(SIZE, Palette::default(), tx.clone());
    let mut candidate = Ghost::new(SIZE, Palette::default(), tx);
    for g in [&mut current as &mut dyn Engine, &mut candidate] {
        g.advance(b"abc\x1b[6n");
        assert_eq!(rx.try_recv().unwrap(), b"\x1b[1;4R");
        g.advance(b"\x1b]52;c;?\x07");
        assert!(rx.try_recv().is_err(), "clipboard query received a reply");
    }
}

#[test]
fn sealed_marks_split_at_every_byte() {
    use crate::{Notice, blocks::Recorder};
    for mut g in engines(SIZE) {
        let (tx, rx) = async_channel::unbounded();
        let mut recorder = Recorder::new("trial".to_string(), Default::default(), tx);
        for byte in b"\x1b]633;E;check;burl=trial\x07echo\x1b]133;C;burl=trial\x07start\x1b]133;D;0;burl=wrong\x07end\x1b]133;D;7;burl=trial\x1b\\" {
            recorder.feed(&mut *g, &[*byte]);
        }
        assert!(matches!(rx.try_recv(), Ok(Notice::Running(s)) if s=="check"));
        let Ok(Notice::Finished(block)) = rx.try_recv() else {
            panic!("missing block")
        };
        assert_eq!(block.exit, Some(7));
        assert_eq!(block.output.text(), "startend");
        assert!(rx.is_empty());
    }
}

// Release-only observations, with no machine-dependent thresholds. Keep
// allocation of the test stream and generation of snapshots out of feed time.
#[test]
fn measure() {
    let size = Size {
        cols: 120,
        rows: 36,
        ..SIZE
    };
    let line = b"\x1b[32mPASS\x1b[0m build and test project packages (48 tests passed)\r\n";
    let data = line.repeat(16 * 1024 * 1024 / line.len());
    for round in 0..5 {
        let mut pair = engines(size);
        if round % 2 == 1 {
            pair.swap(0, 1);
        }
        for (i, mut g) in pair.into_iter().enumerate() {
            let engine = ["alacritty", "ghostty"][(round + i) % 2];
            let t = Instant::now();
            for chunk in data.chunks(16384) {
                g.advance(chunk);
            }
            let feed = t.elapsed().as_secs_f64();
            let f = g.frame();
            assert_eq!(
                f.line(34),
                "PASS build and test project packages (48 tests passed)"
            );
            let t = Instant::now();
            for _ in 0..100 {
                black_box(g.frame());
            }
            let frame = t.elapsed().as_secs_f64() * 1e4;
            let t = Instant::now();
            let block = g.freeze();
            let freeze = t.elapsed().as_secs_f64() * 1e3;
            assert_eq!(block.rows.len(), f.history + 35);
            println!(
                "round={} engine={engine} MiB/s={:.2} frame_us={frame:.2} freeze_ms={freeze:.2} history={}",
                round + 1,
                data.len() as f64 / 1048576. / feed,
                f.history
            );
        }
    }
}
