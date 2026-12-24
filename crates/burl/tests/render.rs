//! Render a local, fixed transcript using the actual window renderer. No shell or input.
#![allow(dead_code)]
#[path = "../src/paint.rs"]
mod paint;
#[path = "../src/window.rs"]
mod window;
use burl_term::Frame;
use gpui::{
    App, Bounds, Context, TitlebarOptions, Window, WindowBounds, WindowOptions, canvas, div,
    prelude::*, px, rgb, size,
};
use std::borrow::Cow;

struct Preview(window::Theme);

impl Render for Preview {
    fn render(&mut self, w: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let t = self.0;
        let layout = paint::Layout::new(w, t);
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
    }
}
fn main() {
    gpui_platform::application()
        .with_assets(window::Icons)
        .run(|cx: &mut App| {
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
                    size(px(840.), px(400.)),
                    cx,
                ))),
                ..Default::default()
            };
            cx.open_window(options, |window, cx| {
                window.on_next_frame(|window, _| {
                    window.on_next_frame(|window, cx| {
                        let placement = window::Placement::capture(window, cx).expect("monitor");
                        let mut placements = window::Placements::default();
                        placements.record(placement);
                        let saved = serde_json::to_vec(&placements).unwrap();
                        let loaded: window::Placements = serde_json::from_slice(&saved).unwrap();
                        let restored = loaded.restore(cx, window::Theme::load());
                        assert_eq!(restored.get_bounds(), window.window_bounds().get_bounds());
                        let image = window.render_to_image().unwrap();
                        std::thread::spawn(move || {
                            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                                .join("../../target/burl-render.png");
                            image.save(&path).unwrap();
                            println!("Saved {}", path.display());
                        })
                        .join()
                        .unwrap();
                        cx.quit();
                    })
                });
                cx.new(|_| Preview(window::Theme::load()))
            })
            .detach();
        })
}
