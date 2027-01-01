//! Following a tag (`director:Ada Vance`, `studio:Northlight`): each
//! follow its follower's, in the mode they chose, beside what the
//! `follows` job last found for it ([`Checked`]); and those titles shown
//! to them in Discover and the calendar.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, NaiveDate, Utc};
use palantarr_sdk::{
    AppRequest, CalendarEntry, CalendarQuery, CatalogueTitle, ContentRating, DiscoverItem, DiscoverList,
    DiscoverRequest, Discovered, image_ref, parse_image_ref,
    relay::Relayed,
    runtime::{Expect, Host, PluginError, PluginStore},
    service, share_an_id,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::record::{Cover, Record};
use crate::routes::body;
use crate::store::{load, the_host};
use crate::{Requests, TAG_CHECKS_COLLECTION, TAG_FOLLOWS_COLLECTION};

/// The most titles kept of one follow's last check, and shown.
pub(crate) const TITLES_KEPT: usize = 50;
/// The most followed tags whose titles are checked against the library,
/// to mark those held, in one Discover or calendar answer.
const HELD_CHECKED: usize = 20;

/// What a follow of a tag does with a title new to it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FollowMode {
    /// Tells its follower of it.
    #[default]
    Notify,
    /// Opens a request for it, for its follower.
    Request,
    /// Only shows it, in Discover and the calendar.
    Show,
}

/// A tag a user follows: kept as theirs, by [`tag_key`]. They may write it
/// as they like, so it says nothing of who they are or what they may do.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagFollow {
    /// A `tags` field's id, lower-cased.
    pub prefix: String,
    pub value: String,
    /// Only titles of these media types; none, of any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub media_types: Vec<String>,
    pub mode: FollowMode,
    pub created_at: DateTime<Utc>,
}

impl TagFollow {
    /// `prefix:value`, as the library's query and its follower read it.
    pub(crate) fn tag(&self) -> String {
        format!("{}:{}", self.prefix, self.value)
    }
}

/// What the `follows` job last found for a follow, kept beside it (by the
/// same key): when, the titles it found, every title it has seen (so a
/// title is acted on once), those of them it was refused (by what they're
/// seen as: why), and why its last check failed, if it did.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Checked {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) checked_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub(crate) titles: Vec<FoundTitle>,
    #[serde(default)]
    pub(crate) seen: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) refused: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) error: Option<String>,
}

/// A title a catalogue answered for a followed tag.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct FoundTitle {
    /// The catalogue that answered it.
    pub(crate) plugin: String,
    pub(crate) media_type: String,
    pub(crate) id: String,
    pub(crate) title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) release_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) cover: Option<Cover>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) link: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) external_ids: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) content_rating: Option<ContentRating>,
}

impl FoundTitle {
    /// `t`, as catalogue `plugin` answered it: its image one of that
    /// plugin's, or a URL.
    pub(crate) fn answered(plugin: &str, t: CatalogueTitle) -> Self {
        let cover = t.image.as_deref().and_then(|image| match parse_image_ref(image) {
            Some(reference) => Some(Cover { plugin: Some(plugin.to_owned()), image: image_ref(reference) }),
            None => Cover::sent(image),
        });
        FoundTitle {
            plugin: plugin.to_owned(),
            media_type: t.media_type,
            id: t.id,
            title: t.title,
            release_date: t.release_date,
            cover,
            link: t.link,
            external_ids: t.external_ids,
            content_rating: t.content_rating,
        }
    }

    /// What it's known by among the titles seen: its catalogue's id.
    pub(crate) fn seen_as(&self) -> String {
        format!("{}|{}|{}", self.plugin, self.media_type, self.id)
    }

    /// Whether it's `other` from another catalogue: it shares an id.
    pub(crate) fn same_as(&self, other: &FoundTitle) -> bool {
        self.media_type == other.media_type
            && (self.seen_as() == other.seen_as() || share_an_id(&self.external_ids, &other.external_ids))
    }

    fn released(&self) -> Option<NaiveDate> {
        let date = self.release_date.as_deref()?.trim().get(..10)?;
        NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()
    }

    /// Its cover as a merged view hands it on: one of Requests' own
    /// images, relayed from its catalogue.
    fn image_ref(&self) -> Option<String> {
        let cover = self.cover.as_ref()?;
        let Some(plugin) = &cover.plugin else { return Some(cover.image.clone()) };
        Some(Relayed::image_ref(service::ARTWORK, Some(&self.media_type), plugin, &cover.image))
    }
}

/// The key of the follow of `prefix:value`: its value ignoring case.
pub(crate) fn tag_key(prefix: &str, value: &str) -> String {
    format!("{prefix}:{}", value.to_lowercase())
}

