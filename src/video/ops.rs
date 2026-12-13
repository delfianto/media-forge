//! Pure orchestration helpers shared by the CLI and the GUI: deriving output
//! paths, trimming durations, building encode contexts, and rendering the
//! command preview.

use std::path::Path;

use super::config::default_naming_template;
use super::encoders::tracks::{AudioAction, AudioTrackSelection, SubtitleTrackSelection};
use super::encoders::{EncodeContext, EncodeStep, EncoderKind, EncoderProfile, Trim};
use super::filters::FilterSpec;
use super::naming::{self, PreEncodeInputs};
use super::probe::VideoInfo;

/// Resolves the configured naming template into a real output path. Written
/// into `default_output_dir` when set, otherwise next to the source.
#[must_use]
pub fn build_output_path(
    template: &str,
    source: &str,
    settings: &EncoderKind,
    filters: &FilterSpec,
    video_info: Option<&VideoInfo>,
    default_output_dir: Option<&Path>,
) -> String {
    let path = Path::new(source);
    let parent = default_output_dir
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| path.parent().unwrap_or_else(|| Path::new("")));
    let effective_template = if template.trim().is_empty() {
        default_naming_template()
    } else {
        template.to_owned()
    };
    let stem = naming::resolve_pre_encode(
        &effective_template,
        &PreEncodeInputs {
            source_path: source,
            settings,
            filters,
            video: video_info,
        },
    );
    parent.join(format!("{stem}.mkv")).display().to_string()
}

/// Progress percentage should be relative to what's actually being encoded —
/// a 10s trim out of a 2-hour source should report 50% at 5s in.
#[must_use]
pub fn trimmed_duration(source_duration_secs: f64, trim: &Trim) -> f64 {
    let start = trim.start_time.unwrap_or(0.0);
    let end = trim.end_time.unwrap_or(source_duration_secs);
    (end - start).max(0.0)
}

/// Builds the exact encode context the settings will run with.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn build_context(
    source: String,
    output: String,
    filters: FilterSpec,
    trim: Trim,
    audio_tracks: Vec<AudioTrackSelection>,
    subtitle_tracks: Vec<SubtitleTrackSelection>,
    video_info: Option<&VideoInfo>,
) -> EncodeContext {
    EncodeContext {
        filters,
        audio_tracks,
        subtitle_tracks,
        hdr10: video_info.and_then(|info| info.hdr10),
        ..EncodeContext::new(source, output)
    }
    .with_trim(trim)
}

/// Builds every argv a settings selection would run, with the ffmpeg binary
/// prepended. One entry for normal encodes, two for a 2-pass bitrate encode.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn preview_command(
    ffmpeg: &Path,
    path: &str,
    settings: &EncoderKind,
    filters: FilterSpec,
    trim: Trim,
    audio_tracks: Vec<AudioTrackSelection>,
    subtitle_tracks: Vec<SubtitleTrackSelection>,
    video_info: Option<&VideoInfo>,
    naming_template: &str,
    default_output_dir: Option<&Path>,
) -> Vec<Vec<String>> {
    let output = build_output_path(
        naming_template,
        path,
        settings,
        &filters,
        video_info,
        default_output_dir,
    );
    let context = build_context(
        path.to_owned(),
        output,
        filters,
        trim,
        audio_tracks,
        subtitle_tracks,
        video_info,
    );
    settings
        .build_steps(&context)
        .into_iter()
        .map(|EncodeStep::Argv(mut args)| {
            args.insert(0, ffmpeg.display().to_string());
            args
        })
        .collect()
}

fn language_matches(language: Option<&str>, wanted: &[String]) -> bool {
    language.is_some_and(|language| {
        wanted
            .iter()
            .any(|code| code.eq_ignore_ascii_case(language.trim()))
    })
}

fn fallback_index(tracks: &[impl TrackDefaults]) -> Option<usize> {
    tracks
        .iter()
        .position(TrackDefaults::is_default)
        .or((!tracks.is_empty()).then_some(0))
}

trait TrackDefaults {
    fn is_default(&self) -> bool;
}

impl TrackDefaults for super::probe::AudioTrack {
    fn is_default(&self) -> bool {
        self.is_default
    }
}

impl TrackDefaults for super::probe::SubtitleTrack {
    fn is_default(&self) -> bool {
        self.is_default
    }
}

