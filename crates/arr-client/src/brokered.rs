//! The brokered capabilities every *arr answers alike: its queue and
//! history, removing a title and searching again for one with a problem.
//! What differs between them is a [`Library`]'s fields, and the lookups and
//! commands a plugin passes in.

use std::collections::BTreeMap;

use async_trait::async_trait;
use palantarr_sdk::{
    AboutTitle, CheckOutcome, DownloadQueue, HistoryEntry, HistoryPage, HistoryRequest, Manifest, MediaRemoveRequest,
    MediaType, OfferedCapability, PluginCheck, ProblemHandled, ProblemReportRequest, QueueRequest, announce,
    integration::{Artwork, Datasets, Integration, Requests, Views},
    runtime::{self, PluginError},
    service,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::{
    ArrClient,
    queue::{HistoryRecord, QueueRecord},
    variant::Variant,
};

/// An *arr's integration: its parts, its client and what it holds, the
/// title a removal or a problem names, the search a problem asks for, and
/// its catalogue's export if it has one.
#[async_trait]
pub trait Arr: Integration + Views + Requests + Datasets + Artwork {
    /// Its client, for the settings `c`.
    fn client<'a>(&'a self, c: &'a Self::Config) -> ArrClient<'a>;

    /// What it holds, as its brokered capabilities tell it.
    fn holds(c: &Self::Config) -> Library<'_>;

    /// Its variant, if it has them: its images are then its media covers
    /// ([`ArrClient::media_cover`]), another variant's refused.
    fn variant(_c: &Self::Config) -> Option<&Variant> {
        None
    }

    /// The title of `media_type` that `item_id` or `external_ids` name, in
    /// its library.
    async fn held(
        &self,
        c: &Self::Config,
        media_type: &str,
        item_id: &str,
        external_ids: &BTreeMap<String, String>,
    ) -> Result<Option<Held>, PluginError>;

    /// The command searching again for `held` (the `part` of it a problem
    /// names, if any), and what it's called.
    fn search_again(held: &Held, part: Option<&str>) -> (Value, String);

    /// `catalogue.export`: what it holds, as another manager takes it on.
    async fn export(&self, _c: &Self::Config, _payload: Value) -> Result<Value, PluginError> {
        Err(PluginError::Unsupported)
    }
}

/// The checks an *arr has besides `upstream`: `health`, what it says of
/// its own.
pub const CHECKS: &[&str] = &["health"];

/// An *arr's manifest: `name` at `version`, managing `media_types`, the
/// views and requests of a manager ([`service::TITLES`]) and what `library`
/// answers brokered, with its checks. The rest is the plugin's.
pub fn manifest(name: &str, version: &str, media_types: Vec<MediaType>, library: &Library) -> Manifest {
    Manifest {
        upstream: Some(palantarr_sdk::Upstream::Local),
        uses: vec![palantarr_sdk::uses::Use::Manager],
        media_types,
        offers: OfferedCapability::everyones_library(
            OfferedCapability::each(&service::TITLES).into_iter().chain(library.offers()),
        ),
        checks: vec![
            PluginCheck { id: "upstream".into(), label: format!("{name} reachable") },
            PluginCheck { id: CHECKS[0].into(), label: format!("{name} system health") },
        ],
        ..Manifest::new(library.plugin, name, version)
    }
}

/// An *arr's check `id`: `health`, else `upstream`, whether it answers.
pub async fn checked<A: Arr>(arr: &A, c: &A::Config, id: &str) -> CheckOutcome {
    match id {
        "health" => arr.client(c).check_health().await,
        _ => arr.client(c).check_system_status().await,
    }
}

/// What an *arr answers to the brokered `capability` every *arr answers
/// alike, with `payload`: its queue and history, a removal, a problem and
/// its catalogue's export.
pub async fn answer<A: Arr>(arr: &A, c: &A::Config, capability: &str, payload: Value) -> Result<Value, PluginError> {
    let (library, client) = (A::holds(c), arr.client(c));
    let find = async |t: &str, id: &str, ids: &BTreeMap<String, String>| arr.held(c, t, id, ids).await;
    match capability {
        service::QUEUE => library.queue(&client, payload).await,
        service::HISTORY => library.history(&client, payload).await,
        service::MEDIA_REMOVE => library.remove(&client, payload, find).await,
        service::PROBLEM_REPORT => library.problem(&client, payload, find, A::search_again).await,
        service::CATALOGUE_EXPORT => arr.export(c, payload).await,
        _ => Err(PluginError::Unsupported),
    }
}

/// What an *arr instance holds, as its brokered capabilities tell it.
#[derive(Clone, Copy, Debug)]
pub struct Library<'a> {
    /// The plugin's declared id: a call for another instance isn't its.
    pub plugin: &'a str,
    /// The media types it holds; a record that names none of them is the
    /// first's.
    pub media_types: &'a [&'a str],
    /// Its titles' API path (`movie`, `series`), and what one is called
    /// when it isn't found.
    pub path: &'a str,
    /// The `include…` flags that have a queue or history record say what
    /// it's of (`includeMovie`).
    pub include: &'a [&'a str],
    /// Where a record says what it's of, in order: an object and its title
    /// field (`("movie", "title")`).
    pub of: &'a [(&'a str, &'a str)],
    /// A record's own media type, where the *arr says it (by default none:
    /// the first held).
    pub media_type_of: fn(&Map<String, Value>) -> Option<&'static str>,
    /// The flag that would keep a removed title off its import lists, as
    /// this *arr names it.
    pub exclusion: &'a str,
}

