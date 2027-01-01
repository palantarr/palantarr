//! Where each user got to in an item: a document of theirs like a
//! plugin's, but the server's own, in a collection no plugin can name
//! ([`PLACES`]) of the item's plugin. So a server following this one pulls
//! it as it does any (see [`crate::sync`]), and it goes when the plugin is
//! forgotten. Only saving a place writes one: pushed as a document it's
//! refused, since which of two places stands is judged here ([`settle`]).
//!
//! The one reached later stands, by when it was reached, not when it came;
//! so a finished title stays finished unless it was started again after.
//! When is said by whatever clock the device has: what that is out by when
//! it's sent is taken off, and nothing is reached after it came
//! ([`reached`]).

use axum::{http::StatusCode, response::Response};
use chrono::{DateTime, Utc};
use palantarr_api::PlaceReached;
use palantarr_sdk::{FromPlugin, ProgressItem, ProgressUpdate, http::encode_component as enc};
use palantarr_store::{Store, plugin_data::Scope, sync::Change};
use serde::{Deserialize, Serialize};

use crate::{
    api::{AppState, error},
    auth::User,
    follow::Follow,
    plugin_store::store_failed,
};

/// The collection places are in: no name a plugin's may have.
pub(crate) const PLACES: &str = "@places";
/// How often one is judged again when another is saved meanwhile.
const TRIES: usize = 5;

/// A place, as it's stored: written when it was reached.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Place {
    /// Whose, by their id on the server the item is on. Empty for an item
    /// of a device's own: it goes nowhere.
    pub user: String,
    #[serde(flatten)]
    pub update: ProgressUpdate,
}

impl Place {
    pub fn new(user: &str, update: ProgressUpdate) -> Place {
        Place { user: user.to_owned(), update: ProgressUpdate { reached_at: None, ..update } }
    }

    /// `item`, as something else said it, as `user`'s place.
    pub fn from_item(user: &str, item: ProgressItem) -> Place {
        let ProgressItem { item_id, media_type, finished, position, cursor, external_ids, .. } = item;
        let update = ProgressUpdate { item_id, media_type, finished, position, cursor, external_ids, reached_at: None };
        Place::new(user, update)
    }

    /// The one `c` left, if it's one.
    pub fn of(c: &Change) -> Option<Place> {
        let body = c.body.as_ref().filter(|_| c.collection == PLACES)?;
        serde_json::from_str(body)
            .inspect_err(|e| tracing::warn!(plugin = %c.plugin, key = %c.key, error = %e, "a place can't be read"))
            .ok()
    }

    /// Its document's key.
    pub fn key(&self) -> String {
        key(&self.user, &self.update.media_type, &self.update.item_id)
    }

    pub fn text(&self) -> palantarr_store::Result<String> {
        Ok(serde_json::to_string(self)?)
    }

    /// As it's answered, reached `at`.
    pub fn shown(self, at: DateTime<Utc>) -> ProgressItem {
        let ProgressUpdate { item_id, media_type, finished, position, cursor, external_ids, .. } = self.update;
        ProgressItem {
            title: item_id.clone(),
            item_id,
            media_type,
            finished,
            position,
            cursor,
            count: 1,
            last_at: Some(at),
            size_bytes: None,
            external_ids,
        }
    }
}

/// The key of `user`'s place in an item.
pub(crate) fn key(user: &str, media_type: &str, item_id: &str) -> String {
    format!("{}:{}:{item_id}", enc(user), enc(media_type))
}

/// Whose the places saved here itself are, in them: on a device, no one's
/// on the server it follows.
fn whose<'u>(s: &AppState, user: &'u User) -> &'u str {
    if s.follows.is_some() { "" } else { &user.id }
}

/// The last change to `owner`'s place under `key`, for an item of `plugin`.
pub(crate) async fn stored(
    store: &Store,
    plugin: &str,
    owner: &str,
    key: &str,
) -> palantarr_store::Result<Option<Change>> {
    store.last_change(Scope { plugin, owner }, PLACES, key).await
}

/// `user`'s place in an item of `plugin`, as saved here.
pub(crate) async fn saved(
    s: &AppState,
    user: &User,
    (plugin, media_type, item_id): (&str, &str, &str),
) -> palantarr_store::Result<Option<ProgressItem>> {
    let c = stored(&s.store, plugin, &user.id, &key(whose(s, user), media_type, item_id)).await?;
    Ok(c.and_then(|c| Place::of(&c).map(|p| p.shown(c.written_at))))
}

/// `user`'s places in every item, as saved here: on a device, those synced
/// from the server it follows (theirs by their id there) and those as each
/// kept item was kept too.
pub(crate) async fn all(s: &AppState, user: &User) -> palantarr_store::Result<Vec<FromPlugin<ProgressItem>>> {
    if user.is_anonymous() {
        return Ok(vec![]);
    }
    let there = s.follows.as_ref().and_then(|f| f.screens().user());
    let theirs = |p: &Place| p.user == whose(s, user) || Some(&p.user) == there.as_ref();
    let mut all = vec![];
    let each = |c: Change| {
        if let Some(place) = Place::of(&c).filter(theirs) {
            all.push(FromPlugin { plugin: c.plugin, item: place.shown(c.written_at) });
        }
    };
    s.store.each_standing(&user.id, PLACES, each).await?;
    if let (Some(copy), Some(there)) = (s.follows.as_ref().and_then(Follow::offline), &there) {
        all.extend(copy.places_as_kept(there));
    }
    Ok(all)
}

