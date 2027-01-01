//! What a user takes away of Requests, and brings back: what they asked
//! for, reported and wanted removed, which it holds itself, and the items
//! they follow. Brought back, all of it is the caller's, whoever an archive
//! says it was, and nothing in it decides anything: what was still open is
//! asked for again, by the rules, policies and quotas here, and waits for an
//! approver; what's settled is history, without who settled it.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use palantarr_sdk::{
    BringDoc, BringRecords, BroughtDoc, NamesUsers, RecordBrought, RecordsBrought, UserCollection, UserData, UserDocOf,
    UserItem, UserRecord,
    runtime::{Caller, Expect, Host, PluginError},
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

use crate::ask::may_ask_again;
use crate::record::{Asked, Cover, FollowRecord, ProblemReport, Record, RemovalRequest, Status, follow_key, key};
use crate::store::{load, load_collection, the_host};
use crate::tags::TagFollow;
use crate::{
    COLLECTION, FOLLOWS_COLLECTION, PROBLEMS_COLLECTION, REMOVALS_COLLECTION, TAG_CHECKS_COLLECTION,
    TAG_FOLLOWS_COLLECTION,
};

/// The longest text of an archive's kept, in characters: a title, a reason.
const TEXT_MAX: usize = 2000;
/// What names a user in what's kept: theirs is the caller's, and another's
/// isn't given.
const PEOPLE: [&str; 8] =
    ["owner", "owner_name", "requested_by", "decided_by", "reporter", "reporter_name", "requester", "requester_name"];

/// Its own collections that name users, all of them given.
pub(crate) fn names_users() -> Vec<NamesUsers> {
    [
        (COLLECTION, "What you asked for"),
        (PROBLEMS_COLLECTION, "Problems you reported"),
        (REMOVALS_COLLECTION, "What you asked to have removed"),
    ]
    .map(|(collection, label)| NamesUsers::given(collection).labelled(label))
    .to_vec()
}

/// What it keeps in each user's own store, as they call it.
pub(crate) fn user_collections() -> Vec<UserCollection> {
    [
        (FOLLOWS_COLLECTION, "Titles you follow"),
        (TAG_FOLLOWS_COLLECTION, "Tags you follow"),
        (TAG_CHECKS_COLLECTION, "When the tags you follow were looked at"),
    ]
    .map(|(collection, label)| UserCollection::new(collection).labelled(label))
    .to_vec()
}

/// All of the caller's.
pub(crate) async fn take() -> Result<UserData, PluginError> {
    let c = caller()?;
    let h = the_host()?;
    let mine = h.user_store();
    let mut docs = vec![];
    for d in mine.list_all::<FollowRecord>(FOLLOWS_COLLECTION, "", None).await? {
        let FollowRecord { plugin, media_type, item_id, title, .. } = d.value;
        let item = Some(UserItem { plugin, media_type, item_id });
        let collection = FOLLOWS_COLLECTION.to_owned();
        docs.push(UserDocOf { collection, key: d.key, title: Some(title), item, plain: None });
    }
    for d in mine.list_all::<TagFollow>(TAG_FOLLOWS_COLLECTION, "", None).await? {
        let (collection, title) = (TAG_FOLLOWS_COLLECTION.to_owned(), Some(d.value.value));
        docs.push(UserDocOf { collection, key: d.key, title, ..Default::default() });
    }
    let whose = format!("{}|", c.user);
    let mut records = vec![];
    for d in load(&h, &whose).await?.into_iter().filter(|d| d.value.owner == c.user) {
        let r = &d.value;
        let item = (&r.plugin, &r.media_type, &r.item_id);
        records.push(record(COLLECTION, d.key.strip_prefix(&whose).unwrap_or(&d.key), &r.title, item, r));
    }
    for d in theirs::<ProblemReport>(&h, PROBLEMS_COLLECTION, &c).await? {
        records.push(record(PROBLEMS_COLLECTION, &d.id, &d.title, (&d.plugin, &d.media_type, &d.item_id), &d));
    }
    for d in theirs::<RemovalRequest>(&h, REMOVALS_COLLECTION, &c).await? {
        records.push(record(REMOVALS_COLLECTION, &d.id, &d.title, (&d.plugin, &d.media_type, &d.item_id), &d));
    }
    Ok(UserData { docs, records })
}

