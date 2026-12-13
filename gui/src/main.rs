//! Media Forge GUI — a native GPUI front end for the image and video
//! pipelines in the `media-forge` library.

mod state;
mod text_input;
mod theme;
mod views;
mod widgets;
mod worker;

use gpui::{
    App, AppContext, Bounds, Context, IntoElement, ParentElement, QuitMode, Render, Styled,
    TaskExt, Window, WindowBounds, WindowOptions, div, px, rgb, size,
};
use gpui_platform::application;

use state::MediaForgeApp;

impl Render for MediaForgeApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        theme::set_ui_scale(self.config.ui_scale);
        div()
            .size_full()
            .flex()
            .font_family(theme::UI_FONT)
            .text_size(theme::font(12.0))
            .text_color(theme::text())
            .bg(rgb(theme::BG))
            .child(views::rail(self, cx))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex_1()
                            .min_h(px(0.0))
                            .child(views::page_view(self, window, cx)),
                    )
                    .child(views::status_bar(self, cx)),
            )
    }
}

fn main() {
    application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(|cx: &mut App| {
            let initial_source = std::env::args().nth(1);
            let bounds = Bounds::centered(None, size(px(1520.0), px(960.0)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(1200.0), px(780.0))),
                    app_id: Some("media-forge-gui".to_owned()),
                    titlebar: Some(gpui::TitlebarOptions {
                        title: Some("Media Forge".into()),
                        appears_transparent: false,
                        traffic_light_position: None,
                    }),
                    ..Default::default()
                },
                |window, cx| {
                    window.set_window_title("Media Forge");
                    cx.new(move |cx| MediaForgeApp::new(cx, initial_source))
                },
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
