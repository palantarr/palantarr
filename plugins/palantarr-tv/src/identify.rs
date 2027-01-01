//! `identify`: what a file or release is, if it's a series' episodes or
//! seasons. From its name and the folders above it (its series', its
//! season's), the type its history gives, catalogue ids already known, the
//! library, and for an episode numbered with no season, its own title.

use std::{collections::BTreeMap, path::PathBuf};

use palantarr_manager::{Named, Weighed, path};
use palantarr_sdk::{Candidate, IdentifyItem};
use palantarr_titles::episode::{self, EpisodeMatch};

use crate::record::{by_absolute, find_matching_series};
use crate::{MEDIA_TYPE, SeasonRecord, SeriesRecord, Tv, TvConfig};

impl palantarr_manager::Identifies for Tv {
    /// Each file among the series kept, an episode numbered with no
    /// season placed by its own title.
    async fn identified_with(
        &self,
        cfg: &TvConfig,
        payload: serde_json::Value,
    ) -> Result<palantarr_sdk::Identified, palantarr_sdk::runtime::PluginError> {
        let library = self.series.list().await?;
        let roots = cfg.roots();
        let asked: Option<palantarr_sdk::IdentifyRequest> = serde_json::from_value(payload.clone()).ok();
        let paths = asked.into_iter().flat_map(|r| r.items).filter_map(|i| i.path).collect();
        let own = own_titles(paths).await;
        palantarr_manager::identify(payload, |item| identify(item, &library, &roots, &own)).await
    }
}

/// Files' own titles, as their headers give them, by path.
pub type OwnTitles = BTreeMap<String, String>;

/// The own titles of those of the files at `paths` whose names number an
/// episode with no season, which a title may place; read on blocking
/// threads.
pub async fn own_titles(paths: Vec<String>) -> OwnTitles {
    let mut titles = OwnTitles::new();
    for path in paths {
        if matches!(episode::parse(&path).episode_match, Some(EpisodeMatch::Numbered { .. }))
            && let Some(title) = palantarr_manager::probed(&path).await.and_then(|p| p.title)
        {
            titles.insert(path, title);
        }
    }
    titles
}

/// What `item` may be, if a series'; `library` is the series TV keeps,
/// `roots` its folders, which name no series, and `own` the files' own
/// titles ([`own_titles`]).
pub fn identify(
    item: &IdentifyItem,
    library: &[SeriesRecord],
    roots: &[PathBuf],
    own: &OwnTitles,
) -> Option<Candidate> {
    let parsed = episode::parse(&item.name);
    let above = path::above_item(item, roots);
    // A number with no season (`Ep.2`), or a name that's a number alone
    // (`02.mkv`, which names no series), is that episode of the season its
    // folder is.
    let number = match &parsed.episode_match {
        Some(EpisodeMatch::Numbered { episode }) => Some(*episode),
        None => episode::bare_episode(&item.name),
        _ => None,
    };
    let by_folder = above
        .iter()
        .find_map(|a| episode::season_folder(&a.name))
        .zip(number)
        .map(|(season, e)| EpisodeMatch::Standard { season, episodes: vec![e] });
    let episode_match = by_folder.clone().or_else(|| parsed.episode_match.clone());
    let mut w = Weighed::start(item, MEDIA_TYPE, episode_match.is_some(), "no season or episode in it")?;
    let bare = parsed.episode_match.is_none() && by_folder.is_some();
    let title = if bare { String::new() } else { parsed.series_title };
    let named = Named { title, year: parsed.year, external_ids: parsed.external_ids };
    let named = w.named(named, &above, |folder| {
        let f = episode::parse(folder);
        Some(Named { title: f.series_title, year: f.year, external_ids: f.external_ids })
    })?;
    let signal = if by_folder.is_some() { "path" } else { "name" };
    let parts = match &episode_match {
        Some(EpisodeMatch::Standard { season, episodes }) => {
            w.signal(signal, "a season and episode", 15);
            episodes.iter().map(|e| episode::episode_id(*season, *e)).collect()
        }
        Some(EpisodeMatch::SeasonPack { seasons }) => {
            w.signal(signal, "a season", 15);
            seasons.iter().map(|s| format!("s{s}")).collect()
        }
        Some(EpisodeMatch::Daily { air_date }) => {
            w.signal(signal, format!("aired {air_date}"), 15);
            vec![]
        }
        // Placed once the series is known, below.
        Some(EpisodeMatch::Numbered { .. }) | None => vec![],
    };
    // The series' `tvshow.nfo`: in its folder, or its season folder's
    // parent. An episode's own .nfo names the episode, not the series.
    let sidecars = item
        .path
        .as_deref()
        .map(std::path::Path::new)
        .into_iter()
        .flat_map(|p| p.ancestors().skip(1).take(2).map(|d| d.join("tvshow.nfo")).collect::<Vec<_>>());
    let sidecar = palantarr_manager::sidecar(sidecars);
    let mut c = w.candidate(item, MEDIA_TYPE, named, parts, sidecar, |n| {
        let rec = find_matching_series(library, None, &n.title, n.year, &n.external_ids)?;
        Some(rec.about.named())
    });
    if let Some(EpisodeMatch::Numbered { episode }) = episode_match {
        let rec = find_matching_series(library, None, &c.title, c.year, &c.external_ids);
        let titles = [
            ("name", "its name", parsed.episode_title.as_deref()),
            ("title", "its own title", item.path.as_deref().and_then(|p| own.get(p)).map(String::as_str)),
        ];
        place(&mut c, rec.map_or(&[][..], |r| &r.seasons), episode, &titles);
    }
    Some(c)
}

