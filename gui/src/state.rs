//! Application state and the actions that mutate it: source probing, encoder
//! settings, the queue runner, history, profiles, configuration, and dialogs.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crossbeam_channel::{Receiver, TryRecvError};
use gpui::{AppContext, Context, Image, ImageFormat, PathPromptOptions};
use media_forge::video::encoders::tracks::{
    AudioAction, AudioTrackSelection, SubtitleTrackSelection,
};
use media_forge::video::{
    CancelToken, Config, Crop, EncodeProgress, EncodeStatus, EncoderKind, FilterSpec, History,
    HistoryStatus, Job, JobStatus, Profiles, Queue, Trim, VideoInfo,
};

use crate::text_input::{InputOutcome, TextInput};
use crate::worker::{RunTarget, UiMessage, spawn_run};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Convert,
    Queue,
    History,
    Profiles,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Field {
    Source,
    NamingTemplate,
    OutputDir,
    Start,
    End,
    CropTop,
    CropBottom,
    CropLeft,
    CropRight,
    ScaleWidth,
    ScaleHeight,
    Quantizer,
    Bitrate,
    VtQuality,
    AudioLangs,
    SubtitleLangs,
    ProfileName,
    FfmpegPath,
    FfprobePath,
}

pub struct SourceState {
    pub path: Option<String>,
    pub info: Option<VideoInfo>,
    pub probing: bool,
    pub thumbnail: Option<Arc<Image>>,
    pub thumbnail_pending: bool,
    pub scrub: f64,
    pub error: Option<String>,
    /// Incremented per requested source; stale probe/thumbnail results are
    /// discarded when a newer source was loaded while they were in flight.
    pub generation: u64,
    pub thumb_request: u64,
}

impl Default for SourceState {
    fn default() -> Self {
        Self {
            path: None,
            info: None,
            probing: false,
            thumbnail: None,
            thumbnail_pending: false,
            scrub: 0.0,
            error: None,
            generation: 0,
            thumb_request: 0,
        }
    }
}

#[derive(Default)]
pub struct DirectState {
    pub status: Option<EncodeStatus>,
    pub progress: Option<EncodeProgress>,
    pub output: Option<String>,
    pub log: Vec<String>,
}

#[derive(Default)]
pub struct ToolState {
    pub ffmpeg: Option<media_forge::video::tools::ToolStatus>,
    pub ffprobe: Option<media_forge::video::tools::ToolStatus>,
    pub nvenc: Option<bool>,
    pub detecting: bool,
}

pub struct ActiveRun {
    pub target: RunTarget,
    pub cancel: CancelToken,
    pub source: String,
}

pub struct StatusMessage {
    pub text: String,
    pub error: bool,
}

pub struct MediaForgeApp {
    pub page: Page,
    pub config: Config,
    pub tools: ToolState,
    pub source: SourceState,
    pub settings: EncoderKind,
    pub filters: FilterSpec,
    pub trim: Trim,
    pub audio_tracks: Vec<AudioTrackSelection>,
    pub subtitle_tracks: Vec<SubtitleTrackSelection>,
    pub direct: DirectState,
    pub queue: Queue,
    pub queue_progress: HashMap<String, EncodeProgress>,
    pub queue_logs: HashMap<String, Vec<String>>,
    pub queue_expanded: HashSet<String>,
    pub hide_nal: bool,
    pub queue_groups: [bool; 4],
    pub history: History,
    pub history_images: HashMap<String, Arc<Image>>,
    pub history_expanded: HashSet<String>,
    pub profiles: Profiles,
    pub profile_expanded: HashSet<String>,
    pub active: Option<ActiveRun>,
    pub worker_rx: Option<Receiver<UiMessage>>,
    pub preview: Vec<Vec<String>>,
    pub fields: HashMap<Field, TextInput>,
    pub status: Option<StatusMessage>,
}

impl MediaForgeApp {
    pub fn new(cx: &mut Context<Self>, initial_source: Option<String>) -> Self {
        let mut config = Config::load();
        config.ui_scale = crate::theme::clamp_ui_scale(config.ui_scale);
        let queue = Queue::load();
        let history = History::load();
        let profiles = Profiles::load();
        let settings =
            EncoderKind::X265(media_forge::video::encoders::x265::X265Settings::default());
        let mut fields = HashMap::new();
        let mut add = |field: Field, value: String, placeholder: &str| {
            fields.insert(field, TextInput::new(cx, value, placeholder));
        };
        add(
            Field::Source,
            String::new(),
            "Choose or paste a video file path",
        );
        add(
            Field::NamingTemplate,
            config.output_naming_template.clone(),
            "{source}-{encoder}",
        );
        add(
            Field::OutputDir,
            config
                .default_output_dir
                .as_ref()
                .map(|path| path.display().to_string())
                .unwrap_or_default(),
            "Next to the source file",
        );
        add(Field::Start, String::new(), "0");
        add(Field::End, String::new(), "duration");
        for (field, placeholder) in [
            (Field::CropTop, "top"),
            (Field::CropBottom, "bottom"),
            (Field::CropLeft, "left"),
            (Field::CropRight, "right"),
            (Field::ScaleWidth, "width"),
            (Field::ScaleHeight, "height"),
        ] {
            add(field, String::new(), placeholder);
        }
        add(Field::Quantizer, "22".to_owned(), "CRF");
        add(Field::Bitrate, String::new(), "4000");
        add(Field::VtQuality, "60".to_owned(), "0–100");
        add(
            Field::AudioLangs,
            config.default_audio_languages.join(", "),
            "eng, jpn — empty keeps all",
        );
        add(
            Field::SubtitleLangs,
            config.default_subtitle_languages.join(", "),
            "eng — empty keeps all",
        );
        add(Field::ProfileName, String::new(), "Profile name");
        add(
            Field::FfmpegPath,
            config
                .ffmpeg_path
                .as_ref()
                .map(|path| path.display().to_string())
                .unwrap_or_default(),
            "Auto-detect from PATH",
        );
        add(
            Field::FfprobePath,
            config
                .ffprobe_path
                .as_ref()
                .map(|path| path.display().to_string())
                .unwrap_or_default(),
            "Auto-detect from PATH",
        );

        let mut history_images = HashMap::new();
        for entry in &history.entries {
            if let Some(image) = decode_data_uri(entry.thumbnail.as_deref()) {
                history_images.insert(entry.id.clone(), image);
            }
        }

        let mut app = Self {
            page: Page::Convert,
            config,
            tools: ToolState::default(),
            source: SourceState::default(),
            settings,
            filters: FilterSpec::default(),
            trim: Trim::default(),
            audio_tracks: Vec::new(),
            subtitle_tracks: Vec::new(),
            direct: DirectState::default(),
            queue,
            queue_progress: HashMap::new(),
            queue_logs: HashMap::new(),
            queue_expanded: HashSet::new(),
            hide_nal: true,
            queue_groups: [true, true, true, true],
            history,
            history_images,
            history_expanded: HashSet::new(),
            profiles,
            profile_expanded: HashSet::new(),
            active: None,
            worker_rx: None,
            preview: Vec::new(),
            fields,
            status: None,
        };
        app.sync_encoder_fields();
        app.detect_tools(cx);
        app.dispatch_queue(cx);
        if let Some(path) = initial_source {
            if let Some(field) = app.fields.get_mut(&Field::Source) {
                field.set_value(path.clone());
            }
            app.load_source(path, cx);
        }
        app
    }