fn caller() -> Result<Caller, PluginError> {
    palantarr_sdk::runtime::caller().ok_or_else(|| PluginError::Forbidden("sign in first".into()))
}

async fn theirs<T: Asked + DeserializeOwned>(h: &Host, collection: &str, c: &Caller) -> Result<Vec<T>, PluginError> {
    let all = load_collection::<T>(h, collection, "").await?;
    Ok(all.into_iter().map(|d| d.value).filter(|v| v.asker() == c.user).collect())
}

/// `kept` as it's given: without who anyone is.
fn record(
    collection: &str,
    key: &str,
    title: &str,
    (plugin, media_type, item_id): (&String, &String, &String),
    kept: &impl Serialize,
) -> UserRecord {
    let mut value = json!(kept);
    without_people(&mut value);
    let item = UserItem { plugin: plugin.clone(), media_type: media_type.clone(), item_id: item_id.clone() };
    UserRecord { collection: collection.into(), key: key.into(), title: Some(title.into()), item: Some(item), value }
}

fn without_people(value: &mut Value) {
    if let Some(fields) = value.as_object_mut() {
        PEOPLE.iter().chain(&["resolved_by"]).for_each(|f| drop(fields.remove(*f)));
    }
}

/// A document as it's kept here: a follow of the item by its id here, and
/// one of a tag with only what a follow of one says.
pub(crate) fn fit(doc: BringDoc) -> Result<BroughtDoc, PluginError> {
    palantarr_sdk::runtime::require("request")?;
    let not_one = |e: serde_json::Error| PluginError::BadRequest(format!("not one of {}: {e}", doc.collection));
    match doc.collection.as_str() {
        FOLLOWS_COLLECTION => {
            let mut f: FollowRecord = serde_json::from_value(doc.value.clone()).map_err(not_one)?;
            let to = doc.to.as_ref().ok_or_else(|| PluginError::BadRequest("a follow is of an item".into()))?;
            f.cover = f.cover.filter(|cover| cover.plugin.as_ref() == Some(&to.plugin));
            f.plugin.clone_from(&to.plugin);
            f.media_type.clone_from(&to.media_type);
            f.item_id.clone_from(&to.item_id);
            Ok(BroughtDoc { key: follow_key(&f.plugin, &f.item_id), value: json!(f) })
        }
        TAG_FOLLOWS_COLLECTION => {
            let f: TagFollow = serde_json::from_value(doc.value.clone()).map_err(not_one)?;
            Ok(BroughtDoc { key: doc.key, value: json!(f) })
        }
        _ => Ok(BroughtDoc { key: doc.key, value: doc.value }),
    }
}

/// Takes records back, each the caller's: one here already stands.
pub(crate) async fn bring(brought: BringRecords) -> Result<RecordsBrought, PluginError> {
    let c = caller()?;
    if !c.may("request") {
        let refused = |_| RecordBrought::Refused { why: "your group may not ask for anything here".into() };
        return Ok(RecordsBrought { records: brought.records.iter().map(refused).collect() });
    }
    let h = the_host()?;
    let mut records = vec![];
    for r in brought.records {
        records.push(match kept_as(&c, r) {
            Ok(kept) => take_back(&h, &c, kept).await?,
            Err(why) => RecordBrought::Refused { why },
        });
    }
    Ok(RecordsBrought { records })
}

/// Keeps `kept` as `c`'s, unless it's here; a request that waits, only one
/// they could ask for here.
async fn take_back(h: &Host, c: &Caller, kept: Kept) -> Result<RecordBrought, PluginError> {
    let Kept { collection, key, value, asks } = kept;
    if let Some(asks) = asks {
        if h.store().get::<Value>(collection, &key).await?.is_some() {
            return Ok(RecordBrought::There);
        }
        if let Err(e) = may_ask_again(h, c, &asks).await {
            return Ok(RecordBrought::Refused { why: e.to_string() });
        }
    }
    Ok(match h.store().put(collection, &key, &value, Expect::Absent).await? {
        Ok(_) => RecordBrought::Added,
        Err(_) => RecordBrought::There,
    })
}

