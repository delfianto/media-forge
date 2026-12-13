//! History screen: finished jobs, settings summaries, thumbnails, and
//! one-click re-apply.

use gpui::{
    AnyElement, Context, FontWeight, IntoElement, ObjectFit, Styled, Window, div, img, prelude::*,
    px, rgb,
};
use media_forge::video::{HistoryEntry, HistoryStatus};

use crate::state::MediaForgeApp;
use crate::views::{empty_state, page_header, scroll_body};
use crate::{theme, widgets};

impl MediaForgeApp {
    pub fn history_view(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let count = self.history.entries.len();
        let header = page_header(
            "History",
            format!("{} entr{}", count, if count == 1 { "y" } else { "ies" }),
            widgets::button(
                "clear-history",
                "Clear All",
                widgets::ButtonKind::Ghost,
                !self.history.entries.is_empty(),
            )
            .on_click(cx.listener(|app, _, _, cx| app.clear_history(cx))),
        );

        let body = if self.history.entries.is_empty() {
            empty_state(
                "◷",
                "History",
                "Finished jobs land here — encode something from Convert or the Queue to get started.",
            )
            .into_any_element()
        } else {
            let mut list = div().flex().flex_col().gap(theme::dim(8.0));
            let entries: Vec<HistoryEntry> = self.history.entries.clone();
            for entry in entries {
                list = list.child(self.history_row(&entry, cx));
            }
            list.into_any_element()
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .child(header)
            .child(scroll_body(body))
            .into_any_element()
    }

    fn history_row(&self, entry: &HistoryEntry, cx: &mut Context<Self>) -> AnyElement {
        let id = entry.id.clone();
        let (status_color, status_glyph) = match &entry.status {
            HistoryStatus::Completed => (rgb(theme::SUCCESS), "✓"),
            HistoryStatus::Failed { .. } => (rgb(theme::ERROR), "✕"),
        };
        let summary = media_forge::video::ops::settings_summary(&entry.settings);
        let encoder = entry.settings.display_label().to_owned();
        let source_name = entry
            .source
            .rsplit('/')
            .next()
            .unwrap_or(entry.source.as_str())
            .to_owned();

        let thumbnail = self.history_images.get(&entry.id).cloned();
        let expanded = self.history_expanded.contains(&entry.id);
        let main_row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(theme::dim(12.0))
            .child(
                div()
                    .id(format!("history-expand-{id}"))
                    .size(theme::dim(20.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .text_size(theme::font(9.0))
                    .text_color(theme::faint())
                    .child(if expanded { "▾" } else { "▸" })
                    .on_click(cx.listener({
                        let id = id.clone();
                        move |app, _, _, cx| app.toggle_history_expanded(&id, cx)
                    })),
            )
            .child(
                div()
                    .w(theme::dim(78.0))
                    .h(theme::dim(44.0))
                    .flex_shrink_0()
                    .overflow_hidden()
                    .rounded_md()
                    .bg(gpui::rgba(0x0b0c0eff))
                    .flex()
                    .items_center()
                    .justify_center()
                    .children(
                        thumbnail.map(|image| img(image).size_full().object_fit(ObjectFit::Cover)),
                    )
                    .children(if self.history_images.contains_key(&entry.id) {
                        None
                    } else {
                        Some(
                            div()
                                .text_size(theme::font(14.0))
                                .text_color(theme::faint())
                                .child("▶"),
                        )
                    }),
            )
            .child(
                div()
                    .text_size(theme::font(11.0))
                    .text_color(status_color)
                    .child(status_glyph),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(1.0))
                    .min_w(px(0.0))
                    .flex_1()
                    .child(
                        div()
                            .text_size(theme::font(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .truncate()
                            .child(source_name),
                    )
                    .child(
                        div()
                            .text_size(theme::font(9.5))
                            .text_color(theme::faint())
                            .truncate()
                            .child(format!("{summary} · {}", entry.output)),
                    ),
            )
            .child(widgets::neutral_pill(encoder))
            .child(
                div()
                    .font_family(theme::MONO_FONT)
                    .text_size(theme::font(9.0))
                    .text_color(theme::faint())
                    .child(widgets::format_timestamp(entry.completed_at_unix_ms)),
            )
            .child(
                widgets::small_button(
                    format!("history-apply-{id}"),
                    "Apply",
                    widgets::ButtonKind::Outline,
                    true,
                )
                .on_click(cx.listener({
                    let id = id.clone();
                    move |app, _, _, cx| app.apply_history(&id, cx)
                })),
            )
            .child(
                widgets::icon_button(format!("history-delete-{id}"), "✕", true)
                    .on_click(cx.listener(move |app, _, _, cx| app.delete_history(&id, cx))),
            );

        let mut row = widgets::card()
            .px(theme::dim(16.0))
            .py(theme::dim(12.0))
            .flex()
            .flex_col()
            .gap(theme::dim(4.0))
            .child(main_row);
        if expanded {
            row = row
                .child(widgets::divider())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .font_family(theme::MONO_FONT)
                        .text_size(theme::font(9.0))
                        .text_color(theme::faint())
                        .child(format!("Source: {}", entry.source))
                        .child(format!("Output: {}", entry.output)),
                )
                .child(
                    div()
                        .font_family(theme::MONO_FONT)
                        .text_size(theme::font(9.0))
                        .text_color(theme::muted())
                        .child(format!(
                            "Filters: {}",
                            entry.filters.render().unwrap_or_else(|| "none".to_owned())
                        )),
                );
        }
        if let HistoryStatus::Failed { message } = &entry.status {
            row = row.child(
                div()
                    .font_family(theme::MONO_FONT)
                    .text_size(theme::font(9.0))
                    .text_color(rgb(theme::ERROR))
                    .truncate()
                    .child(message.lines().next().unwrap_or(message).to_owned()),
            );
        }
        row.into_any_element()
    }
}
