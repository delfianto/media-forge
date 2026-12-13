//! Persistent encode queue model.
//!
//! The queue is runtime state, not configuration: it lives in the per-user data
//! directory (or `MEDIA_FORGE_QUEUE`) and is written atomically so a crash
//! mid-save can't truncate it.

use std::path::PathBuf;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use super::encoders::tracks::{AudioTrackSelection, SubtitleTrackSelection};
use super::encoders::{EncoderKind, Trim};
use super::filters::FilterSpec;
use super::history::unix_ms_from;
use super::probe::VideoInfo;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum JobStatus {
    Queued,
    Running,
    Completed,
    Failed { message: String },
    Cancelled,
}

/// One queued/running/finished encode. Carries a full, self-contained copy of
/// everything needed to run it later, so a queue row keeps working even if the
/// source's probed metadata or the app's defaults change after enqueueing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: String,
    pub source: String,
    pub output: String,
    pub duration_secs: f64,
    pub settings: EncoderKind,
    pub filters: FilterSpec,
    pub trim: Trim,
    pub audio_tracks: Vec<AudioTrackSelection>,
    pub subtitle_tracks: Vec<SubtitleTrackSelection>,
    pub video_info: Option<VideoInfo>,
    pub status: JobStatus,
    #[serde(default)]
    pub started_at_unix_ms: Option<u64>,
    #[serde(default)]
    pub finished_at_unix_ms: Option<u64>,
    #[serde(default)]
    pub output_size_bytes: Option<u64>,
}

