//! Opt-in measurements with an isolated store and an actual ConPTY session.
use super::*;
use gpui::{Bounds, WindowBounds};
use std::{
    io::Write,
    sync::atomic::{AtomicUsize, Ordering},
    time::Instant,
};
pub(crate) static DRAWS: AtomicUsize = AtomicUsize::new(0);

fn shell_prompt(path: &std::path::Path, t: Theme) -> Session {
    let size = burl_term::Size {
        cols: 80,
        rows: 50,
        cell_width: 8,
        cell_height: 21,
    };
    let baseline = Instant::now();
    let (s, _, events) = Session::in_folder(size, t.colors, path.into());
    loop {
        assert!(baseline.elapsed() < Duration::from_secs(20));
        match events.try_recv() {
            Ok(Notice::Prompt(_)) => break,
            Ok(Notice::Failed(e)) => panic!("{e}"),
            _ => std::thread::sleep(Duration::from_millis(2)),
        }
    }
    s
}

#[test]
#[ignore = "optimized Windows GPUI window, Git for Windows cat and a 100 MB temporary file"]
fn native_speed() {
    if std::env::var(CHILD).as_deref() != Ok("stream") {
        run_isolated("workspace::speed::native_speed", "stream");
        return;
    }
    let temp = tempfile::tempdir_in(std::env::current_dir().unwrap()).unwrap();
    let path = temp.path();
    let mut file = std::fs::File::create(path.join("stream.txt")).unwrap();
    let chunk = format!("{:077}\r\n", 1).repeat(1000);
    for _ in 0..1266 {
        file.write_all(chunk.as_bytes()).unwrap();
    }
    file.write_all(b"end-of-stream\r\n").unwrap();
    let bytes = file.metadata().unwrap().len();
    drop(file);
    let folder = path.to_string_lossy().to_string();
    let cat = std::path::PathBuf::from(std::env::var_os("ProgramFiles").unwrap())
        .join(r"Git\usr\bin\cat.exe");
    assert!(cat.is_file() && cat.is_absolute());
    let line = format!(
        "& '{}' stream.txt",
        cat.display().to_string().replace('\'', "''")
    );
    let t = Theme::load();
    let baseline = Instant::now();
    let s = shell_prompt(path, t);
    println!("shell {:?}, pid {}", baseline.elapsed(), std::process::id());
    drop(s);
    let started = Instant::now();
    let mut storage = Store::start(&path.join("burl.db")).unwrap();
    // Fit 50 rows even where the OS clamps hidden windows to the work area.
    const ZOOM: i8 = -2;
    storage.1.zoom_steps = ZOOM;
    let startup = Startup::new(t, folder, Ok(storage));
    let (save, _) = std::sync::mpsc::channel();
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
            show: false,
            focus: false,
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(
                    px(t.sidebar + 48. + 80. * 8.5),
                    px(t.bar + 94. + 48. + 50. * t.line),
                ),
                cx,
            ))),
            titlebar: Some(TitlebarOptions {
                title: Some("Burl measurement".into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            ..Default::default()
        };
        cx.open_window(options, move |w, cx| {
            let workspace = cx.new(|cx| Workspace::new(w, cx, t, save, startup));
            let pane = workspace.read(cx).active();
            let window = w.window_handle();
            cx.spawn(async move |cx| {
                sample(pane, window, started, t.zoomed(ZOOM), line, bytes, cx).await;
            })
            .detach();
            workspace
        })
        .detach();
    });
}

