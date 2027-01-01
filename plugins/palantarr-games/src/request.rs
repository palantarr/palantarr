//! Requesting a game.

use std::collections::BTreeMap;

use chrono::Utc;
use palantarr_manager::{GradedManager, Opened, Opening};
use palantarr_sdk::{CatalogueTitle, Item, ItemRef, RequestOutcome, runtime::PluginError};
use serde_json::Value;

use crate::names::same_game;
use crate::{GameRecord, Games, GamesConfig, MEDIA_TYPE, PC, game_id};

impl Games {
    /// Requests a game: resolves metadata via `catalogue.lookup` if available,
    /// persists as `wanted` + `monitored`, and searches for it
    /// ([`GradedManager::requested`]). A game kept without ids is the one
    /// asked for only on a platform it's asked for on ([`platforms_asked`]),
    /// in whichever region: of several copies, one that's here first.
    pub async fn request_game(&self, item: &ItemRef) -> Result<RequestOutcome, PluginError> {
        let own = GamesConfig::now().own;
        let pick = |kept: &[GameRecord], t: &CatalogueTitle| {
            named_on(kept, &t.title, t.year, &platforms_asked(item, Some(&t.fields), |n| own.platform_named(n)))
        };
        let opening = self.games.open_request_as(MEDIA_TYPE, item, GameRecord::is_owned, pick).await?;
        let mut platform = String::new();
        let coined = |o: &mut Opened<GameRecord>| {
            let fields = o.looked_up.as_ref().map(|t| &t.fields);
            let named = platforms_asked(item, fields, |n| own.platform_named(n)).into_iter().next();
            let mut on = named.into_iter().chain(o.kept.as_ref().map(|k| k.platform.clone()));
            platform = on.find(|p| !p.is_empty()).unwrap_or_else(|| PC.into());
            game_id(&platform, &o.about)
        };
        let opened = match self.games.coin(&self.history, opening, GameRecord::is_owned, coined).await? {
            Opening::Done(outcome) => return Ok(outcome),
            Opening::Open(opened) => *opened,
        };
        let (id, asked_as) = (opened.id(), opened.asked_as());
        let wanted = format!("{} added as wanted ({platform}).", opened.about.title);
        let rec = GameRecord {
            id,
            asked_as,
            about: opened.about,
            platform,
            status: "wanted".into(),
            monitored: true,
            updated_at: Utc::now().to_rfc3339(),
            ..opened.kept.unwrap_or_default()
        };
        self.requested(rec, wanted).await
    }
}

/// Which of `kept`, each without ids, the catalogue's `item` is, by its id:
/// as a request for it finds it.
pub(crate) fn by_name(kept: &[GameRecord], item: &Item) -> Option<String> {
    let own = GamesConfig::now().own;
    let asked = platforms_asked(&ItemRef::default(), Some(&item.fields), |n| own.platform_named(n));
    named_on(kept, &item.title, item.year(), &asked)
}

/// Which of `kept` is the game `title` of `year` on one of `platforms` (any,
/// with none said), by its id: of several copies, one that's here first.
fn named_on(kept: &[GameRecord], title: &str, year: Option<i32>, platforms: &[String]) -> Option<String> {
    let is = |g: &&GameRecord| {
        same_game(&g.about.title, title)
            && (platforms.is_empty() || platforms.contains(&g.platform))
            && g.about.year.zip(year).is_none_or(|(ours, theirs)| ours == theirs)
    };
    let mut named: Vec<&GameRecord> = kept.iter().filter(is).collect();
    named.sort_by_key(|g| !g.is_owned());
    // Of two platforms or years, a name alone doesn't pick.
    let first = named.first()?;
    let copies = named.iter().all(|g| g.platform == first.platform && g.about.year == first.about.year);
    copies.then(|| first.id.clone())
}

/// The platforms a request for a game is for, as `platform_named` names
/// them: the variant asked for, else each the catalogue's title
/// (`looked_up`, its fields) is on, first first. None when neither says.
fn platforms_asked(
    item: &ItemRef,
    looked_up: Option<&BTreeMap<String, Value>>,
    platform_named: impl Fn(&str) -> String,
) -> Vec<String> {
    let listed = || looked_up.and_then(|fields| fields.get("released_on")?.as_array().cloned()).unwrap_or_default();
    let named: Vec<String> = match item.variant.as_deref() {
        Some(v) => vec![v.to_owned()],
        None => listed().iter().filter_map(Value::as_str).map(str::to_owned).collect(),
    };
    named.iter().map(|n| platform_named(n)).filter(|p| !p.is_empty()).collect()
}
