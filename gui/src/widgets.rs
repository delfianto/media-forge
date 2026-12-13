//! Small shared widgets built from GPUI's `div` element: buttons, chips,
//! toggles, pills, progress bars, and labels.

use gpui::{
    Div, ElementId, FontWeight, InteractiveElement, ParentElement, Rgba, SharedString, Stateful,
    Styled, div, px, relative, rgb, rgba,
};

use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    Primary,
    Ghost,
    Outline,
    Danger,
}

pub fn button(
    id: impl Into<ElementId> + 'static,
    label: impl Into<SharedString>,
    kind: ButtonKind,
    enabled: bool,
) -> Stateful<Div> {
    let (background, foreground, border, hover) = match kind {
        ButtonKind::Primary => (
            rgb(theme::ACCENT),
            rgba(0xffffffff),
            rgb(theme::ACCENT),
            rgba(0x6773ddff),
        ),
        ButtonKind::Ghost => (
            rgba(0x00000000),
            theme::muted(),
            rgba(0x00000000),
            rgba(0xffffff10),
        ),
        ButtonKind::Outline => (
            rgba(0x00000000),
            theme::text(),
            theme::hairline(),
            rgba(0xffffff10),
        ),
        ButtonKind::Danger => (
            rgb(theme::ERROR),
            rgba(0xffffffff),
            rgb(theme::ERROR),
            rgba(0xf87171ff),
        ),
    };

    let mut element = div()
        .id(id)
        .h(theme::dim(34.0))
        .px(theme::dim(12.0))
        .flex()
        .items_center()
        .justify_center()
        .gap(theme::dim(8.0))
        .rounded_md()
        .border_1()
        .border_color(border)
        .bg(background)
        .text_color(foreground)
        .text_size(theme::font(12.0))
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .child(label.into());

    if enabled {
        element = element.cursor_pointer().hover(move |style| style.bg(hover));
    } else {
        element = element.opacity(0.4);
    }
    element
}

pub fn small_button(
    id: impl Into<ElementId> + 'static,
    label: impl Into<SharedString>,
    kind: ButtonKind,
    enabled: bool,
) -> Stateful<Div> {
    let mut element = button(id, label, kind, enabled)
        .h(theme::dim(26.0))
        .px(theme::dim(8.0))
        .text_size(theme::font(10.5))
        .rounded(px(theme::RADIUS_SM));
    if !enabled {
        element = element.opacity(0.35);
    }
    element
}

