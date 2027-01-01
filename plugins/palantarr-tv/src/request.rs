//! Requesting a series (whole, or some seasons and episodes) and removing
//! one or a part of it.

use std::collections::BTreeSet;

use chrono::Utc;
use palantarr_manager::{Opened, Opening};
use palantarr_sdk::{
    ItemPart, ItemRef, RequestOutcome, RequestParts, RequestStatus, TitleRemoved, runtime::PluginError,
};
use serde_json::Value;

use crate::{EpisodeRecord, MEDIA_TYPE, SeriesRecord, Tv, TvConfig, series_id};

impl Tv {
    /// The seasons and episodes `item`'s series may be asked for by: those
    /// its catalogue knows and those kept, on hand or not; specials can't
    /// be.
    pub(crate) async fn parts_to_ask_for(&self, item: &ItemRef) -> Result<RequestParts, PluginError> {
        let opened = match self.series.open_request(MEDIA_TYPE, item, |_| false).await? {
            Opening::Done(_) => return Ok(RequestParts::default()),
            Opening::Open(opened) => *opened,
        };
        if let Some(why) = opened.lookup_failed {
            return Err(PluginError::Upstream(why));
        }
        let mut rec = opened.kept.unwrap_or_default();
        if let Some(t) = &opened.looked_up {
            merge_catalogue_parts(&mut rec, &t.parts, false);
        }
        rec.seasons.retain(|s| s.season_number > 0);
        Ok(RequestParts { parts: rec.parts() })
    }

    /// Requests a whole series or selected seasons/episodes (`item.parts`), resolving
    /// metadata via brokered `catalogue.lookup` if available, updating monitored state,
    /// and searching/grabbing missing releases via `indexer.search` + `download.submit`/`download.add`.
    pub async fn request_series(&self, item: &ItemRef) -> Result<RequestOutcome, PluginError> {
        // A series is whole only as its parts say, below.
        let whole = |_: &SeriesRecord| false;
        let opening = self.series.open_request(MEDIA_TYPE, item, whole).await?;
        let coined = |o: &mut Opened<SeriesRecord>| series_id(&o.about.external_ids, &o.about.title, o.about.year);
        let opened = match self.series.coin(&self.history, opening, whole, coined).await? {
            Opening::Done(outcome) => return Ok(outcome),
            Opening::Open(opened) => *opened,
        };
        let requested_parts = parse_requested_parts(&item.parts);
        let (id, asked_as) = (opened.id(), opened.asked_as());
        let looked_up = opened.looked_up;
        let kept = opened.kept.unwrap_or_else(|| SeriesRecord { status: "wanted".into(), ..Default::default() });
        let network = looked_up
            .as_ref()
            .and_then(|t| t.fields.get("network").and_then(Value::as_str).map(str::to_owned))
            .or_else(|| kept.network.clone());
        let mut rec = SeriesRecord {
            id,
            asked_as,
            about: opened.about,
            monitored: true,
            quality_profile: palantarr_manager::profile_asked(item, Some(&kept.quality_profile)),
            network,
            ..kept
        };

        // Merge any seasons/episodes returned by catalogue.lookup
        if let Some(t) = &looked_up {
            merge_catalogue_parts(&mut rec, &t.parts, requested_parts.is_empty());
        }

        ask_for(&mut rec, &requested_parts);

        // Already fully satisfied?
        let requested_seasons: BTreeSet<u32> = if requested_parts.is_empty() {
            rec.seasons.iter().filter(|s| s.monitored).map(|s| s.season_number).collect()
        } else {
            requested_parts.iter().map(|(s, _)| *s).collect()
        };
        let whole_series = requested_parts.is_empty();
        let all_satisfied = !whole_series && rec.standing(&requested_parts).0 == RequestStatus::Available
            || whole_series
                && !requested_seasons.is_empty()
                && requested_seasons.iter().all(|sn| {
                    rec.seasons.iter().find(|s| s.season_number == *sn).is_some_and(|s| {
                        !s.episodes.is_empty() && s.episodes.iter().all(|e| !e.monitored || e.has_file)
                    })
                });

        if all_satisfied {
            rec.updated_at = Utc::now().to_rfc3339();
            self.series.put(&rec).await?;
            return Ok(RequestOutcome {
                status: RequestStatus::Available,
                message: Some(format!("{} is already available in the TV library.", rec.about.title)),
            });
        }

        rec.updated_at = Utc::now().to_rfc3339();
        self.series.put(&rec).await?;

        // Attempt brokered indexer search + quality-scored grab
        // A season's search that fails is said in its history.
        let grab = self.search_and_grab_series(&rec.id, None, false).await?;
        let grabbed_any = grab.grabbed.iter().any(|g| g.submitted);

        let fresh = self.series.get(&rec.id).await?.unwrap_or(rec);
        let status = if grabbed_any { RequestStatus::Downloading } else { fresh.standing(&requested_parts).0 };
        let msg = if grabbed_any {
            format!("Submitted {} release(s) for {} to download client.", grab.grabbed.len(), fresh.about.title)
        } else if requested_parts.is_empty() {
            format!("{} added and monitored.", fresh.about.title)
        } else {
            let labels: Vec<String> = requested_seasons.iter().map(|s| format!("S{s:02}")).collect();
            format!("{} ({}) monitored.", fresh.about.title, labels.join(", "))
        };

        Ok(RequestOutcome { status, message: Some(msg) })
    }