#[derive(Deserialize)]
struct FollowTag {
    prefix: String,
    value: String,
    mode: FollowMode,
    /// Only titles of these; not sent, as the follow had them.
    #[serde(default)]
    media_types: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct UnfollowTag {
    key: String,
}

/// A tag follow as its follower is shown it: with its key, its last
/// check, and the titles found, each marked when they've requested it, or
/// (why) it was refused them.
#[derive(Serialize)]
struct ShownFollow {
    key: String,
    prefix: String,
    value: String,
    media_types: Vec<String>,
    mode: FollowMode,
    created_at: DateTime<Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    checked_at: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    titles: Vec<Value>,
}

impl ShownFollow {
    fn new(key: String, f: TagFollow, checked: Checked, requested: &BTreeSet<(String, String)>) -> Self {
        let titles = checked
            .titles
            .iter()
            .map(|t| {
                let asked = requested.contains(&(t.media_type.clone(), t.id.clone()));
                json!({
                    "plugin": t.plugin, "media_type": t.media_type, "id": t.id, "title": t.title,
                    "release_date": t.release_date, "link": t.link, "requested": asked,
                    "refused": checked.refused.get(&t.seen_as()),
                    "image": t.cover.as_ref().map(|c| c.served(&t.media_type)),
                })
            })
            .collect();
        let TagFollow { prefix, value, media_types, mode, created_at } = f;
        ShownFollow {
            key,
            prefix,
            value,
            media_types,
            mode,
            created_at,
            checked_at: checked.checked_at,
            error: checked.error,
            titles,
        }
    }
}

/// `store`'s tag follows, each with its last check, by key.
pub(crate) async fn followed(store: &PluginStore) -> Result<Vec<(String, TagFollow, Checked)>, PluginError> {
    let follows = store.list_all::<TagFollow>(TAG_FOLLOWS_COLLECTION, "", None).await.map_err(PluginError::upstream)?;
    let checks = store.list_all::<Checked>(TAG_CHECKS_COLLECTION, "", None).await.map_err(PluginError::upstream)?;
    let mut checks: BTreeMap<String, Checked> = checks.into_iter().map(|d| (d.key, d.value)).collect();
    Ok(follows.into_iter().map(|d| (d.key.clone(), d.value, checks.remove(&d.key).unwrap_or_default())).collect())
}

/// What `user` asked for, by media type and id.
async fn requested_by(h: &Host, user: &str) -> Result<BTreeSet<(String, String)>, PluginError> {
    let mine: Vec<Record> = load(h, &format!("{user}|")).await?.into_iter().map(|d| d.value).collect();
    Ok(mine.into_iter().map(|r| (r.media_type, r.item_id)).collect())
}

/// The caller's tag follows, as they're shown them, newest first.
pub(crate) async fn shown_follows(h: &Host, user: &str) -> Result<Vec<Value>, PluginError> {
    let mut mine = followed(&h.user_store()).await?;
    mine.sort_by(|a, b| b.1.created_at.cmp(&a.1.created_at).then_with(|| a.0.cmp(&b.0)));
    let requested = requested_by(h, user).await?;
    Ok(mine.into_iter().map(|(k, f, c)| json!(ShownFollow::new(k, f, c, &requested))).collect())
}

impl Requests {
    /// Follows a tag in a mode, or changes the mode it's followed in.
    pub(crate) async fn follow_tag(&self, r: &AppRequest) -> Result<Value, PluginError> {
        let c = palantarr_sdk::runtime::require("request")?;
        let input: FollowTag = body(r)?;
        let (prefix, value) = (input.prefix.trim().to_lowercase(), input.value.trim().to_owned());
        if prefix.is_empty() || value.is_empty() {
            return Err(PluginError::BadRequest("prefix and value are required".into()));
        }
        let k = tag_key(&prefix, &value);
        let h = the_host()?;
        let mine = h.user_store();
        let kept = mine.get::<TagFollow>(TAG_FOLLOWS_COLLECTION, &k).await.map_err(PluginError::upstream)?;
        let media_types = match input.media_types {
            Some(types) => types.into_iter().map(|t| t.trim().to_owned()).filter(|t| !t.is_empty()).collect(),
            None => kept.as_ref().map(|d| d.value.media_types.clone()).unwrap_or_default(),
        };
        let rec = TagFollow {
            prefix,
            value,
            media_types,
            mode: input.mode,
            created_at: kept.map_or_else(Utc::now, |d| d.value.created_at),
        };
        let _ = mine.put(TAG_FOLLOWS_COLLECTION, &k, &rec, Expect::Any).await.map_err(PluginError::upstream)?;
        let checked = mine.get::<Checked>(TAG_CHECKS_COLLECTION, &k).await.map_err(PluginError::upstream)?;
        let requested = requested_by(&h, &c.user).await?;
        Ok(json!(ShownFollow::new(k, rec, checked.map(|d| d.value).unwrap_or_default(), &requested)))
    }

