//! Profiles screen: reusable encoder + filter presets and their audio rules.

use gpui::{AnyElement, Context, FontWeight, IntoElement, Styled, Window, div, prelude::*};
use media_forge::video::profiles::{AudioRule, MatchItem, MatchType};

use crate::state::{Field, MediaForgeApp};
use crate::views::{empty_state, page_header, scroll_body, text_input_ui};
use crate::{theme, widgets};

impl MediaForgeApp {
    pub fn profiles_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let count = self.profiles.profiles.len();
        let header = page_header(
            "Profiles",
            format!(
                "{} saved preset{}",
                count,
                if count == 1 { "" } else { "s" }
            ),
            div()
                .flex()
                .items_center()
                .gap(theme::dim(8.0))
                .child(div().w(theme::dim(200.0)).child(text_input_ui(
                    self,
                    Field::ProfileName,
                    window,
                    cx,
                )))
                .child(
                    widgets::button(
                        "new-profile",
                        "Save Current",
                        widgets::ButtonKind::Primary,
                        true,
                    )
                    .on_click(cx.listener(|app, _, _, cx| app.save_current_profile(cx))),
                ),
        );

        let body = if self.profiles.profiles.is_empty() {
            empty_state(
                "❖",
                "No profiles yet",
                "Configure the Convert screen the way you want, then save it as a profile.",
            )
            .into_any_element()
        } else {
            let profiles = self.profiles.profiles.clone();
            let mut list = div().flex().flex_col().gap(theme::dim(8.0));
            for profile in profiles {
                list = list.child(self.profile_row(&profile, cx));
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

    fn profile_row(
        &self,
        profile: &media_forge::video::profiles::Profile,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = profile.id.clone();
        let expanded = self.profile_expanded.contains(&id);
        let summary = media_forge::video::ops::settings_summary(&profile.settings);
        let encoder = profile.settings.display_label().to_owned();
        let rule_count = profile.audio_rules.len();

        let header = div()
            .flex()
            .items_center()
            .gap(theme::dim(8.0))
            .child(
                div()
                    .id(format!("profile-expand-{id}"))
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
                        move |app, _, _, cx| app.toggle_profile_expanded(&id, cx)
                    })),
            )
            .child(
                div()
                    .max_w(theme::dim(260.0))
                    .truncate()
                    .text_size(theme::font(12.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(profile.name.clone()),
            )
            .child(widgets::neutral_pill(encoder))
            .child(
                div()
                    .text_size(theme::font(9.5))
                    .text_color(theme::faint())
                    .child(summary.clone()),
            )
            .children((rule_count > 0).then(|| {
                widgets::neutral_pill(format!(
                    "{rule_count} audio rule{}",
                    if rule_count == 1 { "" } else { "s" }
                ))
            }))
            .child(div().flex_1())
            .child(
                widgets::small_button(
                    format!("profile-apply-{id}"),
                    "Apply",
                    widgets::ButtonKind::Outline,
                    true,
                )
                .on_click(cx.listener({
                    let id = id.clone();
                    move |app, _, _, cx| app.apply_profile(&id, cx)
                })),
            )
            .child(
                widgets::icon_button(format!("profile-duplicate-{id}"), "⧉", true).on_click(
                    cx.listener({
                        let id = id.clone();
                        move |app, _, _, cx| app.duplicate_profile(&id, cx)
                    }),
                ),
            )
            .child(
                widgets::icon_button(format!("profile-delete-{id}"), "✕", true)
                    .on_click(cx.listener(move |app, _, _, cx| app.delete_profile(&id, cx))),
            );

        let mut card = widgets::card()
            .px(theme::dim(16.0))
            .py(theme::dim(12.0))
            .flex()
            .flex_col()
            .gap(theme::dim(8.0))
            .child(header);

        if expanded {
            let filters = profile
                .filters
                .render()
                .unwrap_or_else(|| "No filters".to_owned());
            card = card
                .child(widgets::divider())
                .child(
                    div()
                        .flex()
                        .gap(theme::dim(24.0))
                        .child(crate::views::stat(
                            "Encoder",
                            profile.settings.display_label().to_owned(),
                        ))
                        .child(crate::views::stat("Quality", summary.clone()))
                        .child(crate::views::stat("Filters", filters)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(theme::dim(4.0))
                        .child(widgets::field_label("Audio rules"))
                        .children(if profile.audio_rules.is_empty() {
                            Some(widgets::muted_text(
                                "No rules — every track is kept and copied.",
                            ))
                        } else {
                            None
                        })
                        .children(profile.audio_rules.iter().map(|rule| {
                            div()
                                .font_family(theme::MONO_FONT)
                                .text_size(theme::font(9.5))
                                .text_color(theme::muted())
                                .child(rule_summary(rule))
                        }))
                        .child(
                            div()
                                .text_size(theme::font(9.0))
                                .text_color(theme::faint())
                                .child("Rule editing is not ported yet; rules created in OrangeLoaf are preserved and applied."),
                        ),
                );
        }

        card.into_any_element()
    }
}

fn rule_summary(rule: &AudioRule) -> String {
    let item = match rule.match_item {
        MatchItem::All => "all tracks".to_owned(),
        MatchItem::Language => format!("language = {}", rule.match_input),
        MatchItem::Channels => format!("channels = {}", rule.match_input),
    };
    let kind = match rule.match_type {
        MatchType::All => "every match",
        MatchType::First => "first match",
    };
    let action = match &rule.action {
        media_forge::video::AudioAction::Copy => "copy".to_owned(),
        media_forge::video::AudioAction::Convert {
            codec,
            quality,
            downmix,
        } => format!(
            "convert to {codec} q{quality}{}",
            downmix.map_or_else(String::new, |channels| format!(" · {channels} ch"))
        ),
    };
    format!("{item} · {kind} → {action}")
}
