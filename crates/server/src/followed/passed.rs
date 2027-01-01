//! Places that gave way to one reached later, where a user was in an item
//! on two devices apart: beside the place that stands, in a document of
//! this device's alone, in a collection no plugin can name ([`PASSED`]).
//! Said for as long as that place stands, if the other was further on.

use palantarr_api::PassedPlace;
use palantarr_sdk::ProgressItem;
use palantarr_store::{plugin_data::Scope, sync::Change};
use serde::{Deserialize, Serialize};

use crate::{
    api::AppState,
    follow::{Follow, stored},
    places::{self, Place},
};

/// The collection they're in: it goes nowhere.
const PASSED: &str = "@passed";

/// The place `left`, which gave way to `stands`.
#[derive(Serialize, Deserialize)]
struct Passed {
    left: ProgressItem,
    stands: Place,
}

/// Keeps the place `left` had, which gives way to `stands`, in the same item.
pub(crate) async fn note(s: &AppState, f: &Follow, left: &Change, stands: Place) -> Result<(), String> {
    let Some(place) = Place::of(left) else { return Ok(()) };
    let passed = Passed { left: place.shown(left.written_at), stands };
    let text = serde_json::to_string(&passed).map_err(stored)?;
    let scope = Scope { plugin: &left.plugin, owner: &f.owner };
    s.store.put_text(scope, PASSED, &left.key, &text, left.written_at, None).await.map(drop).map_err(stored)
}

/// Those to be shown to who's signed in.
pub(crate) async fn shown(s: &AppState, f: &Follow) -> Result<Vec<PassedPlace>, String> {
    let user = f.screens().user();
    let mut kept: Vec<(String, String, Passed)> = vec![];
    let each = |c: Change| match serde_json::from_str(c.body.as_deref().unwrap_or_default()) {
        Ok(passed) => kept.push((c.plugin, c.key, passed)),
        Err(e) => tracing::warn!(plugin = %c.plugin, key = %c.key, error = %e, "a place can't be read"),
    };
    s.store.each_standing(&f.owner, PASSED, each).await.map_err(stored)?;
    let mut shown = vec![];
    for (plugin, key, passed) in kept {
        let Some(now) = places::stored(&s.store, &plugin, &f.owner, &key).await.map_err(stored)? else { continue };
        let stands = Place::of(&now).filter(|p| *p == passed.stands && Some(&p.user) == user.as_ref());
        let Some(stands) = stands.map(|p| p.shown(now.written_at)) else { continue };
        if further(&passed.left, &stands) {
            shown.push(PassedPlace { plugin, left: passed.left, stands });
        }
    }
    Ok(shown)
}

/// Whether `left` got further than `stands`; where neither says how far,
/// whether it's elsewhere.
fn further(left: &ProgressItem, stands: &ProgressItem) -> bool {
    if left.finished || stands.finished {
        return !stands.finished;
    }
    match (left.position, stands.position) {
        (Some(left), Some(stands)) => left > stands,
        _ => left.cursor != stands.cursor,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_further_on_or_elsewhere_is_said() {
        let at = |position: Option<f64>, cursor: &str| ProgressItem {
            position,
            cursor: Some(cursor.into()),
            ..Default::default()
        };
        let finished = || ProgressItem { finished: true, ..Default::default() };
        assert!(further(&at(Some(0.6), "b"), &at(Some(0.4), "a")));
        assert!(!further(&at(Some(0.4), "a"), &at(Some(0.6), "b")));
        assert!(!further(&at(Some(0.4), "a"), &at(Some(0.4), "b")));
        assert!(further(&finished(), &at(Some(0.9), "z")));
        assert!(!further(&at(Some(0.9), "z"), &finished()));
        assert!(!further(&finished(), &finished()));
        assert!(further(&at(None, "b"), &at(Some(0.4), "a")));
        assert!(!further(&at(None, "a"), &at(None, "a")));
    }
}
