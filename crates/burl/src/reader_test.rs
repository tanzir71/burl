//! Exercise a real AT-SPI client in a disposable Linux desktop. Run alone.
//! Use an English Orca session with BURL_ORCA_LOG pointing to its debug file.
use super::*;
use burl_core::risk::{Level, Risk};
use burl_harness::runner::{Command, Question, Sheet};
use gpui::{AsyncApp, Bounds, WindowBounds};
use std::io::{Read, Seek, SeekFrom};

#[test]
#[ignore = "requires an isolated Linux desktop with an active screen reader and Bash"]
fn screen_reader() {
    assert_eq!(std::env::var("SHELL").as_deref(), Ok("/bin/bash"));
    let mut speech =
        std::fs::File::open(std::env::var_os("BURL_ORCA_LOG").expect("set BURL_ORCA_LOG")).unwrap();
    speech.seek(SeekFrom::End(0)).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let folder = temp.path().to_string_lossy().into_owned();
    let store = Store::start(&temp.path().join("burl.db"));
    let theme = Theme::load();
    let startup = Startup::new(theme, folder, store);
    let (save, _) = std::sync::mpsc::channel();
    let checked = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let finished = checked.clone();
    application().with_assets(Icons).run(move |cx: &mut App| {
        gpui_base::init(cx);
        let fonts = [
            include_bytes!("../../../assets/fonts/Lilex.ttf").as_slice(),
            include_bytes!("../../../assets/fonts/SUSE.ttf"),
        ];
        cx.text_system()
            .add_fonts(fonts.map(Cow::Borrowed).to_vec())
            .unwrap();
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1280.), px(800.)),
                cx,
            ))),
            titlebar: Some(TitlebarOptions {
                title: Some("Burl".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        cx.open_window(options, move |w, cx| {
            let workspace = cx.new(|cx| Workspace::new(w, cx, theme, save, startup));
            let pane = workspace.read(cx).active();
            let window = w.window_handle();
            cx.spawn(async move |cx| {
                exercise(window, pane, cx).await;
                finished.store(true, std::sync::atomic::Ordering::Relaxed);
                cx.update(|cx| cx.quit());
            })
            .detach();
            workspace
        })
        .detach();
        cx.activate(true);
    });
    assert!(checked.load(std::sync::atomic::Ordering::Relaxed));
    // Read only this run, away from the UI thread. Checking the tree alone
    // misses announcements dropped when a previous prompt was dismissed.
    let mut log = String::new();
    speech.read_to_string(&mut log).unwrap();
    let mut spoken = log
        .lines()
        .filter_map(|line| line.split_once("SPEECH OUTPUT: ").map(|(_, text)| text));
    for words in [
        &["Command or request"][..],
        &["printf", "apricot"],
        &["printf", "apricot"],
        &[
            "most memory",
            "Reads only",
            "Enter to run",
            "Escape to cancel",
        ],
        &[
            "Hard to undo",
            "sample folder",
            "sandbox",
            "Control Enter to confirm",
            "Escape to decline",
        ],
    ] {
        assert!(
            spoken.any(|line| words.iter().all(|word| line.contains(word))),
            "missing Orca speech for {words:?}"
        );
    }
}

async fn pause(cx: &mut AsyncApp, ms: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(ms))
        .await;
}

async fn exercise(window: gpui::AnyWindowHandle, pane: Entity<Shell>, cx: &mut AsyncApp) {
    let start = std::time::Instant::now();
    while !window
        .update(cx, |_, w, cx| w.is_a11y_active() && pane.read(cx).hooked)
        .unwrap()
    {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "no screen reader or Bash prompt"
        );
        pause(cx, 100).await;
    }
    let key = |cx: &mut AsyncApp, key: &'static str| {
        window
            .update(cx, |_, w, cx| {
                // Linux filters control characters. dispatch_keystroke simulates
                // an extra IME newline after a propagated Enter.
                w.dispatch_event(
                    gpui::PlatformInput::KeyDown(gpui::KeyDownEvent {
                        keystroke: Keystroke::parse(key).unwrap(),
                        is_held: false,
                        prefer_character_input: false,
                    }),
                    cx,
                );
            })
            .unwrap();
    };
    let fill = |cx: &mut AsyncApp, value: &str| {
        window
            .update(cx, |_, w, cx| {
                pane.update(cx, |s, cx| s.composer.set(value.into(), w, cx))
            })
            .unwrap();
    };
    pause(cx, 1600).await;
    // The output word does not occur in the command, so speech can distinguish them.
    fill(cx, "printf '%s%s\\n' apri cot");
    pause(cx, 1000).await;
    key(cx, "enter");
    pause(cx, 2400).await;
    cx.update(|cx| {
        let shell = pane.read(cx);
        let block = &shell.blocks.entries.last().unwrap().block;
        assert!(!block.command.contains('\n'));
        assert_eq!(block.output.text(), "apricot");
    });
    for pass in 0..2 {
        if pass == 1 {
            key(cx, "ctrl-down");
            pause(cx, 500).await;
            cx.update(|cx| assert_eq!(pane.read(cx).blocks.current, None));
        }
        key(cx, "ctrl-up");
        pause(cx, 3600).await;
        cx.update(|cx| assert_eq!(pane.read(cx).blocks.current, Some(0)));
    }
    // This request produces a real plan. Reject it at the preview.
    fill(cx, "what is using the most memory");
    pause(cx, 700).await;
    key(cx, "enter");
    pause(cx, 5500).await;
    cx.update(|cx| {
        let task = pane.read(cx).task.as_ref().unwrap();
        assert!(task.sheet.question.as_ref().is_some_and(|q| q.preview));
    });
    key(cx, "escape");
    pause(cx, 900).await;
    cx.update(|cx| {
        assert_eq!(
            pane.read(cx).task.as_ref().unwrap().sheet.completed,
            Some(false)
        )
    });
    // No worker is attached to this synthetic question.
    let (send, replies) = async_channel::unbounded();
    cx.update(|cx| {
        pane.update(cx, |s, cx| {
            s.task = Some(run_sheet::RunView::new(
                Sheet {
                    line: "Clear temporary files".into(),
                    question: Some(Question {
                        text: "Remove the sample folder?".into(),
                        target: "sandbox".into(),
                        risk: Risk {
                            level: Level::H,
                            ..Default::default()
                        },
                        preview: false,
                        input: false,
                        choices: vec![],
                    }),
                    ..Default::default()
                },
                send,
            ));
            cx.emit(PaneEvent::State);
            cx.notify();
        })
    });
    pause(cx, 6600).await;
    key(cx, "enter");
    assert!(replies.is_empty());
    key(cx, "escape");
    assert!(matches!(replies.try_recv(), Ok(Command::No)));
    pause(cx, 600).await;
}
