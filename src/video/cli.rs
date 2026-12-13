//! `media-forge video` command family: probe, encode one file, or batch-encode
//! a directory tree.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use clap::{Args, Subcommand, ValueEnum};
use indicatif::{ProgressBar, ProgressStyle};

use crate::VIDEO_EXTENSIONS;
use crate::video::config::Config;
use crate::video::encoders::svt_av1::SvtAv1Settings;
use crate::video::encoders::videotoolbox::{H264VideoToolboxSettings, HevcVideoToolboxSettings};
use crate::video::encoders::x264::X264Settings;
use crate::video::encoders::x265::X265Settings;
use crate::video::encoders::{EncoderKind, EncoderProfile, Trim};
use crate::video::job::{CancelToken, EncodeEvent, EncodeStatus, run_encode};
use crate::video::ops;
use crate::video::probe::{self, VideoInfo};
use crate::video::tools;
use crate::video::{Crop, FilterSpec};

#[derive(Subcommand)]
pub enum VideoCommands {
    /// Print stream metadata for a source file
    Probe(ProbeArgs),
    /// Encode one source file
    Encode(EncodeArgs),
    /// Encode every video file found under one or more directories
    Batch(BatchArgs),
}

#[derive(Args)]
pub struct ProbeArgs {
    /// Source video file
    #[arg(value_name = "SOURCE")]
    pub source: PathBuf,

    /// Print the full probe result as JSON
    #[arg(long)]
    pub json: bool,

    /// Override the ffprobe binary
    #[arg(long)]
    pub ffprobe: Option<PathBuf>,
}

#[derive(Copy, Clone, PartialEq, Eq, ValueEnum)]
pub enum EncoderName {
    #[value(name = "x265", alias = "hevc")]
    X265,
    #[value(name = "x264", alias = "avc")]
    X264,
    #[value(name = "svt-av1", alias = "svtav1", alias = "av1")]
    SvtAv1,
    #[value(name = "h264-videotoolbox", alias = "h264-vt")]
    H264Videotoolbox,
    #[value(name = "hevc-videotoolbox", alias = "hevc-vt")]
    HevcVideotoolbox,
}

#[derive(Args, Clone)]
pub struct EncoderArgs {
    /// Video encoder
    #[arg(short = 'e', long, value_enum, default_value = "x265")]
    pub encoder: EncoderName,

    /// x264/x265 preset (ultrafast … placebo)
    #[arg(long, default_value = "medium")]
    pub preset: String,

    /// x264/x265 tune (grain, animation, fastdecode, zerolatency, film)
    #[arg(long)]
    pub tune: Option<String>,

    /// x264/x265 profile (e.g. main10)
    #[arg(long)]
    pub profile: Option<String>,

    /// CRF quality; defaults per encoder (x265 22, x264 23, SVT-AV1 24)
    #[arg(long)]
    pub crf: Option<f32>,

    /// x265 pixel format; ignored by other encoders
    #[arg(long, default_value = "yuv420p10le")]
    pub pix_fmt: String,

    /// Target bitrate in kbps (switches off CRF mode)
    #[arg(long)]
    pub bitrate_kbps: Option<u32>,

    /// Two-pass bitrate encoding (x264/x265 only)
    #[arg(long)]
    pub two_pass: bool,

    /// SVT-AV1 speed, 0 (slowest) to 13 (fastest)
    #[arg(long)]
    pub speed: Option<u8>,

    /// SVT-AV1 tune value (0, 1, or 2)
    #[arg(long)]
    pub svt_tune: Option<u8>,

    /// VideoToolbox quality, 0–100 (higher is better)
    #[arg(long)]
    pub quality: Option<f32>,
}

impl EncoderArgs {
    fn build(&self) -> EncoderKind {
        match self.encoder {
            EncoderName::X265 => EncoderKind::X265(X265Settings {
                preset: self.preset.clone(),
                tune: self.tune.clone(),
                profile: self.profile.clone(),
                crf: self.crf.unwrap_or(22.0),
                pix_fmt: self.pix_fmt.clone(),
                target_bitrate_kbps: self.bitrate_kbps,
                two_pass: self.two_pass,
            }),
            EncoderName::X264 => EncoderKind::X264(X264Settings {
                preset: self.preset.clone(),
                tune: self.tune.clone(),
                profile: self.profile.clone(),
                crf: self.crf.unwrap_or(23.0),
                target_bitrate_kbps: self.bitrate_kbps,
                two_pass: self.two_pass,
            }),
            EncoderName::SvtAv1 => EncoderKind::SvtAv1(SvtAv1Settings {
                speed: self.speed.unwrap_or(7),
                crf: self.crf.unwrap_or(24.0),
                tune: self.svt_tune,
                target_bitrate_kbps: self.bitrate_kbps,
            }),
            EncoderName::H264Videotoolbox => {
                EncoderKind::H264Videotoolbox(H264VideoToolboxSettings {
                    quality: self.quality.unwrap_or(60.0),
                })
            }
            EncoderName::HevcVideotoolbox => {
                EncoderKind::HevcVideotoolbox(HevcVideoToolboxSettings {
                    quality: self.quality.unwrap_or(60.0),
                })
            }
        }
    }
}

