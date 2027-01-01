//! The brokered capabilities: a Readarr's queue and history, removing a
//! book and reporting a problem with one.

use std::collections::BTreeMap;

use async_trait::async_trait;
use palantarr_arr_client::{
    ArrClient,
    brokered::{Arr, Held, Library},
};
use palantarr_sdk::runtime::PluginError;
use serde_json::{Map, Value, json};

use crate::{Config, PLUGIN_ID, Readarr, format::Format};

impl Readarr {
    /// Its books in the formats `media_types` (the instance's) names, as its
    /// brokered capabilities tell them.
    pub(crate) fn brokered<'a>(media_types: &'a [&'a str]) -> Library<'a> {
        Library {
            plugin: PLUGIN_ID,
            media_types,
            path: "book",
            include: &["includeBook", "includeAuthor"],
            of: &[("book", "title")],
            media_type_of: book_media_type,
            exclusion: "addImportListExclusion",
        }
    }

    /// The library's book of `media_type` that `item_id` names.
    async fn find_book(&self, c: &Config, media_type: &str, item_id: &str) -> Result<Option<Held>, PluginError> {
        let Some(format) = Format::from_media_type(media_type) else {
            return Ok(None);
        };
        Ok(self.library_book(c, format, item_id).await?.map(|(b, _)| Held { id: b.id, title: b.title }))
    }
}

#[async_trait]
impl Arr for Readarr {
    fn client<'a>(&'a self, c: &'a Config) -> ArrClient<'a> {
        ArrClient::v1(&self.http, &c.up.url, &c.up.key, c.flavour.name())
    }

    fn holds(c: &Config) -> Library<'_> {
        Self::brokered(&c.media_types)
    }

    async fn held(
        &self,
        c: &Config,
        media_type: &str,
        item_id: &str,
        _external_ids: &BTreeMap<String, String>,
    ) -> Result<Option<Held>, PluginError> {
        self.find_book(c, media_type, item_id).await
    }

    fn search_again(held: &Held, _part: Option<&str>) -> (Value, String) {
        (json!({ "name": "BookSearch", "bookIds": [held.id] }), "re-search".into())
    }
}

/// A queue or history record's format, as its book names it.
fn book_media_type(rec: &Map<String, Value>) -> Option<&'static str> {
    Format::from_upstream(rec.get("book")?.get("mediaType")?.as_str()).map(Format::media_type)
}