/// A title in an *arr's library: its id there and its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
    pub id: i64,
    pub title: String,
}

/// A queue or history record, and the rest of what it says.
#[derive(Deserialize)]
struct Of<R> {
    #[serde(flatten)]
    entry: R,
    #[serde(flatten)]
    rest: Map<String, Value>,
}

impl Library<'_> {
    /// The brokered capabilities, offered for the media types it holds.
    pub fn offers(&self) -> Vec<OfferedCapability> {
        OfferedCapability::each_for(
            &[service::QUEUE, service::HISTORY, service::MEDIA_REMOVE, service::PROBLEM_REPORT],
            self.media_types,
        )
    }

    /// No media type of its own: the first held.
    pub fn none(_: &Map<String, Value>) -> Option<&'static str> {
        None
    }

    /// The held media types a call asks for: all of them when it names none.
    pub fn wanted(&self, asked: Option<&str>) -> Vec<&str> {
        match asked.map(str::trim).filter(|t| !t.is_empty()) {
            None => self.media_types.to_vec(),
            Some(t) => self.media_types.iter().copied().filter(|m| *m == t).collect(),
        }
    }

    /// A record's media type: its own if held, else the first held.
    fn media_type<'m>(&'m self, rec: &Map<String, Value>) -> &'m str {
        (self.media_type_of)(rec)
            .and_then(|t| self.media_types.iter().copied().find(|m| *m == t))
            .unwrap_or(self.media_types[0])
    }

    /// What a record is of, by each of [`Self::of`]'s titles.
    fn titles<'r>(&self, rec: &'r Map<String, Value>) -> Vec<Option<&'r str>> {
        self.of.iter().map(|(obj, field)| rec.get(*obj).and_then(|o| o.get(*field)).and_then(Value::as_str)).collect()
    }

    fn include(&self) -> Vec<(&str, String)> {
        self.include.iter().map(|f| (*f, "true".to_owned())).collect()
    }

    /// A record `map` tells, if it's of a `wanted` media type.
    fn kept<R, U>(
        &self,
        r: &Of<R>,
        wanted: &[&str],
        map: impl Fn(&R, &str, &[Option<&str>]) -> Option<U>,
    ) -> Option<U> {
        let media_type = self.media_type(&r.rest);
        wanted.contains(&media_type).then(|| map(&r.entry, media_type, &self.titles(&r.rest)))?
    }

    /// `queue`: its downloads, of the media types asked for.
    pub async fn queue(&self, client: &ArrClient<'_>, payload: Value) -> Result<Value, PluginError> {
        let asked = QueueRequest::from_payload(payload)
            .map_err(|e| PluginError::BadRequest(format!("bad queue payload: {e}")))?;
        let wanted = self.wanted(asked.media_type.as_deref());
        if wanted.is_empty() {
            return Ok(json!({ "items": [] }));
        }
        let records: Vec<Of<QueueRecord>> = client.get_all_records("queue", &self.include()).await?;
        let download = |r: &QueueRecord, t: &str, of: &[Option<&str>]| Some(r.download(t, of));
        let items: Vec<_> = records.into_iter().filter_map(|r| self.kept(&r, &wanted, download)).collect();
        serde_json::to_value(DownloadQueue { items }).map_err(|e| PluginError::Upstream(e.to_string()))
    }

    /// `history`: its events, newest first, of the media types and kinds
    /// asked for, a page of them.
    pub async fn history(&self, client: &ArrClient<'_>, payload: Value) -> Result<Value, PluginError> {
        let asked = HistoryRequest::from_payload(payload).map_err(PluginError::BadRequest)?;
        let wanted = self.wanted(asked.media_type.as_deref());
        if wanted.is_empty() {
            return Ok(json!({ "items": [] }));
        }
        let (offset, limit) = asked.page();
        let mut query = vec![("sortKey", "date".to_owned()), ("sortDirection", "descending".to_owned())];
        query.extend(self.include());
        let map = |r: &HistoryRecord, t: &str, of: &[Option<&str>]| r.entry(t, of).filter(|i| asked.wants(i));
        let keep = |r: Of<HistoryRecord>| self.kept(&r, &wanted, map);
        let mut items = client.get_matching_records("history", &query, offset.saturating_add(limit), keep).await?;
        items.sort_by_key(|e| std::cmp::Reverse(e.at));
        let items: Vec<HistoryEntry> = items.into_iter().skip(offset).take(limit).collect();
        Ok(json!(HistoryPage { items }))
    }

    /// `media.remove`: the title `find` finds (by the media type, item id
    /// and external ids asked), deleted from the *arr.
    pub async fn remove(
        &self,
        client: &ArrClient<'_>,
        payload: Value,
        find: impl AsyncFnOnce(&str, &str, &BTreeMap<String, String>) -> Result<Option<Held>, PluginError>,
    ) -> Result<Value, PluginError> {
        let req = MediaRemoveRequest::for_me(payload, self.plugin, self.media_types)?;
        let (media_type, item_id) = (req.media_type.as_str(), req.item_id.as_str());
        let name = client.service();
        let Some(held) = find(media_type, item_id, &req.external_ids).await? else {
            return Err(PluginError::BadRequest(format!("{} {item_id} not found in {name}", self.path)));
        };
        client
            .delete(
                &format!("{}/{}", self.path, held.id),
                &[("deleteFiles", req.delete_files.to_string()), (self.exclusion, "false".into())],
            )
            .await?;
        Ok(json!(announce::removed(&req, media_type, item_id, &held.title, name).await))
    }

    /// `problem.report`: the title `find` finds (by the media type and item
    /// id asked) searched for again, by the command `search` gives for it
    /// and the part asked, with what it triggers (`re-search`).
    pub async fn problem(
        &self,
        client: &ArrClient<'_>,
        payload: Value,
        find: impl AsyncFnOnce(&str, &str, &BTreeMap<String, String>) -> Result<Option<Held>, PluginError>,
        search: impl FnOnce(&Held, Option<&str>) -> (Value, String),
    ) -> Result<Value, PluginError> {
        let req = ProblemReportRequest::from_payload(payload).map_err(PluginError::BadRequest)?;
        if !req.is_for(&runtime::instance_id(self.plugin)) {
            return Ok(json!(ProblemHandled::not("addressed to another plugin")));
        }
        let Some(media_type) = self.media_types.iter().copied().find(|m| *m == req.media_type) else {
            return Ok(json!(ProblemHandled::not("unsupported media type")));
        };
        let Some(held) = find(media_type, &req.item_id, &BTreeMap::new()).await? else {
            return Ok(json!(ProblemHandled::not("Item not in library")));
        };
        let (command, what) = search(&held, req.part.as_deref());
        client.post_empty("command", &command).await?;
        Ok(json!(ProblemHandled {
            handled: true,
            action: Some("search_triggered".into()),
            message: format!("Triggered {} {what} for {}", client.service(), held.title),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOTH: Library = Library {
        plugin: "an-arr",
        media_types: &["book", "audiobook"],
        path: "book",
        include: &["includeBook"],
        of: &[("book", "title"), ("author", "authorName")],
        media_type_of: |rec| match rec.get("book")?.get("mediaType")?.as_str()? {
            "audio" => Some("audiobook"),
            _ => None,
        },
        exclusion: "addImportListExclusion",
    };

    #[test]
    fn each_brokered_capability_is_offered_for_what_it_holds() {
        let offers = BOTH.offers();
        let names: Vec<_> = offers.iter().map(|o| o.capability.as_str()).collect();
        assert_eq!(names, ["queue", "history", "media.remove", "problem.report"]);
        assert!(offers.iter().all(|o| o.media_types == ["book", "audiobook"]));
    }

    #[test]
    fn a_record_is_of_its_own_media_type_if_held_and_titled_by_what_its_of() {
        let rec = |v: Value| v.as_object().cloned().unwrap_or_default();
        let audio = rec(json!({ "book": { "title": "Earthsea", "mediaType": "audio" } }));
        assert_eq!(BOTH.media_type(&audio), "audiobook");
        assert_eq!(BOTH.media_type(&rec(json!({ "book": { "mediaType": "vinyl" } }))), "book");
        assert_eq!(BOTH.titles(&audio), [Some("Earthsea"), None]);
        assert_eq!(BOTH.wanted(None), ["book", "audiobook"]);
        assert_eq!(BOTH.wanted(Some(" audiobook ")), ["audiobook"]);
        assert!(BOTH.wanted(Some("movie")).is_empty());
    }
}
