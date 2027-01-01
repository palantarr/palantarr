//! palantarr-plugin-readarr-integration: offers a Readarr's books as `book`
//! (ebooks) and `audiobook`: its calendar (releases), its library, search
//! through its lookup, and requests that add a book and search for it. It
//! speaks Readarr's `/api/v1`, which its forks share.
//!
//! Its `flavour` says which it talks to:
//!
//! - `readarr`: one format an instance, its `mediaType` setting, so an ebook
//!   and an audiobook Readarr are two instances of this plugin
//!   (`PALANTARR_PLUGIN_ID`). Its library rows name only their author's
//!   Readarr id, so the authors are read alongside, and an add looks the
//!   work up and posts it.
//! - `chaptarr`: both formats in one instance, a row per format, which the
//!   row names. Its rows include their author, its profiles and folders are
//!   per format, and an add is an import of the book in the asked-for
//!   format.
//!
//! A book's item id is `<foreignBookId>|<foreignAuthorId>`: the work's id
//! (provider-prefixed on Chaptarr: `hc:`, `gr:`, `ol:`, ...) and its
//! author's, which an add needs.

mod brokered;
mod dataset;
mod format;
mod request;
mod upstream;
mod views;

use palantarr_sdk::integration::{Configured, Integration};
use palantarr_titles::media_type::{AUDIOBOOK, BOOK};
use std::sync::Arc;

use async_trait::async_trait;
use palantarr_sdk::{
    CheckOutcome, Doc, Field, Manifest, MediaType, PluginReport, Resolved, Setting, SettingKind, http,
    runtime::{self, PluginError, Upstream},
};
use serde_json::{Value, json};

use crate::{
    dataset::books_dataset,
    format::{CHAPTARR, Flavour, Format, READARR, instance},
    views::fields,
};

const PLUGIN_ID: &str = "readarr-integration";

/// A book, and headphones, as `data:` URLs, in a grey that reads on light
/// and dark.
const AUDIOBOOK_ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpath d='M3 14v-2a9 9 0 0 1 18 0v2'/%3E%3Crect x='2' y='14' width='5' height='7' rx='1.5'/%3E%3Crect x='17' y='14' width='5' height='7' rx='1.5'/%3E%3C/svg%3E";

#[derive(Default)]
pub struct Readarr {
    http: http::Client,
}

impl Configured for Readarr {
    type Config = Config;

    fn config() -> Result<Config, PluginError> {
        Config::now()
    }
}

#[async_trait]
impl Integration for Readarr {
    fn manifest(&self) -> Manifest {
        // What it serves follows its settings; the manifest is sent again on
        // each heartbeat, so a change shows within one.
        let (flavour, held) = instance(&runtime::settings()).unwrap_or((Flavour::Readarr, &[Format::Ebook]));
        manifest_for(flavour, held)
    }

    palantarr_sdk::guides!();

    async fn check_upstream(&self, c: &Self::Config) -> CheckOutcome {
        palantarr_arr_client::brokered::checked(self, c, "upstream").await
    }
}

palantarr_sdk::lacks!(Readarr: Artwork);

/// The settings, as one call uses them.
pub struct Config {
    up: Upstream,
    flavour: Flavour,
    held: &'static [Format],
    /// The media types of the formats it holds.
    media_types: Vec<&'static str>,
    settings: Arc<Resolved>,
}

impl Config {
    /// From the plugin's settings now. The server doesn't call a plugin
    /// that's missing a required one, but a call can race a change.
    fn now() -> Result<Config, PluginError> {
        let s = runtime::settings();
        Config::new(s.upstream("apiKey")?, s)
    }

    fn new(up: Upstream, settings: Arc<Resolved>) -> Result<Config, PluginError> {
        let (flavour, held) = instance(&settings)?;
        let media_types = held.iter().map(|f| f.media_type()).collect();
        Ok(Config { up, flavour, held, media_types, settings })
    }

    fn get(&self, id: &str) -> Option<&str> {
        self.settings.str(id)
    }

    /// Chaptarr's calendar picks books by their work's first release (which
    /// its API doesn't show) but answers with the edition's date: by
    /// default, the library has the dates the books are shown with.
    fn calendar_from_library(&self) -> bool {
        self.flavour == Flavour::Chaptarr && self.settings.bool("calendarFromLibrary").unwrap_or(true)
    }
}