    pub(crate) async fn unfollow_tag(&self, r: &AppRequest) -> Result<Value, PluginError> {
        palantarr_sdk::runtime::require("request")?;
        let input: UnfollowTag = body(r)?;
        let mine = the_host()?.user_store();
        for collection in [TAG_FOLLOWS_COLLECTION, TAG_CHECKS_COLLECTION] {
            let _ = mine.delete(collection, &input.key, Expect::Any).await.map_err(PluginError::upstream)?;
        }
        Ok(json!({ "unfollowed": input.key }))
    }
}

/// The titles the caller's followed tags last found, each with the tag it
/// was found by and whether they hold it (the library, asked by that tag);
/// none for no caller.
async fn found_for_caller() -> Result<Vec<(String, FoundTitle, bool)>, PluginError> {
    let (Some(h), Some(_)) = (palantarr_sdk::runtime::host(), palantarr_sdk::runtime::caller()) else {
        return Ok(vec![]);
    };
    let mut out: Vec<(String, FoundTitle, bool)> = vec![];
    for (n, (_, follow, checked)) in followed(&h.user_store()).await?.into_iter().enumerate() {
        let held = if n < HELD_CHECKED && !checked.titles.is_empty() { held(&h, &follow).await } else { vec![] };
        for t in checked.titles {
            if !out.iter().any(|(_, o, _)| o.same_as(&t)) {
                let have = held.iter().any(|ids| share_an_id(ids, &t.external_ids));
                out.push((follow.tag(), t, have));
            }
        }
    }
    Ok(out)
}

/// The external ids of what the caller holds carrying `follow`'s tag;
/// none, said in the log, when the library doesn't answer.
async fn held(h: &Host, follow: &TagFollow) -> Vec<BTreeMap<String, String>> {
    let q = format!("{}:\"{}\"", follow.prefix, follow.value.replace('"', ""));
    match h.library_page(&[], Some(&q), 0, TITLES_KEPT).await {
        Ok(page) => page.rows.into_iter().map(|r| r.item.item.external_ids).collect(),
        Err(e) => {
            palantarr_sdk::log::warn!(tag = follow.tag(); "couldn't ask the library what's held: {e}");
            vec![]
        }
    }
}

/// `discover`: the caller's followed tags' titles still to come, as one
/// `upcoming` list.
pub(crate) async fn discover(payload: Value) -> Result<Value, PluginError> {
    let req = DiscoverRequest::from_payload(payload).map_err(PluginError::BadRequest)?;
    if !req.wants_list("upcoming") {
        return Ok(json!(Discovered::default()));
    }
    let today = Utc::now().date_naive();
    let items: Vec<DiscoverItem> = found_for_caller()
        .await?
        .into_iter()
        .filter(|(_, t, _)| req.wants_media(&t.media_type) && t.released().is_none_or(|d| d >= today))
        .take(req.limit_or(TITLES_KEPT, TITLES_KEPT))
        .map(|(tag, t, held)| DiscoverItem {
            year: palantarr_sdk::year_of(t.release_date.as_deref().unwrap_or_default()),
            image: t.image_ref(),
            subtitle: Some(format!("Following {tag}")),
            id: t.id,
            media_type: t.media_type,
            title: t.title,
            overview: None,
            external_ids: t.external_ids,
            in_library: held,
            content_rating: t.content_rating,
            link: t.link,
        })
        .collect();
    let lists = if items.is_empty() {
        vec![]
    } else {
        vec![DiscoverList { id: "upcoming".into(), label: "Upcoming".into(), items }]
    };
    Ok(json!(Discovered { lists, failures: vec![] }))
}

/// `calendar`: the caller's followed tags' titles dated within `q`.
pub(crate) async fn calendar(q: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
    let found = found_for_caller().await?;
    Ok(found
        .into_iter()
        .filter_map(|(tag, t, held)| {
            let day = t.released().filter(|d| *d >= q.start && *d <= q.end)?;
            Some(CalendarEntry {
                id: format!("follow-{}-{}", t.media_type, t.id),
                label: format!("Following {tag}"),
                available: held,
                image: t.image_ref(),
                media_type: t.media_type,
                title: t.title,
                link: t.link,
                external_ids: t.external_ids,
                ..CalendarEntry::all_day(day)
            })
        })
        .collect())
}
