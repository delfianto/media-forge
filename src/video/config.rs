use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Default native UI scale.
pub fn default_ui_scale() -> f32 {
    1.25
}

/// The default output naming template. Mirrors the template system's own
/// variable vocabulary; `{source}-{encoder}` reproduces the historical
/// "movie-mediaforge.mkv"-style suffix behavior with a real user-editable
/// template.
pub fn default_naming_template() -> String {
    "{source}-{encoder}".to_owned()
}

/// Per-user application directories used by configuration and runtime state.
/// `MEDIA_FORGE_*` environment variables override individual files.
pub fn project_dirs() -> Option<directories::ProjectDirs> {
    directories::ProjectDirs::from("dev", "mediaforge", "MediaForge")
}

/// UI spacing density, applied view-side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UiDensity {
    #[default]
    Comfortable,
    Compact,
}

/// Persisted logging verbosity. The GUI currently only uses it to decide
/// whether to keep encode log lines in the queue panel; the CLI honors it via
/// `--verbose`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LogLevel {
    Error,
    Warn,
    #[default]
    Info,
    Debug,
    Trace,
}

/// Persisted user configuration, shared by the CLI and the GUI.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Config {
    pub ffmpeg_path: Option<PathBuf>,
    pub ffprobe_path: Option<PathBuf>,
    #[serde(default = "default_naming_template")]
    pub output_naming_template: String,
    /// Where converted files are written. `None` writes each output next to
    /// its source file.
    pub default_output_dir: Option<PathBuf>,
    /// A deny list: an empty list means every audio codec offered by the UI is
    /// enabled.
    pub disabled_audio_codecs: Vec<String>,
    /// Default audio/subtitle track languages to keep when a source is first
    /// loaded, as ISO-639 codes (e.g. `eng`, `jpn`). Empty keeps every track.
    pub default_audio_languages: Vec<String>,
    pub default_subtitle_languages: Vec<String>,
    pub ui_density: UiDensity,
    /// Native UI scale multiplier (fonts, controls, spacing).
    #[serde(default = "default_ui_scale")]
    pub ui_scale: f32,
    pub language: String,
    pub check_for_updates: bool,
    pub log_level: LogLevel,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            ffmpeg_path: None,
            ffprobe_path: None,
            output_naming_template: default_naming_template(),
            default_output_dir: None,
            disabled_audio_codecs: Vec::new(),
            default_audio_languages: Vec::new(),
            default_subtitle_languages: Vec::new(),
            ui_density: UiDensity::default(),
            ui_scale: default_ui_scale(),
            language: "en".to_owned(),
            check_for_updates: true,
            log_level: LogLevel::default(),
        }
    }
}

impl Config {
    /// Resolves where the config file lives, honoring `MEDIA_FORGE_CONFIG`.
    pub fn file_path() -> Option<PathBuf> {
        if let Ok(path) = std::env::var("MEDIA_FORGE_CONFIG") {
            return Some(PathBuf::from(path));
        }
        project_dirs().map(|dirs| dirs.config_dir().join("config.json"))
    }

    /// Loads configuration, falling back to defaults when it doesn't exist or
    /// can't be parsed.
    pub fn load() -> Self {
        Self::file_path()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|contents| serde_json::from_str(&contents).ok())
            .unwrap_or_default()
    }

    /// # Errors
    ///
    /// Returns an error if the config location can't be determined, or if
    /// creating the parent directory or writing the file fails.
    pub fn save(&self) -> Result<(), String> {
        let path = Self::file_path().ok_or("could not determine the config file location")?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        }
        let contents = serde_json::to_string_pretty(self).map_err(|err| err.to_string())?;
        std::fs::write(path, contents).map_err(|err| err.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::{Config, LogLevel, UiDensity};

    #[test]
    fn deserializing_a_pre_features_config_backfills_real_defaults_not_zero_values() {
        let config: Config = serde_json::from_str(r#"{"ffmpegPath": "/usr/bin/ffmpeg"}"#)
            .expect("should deserialize with only the original fields present");
        assert_eq!(config.output_naming_template, "{source}-{encoder}");
        assert_eq!(config.disabled_audio_codecs, Vec::<String>::new());
        assert_eq!(config.ui_density, UiDensity::Comfortable);
        assert_eq!(config.ui_scale, 1.25);
        assert_eq!(config.language, "en");
        assert!(config.check_for_updates);
        assert_eq!(config.log_level, LogLevel::Info);
    }

    #[test]
    fn config_serializes_with_camel_case_keys() {
        let json = serde_json::to_value(Config::default()).expect("serializes");
        let obj = json.as_object().expect("is a JSON object");
        for key in [
            "ffmpegPath",
            "ffprobePath",
            "outputNamingTemplate",
            "defaultOutputDir",
            "disabledAudioCodecs",
            "defaultAudioLanguages",
            "defaultSubtitleLanguages",
            "uiDensity",
            "uiScale",
            "language",
            "checkForUpdates",
            "logLevel",
        ] {
            assert!(obj.contains_key(key), "missing camelCase key `{key}`");
        }
    }

    #[test]
    fn ui_density_and_log_level_serialize_as_bare_camel_case_strings() {
        assert_eq!(serde_json::to_value(UiDensity::Compact).unwrap(), "compact");
        assert_eq!(serde_json::to_value(LogLevel::Warn).unwrap(), "warn");
    }
}