    pub fn field(&self, field: Field) -> &TextInput {
        self.fields.get(&field).expect("field exists")
    }

    fn field_value(&self, field: Field) -> String {
        self.field(field).value.clone()
    }

    pub fn set_status(&mut self, text: impl Into<String>, error: bool) {
        self.status = Some(StatusMessage {
            text: text.into(),
            error,
        });
    }

    // ------------------------------------------------------------------
    // Text fields
    // ------------------------------------------------------------------

    pub fn on_field_key(
        &mut self,
        field: Field,
        event: &gpui::KeyDownEvent,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.key == "v"
            && (event.keystroke.modifiers.control || event.keystroke.modifiers.platform)
        {
            if let Some(item) = cx.read_from_clipboard()
                && let Some(text) = item.text()
                && let Some(input) = self.fields.get_mut(&field)
            {
                input.insert_str(&text.replace(['\n', '\r'], ""));
                self.field_edited(field, false, cx);
            }
            return;
        }
        let outcome = self
            .fields
            .get_mut(&field)
            .map(|input| input.handle_key(event))
            .unwrap_or(InputOutcome::Ignored);
        match outcome {
            InputOutcome::Changed => self.field_edited(field, false, cx),
            InputOutcome::Committed => self.field_edited(field, true, cx),
            InputOutcome::Ignored => {}
        }
    }

    fn field_edited(&mut self, field: Field, commit: bool, cx: &mut Context<Self>) {
        let value = self.field_value(field);
        match field {
            Field::Source => {
                if commit {
                    self.load_source(value, cx);
                }
            }
            Field::Start => {
                self.trim.start_time = parse_optional_f64(&value);
                self.refresh_preview();
            }
            Field::End => {
                self.trim.end_time = parse_optional_f64(&value);
                self.refresh_preview();
            }
            Field::Quantizer => {
                if let Some(crf) = parse_optional_f32(&value) {
                    set_crf(&mut self.settings, crf);
                    self.refresh_preview();
                }
            }
            Field::Bitrate => {
                set_bitrate(&mut self.settings, parse_optional_u32(&value));
                self.refresh_preview();
            }
            Field::VtQuality => {
                if let Some(quality) = parse_optional_f32(&value) {
                    set_vt_quality(&mut self.settings, quality.clamp(0.0, 100.0));
                    self.refresh_preview();
                }
            }
            Field::CropTop | Field::CropBottom | Field::CropLeft | Field::CropRight => {
                if let Some(crop) = self.filters.crop.as_mut() {
                    match field {
                        Field::CropTop => crop.top = parse_u32_or_zero(&value),
                        Field::CropBottom => crop.bottom = parse_u32_or_zero(&value),
                        Field::CropLeft => crop.left = parse_u32_or_zero(&value),
                        Field::CropRight => crop.right = parse_u32_or_zero(&value),
                        _ => {}
                    }
                }
                self.refresh_preview();
            }
            Field::ScaleWidth => {
                self.filters.scale_width = parse_optional_u32(&value);
                self.refresh_preview();
            }
            Field::ScaleHeight => {
                self.filters.scale_height = parse_optional_u32(&value);
                self.refresh_preview();
            }
            Field::NamingTemplate => {
                self.config.output_naming_template = value;
                if commit {
                    self.persist_config();
                }
                self.refresh_preview();
            }
            Field::OutputDir => {
                self.config.default_output_dir = non_empty_path(&value);
                if commit {
                    self.persist_config();
                }
                self.refresh_preview();
            }
            Field::AudioLangs => {
                self.config.default_audio_languages = parse_languages(&value);
                if commit {
                    self.persist_config();
                    self.reset_tracks();
                }
            }
            Field::SubtitleLangs => {
                self.config.default_subtitle_languages = parse_languages(&value);
                if commit {
                    self.persist_config();
                    self.reset_tracks();
                }
            }
            Field::FfmpegPath => {
                self.config.ffmpeg_path = non_empty_path(&value);
                if commit {
                    self.persist_config();
                    self.detect_tools(cx);
                }
            }
            Field::FfprobePath => {
                self.config.ffprobe_path = non_empty_path(&value);
                if commit {
                    self.persist_config();
                    self.detect_tools(cx);
                }
            }
            Field::ProfileName => {}
        }
        cx.notify();
    }

    fn sync_encoder_fields(&mut self) {
        match &self.settings {
            EncoderKind::X265(settings) => {
                set_field(&mut self.fields, Field::Quantizer, trim_float(settings.crf));
                set_field(
                    &mut self.fields,
                    Field::Bitrate,
                    settings
                        .target_bitrate_kbps
                        .map(|kbps| kbps.to_string())
                        .unwrap_or_default(),
                );
            }
            EncoderKind::X264(settings) => {
                set_field(&mut self.fields, Field::Quantizer, trim_float(settings.crf));
                set_field(
                    &mut self.fields,
                    Field::Bitrate,
                    settings
                        .target_bitrate_kbps
                        .map(|kbps| kbps.to_string())
                        .unwrap_or_default(),
                );
            }
            EncoderKind::SvtAv1(settings) => {
                set_field(&mut self.fields, Field::Quantizer, trim_float(settings.crf));
                set_field(
                    &mut self.fields,
                    Field::Bitrate,
                    settings
                        .target_bitrate_kbps
                        .map(|kbps| kbps.to_string())
                        .unwrap_or_default(),
                );
            }
            EncoderKind::H264Videotoolbox(settings) => {
                set_field(
                    &mut self.fields,
                    Field::VtQuality,
                    trim_float(settings.quality),
                );
            }
            EncoderKind::HevcVideotoolbox(settings) => {
                set_field(
                    &mut self.fields,
                    Field::VtQuality,
                    trim_float(settings.quality),
                );
            }
        }
    }

    pub fn select_encoder(&mut self, kind: EncoderKind, cx: &mut Context<Self>) {
        self.settings = kind;
        self.sync_encoder_fields();
        self.refresh_preview();
        cx.notify();
    }

