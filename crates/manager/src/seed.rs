//! Seed goals: how long a manager's torrents are seeded. An indexer that
//! says what a release of it is seeded to is followed; else the manager's
//! own goal is asked of the client.

use palantarr_sdk::{Release, Resolved, SeedGoal, Setting, SettingKind};

/// The setting for the ratio.
pub const RATIO: &str = "seedRatio";
/// The setting for the minutes.
pub const MINUTES: &str = "seedMinutes";

/// The settings a manager declares for its goal.
pub fn settings() -> [Setting; 2] {
    [
        Setting::new(RATIO, "Seed ratio", SettingKind::Number).example("1").describe(
            "Share ratio a torrent is seeded to before its client may stop it, unless its indexer says; \
             blank, the client's own.",
        ),
        Setting::new(MINUTES, "Seed minutes", SettingKind::Number).example("4320").describe(
            "Minutes a torrent is seeded before its client may stop it, unless its indexer says; \
             blank, the client's own.",
        ),
    ]
}

/// The manager's goal, as [`settings`] have it; none if they ask nothing.
pub fn read(settings: &Resolved) -> Option<SeedGoal> {
    SeedGoal {
        ratio: settings.number(RATIO),
        minutes: settings.number(MINUTES).filter(|m| m.is_finite() && *m > 0.0).map(|m| m.ceil() as u64),
    }
    .given()
}

/// What `release` is seeded to: its indexer's goal, whole, when it gives
/// one; else `default`.
pub fn goal(release: &Release, default: Option<&SeedGoal>) -> Option<SeedGoal> {
    release.seed_goal.clone().and_then(SeedGoal::given).or_else(|| default.cloned())
}
