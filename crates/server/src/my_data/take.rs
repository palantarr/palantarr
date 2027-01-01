//! What's a user's, gathered to be put in their archive: the server's own
//! of them, what plugins keep for them, and what only a plugin can say
//! ([`palantarr_sdk::UserData`]). What can't be had is said, never skipped.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use futures::StreamExt as _;
use palantarr_api::my_data::LeftOut;
use palantarr_sdk::{Failure, Manifest, UserData, UserDocOf, UserItem, UserRecord};
use palantarr_store::own_data::Held;

use super::{
    format::{PlaceLine, SettingsFile, TagLine, TitleLine},
    parts::{LeaveOut, PLACES, SETTINGS, TAGS},
    tables,
    titles::Titles,
};
use crate::{
    api::AppState,
    auth::User,
    media::{self, Deadline, PLUGIN_TIMEOUT, Providers, Who},
    shelves::{Shelf, places},
};

/// How many items are looked up at once.
const AT_ONCE: usize = 8;

/// Everything but the documents and files themselves, read as they're sent.
#[derive(Default)]
pub struct Taken {
    pub settings: SettingsFile,
    /// Every plugin installed, running or not, by its manifest as last heard.
    pub manifests: BTreeMap<String, Manifest>,
    pub places: Vec<PlaceLine>,
    pub tags: Vec<TagLine>,
    /// Each tag's title, as it's found here.
    pub tagged: Vec<(String, TitleLine)>,
    /// Every item named in the rest, by how it's named.
    pub titles: BTreeMap<UserItem, TitleLine>,
    /// The collections with documents of theirs that can be given.
    pub held: Vec<Held>,
    /// What each plugin says its documents are, by collection and key.
    pub docs: HashMap<String, HashMap<(String, String), UserDocOf>>,
    pub records: BTreeMap<String, Vec<UserRecord>>,
    /// How many files, and their bytes.
    pub files: (u64, u64),
    pub left_out: Vec<LeftOut>,
    /// What they said to leave out, of it all.
    pub leave_out: LeaveOut,
    pub unasked: Vec<Failure>,
}

/// What is `user`'s here, but for what they `leave_out`.
pub async fn take(s: &AppState, user: &User, leave_out: &LeaveOut) -> palantarr_store::Result<Taken> {
    let mut t = Taken { leave_out: leave_out.clone(), ..Default::default() };
    if !leave_out.has(SETTINGS) {
        (t.settings.settings, t.settings.written_at) = s.store.stamped_settings(&user.id).await?;
    }
    let (count, bytes) = s.store.files_of(&user.id).await?;
    t.files = (count.unsigned_abs(), bytes.unsigned_abs());
    t.manifests = known(s).await?;
    let mut gone: BTreeMap<String, i64> = BTreeMap::new();
    for held in s.store.held_of(&user.id).await? {
        if leave_out.collection(&held.plugin, &held.collection) {
            continue;
        }
        if t.manifests.contains_key(&held.plugin) {
            t.held.push(held);
        } else {
            *gone.entry(held.plugin).or_default() += held.documents;
        }
    }
    for (plugin, documents) in gone {
        t.left_out.push(LeftOut {
            plugin: Some(plugin),
            what: format!("{documents} documents"),
            why: "the plugin isn't installed any more, so which of it is a secret isn't known: with it back, \
                  they're included"
                .into(),
        });
    }
    if !s.store.storage_of(&user.id).await?.is_empty() {
        t.left_out.push(LeftOut {
            plugin: None,
            what: "the sign-in to storage you keep copies in".into(),
            why: "a secret: link it again where you go".into(),
        });
    }
    ask(s, user, &mut t).await;
    not_given(&mut t);
    t.left_out.extend(leave_out.said(&t.manifests));
    let titles = Titles::read(s, user, tables::wanted(&t.manifests)).await;
    if !leave_out.has(PLACES) {
        take_places(s, user, &titles, &mut t).await;
    }
    let tags = if leave_out.has(TAGS) { vec![] } else { s.store.user_tags(&user.id).await? };
    for tag in tags {
        let ids = BTreeMap::from([(tag.scheme.clone(), tag.value.clone())]);
        let found = titles.by_ids(&tag.media_type, &ids).cloned();
        let title = found.as_ref().map(|t| t.title.clone()).unwrap_or_default();
        t.tagged.push((
            tag.tag.clone(),
            found.unwrap_or_else(|| {
                let item = UserItem { media_type: tag.media_type.clone(), ..Default::default() };
                TitleLine { item, external_ids: ids, ..Default::default() }
            }),
        ));
        t.tags.push(TagLine { tag: tag.tag, media_type: tag.media_type, scheme: tag.scheme, value: tag.value, title });
    }
    name(s, user, &titles, &mut t).await;
    Ok(t)
}