    // ------------------------------------------------------------------
    // Source probing
    // ------------------------------------------------------------------

    pub fn browse_source(&mut self, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose a video file".into()),
        });
        cx.spawn(async move |this, cx| match receiver.await {
            Ok(Ok(Some(mut paths))) => {
                if let Some(path) = paths.drain(..).next() {
                    let text = path.display().to_string();
                    this.update(cx, |app, cx| {
                        if let Some(field) = app.fields.get_mut(&Field::Source) {
                            field.set_value(text.clone());
                        }
                        app.load_source(text, cx);
                    })
                    .ok();
                }
            }
            Ok(Err(error)) => {
                this.update(cx, |app, cx| {
                    app.set_status(format!("File dialog failed: {error}"), true);
                    cx.notify();
                })
                .ok();
            }
            _ => {}
        })
        .detach();
    }

    pub fn load_source_field(&mut self, cx: &mut Context<Self>) {
        let path = self.field_value(Field::Source);
        self.load_source(path, cx);
    }

    pub fn load_source(&mut self, path: String, cx: &mut Context<Self>) {
        if path.trim().is_empty() {
            self.source = SourceState::default();
            self.audio_tracks.clear();
            self.subtitle_tracks.clear();
            self.preview.clear();
            cx.notify();
            return;
        }
        let path = path.trim().to_owned();
        if !Path::new(&path).is_file() {
            self.source.path = Some(path.clone());
            self.source.error = Some(format!("File not found: {path}"));
            self.source.probing = false;
            cx.notify();
            return;
        }
        let generation = self.source.generation + 1;
        self.source = SourceState {
            path: Some(path.clone()),
            probing: true,
            generation,
            ..SourceState::default()
        };
        self.audio_tracks.clear();
        self.subtitle_tracks.clear();
        self.preview.clear();
        let ffprobe = media_forge::video::tools::ffprobe_path(&self.config).ok();
        let ffmpeg = media_forge::video::tools::ffmpeg_path(&self.config).ok();
        let Some(ffprobe) = ffprobe else {
            self.source.probing = false;
            self.source.error = Some("FFprobe not found — set its path in Settings".to_owned());
            cx.notify();
            return;
        };
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let info = media_forge::video::probe::probe_video(&ffprobe, &path)?;
                    let thumbnail = ffmpeg.as_deref().and_then(|ffmpeg| {
                        media_forge::video::thumbnail::generate_thumbnail_jpeg(ffmpeg, &path, 0.0)
                            .ok()
                    });
                    Ok::<_, String>((info, thumbnail))
                })
                .await;
            this.update(cx, |app, cx| {
                app.finish_probe(result, generation, cx);
            })
            .ok();
        })
        .detach();
    }

    fn finish_probe(
        &mut self,
        result: Result<(VideoInfo, Option<Vec<u8>>), String>,
        generation: u64,
        cx: &mut Context<Self>,
    ) {
        if generation != self.source.generation {
            return;
        }
        self.source.probing = false;
        match result {
            Ok((info, thumbnail)) => {
                self.source.info = Some(info);
                self.source.thumbnail =
                    thumbnail.map(|bytes| Arc::new(Image::from_bytes(ImageFormat::Jpeg, bytes)));
                self.source.error = None;
                self.source.scrub = 0.0;
                self.reset_tracks();
                self.refresh_preview();
                self.set_status("Source loaded", false);
            }
            Err(error) => {
                self.source.info = None;
                self.source.error = Some(error.clone());
                self.set_status(error, true);
            }
        }
        cx.notify();
    }

    fn reset_tracks(&mut self) {
        self.audio_tracks = media_forge::video::ops::default_audio_selections(
            self.source.info.as_ref(),
            &self.config.default_audio_languages,
        );
        self.subtitle_tracks = media_forge::video::ops::default_subtitle_selections(
            self.source.info.as_ref(),
            &self.config.default_subtitle_languages,
        );
    }

    pub fn seek_by(&mut self, delta: f64, cx: &mut Context<Self>) {
        let Some(info) = self.source.info.as_ref() else {
            return;
        };
        let duration = info.duration_secs.max(0.0);
        let next = (self.source.scrub + delta).clamp(0.0, duration);
        self.source.scrub = next;
        self.refresh_thumbnail(cx);
    }

    pub fn refresh_thumbnail(&mut self, cx: &mut Context<Self>) {
        let (Some(path), true) = (self.source.path.clone(), self.source.info.is_some()) else {
            return;
        };
        let Some(ffmpeg) = media_forge::video::tools::ffmpeg_path(&self.config).ok() else {
            return;
        };
        let at = self.source.scrub;
        let generation = self.source.generation;
        self.source.thumb_request += 1;
        let request = self.source.thumb_request;
        self.source.thumbnail_pending = true;
        cx.spawn(async move |this, cx| {
            let bytes = cx
                .background_spawn(async move {
                    media_forge::video::thumbnail::generate_thumbnail_jpeg(&ffmpeg, &path, at)
                })
                .await;
            this.update(cx, |app, cx| {
                if app.source.generation != generation || app.source.thumb_request != request {
                    return;
                }
                app.source.thumbnail_pending = false;
                if let Ok(bytes) = bytes {
                    app.source.thumbnail =
                        Some(Arc::new(Image::from_bytes(ImageFormat::Jpeg, bytes)));
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    // ------------------------------------------------------------------
    // Encoding context / preview
    // ------------------------------------------------------------------

    pub fn refresh_preview(&mut self) {
        let Some(path) = self.source.path.clone() else {
            self.preview.clear();
            return;
        };
        let ffmpeg = media_forge::video::tools::ffmpeg_path(&self.config)
            .unwrap_or_else(|_| PathBuf::from("ffmpeg"));
        self.preview = media_forge::video::ops::preview_command(
            &ffmpeg,
            &path,
            &self.settings,
            self.filters.clone(),
            self.trim,
            self.audio_tracks.clone(),
            self.subtitle_tracks.clone(),
            self.source.info.as_ref(),
            &self.config.output_naming_template,
            self.config.default_output_dir.as_deref(),
        );
    }

    pub fn derived_output_path(&self) -> Option<String> {
        let path = self.source.path.as_ref()?;
        Some(media_forge::video::ops::build_output_path(
            &self.config.output_naming_template,
            path,
            &self.settings,
            &self.filters,
            self.source.info.as_ref(),
            self.config.default_output_dir.as_deref(),
        ))
    }

    fn build_current_job(&self) -> Result<Job, String> {
        let path = self
            .source
            .path
            .clone()
            .ok_or_else(|| "choose a source first".to_owned())?;
        let info = self
            .source
            .info
            .clone()
            .ok_or_else(|| "the source hasn't finished probing yet".to_owned())?;
        let output = media_forge::video::ops::build_output_path(
            &self.config.output_naming_template,
            &path,
            &self.settings,
            &self.filters,
            self.source.info.as_ref(),
            self.config.default_output_dir.as_deref(),
        );
        Ok(Job::new(
            path,
            output,
            info.duration_secs,
            self.settings.clone(),
            self.filters.clone(),
            self.trim,
            self.audio_tracks.clone(),
            self.subtitle_tracks.clone(),
            Some(info),
        ))
    }

    pub fn enqueue_current(&mut self, cx: &mut Context<Self>) {
        match self.build_current_job() {
            Ok(job) => {
                self.queue.jobs.push(job);
                if let Err(error) = self.queue.save() {
                    self.set_status(error, true);
                } else {
                    self.set_status("Added to queue", false);
                }
                self.page = Page::Queue;
                self.dispatch_queue(cx);
            }
            Err(error) => self.set_status(error, true),
        }
        cx.notify();
    }

    pub fn start_direct(&mut self, cx: &mut Context<Self>) {
        if self.active.is_some() {
            self.set_status("An encode is already running", true);
            cx.notify();
            return;
        }
        match self.build_current_job() {
            Ok(job) => {
                self.direct = DirectState {
                    output: Some(job.output.clone()),
                    ..DirectState::default()
                };
                self.start_run(job, RunTarget::Direct, cx);
            }
            Err(error) => self.set_status(error, true),
        }
        cx.notify();
    }

    // ------------------------------------------------------------------
    // Queue runner
    // ------------------------------------------------------------------

    pub fn dispatch_queue(&mut self, cx: &mut Context<Self>) {
        if self.active.is_some() || self.queue.paused {
            return;
        }
        while let Some(job) = self.queue.start_next() {
            let id = job.id.clone();
            if let Err(error) = self.queue.save() {
                self.set_status(error, true);
                break;
            }
            self.queue_logs.insert(id.clone(), Vec::new());
            if self.start_run(job, RunTarget::Job(id), cx) {
                break;
            }
        }
    }

    fn start_run(&mut self, job: Job, target: RunTarget, cx: &mut Context<Self>) -> bool {
        let ffmpeg = media_forge::video::tools::ffmpeg_path(&self.config);
        let ffprobe = media_forge::video::tools::ffprobe_path(&self.config);
        let (Ok(ffmpeg), Ok(ffprobe)) = (ffmpeg, ffprobe) else {
            let message = "FFmpeg/FFprobe not found — set their paths in Settings".to_owned();
            self.fail_without_worker(&target, &message);
            return false;
        };

        let cancel = CancelToken::new();
        let (sender, receiver) = crossbeam_channel::unbounded();
        self.worker_rx = Some(receiver);
        self.active = Some(ActiveRun {
            target: target.clone(),
            cancel: cancel.clone(),
            source: job.source.clone(),
        });
        if target == RunTarget::Direct {
            self.direct.status = None;
            self.direct.progress = Some(EncodeProgress::default());
            self.direct.log.clear();
        }
        spawn_run(job, target, ffmpeg, ffprobe, sender, cancel);
        self.poll_worker(cx);
        true
    }

    fn fail_without_worker(&mut self, target: &RunTarget, message: &str) {
        match target {
            RunTarget::Direct => {
                self.direct.status = Some(EncodeStatus::Failed {
                    message: message.to_owned(),
                });
            }
            RunTarget::Job(id) => {
                self.queue.finish(
                    id,
                    JobStatus::Failed {
                        message: message.to_owned(),
                    },
                );
                let _ = self.queue.save();
                let failed = self.queue.jobs.iter().find(|job| &job.id == id).map(|job| {
                    (
                        job.source.clone(),
                        job.output.clone(),
                        job.settings.clone(),
                        job.filters.clone(),
                    )
                });
                if let Some((source, output, settings, filters)) = failed {
                    self.record_history(
                        source,
                        output,
                        settings,
                        filters,
                        HistoryStatus::Failed {
                            message: message.to_owned(),
                        },
                        None,
                    );
                }
            }
        }
        self.set_status(message, true);
    }

    fn poll_worker(&mut self, cx: &mut Context<Self>) {
        let Some(receiver) = self.worker_rx.take() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            loop {
                let mut finished = false;
                let mut disconnected = false;
                this.update(cx, |app, cx| {
                    loop {
                        match receiver.try_recv() {
                            Ok(message) => {
                                if app.apply_message(message, cx) {
                                    finished = true;
                                }
                            }
                            Err(TryRecvError::Empty) => break,
                            Err(TryRecvError::Disconnected) => {
                                disconnected = true;
                                break;
                            }
                        }
                    }
                    cx.notify();
                })
                .ok();
                if finished || disconnected {
                    if disconnected {
                        this.update(cx, |app, cx| {
                            if app.active.is_some() {
                                app.active = None;
                                app.set_status("Encode worker disconnected", true);
                                app.dispatch_queue(cx);
                            }
                            cx.notify();
                        })
                        .ok();
                    }
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(80))
                    .await;
            }
        })
        .detach();
    }

    fn apply_message(&mut self, message: UiMessage, cx: &mut Context<Self>) -> bool {
        match message {
            UiMessage::Progress { target, progress } => {
                match target {
                    RunTarget::Direct => self.direct.progress = Some(progress),
                    RunTarget::Job(id) => {
                        self.queue_progress.insert(id, progress);
                    }
                }
                false
            }
            UiMessage::Log { target, line } => {
                match target {
                    RunTarget::Direct => push_log(&mut self.direct.log, &line),
                    RunTarget::Job(id) => {
                        let log = self.queue_logs.entry(id).or_default();
                        push_log(log, &line);
                    }
                }
                false
            }
            UiMessage::Finished {
                target,
                status,
                output,
                size,
                thumbnail,
                source,
                settings,
                filters,
            } => {
                match &target {
                    RunTarget::Direct => {
                        self.direct.status = Some(status.clone());
                        self.direct.output = Some(output.clone());
                        if status.is_completed() {
                            self.set_status("Encode complete", false);
                        } else if let EncodeStatus::Failed { message } = &status {
                            self.set_status(message.clone(), true);
                        }
                    }
                    RunTarget::Job(id) => {
                        let job_status = match &status {
                            EncodeStatus::Completed => JobStatus::Completed,
                            EncodeStatus::Failed { message } => JobStatus::Failed {
                                message: message.clone(),
                            },
                            EncodeStatus::Cancelled => JobStatus::Cancelled,
                        };
                        self.queue.finish(id, job_status);
                        if let Some(job) = self.queue.jobs.iter_mut().find(|job| &job.id == id) {
                            job.output = output.clone();
                            if size.is_some() {
                                job.output_size_bytes = size;
                            }
                        }
                        if let Err(error) = self.queue.save() {
                            self.set_status(error, true);
                        }
                        self.queue_progress.remove(id);
                        if status.is_completed() {
                            self.set_status("Encode complete", false);
                        } else if let EncodeStatus::Failed { message } = &status {
                            self.set_status(message.clone(), true);
                        }
                    }
                }

                match &status {
                    EncodeStatus::Completed => {
                        self.record_history(
                            source,
                            output,
                            settings,
                            filters,
                            HistoryStatus::Completed,
                            thumbnail,
                        );
                    }
                    EncodeStatus::Failed { message } => {
                        self.record_history(
                            source,
                            output,
                            settings,
                            filters,
                            HistoryStatus::Failed {
                                message: message.clone(),
                            },
                            thumbnail,
                        );
                    }
                    EncodeStatus::Cancelled => {}
                }

                self.active = None;
                self.dispatch_queue(cx);
                true
            }
        }
    }

    fn record_history(
        &mut self,
        source: String,
        output: String,
        settings: EncoderKind,
        filters: FilterSpec,
        status: HistoryStatus,
        thumbnail: Option<String>,
    ) {
        let image = decode_data_uri(thumbnail.as_deref());
        self.history
            .record(source, output, settings, filters, status, thumbnail);
        if let Some(entry) = self.history.entries.first()
            && let Some(image) = image
        {
            self.history_images.insert(entry.id.clone(), image);
        }
        let _ = self.history.save();
    }

    pub fn cancel_active(&mut self, cx: &mut Context<Self>) {
        if let Some(active) = &self.active {
            active.cancel.cancel();
            self.set_status("Cancelling…", false);
            cx.notify();
        }
    }

    pub fn cancel_job(&mut self, id: &str, cx: &mut Context<Self>) {
        if self
            .active
            .as_ref()
            .is_some_and(|active| matches!(&active.target, RunTarget::Job(job_id) if job_id == id))
        {
            self.cancel_active(cx);
            return;
        }
        if let Some(job) = self.queue.jobs.iter_mut().find(|job| job.id == id)
            && matches!(job.status, JobStatus::Queued)
        {
            job.status = JobStatus::Cancelled;
            let _ = self.queue.save();
        }
        cx.notify();
    }

    pub fn remove_job(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Err(error) = self.queue.remove(id) {
            self.set_status(error, true);
        }
        self.queue_progress.remove(id);
        self.queue_logs.remove(id);
        self.queue_expanded.remove(id);
        cx.notify();
    }

    pub fn move_job(&mut self, id: &str, direction: &str, cx: &mut Context<Self>) {
        if let Err(error) = self.queue.move_job(id, direction) {
            self.set_status(error, true);
        }
        cx.notify();
    }

    pub fn retry_job(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(job) = self.queue.jobs.iter().find(|job| job.id == id).cloned() else {
            return;
        };
        if matches!(job.status, JobStatus::Running) {
            return;
        }
        let retry = Job::new(
            job.source,
            job.output,
            job.duration_secs,
            job.settings,
            job.filters,
            job.trim,
            job.audio_tracks,
            job.subtitle_tracks,
            job.video_info,
        );
        self.queue.jobs.retain(|existing| existing.id != id);
        self.queue.jobs.push(retry);
        let _ = self.queue.save();
        self.dispatch_queue(cx);
        cx.notify();
    }

    pub fn clear_completed(&mut self, cx: &mut Context<Self>) {
        self.queue
            .jobs
            .retain(|job| !matches!(job.status, JobStatus::Completed));
        let _ = self.queue.save();
        cx.notify();
    }

    pub fn pause_queue(&mut self, cx: &mut Context<Self>) {
        self.queue.paused = true;
        let _ = self.queue.save();
        cx.notify();
    }

    pub fn resume_queue(&mut self, cx: &mut Context<Self>) {
        self.queue.paused = false;
        let _ = self.queue.save();
        self.dispatch_queue(cx);
        cx.notify();
    }

    pub fn export_queue(&mut self, cx: &mut Context<Self>) {
        let directory = Queue::file_path()
            .and_then(|path| path.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("."));
        let receiver = cx.prompt_for_new_path(&directory, Some("queue.json"));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(path))) = receiver.await {
                this.update(cx, |app, cx| {
                    match app.queue.save_to(&path) {
                        Ok(()) => app.set_status(format!("Saved {}", path.display()), false),
                        Err(error) => app.set_status(error, true),
                    }
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    pub fn import_queue(&mut self, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Load a queue file".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut paths))) = receiver.await
                && let Some(path) = paths.drain(..).next()
                && let Ok(contents) = std::fs::read_to_string(&path)
            {
                this.update(cx, |app, cx| {
                    match serde_json::from_str::<Queue>(&contents) {
                        Ok(imported) => {
                            match app.queue.merge_imported(imported.jobs) {
                                Ok(()) => app.set_status("Queue loaded", false),
                                Err(error) => app.set_status(error, true),
                            }
                            app.dispatch_queue(cx);
                        }
                        Err(error) => app.set_status(format!("Invalid queue file: {error}"), true),
                    }
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    // ------------------------------------------------------------------
    // History
    // ------------------------------------------------------------------

    pub fn clear_history(&mut self, cx: &mut Context<Self>) {
        let _ = self.history.clear();
        self.history_images.clear();
        cx.notify();
    }

    pub fn toggle_history_expanded(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.history_expanded.remove(id) {
            self.history_expanded.insert(id.to_owned());
        }
        cx.notify();
    }

    pub fn delete_history(&mut self, id: &str, cx: &mut Context<Self>) {
        let _ = self.history.remove(id);
        self.history_images.remove(id);
        cx.notify();
    }

    pub fn apply_history(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some((settings, filters)) = self.history.apply(id) {
            self.settings = settings;
            self.filters = filters;
            self.sync_encoder_fields();
            self.sync_crop_fields();
            self.sync_scale_fields();
            self.refresh_preview();
            self.page = Page::Convert;
            self.set_status("History settings applied", false);
            cx.notify();
        }
    }

    // ------------------------------------------------------------------
    // Profiles
    // ------------------------------------------------------------------

    pub fn save_current_profile(&mut self, cx: &mut Context<Self>) {
        let name = self.field_value(Field::ProfileName).trim().to_owned();
        let name = if name.is_empty() {
            "New Profile".to_owned()
        } else {
            name
        };
        match self.profiles.save_profile(
            None,
            name,
            self.settings.clone(),
            self.filters.clone(),
            Vec::new(),
        ) {
            Ok(()) => {
                set_field(&mut self.fields, Field::ProfileName, String::new());
                self.set_status("Profile saved", false);
            }
            Err(error) => self.set_status(error, true),
        }
        cx.notify();
    }

    pub fn apply_profile(&mut self, id: &str, cx: &mut Context<Self>) {
        let audio = self
            .source
            .info
            .as_ref()
            .map(|info| info.audio_tracks.as_slice())
            .unwrap_or(&[]);
        if let Some(applied) = self.profiles.apply(id, audio) {
            self.settings = applied.settings;
            self.filters = applied.filters;
            self.audio_tracks = applied.audio_tracks;
            self.sync_encoder_fields();
            self.sync_crop_fields();
            self.sync_scale_fields();
            self.refresh_preview();
            self.page = Page::Convert;
            self.set_status("Profile applied", false);
        }
        cx.notify();
    }

    pub fn duplicate_profile(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Err(error) = self.profiles.duplicate(id) {
            self.set_status(error, true);
        }
        cx.notify();
    }

    pub fn delete_profile(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Err(error) = self.profiles.delete(id) {
            self.set_status(error, true);
        }
        self.profile_expanded.remove(id);
        cx.notify();
    }

    pub fn toggle_profile_expanded(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.profile_expanded.remove(id) {
            self.profile_expanded.insert(id.to_owned());
        }
        cx.notify();
    }

    // ------------------------------------------------------------------
    // Settings
    // ------------------------------------------------------------------

    pub fn persist_config(&mut self) {
        if let Err(error) = self.config.save() {
            self.set_status(error, true);
        }
    }

    pub fn browse_output_dir(&mut self, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose an output directory".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut paths))) = receiver.await
                && let Some(path) = paths.drain(..).next()
            {
                this.update(cx, |app, cx| {
                    app.config.default_output_dir = Some(path.clone());
                    set_field(
                        &mut app.fields,
                        Field::OutputDir,
                        path.display().to_string(),
                    );
                    app.persist_config();
                    app.refresh_preview();
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    pub fn browse_tool(&mut self, ffprobe: bool, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(
                if ffprobe {
                    "Choose the ffprobe binary"
                } else {
                    "Choose the ffmpeg binary"
                }
                .into(),
            ),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut paths))) = receiver.await
                && let Some(path) = paths.drain(..).next()
            {
                this.update(cx, |app, cx| {
                    if ffprobe {
                        app.config.ffprobe_path = Some(path.clone());
                        set_field(
                            &mut app.fields,
                            Field::FfprobePath,
                            path.display().to_string(),
                        );
                    } else {
                        app.config.ffmpeg_path = Some(path.clone());
                        set_field(
                            &mut app.fields,
                            Field::FfmpegPath,
                            path.display().to_string(),
                        );
                    }
                    app.persist_config();
                    app.detect_tools(cx);
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    pub fn reset_naming_template(&mut self, cx: &mut Context<Self>) {
        let template = media_forge::video::config::default_naming_template();
        self.config.output_naming_template.clone_from(&template);
        set_field(&mut self.fields, Field::NamingTemplate, template);
        self.persist_config();
        self.refresh_preview();
        cx.notify();
    }

    pub fn insert_naming_variable(&mut self, name: &str, cx: &mut Context<Self>) {
        if let Some(input) = self.fields.get_mut(&Field::NamingTemplate) {
            input.insert_str(&format!("{{{name}}}"));
            self.config.output_naming_template = input.value.clone();
        }
        self.persist_config();
        self.refresh_preview();
        cx.notify();
    }

    pub fn reset_output_dir(&mut self, cx: &mut Context<Self>) {
        self.config.default_output_dir = None;
        set_field(&mut self.fields, Field::OutputDir, String::new());
        self.persist_config();
        self.refresh_preview();
        cx.notify();
    }

    pub fn set_log_level(&mut self, level: media_forge::video::LogLevel, cx: &mut Context<Self>) {
        self.config.log_level = level;
        self.persist_config();
        cx.notify();
    }

    pub fn toggle_check_updates(&mut self, cx: &mut Context<Self>) {
        self.config.check_for_updates = !self.config.check_for_updates;
        self.persist_config();
        cx.notify();
    }

    pub fn compact(&self) -> bool {
        self.config.ui_density == media_forge::video::UiDensity::Compact
    }

    pub fn set_ui_scale(&mut self, scale: f32, cx: &mut Context<Self>) {
        self.config.ui_scale = crate::theme::clamp_ui_scale(scale);
        self.persist_config();
        cx.notify();
    }

    pub fn set_density(&mut self, compact: bool, cx: &mut Context<Self>) {
        self.config.ui_density = if compact {
            media_forge::video::UiDensity::Compact
        } else {
            media_forge::video::UiDensity::Comfortable
        };
        self.persist_config();
        cx.notify();
    }

    pub fn toggle_audio_codec(&mut self, codec: &str, enabled: bool, cx: &mut Context<Self>) {
        let codecs = &mut self.config.disabled_audio_codecs;
        if enabled {
            codecs.retain(|existing| existing != codec);
        } else if !codecs.iter().any(|existing| existing == codec) {
            codecs.push(codec.to_owned());
        }
        self.persist_config();
        cx.notify();
    }

    pub fn save_settings(&mut self, cx: &mut Context<Self>) {
        for field in [
            Field::NamingTemplate,
            Field::OutputDir,
            Field::AudioLangs,
            Field::SubtitleLangs,
            Field::FfmpegPath,
            Field::FfprobePath,
        ] {
            self.field_edited(field, true, cx);
        }
        self.persist_config();
        self.set_status("Settings saved", false);
        cx.notify();
    }

    pub fn detect_tools(&mut self, cx: &mut Context<Self>) {
        self.tools.detecting = true;
        let config = self.config.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let ffmpeg = media_forge::video::tools::detect_tool(
                        "FFmpeg",
                        "ffmpeg",
                        "FFMPEG",
                        config.ffmpeg_path.as_ref(),
                    );
                    let ffprobe = media_forge::video::tools::detect_tool(
                        "FFprobe",
                        "ffprobe",
                        "FFPROBE",
                        config.ffprobe_path.as_ref(),
                    );
                    let nvenc = media_forge::video::tools::ffmpeg_path(&config)
                        .ok()
                        .map(|path| media_forge::video::tools::detect_nvenc(&path));
                    (ffmpeg, ffprobe, nvenc)
                })
                .await;
            this.update(cx, |app, cx| {
                app.tools.ffmpeg = Some(result.0);
                app.tools.ffprobe = Some(result.1);
                app.tools.nvenc = result.2;
                app.tools.detecting = false;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    // ------------------------------------------------------------------
    // View-local mutations
    // ------------------------------------------------------------------

    pub fn set_crop_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if enabled {
            let (width, height) = self
                .source
                .info
                .as_ref()
                .map(|info| (info.width, info.height))
                .unwrap_or((1920, 1080));
            self.filters.crop = Some(Crop {
                top: height / 10,
                bottom: height / 10,
                left: width / 10,
                right: width / 10,
            });
            self.sync_crop_fields();
        } else {
            self.filters.crop = None;
        }
        self.refresh_preview();
        cx.notify();
    }

    pub fn sync_crop_fields(&mut self) {
        let crop = self.filters.crop.clone().unwrap_or_default();
        set_field(&mut self.fields, Field::CropTop, crop.top.to_string());
        set_field(&mut self.fields, Field::CropBottom, crop.bottom.to_string());
        set_field(&mut self.fields, Field::CropLeft, crop.left.to_string());
        set_field(&mut self.fields, Field::CropRight, crop.right.to_string());
    }

    pub fn sync_scale_fields(&mut self) {
        set_field(
            &mut self.fields,
            Field::ScaleWidth,
            self.filters
                .scale_width
                .map(|value| value.to_string())
                .unwrap_or_default(),
        );
        set_field(
            &mut self.fields,
            Field::ScaleHeight,
            self.filters
                .scale_height
                .map(|value| value.to_string())
                .unwrap_or_default(),
        );
    }

    pub fn set_scale(&mut self, width: Option<u32>, height: Option<u32>, cx: &mut Context<Self>) {
        self.filters.scale_width = width;
        self.filters.scale_height = height;
        self.sync_scale_fields();
        self.refresh_preview();
        cx.notify();
    }

    pub fn step_crf(&mut self, delta: f32, cx: &mut Context<Self>) {
        let max = if matches!(self.settings, EncoderKind::SvtAv1(_)) {
            63.0
        } else {
            51.0
        };
        let current = current_crf(&self.settings).unwrap_or(0.0);
        set_crf(&mut self.settings, (current + delta).clamp(0.0, max));
        self.sync_encoder_fields();
        self.refresh_preview();
        cx.notify();
    }

    pub fn set_bitrate_mode(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if enabled {
            let existing = current_bitrate(&self.settings);
            set_bitrate(&mut self.settings, Some(existing.unwrap_or(4000)));
        } else {
            set_bitrate(&mut self.settings, None);
        }
        self.sync_encoder_fields();
        self.refresh_preview();
        cx.notify();
    }

    pub fn step_vt_quality(&mut self, delta: f32, cx: &mut Context<Self>) {
        let current = current_vt_quality(&self.settings).unwrap_or(60.0);
        set_vt_quality(&mut self.settings, (current + delta).clamp(0.0, 100.0));
        self.sync_encoder_fields();
        self.refresh_preview();
        cx.notify();
    }

    pub fn set_svt_speed(&mut self, delta: i8, cx: &mut Context<Self>) {
        if let EncoderKind::SvtAv1(settings) = &mut self.settings {
            let next = i16::from(settings.speed) + i16::from(delta);
            settings.speed = u8::try_from(next.clamp(0, 13)).unwrap_or(settings.speed);
        }
        self.refresh_preview();
        cx.notify();
    }

    pub fn set_preset(&mut self, preset: &str, cx: &mut Context<Self>) {
        match &mut self.settings {
            EncoderKind::X265(settings) => settings.preset = preset.to_owned(),
            EncoderKind::X264(settings) => settings.preset = preset.to_owned(),
            _ => {}
        }
        self.refresh_preview();
        cx.notify();
    }

    pub fn set_tune(&mut self, tune: Option<String>, cx: &mut Context<Self>) {
        match &mut self.settings {
            EncoderKind::X265(settings) => settings.tune = tune,
            EncoderKind::X264(settings) => settings.tune = tune,
            EncoderKind::SvtAv1(settings) => {
                settings.tune = tune.and_then(|value| value.parse().ok());
            }
            _ => {}
        }
        self.refresh_preview();
        cx.notify();
    }

    pub fn set_pix_fmt(&mut self, pix_fmt: &str, cx: &mut Context<Self>) {
        if let EncoderKind::X265(settings) = &mut self.settings {
            settings.pix_fmt = pix_fmt.to_owned();
        }
        self.refresh_preview();
        cx.notify();
    }

    pub fn toggle_two_pass(&mut self, cx: &mut Context<Self>) {
        match &mut self.settings {
            EncoderKind::X265(settings) => settings.two_pass = !settings.two_pass,
            EncoderKind::X264(settings) => settings.two_pass = !settings.two_pass,
            _ => {}
        }
        self.refresh_preview();
        cx.notify();
    }

    pub fn toggle_deinterlace(&mut self, cx: &mut Context<Self>) {
        self.filters.deinterlace = !self.filters.deinterlace;
        self.refresh_preview();
        cx.notify();
    }

    pub fn set_rotate(&mut self, degrees: u16, cx: &mut Context<Self>) {
        self.filters.rotate_degrees = degrees % 360;
        self.refresh_preview();
        cx.notify();
    }

    pub fn set_flip(&mut self, horizontal: bool, vertical: bool, cx: &mut Context<Self>) {
        self.filters.horizontal_flip = horizontal;
        self.filters.vertical_flip = vertical;
        self.refresh_preview();
        cx.notify();
    }

    pub fn toggle_fast_seek(&mut self, cx: &mut Context<Self>) {
        self.trim.fast_seek = !self.trim.fast_seek;
        self.refresh_preview();
        cx.notify();
    }

    pub fn set_trim_from_scrub(&mut self, start: bool, cx: &mut Context<Self>) {
        if start {
            self.trim.start_time = Some(self.source.scrub);
            set_field(
                &mut self.fields,
                Field::Start,
                format!("{:.1}", self.source.scrub),
            );
        } else {
            self.trim.end_time = Some(self.source.scrub);
            set_field(
                &mut self.fields,
                Field::End,
                format!("{:.1}", self.source.scrub),
            );
        }
        self.refresh_preview();
        cx.notify();
    }

    pub fn clear_trim(&mut self, cx: &mut Context<Self>) {
        self.trim = Trim::default();
        set_field(&mut self.fields, Field::Start, String::new());
        set_field(&mut self.fields, Field::End, String::new());
        self.refresh_preview();
        cx.notify();
    }

    pub fn toggle_audio_track(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(track) = self.audio_tracks.get_mut(index) {
            track.enabled = !track.enabled;
        }
        self.refresh_preview();
        cx.notify();
    }

    pub fn set_audio_action(&mut self, index: usize, convert: bool, cx: &mut Context<Self>) {
        if let Some(track) = self.audio_tracks.get_mut(index) {
            track.action = if convert {
                AudioAction::Convert {
                    codec: "aac".to_owned(),
                    quality: 4,
                    downmix: None,
                }
            } else {
                AudioAction::Copy
            };
        }
        self.refresh_preview();
        cx.notify();
    }

    pub fn set_audio_codec(&mut self, index: usize, codec: &str, cx: &mut Context<Self>) {
        if let Some(AudioTrackSelection {
            action: AudioAction::Convert {
                codec: selected, ..
            },
            ..
        }) = self.audio_tracks.get_mut(index)
        {
            *selected = codec.to_owned();
        }
        self.refresh_preview();
        cx.notify();
    }

    pub fn step_audio_quality(&mut self, index: usize, delta: i8, cx: &mut Context<Self>) {
        if let Some(AudioTrackSelection {
            action: AudioAction::Convert { quality, .. },
            ..
        }) = self.audio_tracks.get_mut(index)
        {
            let next = i16::from(*quality) + i16::from(delta);
            *quality = u8::try_from(next.clamp(0, 9)).unwrap_or(*quality);
        }
        self.refresh_preview();
        cx.notify();
    }

    pub fn set_audio_downmix(
        &mut self,
        index: usize,
        downmix: Option<u32>,
        cx: &mut Context<Self>,
    ) {
        if let Some(AudioTrackSelection {
            action: AudioAction::Convert { downmix: value, .. },
            ..
        }) = self.audio_tracks.get_mut(index)
        {
            *value = downmix;
        }
        self.refresh_preview();
        cx.notify();
    }

    pub fn toggle_subtitle_track(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(track) = self.subtitle_tracks.get_mut(index) {
            track.enabled = !track.enabled;
        }
        self.refresh_preview();
        cx.notify();
    }

    pub fn toggle_queue_group(&mut self, group: usize, cx: &mut Context<Self>) {
        if let Some(open) = self.queue_groups.get_mut(group) {
            *open = !*open;
        }
        cx.notify();
    }

    pub fn toggle_queue_expanded(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.queue_expanded.remove(id) {
            self.queue_expanded.insert(id.to_owned());
        }
        cx.notify();
    }

    pub fn toggle_hide_nal(&mut self, cx: &mut Context<Self>) {
        self.hide_nal = !self.hide_nal;
        cx.notify();
    }

    pub fn copy_text(&mut self, text: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
        self.set_status("Copied to clipboard", false);
        cx.notify();
    }

    pub fn reveal_output(&mut self, path: &str, cx: &mut Context<Self>) {
        cx.reveal_path(Path::new(path));
        cx.notify();
    }
}

fn set_field(fields: &mut HashMap<Field, TextInput>, field: Field, value: String) {
    if let Some(input) = fields.get_mut(&field) {
        input.set_value(value);
    }
}

fn parse_optional_f64(value: &str) -> Option<f64> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    value.parse().ok()
}

fn parse_optional_f32(value: &str) -> Option<f32> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    value.parse().ok()
}

fn parse_optional_u32(value: &str) -> Option<u32> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    value.parse().ok()
}

fn parse_u32_or_zero(value: &str) -> u32 {
    value.trim().parse().unwrap_or(0)
}

fn non_empty_path(value: &str) -> Option<PathBuf> {
    let value = value.trim();
    if value.is_empty() {
        None
    } else {
        Some(PathBuf::from(value))
    }
}

fn parse_languages(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(|part| part.trim().to_lowercase())
        .filter(|part| !part.is_empty())
        .collect()
}

fn trim_float(value: f32) -> String {
    let rendered = format!("{value:.2}");
    rendered
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_owned()
}

fn set_crf(settings: &mut EncoderKind, crf: f32) {
    match settings {
        EncoderKind::X265(settings) => settings.crf = crf,
        EncoderKind::X264(settings) => settings.crf = crf,
        EncoderKind::SvtAv1(settings) => settings.crf = crf,
        EncoderKind::H264Videotoolbox(_) | EncoderKind::HevcVideotoolbox(_) => {}
    }
}

fn current_crf(settings: &EncoderKind) -> Option<f32> {
    match settings {
        EncoderKind::X265(settings) => Some(settings.crf),
        EncoderKind::X264(settings) => Some(settings.crf),
        EncoderKind::SvtAv1(settings) => Some(settings.crf),
        EncoderKind::H264Videotoolbox(_) | EncoderKind::HevcVideotoolbox(_) => None,
    }
}

fn set_bitrate(settings: &mut EncoderKind, kbps: Option<u32>) {
    match settings {
        EncoderKind::X265(settings) => settings.target_bitrate_kbps = kbps,
        EncoderKind::X264(settings) => settings.target_bitrate_kbps = kbps,
        EncoderKind::SvtAv1(settings) => settings.target_bitrate_kbps = kbps,
        EncoderKind::H264Videotoolbox(_) | EncoderKind::HevcVideotoolbox(_) => {}
    }
}

fn current_bitrate(settings: &EncoderKind) -> Option<u32> {
    match settings {
        EncoderKind::X265(settings) => settings.target_bitrate_kbps,
        EncoderKind::X264(settings) => settings.target_bitrate_kbps,
        EncoderKind::SvtAv1(settings) => settings.target_bitrate_kbps,
        EncoderKind::H264Videotoolbox(_) | EncoderKind::HevcVideotoolbox(_) => None,
    }
}

fn set_vt_quality(settings: &mut EncoderKind, quality: f32) {
    match settings {
        EncoderKind::H264Videotoolbox(settings) => settings.quality = quality,
        EncoderKind::HevcVideotoolbox(settings) => settings.quality = quality,
        _ => {}
    }
}

fn current_vt_quality(settings: &EncoderKind) -> Option<f32> {
    match settings {
        EncoderKind::H264Videotoolbox(settings) => Some(settings.quality),
        EncoderKind::HevcVideotoolbox(settings) => Some(settings.quality),
        _ => None,
    }
}

fn push_log(log: &mut Vec<String>, line: &str) {
    log.push(line.to_owned());
    if log.len() > 500 {
        let excess = log.len() - 500;
        log.drain(0..excess);
    }
}

fn decode_data_uri(uri: Option<&str>) -> Option<Arc<Image>> {
    use base64::Engine;
    let uri = uri?;
    let encoded = uri.strip_prefix("data:image/jpeg;base64,")?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .ok()?;
    Some(Arc::new(Image::from_bytes(ImageFormat::Jpeg, bytes)))
}