impl Job {
    /// Creates a new queued job with a fresh id.
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        source: String,
        output: String,
        duration_secs: f64,
        settings: EncoderKind,
        filters: FilterSpec,
        trim: Trim,
        audio_tracks: Vec<AudioTrackSelection>,
        subtitle_tracks: Vec<SubtitleTrackSelection>,
        video_info: Option<VideoInfo>,
    ) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            source,
            output,
            duration_secs,
            settings,
            filters,
            trim,
            audio_tracks,
            subtitle_tracks,
            video_info,
            status: JobStatus::Queued,
            started_at_unix_ms: None,
            finished_at_unix_ms: None,
            output_size_bytes: None,
        }
    }

    #[must_use]
    pub fn source_name(&self) -> &str {
        std::path::Path::new(&self.source)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(&self.source)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Queue {
    pub jobs: Vec<Job>,
    /// Stops dispatch of new jobs while true. Persisted deliberately: a paused
    /// queue stays paused across a restart.
    pub paused: bool,
}

impl Queue {
    /// Honors `MEDIA_FORGE_QUEUE`, else a per-user data directory.
    #[must_use]
    pub fn file_path() -> Option<PathBuf> {
        if let Ok(path) = std::env::var("MEDIA_FORGE_QUEUE") {
            return Some(PathBuf::from(path));
        }
        super::config::project_dirs().map(|dirs| dirs.data_dir().join("queue.json"))
    }

    #[must_use]
    pub fn load() -> Self {
        Self::file_path().map_or_else(Self::default, |path| Self::load_from(&path))
    }

    /// # Errors
    ///
    /// Returns an error if the queue file location can't be determined, or if
    /// writing fails.
    pub fn save(&self) -> Result<(), String> {
        let path = Self::file_path().ok_or("could not determine the queue file location")?;
        self.save_to(&path)
    }

    /// Loads a queue, resetting any job left `Running` by a previous process to
    /// `Queued` rather than leaving a permanently-stuck status.
    #[must_use]
    pub fn load_from(path: &std::path::Path) -> Self {
        let mut queue: Self = std::fs::read_to_string(path)
            .ok()
            .and_then(|contents| serde_json::from_str(&contents).ok())
            .unwrap_or_default();
        for job in &mut queue.jobs {
            if matches!(job.status, JobStatus::Running) {
                job.status = JobStatus::Queued;
            }
        }
        queue
    }

    /// # Errors
    ///
    /// Returns an error if creating the parent directory or writing/renaming
    /// the temporary file fails.
    pub fn save_to(&self, path: &std::path::Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        }
        let contents = serde_json::to_string_pretty(self).map_err(|err| err.to_string())?;
        let tmp_path = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4().simple()));
        std::fs::write(&tmp_path, &contents).map_err(|err| err.to_string())?;
        std::fs::rename(&tmp_path, path).map_err(|err| err.to_string())
    }

    #[must_use]
    pub fn pending_count(&self) -> usize {
        self.jobs
            .iter()
            .filter(|job| matches!(job.status, JobStatus::Queued | JobStatus::Running))
            .count()
    }

    #[must_use]
    pub fn completed_count(&self) -> usize {
        self.jobs
            .iter()
            .filter(|job| matches!(job.status, JobStatus::Completed))
            .count()
    }

    #[must_use]
    pub fn running_job(&self) -> Option<&Job> {
        self.jobs
            .iter()
            .find(|job| matches!(job.status, JobStatus::Running))
    }

    /// Marks the next queued job running and returns a clone of it.
    pub fn start_next(&mut self) -> Option<Job> {
        let job = self
            .jobs
            .iter_mut()
            .find(|job| matches!(job.status, JobStatus::Queued))?;
        job.status = JobStatus::Running;
        job.started_at_unix_ms = Some(unix_ms_from(SystemTime::now()));
        Some(job.clone())
    }

    /// Updates a job's final status, timestamps, and measured output size.
    pub fn finish(&mut self, job_id: &str, status: JobStatus) {
        let Some(job) = self.jobs.iter_mut().find(|job| job.id == job_id) else {
            return;
        };
        job.finished_at_unix_ms = Some(unix_ms_from(SystemTime::now()));
        if matches!(status, JobStatus::Completed) {
            job.output_size_bytes = std::fs::metadata(&job.output).ok().map(|meta| meta.len());
        }
        job.status = status;
    }

    /// # Errors
    ///
    /// Returns an error if no job has `job_id` or the queue can't be saved.
    pub fn remove(&mut self, job_id: &str) -> Result<(), String> {
        let Some(index) = self.jobs.iter().position(|job| job.id == job_id) else {
            return Err(format!("no such job: {job_id}"));
        };
        if matches!(self.jobs[index].status, JobStatus::Running) {
            return Err("cancel the job before removing it".to_owned());
        }
        self.jobs.remove(index);
        self.save()
    }

    /// Swaps a queued job one position up or down among the queued jobs.
    /// Reordering a non-queued job is a silent no-op.
    ///
    /// # Errors
    ///
    /// Returns an error if no job has `job_id`, `direction` isn't `up`/`down`,
    /// or the queue can't be saved.
    pub fn move_job(&mut self, job_id: &str, direction: &str) -> Result<(), String> {
        let Some(index) = self.jobs.iter().position(|job| job.id == job_id) else {
            return Err(format!("no such job: {job_id}"));
        };
        if !matches!(self.jobs[index].status, JobStatus::Queued) {
            return Ok(());
        }
        let target = match direction {
            "up" => index.checked_sub(1),
            "down" => (index + 1 < self.jobs.len()).then_some(index + 1),
            other => return Err(format!("unknown move direction: {other}")),
        };
        if let Some(target) = target
            && matches!(self.jobs[target].status, JobStatus::Queued)
        {
            self.jobs.swap(index, target);
            self.save()?;
        }
        Ok(())
    }

    /// Moves a queued job to `target_index` among only the queued jobs, using
    /// pre-move queued-slot numbering. Clamps past the end to "last".
    ///
    /// # Errors
    ///
    /// Returns an error if the queue can't be saved.
    pub fn reorder_queued(&mut self, job_id: &str, target_index: usize) -> Result<(), String> {
        reorder_queued_job(&mut self.jobs, job_id, target_index);
        self.save()
    }

    /// Appends imported jobs, resetting status/timestamps and assigning fresh
    /// ids so they can't collide with jobs already in the live queue.
    pub fn merge_imported(&mut self, imported: Vec<Job>) -> Result<(), String> {
        merge_imported_jobs(&mut self.jobs, imported);
        self.save()
    }
}

