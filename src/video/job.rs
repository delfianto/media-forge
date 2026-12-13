//! Tauri-free encode job runner.
//!
//! Streams `-progress pipe:1` snapshots and stderr log lines to an observer
//! callback while running one or more ffmpeg steps in order. Cancellation is a
//! flag checked between progress reads; firing it kills the in-flight child and
//! resolves to [`EncodeStatus::Cancelled`] immediately rather than waiting for
//! the encode to finish naturally.

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, unbounded};

use super::encoders::EncodeStep;

/// How much trailing stderr to keep for a failure message. ffmpeg's own
/// human-readable errors are near the end of its output, not the start.
const STDERR_TAIL_BYTES: usize = 4000;

/// Poll interval while waiting for progress lines or child exit.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

#[derive(Debug, Clone, Default, PartialEq)]
pub struct EncodeProgress {
    pub out_time_secs: f64,
    pub percent: Option<f64>,
    pub speed: Option<f64>,
    pub fps: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EncodeStatus {
    Completed,
    Failed { message: String },
    Cancelled,
}

impl EncodeStatus {
    #[must_use]
    pub fn is_completed(&self) -> bool {
        matches!(self, Self::Completed)
    }
}

/// Live notifications emitted while an encode runs.
#[derive(Debug, Clone)]
pub enum EncodeEvent {
    Progress(EncodeProgress),
    Log(String),
}

/// A cheap cloneable cancellation flag shared with the UI.
#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

enum Message {
    Snapshot(EncodeProgress),
    Log(String),
}

fn spawn_readers(
    stdout: impl std::io::Read + Send + 'static,
    stderr: impl std::io::Read + Send + 'static,
    duration_secs: f64,
    sender: Sender<Message>,
) -> (std::thread::JoinHandle<()>, std::thread::JoinHandle<()>) {
    let stdout_sender = sender.clone();
    let stdout_handle = std::thread::spawn(move || {
        let mut pending = EncodeProgress::default();
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if apply_progress_line(&mut pending, duration_secs, &line) {
                let _ = stdout_sender.send(Message::Snapshot(pending.clone()));
            }
        }
    });

    let stderr_handle = std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines() {
            let Ok(line) = line else { break };
            let _ = sender.send(Message::Log(line));
        }
    });

    (stdout_handle, stderr_handle)
}

fn drain(receiver: &Receiver<Message>, tail: &mut String, on_event: &mut impl FnMut(EncodeEvent)) {
    while let Ok(message) = receiver.try_recv() {
        match message {
            Message::Snapshot(progress) => on_event(EncodeEvent::Progress(progress)),
            Message::Log(line) => {
                push_tail(tail, &line);
                on_event(EncodeEvent::Log(line));
            }
        }
    }
}

fn push_tail(tail: &mut String, line: &str) {
    tail.push_str(line);
    tail.push('\n');
    if tail.len() > STDERR_TAIL_BYTES {
        let excess = tail.len() - STDERR_TAIL_BYTES;
        tail.drain(0..excess);
    }
}

/// Runs `steps` in order, returning the first non-completed status.
///
/// # Panics
///
/// Panics only if a child's stdout/stderr handles are missing despite being
/// created with `Stdio::piped()`.
pub fn run_encode(
    ffmpeg: &Path,
    steps: &[EncodeStep],
    duration_secs: f64,
    cancel: &CancelToken,
    mut on_event: impl FnMut(EncodeEvent),
) -> EncodeStatus {
    for EncodeStep::Argv(args) in steps {
        if cancel.is_cancelled() {
            return EncodeStatus::Cancelled;
        }
        let mut child = match spawn(ffmpeg, args) {
            Ok(child) => child,
            Err(err) => {
                return EncodeStatus::Failed {
                    message: format!("failed to start ffmpeg: {err}"),
                };
            }
        };

        let status = run_step(&mut child, duration_secs, cancel, &mut on_event);
        if !status.is_completed() {
            return status;
        }
    }
    EncodeStatus::Completed
}

fn spawn(ffmpeg: &Path, args: &[String]) -> std::io::Result<Child> {
    Command::new(ffmpeg)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
}

fn run_step(
    child: &mut Child,
    duration_secs: f64,
    cancel: &CancelToken,
    on_event: &mut impl FnMut(EncodeEvent),
) -> EncodeStatus {
    let stdout = child.stdout.take().expect("ffmpeg stdout was piped");
    let stderr = child.stderr.take().expect("ffmpeg stderr was piped");
    let (sender, receiver) = unbounded();
    let (stdout_handle, stderr_handle) = spawn_readers(stdout, stderr, duration_secs, sender);

    let mut tail = String::new();
    let exit_status = loop {
        if cancel.is_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            let _ = stdout_handle.join();
            let _ = stderr_handle.join();
            return EncodeStatus::Cancelled;
        }

        drain(&receiver, &mut tail, on_event);

        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_handle.join();
                let _ = stderr_handle.join();
                return EncodeStatus::Failed {
                    message: format!("failed to wait on ffmpeg: {err}\n{tail}"),
                };
            }
        }

        match receiver.recv_timeout(POLL_INTERVAL) {
            Ok(Message::Snapshot(progress)) => on_event(EncodeEvent::Progress(progress)),
            Ok(Message::Log(line)) => {
                push_tail(&mut tail, &line);
                on_event(EncodeEvent::Log(line));
            }
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => {
                std::thread::sleep(POLL_INTERVAL);
            }
        }
    };

    let _ = stdout_handle.join();
    let _ = stderr_handle.join();
    drain(&receiver, &mut tail, on_event);

    if exit_status.success() {
        EncodeStatus::Completed
    } else {
        EncodeStatus::Failed {
            message: format!("ffmpeg exited with {exit_status}\n{tail}"),
        }
    }
}