    /// Removes a series (or a single season/episode `part`) from the store. When `delete_files`
    /// is true on native, recycles tracked episode files via `palantarr-file-ops::recycle_file`.
    pub async fn remove_series_with(
        &self,
        cfg: &TvConfig,
        id: &str,
        part: Option<&str>,
        delete_files: bool,
    ) -> Result<TitleRemoved, PluginError> {
        let Some(mut rec) = self.series.named(id).await? else {
            return Err(PluginError::BadRequest(format!("series {id:?} not found")));
        };

        let target_part = part.and_then(parse_single_part);

        // Collect unique relative file paths to recycle
        let files_to_recycle: Vec<String> = {
            let mut set = BTreeSet::new();
            for s in &rec.seasons {
                if let Some((want_s, _)) = target_part
                    && s.season_number != want_s
                {
                    continue;
                }
                for ep in &s.episodes {
                    if let Some((_, Some(want_e))) = target_part
                        && ep.episode_number != want_e
                    {
                        continue;
                    }
                    if let Some(fp) = &ep.file_path {
                        set.insert(fp.clone());
                    }
                }
            }
            // Its extras go with the whole of it.
            set.extend(rec.extras.iter().filter(|_| target_part.is_none()).map(|e| e.path.clone()));
            set.into_iter().collect()
        };

        let files = if delete_files { files_to_recycle } else { vec![] };
        let recycled = self.series.recycle(cfg.shelves(), &rec.id, files).await?;

        match target_part {
            None => {
                self.series.delete(&rec.id).await?;
            }
            Some((want_s, None)) => {
                rec.seasons.retain(|s| s.season_number != want_s);
                rec.updated_at = Utc::now().to_rfc3339();
                self.series.put(&rec).await?;
            }
            Some((want_s, Some(want_e))) => {
                if let Some(s) = rec.seasons.iter_mut().find(|s| s.season_number == want_s)
                    && let Some(ep) = s.episodes.iter_mut().find(|e| e.episode_number == want_e)
                {
                    ep.unfiled();
                    ep.monitored = false;
                }
                rec.updated_at = Utc::now().to_rfc3339();
                self.series.put(&rec).await?;
            }
        }

        let gone = TitleRemoved {
            item_id: rec.id,
            title: rec.about.title,
            part: part.map(str::to_owned),
            recycled,
            ..Default::default()
        };
        Ok(self.history.removed(MEDIA_TYPE, None, delete_files, gone).await)
    }
}

/// Has `rec`'s `parts` (a season, or an episode of it; with none, all of
/// it) monitored, and searched for though their files are gone.
fn ask_for(rec: &mut SeriesRecord, parts: &[(u32, Option<u32>)]) {
    if parts.is_empty() {
        rec.want_again(None, None);
    }
    for (season, episode) in parts {
        rec.want_again(Some(*season), *episode);
    }

    // Apply season / episode monitoring from `item.parts` (or monitor all if whole-series request)
    if parts.is_empty() {
        if rec.seasons.is_empty() {
            rec.ensure_season_mut(1, true);
        } else {
            for s in &mut rec.seasons {
                s.monitored = true;
                for ep in &mut s.episodes {
                    ep.monitored = true;
                }
            }
        }
    } else {
        for (season_num, maybe_ep) in parts {
            let season = rec.ensure_season_mut(*season_num, true);
            season.monitored = true;
            match maybe_ep {
                Some(ep_num) => {
                    if let Some(ep) = season.episodes.iter_mut().find(|e| e.episode_number == *ep_num) {
                        ep.monitored = true;
                    } else {
                        season.episodes.push(EpisodeRecord {
                            season_number: *season_num,
                            episode_number: *ep_num,
                            monitored: true,
                            ..Default::default()
                        });
                        season.episodes.sort_by_key(|e| e.episode_number);
                    }
                }
                None => {
                    for ep in &mut season.episodes {
                        ep.monitored = true;
                    }
                }
            }
        }
    }
}

/// An episode's part id (`s1e2`): its season (0, the specials) and episode.
pub(crate) fn episode_part(raw: &str) -> Option<(u32, u32)> {
    let raw = raw.trim().to_ascii_lowercase();
    let (s, e) = raw.strip_prefix('s')?.split_once('e')?;
    let (s, e) = (s.parse::<u32>().ok()?, e.parse::<u32>().ok()?);
    (e > 0).then_some((s, e))
}

fn parse_single_part(raw: &str) -> Option<(u32, Option<u32>)> {
    if let Some((s, e)) = episode_part(raw) {
        return (s > 0).then_some((s, Some(e)));
    }
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix('s') {
        let s = rest.parse::<u32>().ok()?;
        return (s > 0).then_some((s, None));
    }
    let s = trimmed.parse::<u32>().ok()?;
    (s > 0).then_some((s, None))
}