/// Derives the initial audio-track selection for a freshly probed source,
/// narrowing by the configured language include list. An empty list keeps
/// everything. If a non-empty filter matches no track, the source's default
/// track (or the first) is kept so a filter can never strip every track.
#[must_use]
pub fn default_audio_selections(
    video: Option<&VideoInfo>,
    languages: &[String],
) -> Vec<AudioTrackSelection> {
    let Some(video) = video else {
        return Vec::new();
    };
    let mut selections: Vec<AudioTrackSelection> = video
        .audio_tracks
        .iter()
        .map(|track| AudioTrackSelection {
            index: track.index,
            source_channels: track.channels,
            enabled: true,
            action: AudioAction::Copy,
        })
        .collect();
    if languages.is_empty() || selections.is_empty() {
        return selections;
    }
    for (selection, track) in selections.iter_mut().zip(&video.audio_tracks) {
        selection.enabled = language_matches(track.language.as_deref(), languages);
    }
    if !selections.iter().any(|selection| selection.enabled)
        && let Some(index) = fallback_index(&video.audio_tracks)
    {
        selections[index].enabled = true;
    }
    selections
}

#[must_use]
pub fn default_subtitle_selections(
    video: Option<&VideoInfo>,
    languages: &[String],
) -> Vec<SubtitleTrackSelection> {
    let Some(video) = video else {
        return Vec::new();
    };
    let mut selections: Vec<SubtitleTrackSelection> = video
        .subtitle_tracks
        .iter()
        .map(|track| SubtitleTrackSelection {
            index: track.index,
            enabled: true,
        })
        .collect();
    if languages.is_empty() || selections.is_empty() {
        return selections;
    }
    for (selection, track) in selections.iter_mut().zip(&video.subtitle_tracks) {
        selection.enabled = language_matches(track.language.as_deref(), languages);
    }
    if !selections.iter().any(|selection| selection.enabled)
        && let Some(index) = fallback_index(&video.subtitle_tracks)
    {
        selections[index].enabled = true;
    }
    selections
}

/// One-line human summary of an encoder's quality settings, for history and
/// profile rows.
#[must_use]
pub fn settings_summary(settings: &EncoderKind) -> String {
    match settings {
        EncoderKind::X265(settings) => {
            format!("{} · CRF {}", settings.preset, trimmed_float(settings.crf))
        }
        EncoderKind::X264(settings) => {
            format!("{} · CRF {}", settings.preset, trimmed_float(settings.crf))
        }
        EncoderKind::SvtAv1(settings) => {
            format!(
                "speed {} · CRF {}",
                settings.speed,
                trimmed_float(settings.crf)
            )
        }
        EncoderKind::H264Videotoolbox(settings) => {
            format!("quality {}", trimmed_float(settings.quality))
        }
        EncoderKind::HevcVideotoolbox(settings) => {
            format!("quality {}", trimmed_float(settings.quality))
        }
    }
}

