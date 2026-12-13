//! Persistent encode history.
//!
//! Only completed and failed jobs are recorded. Each entry keeps the full
//! encoder settings and filter spec so "Apply" can reuse them on a different
//! source later.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::encoders::EncoderKind;
use super::filters::FilterSpec;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum HistoryStatus {
    Completed,
    Failed { message: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub id: String,
    pub source: String,
    pub output: String,
    pub settings: EncoderKind,
    pub filters: FilterSpec,
    pub completed_at_unix_ms: u64,
    pub status: HistoryStatus,
    /// Base64 JPEG data URI, or `None` when the source couldn't be read.
    #[serde(default)]
    pub thumbnail: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct History {
    pub entries: Vec<HistoryEntry>,
}

/// Keeps both the persisted file and the in-memory list bounded.
pub const MAX_ENTRIES: usize = 200;

impl History {
    #[must_use]
    pub fn file_path() -> Option<PathBuf> {
        if let Ok(path) = std::env::var("MEDIA_FORGE_HISTORY") {
            return Some(PathBuf::from(path));
        }
        super::config::project_dirs().map(|dirs| dirs.data_dir().join("history.json"))
    }

    #[must_use]
    pub fn load() -> Self {
        Self::file_path().map_or_else(Self::default, |path| Self::load_from(&path))
    }

    #[must_use]
    pub fn load_from(path: &std::path::Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|contents| serde_json::from_str(&contents).ok())
            .unwrap_or_default()
    }

    /// # Errors
    ///
    /// Returns an error if the history location can't be determined, or if
    /// writing fails.
    pub fn save(&self) -> Result<(), String> {
        let path = Self::file_path().ok_or("could not determine the history file location")?;
        self.save_to(&path)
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

    /// Records a finished job at the front of the history, truncating the tail
    /// to [`MAX_ENTRIES`].
    pub fn record(
        &mut self,
        source: String,
        output: String,
        settings: EncoderKind,
        filters: FilterSpec,
        status: HistoryStatus,
        thumbnail: Option<String>,
    ) {
        self.entries.insert(
            0,
            HistoryEntry {
                id: uuid::Uuid::new_v4().to_string(),
                source,
                output,
                settings,
                filters,
                completed_at_unix_ms: unix_ms_from(SystemTime::now()),
                status,
                thumbnail,
            },
        );
        self.entries.truncate(MAX_ENTRIES);
    }

    /// # Errors
    ///
    /// Returns an error if the updated history can't be saved.
    pub fn remove(&mut self, id: &str) -> Result<(), String> {
        self.entries.retain(|entry| entry.id != id);
        self.save()
    }

    /// # Errors
    ///
    /// Returns an error if the updated history can't be saved.
    pub fn clear(&mut self) -> Result<(), String> {
        self.entries.clear();
        self.save()
    }

    #[must_use]
    pub fn apply(&self, id: &str) -> Option<(EncoderKind, FilterSpec)> {
        self.entries
            .iter()
            .find(|entry| entry.id == id)
            .map(|entry| (entry.settings.clone(), entry.filters.clone()))
    }
}

/// Shared with [`super::queue`], which needs to convert an already-captured
/// start time rather than always meaning "right now."
#[must_use]
pub fn unix_ms_from(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |duration| {
        u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
    })
}

#[cfg(test)]
mod tests {
    use super::{History, HistoryStatus, MAX_ENTRIES};
    use crate::video::encoders::EncoderKind;
    use crate::video::encoders::x265::X265Settings;
    use crate::video::filters::FilterSpec;

    fn record(history: &mut History, name: &str) {
        history.record(
            format!("{name}.mkv"),
            format!("{name}-out.mkv"),
            EncoderKind::X265(X265Settings::default()),
            FilterSpec::default(),
            HistoryStatus::Completed,
            None,
        );
    }

    #[test]
    fn records_at_the_front_and_caps_the_list() {
        let mut history = History::default();
        for index in 0..(MAX_ENTRIES + 5) {
            record(&mut history, &format!("job-{index}"));
        }
        assert_eq!(history.entries.len(), MAX_ENTRIES);
        assert_eq!(
            history.entries[0].source,
            format!("job-{}.mkv", MAX_ENTRIES + 4)
        );
    }

    #[test]
    fn apply_returns_settings_and_filters_but_never_paths() {
        let mut history = History::default();
        record(&mut history, "movie");
        let id = history.entries[0].id.clone();
        let (settings, filters) = history.apply(&id).expect("entry should exist");
        assert_eq!(settings, EncoderKind::X265(X265Settings::default()));
        assert_eq!(filters, FilterSpec::default());
        assert!(history.apply("missing").is_none());
    }

    #[test]
    fn save_and_load_round_trip() {
        let dir =
            std::env::temp_dir().join(format!("media-forge-history-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create scratch dir");
        let path = dir.join("history.json");
        let mut history = History::default();
        record(&mut history, "movie");
        history.save_to(&path).expect("save should succeed");

        let loaded = History::load_from(&path);
        assert_eq!(loaded.entries.len(), 1);
        assert_eq!(loaded.entries[0].source, "movie.mkv");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