pub fn icon_button(
    id: impl Into<ElementId> + 'static,
    glyph: &'static str,
    enabled: bool,
) -> Stateful<Div> {
    let mut element = div()
        .id(id)
        .size(theme::dim(28.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(theme::RADIUS_SM))
        .text_size(theme::font(13.0))
        .text_color(theme::muted())
        .child(glyph);
    if enabled {
        element = element
            .cursor_pointer()
            .hover(|style| style.bg(rgba(0xffffff10)).text_color(theme::text()));
    } else {
        element = element.opacity(0.3);
    }
    element
}

pub fn chip(
    id: impl Into<ElementId> + 'static,
    label: impl Into<SharedString>,
    active: bool,
) -> Stateful<Div> {
    let mut element = div()
        .id(id)
        .h(theme::dim(27.0))
        .px(theme::dim(8.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(theme::RADIUS_SM))
        .border_1()
        .border_color(if active {
            rgba(0x5e6ad266)
        } else {
            theme::hairline()
        })
        .bg(if active {
            theme::accent_soft()
        } else {
            rgba(0xffffff08)
        })
        .text_size(theme::font(11.0))
        .text_color(if active {
            gpui::rgb(theme::ACCENT)
        } else {
            theme::muted()
        })
        .cursor_pointer()
        .whitespace_nowrap()
        .child(label.into());
    if !active {
        element = element.hover(|style| style.bg(rgba(0xffffff14)).text_color(theme::text()));
    }
    element
}

pub fn segment(
    id: impl Into<ElementId> + 'static,
    label: impl Into<SharedString>,
    active: bool,
) -> Stateful<Div> {
    chip(id, label, active)
        .h(theme::dim(29.0))
        .px(theme::dim(12.0))
}

pub fn toggle(id: impl Into<ElementId> + 'static, on: bool, enabled: bool) -> Stateful<Div> {
    let mut element = div()
        .id(id)
        .w(theme::dim(36.0))
        .h(theme::dim(19.0))
        .flex()
        .items_center()
        .px(px(2.0))
        .rounded_full()
        .bg(if on {
            rgb(theme::ACCENT)
        } else {
            rgba(0x2a2d35ff)
        })
        .child(
            div()
                .size(theme::dim(15.0))
                .rounded_full()
                .bg(rgba(0xf4f5f8ff)),
        );
    if on {
        element = element.justify_end();
    } else {
        element = element.justify_start();
    }
    if enabled {
        element = element.cursor_pointer();
    } else {
        element = element.opacity(0.35);
    }
    element
}

pub fn pill(label: impl Into<SharedString>, color: Rgba, soft: Rgba) -> Div {
    div()
        .h(theme::dim(19.0))
        .px(theme::dim(8.0))
        .flex()
        .items_center()
        .rounded(px(4.0))
        .bg(soft)
        .text_color(color)
        .text_size(theme::font(9.0))
        .font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap()
        .child(label.into())
}

pub fn neutral_pill(label: impl Into<SharedString>) -> Div {
    div()
        .h(theme::dim(19.0))
        .px(theme::dim(8.0))
        .flex()
        .items_center()
        .rounded(px(4.0))
        .border_1()
        .border_color(theme::hairline())
        .text_color(theme::muted())
        .text_size(theme::font(9.0))
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .child(label.into())
}

pub fn progress_bar(percent: Option<f32>) -> Div {
    let fraction = percent.unwrap_or(0.0).clamp(0.0, 100.0) / 100.0;
    div()
        .h(theme::dim(7.0))
        .w_full()
        .rounded_full()
        .bg(rgba(0xffffff10))
        .child(
            div()
                .h_full()
                .w(relative(fraction))
                .rounded_full()
                .bg(rgb(theme::ACCENT)),
        )
}

pub fn field_label(label: impl Into<SharedString>) -> Div {
    div()
        .text_size(theme::font(9.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme::faint())
        .whitespace_nowrap()
        .child(label.into())
}

pub fn section_title(label: impl Into<SharedString>) -> Div {
    div()
        .text_size(theme::font(13.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme::text())
        .child(label.into())
}

pub fn muted_text(label: impl Into<SharedString>) -> Div {
    div()
        .text_size(theme::font(11.0))
        .text_color(theme::muted())
        .child(label.into())
}

pub fn divider() -> Div {
    div().h(px(1.0)).w_full().bg(theme::hairline())
}

pub fn card() -> Div {
    div()
        .flex()
        .flex_col()
        .rounded(px(theme::RADIUS))
        .border_1()
        .border_color(theme::hairline())
        .bg(rgb(theme::SURFACE))
}

pub fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    const TB: f64 = GB * 1024.0;
    let value = bytes as f64;
    if value >= TB {
        format!("{:.1} TB", value / TB)
    } else if value >= GB {
        format!("{:.1} GB", value / GB)
    } else if value >= MB {
        format!("{:.1} MB", value / MB)
    } else if value >= KB {
        format!("{:.1} KB", value / KB)
    } else {
        format!("{bytes} B")
    }
}

pub fn format_duration(seconds: f64) -> String {
    let total = seconds.max(0.0).round() as u64;
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let secs = total % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{secs:02}")
    } else {
        format!("{minutes}:{secs:02}")
    }
}

pub fn format_elapsed(started_ms: Option<u64>, finished_ms: Option<u64>) -> String {
    let (Some(started), Some(finished)) = (started_ms, finished_ms) else {
        return "—".to_owned();
    };
    let seconds = finished.saturating_sub(started) as f64 / 1000.0;
    format_duration(seconds)
}

pub fn format_timestamp(unix_ms: u64) -> String {
    use time::OffsetDateTime;
    let seconds = i64::try_from(unix_ms / 1000).unwrap_or(i64::MAX);
    OffsetDateTime::from_unix_timestamp(seconds).map_or_else(
        |_| "—".to_owned(),
        |datetime| {
            format!(
                "{:04}-{:02}-{:02} {:02}:{:02}",
                datetime.year(),
                u8::from(datetime.month()),
                datetime.day(),
                datetime.hour(),
                datetime.minute()
            )
        },
    )
}
