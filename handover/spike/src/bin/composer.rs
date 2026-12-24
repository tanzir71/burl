//! Spike: the input box. gpui-base edits the text; Burl draws everything around it.
//! The typeface shows what Enter will do: Lilex for a command, SUSE for a request.

use std::borrow::Cow;

use gpui::{
    App, Bounds, Context, Entity, Subscription, Window, WindowBounds, WindowOptions, div, prelude::*, px,
    rgb, size,
};
use gpui_base::input::{InputEvent, Textarea, TextareaState};
use gpui_platform::application;

struct Composer {
    input: Entity<TextareaState>,
    request: bool,
    _changes: Subscription,
}

/// Stand-in for the real rule in burl-core: is the first word something the shell can run?
fn reads_as_request(line: &str) -> bool {
    let known = ["git", "ls", "cd", "pnpm", "cargo", "docker"];
    let first = line.split_whitespace().next().unwrap_or_default();
    !first.is_empty() && !known.contains(&first) && !first.starts_with(['/', '.', '!'])
}

impl Composer {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 8)
                .submit_on_enter(true)
                .placeholder("Type a command, or say what you want")
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        let _changes = cx.subscribe_in(&input, window, |this, input, event: &InputEvent, window, cx| match event {
            InputEvent::Change => {
                this.request = reads_as_request(&input.read(cx).value());
                cx.notify();
            }
            InputEvent::PressEnter { shift: false, .. } => {
                eprintln!("{}: {}", if this.request { "request" } else { "command" }, input.read(cx).value());
                input.update(cx, |input, cx| input.set_value("", window, cx));
            }
            _ => {}
        });
        Self { input, request: false, _changes }
    }
}

impl Render for Composer {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let hint = if self.request { "Reads as a request. Ctrl I runs it as typed" } else { "Slash for commands" };
        div().size_full().flex().flex_col().justify_end().bg(rgb(0x1B2224)).font_family("SUSE").text_size(px(13.0)).child(
            div().px_4().pt(px(6.0)).pb_4().child(
                div()
                    .rounded(px(10.0))
                    .border_1()
                    .border_color(rgb(0x2A3437))
                    .bg(rgb(0x232C2F))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .px(px(14.0))
                            .pt(px(13.0))
                            .pb(px(10.0))
                            .text_color(rgb(0xE3E9E6))
                            .child(
                                div()
                                    .flex_1()
                                    .font_family(if self.request { "SUSE" } else { "Lilex" })
                                    .child(Textarea::new(&self.input)),
                            )
                            .child(div().text_size(px(12.0)).text_color(rgb(0xA6B5B2)).child(hint)),
                    )
                    .child(
                        div()
                            .px(px(14.0))
                            .pb(px(11.0))
                            .text_size(px(12.0))
                            .text_color(rgb(0xA6B5B2))
                            .child("~/code/ingle"),
                    ),
            ),
        )
    }
}

fn main() {
    application().run(|cx: &mut App| {
        gpui_base::init(cx);
        let fonts = [include_bytes!("../../../../assets/fonts/Lilex.ttf").as_slice(), include_bytes!("../../../../assets/fonts/SUSE.ttf")];
        cx.text_system().add_fonts(fonts.map(Cow::Borrowed).to_vec()).expect("load the fonts");
        let bounds = Bounds::centered(None, size(px(1032.0), px(300.0)), cx);
        let options = WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() };
        cx.open_window(options, |window, cx| cx.new(|cx| Composer::new(window, cx))).detach();
        cx.activate(true);
    });
}