/// Parses one `-progress pipe:1` `key=value` line into `pending`. Returns
/// `true` once a `progress=` line closes out a snapshot.
fn apply_progress_line(pending: &mut EncodeProgress, duration_secs: f64, line: &str) -> bool {
    let Some((key, value)) = line.split_once('=') else {
        return false;
    };
    let value = value.trim();
    match key {
        "out_time_us" => {
            if let Ok(us) = value.parse::<f64>() {
                pending.out_time_secs = (us / 1_000_000.0).max(0.0);
                pending.percent = (duration_secs > 0.0)
                    .then(|| (pending.out_time_secs / duration_secs * 100.0).clamp(0.0, 100.0));
            }
            false
        }
        "speed" => {
            pending.speed = value.trim_end_matches('x').parse().ok();
            false
        }
        "fps" => {
            pending.fps = value.parse().ok();
            false
        }
        "progress" => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::{CancelToken, EncodeEvent, EncodeProgress, EncodeStatus, apply_progress_line};
    use crate::video::encoders::EncodeStep;

    const REAL_PROGRESS_BLOCK: &[&str] = &[
        "frame=50",
        "fps=0.00",
        "stream_0_0_q=35.0",
        "bitrate=  50.1kbits/s",
        "total_size=12034",
        "out_time_us=1920000",
        "out_time_ms=1920000",
        "out_time=00:00:01.920000",
        "dup_frames=0",
        "drop_frames=0",
        "speed=64.7x",
        "progress=end",
    ];

    #[test]
    fn parses_a_real_progress_block() {
        let mut pending = EncodeProgress::default();
        let mut closed = false;
        for line in REAL_PROGRESS_BLOCK {
            closed = apply_progress_line(&mut pending, 2.0, line);
        }
        assert!(closed);
        assert!((pending.out_time_secs - 1.92).abs() < 1e-9);
        assert_eq!(pending.percent, Some(96.0));
        assert_eq!(pending.speed, Some(64.7));
    }

    #[test]
    fn only_the_progress_key_closes_a_snapshot() {
        let mut pending = EncodeProgress::default();
        for key in ["out_time_us=1000000", "speed=1.0x", "fps=25"] {
            assert!(!apply_progress_line(&mut pending, 10.0, key));
        }
        assert!(apply_progress_line(&mut pending, 10.0, "progress=continue"));
    }

    #[test]
    fn percent_is_none_when_duration_is_unknown() {
        let mut pending = EncodeProgress::default();
        apply_progress_line(&mut pending, 0.0, "out_time_us=1000000");
        assert_eq!(pending.percent, None);
    }

    #[test]
    fn ignores_lines_with_no_equals_sign() {
        let mut pending = EncodeProgress::default();
        assert!(!apply_progress_line(
            &mut pending,
            10.0,
            "not a key value line"
        ));
    }

    #[test]
    fn a_pre_cancelled_token_never_spawns_a_child() {
        let token = CancelToken::new();
        token.cancel();
        let status = super::run_encode(
            std::path::Path::new("ffmpeg-definitely-not-real"),
            &[EncodeStep::Argv(vec!["-y".to_owned()])],
            1.0,
            &token,
            |_| {},
        );
        assert_eq!(status, EncodeStatus::Cancelled);
    }

    #[test]
    #[ignore = "requires system ffmpeg"]
    fn real_encode_reports_completion_and_progress() {
        let output = std::env::temp_dir().join(format!(
            "media-forge-runner-test-{}.mkv",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&output);
        let steps = vec![EncodeStep::Argv(
            [
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=64x64:rate=10:duration=1",
                "-c:v",
                "libx264",
                "-progress",
                "pipe:1",
                "-nostats",
            ]
            .map(str::to_owned)
            .into_iter()
            .chain([output.display().to_string()])
            .collect(),
        )];
        let mut saw_progress = false;
        let status = super::run_encode(
            std::path::Path::new("ffmpeg"),
            &steps,
            1.0,
            &CancelToken::new(),
            |event| {
                if matches!(event, EncodeEvent::Progress(_)) {
                    saw_progress = true;
                }
            },
        );
        assert_eq!(status, EncodeStatus::Completed);
        assert!(output.exists());
        assert!(saw_progress, "expected at least one progress snapshot");
        let _ = std::fs::remove_file(&output);
    }
}
