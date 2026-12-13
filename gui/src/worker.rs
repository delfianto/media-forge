//! Bridge between GPUI's foreground state and a blocking ffmpeg worker thread.

use std::path::PathBuf;
use std::time::SystemTime;

use crossbeam_channel::Sender;
use media_forge::video::encoders::{EncoderKind, EncoderProfile};
use media_forge::video::job::{CancelToken, EncodeEvent, EncodeProgress, EncodeStatus, run_encode};
use media_forge::video::{FilterSpec, Job};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunTarget {
    Direct,
    Job(String),
}

#[derive(Debug)]
pub enum UiMessage {
    Progress {
        target: RunTarget,
        progress: EncodeProgress,
    },
    Log {
        target: RunTarget,
        line: String,
    },
    Finished {
        target: RunTarget,
        status: EncodeStatus,
        output: String,
        size: Option<u64>,
        thumbnail: Option<String>,
        source: String,
        settings: EncoderKind,
        filters: FilterSpec,
    },
}

/// Starts a worker thread for one job. Progress, log lines, and the final
/// status are relayed over `sender`; the caller polls it on the UI thread.
pub fn spawn_run(
    job: Job,
    target: RunTarget,
    ffmpeg: PathBuf,
    ffprobe: PathBuf,
    sender: Sender<UiMessage>,
    cancel: CancelToken,
) {
    std::thread::spawn(move || {
        let context = media_forge::video::ops::build_context(
            job.source.clone(),
            job.output.clone(),
            job.filters.clone(),
            job.trim,
            job.audio_tracks.clone(),
            job.subtitle_tracks.clone(),
            job.video_info.as_ref(),
        );
        let steps = job.settings.build_steps(&context);
        let duration = media_forge::video::ops::trimmed_duration(job.duration_secs, &job.trim);
        let started_at = SystemTime::now();
        if let Some(parent) = std::path::Path::new(&job.output).parent()
            && !parent.as_os_str().is_empty()
        {
            let _ = std::fs::create_dir_all(parent);
        }

        let progress_sender = sender.clone();
        let log_sender = sender.clone();
        let progress_target = target.clone();
        let log_target = target.clone();
        let status = run_encode(
            &ffmpeg,
            &steps,
            duration,
            &cancel,
            move |event| match event {
                EncodeEvent::Progress(progress) => {
                    let _ = progress_sender.send(UiMessage::Progress {
                        target: progress_target.clone(),
                        progress,
                    });
                }
                EncodeEvent::Log(line) => {
                    let _ = log_sender.send(UiMessage::Log {
                        target: log_target.clone(),
                        line,
                    });
                }
            },
        );

        let mut output = job.output.clone();
        let mut thumbnail = None;
        if status.is_completed() {
            output =
                media_forge::video::naming::finalize_output_naming(&ffprobe, &output, started_at);
            thumbnail = media_forge::video::thumbnail::generate_thumbnail_data_uri(
                &ffmpeg,
                &job.source,
                job.trim.start_time.unwrap_or(0.0),
            )
            .ok();
        }
        let size = std::fs::metadata(&output).ok().map(|meta| meta.len());
        let _ = sender.send(UiMessage::Finished {
            target,
            status,
            output,
            size,
            thumbnail,
            source: job.source,
            settings: job.settings,
            filters: job.filters,
        });
    });
}