/// Where and as what a record is kept, and the request it asks for again,
/// if it's one that waits.
struct Kept {
    collection: &'static str,
    key: String,
    value: Value,
    asks: Option<Record>,
}

impl Kept {
    fn settled(collection: &'static str, key: String, value: &impl Serialize) -> Self {
        Kept { collection, key, value: json!(value), asks: None }
    }
}

/// Where and as what `r` is kept, as `c`'s: or why it isn't.
fn kept_as(c: &Caller, r: UserRecord) -> Result<Kept, String> {
    let item = r.item.filter(|i| !i.plugin.is_empty() && !i.media_type.is_empty() && !i.item_id.is_empty());
    let item = item.ok_or("it doesn't say what title it's of")?;
    let mut value = r.value;
    without_people(&mut value);
    let fields = value.as_object_mut().ok_or("it isn't one")?;
    if fields.values().any(|v| v.as_str().is_some_and(|t| t.chars().count() > TEXT_MAX)) {
        return Err("it holds more text than one may".into());
    }
    // What the approver and the upstream there said, and whom it went to.
    for theirs in ["message", "progress", "forwarded_to", "resolution"] {
        if (r.collection.as_str(), theirs) != (PROBLEMS_COLLECTION, "message") {
            fields.remove(theirs);
        }
    }
    let name = Some(c.name.clone()).filter(|n| !n.is_empty());
    let whose = match r.collection.as_str() {
        COLLECTION => "owner",
        PROBLEMS_COLLECTION => "reporter",
        REMOVALS_COLLECTION => "requester",
        other => return Err(format!("it's of {other}, which nothing here is")),
    };
    let mut set = BTreeMap::from([
        (whose.to_owned(), json!(c.user)),
        ("plugin".into(), json!(item.plugin)),
        ("media_type".into(), json!(item.media_type)),
        ("item_id".into(), json!(item.item_id)),
    ]);
    set.extend(name.map(|n| (format!("{whose}_name"), json!(n))));
    fields.extend(set);
    match r.collection.as_str() {
        COLLECTION => {
            let mut rec: Record = parsed(value)?;
            let waits = rec.status.open() || rec.status == Status::Unknown;
            rec.cover = rec.cover.filter(|cover: &Cover| cover.plugin.as_ref() == Some(&rec.plugin));
            (rec.created_at, rec.updated_at) = by_now(rec.created_at, rec.updated_at);
            if waits {
                // Asked for now, as the quotas count it.
                rec.status = Status::Waiting;
                (rec.created_at, rec.updated_at) = (Utc::now(), Utc::now());
            }
            let kept = Kept::settled(COLLECTION, key(&c.user, &rec.plugin, &rec.item_ref()), &rec);
            Ok(Kept { asks: waits.then_some(rec), ..kept })
        }
        PROBLEMS_COLLECTION => {
            let mut rec: ProblemReport = parsed(value)?;
            (rec.created_at, rec.updated_at) = by_now(rec.created_at, rec.updated_at);
            Ok(Kept::settled(PROBLEMS_COLLECTION, own_id(&rec.id)?, &rec))
        }
        _ => {
            let mut rec: RemovalRequest = parsed(value)?;
            (rec.created_at, rec.updated_at) = by_now(rec.created_at, rec.updated_at);
            Ok(Kept::settled(REMOVALS_COLLECTION, own_id(&rec.id)?, &rec))
        }
    }
}

fn parsed<T: DeserializeOwned>(value: Value) -> Result<T, String> {
    serde_json::from_value(value).map_err(|e| format!("it isn't one: {e}"))
}

/// An id as this plugin makes them, for one said to be.
fn own_id(id: &str) -> Result<String, String> {
    let ok = !id.is_empty()
        && id.len() <= 64
        && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    ok.then(|| id.to_owned()).ok_or_else(|| "its id isn't one".into())
}

/// Two times, neither later than now.
fn by_now(a: DateTime<Utc>, b: DateTime<Utc>) -> (DateTime<Utc>, DateTime<Utc>) {
    let now = Utc::now();
    (a.min(now), b.min(now))
}
