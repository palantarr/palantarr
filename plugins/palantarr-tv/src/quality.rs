//! How a series' quality profile takes releases: each judged for the
//! episodes it brings, an episode on hand filled only by an upgrade.

use std::collections::{BTreeMap, BTreeSet};

use palantarr_manager::releases::{self, Judged};
use palantarr_manager::{Judge, OnHand};
use palantarr_sdk::{Release, ReleaseToScore, runtime::PluginError};

use crate::matching::{self, WantedTarget};
use crate::{MEDIA_TYPE, SeriesRecord};

/// Every release in `candidates` as `series` takes it for `target` (its
/// `part`, e.g. "S01"), given the upgrades its profile takes each for
/// (`better`) and how it scored each (`scores`), in their order: those
/// taken first, best first, then the rest.
pub fn judge_releases(
    series: &SeriesRecord,
    target: &WantedTarget,
    part: &str,
    candidates: &[Release],
    better: &[BTreeSet<u32>],
    scores: &[palantarr_sdk::ReleaseScore],
) -> Vec<Judged> {
    releases::verdicts(&series.grabs, looks(series, target, part, candidates, better), scores)
}

/// `candidates` as `series` takes them for `target` (its `part`), scored
/// by the quality plugin under its profile, an episode on hand filled only
/// by a release the profile takes over what it has.
pub async fn judged(
    series: &SeriesRecord,
    target: &WantedTarget,
    part: &str,
    candidates: &[Release],
) -> Result<Vec<Judged>, PluginError> {
    let profile = series.profile_named();
    let better = upgrades_by(profile, target, candidates).await?;
    let looks = looks(series, target, part, candidates, &better);
    releases::judge(MEDIA_TYPE, profile, None, &series.grabs, looks).await
}

/// For each of `candidates`, the episodes of `target.upgrades` the quality
/// plugin takes it over, under `profile`: asked once for each thing on hand.
async fn upgrades_by(
    profile: Option<&str>,
    target: &WantedTarget,
    candidates: &[Release],
) -> Result<Vec<BTreeSet<u32>>, PluginError> {
    let mut better = vec![BTreeSet::new(); candidates.len()];
    let mut on_hand: BTreeMap<&OnHand, Vec<u32>> = BTreeMap::new();
    for (e, have) in &target.upgrades {
        on_hand.entry(have).or_default().push(*e);
    }
    if candidates.is_empty() {
        return Ok(better);
    }
    let judge = Judge::new(MEDIA_TYPE);
    for (have, episodes) in on_hand {
        let asked = candidates.iter().map(|c| ReleaseToScore { release: c.clone(), ..Default::default() }).collect();
        let judged = judge.score(profile, have.quality.as_deref(), have.release.as_deref(), asked).await?;
        for (takes, scored) in better.iter_mut().zip(&judged.scores) {
            if scored.accepted {
                takes.extend(&episodes);
            }
        }
    }
    Ok(better)
}

/// `candidates`, each refused if it brings nothing of `target`, its `part`
/// of `series`, given the upgrades its profile takes each for (`better`).
fn looks(
    series: &SeriesRecord,
    target: &WantedTarget,
    part: &str,
    candidates: &[Release],
    better: &[BTreeSet<u32>],
) -> Vec<releases::Look> {
    let not = format!("not {} {part}", series.about.title);
    let none = BTreeSet::new();
    let look = |(i, c): (usize, &Release)| match matching::fit(c, target, better.get(i).unwrap_or(&none)) {
        Some(fit) => releases::Look { asked: fit.to_score(target), refused: None },
        None => releases::Look::of(c, Some(not.clone())),
    };
    candidates.iter().enumerate().map(look).collect()
}