#[derive(Args, Clone)]
pub struct FilterArgs {
    /// Apply yadif deinterlacing
    #[arg(long)]
    pub deinterlace: bool,

    /// Crop pixels from each edge, as TOP:BOTTOM:LEFT:RIGHT
    #[arg(long, value_parser = parse_crop)]
    pub crop: Option<Crop>,

    /// Scale to WxH; one side may be omitted (1920x, x1080) to preserve aspect
    #[arg(long, value_parser = parse_scale)]
    pub scale: Option<(Option<u32>, Option<u32>)>,

    /// Rotate clockwise by 0, 90, 180, or 270 degrees
    #[arg(long, default_value_t = 0, value_parser = parse_rotation)]
    pub rotate: u16,

    /// Mirror horizontally
    #[arg(long)]
    pub hflip: bool,

    /// Mirror vertically
    #[arg(long)]
    pub vflip: bool,

    /// Trim start, in seconds
    #[arg(long)]
    pub start: Option<f64>,

    /// Trim end, in seconds
    #[arg(long)]
    pub end: Option<f64>,

    /// Frame-accurate seek instead of keyframe-snapping fast seek
    #[arg(long)]
    pub exact_seek: bool,
}

impl FilterArgs {
    fn build(&self) -> (FilterSpec, Trim) {
        let (scale_width, scale_height) = self.scale.unwrap_or((None, None));
        let filters = FilterSpec {
            deinterlace: self.deinterlace,
            crop: self.crop.clone(),
            scale_width,
            scale_height,
            rotate_degrees: self.rotate,
            horizontal_flip: self.hflip,
            vertical_flip: self.vflip,
        };
        let trim = Trim {
            start_time: self.start,
            end_time: self.end,
            fast_seek: !self.exact_seek,
        };
        (filters, trim)
    }
}

#[derive(Args, Clone)]
pub struct TrackArgs {
    /// Keep only these audio languages (comma-separated ISO codes)
    #[arg(long, value_delimiter = ',')]
    pub audio_lang: Vec<String>,

    /// Keep only these subtitle languages (comma-separated ISO codes)
    #[arg(long, value_delimiter = ',')]
    pub subtitle_lang: Vec<String>,

    /// Drop every audio track
    #[arg(long)]
    pub no_audio: bool,

    /// Drop every subtitle track
    #[arg(long)]
    pub no_subs: bool,
}

#[derive(Args, Clone)]
pub struct SettingsArgs {
    #[command(flatten)]
    pub encoder: EncoderArgs,

    #[command(flatten)]
    pub filters: FilterArgs,

    #[command(flatten)]
    pub tracks: TrackArgs,

    /// Output filename template (defaults to config, then {source}-{encoder})
    #[arg(long)]
    pub naming: Option<String>,

    /// Override the ffmpeg binary
    #[arg(long)]
    pub ffmpeg: Option<PathBuf>,

    /// Override the ffprobe binary
    #[arg(long)]
    pub ffprobe: Option<PathBuf>,

    /// Print ffmpeg's stderr log lines while encoding
    #[arg(short, long)]
    pub verbose: bool,
}

#[derive(Args)]
pub struct EncodeArgs {
    /// Source video file
    #[arg(value_name = "SOURCE")]
    pub source: PathBuf,

    /// Explicit output path (overrides the naming template)
    #[arg(short, long)]
    pub output: Option<PathBuf>,

    /// Overwrite an existing output file
    #[arg(long)]
    pub overwrite: bool,

    /// Print the ffmpeg command(s) without running them
    #[arg(long)]
    pub dry_run: bool,

    /// Directory for outputs; defaults to config, then next to the source
    #[arg(long)]
    pub output_dir: Option<PathBuf>,