async fn sample(
    pane: Entity<Shell>,
    window: gpui::AnyWindowHandle,
    started: Instant,
    t: Theme,
    line: String,
    bytes: u64,
    cx: &mut gpui::AsyncApp,
) {
    while !cx.update(|cx| pane.read(cx).hooked) {
        assert!(started.elapsed() < Duration::from_secs(20));
        cx.background_executor()
            .timer(Duration::from_millis(3))
            .await;
    }
    println!("prompt {:?}", started.elapsed());
    window
        .update(cx, |_, w, cx| {
            let s = pane.read(cx);
            println!(
                "refresh {:?}, initial grid {}x{}",
                w.refresh_interval(cx),
                s.layout.size.cols,
                s.layout.size.rows
            );
            let width = t.sidebar + 48. + 80.5 * f32::from(s.layout.cell);
            let height = t.bar + s.composer.height(t, cx) + 48. + 50.5 * t.line;
            w.resize(size(px(width), px(height)));
        })
        .unwrap();
    cx.background_executor().timer(Duration::from_secs(2)).await;
    window
        .update(cx, |_, w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
            println!(
                "viewport {:?} cell {:?} line {:?}",
                w.viewport_size(),
                pane.read(cx).layout.cell,
                t.line
            );
        })
        .unwrap();
    let before = DRAWS.load(Ordering::Relaxed);
    println!("start idle");
    cx.background_executor().timer(Duration::from_secs(3)).await;
    println!("idle draws {}", DRAWS.load(Ordering::Relaxed) - before);
    let mut previous = window
        .update(cx, |_, w, cx| {
            let s = pane.read(cx);
            println!("test grid {}x{}", s.layout.size.cols, s.layout.size.rows);
            // Report actual dimensions even if the driver clamps an offscreen window.
            pane.update(cx, |shell, cx| shell.focus(w, cx));
            w.refresh();
            w.draw(cx).clear(cx);
            w.render_to_image().unwrap()
        })
        .unwrap();
    let mut keys = Vec::new();
    for i in 1..=30 {
        let start = Instant::now();
        window
            .update(cx, |_, w, cx| {
                assert!(w.dispatch_keystroke(Keystroke::parse("a").unwrap(), cx));
            })
            .unwrap();
        let image = window
            .update(cx, |_, w, cx| {
                assert_eq!(pane.read(cx).composer.input.read(cx).value().len(), i);
                w.refresh();
                w.draw(cx).clear(cx);
                w.render_to_image().unwrap()
            })
            .unwrap();
        keys.push(start.elapsed());
        assert!(image != previous, "no change in rendered pixels");
        previous = image;
        cx.background_executor()
            .timer(Duration::from_millis(30))
            .await;
    }
    keys.sort();
    println!(
        "key to GPUI readback median {:?}, p95 {:?}, max {:?}",
        keys[14], keys[28], keys[29]
    );
    window
        .update(cx, |_, w, cx| {
            pane.update(cx, |s, cx| {
                s.composer.set(String::new(), w, cx);
                s.session
                    .submit("Set-PSReadLineOption -HistorySaveStyle SaveNothing".into());
            })
        })
        .unwrap();
    let stop = Instant::now() + Duration::from_secs(10);
    while !cx
        .update(|cx| !pane.read(cx).blocks.entries.is_empty() && pane.read(cx).running.is_none())
    {
        assert!(Instant::now() < stop);
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    cx.update(|cx| pane.read(cx).session.submit(line));
    let start = Instant::now();
    let mut last = start;
    let mut gaps = vec![];
    let mut live = 0;
    let before = DRAWS.load(Ordering::Relaxed);
    loop {
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
        gaps.push(last.elapsed());
        last = Instant::now();
        assert!(start.elapsed() < Duration::from_secs(300));
        if window
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                let shell = pane.read(cx);
                if shell.running.is_some() {
                    live += 1;
                }
                if shell.blocks.entries.len() < 2 {
                    return false;
                }
                let block = &shell.blocks.entries.last().unwrap().block;
                assert_eq!(block.exit, Some(0));
                assert!(block.output.text().contains("end-of-stream"));
                true
            })
            .unwrap()
        {
            break;
        }
    }
    gaps.sort();
    println!(
        "cat {bytes} bytes in {:?}, {live} event loop probes, {} draws, 10ms timer p95 {:?}, max {:?}",
        start.elapsed(),
        DRAWS.load(Ordering::Relaxed) - before,
        gaps[gaps.len() * 95 / 100],
        gaps.last().unwrap()
    );
    assert!(live > 0);
    cx.update(|cx| cx.quit());
}

const CHILD: &str = "BURL_STARTUP_PROBE";

