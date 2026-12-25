//! Start the actual GPUI workspace on a throwaway store. No keystrokes
//! or shell commands are injected. A fixed transcript makes the check repeatable.
use super::*;
use burl_harness::runner::{Choice, Question, Row, Sheet, State};
use gpui::{Bounds, WindowBounds};

fn example_patch() -> Sheet {
    use burl_core::risk::{Level, Risk};
    Sheet{
        line:"fix the failing test".into(),source:"Fix the failing test".into(),patch:true,another_patch:true,
        goal:"all 214 tests pass. The count may not drop and test files stay as they are.".into(),
        rows:[
            ("Save a restore point","refs/burl/0412",State::Passed),
            ("Run the tests","cargo test · 213 passed, 1 failed",State::Passed),
            ("Find the first failure","session_restore::keeps_tab_order · src/session.rs:88",State::Passed),
            ("Patch it on this machine","qwen3.5:4b",State::Failed),
            ("Patch through OpenRouter","z-ai/glm-5.2 · 2100 tokens sent · 2 masked · USD 0.002",State::Passed)
        ].into_iter().enumerate().map(|(i,(title,detail,state))|Row{
            title:title.into(),detail:detail.into(),state,risk:Risk{network:i==4,..Default::default()},asks:false,hidden:false
        }).collect(),
        question:Some(Question{input:false,preview:false,choices:vec![],text:"Only src/session.rs changes. Run the selected test and the full suite?".into(),risk:Risk{level:Level::C,..Default::default()},target:"--- a/src/session.rs\n+++ b/src/session.rs\n@@ -86,3 +86,4 @@\n let order = saved.tabs.iter().map(|t| t.id);\n-for tab in open.values() {\n+for id in order {\n+    let Some(tab) = open.get(&id) else { continue };\n     strip.push(tab.clone());".into()}),
        ..Default::default()
    }
}
// Exercise the layout without measuring, clearing, or publishing any user data.
fn example_sheet(done: bool) -> Sheet {
    if done {
        return Sheet {
            line: "get this project running".into(),
            completed: Some(true),
            message: "localhost:5173 answers".into(),
            rows: [
                "Read what the repo needs",
                "Install packages",
                "Copy .env.example to .env",
                "Start the dev server",
            ]
            .into_iter()
            .map(|title| Row {
                title: title.into(),
                detail: String::new(),
                state: State::Passed,
                risk: Default::default(),
                asks: false,
                hidden: false,
            })
            .collect(),
            elapsed: Duration::from_secs(48),
            undo: true,
            ..Sheet::default()
        };
    }
    let rows = [
        (
            "Packages in 9 old projects",
            r"C:\code\example\node_modules",
            118,
            "Reinstall to bring back",
        ),
        (
            "Docker build cache",
            "docker builder prune -f",
            37,
            "Rebuilt on next build",
        ),
        (
            "npm cache",
            r"C:\Users\test\AppData\Local\npm-cache",
            31,
            "Downloads again",
        ),
        (
            "Large downloads, 1 file",
            r"C:\Users\test\Downloads\archive.zip",
            92,
            "Goes to the Recycle Bin",
        ),
        ("Recycle Bin", "312 items", 24, "Cannot be brought back"),
        ("Docker volumes, 1", "brew_pg", 50, "Cannot be brought back"),
    ];
    let choices = rows
        .into_iter()
        .enumerate()
        .map(|(i, (label, detail, size, after))| Choice {
            label: label.into(),
            detail: detail.into(),
            group: if i < 3 {
                "Rebuilds itself"
            } else {
                "Your files"
            }
            .into(),
            checked: i < 3,
            bytes: size * 100_000_000u64,
            after: after.into(),
            extra_confirmation: i >= 4,
        })
        .collect();
    Sheet {
        line: "I'm out of space, clean something up".into(),
        title: "Clean up disk space".into(),
        goal: "Free space went up".into(),
        free: Some(6_100_000_000),
        question: Some(Question {
            input: false,
            preview: false,
            text: "Choose what to clear".into(),
            risk: Default::default(),
            choices,
            target: String::new(),
        }),
        ..Sheet::default()
    }
}

