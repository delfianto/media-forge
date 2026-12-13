//! Reusable encoder profiles and audio auto-selection rules.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::encoders::EncoderKind;
use super::encoders::tracks::{AudioAction, AudioTrackSelection};
use super::encoders::x265::X265Settings;
use super::filters::FilterSpec;
use super::probe::AudioTrack;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MatchItem {
    All,
    Language,
    Channels,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MatchType {
    All,
    First,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioRule {
    pub match_item: MatchItem,
    /// Ignored when `match_item` is `All`. For `Language`, an ffprobe-style
    /// code compared case-insensitively ("eng"); for `Channels`, a plain
    /// integer channel count parsed at apply time.
    pub match_input: String,
    pub match_type: MatchType,
    pub action: AudioAction,
}

/// A named, reusable encoder + filter preset with optional audio rules.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub settings: EncoderKind,
    pub filters: FilterSpec,
    #[serde(default)]
    pub audio_rules: Vec<AudioRule>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Profiles {
    pub profiles: Vec<Profile>,
}

/// Three starting presets covering the fastest, most compatible, and
/// highest-quality-per-byte encoders. Fully editable and deletable.
#[must_use]
pub fn built_in_profiles() -> Vec<Profile> {
    vec![
        Profile {
            id: "built-in-balanced-hevc".to_owned(),
            name: "Balanced HEVC".to_owned(),
            settings: EncoderKind::X265(X265Settings::default()),
            filters: FilterSpec::default(),
            audio_rules: Vec::new(),
        },
        Profile {
            id: "built-in-fast-av1".to_owned(),
            name: "Fast AV1".to_owned(),
            settings: EncoderKind::SvtAv1(super::encoders::svt_av1::SvtAv1Settings {
                speed: 10,
                crf: 30.0,
                tune: None,
                target_bitrate_kbps: None,
            }),
            filters: FilterSpec::default(),
            audio_rules: Vec::new(),
        },
        Profile {
            id: "built-in-apple-silicon-fast".to_owned(),
            name: "Apple Silicon Fast".to_owned(),
            settings: EncoderKind::HevcVideotoolbox(
                super::encoders::videotoolbox::HevcVideoToolboxSettings { quality: 65.0 },
            ),
            filters: FilterSpec::default(),
            audio_rules: Vec::new(),
        },
    ]
}

impl Profiles {
    #[must_use]
    pub fn file_path() -> Option<PathBuf> {
        if let Ok(path) = std::env::var("MEDIA_FORGE_PROFILES") {
            return Some(PathBuf::from(path));
        }
        super::config::project_dirs().map(|dirs| dirs.data_dir().join("profiles.json"))
    }

    #[must_use]
    pub fn load() -> Self {
        Self::file_path().map_or_else(
            || Self {
                profiles: built_in_profiles(),
            },
            |path| Self::load_from(&path),
        )
    }

    #[must_use]
    pub fn load_from(path: &std::path::Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|contents| serde_json::from_str(&contents).ok())
            .unwrap_or_else(|| Self {
                profiles: built_in_profiles(),
            })
    }

    /// # Errors
    ///
    /// Returns an error if the profiles location can't be determined, or if
    /// writing fails.
    pub fn save(&self) -> Result<(), String> {
        let path = Self::file_path().ok_or("could not determine the profiles file location")?;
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

    /// Creates a new profile or overwrites an existing one in place.
    ///
    /// # Errors
    ///
    /// Returns an error if `id` is `Some` but no profile has that id, or if
    /// persisting the list fails.
    pub fn save_profile(
        &mut self,
        id: Option<String>,
        name: String,
        settings: EncoderKind,
        filters: FilterSpec,
        audio_rules: Vec<AudioRule>,
    ) -> Result<(), String> {
        match id {
            Some(id) => {
                let profile = self
                    .profiles
                    .iter_mut()
                    .find(|profile| profile.id == id)
                    .ok_or_else(|| format!("no such profile: {id}"))?;
                profile.name = name;
                profile.settings = settings;
                profile.filters = filters;
                profile.audio_rules = audio_rules;
            }
            None => self.profiles.push(Profile {
                id: uuid::Uuid::new_v4().to_string(),
                name,
                settings,
                filters,
                audio_rules,
            }),
        }
        self.save()
    }

    /// # Errors
    ///
    /// Returns an error if no profile has `id`, or if persisting fails.
    pub fn duplicate(&mut self, id: &str) -> Result<(), String> {
        let original = self
            .profiles
            .iter()
            .find(|profile| profile.id == id)
            .ok_or_else(|| format!("no such profile: {id}"))?;
        let copy = Profile {
            id: uuid::Uuid::new_v4().to_string(),
            name: format!("{} (Copy)", original.name),
            settings: original.settings.clone(),
            filters: original.filters.clone(),
            audio_rules: original.audio_rules.clone(),
        };
        self.profiles.push(copy);
        self.save()
    }

    /// # Errors
    ///
    /// Returns an error if persisting fails. Deleting a missing id is a no-op.
    pub fn delete(&mut self, id: &str) -> Result<(), String> {
        self.profiles.retain(|profile| profile.id != id);
        self.save()
    }

    #[must_use]
    pub fn apply(&self, id: &str, source_audio_tracks: &[AudioTrack]) -> Option<AppliedProfile> {
        let profile = self.profiles.iter().find(|profile| profile.id == id)?;
        Some(AppliedProfile {
            settings: profile.settings.clone(),
            filters: profile.filters.clone(),
            audio_tracks: apply_audio_rules(&profile.audio_rules, source_audio_tracks),
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AppliedProfile {
    pub settings: EncoderKind,
    pub filters: FilterSpec,
    pub audio_tracks: Vec<AudioTrackSelection>,
}

fn rule_matches(rule: &AudioRule, track: &AudioTrack) -> bool {
    match rule.match_item {
        MatchItem::All => true,
        MatchItem::Language => track
            .language
            .as_deref()
            .is_some_and(|language| language.eq_ignore_ascii_case(rule.match_input.trim())),
        MatchItem::Channels => rule
            .match_input
            .trim()
            .parse::<u32>()
            .is_ok_and(|channels| channels == track.channels),
    }
}

fn default_selection(track: &AudioTrack) -> AudioTrackSelection {
    AudioTrackSelection {
        index: track.index,
        source_channels: track.channels,
        enabled: true,
        action: AudioAction::Copy,
    }
}

/// Evaluates a profile's audio rules against a probed track list. Rules are
/// evaluated in order per track; the last matching rule wins, letting a later
/// specific rule override an earlier catch-all. A `First` rule stops matching
/// further tracks once it has matched one.
#[must_use]
pub fn apply_audio_rules(rules: &[AudioRule], tracks: &[AudioTrack]) -> Vec<AudioTrackSelection> {
    if rules.is_empty() {
        return tracks.iter().map(default_selection).collect();
    }

    let mut first_already_matched = vec![false; rules.len()];
    tracks
        .iter()
        .map(|track| {
            let mut selection = AudioTrackSelection {
                enabled: false,
                ..default_selection(track)
            };
            for (index, rule) in rules.iter().enumerate() {
                if rule.match_type == MatchType::First && first_already_matched[index] {
                    continue;
                }
                if rule_matches(rule, track) {
                    selection.enabled = true;
                    selection.action = rule.action.clone();
                    first_already_matched[index] = true;
                }
            }
            selection
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{AudioRule, MatchItem, MatchType, Profiles, apply_audio_rules};
    use crate::video::encoders::tracks::AudioAction;
    use crate::video::probe::AudioTrack;

    fn track(index: u32, language: &str, channels: u32) -> AudioTrack {
        AudioTrack {
            index,
            codec_name: "aac".to_owned(),
            channels,
            language: Some(language.to_owned()),
            title: None,
            is_default: false,
        }
    }

    #[test]
    fn match_item_and_match_type_serialize_as_bare_camel_case_strings() {
        assert_eq!(
            serde_json::to_value(MatchItem::All).unwrap(),
            serde_json::json!("all")
        );
        assert_eq!(
            serde_json::to_value(MatchItem::Language).unwrap(),
            serde_json::json!("language")
        );
        assert_eq!(
            serde_json::to_value(MatchType::First).unwrap(),
            serde_json::json!("first")
        );
    }

    #[test]
    fn no_rules_enables_every_track_as_copy() {
        let tracks = vec![track(0, "eng", 2), track(1, "jpn", 6)];
        let selections = apply_audio_rules(&[], &tracks);
        assert_eq!(selections.len(), 2);
        assert!(selections.iter().all(|selection| selection.enabled));
        assert!(
            selections
                .iter()
                .all(|selection| matches!(selection.action, AudioAction::Copy))
        );
    }

    #[test]
    fn language_rule_only_enables_matching_tracks_case_insensitively() {
        let tracks = vec![track(0, "ENG", 2), track(1, "fra", 2), track(2, "jpn", 6)];
        let rules = vec![AudioRule {
            match_item: MatchItem::Language,
            match_input: "eng".to_owned(),
            match_type: MatchType::All,
            action: AudioAction::Copy,
        }];
        let selections = apply_audio_rules(&rules, &tracks);
        assert!(selections[0].enabled);
        assert!(!selections[1].enabled);
        assert!(!selections[2].enabled);
    }

    #[test]
    fn channels_rule_matches_on_parsed_channel_count() {
        let tracks = vec![track(0, "eng", 2), track(1, "eng", 6)];
        let rules = vec![AudioRule {
            match_item: MatchItem::Channels,
            match_input: "6".to_owned(),
            match_type: MatchType::All,
            action: AudioAction::Copy,
        }];
        let selections = apply_audio_rules(&rules, &tracks);
        assert!(!selections[0].enabled);
        assert!(selections[1].enabled);
    }

    #[test]
    fn first_match_type_only_enables_the_first_matching_track() {
        let tracks = vec![track(0, "eng", 2), track(1, "eng", 6), track(2, "eng", 2)];
        let rules = vec![AudioRule {
            match_item: MatchItem::Language,
            match_input: "eng".to_owned(),
            match_type: MatchType::First,
            action: AudioAction::Copy,
        }];
        let selections = apply_audio_rules(&rules, &tracks);
        assert!(selections[0].enabled);
        assert!(!selections[1].enabled);
        assert!(!selections[2].enabled);
    }

    #[test]
    fn a_later_rule_overrides_an_earlier_catch_all_rule() {
        let tracks = vec![track(0, "eng", 2)];
        let rules = vec![
            AudioRule {
                match_item: MatchItem::All,
                match_input: String::new(),
                match_type: MatchType::All,
                action: AudioAction::Copy,
            },
            AudioRule {
                match_item: MatchItem::Language,
                match_input: "eng".to_owned(),
                match_type: MatchType::All,
                action: AudioAction::Convert {
                    codec: "aac".to_owned(),
                    quality: 4,
                    downmix: None,
                },
            },
        ];
        let selections = apply_audio_rules(&rules, &tracks);
        assert!(matches!(
            &selections[0].action,
            AudioAction::Convert { codec, .. } if codec == "aac"
        ));
    }

    #[test]
    fn built_in_profiles_load_when_the_file_is_missing() {
        let profiles =
            Profiles::load_from(std::path::Path::new("/definitely/not/a/real/profiles.json"));
        assert_eq!(profiles.profiles.len(), 3);
        assert!(profiles.profiles.iter().any(|p| p.name == "Balanced HEVC"));
    }
}