/// What the plugin needs set.
fn settings() -> Vec<Setting> {
    let per_format = |id: &str, label: &str, what: &str, format: &str| {
        Setting::new(id, label, SettingKind::Text)
            .describe(format!("For requested {format}, {what}; the first for {format} if unset"))
    };
    vec![
        Setting::new("url", "URL", SettingKind::Url)
            .example("http://readarr:8787")
            .required()
            .describe("Readarr as the plugin reaches it, e.g. http://readarr:8787"),
        Setting::new("apiKey", "API key", SettingKind::Secret)
            .required()
            .describe("Readarr: Settings, General, API Key"),
        Setting::new("publicUrl", "Public URL", SettingKind::Url)
            .example("https://readarr.example")
            .describe("Readarr as a browser reaches it, for links"),
        Setting::new("flavour", "Flavour", SettingKind::Text)
            .options([(READARR, "Readarr"), (CHAPTARR, "Chaptarr")])
            .example(CHAPTARR)
            .default_value(READARR)
            .describe("Chaptarr is the fork that keeps ebooks and audiobooks in one instance"),
        Setting::new("mediaType", "Format", SettingKind::Text)
            .options([(BOOK, "Ebooks"), (AUDIOBOOK, "Audiobooks")])
            .example(AUDIOBOOK)
            .default_value(BOOK)
            .describe("What this Readarr holds. Not for Chaptarr, which holds both"),
        per_format("ebookQualityProfile", "Ebook quality profile", "by name or id", "ebooks"),
        per_format("audiobookQualityProfile", "Audiobook quality profile", "by name or id", "audiobooks"),
        per_format("ebookRootFolder", "Ebook root folder", "where they go, by path or id", "ebooks"),
        per_format("audiobookRootFolder", "Audiobook root folder", "where they go, by path or id", "audiobooks"),
        Setting::new("metadataProfile", "Metadata profile", SettingKind::Text)
            .describe("For the author of a requested book, by name or id; Readarr's first if unset"),
        Setting::new("calendarFromLibrary", "Calendar from the library", SettingKind::Bool)
            .default_value(true)
            .describe(
                "chaptarr: dates each monitored book by its edition's release, from the library. Off, it's \
                 Chaptarr's calendar, which picks books by their work's first release and so leaves most of them \
                 out",
            ),
    ]
}