#[test]
#[ignore = "opens GPUI windows in succession"]
fn rendered_restart() {
    let Ok(dir) = std::env::var("BURL_RESTART_DIR") else {
        let dir = tempfile::tempdir().unwrap();
        for phase in [
            "first",
            "restored",
            "cleanup",
            "done",
            "sheet",
            "welcome",
            "light",
            "slash",
            "skills",
            "narrow",
            "unmatched",
            "models",
            "context",
            "exact",
            "written",
            "patch",
            "taste",
            "learned",
            "sync",
            "memory",
            "zoom",
            "groups",
            "group-picker",
            "snippet",
        ] {
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "workspace::restart::rendered_restart",
                    "--ignored",
                    "--nocapture",
                ])
                .env("BURL_RESTART_DIR", dir.path())
                .env("BURL_RESTART_STAGE", phase)
                .status()
                .unwrap();
            assert!(status.success());
            assert!(dir.path().join(phase).is_file());
        }
        return;
    };
    let stage = std::env::var("BURL_RESTART_STAGE").unwrap();
    let t = Theme::load();
    let (store, mut book, errors) =
        Store::start(&std::path::Path::new(&dir).join("burl.db")).unwrap();
    if stage == "first" {
        assert!(book.list.is_empty());
        for i in 1..=8 {
            let id = book.new_thread(dir.clone());
            book.thread_mut(id).rename(&format!("Session {i}"));
        }
        book.split(Axis::Right);
        book.split(Axis::Down);
        // A restored split must use the focused pane's folder even if it
        // comes last in the list. Every PTY should report its own directory.
        book.thread_mut(8).focus = 10;
        for pane in &mut book.thread_mut(8).panes {
            let folder = std::path::Path::new(&dir).join(format!("pane {}", pane.id));
            std::fs::create_dir(&folder).unwrap();
            pane.folder = folder.to_string_lossy().into_owned();
        }
        for id in 8..=10 {
            let block = burl_term::Block {
                command: "git status -sb".into(),
                folder: std::path::Path::new(&dir)
                    .join(format!("pane {id}"))
                    .to_string_lossy()
                    .into_owned(),
                exit: Some(0),
                elapsed: Duration::from_millis(73),
                output: Frame::transcript(
                    burl_term::Size {
                        cols: 50,
                        rows: 2,
                        cell_width: 8,
                        cell_height: 21,
                    },
                    t.colors,
                    format!("## main\r\n M src/pane-{id}.rs").as_bytes(),
                ),
            };
            store.save(&book, Some((id, block.into())));
        }
    }
    assert_eq!(book.visible().len(), 8);
    let preview = matches!(
        stage.as_str(),
        "sheet"
            | "cleanup"
            | "done"
            | "light"
            | "welcome"
            | "skills"
            | "slash"
            | "narrow"
            | "unmatched"
            | "models"
            | "context"
            | "exact"
            | "written"
            | "patch"
            | "taste"
            | "sync"
            | "learned"
            | "memory"
            | "zoom"
            | "groups"
            | "group-picker"
            | "snippet"
    );
    if stage == "zoom" {
        book.zoom_steps = 10;
    }
    if !preview {
        assert_eq!(book.current().panes.len(), 3);
        assert_eq!(book.current().title, "Session 8");
    }
    assert!(book.list.iter().all(|t| !t.busy()));
    if preview {
        book.open(7);
    }
    if matches!(stage.as_str(), "sheet" | "light" | "zoom") {
        std::fs::write(
            std::path::Path::new(&dir).join("package.json"),
            r#"{"name":"preview","scripts":{"dev":"vite"}}"#,
        )
        .unwrap();
        std::fs::write(
            std::path::Path::new(&dir).join(".env.example"),
            "PREVIEW_NAME=\n",
        )
        .unwrap();
    }
    let final_store = store.clone();
    let mut startup = Startup::new(t, dir.clone(), Ok((store, book, errors)));
    // A slow PATH or PowerShell inventory must not turn builtins into
    // model requests. Make the first frame deterministic in both cases.
    if stage == "first" {
        startup.programs = async_channel::bounded(1).1;
    } else if stage == "restored" {
        let (tx, rx) = async_channel::bounded(1);
        let mut paths = burl_core::Programs::new();
        paths.add("git");
        tx.try_send(Arc::new(paths)).unwrap();
        startup.programs = rx;
    }
    application().with_assets(Icons).run(move |cx: &mut App| {
        gpui_base::init(cx);
        cx.text_system()
            .add_fonts(vec![
                Cow::Borrowed(include_bytes!("../../../assets/fonts/Lilex.ttf").as_slice()),
                Cow::Borrowed(include_bytes!("../../../assets/fonts/SUSE.ttf").as_slice()),
            ])
            .unwrap();
        let options = WindowOptions {
            // Keep repeatable rendering independent of desktop input.
            focus: false,
            show: false,
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                if stage == "narrow" {
                    size(px(480.), px(320.))
                } else {
                    size(px(1280.), px(800.))
                },
                cx,
            ))),
            titlebar: Some(TitlebarOptions {
                title: Some("Burl restart check".into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            ..Default::default()
        };
        let (save, _) = std::sync::mpsc::channel();
        cx.open_window(options, move |w, cx| {
            let workspace = cx.new(|cx| Workspace::new(w, cx, t, save, startup));
            if matches!(stage.as_str(), "first" | "restored") {
                use burl_core::InputMode;
                for shell in workspace.read(cx).panes.values() {
                    let input = &shell.read(cx).composer;
                    assert_eq!(
                        input.mode("Write-Output ('apri' + 'cot')"),
                        InputMode::Command
                    );
                    assert_eq!(input.mode("what changed here"), InputMode::Request);
                    if stage == "restored" {
                        assert_eq!(input.mode("git status"), InputMode::Command);
                    }
                }
            }
            if stage == "first" {
                use burl_core::InputMode;
                let pane = workspace.read(cx).active();
                let line = "find the file called LICENSE";
                pane.update(cx, |s, cx| {
                    s.composer.set(line.into(), w, cx);
                    assert_eq!(s.composer.mode(line), InputMode::Request);
                });
                let mut paths = burl_core::Programs::new();
                paths.add("find");
                workspace.update(cx, |this, cx| this.update_programs(Arc::new(paths), cx));
                pane.update(cx, |s, cx| {
                    // A late PATH result cannot send an existing request to the shell.
                    assert_eq!(s.composer.mode(line), InputMode::Request);
                    let next = "find the file called README";
                    s.composer.set(next.into(), w, cx);
                    assert_eq!(s.composer.mode(next), InputMode::Hint);
                    assert!(s.starting);
                    s.submit(next.into(), cx);
                    assert_eq!(s.queued.as_deref(), Some(next));
                    s.input_event(&InputEvent::Change, w, cx);
                    assert!(s.queued.is_none());
                    s.submit(next.into(), cx);
                    let key = Keystroke::parse("ctrl-i").unwrap();
                    assert!(s.shortcut(&key, w, cx));
                    assert!(s.queued.is_none());
                    assert_eq!(s.composer.mode(next), InputMode::Request);
                    s.composer.set(String::new(), w, cx);
                });
            }
            if stage == "welcome" || stage == "light" {
                workspace.update(cx, |this, cx| {
                    this.preferences = settings::Preferences::default();
                    this.draft = Some(this.preferences);
                    if stage == "light" {
                        this.change(preferences::Change::Theme, w, cx);
                        this.change(preferences::Change::Theme, w, cx);
                        this.change(preferences::Change::Save, w, cx);
                        assert!(this.theme.light && this.preferences.welcomed);
                    }
                });
            }
            if stage == "snippet" {
                workspace.update(cx, |this, cx| {
                    this.active().update(cx, |shell, _| {
                        shell.blocks.push(Arc::new(burl_term::Block {
                            command: "cargo test".into(),
                            folder: "project".into(),
                            exit: Some(1),
                            elapsed: Duration::from_millis(812),
                            output: Frame::transcript(
                                burl_term::Size { rows: 4, cols: 70, cell_width: 8, cell_height: 20 },
                                t.colors,
                                b"running 8 tests\r\ntest config::read ... FAILED\r\nexpected user@example.com\r\n7 passed, 1 failed",
                            ),
                        }));
                        shell.hooked = true;
                    });
                    assert!(this.shortcut(&Keystroke::parse("alt-k").unwrap(), w, cx));
                });
            } else if matches!(stage.as_str(), "groups" | "group-picker") {
                workspace.update(cx, |this, cx| {
                    for (id, name, group) in [
                        (8, "Fix the failing test", "Release"),
                        (7, "Check the site build", ""),
                        (6, "Review changes", "Website"),
                        (5, "Check mobile styles", "Website"),
                        (4, "Update the docs", "Website"),
                        (3, "Prepare notes", "Release"),
                        (2, "Start the server", "Local"),
                        (1, "Inspect logs", "Local"),
                    ] {
                        this.book.thread_mut(id).rename(name);
                        this.book.set_group(id, group);
                    }
                    this.book.toggle_group(2);
                    let key = Keystroke::parse("ctrl-shift-g").unwrap();
                    assert!(this.shortcut(&key, w, cx));
                    assert_eq!(this.dialog, Some(Dialog::GroupThread(7)));
                    this.input
                        .update(cx, |field, cx| field.set_value("Website", w, cx));
                    this.action(Action::Accept, w, cx);
                    assert_eq!(this.book.current().tab_group, "Website");
                    if stage == "group-picker" {
                        this.shortcut(&key, w, cx);
                    }
                    cx.notify();
                });
            } else if matches!(stage.as_str(), "taste" | "sync" | "memory" | "learned") {
                workspace.update(cx, |this, cx| {
                    use burl_harness::learning::{
                        Event,
                        sync::{Change, Review},
                    };
                    let mut habits = vec![];
                    for (i, swap) in [
                        "npm install>pnpm install",
                        "npm test>pnpm test",
                        "git status>git status -sb",
                        "git log>git log --oneline",
                        "git pull>git pull --rebase",
                        "ls>ls -la",
                        "cargo test>cargo test -q",
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let mut h =
                            burl_core::taste::Habit::new(format!("habit-{i}"), now(), swap, false);
                        for _ in 0..4 {
                            h.vote("desktop", (now() / 86400) as u32, true)
                        }
                        if i == 4 {
                            for _ in 0..3 {
                                h.vote("other", (now() / 86400) as u32, false)
                            }
                        }
                        habits.push(h);
                    }
                    if stage == "learned" {
                        let mut sheet = example_sheet(true);
                        sheet.learned = Some(habits[0].clone());
                        this.active().update(cx, |s, cx| {
                            let (tx, _) = async_channel::unbounded();
                            s.task = Some(run_sheet::RunView::new(sheet, tx));
                            cx.notify()
                        });
                        return;
                    }
                    this.personal.data.project.habits = habits;
                    this.personal.data.memory =
                        "Dev server is pnpm dev on port 3000\nTests run with cargo test".into();
                    this.personal.data.device = "desktop".into();
                    this.personal.data.evidence = (0..4)
                        .map(|i| Event {
                            when: now() - i * 86400,
                            offered: "npm install".into(),
                            ran: "pnpm install".into(),
                            success: true,
                            exit: 0,
                            swap: "npm install>pnpm install".into(),
                        })
                        .collect();
                    this.personal.repo = "you/burl-sync".into();
                    this.personal.known = true;
                    this.personal.review = Some(Review {
                        repo: this.personal.repo.clone(),
                        computers: vec!["desktop".into(), "laptop".into()],
                        last: now() - 240,
                        changes: vec![Change {
                            path: "skills/morning/SKILL.md".into(),
                            local: Some("Run the tests with cargo test.".into()),
                            remote: Some("Check the branch first.".into()),
                            merged: None,
                            conflict: true,
                            choice: None,
                        }],
                        ..Default::default()
                    });
                    this.models.page = Some(match stage.as_str() {
                        "taste" => models::Page::Taste,
                        "sync" => models::Page::Sync,
                        _ => models::Page::Memory,
                    });
                    cx.notify()
                });
            } else if matches!(stage.as_str(), "models" | "context" | "exact") {
                workspace.update(cx, |this, cx| {
                    if stage == "models" {
                        this.open_models("/local", w, cx);
                        assert!(this.active().read(cx).router.account().local);
                        this.remote_action("B", cx);
                        this.remote_action("T", cx);
                        assert!(this.active().read(cx).router.account().free);
                        this.remote_action("T", cx);
                        this.open_models("/usage", w, cx);
                    }
                    this.open_models(
                        if stage == "models" {
                            "/model"
                        } else {
                            "/context find the largest files in the project"
                        },
                        w,
                        cx,
                    );
                    if stage == "exact" {
                        this.models.page = Some(models::Page::Exact);
                    }
                });
            } else if preview && stage != "welcome" {
                let active = workspace.read(cx).active();
                active.update(cx, |shell, cx| {
                    if matches!(stage.as_str(), "slash" | "skills" | "narrow") {
                        shell.composer.set(
                            if stage == "slash" { "/" } else { "/skill " }.into(),
                            w,
                            cx,
                        );
                    } else if stage == "written" {
                        shell.editing_plan =
                            Some("show the latest three commits on one line each".into());
                        let mut programs = burl_core::Programs::new();
                        programs.add("git");
                        shell.composer.programs = Arc::new(programs);
                        shell.request("git log --oneline -3".into(), None, w, cx);
                    } else if stage == "unmatched" {
                        shell.request("explain the failing test".into(), None, w, cx);
                    } else if matches!(stage.as_str(), "sheet" | "light" | "zoom") {
                        shell.request("get this project running".into(), None, w, cx);
                    } else {
                        let (send, _) = async_channel::unbounded();
                        if stage == "cleanup" {
                            shell.composer.message = Some("Waiting for you above".into());
                        }
                        shell.task = Some(run_sheet::RunView::new(
                            if stage == "patch" {
                                example_patch()
                            } else {
                                example_sheet(stage == "done")
                            },
                            send,
                        ));
                        cx.emit(PaneEvent::State);
                        cx.notify();
                    }
                });
            }
            let check = workspace.clone();
            cx.spawn(async move |cx| {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                cx.update(|cx| {
                    let view = check.read(cx);
                    if stage == "zoom" {
                        assert_eq!(view.theme.font, 2. * t.font);
                        assert_eq!(view.theme.small, 2. * t.small);
                        assert_eq!(view.active().read(cx).layout.line, px(2. * t.line));
                    }
                    if matches!(stage.as_str(), "slash" | "skills" | "narrow") {
                        let shell = view.active().read(cx);
                        assert!(shell.composer.input.read(cx).value().starts_with('/'));
                    } else if stage == "written" {
                        let task = view.active().read(cx).task.as_ref().unwrap();
                        assert!(
                            task.sheet.written
                                && task.sheet.question.as_ref().is_some_and(|q| q.preview),
                            "{:?}",
                            task.sheet
                        );
                    } else if matches!(stage.as_str(), "taste" | "sync" | "memory") {
                        assert!(view.models.page.is_some());
                    } else if stage == "learned" {
                        assert!(
                            view.active()
                                .read(cx)
                                .task
                                .as_ref()
                                .unwrap()
                                .sheet
                                .learned
                                .is_some()
                        );
                    } else if stage == "models" {
                        assert!(matches!(view.models.page, Some(models::Page::Models)));
                    } else if matches!(stage.as_str(), "context" | "exact") {
                        assert!(view.models.prompt.is_some());
                    } else if stage == "unmatched" {
                        let task = view.active().read(cx).task.as_ref().unwrap();
                        assert!(task.sheet.needs_model && !task.active());
                    } else if stage == "snippet" {
                        assert!(matches!(view.dialog, Some(Dialog::Snippet(_))));
                        let s = view.snippet.as_ref().unwrap().as_ref().unwrap();
                        assert!(s.text().contains("expected [an email]"));
                        assert!(!s.text().contains("cargo test"));
                    } else if matches!(stage.as_str(), "groups" | "group-picker") {
                        assert_eq!(view.book.groups().len(), 3);
                        assert!(view.book.folded_groups.contains("Local"));
                        assert_eq!(view.dialog.is_some(), stage == "group-picker");
                    } else if stage == "welcome" {
                        assert!(view.draft.is_some());
                    } else if preview {
                        let task = view.active().read(cx).task.as_ref().unwrap();
                        match stage.as_str() {
                            "patch" => assert!(task.sheet.patch && !task.row_reply()),
                            "done" => assert!(task.sheet.undo && !task.active()),
                            "cleanup" => {
                                assert_eq!(task.sheet.question.as_ref().unwrap().choices.len(), 6)
                            }
                            _ => {
                                assert!(task.sheet.question.as_ref().unwrap().preview);
                                assert!(task.sheet.rows.len() >= 5);
                            }
                        }
                    }
                    assert_eq!(
                        view.panes.len(),
                        if preview { 1 } else { 3 },
                        "{stage} · open panes {:?} active {}",
                        view.panes.keys(),
                        view.book.active
                    );
                    for (id, entity) in &view.panes {
                        let shell = entity.read(cx);
                        assert!(shell.hooked && !shell.loading);
                        assert!(shell.area.get().w > 150.);
                        if preview {
                            continue;
                        }
                        assert_eq!(shell.active.get(), *id == 10);
                        assert_eq!(
                            std::path::Path::new(&shell.composer.folder),
                            std::path::Path::new(&dir).join(format!("pane {id}"))
                        );
                        assert!(
                            shell.blocks.entries[0]
                                .block
                                .output
                                .text()
                                .contains(&format!("pane-{id}.rs"))
                        );
                    }
                    assert_eq!(
                        view.panes
                            .values()
                            .filter(|s| s.read(cx).active.get())
                            .count(),
                        usize::from(!matches!(stage.as_str(), "group-picker" | "snippet"))
                    );
                    let window = cx.windows()[0];
                    window
                        .update(cx, |_, w, cx| {
                            // A hidden window can retain a scene from before a worker replied.
                            w.refresh();
                            w.draw(cx).clear(cx);
                            let image = w.render_to_image().unwrap();
                            if stage == "snippet" {
                                check.update(cx, |this, cx| {
                                    assert!(this.shortcut(&Keystroke::parse("escape").unwrap(), w, cx));
                                    assert!(this.dialog.is_none() && this.snippet.is_none());
                                    assert!(this.active().read(cx).active.get());
                                });
                            }
                            std::thread::spawn(move || {
                                image
                                    .save(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(
                                        match stage.as_str() {
                                            "zoom" => "../../target/burl-zoom.png",
                                            "groups" => "../../target/burl-groups.png",
                                            "group-picker" => "../../target/burl-group-picker.png",
                                            "snippet" => "../../target/burl-snippet.png",
                                            "taste" => "../../target/burl-taste.png",
                                            "memory" => "../../target/burl-memory.png",
                                            "sync" => "../../target/burl-sync.png",
                                            "learned" => "../../target/burl-learned.png",
                                            "models" => "../../target/burl-models.png",
                                            "context" => "../../target/burl-context.png",
                                            "exact" => "../../target/burl-exact.png",
                                            "patch" => "../../target/burl-patch.png",
                                            "written" => "../../target/burl-written.png",
                                            "cleanup" => "../../target/burl-cleanup.png",
                                            "done" => "../../target/burl-done.png",
                                            "sheet" => "../../target/burl-run-sheet.png",
                                            "welcome" => "../../target/burl-welcome.png",
                                            "slash" => "../../target/burl-slash.png",
                                            "skills" => "../../target/burl-skills.png",
                                            "narrow" => "../../target/burl-narrow.png",
                                            "unmatched" => "../../target/burl-unmatched.png",
                                            "light" => "../../target/burl-light.png",
                                            _ => "../../target/burl-threads.png",
                                        },
                                    ))
                                    .unwrap();
                                std::fs::write(std::path::Path::new(&dir).join(stage), b"ok")
                                    .unwrap();
                            })
                            .join()
                            .unwrap();
                            cx.quit();
                        })
                        .unwrap();
                });
            })
            .detach();
            workspace
        })
        .detach();
    });
    final_store.flush().recv_blocking().unwrap().unwrap();
}