/// Places episode `n` of `c`, numbered with no season, among the series'
/// `seasons` (as its catalogue gave them): by the one episode whose title
/// one of `titles` (each its signal, whose and what) names, and by `n`
/// through the series ([`by_absolute`]). Each agrees or not; one
/// disagreeing is reported, the episode's title placing it before its
/// number. Unplaced, it's the series alone.
fn place(c: &mut Candidate, seasons: &[SeasonRecord], n: u32, titles: &[(&str, &str, Option<&str>)]) {
    let counted = counted(seasons, n);
    let titled = titles.iter().find_map(|(signal, whose, text)| Some((signal, whose, titled(seasons, (*text)?)?)));
    let (s, e) = match (titled, counted) {
        (Some((signal, whose, (s, e, title))), counted) => {
            Weighed::adjust(c, signal, format!("{whose} names s{s}e{e}, {title}"), 15);
            if e == n || counted == Some((s, e)) {
                Weighed::adjust(c, "library", format!("its number, episode {n}, agrees"), 15);
            } else {
                let said = counted.map_or(format!("its seasons have no episode {n}"), |(cs, ce)| {
                    format!("its number, episode {n}, is s{cs}e{ce}")
                });
                Weighed::adjust(c, "library", said, -15);
            }
            (s, e)
        }
        (None, Some((s, e))) => {
            Weighed::adjust(c, "library", format!("episode {n}, through the series, is s{s}e{e}"), 15);
            (s, e)
        }
        (None, None) => {
            Weighed::adjust(c, "library", format!("episode {n}, of no season known"), -15);
            return;
        }
    };
    c.parts = vec![episode::episode_id(s, e)];
}

/// The season and episode `seasons`' episode `n` through the series is
/// ([`by_absolute`]): in a series of one season, its `n`th.
fn counted(seasons: &[SeasonRecord], n: u32) -> Option<(u32, u32)> {
    by_absolute(seasons).get(&n).copied()
}

/// The one episode of `seasons` whose title `text` names: its season,
/// number and title. None for none, or several.
fn titled<'a>(seasons: &'a [SeasonRecord], text: &str) -> Option<(u32, u32, &'a str)> {
    let mut named = seasons
        .iter()
        .flat_map(|s| s.episodes.iter().map(move |e| (s.season_number, e)))
        .filter_map(|(s, e)| Some((s, e.episode_number, e.title.as_deref()?)))
        .filter(|(_, _, title)| palantarr_titles::names(text, title));
    let one = named.next()?;
    named.next().is_none().then_some(one)
}
