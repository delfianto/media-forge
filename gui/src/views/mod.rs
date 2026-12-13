//! View shell: the icon rail, status bar, shared header, and text-field
//! renderer used by every page.

mod convert;
mod history;
mod profiles;
mod queue;
mod settings;

use gpui::{
    AnyElement, Context, FontWeight, IntoElement, MouseButton, Stateful, Styled, Window, div,
    prelude::*, px, relative, rgb,
};
use media_forge::video::JobStatus;

use crate::state::{Field, MediaForgeApp, Page};
use crate::{theme, widgets};

pub fn page_view(
    app: &mut MediaForgeApp,
    window: &mut Window,
    cx: &mut Context<MediaForgeApp>,
) -> AnyElement {
    match app.page {
        Page::Convert => app.convert_view(window, cx),
        Page::Queue => app.queue_view(window, cx),
        Page::History => app.history_view(window, cx),
        Page::Profiles => app.profiles_view(window, cx),
        Page::Settings => app.settings_view(window, cx),
    }
}

pub fn rail(app: &MediaForgeApp, cx: &mut Context<MediaForgeApp>) -> impl IntoElement {
    let pending = app.queue.pending_count();
    div()
        .w(theme::dim(78.0))
        .h_full()
        .flex()
        .flex_col()
        .items_center()
        .py(theme::dim(16.0))
        .gap(theme::dim(8.0))
        .bg(rgb(theme::RAIL))
        .border_r_1()
        .border_color(theme::hairline())
        .child(
            div()
                .size(theme::dim(38.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded_lg()
                .bg(rgb(theme::ACCENT))
                .text_color(gpui::white())
                .text_size(theme::font(13.0))
                .font_weight(FontWeight::BOLD)
                .child("MF"),
        )
        .child(nav_item(app, Page::Convert, "⇄", "Convert", 0, cx))
        .child(nav_item(app, Page::Queue, "≡", "Queue", pending, cx))
        .child(nav_item(app, Page::History, "◷", "History", 0, cx))
        .child(nav_item(app, Page::Profiles, "❖", "Profiles", 0, cx))
        .child(div().flex_1())
        .child(nav_item(app, Page::Settings, "⚙", "Settings", 0, cx))
}

fn nav_item(
    app: &MediaForgeApp,
    page: Page,
    glyph: &'static str,
    label: &'static str,
    badge: usize,
    cx: &mut Context<MediaForgeApp>,
) -> Stateful<gpui::Div> {
    let active = app.page == page;
    let mut element = div()
        .id(format!("nav-{label}"))
        .relative()
        .w(theme::dim(60.0))
        .h(theme::dim(56.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(theme::dim(4.0))
        .rounded_lg()
        .cursor_pointer()
        .text_color(if active {
            rgb(theme::ACCENT)
        } else {
            theme::muted()
        })
        .bg(if active {
            theme::accent_soft()
        } else {
            gpui::rgba(0x00000000)
        })
        .hover(|style| style.bg(gpui::rgba(0xffffff0c)))
        .on_click(cx.listener(move |app, _, _, cx| {
            app.page = page;
            cx.notify();
        }))
        .child(div().text_size(theme::font(18.0)).child(glyph))
        .child(
            div()
                .text_size(theme::font(9.5))
                .font_weight(FontWeight::MEDIUM)
                .child(label),
        );
    if badge > 0 {
        element = element.child(
            div()
                .absolute()
                .top(px(4.0))
                .right(px(4.0))
                .size(theme::dim(17.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(rgb(theme::WARNING))
                .text_color(rgb(theme::BG))
                .text_size(theme::font(9.0))
                .font_weight(FontWeight::BOLD)
                .child(badge.to_string()),
        );
    }
    element
}

pub fn status_bar(app: &MediaForgeApp, _cx: &mut Context<MediaForgeApp>) -> impl IntoElement {
    let (ffmpeg_text, ffmpeg_error) = match &app.tools.ffmpeg {
        Some(status) if status.found => {
            let version = status
                .version
                .as_deref()
                .and_then(|line| line.split_whitespace().nth(2))
                .unwrap_or("FFmpeg");
            (format!("FFmpeg {version}"), false)
        }
        Some(_) => ("FFmpeg not found".to_owned(), true),
        None if app.tools.detecting => ("Detecting FFmpeg…".to_owned(), false),
        None => ("FFmpeg".to_owned(), false),
    };
    let (nvenc_text, nvenc_color) = match app.tools.nvenc {
        Some(true) => ("NVENC Available", rgb(theme::SUCCESS)),
        Some(false) => ("NVENC Unavailable", theme::faint()),
        None => ("Checking NVENC…", theme::faint()),
    };

    let active_text = if let Some(active) = &app.active {
        let name = std::path::Path::new(&active.source)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(&active.source);
        format!("Encoding {name}")
    } else if app.queue.paused {
        "Queue paused".to_owned()
    } else {
        format!("Queue: {} pending", app.queue.pending_count())
    };

    let status_text = app.status.as_ref().map(|status| status.text.clone());

    div()
        .h(theme::dim(34.0))
        .flex_shrink_0()
        .px(theme::dim(16.0))
        .flex()
        .items_center()
        .gap(theme::dim(16.0))
        .bg(rgb(theme::RAIL))
        .border_t_1()
        .border_color(theme::hairline())
        .text_size(theme::font(9.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme::faint())
        .child(dot(if ffmpeg_error {
            rgb(theme::ERROR)
        } else {
            rgb(theme::SUCCESS)
        }))
        .child(ffmpeg_text)
        .child(dot(nvenc_color))
        .child(nvenc_text)
        .child(div().w(px(1.0)).h(theme::dim(14.0)).bg(theme::hairline()))
        .child(active_text)
        .child(div().flex_1())
        .children(status_text.map(|text| {
            div()
                .max_w(px(520.0))
                .truncate()
                .text_color(if app.status.as_ref().is_some_and(|status| status.error) {
                    rgb(theme::ERROR)
                } else {
                    theme::muted()
                })
                .child(text)
        }))
        .child(
            div()
                .font_family(theme::MONO_FONT)
                .child(format!("v{}", env!("CARGO_PKG_VERSION"))),
        )
}

fn dot(color: gpui::Rgba) -> impl IntoElement {
    div().size(theme::dim(6.0)).rounded_full().bg(color)
}

pub fn page_header(
    title: &'static str,
    subtitle: impl Into<gpui::SharedString>,
    right: impl IntoElement,
) -> impl IntoElement {
    div()
        .h(theme::dim(66.0))
        .flex_shrink_0()
        .px(theme::dim(24.0))
        .flex()
        .items_center()
        .justify_between()
        .border_b_1()
        .border_color(theme::hairline())
        .child(
            div()
                .flex()
                .flex_col()
                .gap(theme::dim(4.0))
                .child(
                    div()
                        .text_size(theme::font(18.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::text())
                        .child(title),
                )
                .child(
                    div()
                        .max_w(px(640.0))
                        .truncate()
                        .text_size(theme::font(10.5))
                        .text_color(theme::faint())
                        .child(subtitle.into()),
                ),
        )
        .child(right)
}

pub fn text_input_ui(
    app: &MediaForgeApp,
    field: Field,
    window: &Window,
    cx: &mut Context<MediaForgeApp>,
) -> Stateful<gpui::Div> {
    let input = app.field(field);
    let focused = input.focus.is_focused(window);
    let before = input.value[..input.caret.min(input.value.len())].to_owned();
    let after = input.value[input.caret.min(input.value.len())..].to_owned();
    let empty = input.value.is_empty();

    let content = if empty {
        div()
            .text_color(theme::faint())
            .child(input.placeholder.clone())
            .into_any_element()
    } else {
        div()
            .flex()
            .items_center()
            .child(div().child(before))
            .child(div().w(px(1.5)).h(theme::dim(13.0)).bg(if focused {
                rgb(theme::ACCENT)
            } else {
                gpui::rgba(0x00000000)
            }))
            .child(div().child(after))
            .into_any_element()
    };

    div()
        .id(format!("field-{field:?}"))
        .h(theme::dim(34.0))
        .px(theme::dim(12.0))
        .flex()
        .items_center()
        .rounded_md()
        .border_1()
        .border_color(if focused {
            gpui::rgba(0x5e6ad299)
        } else {
            theme::hairline()
        })
        .bg(gpui::rgba(0x0b0c0eff))
        .overflow_hidden()
        .whitespace_nowrap()
        .text_size(theme::font(12.0))
        .text_color(theme::text())
        .font_family(if input.mono {
            theme::MONO_FONT
        } else {
            theme::UI_FONT
        })
        .cursor(gpui::CursorStyle::IBeam)
        .track_focus(&input.focus)
        .on_key_down(cx.listener(move |app, event, _, cx| {
            app.on_field_key(field, event, cx);
            cx.notify();
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |app, _, window, cx| {
                let focus = app.field(field).focus.clone();
                window.focus(&focus, cx);
                cx.notify();
            }),
        )
        .child(content)
}

pub fn labeled_field(
    app: &MediaForgeApp,
    field: Field,
    label: &'static str,
    window: &Window,
    cx: &mut Context<MediaForgeApp>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(theme::dim(4.0))
        .child(widgets::field_label(label))
        .child(text_input_ui(app, field, window, cx))
}

pub fn stat(label: &'static str, value: impl Into<gpui::SharedString>) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .child(widgets::field_label(label))
        .child(
            div()
                .text_size(theme::font(12.0))
                .font_family(theme::MONO_FONT)
                .text_color(theme::text())
                .child(value.into()),
        )
}

pub fn job_status_color(status: &JobStatus) -> gpui::Rgba {
    match status {
        JobStatus::Queued | JobStatus::Cancelled => theme::faint(),
        JobStatus::Running => rgb(theme::WARNING),
        JobStatus::Completed => rgb(theme::SUCCESS),
        JobStatus::Failed { .. } => rgb(theme::ERROR),
    }
}

pub fn job_status_label(status: &JobStatus) -> &'static str {
    match status {
        JobStatus::Queued => "Queued",
        JobStatus::Running => "Running",
        JobStatus::Completed => "Completed",
        JobStatus::Failed { .. } => "Failed",
        JobStatus::Cancelled => "Cancelled",
    }
}

pub fn empty_state(
    glyph: &'static str,
    title: &'static str,
    hint: &'static str,
) -> impl IntoElement {
    div()
        .flex_1()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(theme::dim(12.0))
        .py(theme::dim(64.0))
        .child(div().text_size(theme::font(30.0)).opacity(0.3).child(glyph))
        .child(
            div()
                .text_size(theme::font(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme::muted())
                .child(title),
        )
        .child(
            div()
                .max_w(px(420.0))
                .text_center()
                .text_size(theme::font(11.0))
                .text_color(theme::faint())
                .child(hint),
        )
}

pub fn scroll_body(child: impl IntoElement) -> impl IntoElement {
    div()
        .id("page-scroll")
        .flex_1()
        .min_h(px(0.0))
        .overflow_y_scroll()
        .child(div().p(theme::dim(24.0)).child(child))
}

pub fn two_column(left: impl IntoElement, right: impl IntoElement) -> impl IntoElement {
    div()
        .flex()
        .items_start()
        .gap(theme::dim(24.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(theme::dim(16.0))
                .child(left),
        )
        .child(
            div()
                .w(relative(0.4))
                .min_w(theme::dim(400.0))
                .flex_shrink_0()
                .flex()
                .flex_col()
                .gap(theme::dim(16.0))
                .child(right),
        )
}

pub fn card_header(title: &'static str, right: impl IntoElement) -> impl IntoElement {
    div()
        .px(theme::dim(16.0))
        .h(theme::dim(44.0))
        .flex()
        .items_center()
        .justify_between()
        .border_b_1()
        .border_color(theme::hairline())
        .child(widgets::section_title(title))
        .child(
            div()
                .flex()
                .items_center()
                .gap(theme::dim(8.0))
                .child(right),
        )
}