// The GPUI test platform can attach a simulated assistive-technology client.
// Exercise actual canvas output, including a fold, without spawning a shell.
#[gpui::test]
fn accessible_output(cx: &mut gpui::TestAppContext) {
    struct Transcript {
        blocks: timeline::Timeline,
        input: composer::Composer,
    }
    impl Render for Transcript {
        fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let t = Theme::load().zoomed(10);
            div()
                .size_full()
                .flex()
                .flex_col()
                .child(div().h(px(300.)).child(self.blocks.view(
                    t,
                    Layout::new(w, t),
                    300.,
                    960.,
                    Rc::new(|_, _, _, _| {}),
                    &mut crate::Reader::new(w, true),
                )))
                .child(self.input.view(t, "pwsh", None, 960., cx))
        }
    }
    cx.update(gpui_base::init);
    let (view, cx) = cx.add_window_view(|w, cx| {
        let t = Theme::load().zoomed(10);
        let input = composer::Composer::new(t, w, cx);
        let mut blocks = timeline::Timeline::default();
        blocks.push(
            burl_term::Block {
                command: "git status -sb".into(),
                folder: "project".into(),
                exit: Some(0),
                elapsed: Duration::from_millis(14),
                output: Frame::transcript(
                    burl_term::Size {
                        rows: 2,
                        ..Layout::new(w, t).size
                    },
                    t.colors,
                    b"## main\r\n M src/example.rs",
                ),
            }
            .into(),
        );
        Transcript { blocks, input }
    });
    cx.simulate_accessibility_activation();
    let snapshot = |cx: &mut gpui::VisualTestContext| {
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
        cx.update(|w, _| w.debug_a11y_tree_json().unwrap())
    };
    let tree = snapshot(cx);
    for label in [
        "Command or request",
        "git status -sb",
        "M src/example.rs",
        "Alt",
    ] {
        assert!(tree.contains(label), "missing {label}: {tree}");
    }
    view.update(cx, |v, cx| {
        v.blocks.entries[0].folded = true;
        cx.notify()
    });
    let folded = snapshot(cx);
    assert!(folded.contains("git status -sb") && !folded.contains("M src/example.rs"));
}
