//! A link to storage of a user's own as it's kept: what reaches it sealed
//! whole, for that user's link alone, and how its copies went.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, TimeDelta, Utc};
use palantarr_api::own_storage::{CopyFailure, CopyOptions, CopyWhen, LinkedStorage};
use palantarr_sdk::{SettingKind, StorageKind, StorageLink};
use palantarr_store::user_storage::UserStorage;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::secrets::Sealer;

/// What's sealed.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Link {
    #[serde(flatten)]
    pub to: StorageLink,
    /// The kind, as it's called.
    pub label: String,
    /// Which of its fields are secrets.
    pub secrets: BTreeSet<String>,
}

fn context(owner: &str, id: &str) -> String {
    format!("own-storage/{owner}/{id}")
}

impl Link {
    pub fn seal(&self, sealer: &Sealer, owner: &str, id: &str) -> String {
        sealer.seal(&context(owner, id), &serde_json::to_string(self).expect("a link is plain JSON"))
    }

    /// The link of `one`: why not, as its user is told.
    pub fn open(sealer: Option<&Sealer>, one: &UserStorage) -> Result<Link, String> {
        let text = sealer.and_then(|s| s.open(&context(&one.owner, &one.id), &one.link));
        text.and_then(|t| serde_json::from_str(&t).ok()).ok_or_else(|| {
            "this server's secret key is another now, so its sign-in can't be read: link it again".into()
        })
    }

    /// `values` as `kind` takes them. A secret left out is `was`'s, but
    /// only while the rest is as it was: one is never sent somewhere it
    /// wasn't given for.
    pub fn filled(kind: &StorageKind, values: &BTreeMap<String, Value>, was: Option<&Link>) -> Result<Link, String> {
        let mut to = StorageLink { kind: kind.id.clone(), values: BTreeMap::new() };
        let secrets: BTreeSet<String> =
            kind.fields.iter().filter(|f| f.kind == SettingKind::Secret).map(|f| f.id.clone()).collect();
        for f in &kind.fields {
            let given = values.get(&f.id).filter(|v| !v.is_null() && v.as_str().is_none_or(|s| !s.trim().is_empty()));
            let value = match given {
                Some(v) => Some(f.accept(v).ok_or_else(|| f.refusal(v).unwrap_or_default())?),
                None => f.default.clone(),
            };
            to.values.extend(value.map(|v| (f.id.clone(), v)));
        }
        let plain = |l: &StorageLink| -> Vec<(String, Value)> {
            l.values.iter().filter(|(id, _)| !secrets.contains(*id)).map(|(id, v)| (id.clone(), v.clone())).collect()
        };
        if let Some(was) = was
            && plain(&was.to) == plain(&to)
        {
            for id in &secrets {
                if let (None, Some(kept)) = (to.values.get(id), was.to.values.get(id)) {
                    to.values.insert(id.clone(), kept.clone());
                }
            }
        }
        let missing = kind.fields.iter().find(|f| f.required && !to.values.contains_key(&f.id));
        match missing {
            Some(f) if was.is_some() && secrets.contains(&f.id) => {
                Err(format!("enter {} again: it's asked for whenever where it goes changes", f.label))
            }
            Some(f) => Err(format!("{} is needed", f.label)),
            None => Ok(Link { to, label: kind.label.clone(), secrets }),
        }
    }

    /// With the fields the storage renewed.
    pub fn renewed(&self, changed: BTreeMap<String, String>) -> Option<Link> {
        let mut link = self.clone();
        link.to.values.extend(changed.into_iter().map(|(id, v)| (id, Value::String(v))));
        (link != *self).then_some(link)
    }
}

/// How the copies to one went.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub copied_at: Option<DateTime<Utc>>,
    pub checked_at: Option<DateTime<Utc>>,
    /// The last one's name, what's in it, and what came to be in it.
    pub copy: Option<String>,
    pub fingerprint: String,
    /// What had changed when it was looked at last (`Store::changed_mark`).
    pub mark: String,
    pub files: u64,
    pub bytes: u64,
    pub failed: Option<Failed>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failed {
    pub error: String,
    pub refused: bool,
    pub since: DateTime<Utc>,
    pub at: DateTime<Utc>,
    pub times: u32,
    /// The user was told.
    #[serde(default)]
    pub told: bool,
}

/// How long after a failure it's tried again, doubling to the most.
const AGAIN: TimeDelta = TimeDelta::minutes(15);
const AGAIN_MAX: TimeDelta = TimeDelta::hours(6);
/// How long none may be made before its user is told.
pub const TOLD_AFTER: TimeDelta = TimeDelta::hours(24);

impl Failed {
    pub fn next(&self) -> DateTime<Utc> {
        let doubled = AGAIN * 2_i32.pow(self.times.saturating_sub(1).min(8));
        self.at + doubled.min(AGAIN_MAX)
    }

    pub fn long(&self, now: DateTime<Utc>) -> bool {
        now - self.since >= TOLD_AFTER
    }
}

impl State {
    pub fn failing(&mut self, error: String, refused: bool, now: DateTime<Utc>) {
        let before = self.failed.take();
        let since = before.as_ref().map_or(now, |f| f.since);
        let times = before.as_ref().map_or(0, |f| f.times) + 1;
        let told = before.is_some_and(|f| f.told);
        self.failed = Some(Failed { error, refused, since, at: now, times, told });
    }
}

/// Text the server wrote itself: another version's, or none, is the default.
pub fn kept<T: serde::de::DeserializeOwned + Default>(text: &str) -> T {
    serde_json::from_str(text).unwrap_or_else(|error| {
        tracing::warn!(%error, "own storage: what's kept of it can't be read");
        T::default()
    })
}