fn trimmed_float(value: f32) -> String {
    let rendered = format!("{value:.2}");
    rendered
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::{
        build_output_path, default_audio_selections, default_subtitle_selections, preview_command,
        settings_summary, trimmed_duration,
    };
    use crate::video::encoders::tracks::{AudioAction, AudioTrackSelection};
    use crate::video::encoders::x265::X265Settings;
    use crate::video::encoders::{EncoderKind, Trim};
    use crate::video::filters::FilterSpec;
    use crate::video::probe::{AudioTrack, SubtitleTrack, VideoInfo};

    fn video() -> VideoInfo {
        VideoInfo {
            duration_secs: 60.0,
            width: 1920,
            height: 1080,
            codec_name: "hevc".to_owned(),
            pix_fmt: Some("yuv420p10le".to_owned()),
            bit_depth: 10,
            frame_rate: Some(24.0),
            bitrate_bps: Some(5_000_000),
            color_space: Some("bt709".to_owned()),
            color_primaries: Some("bt709".to_owned()),
            color_transfer: Some("bt709".to_owned()),
            hdr10: None,
            audio_tracks: vec![
                AudioTrack {
                    index: 0,
                    codec_name: "aac".to_owned(),
                    channels: 2,
                    language: Some("eng".to_owned()),
                    title: None,
                    is_default: true,
                },
                AudioTrack {
                    index: 1,
                    codec_name: "aac".to_owned(),
                    channels: 6,
                    language: Some("jpn".to_owned()),
                    title: None,
                    is_default: false,
                },
            ],
            subtitle_tracks: vec![SubtitleTrack {
                index: 0,
                codec_name: "subrip".to_owned(),
                language: Some("eng".to_owned()),
                title: None,
                is_default: true,
            }],
        }
    }

    #[test]
    fn default_output_path_uses_template_and_suffix() {
        let settings = EncoderKind::X265(X265Settings::default());
        let path = build_output_path(
            "{source}-{encoder}",
            "/movies/My Movie.mkv",
            &settings,
            &FilterSpec::default(),
            None,
            None,
        );
        assert_eq!(path, "/movies/My Movie-x265.mkv");
    }

    #[test]
    fn empty_template_falls_back_to_the_built_in_default() {
        let settings = EncoderKind::X265(X265Settings::default());
        let path = build_output_path(
            "   ",
            "/movies/My Movie.mkv",
            &settings,
            &FilterSpec::default(),
            None,
            None,
        );
        assert_eq!(path, "/movies/My Movie-x265.mkv");
    }

    #[test]
    fn output_dir_overrides_the_source_directory() {
        let settings = EncoderKind::X265(X265Settings::default());
        let path = build_output_path(
            "{source}",
            "/movies/My Movie.mkv",
            &settings,
            &FilterSpec::default(),
            None,
            Some(std::path::Path::new("/out")),
        );
        assert_eq!(path, "/out/My Movie.mkv");
    }

    #[test]
    fn trimmed_duration_handles_start_only_end_only_and_no_trim() {
        let source = 100.0;
        assert_eq!(
            trimmed_duration(
                source,
                &Trim {
                    start_time: Some(10.0),
                    end_time: None,
                    fast_seek: true,
                }
            ),
            90.0
        );
        assert_eq!(
            trimmed_duration(
                source,
                &Trim {
                    start_time: None,
                    end_time: Some(40.0),
                    fast_seek: true,
                }
            ),
            40.0
        );
        assert_eq!(trimmed_duration(source, &Trim::default()), 100.0);
    }

    #[test]
    fn empty_language_lists_keep_every_track_enabled() {
        let video = video();
        assert!(
            default_audio_selections(Some(&video), &[])
                .iter()
                .all(|selection| selection.enabled)
        );
        assert!(
            default_subtitle_selections(Some(&video), &[])
                .iter()
                .all(|selection| selection.enabled)
        );
    }

    #[test]
    fn language_lists_narrow_selections_case_insensitively() {
        let audio = default_audio_selections(Some(&video()), &["JPN".to_owned()]);
        assert!(!audio[0].enabled);
        assert!(audio[1].enabled);
    }

    #[test]
    fn an_unmatched_language_filter_keeps_the_default_track() {
        let audio = default_audio_selections(Some(&video()), &["fra".to_owned()]);
        assert!(
            audio[0].enabled,
            "the default eng track should be the fallback"
        );
        assert!(!audio[1].enabled);
    }

    #[test]
    fn default_audio_selections_are_copy_only() {
        let audio = default_audio_selections(Some(&video()), &[]);
        assert!(
            audio
                .iter()
                .all(|selection| matches!(selection.action, AudioAction::Copy))
        );
    }

    #[test]
    fn preview_command_prepends_ffmpeg_and_builds_one_step() {
        let settings = EncoderKind::X265(X265Settings::default());
        let commands = preview_command(
            std::path::Path::new("/usr/bin/ffmpeg"),
            "in.mkv",
            &settings,
            FilterSpec::default(),
            Trim::default(),
            Vec::<AudioTrackSelection>::new(),
            Vec::new(),
            None,
            "{source}-{encoder}",
            None,
        );
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0][0], "/usr/bin/ffmpeg");
        assert!(commands[0].contains(&"in-x265.mkv".to_owned()));
    }

    #[test]
    fn settings_summary_matches_each_encoder_family() {
        assert_eq!(
            settings_summary(&EncoderKind::X265(X265Settings::default())),
            "medium · CRF 22"
        );
        assert_eq!(
            settings_summary(&EncoderKind::SvtAv1(
                crate::video::encoders::svt_av1::SvtAv1Settings::default()
            )),
            "speed 7 · CRF 24"
        );
    }
}
