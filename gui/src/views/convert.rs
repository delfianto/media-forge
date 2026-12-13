//! Convert screen: source preview, transform strip, encoder settings, track
//! selection, filters, and command preview.

use gpui::{
    AnyElement, Context, FontWeight, IntoElement, ObjectFit, Styled, Window, div, img, prelude::*,
    px, rgb,
};
use media_forge::video::encoders::svt_av1::SvtAv1Settings;
use media_forge::video::encoders::videotoolbox::{
    H264VideoToolboxSettings, HevcVideoToolboxSettings,
};
use media_forge::video::encoders::x264::X264Settings;
use media_forge::video::encoders::x265::X265Settings;
use media_forge::video::{AudioAction, EncoderKind};

use crate::state::{Field, MediaForgeApp};
use crate::views::{card_header, labeled_field, stat, text_input_ui, two_column};
use crate::worker::RunTarget;
use crate::{theme, widgets};

const PRESETS: [&str; 10] = [
    "ultrafast",
    "superfast",
    "veryfast",
    "faster",
    "fast",
    "medium",
    "slow",
    "slower",
    "veryslow",
    "placebo",
];

const TUNES: [(&str, &str); 5] = [
    ("", "Default"),
    ("film", "Film"),
    ("grain", "Grain"),
    ("animation", "Animation"),
    ("fastdecode", "Fast Decode"),
];

const AUDIO_CODECS: [(&str, &str); 5] = [
    ("aac", "AAC"),
    ("libopus", "Opus"),
    ("libmp3lame", "MP3"),
    ("ac3", "AC-3"),
    ("flac", "FLAC"),
];