    #[command(flatten)]
    pub settings: SettingsArgs,
}

#[derive(Args)]
pub struct BatchArgs {
    /// Files or directories to scan
    #[arg(value_name = "SOURCE", num_args = 1..)]
    pub sources: Vec<PathBuf>,

    /// Output directory for every encoded file
    #[arg(short = 'o', long = "dest", value_name = "DEST")]
    pub destination: PathBuf,

    /// Recurse into subdirectories
    #[arg(long, short = 'r')]
    pub recursive: bool,

    /// Maximum recursion depth when --recursive is set
    #[arg(long, default_value_t = 8)]
    pub depth: usize,

    /// Replace outputs that already exist (default: skip them)
    #[arg(long)]
    pub overwrite: bool,

    /// Print the ffmpeg commands without running them
    #[arg(long)]
    pub dry_run: bool,

    #[command(flatten)]
    pub settings: SettingsArgs,
}

pub fn run(command: VideoCommands) -> anyhow::Result<()> {
    match command {
        VideoCommands::Probe(args) => run_probe(&args),
        VideoCommands::Encode(args) => run_encode_command(&args),
        VideoCommands::Batch(args) => run_batch(&args),
    }
}

fn run_probe(args: &ProbeArgs) -> anyhow::Result<()> {
    let config = Config::load();
    let configured = args.ffprobe.clone().or(config.ffprobe_path.clone());
    let ffprobe = tools::locate_binary("ffprobe", "FFPROBE", configured.as_ref())
        .ok_or_else(|| anyhow::anyhow!("FFprobe not found — pass --ffprobe or set it in config"))?;
    let info = probe::probe_video(&ffprobe, &path_str(&args.source))
        .map_err(|err| anyhow::anyhow!(err))?;
    if args.json {
        println!("{}", serde_json::to_string_pretty(&info)?);
        return Ok(());
    }
    print_video_info(&info);
    Ok(())
}

fn print_video_info(info: &VideoInfo) {
    println!("Resolution:  {}x{}", info.width, info.height);
    println!("Codec:       {}", info.codec_name);
    println!("Pixel fmt:   {}", info.pix_fmt.as_deref().unwrap_or("—"));
    println!("Bit depth:   {} bit", info.bit_depth);
    println!("Duration:    {}", format_duration(info.duration_secs));
    println!(
        "Frame rate:  {}",
        info.frame_rate
            .map_or_else(|| "—".to_owned(), |fps| format!("{fps:.3}"))
    );
    println!(
        "Bitrate:     {}",
        info.bitrate_bps
            .map_or_else(|| "—".to_owned(), |bps| format!("{} kb/s", bps / 1000))
    );
    println!(
        "Color:       {} / {} / {}",
        info.color_space.as_deref().unwrap_or("—"),
        info.color_primaries.as_deref().unwrap_or("—"),
        info.color_transfer.as_deref().unwrap_or("—")
    );
    println!(
        "HDR10:       {}",
        if info.hdr10.is_some() { "yes" } else { "no" }
    );

    if !info.audio_tracks.is_empty() {
        println!("\nAudio tracks:");
        for track in &info.audio_tracks {
            println!(
                "  #{} {} · {} ch · {}{}{}",
                track.index,
                track.language.as_deref().unwrap_or("und"),
                track.channels,
                track.codec_name,
                track
                    .title
                    .as_deref()
                    .map_or_else(String::new, |title| format!(" · {title}")),
                if track.is_default { " · default" } else { "" }
            );
        }
    }
    if !info.subtitle_tracks.is_empty() {
        println!("\nSubtitle tracks:");
        for track in &info.subtitle_tracks {
            println!(
                "  #{} {} · {}{}{}",
                track.index,
                track.language.as_deref().unwrap_or("und"),
                track.codec_name,
                track
                    .title
                    .as_deref()
                    .map_or_else(String::new, |title| format!(" · {title}")),
                if track.is_default { " · default" } else { "" }
            );
        }
    }
}