/// When `place` was reached, by the server's clock, which says `now`: what
/// the sender's is out by, as it says, is taken off; never later than now.
pub(crate) fn reached(place: &PlaceReached, now: DateTime<Utc>) -> DateTime<Utc> {
    let Some(at) = place.update.reached_at else { return now };
    let behind = place.sent_at.map_or_else(chrono::Duration::zero, |sent| now - sent);
    at.checked_add_signed(behind).map_or(now, |at| at.min(now))
}

/// Of the places `standing`, the one that stands against another reached
/// `at`: the latest, if it was reached after; where none says when, one
/// finished, unless this one is too.
fn later(standing: &[ProgressItem], at: DateTime<Utc>, finished: bool) -> Option<&ProgressItem> {
    match standing.iter().filter(|i| i.last_at.is_some()).max_by_key(|i| i.last_at) {
        Some(last) => (last.last_at > Some(at)).then_some(last),
        None => standing.iter().find(|i| i.finished && !finished),
    }
}

/// Saves where `user` got to in an item of `plugin`, reached `at`; or
/// answers the place that stands instead, of the one here and those
/// `standing` elsewhere, reached later. One reached now (`standing` none)
/// is saved whatever stands. Nobody's (anonymous) isn't kept.
#[allow(clippy::result_large_err)]
pub(crate) async fn settle(
    s: &AppState,
    user: &User,
    plugin: &str,
    update: &ProgressUpdate,
    at: DateTime<Utc>,
    standing: Option<Vec<ProgressItem>>,
) -> Result<Option<ProgressItem>, Response> {
    if user.is_anonymous() {
        return Ok(None);
    }
    let place = Place::new(whose(s, user), update.clone());
    let (key, text) = (place.key(), place.text().map_err(store_failed)?);
    let scope = Scope { plugin, owner: &user.id };
    let Some(elsewhere) = standing else {
        let saved = s.store.put_text(scope, PLACES, &key, &text, at, None).await;
        return saved.map(|_| None).map_err(store_failed);
    };
    for _ in 0..TRIES {
        let here = stored(&s.store, plugin, &user.id, &key).await.map_err(store_failed)?;
        let mut all = elsewhere.clone();
        all.extend(here.as_ref().and_then(|c| Place::of(c).map(|p| p.shown(c.written_at))));
        if let Some(stands) = later(&all, at, update.finished) {
            return Ok(Some(stands.clone()));
        }
        let expect = here.filter(|c| c.body.is_some()).map_or(0, |c| c.version);
        if s.store.put_text(scope, PLACES, &key, &text, at, Some(expect)).await.map_err(store_failed)?.is_ok() {
            return Ok(None);
        }
    }
    Err(error(StatusCode::SERVICE_UNAVAILABLE, "this place kept being saved elsewhere: try again"))
}

#[cfg(test)]
mod tests {
    use chrono::Duration;

    use super::*;

    fn at(minute: i64) -> DateTime<Utc> {
        DateTime::<Utc>::UNIX_EPOCH + Duration::days(20_000) + Duration::minutes(minute)
    }

    #[test]
    fn a_place_is_reached_by_the_servers_clock_and_never_after_it_came() {
        let reached_at = |p: &PlaceReached| (reached(p, at(100)) - at(0)).num_minutes();
        let said = |reached: Option<i64>, sent: Option<i64>| {
            let update = ProgressUpdate { reached_at: reached.map(at), ..Default::default() };
            reached_at(&PlaceReached { update, sent_at: sent.map(at), user: None })
        };
        assert_eq!(said(None, None), 100, "now, none said");
        assert_eq!(said(Some(40), Some(100)), 40, "a clock that's right");
        assert_eq!(said(Some(1540), Some(1600)), 40, "a day and more ahead");
        assert_eq!(said(Some(-60), Some(0)), 40, "behind");
        assert_eq!(said(Some(40), None), 40);
        assert_eq!(said(Some(1540), None), 100, "ahead, its clock not said");
        assert_eq!(said(Some(1700), Some(1600)), 100, "after it was sent");
        let never = ProgressUpdate { reached_at: Some(DateTime::<Utc>::MAX_UTC), ..Default::default() };
        assert_eq!(reached_at(&PlaceReached { update: never, sent_at: Some(at(0)), user: None }), 100);
    }

    #[test]
    fn the_latest_stands_and_undated_only_one_finished() {
        let item = |when: Option<i64>, finished| ProgressItem { last_at: when.map(at), finished, ..Default::default() };
        let stands = |all: &[ProgressItem], finished| later(all, at(50), finished).is_some();
        assert!(!stands(&[], false));
        assert!(!stands(&[item(Some(49), true)], false), "started again after it");
        assert!(stands(&[item(Some(10), false), item(Some(51), true)], false));
        assert!(stands(&[item(Some(51), false)], true), "started again after this one finished");
        assert!(!stands(&[item(Some(50), false)], false), "the same, sent again");
        assert!(stands(&[item(None, true)], false), "finished, some time");
        assert!(!stands(&[item(None, true)], true));
        assert!(!stands(&[item(None, false)], false));
        assert!(!stands(&[item(None, true), item(Some(20), false)], false), "a dated one says it was started again");
    }
}
