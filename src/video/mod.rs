//! Video encoding: probing, encoder argv construction, a Tauri-free job
//! runner, persistent queue/history/profiles state, and filename templating.
//!
//! The GUI and the `media-forge video` CLI share this module; nothing here
//! depends on a windowing or IPC framework.

pub mod cli;
pub mod config;
pub mod encoders;
pub mod filters;
pub mod history;
pub mod job;
pub mod naming;
pub mod ops;
pub mod probe;
pub mod profiles;
pub mod queue;
pub mod thumbnail;
pub mod tools;

pub use config::{Config, LogLevel, UiDensity};
pub use encoders::tracks::{AudioAction, AudioTrackSelection, SubtitleTrackSelection};
pub use encoders::{EncodeContext, EncodeStep, EncoderKind, EncoderProfile, Trim};
pub use filters::{Crop, FilterSpec};
pub use history::{History, HistoryEntry, HistoryStatus};
pub use job::{CancelToken, EncodeEvent, EncodeProgress, EncodeStatus};
pub use probe::{AudioTrack, Hdr10Metadata, SubtitleTrack, VideoInfo};
pub use profiles::{AudioRule, MatchItem, MatchType, Profile, Profiles};
pub use queue::{Job, JobStatus, Queue};