fn run_encode_command(args: &EncodeArgs) -> anyhow::Result<()> {
    let config = Config::load();
    let tools = resolve_tools(&args.settings, &config)?;
    let info = probe::probe_video(&tools.ffprobe, &path_str(&args.source))
        .map_err(|err| anyhow::anyhow!(err))?;
    let settings = args.settings.encoder.build();
    let (filters, trim) = args.settings.filters.build();
    let (audio_tracks, subtitle_tracks) = build_track_selections(&args.settings.tracks, &info);

    let output = args.output.clone().unwrap_or_else(|| {
        let template = args
            .settings
            .naming
            .clone()
            .unwrap_or_else(|| config.output_naming_template.clone());
        let output_dir = args
            .output_dir
            .clone()
            .or_else(|| config.default_output_dir.clone());
        PathBuf::from(ops::build_output_path(
            &template,
            &path_str(&args.source),
            &settings,
            &filters,
            Some(&info),
            output_dir.as_deref(),
        ))
    });

    let context = ops::build_context(
        path_str(&args.source),
        path_str(&output),
        filters,
        trim,
        audio_tracks,
        subtitle_tracks,
        Some(&info),
    );
    let steps = settings.build_steps(&context);

    if args.dry_run {
        let step_count = steps.len();
        for (index, step) in steps.into_iter().enumerate() {
            let crate::video::EncodeStep::Argv(argv) = step;
            if step_count > 1 {
                println!("Pass {}:", index + 1);
            }
            println!("{} {}", tools.ffmpeg.display(), shell_join(&argv));
        }
        return Ok(());
    }

    if output.exists() && !args.overwrite {
        anyhow::bail!(
            "output already exists: {} (pass --overwrite to replace it)",
            output.display()
        );
    }
    if let Some(parent) = output.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }

    if !args.settings.verbose {
        println!("Probed: {}", describe_source(&info));
        println!("Encoding {} → {}", args.source.display(), output.display());
    }

    let started_at = SystemTime::now();
    let duration = ops::trimmed_duration(info.duration_secs, &context_trim(&context));
    let status = run_with_progress(&tools.ffmpeg, &steps, duration, args.settings.verbose);
    finish_encode(&status, &output, &tools, started_at)
}

fn run_batch(args: &BatchArgs) -> anyhow::Result<()> {
    let config = Config::load();
    let tools = resolve_tools(&args.settings, &config)?;
    std::fs::create_dir_all(&args.destination)?;
    let sources = discover_videos(&args.sources, args.recursive, args.depth)?;
    if sources.is_empty() {
        anyhow::bail!("no video files found");
    }
    println!("Found {} video file(s).", sources.len());

    let mut succeeded = 0usize;
    let mut failed = Vec::new();
    for source in &sources {
        let info = match probe::probe_video(&tools.ffprobe, &path_str(source)) {
            Ok(info) => info,
            Err(err) => {
                eprintln!("✗ {}: {err}", source.display());
                failed.push((source.clone(), err));
                continue;
            }
        };
        let settings = args.settings.encoder.build();
        let (filters, trim) = args.settings.filters.build();
        let (audio_tracks, subtitle_tracks) = build_track_selections(&args.settings.tracks, &info);
        let template = args
            .settings
            .naming
            .clone()
            .unwrap_or_else(|| config.output_naming_template.clone());
        let root = args
            .sources
            .iter()
            .find(|root| root.is_dir() && source.starts_with(root))
            .map_or_else(
                || source.parent().unwrap_or(Path::new("")),
                PathBuf::as_path,
            );
        let relative_parent = source
            .parent()
            .and_then(|parent| parent.strip_prefix(root).ok())
            .unwrap_or(Path::new(""));
        let output_dir = args.destination.join(relative_parent);
        std::fs::create_dir_all(&output_dir)?;
        let output = PathBuf::from(ops::build_output_path(
            &template,
            &path_str(source),
            &settings,
            &filters,
            Some(&info),
            Some(&output_dir),
        ));
        if output.exists() && !args.overwrite {
            println!("↷ skipping existing {}", output.display());
            continue;
        }
        let context = ops::build_context(
            path_str(source),
            path_str(&output),
            filters,
            trim,
            audio_tracks,
            subtitle_tracks,
            Some(&info),
        );
        let steps = settings.build_steps(&context);
        if args.dry_run {
            for (index, step) in steps.iter().enumerate() {
                let crate::video::EncodeStep::Argv(argv) = step;
                if steps.len() > 1 {
                    println!("Pass {}:", index + 1);
                }
                println!("{} {}", tools.ffmpeg.display(), shell_join(argv));
            }
            continue;
        }
        let duration = ops::trimmed_duration(info.duration_secs, &context_trim(&context));
        println!("\n→ {} → {}", source.display(), output.display());
        let started_at = SystemTime::now();
        let status = run_with_progress(&tools.ffmpeg, &steps, duration, args.settings.verbose);
        match finish_encode(&status, &output, &tools, started_at) {
            Ok(()) => succeeded += 1,
            Err(err) => {
                eprintln!("✗ {}", err);
                failed.push((source.clone(), err.to_string()));
            }
        }
    }

    println!(
        "\nBatch complete: {succeeded} succeeded, {} failed",
        failed.len()
    );
    if failed.is_empty() {
        Ok(())
    } else {
        anyhow::bail!("{} file(s) failed to encode", failed.len())
    }
}