impl MediaForgeApp {
    pub fn convert_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let header = self.convert_header(cx);
        let status_band = self.encode_status_band(cx);
        let left = self.convert_left(window, cx);
        let right = self.convert_right(window, cx);
        div()
            .size_full()
            .flex()
            .flex_col()
            .min_h(px(0.0))
            .child(header)
            .children(status_band)
            .child(
                div()
                    .id("convert-scroll")
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_y_scroll()
                    .p(theme::dim(24.0))
                    .child(two_column(left, right)),
            )
            .into_any_element()
    }

    fn convert_header(&self, cx: &mut Context<Self>) -> AnyElement {
        let source_block = if let Some(path) = &self.source.path {
            let name = path.rsplit('/').next().unwrap_or(path.as_str()).to_owned();
            div()
                .flex()
                .items_center()
                .gap(theme::dim(12.0))
                .min_w(px(0.0))
                .child(
                    div()
                        .text_size(theme::font(16.0))
                        .text_color(theme::muted())
                        .child("▶"),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.0))
                        .min_w(px(0.0))
                        .child(
                            div()
                                .text_size(theme::font(12.5))
                                .font_weight(FontWeight::MEDIUM)
                                .truncate()
                                .child(name),
                        )
                        .child(
                            div()
                                .font_family(theme::MONO_FONT)
                                .text_size(theme::font(9.0))
                                .text_color(theme::faint())
                                .truncate()
                                .child(path.clone()),
                        ),
                )
                .into_any_element()
        } else {
            div()
                .text_size(theme::font(12.0))
                .text_color(theme::muted())
                .child("No source selected")
                .into_any_element()
        };

        let change = widgets::button(
            "change-source",
            "Browse source",
            widgets::ButtonKind::Ghost,
            true,
        )
        .on_click(cx.listener(|app, _, _, cx| app.browse_source(cx)));

        let running = self.active.is_some();
        let can_convert = self.source.info.is_some() && !running;
        let add_to_queue = widgets::button(
            "add-to-queue",
            "Add to Queue",
            widgets::ButtonKind::Ghost,
            self.source.info.is_some(),
        )
        .on_click(cx.listener(|app, _, _, cx| app.enqueue_current(cx)));

        let action = if running {
            widgets::button(
                "cancel-run",
                "Cancel encode",
                widgets::ButtonKind::Danger,
                true,
            )
            .on_click(cx.listener(|app, _, _, cx| app.cancel_active(cx)))
            .into_any_element()
        } else {
            widgets::button(
                "convert-start",
                "Convert",
                widgets::ButtonKind::Primary,
                can_convert,
            )
            .on_click(cx.listener(|app, _, _, cx| app.start_direct(cx)))
            .into_any_element()
        };

        div()
            .h(theme::dim(62.0))
            .flex_shrink_0()
            .px(theme::dim(24.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(theme::dim(16.0))
            .border_b_1()
            .border_color(theme::hairline())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme::dim(16.0))
                    .min_w(px(0.0))
                    .child(source_block)
                    .child(change),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme::dim(8.0))
                    .flex_shrink_0()
                    .child(add_to_queue)
                    .child(action),
            )
            .into_any_element()
    }

    fn encode_status_band(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if let Some(active) = &self.active {
            let progress = match &active.target {
                RunTarget::Direct => self.direct.progress.clone(),
                RunTarget::Job(id) => self.queue_progress.get(id).cloned(),
            };
            let percent = progress.as_ref().and_then(|progress| progress.percent);
            let speed = progress.as_ref().and_then(|progress| progress.speed);
            let name = active
                .source
                .rsplit('/')
                .next()
                .unwrap_or(active.source.as_str())
                .to_owned();
            return Some(
                div()
                    .flex_shrink_0()
                    .border_b_1()
                    .border_color(theme::hairline())
                    .px(theme::dim(24.0))
                    .py(theme::dim(12.0))
                    .flex()
                    .items_center()
                    .gap(theme::dim(16.0))
                    .child(
                        div()
                            .text_size(theme::font(11.0))
                            .text_color(theme::muted())
                            .child(format!("Encoding {name}")),
                    )
                    .child(
                        div()
                            .flex_1()
                            .child(widgets::progress_bar(percent.map(|value| value as f32))),
                    )
                    .child(
                        div()
                            .w(theme::dim(160.0))
                            .text_right()
                            .font_family(theme::MONO_FONT)
                            .text_size(theme::font(10.5))
                            .text_color(theme::muted())
                            .child(match (percent, speed) {
                                (Some(percent), Some(speed)) => {
                                    format!("{percent:.0}% · {speed:.1}x")
                                }
                                (Some(percent), None) => format!("{percent:.0}%"),
                                _ => "starting…".to_owned(),
                            }),
                    )
                    .child(
                        widgets::small_button(
                            "cancel-band",
                            "Cancel",
                            widgets::ButtonKind::Danger,
                            true,
                        )
                        .on_click(cx.listener(|app, _, _, cx| app.cancel_active(cx))),
                    )
                    .into_any_element(),
            );
        }
        match &self.direct.status {
            Some(media_forge::video::EncodeStatus::Completed) => Some(
                div()
                    .flex_shrink_0()
                    .px(theme::dim(24.0))
                    .py(theme::dim(8.0))
                    .border_b_1()
                    .border_color(theme::hairline())
                    .text_size(theme::font(11.0))
                    .text_color(rgb(theme::SUCCESS))
                    .child("Encode complete.")
                    .into_any_element(),
            ),
            Some(media_forge::video::EncodeStatus::Cancelled) => Some(
                div()
                    .flex_shrink_0()
                    .px(theme::dim(24.0))
                    .py(theme::dim(8.0))
                    .border_b_1()
                    .border_color(theme::hairline())
                    .text_size(theme::font(11.0))
                    .text_color(theme::muted())
                    .child("Encode cancelled.")
                    .into_any_element(),
            ),
            Some(media_forge::video::EncodeStatus::Failed { message }) => Some(
                div()
                    .id("convert-error-log")
                    .flex_shrink_0()
                    .px(theme::dim(24.0))
                    .py(theme::dim(8.0))
                    .border_b_1()
                    .border_color(theme::hairline())
                    .font_family(theme::MONO_FONT)
                    .text_size(theme::font(10.0))
                    .text_color(rgb(theme::ERROR))
                    .max_h(theme::dim(130.0))
                    .overflow_y_scroll()
                    .child(message.clone())
                    .into_any_element(),
            ),
            _ => None,
        }
    }

    fn convert_left(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let source_card = self.source_card(window, cx);
        let preview = self.preview_card(cx);
        let strip = self.transform_strip(window, cx);
        let info = self.source_info_card();
        let output = self.output_card();
        div()
            .flex()
            .flex_col()
            .gap(theme::dim(16.0))
            .child(source_card)
            .child(preview)
            .child(strip)
            .child(info)
            .child(output)
            .into_any_element()
    }

    fn source_card(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        widgets::card()
            .px(theme::dim(16.0))
            .py(theme::dim(12.0))
            .flex()
            .flex_col()
            .gap(theme::dim(8.0))
            .child(widgets::field_label("Source video"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme::dim(8.0))
                    .child(
                        div()
                            .flex_1()
                            .child(text_input_ui(self, Field::Source, window, cx)),
                    )
                    .child(
                        widgets::button(
                            "source-browse",
                            "Browse…",
                            widgets::ButtonKind::Outline,
                            true,
                        )
                        .on_click(cx.listener(|app, _, _, cx| app.browse_source(cx))),
                    )
                    .child(
                        widgets::button("source-load", "Load", widgets::ButtonKind::Primary, true)
                            .on_click(cx.listener(|app, _, _, cx| app.load_source_field(cx))),
                    ),
            )
            .child(
                div()
                    .text_size(theme::font(9.0))
                    .text_color(theme::faint())
                    .child("Paste a path and press Enter, or browse for a file."),
            )
            .into_any_element()
    }

    fn preview_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut frame = div()
            .relative()
            .h(theme::dim(320.0))
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .bg(rgb(0x000000));

        if let Some(thumbnail) = &self.source.thumbnail {
            frame = frame.child(
                img(thumbnail.clone())
                    .h_full()
                    .w_full()
                    .object_fit(ObjectFit::Contain),
            );
        } else if self.source.probing {
            frame = frame.child(
                div()
                    .text_size(theme::font(12.0))
                    .text_color(theme::muted())
                    .child("Probing source…"),
            );
        } else {
            frame = frame.child(
                div()
                    .text_size(theme::font(12.0))
                    .text_color(theme::muted())
                    .child(if self.source.path.is_some() {
                        "Preview not available yet"
                    } else {
                        "Choose a source to get started"
                    }),
            );
        }

        if let Some(info) = &self.source.info {
            let mut hud = div()
                .absolute()
                .top(px(12.0))
                .left(px(12.0))
                .flex()
                .items_center()
                .gap(theme::dim(4.0))
                .child(widgets::neutral_pill(format!(
                    "{} × {}",
                    info.width, info.height
                )))
                .child(widgets::neutral_pill(info.codec_name.to_uppercase()))
                .child(widgets::neutral_pill(format!("{}-bit", info.bit_depth)));
            if info.hdr10.is_some() {
                hud = hud.child(widgets::pill(
                    "HDR10",
                    rgb(theme::WARNING),
                    theme::warning_soft(),
                ));
            }
            frame = frame.child(hud);
        }
        if self.source.thumbnail_pending {
            frame = frame.child(
                div()
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0))
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(gpui::rgba(0x00000099))
                    .text_size(theme::font(11.0))
                    .text_color(theme::muted())
                    .child("Loading frame…"),
            );
        }

        let duration = self
            .source
            .info
            .as_ref()
            .map_or(0.0, |info| info.duration_secs);
        let scrub = self.source.info.as_ref().map(|_| {
            div()
                .flex()
                .items_center()
                .gap(theme::dim(12.0))
                .px(theme::dim(16.0))
                .py(theme::dim(12.0))
                .border_t_1()
                .border_color(theme::hairline())
                .child(
                    widgets::small_button("seek-back", "−5s", widgets::ButtonKind::Outline, true)
                        .on_click(cx.listener(|app, _, _, cx| app.seek_by(-5.0, cx))),
                )
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(theme::dim(4.0))
                        .child(widgets::progress_bar(Some(if duration > 0.0 {
                            (self.source.scrub / duration * 100.0) as f32
                        } else {
                            0.0
                        })))
                        .child(
                            div()
                                .flex()
                                .justify_between()
                                .font_family(theme::MONO_FONT)
                                .text_size(theme::font(9.5))
                                .text_color(theme::faint())
                                .child(widgets::format_duration(self.source.scrub))
                                .child(widgets::format_duration(duration)),
                        ),
                )
                .child(
                    widgets::small_button(
                        "seek-forward",
                        "+5s",
                        widgets::ButtonKind::Outline,
                        true,
                    )
                    .on_click(cx.listener(|app, _, _, cx| app.seek_by(5.0, cx))),
                )
                .child(
                    widgets::small_button(
                        "refresh-frame",
                        "Refresh",
                        widgets::ButtonKind::Ghost,
                        true,
                    )
                    .on_click(cx.listener(|app, _, _, cx| app.refresh_thumbnail(cx))),
                )
                .into_any_element()
        });

        widgets::card()
            .overflow_hidden()
            .child(frame)
            .children(scrub)
            .into_any_element()
    }

    fn transform_strip(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let resolution = {
            let mut chips = div().flex().flex_wrap().gap(theme::dim(4.0));
            let options = [
                ("Auto", None, None),
                ("2160p", Some(3840), Some(2160)),
                ("1440p", Some(2560), Some(1440)),
                ("1080p", Some(1920), Some(1080)),
                ("720p", Some(1280), Some(720)),
                ("480p", Some(854), Some(480)),
            ];
            for (label, width, height) in options {
                let active =
                    self.filters.scale_width == width && self.filters.scale_height == height;
                chips = chips.child(
                    widgets::chip(format!("scale-{label}"), label, active).on_click(
                        cx.listener(move |app, _, _, cx| app.set_scale(width, height, cx)),
                    ),
                );
            }
            let custom_active = self
                .filters
                .scale_width
                .is_some_and(|width| ![3840, 2560, 1920, 1280, 854].contains(&width));
            chips = chips.child(
                widgets::chip("scale-custom", "Custom", custom_active).on_click(cx.listener(
                    |app, _, _, cx| {
                        app.set_scale(Some(1280), Some(720), cx);
                    },
                )),
            );
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(theme::dim(8.0))
                .child(widgets::field_label("Resolution"))
                .child(chips)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(theme::dim(8.0))
                        .child(div().flex_1().child(labeled_field(
                            self,
                            Field::ScaleWidth,
                            "W",
                            window,
                            cx,
                        )))
                        .child(div().flex_1().child(labeled_field(
                            self,
                            Field::ScaleHeight,
                            "H",
                            window,
                            cx,
                        ))),
                )
                .into_any_element()
        };

        let rotation = div()
            .flex_1()
            .flex()
            .flex_col()
            .gap(theme::dim(8.0))
            .child(widgets::field_label("Rotate"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(theme::dim(40.0))
                    .rounded_md()
                    .border_1()
                    .border_color(theme::hairline())
                    .overflow_hidden()
                    .child(
                        div()
                            .id("rotate-ccw")
                            .flex_1()
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|style| style.bg(gpui::rgba(0xffffff10)))
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.set_rotate((app.filters.rotate_degrees + 270) % 360, cx);
                            }))
                            .child("⟲"),
                    )
                    .child(
                        div()
                            .w(theme::dim(62.0))
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .border_l_1()
                            .border_r_1()
                            .border_color(theme::hairline())
                            .font_family(theme::MONO_FONT)
                            .text_size(theme::font(11.0))
                            .child(format!("{}°", self.filters.rotate_degrees)),
                    )
                    .child(
                        div()
                            .id("rotate-cw")
                            .flex_1()
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|style| style.bg(gpui::rgba(0xffffff10)))
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.set_rotate((app.filters.rotate_degrees + 90) % 360, cx);
                            }))
                            .child("⟳"),
                    ),
            )
            .into_any_element();

        let flip = {
            let options = [
                ("None", false, false),
                ("H", true, false),
                ("V", false, true),
                ("Both", true, true),
            ];
            let mut chips = div().flex().flex_wrap().gap(theme::dim(4.0));
            for (label, horizontal, vertical) in options {
                let active = self.filters.horizontal_flip == horizontal
                    && self.filters.vertical_flip == vertical;
                chips = chips.child(
                    widgets::chip(format!("flip-{label}"), label, active).on_click(
                        cx.listener(move |app, _, _, cx| app.set_flip(horizontal, vertical, cx)),
                    ),
                );
            }
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(theme::dim(8.0))
                .child(widgets::field_label("Flip"))
                .child(chips)
                .into_any_element()
        };

        let crop_enabled = self.filters.crop.is_some();
        let crop = div()
            .flex_1()
            .flex()
            .flex_col()
            .gap(theme::dim(8.0))
            .child(widgets::field_label("Crop"))
            .child(
                widgets::button(
                    "crop-toggle",
                    if crop_enabled {
                        "Clear crop"
                    } else {
                        "Open crop"
                    },
                    if crop_enabled {
                        widgets::ButtonKind::Primary
                    } else {
                        widgets::ButtonKind::Outline
                    },
                    self.source.info.is_some(),
                )
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.set_crop_enabled(app.filters.crop.is_none(), cx);
                })),
            )
            .into_any_element();

        div()
            .flex()
            .gap(theme::dim(16.0))
            .items_start()
            .child(resolution)
            .child(rotation)
            .child(flip)
            .child(crop)
            .into_any_element()
    }

    fn source_info_card(&self) -> AnyElement {
        let Some(info) = &self.source.info else {
            return div().into_any_element();
        };
        widgets::card()
            .p(theme::dim(16.0))
            .flex()
            .flex_col()
            .gap(theme::dim(12.0))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(theme::dim(24.0))
                    .child(stat(
                        "Resolution",
                        format!("{}×{}", info.width, info.height),
                    ))
                    .child(stat("Codec", info.codec_name.to_uppercase()))
                    .child(stat(
                        "Bitrate",
                        info.bitrate_bps
                            .map_or_else(|| "—".to_owned(), |bps| format!("{} kb/s", bps / 1000)),
                    ))
                    .child(stat(
                        "Frame rate",
                        info.frame_rate
                            .map_or_else(|| "—".to_owned(), |fps| format!("{fps:.3}")),
                    ))
                    .child(stat(
                        "Duration",
                        widgets::format_duration(info.duration_secs),
                    ))
                    .child(stat(
                        "HDR",
                        if info.hdr10.is_some() {
                            "HDR10"
                        } else if info.color_transfer.as_deref() == Some("arib-std-b67") {
                            "HLG"
                        } else {
                            "SDR"
                        },
                    ))
                    .child(stat("Audio", format!("{} tracks", info.audio_tracks.len())))
                    .child(stat(
                        "Subtitles",
                        format!("{} tracks", info.subtitle_tracks.len()),
                    )),
            )
            .into_any_element()
    }

    fn output_card(&self) -> AnyElement {
        let output = self
            .derived_output_path()
            .unwrap_or_else(|| "Choose a source to derive an output path".to_owned());
        widgets::card()
            .px(theme::dim(16.0))
            .py(theme::dim(12.0))
            .flex()
            .flex_col()
            .gap(theme::dim(4.0))
            .child(widgets::field_label("Output"))
            .child(
                div()
                    .font_family(theme::MONO_FONT)
                    .text_size(theme::font(10.5))
                    .text_color(theme::muted())
                    .child(output),
            )
            .child(
                div()
                    .text_size(theme::font(9.5))
                    .text_color(theme::faint())
                    .child(format!("Template: {}", self.config.output_naming_template)),
            )
            .into_any_element()
    }

    fn convert_right(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(theme::dim(16.0))
            .child(self.profiles_card(window, cx))
            .child(self.quality_card(window, cx))
            .child(self.audio_card(window, cx))
            .child(self.subtitles_card(cx))
            .child(self.filters_card(window, cx))
            .child(self.hdr_card())
            .child(self.command_card(cx))
            .into_any_element()
    }

    fn profiles_card(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let mut chips = div().flex().flex_wrap().gap(theme::dim(4.0));
        for profile in &self.profiles.profiles {
            let id = profile.id.clone();
            chips = chips.child(
                widgets::chip(
                    format!("apply-profile-{}", profile.id),
                    profile.name.clone(),
                    false,
                )
                .on_click(cx.listener(move |app, _, _, cx| app.apply_profile(&id, cx))),
            );
        }
        widgets::card()
            .child(card_header(
                "Profiles",
                widgets::muted_text(format!("{} saved", self.profiles.profiles.len())),
            ))
            .child(
                div()
                    .p(theme::dim(16.0))
                    .flex()
                    .flex_col()
                    .gap(theme::dim(12.0))
                    .child(if self.profiles.profiles.is_empty() {
                        widgets::muted_text("No profiles yet").into_any_element()
                    } else {
                        chips.into_any_element()
                    })
                    .child(
                        div()
                            .flex()
                            .items_end()
                            .gap(theme::dim(8.0))
                            .child(div().flex_1().child(labeled_field(
                                self,
                                Field::ProfileName,
                                "Save current settings as",
                                window,
                                cx,
                            )))
                            .child(
                                widgets::button(
                                    "save-profile",
                                    "Save",
                                    widgets::ButtonKind::Outline,
                                    true,
                                )
                                .on_click(cx.listener(
                                    |app, _, _, cx| {
                                        app.save_current_profile(cx);
                                    },
                                )),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn quality_card(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let mut body = div()
            .p(theme::dim(16.0))
            .flex()
            .flex_col()
            .gap(theme::dim(16.0))
            .child(self.encoder_picker(cx));

        match &self.settings {
            EncoderKind::X265(settings) => {
                body = body
                    .child(self.preset_picker(settings.preset.clone(), cx))
                    .child(self.tune_picker(settings.tune.clone(), false, cx))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(theme::dim(8.0))
                            .child(widgets::field_label("Bit depth / pixel format"))
                            .child(self.pix_fmt_picker(settings.pix_fmt.clone(), cx)),
                    )
                    .child(self.rate_control(window, cx))
                    .child(self.two_pass_row(settings.two_pass, cx));
            }
            EncoderKind::X264(settings) => {
                body = body
                    .child(self.preset_picker(settings.preset.clone(), cx))
                    .child(self.tune_picker(settings.tune.clone(), true, cx))
                    .child(self.rate_control(window, cx))
                    .child(self.two_pass_row(settings.two_pass, cx));
            }
            EncoderKind::SvtAv1(settings) => {
                body = body
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(widgets::field_label(
                                "SVT-AV1 speed (0 slowest, 13 fastest)",
                            ))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(theme::dim(8.0))
                                    .child(
                                        widgets::icon_button(
                                            "svt-speed-down",
                                            "−",
                                            settings.speed > 0,
                                        )
                                        .on_click(
                                            cx.listener(|app, _, _, cx| {
                                                app.set_svt_speed(-1, cx);
                                            }),
                                        ),
                                    )
                                    .child(
                                        div()
                                            .w(theme::dim(38.0))
                                            .text_center()
                                            .font_family(theme::MONO_FONT)
                                            .text_size(theme::font(12.0))
                                            .child(settings.speed.to_string()),
                                    )
                                    .child(
                                        widgets::icon_button(
                                            "svt-speed-up",
                                            "+",
                                            settings.speed < 13,
                                        )
                                        .on_click(
                                            cx.listener(|app, _, _, cx| {
                                                app.set_svt_speed(1, cx);
                                            }),
                                        ),
                                    ),
                            ),
                    )
                    .child(self.svt_tune_picker(settings.tune.map(|tune| tune.to_string()), cx))
                    .child(self.rate_control(window, cx));
            }
            EncoderKind::H264Videotoolbox(settings) => {
                body = body.child(self.vt_quality_row(settings.quality, window, cx));
            }
            EncoderKind::HevcVideotoolbox(settings) => {
                body = body.child(self.vt_quality_row(settings.quality, window, cx));
            }
        }

        let mut header_right = div().flex().items_center().gap(theme::dim(4.0));
        if let EncoderKind::X265(settings) = &self.settings {
            header_right = header_right.child(widgets::pill(
                if settings.pix_fmt.contains("10") {
                    "10-BIT"
                } else {
                    "8-BIT"
                },
                if settings.pix_fmt.contains("10") {
                    rgb(theme::ACCENT)
                } else {
                    theme::muted()
                },
                if settings.pix_fmt.contains("10") {
                    theme::accent_soft()
                } else {
                    gpui::rgba(0xffffff0a)
                },
            ));
        }
        if matches!(self.settings, EncoderKind::X265(_) | EncoderKind::X264(_)) {
            let on = matches!(
                &self.settings,
                EncoderKind::X265(settings) if settings.two_pass
            ) || matches!(
                &self.settings,
                EncoderKind::X264(settings) if settings.two_pass
            );
            header_right = header_right.child(widgets::pill(
                "2-PASS",
                if on {
                    rgb(theme::ACCENT)
                } else {
                    theme::muted()
                },
                if on {
                    theme::accent_soft()
                } else {
                    gpui::rgba(0xffffff0a)
                },
            ));
        }

        widgets::card()
            .child(card_header("Quality", header_right))
            .child(body)
            .into_any_element()
    }

    fn encoder_picker(&self, cx: &mut Context<Self>) -> AnyElement {
        let options: [(EncoderKind, &str); 5] = [
            (EncoderKind::X265(X265Settings::default()), "HEVC (x265)"),
            (EncoderKind::X264(X264Settings::default()), "AVC (x264)"),
            (
                EncoderKind::SvtAv1(SvtAv1Settings::default()),
                "AV1 (SVT-AV1)",
            ),
            (
                EncoderKind::H264Videotoolbox(H264VideoToolboxSettings::default()),
                "H.264 (VT)",
            ),
            (
                EncoderKind::HevcVideotoolbox(HevcVideoToolboxSettings::default()),
                "HEVC (VT)",
            ),
        ];
        let mut chips = div().flex().flex_wrap().gap(theme::dim(4.0));
        for (kind, label) in options {
            let active = std::mem::discriminant(&kind) == std::mem::discriminant(&self.settings);
            chips = chips.child(
                widgets::chip(format!("encoder-{label}"), label, active).on_click(
                    cx.listener(move |app, _, _, cx| app.select_encoder(kind.clone(), cx)),
                ),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(theme::dim(8.0))
            .child(widgets::field_label("Encoder"))
            .child(chips)
            .into_any_element()
    }

    fn preset_picker(&self, selected: String, cx: &mut Context<Self>) -> AnyElement {
        let mut chips = div().flex().flex_wrap().gap(theme::dim(4.0));
        for preset in PRESETS {
            chips = chips.child(
                widgets::chip(format!("preset-{preset}"), preset, preset == selected)
                    .on_click(cx.listener(move |app, _, _, cx| app.set_preset(preset, cx))),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(theme::dim(8.0))
            .child(widgets::field_label("Preset"))
            .child(chips)
            .into_any_element()
    }

    fn tune_picker(
        &self,
        selected: Option<String>,
        include_film: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut chips = div().flex().flex_wrap().gap(theme::dim(4.0));
        for (value, label) in TUNES {
            if value == "film" && !include_film {
                continue;
            }
            let active = selected.as_deref().unwrap_or("") == value;
            let value_owned = value.to_owned();
            chips = chips.child(
                widgets::chip(format!("tune-{label}"), label, active).on_click(cx.listener(
                    move |app, _, _, cx| {
                        let tune = if value_owned.is_empty() {
                            None
                        } else {
                            Some(value_owned.clone())
                        };
                        app.set_tune(tune, cx);
                    },
                )),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(theme::dim(8.0))
            .child(widgets::field_label("Tune"))
            .child(chips)
            .into_any_element()
    }

    fn pix_fmt_picker(&self, selected: String, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .gap(theme::dim(4.0))
            .child(
                widgets::chip("pixfmt-10", "10-bit yuv420p10le", selected == "yuv420p10le")
                    .on_click(cx.listener(|app, _, _, cx| app.set_pix_fmt("yuv420p10le", cx))),
            )
            .child(
                widgets::chip("pixfmt-8", "8-bit yuv420p", selected == "yuv420p")
                    .on_click(cx.listener(|app, _, _, cx| app.set_pix_fmt("yuv420p", cx))),
            )
            .into_any_element()
    }

    fn rate_control(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let bitrate = bitrate_of(&self.settings);
        let crf_mode = bitrate.is_none();
        let mut row = div().flex().flex_col().gap(theme::dim(12.0)).child(
            div()
                .flex()
                .gap(theme::dim(4.0))
                .child(
                    widgets::segment("mode-crf", "CRF", crf_mode)
                        .on_click(cx.listener(|app, _, _, cx| app.set_bitrate_mode(false, cx))),
                )
                .child(
                    widgets::segment("mode-bitrate", "Bitrate", !crf_mode)
                        .on_click(cx.listener(|app, _, _, cx| app.set_bitrate_mode(true, cx))),
                ),
        );

        if crf_mode {
            row = row.child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme::dim(8.0))
                    .child(
                        widgets::icon_button("crf-down", "−", true)
                            .on_click(cx.listener(|app, _, _, cx| app.step_crf(-1.0, cx))),
                    )
                    .child(div().w(theme::dim(150.0)).child(labeled_field(
                        self,
                        Field::Quantizer,
                        if matches!(self.settings, EncoderKind::SvtAv1(_)) {
                            "CRF (0–63)"
                        } else {
                            "CRF (0–51)"
                        },
                        window,
                        cx,
                    )))
                    .child(
                        widgets::icon_button("crf-up", "+", true)
                            .on_click(cx.listener(|app, _, _, cx| app.step_crf(1.0, cx))),
                    )
                    .child(
                        div()
                            .text_size(theme::font(9.5))
                            .text_color(theme::faint())
                            .child("Lower is better quality"),
                    ),
            );
        } else {
            row = row.child(
                div()
                    .flex()
                    .items_end()
                    .gap(theme::dim(8.0))
                    .child(div().w(theme::dim(150.0)).child(labeled_field(
                        self,
                        Field::Bitrate,
                        "Target bitrate",
                        window,
                        cx,
                    )))
                    .child(widgets::muted_text("kbps")),
            );
        }
        row.into_any_element()
    }

    fn two_pass_row(&self, on: bool, cx: &mut Context<Self>) -> AnyElement {
        let crf_mode = bitrate_of(&self.settings).is_none();
        div()
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme::dim(12.0))
                    .child(
                        div()
                            .text_size(theme::font(11.0))
                            .text_color(if crf_mode {
                                theme::faint()
                            } else {
                                theme::text()
                            })
                            .child("Two-pass encoding"),
                    )
                    .child(
                        widgets::toggle("two-pass-toggle", on, !crf_mode)
                            .on_click(cx.listener(|app, _, _, cx| app.toggle_two_pass(cx))),
                    ),
            )
            .child(
                div()
                    .text_size(theme::font(9.5))
                    .text_color(theme::faint())
                    .child(if crf_mode {
                        "Only applies in bitrate mode"
                    } else {
                        "Longer encode, closer to target"
                    }),
            )
            .into_any_element()
    }

    fn vt_quality_row(
        &self,
        quality: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(theme::dim(8.0))
            .child(widgets::field_label("Quality (higher is better)"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme::dim(8.0))
                    .child(
                        widgets::icon_button("vt-quality-down", "−", true)
                            .on_click(cx.listener(|app, _, _, cx| app.step_vt_quality(-5.0, cx))),
                    )
                    .child(div().w(theme::dim(130.0)).child(labeled_field(
                        self,
                        Field::VtQuality,
                        "0–100",
                        window,
                        cx,
                    )))
                    .child(
                        widgets::icon_button("vt-quality-up", "+", true)
                            .on_click(cx.listener(|app, _, _, cx| app.step_vt_quality(5.0, cx))),
                    )
                    .child(widgets::muted_text(format!("current: {quality:.0}"))),
            )
            .into_any_element()
    }

    fn audio_card(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let mut rows: Vec<AnyElement> = Vec::new();
        if self.audio_tracks.is_empty() {
            rows.push(
                widgets::muted_text(if self.source.path.is_some() {
                    "No audio tracks."
                } else {
                    "Choose a source to see its audio tracks."
                })
                .into_any_element(),
            );
        }
        let count = self.audio_tracks.len();
        for index in 0..count {
            rows.push(self.audio_track_row(index, window, cx));
        }
        widgets::card()
            .child(card_header(
                "Audio",
                widgets::muted_text(format!("{count} tracks")),
            ))
            .child(
                div()
                    .px(theme::dim(16.0))
                    .py(theme::dim(8.0))
                    .flex()
                    .flex_col()
                    .children(rows),
            )
            .into_any_element()
    }

    fn audio_track_row(
        &self,
        index: usize,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(selection) = self.audio_tracks.get(index) else {
            return div().into_any_element();
        };
        let probed = self
            .source
            .info
            .as_ref()
            .and_then(|info| info.audio_tracks.get(index));
        let enabled = selection.enabled;
        let action = selection.action.clone();

        let mut header = div()
            .flex()
            .items_center()
            .gap(theme::dim(8.0))
            .child(
                widgets::toggle(format!("audio-toggle-{index}"), enabled, true)
                    .on_click(cx.listener(move |app, _, _, cx| app.toggle_audio_track(index, cx))),
            )
            .child(
                div()
                    .text_size(theme::font(11.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if enabled {
                        theme::text()
                    } else {
                        theme::faint()
                    })
                    .child(format!("Track {}", index + 1)),
            );
        if let Some(probed) = probed {
            if let Some(language) = &probed.language {
                header = header.child(widgets::neutral_pill(language.to_uppercase()));
            }
            if probed.is_default {
                header = header.child(widgets::neutral_pill("Default"));
            }
            header = header.child(
                div()
                    .text_size(theme::font(9.5))
                    .text_color(theme::faint())
                    .child(format!("{} · {} ch", probed.codec_name, probed.channels)),
            );
            if let Some(title) = &probed.title {
                header = header.child(
                    div()
                        .max_w(theme::dim(180.0))
                        .text_size(theme::font(9.5))
                        .text_color(theme::faint())
                        .truncate()
                        .child(title.clone()),
                );
            }
        }
        header = header.child(div().flex_1()).child(
            div()
                .flex()
                .gap(theme::dim(4.0))
                .child(
                    widgets::segment("audio-copy", "Copy", matches!(action, AudioAction::Copy))
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.set_audio_action(index, false, cx);
                        })),
                )
                .child(
                    widgets::segment(
                        "audio-convert",
                        "Convert",
                        matches!(action, AudioAction::Convert { .. }),
                    )
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.set_audio_action(index, true, cx);
                    })),
                ),
        );

        let mut row = div()
            .flex()
            .flex_col()
            .gap(theme::dim(8.0))
            .py(theme::dim(8.0))
            .border_b_1()
            .border_color(theme::hairline())
            .child(header);

        if let AudioAction::Convert {
            codec,
            quality,
            downmix,
        } = &action
        {
            let mut codec_chips = div().flex().flex_wrap().gap(theme::dim(4.0));
            for (id, label) in AUDIO_CODECS {
                let disabled = self
                    .config
                    .disabled_audio_codecs
                    .iter()
                    .any(|existing| existing == id);
                if disabled && id != codec {
                    continue;
                }
                codec_chips = codec_chips.child(
                    widgets::chip(format!("audio-codec-{index}-{id}"), label, id == codec)
                        .on_click(
                            cx.listener(move |app, _, _, cx| app.set_audio_codec(index, id, cx)),
                        ),
                );
            }
            row = row.child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme::dim(12.0))
                    .child(codec_chips)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(theme::dim(4.0))
                            .child(
                                widgets::icon_button(
                                    format!("audio-q-down-{index}"),
                                    "−",
                                    *quality > 0,
                                )
                                .on_click(cx.listener(
                                    move |app, _, _, cx| {
                                        app.step_audio_quality(index, -1, cx);
                                    },
                                )),
                            )
                            .child(
                                div()
                                    .w(theme::dim(26.0))
                                    .text_center()
                                    .font_family(theme::MONO_FONT)
                                    .text_size(theme::font(10.0))
                                    .child(quality.to_string()),
                            )
                            .child(
                                widgets::icon_button(
                                    format!("audio-q-up-{index}"),
                                    "+",
                                    *quality < 9,
                                )
                                .on_click(cx.listener(
                                    move |app, _, _, cx| {
                                        app.step_audio_quality(index, 1, cx);
                                    },
                                )),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(theme::dim(4.0))
                            .child(
                                widgets::chip(
                                    format!("audio-downmix-src-{index}"),
                                    "Source",
                                    downmix.is_none(),
                                )
                                .on_click(cx.listener(
                                    move |app, _, _, cx| {
                                        app.set_audio_downmix(index, None, cx);
                                    },
                                )),
                            )
                            .child(
                                widgets::chip(
                                    format!("audio-downmix-st-{index}"),
                                    "Stereo",
                                    *downmix == Some(2),
                                )
                                .on_click(cx.listener(
                                    move |app, _, _, cx| {
                                        app.set_audio_downmix(index, Some(2), cx);
                                    },
                                )),
                            )
                            .child(
                                widgets::chip(
                                    format!("audio-downmix-mono-{index}"),
                                    "Mono",
                                    *downmix == Some(1),
                                )
                                .on_click(cx.listener(
                                    move |app, _, _, cx| {
                                        app.set_audio_downmix(index, Some(1), cx);
                                    },
                                )),
                            ),
                    ),
            );
        }

        row.into_any_element()
    }

    fn subtitles_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut rows: Vec<AnyElement> = Vec::new();
        if self.subtitle_tracks.is_empty() {
            rows.push(
                widgets::muted_text(if self.source.path.is_some() {
                    "No subtitle tracks."
                } else {
                    "Choose a source to see its subtitle tracks."
                })
                .into_any_element(),
            );
        }
        for (index, selection) in self.subtitle_tracks.iter().enumerate() {
            let probed = self
                .source
                .info
                .as_ref()
                .and_then(|info| info.subtitle_tracks.get(index));
            let enabled = selection.enabled;
            let mut row = div()
                .flex()
                .items_center()
                .gap(theme::dim(8.0))
                .py(theme::dim(8.0))
                .border_b_1()
                .border_color(theme::hairline())
                .child(
                    widgets::toggle(format!("sub-toggle-{index}"), enabled, true).on_click(
                        cx.listener(move |app, _, _, cx| app.toggle_subtitle_track(index, cx)),
                    ),
                )
                .child(
                    div()
                        .text_size(theme::font(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if enabled {
                            theme::text()
                        } else {
                            theme::faint()
                        })
                        .child(format!("Track {}", index + 1)),
                );
            if let Some(probed) = probed {
                row = row
                    .child(widgets::neutral_pill(probed.codec_name.to_uppercase()))
                    .child(
                        div()
                            .text_size(theme::font(9.5))
                            .text_color(theme::faint())
                            .child(probed.language.clone().unwrap_or_else(|| "und".to_owned())),
                    );
                if probed.is_default {
                    row = row.child(widgets::neutral_pill("Default"));
                }
            }
            rows.push(row.into_any_element());
        }
        widgets::card()
            .child(card_header(
                "Subtitles",
                widgets::muted_text("copied as-is"),
            ))
            .child(
                div()
                    .px(theme::dim(16.0))
                    .py(theme::dim(8.0))
                    .flex()
                    .flex_col()
                    .children(rows)
                    .child(
                        div()
                            .pt(theme::dim(8.0))
                            .text_size(theme::font(9.5))
                            .text_color(theme::faint())
                            .child("Subtitles are copied as-is — burn-in isn't available yet."),
                    ),
            )
            .into_any_element()
    }

    fn filters_card(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let crop = self.filters.crop.clone();
        let mut crop_fields = div().flex().flex_col().gap(theme::dim(8.0));
        if let Some(_crop) = &crop {
            crop_fields = crop_fields.child(
                div()
                    .flex()
                    .gap(theme::dim(8.0))
                    .child(div().flex_1().child(labeled_field(
                        self,
                        Field::CropTop,
                        "Top",
                        window,
                        cx,
                    )))
                    .child(div().flex_1().child(labeled_field(
                        self,
                        Field::CropBottom,
                        "Bottom",
                        window,
                        cx,
                    )))
                    .child(div().flex_1().child(labeled_field(
                        self,
                        Field::CropLeft,
                        "Left",
                        window,
                        cx,
                    )))
                    .child(div().flex_1().child(labeled_field(
                        self,
                        Field::CropRight,
                        "Right",
                        window,
                        cx,
                    ))),
            );
        }

        let trim = div()
            .flex()
            .flex_col()
            .gap(theme::dim(8.0))
            .child(widgets::divider())
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(theme::dim(8.0))
                    .child(div().flex_1().child(labeled_field(
                        self,
                        Field::Start,
                        "Start (s)",
                        window,
                        cx,
                    )))
                    .child(
                        widgets::small_button(
                            "set-start",
                            "Set",
                            widgets::ButtonKind::Outline,
                            self.source.info.is_some(),
                        )
                        .on_click(cx.listener(|app, _, _, cx| app.set_trim_from_scrub(true, cx))),
                    )
                    .child(div().flex_1().child(labeled_field(
                        self,
                        Field::End,
                        "End (s)",
                        window,
                        cx,
                    )))
                    .child(
                        widgets::small_button(
                            "set-end",
                            "Set",
                            widgets::ButtonKind::Outline,
                            self.source.info.is_some(),
                        )
                        .on_click(cx.listener(|app, _, _, cx| app.set_trim_from_scrub(false, cx))),
                    )
                    .child(
                        widgets::small_button(
                            "clear-trim",
                            "Clear",
                            widgets::ButtonKind::Ghost,
                            true,
                        )
                        .on_click(cx.listener(|app, _, _, cx| app.clear_trim(cx))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(theme::font(11.0))
                            .text_color(theme::text())
                            .child("Fast seek"),
                    )
                    .child(
                        widgets::toggle("fast-seek", self.trim.fast_seek, true)
                            .on_click(cx.listener(|app, _, _, cx| app.toggle_fast_seek(cx))),
                    ),
            )
            .child(
                div()
                    .text_size(theme::font(9.5))
                    .text_color(theme::faint())
                    .child("Snaps to the nearest keyframe; faster but less exact."),
            );

        widgets::card()
            .child(card_header(
                "Filters",
                widgets::muted_text(if crop.is_some() { "crop on" } else { "no crop" }),
            ))
            .child(
                div()
                    .p(theme::dim(16.0))
                    .flex()
                    .flex_col()
                    .gap(theme::dim(12.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(theme::font(11.0))
                                    .text_color(theme::text())
                                    .child("Deinterlace (yadif)"),
                            )
                            .child(
                                widgets::toggle("deinterlace", self.filters.deinterlace, true)
                                    .on_click(cx.listener(|app, _, _, cx| {
                                        app.toggle_deinterlace(cx);
                                    })),
                            ),
                    )
                    .child(crop_fields)
                    .child(trim),
            )
            .into_any_element()
    }

    fn hdr_card(&self) -> AnyElement {
        let hdr = self
            .source
            .info
            .as_ref()
            .is_some_and(|info| info.hdr10.is_some());
        widgets::card()
            .child(card_header(
                "HDR / Advanced",
                if hdr {
                    widgets::pill("HDR10", rgb(theme::WARNING), theme::warning_soft())
                } else {
                    widgets::muted_text("SDR")
                },
            ))
            .child(
                div()
                    .p(theme::dim(16.0))
                    .text_size(theme::font(10.5))
                    .text_color(theme::muted())
                    .child("HDR10 mastering-display and content-light metadata are preserved automatically for HEVC (x265) and AV1 (SVT-AV1) outputs. HDR10+, tonemapping, and other advanced controls are not ported yet."),
            )
            .into_any_element()
    }

    fn command_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let copy = widgets::small_button(
            "copy-command",
            "Copy",
            widgets::ButtonKind::Ghost,
            !self.preview.is_empty(),
        )
        .on_click(cx.listener(|app, _, _, cx| {
            let command = app
                .preview
                .iter()
                .map(|step| step.join(" "))
                .collect::<Vec<_>>()
                .join("\n\n");
            app.copy_text(command, cx);
        }));

        let mut body = div()
            .p(theme::dim(16.0))
            .flex()
            .flex_col()
            .gap(theme::dim(12.0));
        if self.preview.is_empty() {
            body = body.child(widgets::muted_text(
                "Choose a source to see the command that will run.",
            ));
        } else {
            for (index, step) in self.preview.iter().enumerate() {
                let mut block = div().flex().flex_col().gap(theme::dim(4.0));
                if self.preview.len() > 1 {
                    block = block.child(widgets::field_label(format!("Pass {}", index + 1)));
                }
                block = block.child(
                    div()
                        .p(theme::dim(12.0))
                        .rounded_md()
                        .bg(gpui::rgba(0x0b0c0eff))
                        .border_1()
                        .border_color(theme::hairline())
                        .font_family(theme::MONO_FONT)
                        .text_size(theme::font(9.5))
                        .text_color(theme::muted())
                        .child(step.join(" ")),
                );
                body = body.child(block);
            }
        }

        widgets::card()
            .child(card_header("Command Preview", copy))
            .child(body)
            .into_any_element()
    }

    fn svt_tune_picker(&self, selected: Option<String>, cx: &mut Context<Self>) -> AnyElement {
        let mut chips = div().flex().flex_wrap().gap(theme::dim(4.0));
        for (value, label) in [
            ("", "Default"),
            ("0", "0 · VQ"),
            ("1", "1 · Psy"),
            ("2", "2 · SSIM"),
        ] {
            let active = selected.as_deref().unwrap_or("") == value;
            let value = value.to_owned();
            chips = chips.child(
                widgets::chip(format!("svt-tune-{label}"), label, active).on_click(cx.listener(
                    move |app, _, _, cx| {
                        let tune = if value.is_empty() {
                            None
                        } else {
                            Some(value.clone())
                        };
                        app.set_tune(tune, cx);
                    },
                )),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(theme::dim(8.0))
            .child(widgets::field_label("Tune"))
            .child(chips)
            .into_any_element()
    }
}

fn bitrate_of(settings: &EncoderKind) -> Option<u32> {
    match settings {
        EncoderKind::X265(settings) => settings.target_bitrate_kbps,
        EncoderKind::X264(settings) => settings.target_bitrate_kbps,
        EncoderKind::SvtAv1(settings) => settings.target_bitrate_kbps,
        EncoderKind::H264Videotoolbox(_) | EncoderKind::HevcVideotoolbox(_) => None,
    }
}