pub(crate) fn parse_requested_parts(parts: &[String]) -> Vec<(u32, Option<u32>)> {
    parts.iter().filter_map(|p| parse_single_part(p)).collect()
}

fn merge_catalogue_parts(rec: &mut SeriesRecord, parts: &[ItemPart], default_monitored: bool) {
    for sp in parts {
        let season_num = sp.number.or_else(|| parse_single_part(&sp.id).map(|(s, _)| s));
        let Some(s_num) = season_num.filter(|&n| n > 0) else {
            continue;
        };
        let season = rec.ensure_season_mut(s_num, default_monitored);
        for ep in &sp.parts {
            let ep_num = ep.number.or_else(|| parse_single_part(&ep.id).and_then(|(_, e)| e));
            let Some(e_num) = ep_num.filter(|&n| n > 0) else {
                continue;
            };
            let title = Some(ep.label.trim()).filter(|s| !s.is_empty()).map(str::to_owned);
            let air_date = ep.released.as_deref().map(str::trim).filter(|s| s.len() >= 10).map(|s| s[..10].to_owned());

            if let Some(existing) = season.episodes.iter_mut().find(|e| e.episode_number == e_num) {
                existing.absolute = ep.absolute;
                if existing.title.is_none() {
                    existing.title = title;
                }
                if existing.air_date.is_none() {
                    existing.air_date = air_date;
                }
            } else {
                season.episodes.push(EpisodeRecord {
                    season_number: s_num,
                    episode_number: e_num,
                    absolute: ep.absolute,
                    title,
                    air_date,
                    monitored: season.monitored,
                    has_file: false,
                    ..Default::default()
                });
            }
        }
        season.episodes.sort_by_key(|e| e.episode_number);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(id: &str, number: Option<u32>, label: &str, released: Option<&str>, parts: Vec<ItemPart>) -> ItemPart {
        ItemPart {
            id: id.into(),
            label: label.into(),
            number,
            released: released.map(str::to_owned),
            parts,
            ..Default::default()
        }
    }

    #[test]
    fn the_catalogues_seasons_fill_in_what_the_series_lacks_and_keep_what_it_has() {
        let mut rec = SeriesRecord::default();
        let kept = rec.ensure_season_mut(1, false);
        kept.episodes.push(EpisodeRecord {
            season_number: 1,
            episode_number: 2,
            title: Some("Kept".into()),
            monitored: true,
            has_file: true,
            ..Default::default()
        });
        let catalogue = vec![
            part(
                "s1",
                None,
                "Season 1",
                None,
                vec![
                    part("s1e2", None, "Catalogue's", Some("2026-01-08T00:00:00Z"), vec![]),
                    part("x", Some(1), "  Pilot ", Some("2026-01-01"), vec![]),
                    part("s1e0", None, "No number", None, vec![]),
                    part("s1e3", None, "   ", Some("2026"), vec![]),
                ],
            ),
            part("x", Some(2), "Season 2", None, vec![part("e", Some(1), "Next", None, vec![])]),
            part("specials", None, "Specials", None, vec![part("s0e1", None, "Special", None, vec![])]),
            part("x", Some(0), "Season 0", None, vec![part("e", Some(1), "Special", None, vec![])]),
        ];
        merge_catalogue_parts(&mut rec, &catalogue, true);

        let seasons: Vec<_> = rec.seasons.iter().map(|s| (s.season_number, s.monitored)).collect();
        assert_eq!(seasons, [(1, false), (2, true)], "season 0 and a part naming none are passed over");
        let got = |s: usize| -> Vec<_> {
            rec.seasons[s]
                .episodes
                .iter()
                .map(|e| (e.episode_number, e.title.as_deref(), e.air_date.as_deref(), e.monitored, e.has_file))
                .collect()
        };
        assert_eq!(
            got(0),
            [
                (1, Some("Pilot"), Some("2026-01-01"), false, false),
                // Kept as it was but for the air date it lacked.
                (2, Some("Kept"), Some("2026-01-08"), true, true),
                // No title, and a date too short to be one.
                (3, None, None, false, false),
            ]
        );
        assert_eq!(got(1), [(1, Some("Next"), None, true, false)]);
    }

    #[test]
    fn the_catalogues_absolute_numbers_are_kept_over_what_was() {
        let mut rec = SeriesRecord::default();
        rec.ensure_season_mut(2, true).episodes.push(EpisodeRecord {
            season_number: 2,
            episode_number: 1,
            absolute: Some(4),
            ..Default::default()
        });
        let episode = |n, absolute| ItemPart { absolute, ..part("e", Some(n), "", None, vec![]) };
        let catalogue = vec![part("s2", Some(2), "Season 2", None, vec![episode(1, Some(5)), episode(2, None)])];
        merge_catalogue_parts(&mut rec, &catalogue, true);
        let absolute: Vec<_> = rec.seasons[0].episodes.iter().map(|e| e.absolute).collect();
        assert_eq!(absolute, [Some(5), None]);
    }
}
