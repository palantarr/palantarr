//! What the listing as last seen adds to this server's merged views: the
//! library, its counts, the media types and search each take this
//! server's own items and then [`listed`]'s, as this device has them; the
//! calendar its own entries and then [`listed_calendar`]'s.

use std::{collections::BTreeMap, sync::Arc};

use chrono::NaiveDate;
use palantarr_sdk::{CalendarEntry, Field, FromPlugin, Item, MediaTypeView, service};

use super::Offline;
use crate::{api::AppState, follow::Follow, media::OfTypes};

/// The listing's part in a merged view: its fields, and its items of the
/// types asked, available when kept here ([`super::Offline::items`]).
pub(crate) struct Listed {
    pub fields: Vec<Field>,
    pub items: Vec<FromPlugin<Item>>,
}

/// What the listing adds to a merged view of `of`; none when this server
/// keeps no copy of a server it follows.
pub(crate) fn listed(s: &AppState, of: &OfTypes) -> Option<Listed> {
    let copy = copy(s)?;
    let items = copy.items().into_iter().filter(|i| of.has(&i.item.media_type)).collect();
    Some(Listed { fields: copy.fields(), items })
}

/// The listing's calendar entries of `of` from `start` to `end` (days,
/// both included), as they were there; none when this server keeps no copy
/// of a server it follows.
pub(crate) fn listed_calendar(
    s: &AppState,
    of: &OfTypes,
    start: NaiveDate,
    end: NaiveDate,
) -> Vec<FromPlugin<CalendarEntry>> {
    let Some(copy) = copy(s) else { return vec![] };
    let within = |e: &FromPlugin<CalendarEntry>| (start..=end).contains(&e.item.at.date_naive());
    copy.calendar().into_iter().filter(|e| of.has(&e.item.media_type) && within(e)).collect()
}

/// The copy this server keeps of a server it follows, if any.
fn copy(s: &AppState) -> Option<&Arc<Offline>> {
    s.follows.as_ref().and_then(Follow::offline)
}

/// What this device does with the listing's items, whatever was offered there.
const SERVED_HERE: [&str; 2] = [service::LIBRARY, service::SEARCH];

/// Adds the listing's media types to this server's `views`: each the
/// server offered a library of, with its plugins there, and served here as
/// a library and search over the listing.
pub(crate) fn add_media_types(s: &AppState, views: &mut BTreeMap<String, MediaTypeView>) {
    let Some(copy) = copy(s) else { return };
    for there in copy.media_types().into_iter().filter(|v| v.services.iter().any(|c| c == service::LIBRARY)) {
        let view = views.entry(there.media_type.id.clone()).or_insert_with(|| MediaTypeView {
            plugins: vec![],
            services: vec![],
            ..there.clone()
        });
        if view.media_type.icon.is_none() {
            view.media_type.icon.clone_from(&there.media_type.icon);
        }
        if view.media_type.browse_by.is_none() {
            view.media_type.browse_by.clone_from(&there.media_type.browse_by);
        }
        crate::media::merge_fields(&mut view.media_type.fields, &there.media_type.fields);
        for p in there.plugins {
            if !view.plugins.contains(&p) {
                view.plugins.push(p);
            }
        }
        for c in SERVED_HERE {
            if !view.services.iter().any(|x| x == c) {
                view.services.push(c.to_owned());
            }
        }
    }
}