// The parent owns the temporary directory so the database and the PTY
// have closed before cleanup, even when the GPUI event loop exits first.
fn run_isolated(test: &str, mode: &str) -> Option<Duration> {
    use std::{
        env,
        io::BufRead,
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };
    let target = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .join("target");

    let temp = tempfile::Builder::new()
        .prefix("burl-launch-")
        .tempdir_in(target)
        .unwrap();
    let home = temp.path();
    std::fs::create_dir(home.join(".burl")).unwrap();
    std::fs::write(
        home.join(".burl/settings.toml"),
        "welcomed = true\nupdates = false\n",
    )
    .unwrap();
    let mut command = Command::new(env::current_exe().unwrap());
    command
        .args(["--exact", test, "--ignored", "--nocapture"])
        .creation_flags(0x08000000) // CREATE_NO_WINDOW
        .current_dir(home)
        .env(CHILD, mode)
        .env_remove("BURL_SHELL")
        .stdout(Stdio::piped());
    for var in ["USERPROFILE", "HOME", "APPDATA", "LOCALAPPDATA"] {
        command.env(var, home);
    }
    let start = Instant::now();
    let mut process = command.spawn().unwrap();
    let mut ready = None;
    for line in std::io::BufReader::new(process.stdout.take().unwrap()).lines() {
        let line = line.unwrap();
        if line.contains("BURL_WORKSPACE") || line.contains("BURL_SHELL_HOOK") {
            println!("{line} at {:?}", start.elapsed());
        }
        if mode == "stream" {
            println!("{line}");
        } else if line.contains("BURL_PROMPT_READY") {
            ready = Some(start.elapsed());
        }
    }
    assert!(process.wait().unwrap().success());
    // ConPTY can briefly keep the working directory open after the
    // child exits. This wait is outside the measured interval.
    std::thread::sleep(Duration::from_millis(500));
    temp.close().expect("remove the disposable launch profile");
    ready
}

// Run in a new process so the clock includes image loading, settings,
// persistence, the first PTY prompt and a rendered frame. Use the same
// executable and a separate fresh profile for each shell-only baseline.
#[test]
#[ignore = "optimized Windows build, three pairs of isolated app and PowerShell processes"]
fn launch_to_prompt() {
    use std::env;
    if let Ok(mode) = env::var(CHILD) {
        let path = env::current_dir().unwrap();
        assert_eq!(env::home_dir().unwrap(), path);
        assert_eq!(window::storage().unwrap(), path.join("Burl/window.json"));
        assert!(path.join(".burl/settings.toml").is_file());
        if mode == "app" {
            crate::main();
        } else {
            assert_eq!(mode, "shell");
            let _shell = shell_prompt(&path, Theme::load());
            println!("BURL_PROMPT_READY");
        }
        return;
    }

    let measure = |mode| {
        run_isolated("workspace::speed::launch_to_prompt", mode)
            .expect("no prompt marker from child")
    };
    for i in 0..3 {
        let (app, shell) = if i == 1 {
            let shell = measure("shell");
            (measure("app"), shell)
        } else {
            (measure("app"), measure("shell"))
        };
        println!(
            "app {app:?}, shell {shell:?}, difference {:+.2} ms",
            (app.as_secs_f64() - shell.as_secs_f64()) * 1000.
        );
    }
}

pub(crate) fn watch_launch(root: &Workspace, w: &mut Window, cx: &mut Context<Workspace>) {
    println!("BURL_WORKSPACE");
    assert!(root.error.is_none() && root.draft.is_none() && root.store.is_some());
    let window = w.window_handle();
    let pane = root.active();
    cx.spawn(async move |_, cx| {
        let start = Instant::now();
        while !cx.update(|cx| pane.read(cx).hooked) {
            assert!(start.elapsed() < Duration::from_secs(20));
            cx.background_executor()
                .timer(Duration::from_millis(2))
                .await;
        }
        println!("BURL_SHELL_HOOK");
        window
            .update(cx, |_, w, cx| {
                assert!(pane.read(cx).failure.is_none());
                w.refresh();
                w.draw(cx).clear(cx);
                w.render_to_image().unwrap();
            })
            .unwrap();
        println!("BURL_PROMPT_READY");
        cx.update(|cx| cx.quit());
    })
    .detach();
}