struct Tools {
    ffmpeg: PathBuf,
    ffprobe: PathBuf,
}

fn resolve_tools(settings: &SettingsArgs, config: &Config) -> anyhow::Result<Tools> {
    let configured_ffmpeg = settings
        .ffmpeg
        .clone()
        .or_else(|| config.ffmpeg_path.clone());
    let configured_ffprobe = settings
        .ffprobe
        .clone()
        .or_else(|| config.ffprobe_path.clone());
    let ffmpeg = tools::locate_binary("ffmpeg", "FFMPEG", configured_ffmpeg.as_ref())
        .ok_or_else(|| anyhow::anyhow!("FFmpeg not found — pass --ffmpeg or set it in config"))?;
    let ffprobe = tools::locate_binary("ffprobe", "FFPROBE", configured_ffprobe.as_ref())
        .ok_or_else(|| anyhow::anyhow!("FFprobe not found — pass --ffprobe or set it in config"))?;
    Ok(Tools { ffmpeg, ffprobe })
}

fn build_track_selections(
    args: &TrackArgs,
    info: &VideoInfo,
) -> (
    Vec<crate::video::AudioTrackSelection>,
    Vec<crate::video::SubtitleTrackSelection>,
) {
    let mut audio = ops::default_audio_selections(Some(info), &args.audio_lang);
    let mut subtitles = ops::default_subtitle_selections(Some(info), &args.subtitle_lang);
    if args.no_audio {
        for selection in &mut audio {
            selection.enabled = false;
        }
    }
    if args.no_subs {
        for selection in &mut subtitles {
            selection.enabled = false;
        }
    }
    (audio, subtitles)
}

fn context_trim(context: &crate::video::EncodeContext) -> Trim {
    Trim {
        start_time: context.start_time,
        end_time: context.end_time,
        fast_seek: context.fast_seek,
    }
}

fn run_with_progress(
    ffmpeg: &Path,
    steps: &[crate::video::EncodeStep],
    duration: f64,
    verbose: bool,
) -> EncodeStatus {
    let bar = ProgressBar::new(1000);
    bar.set_style(
        ProgressStyle::default_bar()
            .template("[{elapsed_precise}] [{bar:40.cyan}] {pos:>3}% {msg}")
            .expect("valid progress template")
            .progress_chars("█▓░"),
    );
    let cancel = CancelToken::new();
    let status = run_encode(ffmpeg, steps, duration, &cancel, |event| match event {
        EncodeEvent::Progress(progress) => {
            if let Some(percent) = progress.percent {
                bar.set_position((percent * 10.0) as u64);
            }
            let mut message = String::new();
            if let Some(speed) = progress.speed {
                message.push_str(&format!("{speed:.2}x"));
            }
            if let Some(fps) = progress.fps {
                message.push_str(&format!(" · {fps:.1} fps"));
            }
            bar.set_message(message);
        }
        EncodeEvent::Log(line) => {
            if verbose {
                eprintln!("{line}");
            }
        }
    });
    if status.is_completed() {
        bar.finish_and_clear();
    } else {
        bar.abandon();
    }
    status
}

fn finish_encode(
    status: &EncodeStatus,
    output: &Path,
    tools: &Tools,
    started_at: SystemTime,
) -> anyhow::Result<()> {
    match status {
        EncodeStatus::Completed => {
            let final_path = crate::video::naming::finalize_output_naming(
                &tools.ffprobe,
                &path_str(output),
                started_at,
            );
            let size = std::fs::metadata(&final_path).map_or(0, |meta| meta.len());
            println!("✓ {} ({})", final_path, crate::format_size(size));
            Ok(())
        }
        EncodeStatus::Failed { message } => {
            anyhow::bail!("encode failed: {}", message.trim())
        }
        EncodeStatus::Cancelled => anyhow::bail!("encode cancelled"),
    }
}

