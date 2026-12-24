//! Render a local, fixed transcript using the actual window renderer. No shell or input.
#![allow(dead_code, unused_imports)]
#[path = "../src/composer.rs"]
mod composer;
#[path = "../src/paint.rs"]
mod paint;
#[path = "../src/reader.rs"]
mod reader;
use reader::Reader;
#[path = "../src/timeline.rs"]
mod timeline;
#[path = "../src/window.rs"]
mod window;
use burl_term::Frame;
use gpui::{
    App, Bounds, Context, TitlebarOptions, Window, WindowBounds, WindowOptions, canvas, div,
    prelude::*, px, rgb, size,
};
use std::borrow::Cow;

struct Preview(
    window::Theme,
    Option<(composer::Composer, timeline::Timeline)>,
);

fn sample(
    w: &mut Window,
    cx: &mut Context<Preview>,
    theme: window::Theme,
    value: String,
) -> (composer::Composer, timeline::Timeline) {
    let mut c = composer::Composer::new(theme, w, cx);
    std::sync::Arc::make_mut(&mut c.programs).add("git");
    c.folder = "~/code/ingle".into();
    c.repo = "main, 2 changed".into();
    c.history.remember("git status -sb");
    c.set(value, w, cx);
    c.focus(w, cx);
    let mut blocks = timeline::Timeline::default();
    let layout = paint::Layout::new(w, theme);
    for (command, output, exit, millis) in [
        (
            "cargo build --release",
            "   Compiling ingle-core v0.4.2\r\n   Compiling ingle-tabs v0.4.2\r\n    Finished release profile",
            0,
            38100,
        ),
        (
            "git status -sb",
            "## \x1b[32mmain\x1b[0m...\x1b[36morigin/main\x1b[0m [ahead 1]\r\n \x1b[33mM\x1b[0m src/session.rs\r\n \x1b[33mM\x1b[0m src/tabs/rail.rs",
            0,
            31,
        ),
        (
            "git add -p src/session.rs",
            "2 hunks staged, 1 skipped",
            0,
            12000,
        ),
        (
            "git commit -m \"Keep tab order after restart\"",
            "[main 7b1e40d] Keep tab order after restart\r\n 1 file changed, 21 insertions(+)",
            0,
            84,
        ),
        (
            "pnpm dev",
            "> ingle@0.4.2 dev\r\n> vite --port 3000\r\n\r\n\x1b[91mError: listen EADDRINUSE: address already in use :::3000\x1b[0m\r\n    at Server.setupListenHandle (node:net:1948:16)",
            1,
            900,
        ),
    ] {
        let mut frame = Frame::transcript(layout.size, theme.colors, output.as_bytes());
        frame.rows.truncate(output.lines().count());
        blocks.push(
            burl_term::Block {
                command: command.into(),
                folder: c.folder.clone(),
                elapsed: std::time::Duration::from_millis(millis),
                exit: Some(exit),
                output: frame,
            }
            .into(),
        );
    }
    (c, blocks)
}

impl Render for Preview {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.0;
        let layout = paint::Layout::new(w, t);
        if let Some((c, blocks)) = &self.1 {
            let h = f32::from(w.viewport_size().height) - t.bar - c.height(t, cx);
            return div()
                .size_full()
                .flex()
                .flex_col()
                .bg(rgb(t.colors.background))
                .child(window::title_bar(t, "pwsh".into()))
                .child(div().w_full().flex_1().min_h_0().child(blocks.view(
                    t,
                    layout,
                    h,
                    w.viewport_size().width.into(),
                    std::rc::Rc::new(|_, _, _, _| {}),
                    &mut Reader::new(w, true),
                )))
                .child(c.view(t, "pwsh", None, f32::from(w.viewport_size().width), cx))
                .into_any_element();
        }
        let frame=Frame::transcript(layout.size,t.colors,concat!(
            "PS C:\\code\\ingle> git status -sb\r\n",
            "## \x1b[32mmain\x1b[0m...\x1b[36morigin/main\x1b[0m\r\n",
            " \x1b[31mM\x1b[0m src/main.rs\r\n\r\n",
            "  ┌─────────────────────────┐\r\n",
            "  │  界 🚀  \x1b[4mfile.rs\x1b[0m   \x1b[9mold\x1b[0m   │\r\n",
            "  └─────────────────────────┘\r\n",
            "\x1b[38;5;213mindexed   \x1b[38;2;142;209;190mtruecolor    \x1b[7minverse\x1b[0m\r\n",
            "PS C:\\code\\ingle> "
        ).as_bytes());
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(t.colors.background))
            .child(window::title_bar(t, "pwsh".into()))
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, _, w, cx| paint::paint(&frame, layout, t, w, cx),
                )
                .size_full(),
            )
            .into_any_element()
    }
}
fn main() {
    gpui_platform::application()
        .with_assets(window::Icons)
        .run(|cx: &mut App| {
            gpui_base::init(cx);
            let example = std::env::var("BURL_RENDER_INPUT").ok();
            let blocks = example.is_some();
            let fonts = [
                include_bytes!("../../../assets/fonts/Lilex.ttf").as_slice(),
                include_bytes!("../../../assets/fonts/SUSE.ttf"),
            ];
            cx.text_system()
                .add_fonts(fonts.map(Cow::Borrowed).to_vec())
                .unwrap();
            let options = WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("Burl render check".into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    if blocks {
                        size(px(1032.), px(706.))
                    } else {
                        size(px(840.), px(400.))
                    },
                    cx,
                ))),
                ..Default::default()
            };
            cx.open_window(options, move |window, cx| {
                window.on_next_frame(move |window, _| {
                    window.on_next_frame(move |window, cx| {
                        let placement = window::Placement::capture(window, cx).expect("monitor");
                        let mut placements = window::Placements::default();
                        placements.record(placement);
                        let saved = serde_json::to_vec(&placements).unwrap();
                        let loaded: window::Placements = serde_json::from_slice(&saved).unwrap();
                        let restored = loaded.restore(cx, window::Theme::load());
                        assert_eq!(restored.get_bounds(), window.window_bounds().get_bounds());
                        let image = window.render_to_image().unwrap();
                        std::thread::spawn(move || {
                            let path =
                                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(if blocks {
                                    "../../target/burl-blocks.png"
                                } else {
                                    "../../target/burl-render.png"
                                });
                            image.save(&path).unwrap();
                            println!("Saved {}", path.display());
                        })
                        .join()
                        .unwrap();
                        cx.quit();
                    })
                });
                cx.new(|cx| {
                    let t = window::Theme::load();
                    Preview(t, example.map(|v| sample(window, cx, t, v)))
                })
            })
            .detach();
        })
}
