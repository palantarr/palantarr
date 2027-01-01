//! TV's settings: every manager's, as TV names them, and whether the
//! assistant is asked about files the parser can't place.

use palantarr_sdk::{Resolved, Setting, SettingKind};

use crate::{Tv, assist};

/// Resolved runtime configuration for `plugins/palantarr-tv`.
pub type TvConfig = palantarr_manager::Config<Tv>;

impl palantarr_manager::Configured for Tv {
    const FOLDER: &'static str = "tv";
    const FILE: &'static str = "episode";
    const RENAME_TEMPLATE: &'static str =
        "{series} ({year})/Season {season:02}/{series} - S{season:02}E{episode:02} - {episode_title}.{ext}";
    const PLACEHOLDERS: &'static [&'static str] =
        &["series", "title", "year", "season", "episode", "episode_title", "quality", "ext"];
    type Own = TvSettings;
}

/// The settings only TV has.
#[derive(Clone, Debug)]
pub struct TvSettings {
    /// Ask the assistant about files the parser can't place.
    pub rename_assist: bool,
    /// The confidence an answer needs to be put to a person.
    pub assist_confidence: f64,
}

impl Default for TvSettings {
    /// The assistant not asked.
    fn default() -> Self {
        Self { rename_assist: false, assist_confidence: assist::DEFAULT_CONFIDENCE }
    }
}

impl palantarr_manager::Own for TvSettings {
    fn read(s: &Resolved) -> Self {
        let rename_assist = s.bool("renameAssist").unwrap_or(false);
        let assist_confidence = s
            .number("renameAssistConfidence")
            .filter(|c| (0.0..=1.0).contains(c))
            .unwrap_or(assist::DEFAULT_CONFIDENCE);
        Self { rename_assist, assist_confidence }
    }

    /// Whether to ask the assistant, after the rename template.
    fn settings(every: Vec<Setting>, template: Setting) -> Vec<Setting> {
        let ask = Setting::new("renameAssist", "Ask the assistant about unplaced files", SettingKind::Bool)
            .default_value(false)
            .describe(
                "Files the parser can't place are asked of the assistant; its answers wait for a person in the Inbox",
            );
        let confidence =
            Setting::new("renameAssistConfidence", "Assistant confidence to ask about", SettingKind::Number)
                .default_value(assist::DEFAULT_CONFIDENCE)
                .describe("From 0 to 1; answers below it aren't put to a person");
        [every, vec![template, ask, confidence]].concat()
    }
}