fn describe_source(info: &VideoInfo) -> String {
    format!(
        "{}x{} {} {}bit {:.1}s{}",
        info.width,
        info.height,
        info.codec_name,
        info.bit_depth,
        info.duration_secs,
        if info.hdr10.is_some() { " HDR10" } else { "" }
    )
}

fn format_duration(total_secs: f64) -> String {
    let total = total_secs.max(0.0).round() as u64;
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let seconds = total % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

fn path_str(path: &Path) -> String {
    path.display().to_string()
}

fn shell_join(args: &[String]) -> String {
    args.iter()
        .map(|arg| {
            if arg.contains(' ') || arg.contains('"') {
                format!("\"{}\"", arg.replace('"', "\\\""))
            } else {
                arg.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn parse_rotation(raw: &str) -> Result<u16, String> {
    match raw.trim().parse::<u16>() {
        Ok(value) if matches!(value % 360, 0 | 90 | 180 | 270) => Ok(value % 360),
        _ => Err(format!(
            "invalid rotation `{raw}` (want 0, 90, 180, or 270)"
        )),
    }
}

fn discover_videos(
    sources: &[PathBuf],
    recursive: bool,
    depth: usize,
) -> anyhow::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for source in sources {
        if source.is_file() {
            files.push(source.clone());
            continue;
        }
        if !source.is_dir() {
            anyhow::bail!("source does not exist: {}", source.display());
        }
        let max_depth = if recursive { depth } else { 1 };
        for entry in walkdir::WalkDir::new(source)
            .max_depth(max_depth)
            .into_iter()
            .filter_map(Result::ok)
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let is_video = entry
                .path()
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| {
                    VIDEO_EXTENSIONS
                        .iter()
                        .any(|candidate| candidate.eq_ignore_ascii_case(ext))
                });
            if is_video {
                files.push(entry.into_path());
            }
        }
    }
    files.sort_by(|a, b| natord::compare(&a.display().to_string(), &b.display().to_string()));
    files.dedup();
    Ok(files)
}

fn parse_crop(raw: &str) -> Result<Crop, String> {
    let parts: Vec<u32> = raw
        .split([':', ','])
        .map(|part| {
            part.trim()
                .parse::<u32>()
                .map_err(|_| format!("invalid crop value `{raw}` (want TOP:BOTTOM:LEFT:RIGHT)"))
        })
        .collect::<Result<_, _>>()?;
    match parts.as_slice() {
        [top, bottom, left, right] => Ok(Crop {
            top: *top,
            bottom: *bottom,
            left: *left,
            right: *right,
        }),
        _ => Err(format!(
            "invalid crop `{raw}` (want exactly TOP:BOTTOM:LEFT:RIGHT)"
        )),
    }
}

fn parse_scale(raw: &str) -> Result<(Option<u32>, Option<u32>), String> {
    let normalized = raw.replace(['×', 'X'], "x");
    let (width, height) = normalized
        .split_once('x')
        .ok_or_else(|| format!("invalid scale `{raw}` (want WIDTHxHEIGHT)"))?;
    let parse_side = |side: &str| -> Result<Option<u32>, String> {
        if side.trim().is_empty() || side.trim() == "-2" {
            Ok(None)
        } else {
            side.trim()
                .parse::<u32>()
                .map(Some)
                .map_err(|_| format!("invalid scale dimension `{side}`"))
        }
    };
    let width = parse_side(width)?;
    let height = parse_side(height)?;
    if width.is_none() && height.is_none() {
        return Err("at least one scale dimension is required".to_owned());
    }
    Ok((width, height))
}

#[cfg(test)]
mod tests {
    use super::{parse_crop, parse_scale};

    #[test]
    fn parses_crop_edges() {
        let crop = parse_crop("10:20:5:15").unwrap();
        assert_eq!(
            (crop.top, crop.bottom, crop.left, crop.right),
            (10, 20, 5, 15)
        );
        assert!(parse_crop("10:20:5").is_err());
        assert!(parse_crop("a:b:c:d").is_err());
    }

    #[test]
    fn parses_scale_sides_and_allows_aspect_preserving_gaps() {
        assert_eq!(parse_scale("1920x1080").unwrap(), (Some(1920), Some(1080)));
        assert_eq!(parse_scale("1280x").unwrap(), (Some(1280), None));
        assert_eq!(parse_scale("x720").unwrap(), (None, Some(720)));
        assert_eq!(parse_scale("1920×1080").unwrap(), (Some(1920), Some(1080)));
        assert!(parse_scale("x").is_err());
    }
}