/// The manifest of an instance of `flavour` holding `held`.
fn manifest_for(flavour: Flavour, held: &[Format]) -> Manifest {
    let name = flavour.name();
    let media_types = held
        .iter()
        .map(|&f| {
            let mut m = match f {
                Format::Ebook => MediaType::new(BOOK, "Books").icon(palantarr_sdk::icon::BOOK),
                Format::Audiobook => MediaType::new(AUDIOBOOK, "Audiobooks").icon(AUDIOBOOK_ICON),
            };
            m.fields = fields(f);
            palantarr_titles::table::logged(m.browsed_by(Field::genre().id))
        })
        .collect();
    let held_types: Vec<&str> = held.iter().map(|f| f.media_type()).collect();
    let source = format!("dataset:{PLUGIN_ID}:books");
    let series = |label: &str, metric: Value, group_by: &str, filters: Value| json!([{ "label": label, "source": source, "metric": metric, "group_by": group_by, "filters": filters }]);
    let report = |id: &str, title: &str, description: &str, render: &str, series: Value| PluginReport {
        id: id.into(),
        name: format!("{name} {title}"),
        description: Some(description.into()),
        spec: json!({ "render": render, "series": series }),
        ..Default::default()
    };
    Manifest {
        settings: settings(),
        datasets: vec![books_dataset(name)],
        reports: vec![
            report(
                "readarr-by-author",
                "books by author",
                "How many books are tracked per author.",
                "bar",
                series("Books", json!({ "kind": "count" }), "author", json!([])),
            ),
            report(
                "readarr-by-format",
                "books by format",
                "Ebooks vs audiobooks tracked.",
                "pie",
                series("Books", json!({ "kind": "count" }), "format", json!([])),
            ),
            report(
                "readarr-storage-by-format",
                "storage by format",
                "Total disk usage across ebooks and audiobooks.",
                "bar",
                series(
                    "Size",
                    json!({ "kind": "sum", "field": "size_bytes" }),
                    "format",
                    json!([{ "field": "available", "op": "eq", "value": "yes" }]),
                ),
            ),
        ],
        docs: vec![
            Doc::operating(
                "Readarr",
                "Readarr adds books to palantarr as Books (ebooks) and, where your instance holds them, Audiobooks.",
            ),
            Doc::administering("Readarr", "Books and audiobooks in palantarr, from Readarr or Chaptarr."),
        ],
        ..palantarr_arr_client::brokered::manifest(
            name,
            env!("CARGO_PKG_VERSION"),
            media_types,
            &Readarr::brokered(&held_types),
        )
    }
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(
    palantarr_sdk::integration::Integrated<palantarr_arr_client::integration::Managed<Readarr>>,
    palantarr_sdk::integration::Integrated::default()
);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use chrono::NaiveDate;
    use palantarr_arr_client::Named;
    use palantarr_sdk::{
        RequestStatus,
        testing::{Answer, Upstream},
    };

    use super::*;
    use crate::{
        format::{BOTH, configured_flavour, configured_format, formats},
        request::{add_body, parse_ref},
        upstream::{Author, Book},
        views::{entry, item},
    };
    use palantarr_arr_client::brokered::Arr;
    use palantarr_sdk::integration::{Brokered, Datasets, Requests, Views};
    use palantarr_sdk::{ItemRef, LibraryQuery, SearchQuery};

    fn book(v: Value) -> Book {
        serde_json::from_value(v).expect("a book")
    }

    /// Settings as stored, resolved against the declared ones.
    fn resolved(stored: Value) -> Arc<Resolved> {
        let stored = serde_json::from_value(stored).expect("settings");
        Arc::new(Resolved::resolve(PLUGIN_ID, &settings(), &stored, |_| None))
    }

    fn cfg(url: &str, stored: Value) -> Config {
        Config::new(
            palantarr_sdk::runtime::Upstream { url: url.into(), key: "k".into(), public_url: None },
            resolved(stored),
        )
        .expect("a config")
    }

    fn chaptarr(url: &str) -> Config {
        cfg(url, json!({ "flavour": "chaptarr" }))
    }

    #[test]
    fn the_flavour_says_what_an_instance_holds() {
        let held = |stored| instance(&resolved(stored)).unwrap();
        assert_eq!(held(json!({})), (Flavour::Readarr, &[Format::Ebook][..]));
        assert_eq!(held(json!({ "mediaType": "audiobook" })), (Flavour::Readarr, &[Format::Audiobook][..]));
        // mediaType isn't Chaptarr's: it holds both.
        assert_eq!(held(json!({ "flavour": "chaptarr", "mediaType": "audiobook" })), (Flavour::Chaptarr, &BOTH[..]));
        assert!(configured_flavour(Some("calibre")).is_err());
        assert_eq!(configured_flavour(Some(" chaptarr ")).unwrap(), Flavour::Chaptarr);
    }

    #[test]
    fn its_book_files_are_held_to_its_file_corpus() {
        palantarr_arr_client::testing::hold_cases(include_str!("../tests/files.json"), |c| {
            let files: Vec<palantarr_arr_client::files::ArrFile> =
                serde_json::from_value(c["book_files"].clone()).unwrap();
            let folders: Vec<&str> =
                c["author_folders"].as_array().unwrap().iter().map(|f| f.as_str().unwrap()).collect();
            crate::views::book_files(&folders, &files)
        });
    }

    mod readarr;

    mod chaptarr;
}

/// Held to what a real upstream answers: each flavour's cases and recorded
/// answers in `tests/upstream/<flavour>` (see `palantarr_corpus`;
/// `tools/record-upstream.sh chaptarr` records Chaptarr's again).
#[cfg(all(test, not(target_arch = "wasm32")))]
mod upstream_corpus {
    use palantarr_corpus::{self as corpus, Upstream};
    use std::collections::BTreeMap;

    use super::*;
    use palantarr_arr_client::integration::Managed;

    /// Runs `flavour`'s corpus with the instance set to it.
    async fn held_to(flavour: &str) {
        let dir = format!("{}/tests/upstream/{flavour}", env!("CARGO_MANIFEST_DIR"));
        let up = Upstream::start(&dir).await;
        let p = Managed(Readarr::default());
        let mut results = vec![];
        for case in corpus::cases(&dir) {
            // Its settings as stored for this case (`input.settings`), else
            // as declared: their defaults.
            let mut stored: BTreeMap<String, Value> =
                serde_json::from_value(case.input["settings"].clone()).unwrap_or_default();
            stored.insert("flavour".into(), json!(flavour));
            let settings = Resolved::resolve(PLUGIN_ID, &settings(), &stored, |_| None);
            let public_url = Some(format!("https://{flavour}.example"));
            let at = palantarr_sdk::runtime::Upstream { url: up.url().into(), key: up.secret().into(), public_url };
            let c = Config::new(at, Arc::new(settings)).expect("a config");
            let got = palantarr_corpus::answered(&p, &c, &case).await;
            results.push((case, got));
        }
        up.finish();
        corpus::check(&results);
    }

    #[tokio::test]
    async fn held_to_what_chaptarr_answers() {
        held_to(CHAPTARR).await;
    }
}
