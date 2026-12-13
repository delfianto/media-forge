//! Settings: external tools, output naming, track language defaults, density,
//! and logging preferences.

use gpui::{
    AnyElement, Context, FontWeight, IntoElement, Styled, Window, div, prelude::*, px, rgb,
};
use media_forge::video::LogLevel;
use media_forge::video::tools::ToolStatus;

use crate::state::{Field, MediaForgeApp};
use crate::views::{card_header, labeled_field, page_header, scroll_body, text_input_ui};
use crate::{theme, widgets};

const AUDIO_CODECS: [(&str, &str, bool); 5] = [
    ("aac", "AAC", false),
    ("libopus", "Opus", false),
    ("libmp3lame", "MP3", false),
    ("ac3", "AC-3 (Dolby Digital)", false),
    ("flac", "FLAC", true),
];

impl MediaForgeApp {
    pub fn settings_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let header = page_header(
            "Settings",
            "Text fields commit on Enter; Save writes settings to disk. FFmpeg and FFprobe are never bundled.",
            div()
                .flex()
                .items_center()
                .gap(theme::dim(8.0))
                .child(
                    widgets::button("save-settings", "Save", widgets::ButtonKind::Primary, true)
                        .on_click(cx.listener(|app, _, _, cx| app.save_settings(cx))),
                )
                .child(
                    widgets::button(
                        "redetect-tools",
                        "Re-detect Tools",
                        widgets::ButtonKind::Outline,
                        !self.tools.detecting,
                    )
                    .on_click(cx.listener(|app, _, _, cx| app.detect_tools(cx))),
                ),
        );

        let left = div()
            .flex_1()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(theme::dim(16.0))
            .child(self.tools_card(window, cx))
            .child(self.naming_card(window, cx))
            .child(self.output_dir_card(window, cx))
            .child(self.audio_codecs_card(cx));
        let right = div()
            .flex_1()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(theme::dim(16.0))
            .child(self.track_languages_card(window, cx))
            .child(self.appearance_card(cx))
            .child(self.language_card())
            .child(self.behavior_card(cx))
            .child(self.logging_card(cx));