/// Every plugin installed, running or not, by its manifest as last heard.
pub(super) async fn known(s: &AppState) -> palantarr_store::Result<BTreeMap<String, Manifest>> {
    let kept = s.store.known_plugins().await?.into_iter();
    let mut known: BTreeMap<String, Manifest> =
        kept.filter_map(|p| Some((p.id, serde_json::from_str(p.manifest.as_deref()?).ok()?))).collect();
    known.extend(s.registry.live().iter().map(|p| (p.manifest.id.clone(), p.manifest.clone())));
    Ok(known)
}

/// Asks each plugin with something to add; one that isn't running, or
/// fails, is named.
async fn ask(s: &AppState, user: &User, t: &mut Taken) {
    let mut asked = Providers { ready: vec![], missing: vec![] };
    let asks = |(id, m): &(&String, &Manifest)| m.user_data && !t.leave_out.has(id);
    for (id, _) in t.manifests.iter().filter(asks) {
        match s.registry.find(id) {
            Some(p) => asked.ready.push(p),
            None => asked.missing.push(Failure::new(id, "it isn't running")),
        }
    }
    let who = Who { http: s.registry.http(), user, grants: &s.grants };
    let take =
        |p: &crate::registry::Plugin| media::post::<UserData, _>(who, p, "user-data/take", &serde_json::json!({}));
    let (answers, failed) = media::fan_out(&asked, Deadline::after(PLUGIN_TIMEOUT), take).await;
    t.unasked = failed;
    for (plugin, UserData { docs, mut records }) in answers {
        let kept = |collection: &str| !t.leave_out.collection(&plugin, collection);
        let docs = docs.into_iter().filter(|d| kept(&d.collection));
        let docs = docs.map(|d| ((d.collection.clone(), d.key.clone()), d)).collect();
        records.retain(|r| kept(&r.collection));
        t.docs.insert(plugin.clone(), docs);
        if !records.is_empty() {
            t.records.insert(plugin, records);
        }
    }
}

/// Notes what plugins have of users that isn't theirs, and the secrets
/// taken out of what is.
fn not_given(t: &mut Taken) {
    let holds: BTreeSet<(&str, &str)> = t.held.iter().map(|h| (h.plugin.as_str(), h.collection.as_str())).collect();
    let mut left = vec![];
    for (id, m) in &t.manifests {
        let said = m.names_users.iter().filter_map(|c| Some((c.collection.clone(), c.not_theirs.clone()?)));
        let secrets = m
            .user_collections
            .iter()
            .filter(|c| !c.secret.is_empty() && holds.contains(&(id.as_str(), c.collection.as_str())));
        let secrets = secrets.map(|c| {
            (format!("{} in {}", c.secret.join(", "), c.collection), "a secret: enter it again where you go".into())
        });
        left.extend(said.chain(secrets).map(|(what, why)| LeftOut { plugin: Some(id.clone()), what, why }));
    }
    t.left_out.extend(left);
}

/// Where they got to: as saved here, and as the plugins on their own
/// account say.
async fn take_places(s: &AppState, user: &User, titles: &Titles, t: &mut Taken) {
    let mut failures = vec![];
    let all = places(s, user, Shelf::InProgress, &media::OfTypes::listed(&[]), &mut failures).await;
    t.unasked.extend(failures);
    let mut latest: BTreeMap<UserItem, PlaceLine> = BTreeMap::new();
    for p in all {
        let line = PlaceLine::new(p.plugin, p.item);
        match latest.get(&line.item) {
            Some(had) if (had.reached_at, had.finished) >= (line.reached_at, line.finished) => {}
            _ => {
                latest.insert(line.item.clone(), line);
            }
        }
    }
    for (item, mut line) in latest {
        if let Some(title) = titles.of(s, user, &item).await {
            line.title.clone_from(&title.title);
            for (scheme, value) in &title.external_ids {
                line.external_ids.entry(scheme.clone()).or_insert_with(|| value.clone());
            }
            t.titles.insert(item, TitleLine { external_ids: line.external_ids.clone(), ..title });
        }
        t.places.push(line);
    }
}

/// Finds the title of every item named, to find it by elsewhere.
async fn name(s: &AppState, user: &User, titles: &Titles, t: &mut Taken) {
    let mut named: BTreeMap<UserItem, String> = BTreeMap::new();
    for d in t.docs.values().flat_map(HashMap::values) {
        named.extend(d.item.clone().map(|i| (i, d.title.clone().unwrap_or_default())));
    }
    for r in t.records.values().flatten() {
        named.extend(r.item.clone().map(|i| (i, r.title.clone().unwrap_or_default())));
    }
    let found = futures::stream::iter(named)
        .map(async |(item, title)| {
            let found = titles.of(s, user, &item).await;
            let line = match found {
                Some(found) => TitleLine { title: if title.is_empty() { found.title } else { title }, ..found },
                None => TitleLine { item: item.clone(), title, ..Default::default() },
            };
            (item, line)
        })
        .buffer_unordered(AT_ONCE)
        .collect::<Vec<_>>()
        .await;
    t.titles.extend(found);
    for p in &t.places {
        t.titles.entry(p.item.clone()).or_insert_with(|| p.titled());
    }
}