fn reorder_queued_job(jobs: &mut Vec<Job>, job_id: &str, target_index: usize) {
    let Some(real_from) = jobs
        .iter()
        .position(|job| job.id == job_id && matches!(job.status, JobStatus::Queued))
    else {
        return;
    };
    let from_pos = jobs
        .iter()
        .filter(|job| matches!(job.status, JobStatus::Queued))
        .position(|job| job.id == job_id)
        .expect("job_id was just confirmed to be a queued job above");

    let moved = jobs.remove(real_from);
    let queued_indices: Vec<usize> = jobs
        .iter()
        .enumerate()
        .filter(|(_, job)| matches!(job.status, JobStatus::Queued))
        .map(|(index, _)| index)
        .collect();
    let adjusted_target = if target_index > from_pos {
        target_index - 1
    } else {
        target_index
    };
    let insert_at = queued_indices
        .get(adjusted_target)
        .copied()
        .unwrap_or(jobs.len());
    jobs.insert(insert_at, moved);
}

fn merge_imported_jobs(existing: &mut Vec<Job>, imported: Vec<Job>) {
    for job in imported {
        existing.push(Job {
            id: uuid::Uuid::new_v4().to_string(),
            status: JobStatus::Queued,
            started_at_unix_ms: None,
            finished_at_unix_ms: None,
            output_size_bytes: None,
            ..job
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{Job, JobStatus, Queue, merge_imported_jobs, reorder_queued_job};
    use crate::video::encoders::EncoderKind;
    use crate::video::encoders::x264::X264Settings;
    use crate::video::filters::FilterSpec;

    fn test_job(source: &str, output: &str) -> Job {
        Job::new(
            source.to_owned(),
            output.to_owned(),
            2.0,
            EncoderKind::X264(X264Settings {
                preset: "ultrafast".to_owned(),
                tune: None,
                profile: None,
                crf: 30.0,
                target_bitrate_kbps: None,
                two_pass: false,
            }),
            FilterSpec::default(),
            crate::video::encoders::Trim::default(),
            Vec::new(),
            Vec::new(),
            None,
        )
    }

    #[test]
    fn save_to_load_from_round_trips_and_resets_a_running_job_to_queued() {
        let dir =
            std::env::temp_dir().join(format!("media-forge-queue-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create scratch dir");
        let path = dir.join("queue.json");

        let mut queue = Queue::default();
        let mut job = test_job("in.mkv", "out.mkv");
        job.status = JobStatus::Running;
        queue.jobs.push(job);
        queue.save_to(&path).expect("save should succeed");

        let loaded = Queue::load_from(&path);
        assert_eq!(loaded.jobs.len(), 1);
        assert!(matches!(loaded.jobs[0].status, JobStatus::Queued));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn deserializing_a_pre_file_size_tracking_job_backfills_none() {
        let json = r#"{"jobs": [{
            "id": "job-1",
            "source": "in.mkv",
            "output": "out.mkv",
            "durationSecs": 12.0,
            "settings": {"name": "x264", "preset": "medium", "tune": null, "profile": null, "crf": 23.0},
            "filters": {
                "deinterlace": false,
                "crop": null,
                "scaleWidth": null,
                "scaleHeight": null,
                "rotateDegrees": 0,
                "horizontalFlip": false,
                "verticalFlip": false
            },
            "trim": {"startTime": null, "endTime": null, "fastSeek": true},
            "audioTracks": [],
            "subtitleTracks": [],
            "videoInfo": null,
            "status": {"state": "completed"}
        }], "paused": false}"#;
        let queue: Queue =
            serde_json::from_str(json).expect("should deserialize with the new fields absent");
        assert_eq!(queue.jobs.len(), 1);
        assert_eq!(queue.jobs[0].started_at_unix_ms, None);
        assert_eq!(queue.jobs[0].finished_at_unix_ms, None);
        assert_eq!(queue.jobs[0].output_size_bytes, None);
    }

    #[test]
    fn reorder_moves_a_queued_job_to_the_front_among_queued_jobs_only() {
        let mut jobs = vec![
            test_job("a.mkv", "a-out.mkv"),
            test_job("b.mkv", "b-out.mkv"),
            test_job("c.mkv", "c-out.mkv"),
            Job {
                status: JobStatus::Running,
                ..test_job("running.mkv", "running-out.mkv")
            },
            test_job("d.mkv", "d-out.mkv"),
        ];
        let c_id = jobs[2].id.clone();

        reorder_queued_job(&mut jobs, &c_id, 0);

        let sources: Vec<&str> = jobs.iter().map(|job| job.source.as_str()).collect();
        assert_eq!(
            sources,
            vec!["c.mkv", "a.mkv", "b.mkv", "running.mkv", "d.mkv"]
        );
    }

    #[test]
    fn reorder_moving_forward_lands_on_the_intended_slot_not_one_past_it() {
        let mut jobs = vec![
            test_job("a.mkv", "a-out.mkv"),
            test_job("b.mkv", "b-out.mkv"),
            test_job("c.mkv", "c-out.mkv"),
            test_job("d.mkv", "d-out.mkv"),
            test_job("e.mkv", "e-out.mkv"),
        ];
        let a_id = jobs[0].id.clone();
        reorder_queued_job(&mut jobs, &a_id, 3);
        let sources: Vec<&str> = jobs.iter().map(|job| job.source.as_str()).collect();
        assert_eq!(sources, vec!["b.mkv", "c.mkv", "a.mkv", "d.mkv", "e.mkv"]);
    }

    #[test]
    fn reorder_clamps_an_out_of_range_target_to_the_end() {
        let mut jobs = vec![
            test_job("a.mkv", "a-out.mkv"),
            test_job("b.mkv", "b-out.mkv"),
            test_job("c.mkv", "c-out.mkv"),
        ];
        let a_id = jobs[0].id.clone();
        reorder_queued_job(&mut jobs, &a_id, 999);
        let sources: Vec<&str> = jobs.iter().map(|job| job.source.as_str()).collect();
        assert_eq!(sources, vec!["b.mkv", "c.mkv", "a.mkv"]);
    }

    #[test]
    fn merge_imported_jobs_resets_status_and_assigns_fresh_ids() {
        let mut existing = vec![test_job("current.mkv", "current-out.mkv")];
        let imported = vec![
            Job {
                id: "old-id-1".to_owned(),
                status: JobStatus::Completed,
                started_at_unix_ms: Some(1000),
                finished_at_unix_ms: Some(2000),
                output_size_bytes: Some(12345),
                ..test_job("a.mkv", "a-out.mkv")
            },
            Job {
                id: "old-id-2".to_owned(),
                status: JobStatus::Failed {
                    message: "boom".to_owned(),
                },
                ..test_job("b.mkv", "b-out.mkv")
            },
        ];

        merge_imported_jobs(&mut existing, imported);

        assert_eq!(existing.len(), 3);
        assert_eq!(existing[0].source, "current.mkv");
        for job in &existing[1..] {
            assert!(matches!(job.status, JobStatus::Queued));
            assert_eq!(job.started_at_unix_ms, None);
            assert_eq!(job.finished_at_unix_ms, None);
            assert_eq!(job.output_size_bytes, None);
        }
        assert_ne!(existing[1].id, "old-id-1");
        assert_eq!(existing[1].source, "a.mkv");
    }

    #[test]
    fn start_next_picks_the_first_queued_job_and_records_a_start_time() {
        let mut queue = Queue::default();
        queue.jobs.push(Job {
            status: JobStatus::Completed,
            ..test_job("done.mkv", "done-out.mkv")
        });
        queue.jobs.push(test_job("next.mkv", "next-out.mkv"));

        let started = queue.start_next().expect("a queued job should start");
        assert_eq!(started.source, "next.mkv");
        assert!(queue.running_job().is_some());
        assert!(queue.jobs[1].started_at_unix_ms.is_some());
    }
}