        div()
            .size_full()
            .flex()
            .flex_col()
            .child(header)
            .child(scroll_body(
                div()
                    .flex()
                    .gap(theme::dim(24.0))
                    .items_start()
                    .child(left)
                    .child(right),
            ))
            .into_any_element()
    }

    fn tools_card(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let ffmpeg = self.tools.ffmpeg.clone();
        let ffprobe = self.tools.ffprobe.clone();
        widgets::card()
            .child(card_header(
                "Detected External Programs",
                if self.tools.detecting {
                    widgets::muted_text("Detecting…")
                } else {
                    widgets::muted_text("ffmpeg · ffprobe")
                },
            ))
            .child(
                div()
                    .p(theme::dim(16.0))
                    .flex()
                    .flex_col()
                    .gap(theme::dim(16.0))
                    .child(self.tool_row("FFmpeg", ffmpeg.as_ref(), false, window, cx))
                    .child(self.tool_row("FFprobe", ffprobe.as_ref(), true, window, cx)),
            )
            .into_any_element()
    }

    fn tool_row(
        &mut self,
        name: &'static str,
        status: Option<&ToolStatus>,
        ffprobe: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let found = status.is_some_and(|status| status.found);
        let detail = status.map_or_else(
            || "Not checked yet".to_owned(),
            |status| {
                if status.found {
                    let version = status
                        .version
                        .as_deref()
                        .unwrap_or("version unknown")
                        .to_owned();
                    format!(
                        "{}\n{version}",
                        status.path.as_deref().unwrap_or("unknown path")
                    )
                } else {
                    "Not found on PATH".to_owned()
                }
            },
        );
        div()
            .flex()
            .flex_col()
            .gap(theme::dim(8.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme::dim(8.0))
                    .child(div().size(theme::dim(7.0)).rounded_full().bg(if found {
                        rgb(theme::SUCCESS)
                    } else {
                        rgb(theme::ERROR)
                    }))
                    .child(
                        div()
                            .text_size(theme::font(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name),
                    )
                    .child(div().flex_1())
                    .child(
                        widgets::small_button(
                            if ffprobe {
                                "browse-ffprobe"
                            } else {
                                "browse-ffmpeg"
                            },
                            "Browse",
                            widgets::ButtonKind::Ghost,
                            true,
                        )
                        .on_click(cx.listener(move |app, _, _, cx| app.browse_tool(ffprobe, cx))),
                    ),
            )
            .child(
                div()
                    .font_family(theme::MONO_FONT)
                    .text_size(theme::font(9.0))
                    .text_color(theme::faint())
                    .child(detail),
            )
            .child(
                div()
                    .flex()
                    .gap(theme::dim(8.0))
                    .child(div().flex_1().child(text_input_ui(
                        self,
                        if ffprobe {
                            Field::FfprobePath
                        } else {
                            Field::FfmpegPath
                        },
                        window,
                        cx,
                    ))),
            )
            .into_any_element()
    }

    fn naming_card(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let variables = media_forge::video::naming::list_variables();
        let preview = media_forge::video::naming::generate_example_preview(
            &self.config.output_naming_template,
        );
        let mut pre = div().flex().flex_wrap().gap(theme::dim(4.0));
        let mut post = div().flex().flex_wrap().gap(theme::dim(4.0));
        for variable in &variables {
            let name = variable.name.clone();
            let chip = widgets::chip(
                format!("naming-{}", variable.name),
                format!("{{{}}}", variable.name),
                false,
            )
            .on_click(cx.listener(move |app, _, _, cx| {
                app.insert_naming_variable(&name, cx);
            }));
            if variable.post_encode {
                post = post.child(chip);
            } else {
                pre = pre.child(chip);
            }
        }

        widgets::card()
            .child(card_header(
                "Output Naming",
                widgets::small_button(
                    "reset-naming",
                    "Reset",
                    widgets::ButtonKind::Ghost,
                    true,
                )
                .on_click(cx.listener(|app, _, _, cx| app.reset_naming_template(cx))),
            ))
            .child(
                div()
                    .p(theme::dim(16.0))
                    .flex()
                    .flex_col()
                    .gap(theme::dim(12.0))
                    .child(labeled_field(
                        self,
                        Field::NamingTemplate,
                        "Naming template",
                        window,
                        cx,
                    ))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(theme::dim(8.0))
                            .child(widgets::field_label("Preview"))
                            .child(
                                div()
                                    .font_family(theme::MONO_FONT)
                                    .text_size(theme::font(10.5))
                                    .text_color(theme::text())
                                    .child(format!("{preview}.mkv")),
                            ),
                    )
                    .child(widgets::field_label("Pre-encode variables"))
                    .child(pre)
                    .child(widgets::field_label("Post-encode variables"))
                    .child(post)
                    .child(
                        div()
                            .text_size(theme::font(9.0))
                            .text_color(theme::faint())
                            .child("Click a variable to insert it at the caret. Unknown {tokens} are left literal."),
                    ),
            )
            .into_any_element()
    }

    fn output_dir_card(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let has_dir = self.config.default_output_dir.is_some();
        widgets::card()
            .child(card_header(
                "Default Output Directory",
                div()
                    .flex()
                    .items_center()
                    .gap(theme::dim(8.0))
                    .children(has_dir.then(|| {
                        widgets::small_button(
                            "reset-output-dir",
                            "Reset",
                            widgets::ButtonKind::Ghost,
                            true,
                        )
                        .on_click(cx.listener(|app, _, _, cx| app.reset_output_dir(cx)))
                    }))
                    .child(
                        widgets::small_button(
                            "browse-output-dir",
                            "Browse…",
                            widgets::ButtonKind::Outline,
                            true,
                        )
                        .on_click(cx.listener(|app, _, _, cx| app.browse_output_dir(cx))),
                    ),
            ))
            .child(
                div()
                    .p(theme::dim(16.0))
                    .flex()
                    .flex_col()
                    .gap(theme::dim(8.0))
                    .child(labeled_field(
                        self,
                        Field::OutputDir,
                        "Directory",
                        window,
                        cx,
                    ))
                    .child(
                        div()
                            .text_size(theme::font(9.0))
                            .text_color(theme::faint())
                            .child("Leave empty to write each converted file next to its source."),
                    ),
            )
            .into_any_element()
    }

    fn audio_codecs_card(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let mut rows = div().flex().flex_col().gap(theme::dim(8.0));
        for (id, label, lossless) in AUDIO_CODECS {
            let enabled = !self
                .config
                .disabled_audio_codecs
                .iter()
                .any(|codec| codec == id);
            rows = rows.child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme::dim(12.0))
                    .child(
                        widgets::toggle(format!("audio-codec-{id}"), enabled, true).on_click(
                            cx.listener(move |app, _, _, cx| {
                                app.toggle_audio_codec(id, !enabled, cx);
                            }),
                        ),
                    )
                    .child(
                        div()
                            .text_size(theme::font(11.0))
                            .text_color(theme::text())
                            .child(label),
                    )
                    .children(lossless.then(|| widgets::neutral_pill("lossless"))),
            );
        }
        widgets::card()
            .child(card_header(
                "Audio Encoders",
                widgets::muted_text("unchecked are hidden"),
            ))
            .child(
                div()
                    .p(theme::dim(16.0))
                    .flex()
                    .flex_col()
                    .gap(theme::dim(12.0))
                    .child(rows)
                    .child(
                        div()
                            .text_size(theme::font(9.0))
                            .text_color(theme::faint())
                            .child("Unchecked codecs are hidden from the audio-conversion pickers unless already selected."),
                    ),
            )
            .into_any_element()
    }

    fn track_languages_card(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        widgets::card()
            .child(card_header(
                "Default Track Languages",
                widgets::muted_text("empty keeps all"),
            ))
            .child(
                div()
                    .p(theme::dim(16.0))
                    .flex()
                    .flex_col()
                    .gap(theme::dim(12.0))
                    .child(labeled_field(
                        self,
                        Field::AudioLangs,
                        "Audio languages",
                        window,
                        cx,
                    ))
                    .child(labeled_field(
                        self,
                        Field::SubtitleLangs,
                        "Subtitle languages",
                        window,
                        cx,
                    ))
                    .child(
                        div()
                            .text_size(theme::font(9.0))
                            .text_color(theme::faint())
                            .child("Comma-separated ISO-639 codes (eng, jpn). If none match, the source's default track is kept."),
                    ),
            )
            .into_any_element()
    }

    fn appearance_card(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let compact = self.compact();
        widgets::card()
            .child(card_header("Appearance", widgets::muted_text("dark only")))
            .child(
                div()
                    .p(theme::dim(16.0))
                    .flex()
                    .flex_col()
                    .gap(theme::dim(8.0))
                    .child(widgets::field_label("UI density"))
                    .child(
                        div()
                            .flex()
                            .gap(theme::dim(4.0))
                            .child(
                                widgets::segment("density-comfortable", "Comfortable", !compact)
                                    .on_click(cx.listener(|app, _, _, cx| {
                                        app.set_density(false, cx);
                                    })),
                            )
                            .child(
                                widgets::segment("density-compact", "Compact", compact).on_click(
                                    cx.listener(|app, _, _, cx| app.set_density(true, cx)),
                                ),
                            ),
                    )
                    .child(widgets::field_label("UI scale"))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(theme::dim(4.0))
                            .children([1.0_f32, 1.15, 1.25, 1.4, 1.6].into_iter().map(
                                |scale| {
                                    let label = format!("{:.0}%", scale * 100.0);
                                    let active = (self.config.ui_scale - scale).abs() < 0.01;
                                    widgets::chip(
                                        format!("ui-scale-{label}"),
                                        label,
                                        active,
                                    )
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        app.set_ui_scale(scale, cx);
                                    }))
                                },
                            )),
                    )
                    .child(
                        div()
                            .text_size(theme::font(9.0))
                            .text_color(theme::faint())
                            .child("Compact reduces list row padding. UI scale changes fonts and controls app-wide."),
                    ),
            )
            .into_any_element()
    }

    fn language_card(&self) -> AnyElement {
        widgets::card()
            .child(card_header(
                "Language",
                widgets::neutral_pill("English"),
            ))
            .child(
                div()
                    .p(theme::dim(16.0))
                    .text_size(theme::font(10.0))
                    .text_color(theme::muted())
                    .child("The OrangeLoaf translation catalogs (en/es/fr/de/ja) are not wired into the native UI yet. English is the only rendered locale."),
            )
            .into_any_element()
    }

    fn behavior_card(&mut self, cx: &mut Context<Self>) -> AnyElement {
        widgets::card()
            .child(card_header(
                "Behavior",
                widgets::muted_text("no network calls"),
            ))
            .child(
                div()
                    .p(theme::dim(16.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(theme::font(11.0))
                            .text_color(theme::text())
                            .child("Check for updates automatically"),
                    )
                    .child(
                        widgets::toggle("check-updates", self.config.check_for_updates, true)
                            .on_click(cx.listener(|app, _, _, cx| app.toggle_check_updates(cx))),
                    ),
            )
            .into_any_element()
    }

    fn logging_card(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let current = self.config.log_level;
        let mut chips = div().flex().flex_wrap().gap(theme::dim(4.0));
        for (level, label) in [
            (LogLevel::Error, "Error"),
            (LogLevel::Warn, "Warn"),
            (LogLevel::Info, "Info"),
            (LogLevel::Debug, "Debug"),
            (LogLevel::Trace, "Trace"),
        ] {
            chips = chips.child(
                widgets::chip(format!("log-{label}"), label, level == current)
                    .on_click(cx.listener(move |app, _, _, cx| app.set_log_level(level, cx))),
            );
        }
        widgets::card()
            .child(card_header(
                "Logging",
                widgets::muted_text("queue log verbosity"),
            ))
            .child(
                div()
                    .p(theme::dim(16.0))
                    .flex()
                    .flex_col()
                    .gap(theme::dim(8.0))
                    .child(chips),
            )
            .into_any_element()
    }
}
