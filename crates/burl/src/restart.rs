//! Start the actual GPUI workspace twice on a throwaway store. No keystrokes
//! or shell commands are injected. A fixed transcript makes the check repeatable.
use super::*;
use gpui::{Bounds, WindowBounds};

#[test]
#[ignore = "opens three GPUI windows in succession"]
fn rendered_restart() {
    let Ok(dir) = std::env::var("BURL_RESTART_DIR") else {
        let dir = tempfile::tempdir().unwrap();
        for phase in ["first", "restored", "sheet"] {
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
        book.thread_mut(8).focus = 8;
        for id in 8..=10 {
            let block = burl_term::Block {
                command: "git status -sb".into(),
                folder: dir.clone(),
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
    assert_eq!(book.current().panes.len(), 3);
    assert_eq!(book.current().title, "Session 8");
    assert!(book.list.iter().all(|t| !t.busy()));
    let preview = stage == "sheet";
    if preview {
        book.open(7);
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
    application().with_assets(Icons).run(move |cx: &mut App| {
        gpui_base::init(cx);
        cx.text_system()
            .add_fonts(vec![
                Cow::Borrowed(include_bytes!("../../../assets/fonts/Lilex.ttf").as_slice()),
                Cow::Borrowed(include_bytes!("../../../assets/fonts/SUSE.ttf").as_slice()),
            ])
            .unwrap();
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1280.), px(800.)),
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
            let workspace =
                cx.new(|cx| Workspace::new(w, cx, t, save, dir.clone(), Ok((store, book, errors))));
            if preview {
                let active = workspace.read(cx).active();
                active.update(cx, |shell, cx| {
                    shell.request("get this project running".into(), None, w, cx)
                });
            }
            let check = workspace.clone();
            cx.spawn(async move |cx| {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                cx.update(|cx| {
                    let view = check.read(cx);
                    if preview {
                        let task = view.active().read(cx).task.as_ref().unwrap();
                        assert!(task.sheet.question.as_ref().unwrap().preview);
                        assert!(task.sheet.rows.len() >= 5);
                    }
                    assert_eq!(view.panes.len(), if preview { 1 } else { 3 });
                    for (id, entity) in &view.panes {
                        let shell = entity.read(cx);
                        assert!(shell.hooked && !shell.loading);
                        assert!(shell.area.get().w > 150.);
                        if preview {
                            continue;
                        }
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
                        1
                    );
                    let window = cx.windows()[0];
                    window
                        .update(cx, |_, w, cx| {
                            let image = w.render_to_image().unwrap();
                            std::thread::spawn(move || {
                                image
                                    .save(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(
                                        if preview {
                                            "../../target/burl-run-sheet.png"
                                        } else {
                                            "../../target/burl-threads.png"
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
