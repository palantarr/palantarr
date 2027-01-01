//! What a user takes away with them, and brings back: the archive of all
//! that's theirs holds every per-user document of every plugin as it's
//! stored, whether or not the plugin knows of it. One that says
//! [`Manifest::user_data`] adds what only it knows:
//!
//! - `POST /v1/user-data/take` ([`UserData`]): for the caller, the records
//!   it holds of them in its own store, what item each of their documents
//!   is of, and which bytes are a file another program reads, by what name;
//! - `POST /v1/user-data/bring-doc` ([`BringDoc`]): a document of theirs from
//!   an archive, as it's to be kept here: its item may have another id, and
//!   what it says of the user is the caller's;
//! - `POST /v1/user-data/bring` ([`BringRecords`]): the records again, from
//!   an archive: anyone may have written it, so each is taken as the
//!   caller's alone, and grants nothing.
//!
//! A plugin whose own store names users says so in
//! [`Manifest::names_users`]: given to them, or why it isn't theirs.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    Manifest,
    store_query::{COLLECTION_RULE, collection_ok},
};

/// A collection of the plugin's own that names users.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct NamesUsers {
    pub collection: String,
    /// What's given of it, as its user calls it (`What you asked for`): they
    /// may leave it out. Unsaid, its name in words.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    /// Why what it says of a user isn't given to them (an admin's rule for
    /// them, say), as they're told; absent: `take` gives it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_theirs: Option<String>,
}

impl NamesUsers {
    /// Given to each user, by `POST /v1/user-data/take`.
    pub fn given(collection: impl Into<String>) -> Self {
        NamesUsers { collection: collection.into(), ..Default::default() }
    }

    /// Not the user's, and `why`.
    pub fn not_theirs(collection: impl Into<String>, why: impl Into<String>) -> Self {
        NamesUsers { collection: collection.into(), not_theirs: Some(why.into()), ..Default::default() }
    }

    /// Called `label` to the user it's given to.
    pub fn labelled(self, label: impl Into<String>) -> Self {
        NamesUsers { label: label.into(), ..self }
    }
}

/// An item something of a user's is of: the plugin that has it, and its
/// media type (empty: not kept with it) and id there.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct UserItem {
    pub plugin: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub media_type: String,
    pub item_id: String,
}

/// Bytes a document keeps that are a file by themselves.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PlainFile {
    /// What it's called, for the program that reads it.
    pub name: String,
    /// The document's top-level field holding it in base64; absent: it's
    /// the file the document names (its `file`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
}

/// What a per-user document is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct UserDocOf {
    pub collection: String,
    pub key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<UserItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plain: Option<PlainFile>,
}

/// Something the plugin's own store holds of a user.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct UserRecord {
    /// The collection of its own it's in.
    pub collection: String,
    /// What tells it from the user's others there: no user's id in it.
    pub key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The item it's of; brought back, as it's named there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<UserItem>,
    /// What's kept, without another user's name or id.
    pub value: Value,
}

/// The answer to `POST /v1/user-data/take`: nothing, there's nothing of
/// theirs but the documents as they are.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct UserData {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub docs: Vec<UserDocOf>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub records: Vec<UserRecord>,
}

/// `POST /v1/user-data/bring-doc`: a document an archive holds, for the
/// caller; `from` the item it was of there, and `to` that item here (none:
/// it's of no item). Answered with [`BroughtDoc`]; the server writes it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct BringDoc {
    pub collection: String,
    pub key: String,
    pub value: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<UserItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<UserItem>,
}

/// The document as it's kept for its item here.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct BroughtDoc {
    pub key: String,
    pub value: Value,
}

impl BringDoc {
    /// The items it goes from and to, if its item has another id here.
    pub fn moved(&self) -> Option<(&UserItem, &UserItem)> {
        let (from, to) = (self.from.as_ref()?, self.to.as_ref()?);
        ((&from.plugin, &from.item_id) != (&to.plugin, &to.item_id)).then_some((from, to))
    }

    /// The document as it's kept here: its key says its item, in as many
    /// bytes at its start as `says_item` tells, by its plugin's id and its
    /// own there (`plugin:id`), which become those here. `None`: its key is
    /// of no item, and it has another id here.
    pub fn rekeyed(self, says_item: impl FnOnce(&Self) -> Option<usize>) -> Option<BroughtDoc> {
        let key = match self.moved() {
            None => self.key,
            Some((_, to)) => format!("{}:{}{}", to.plugin, to.item_id, self.key.get(says_item(&self)?..)?),
        };
        Some(BroughtDoc { key, value: self.value })
    }
}

/// `POST /v1/user-data/bring`: records an archive holds, for the caller.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct BringRecords {
    pub records: Vec<UserRecord>,
}

/// What became of one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum RecordBrought {
    /// It's kept.
    Added,
    /// There's one here already, which stands.
    There,
    /// It isn't taken, and why.
    Refused { why: String },
}

/// The answer to `bring`: an outcome a record, in their order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RecordsBrought {
    #[serde(default)]
    pub records: Vec<RecordBrought>,
}

impl Manifest {
    /// What's wrong with what it says of its own collections naming users.
    pub(crate) fn names_users_problems(&self, p: &mut Vec<String>) {
        let mut seen = std::collections::HashSet::new();
        for c in &self.names_users {
            let named = &c.collection;
            if !collection_ok(named) {
                p.push(format!("names_users {named:?}: {COLLECTION_RULE}"));
            }
            if !seen.insert(named) {
                p.push(format!("names_users {named:?} is declared twice"));
            }
            match &c.not_theirs {
                Some(why) if why.trim().is_empty() => {
                    p.push(format!("names_users {named:?}: say why it isn't the user's"));
                }
                None if !self.user_data => {
                    p.push(format!("names_users {named:?} is given, and user_data isn't set: nothing gives it"));
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_collection_naming_users_is_given_or_says_why_not() {
        let with = |user_data, names_users| Manifest { user_data, names_users, ..Manifest::new("p", "P", "1") };
        let said = |m: Manifest| m.problems().join("; ");
        assert_eq!(
            said(with(true, vec![NamesUsers::given("asked"), NamesUsers::not_theirs("rules", "an admin's")])),
            ""
        );
        assert!(said(with(false, vec![NamesUsers::given("asked")])).contains("nothing gives it"));
        assert!(said(with(true, vec![NamesUsers::not_theirs("rules", " ")])).contains("say why"));
        assert!(said(with(true, vec![NamesUsers::given("Asked")])).contains("collection:"));
        assert!(said(with(true, vec![NamesUsers::given("a"), NamesUsers::given("a")])).contains("twice"));
    }

    #[test]
    fn an_older_manifest_says_neither_and_none_is_written() {
        let v = serde_json::to_value(Manifest::new("p", "P", "1")).unwrap();
        assert!(v.get("user_data").is_none() && v.get("names_users").is_none());
        assert!(!serde_json::from_value::<Manifest>(v).unwrap().user_data);
        assert_eq!(serde_json::from_value::<UserData>(json!({})).unwrap(), UserData::default());
    }

    #[test]
    fn an_outcome_says_why_only_when_refused() {
        let all = [RecordBrought::Added, RecordBrought::There, RecordBrought::Refused { why: "no".into() }];
        let wire = json!([{ "outcome": "added" }, { "outcome": "there" }, { "outcome": "refused", "why": "no" }]);
        assert_eq!(serde_json::to_value(&all).unwrap(), wire);
    }
}