pub fn text(value: &impl Serialize) -> String {
    serde_json::to_string(value).expect("what's kept of a link is plain JSON")
}

/// `one` as its user is told of it.
pub fn shown(one: &UserStorage, link: Result<&Link, &String>, now: DateTime<Utc>) -> LinkedStorage {
    let (state, options) = (kept::<State>(&one.state), kept::<CopyOptions>(&one.options));
    let again = options.when != CopyWhen::Asked;
    let mut said = LinkedStorage {
        id: one.id.clone(),
        plugin: one.plugin.clone(),
        options,
        copied_at: state.copied_at,
        checked_at: state.checked_at,
        files: state.files,
        bytes: state.bytes,
        ..Default::default()
    };
    said.failure = state.failed.map(|f| CopyFailure {
        next: again.then(|| f.next()),
        error: f.error,
        refused: f.refused,
        since: f.since,
        at: f.at,
    });
    match link {
        Ok(link) => {
            (said.kind, said.label) = (link.to.kind.clone(), link.label.clone());
            let (secret, plain) = link.to.values.clone().into_iter().partition(|(id, _)| link.secrets.contains(id));
            said.values = plain;
            said.secrets = BTreeMap::into_keys(secret).collect();
        }
        Err(why) => {
            said.label.clone_from(&one.plugin);
            said.failure = Some(CopyFailure { error: why.clone(), refused: true, since: now, at: now, next: None });
        }
    }
    said
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::Setting;
    use serde_json::json;

    use super::*;

    fn kind() -> StorageKind {
        let fields = vec![
            Setting::new("host", "Address", SettingKind::Text).required(),
            Setting::new("port", "Port", SettingKind::Number).default_value(22),
            Setting::new("key", "Password", SettingKind::Secret).required(),
        ];
        StorageKind { id: "shelf".into(), label: "A shelf".into(), description: None, fields }
    }

    fn values(all: &[(&str, Value)]) -> BTreeMap<String, Value> {
        all.iter().map(|(id, v)| ((*id).to_owned(), v.clone())).collect()
    }

    #[test]
    fn a_secret_left_out_stays_only_while_it_goes_where_it_went() {
        let full = values(&[("host", json!("a")), ("key", json!("s3cret")), ("else", json!("x"))]);
        let was = Link::filled(&kind(), &full, None).unwrap();
        assert_eq!(was.to.values, values(&[("host", json!("a")), ("port", json!(22)), ("key", json!("s3cret"))]));
        let same = Link::filled(&kind(), &values(&[("host", json!("a")), ("port", json!("22"))]), Some(&was));
        assert!(same.is_ok_and(|l| l == was));
        let moved = Link::filled(&kind(), &values(&[("host", json!("evil"))]), Some(&was));
        assert_eq!(moved.err().unwrap(), "enter Password again: it's asked for whenever where it goes changes");
        assert_eq!(Link::filled(&kind(), &values(&[]), None).err().unwrap(), "Address is needed");
        let odd = values(&[("host", json!("a")), ("port", json!("soon"))]);
        assert_eq!(Link::filled(&kind(), &odd, None).err().unwrap(), "Port must be a number");
    }

    #[test]
    fn a_link_opens_for_its_user_alone_and_is_shown_without_its_secrets() {
        let sealer = Sealer::from_key(&"k".repeat(32)).unwrap();
        let link = Link::filled(&kind(), &values(&[("host", json!("a")), ("key", json!("s3cret"))]), None).unwrap();
        let text = |t: &str| t.to_owned();
        let one = UserStorage {
            owner: text("ada"),
            id: text("1"),
            plugin: text("p"),
            link: link.seal(&sealer, "ada", "1"),
            options: text("{}"),
            state: text("{}"),
        };
        assert!(Link::open(Some(&sealer), &one).is_ok_and(|l| l == link));
        assert!(Link::open(Some(&sealer), &UserStorage { owner: text("bo"), ..one.clone() }).is_err());
        assert!(Link::open(None, &one).err().unwrap().contains("link it again"));
        let said = shown(&one, Ok(&link), Utc::now());
        assert!(!serde_json::to_string(&said).unwrap().contains("s3cret"));
        assert_eq!((said.values["host"].clone(), said.secrets), (json!("a"), ["key".to_owned()].into()));

        let renewed = link.renewed([("key".to_owned(), "n3w".to_owned())].into()).unwrap();
        assert_eq!(renewed.to.text("key"), Some("n3w"));
        assert!(renewed.renewed([("key".to_owned(), "n3w".to_owned())].into()).is_none());
    }

    #[test]
    fn a_failure_is_tried_again_later_each_time_and_long_after_a_day() {
        let start: DateTime<Utc> = "2027-03-04T00:00:00Z".parse().unwrap();
        let mut state = State::default();
        let mut waits = vec![];
        for _ in 0..7 {
            state.failing("no".into(), false, start);
            waits.push((state.failed.as_ref().unwrap().next() - start).num_minutes());
        }
        assert_eq!(waits, [15, 30, 60, 120, 240, 360, 360]);
        let mut failed = state.failed.unwrap();
        assert!(!failed.long(start + TimeDelta::hours(23)) && failed.long(start + TimeDelta::hours(24)));
        failed.told = true;
        let mut state = State { failed: Some(failed), ..Default::default() };
        state.failing("still".into(), true, start + TimeDelta::hours(30));
        let failed = state.failed.unwrap();
        assert!(failed.told && failed.refused && failed.since == start, "told once, and since the first");
    }
}
