//! palantarr-plugin-paperless-integration: connects palantarr to Paperless-ngx
//! for the `document` media type: library with correspondent/type/tag facets,
//! full-text search, recently added Calendar & Home widget, and datasets.

use std::collections::{BTreeMap, HashMap};

use chrono::{DateTime, Datelike, NaiveDate, Utc};
use palantarr_media_server::prelude::*;
use palantarr_sdk::OfferedCapability;
use serde::Deserialize;

const DOCUMENT: &str = "document";
const DOC_ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpath d='M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z'/%3E%3Cpolyline points='14 2 14 8 20 8'/%3E%3Cline x1='8' y1='13' x2='16' y2='13'/%3E%3Cline x1='8' y1='17' x2='13' y2='17'/%3E%3C/svg%3E";

#[derive(Clone, Default)]
pub struct Paperless {
    http: http::Client,
}

fn settings() -> Vec<Setting> {
    vec![
        Setting::new("url", "Paperless-ngx URL", SettingKind::Url)
            .example("http://paperless:8000")
            .required()
            .describe("Paperless-ngx as the plugin reaches it, e.g. http://paperless:8000"),
        Setting::new("token", "API token", SettingKind::Secret)
            .required()
            .describe("Paperless-ngx API token (My Profile, Auth Token)"),
        Setting::new("publicUrl", "Public URL", SettingKind::Url)
            .example("https://paperless.example")
            .describe("Paperless-ngx as your browser reaches it, for Open links"),
    ]
}

/// The settings, as one call uses them.
type Config = runtime::Upstream;

fn config() -> Result<Config, PluginError> {
    runtime::settings().upstream("token")
}

#[derive(Deserialize)]
struct Page<T> {
    #[serde(default)]
    count: i64,
    #[serde(default = "Vec::new")]
    results: Vec<T>,
}

#[derive(Deserialize)]
struct NamedId {
    id: i64,
    name: String,
}

#[derive(Deserialize)]
struct DocumentDto {
    id: i64,
    #[serde(default)]
    title: String,
    correspondent: Option<i64>,
    document_type: Option<i64>,
    #[serde(default)]
    tags: Vec<i64>,
    #[serde(default)]
    created: Option<String>,
    #[serde(default)]
    added: Option<DateTime<Utc>>,
    archive_serial_number: Option<i64>,
}

struct Lookups {
    correspondents: HashMap<i64, String>,
    doc_types: HashMap<i64, String>,
    tags: HashMap<i64, String>,
}

fn fields() -> Vec<Field> {
    vec![
        Field::new("correspondent", "Correspondent", FieldKind::Enum),
        Field::new("document_type", "Document type", FieldKind::Enum),
        Field::tag(),
        Field::year(),
        Field::new("asn", "ASN", FieldKind::Number),
    ]
}

fn doc_link(id: i64, public_url: Option<&str>) -> Option<String> {
    public_url.map(|base| format!("{base}/documents/{id}/details"))
}

/// Its thumbnail, streamed through the plugin (`document/<id>`).
fn doc_thumb(id: i64) -> Option<String> {
    Some(palantarr_sdk::image_ref(format!("document/{id}")))
}

fn created_year(d: &DocumentDto) -> Option<i32> {
    d.created.as_deref().and_then(palantarr_sdk::year_of).or_else(|| d.added.map(|dt| dt.year()))
}

fn to_item(d: &DocumentDto, lk: &Lookups, public_url: Option<&str>) -> Item {
    let mut f = BTreeMap::new();
    let corr = d.correspondent.and_then(|id| lk.correspondents.get(&id)).map(String::as_str);
    let dtype = d.document_type.and_then(|id| lk.doc_types.get(&id)).map(String::as_str);
    if let Some(c) = corr {
        f.insert("correspondent".into(), json!(c));
    }
    if let Some(t) = dtype {
        f.insert("document_type".into(), json!(t));
    }
    let tag_names: Vec<&str> = d.tags.iter().filter_map(|id| lk.tags.get(id).map(String::as_str)).collect();
    if !tag_names.is_empty() {
        f.insert("tag".into(), json!(tag_names));
    }
    if let Some(y) = created_year(d) {
        f.insert("year".into(), json!(y));
    }
    if let Some(asn) = d.archive_serial_number {
        f.insert("asn".into(), json!(asn));
    }
    let subtitle = match (corr, dtype) {
        (Some(c), Some(t)) => Some(format!("{c} · {t}")),
        (Some(c), None) => Some(c.to_owned()),
        (None, Some(t)) => Some(t.to_owned()),
        (None, None) => None,
    };
    Item {
        id: d.id.to_string(),
        media_type: DOCUMENT.into(),
        title: if d.title.trim().is_empty() { format!("Document #{}", d.id) } else { d.title.clone() },
        subtitle,
        overview: None,
        image: doc_thumb(d.id),
        link: doc_link(d.id, public_url),
        available: true,
        added_at: d.added,
        content_rating: None,
        fields: f,
        ..Default::default()
    }
}

fn to_calendar(
    d: &DocumentDto,
    lk: &Lookups,
    start: NaiveDate,
    end: NaiveDate,
    public_url: Option<&str>,
) -> Option<CalendarEntry> {
    let at = d.added?;
    if !(start..=end).contains(&at.date_naive()) {
        return None;
    }
    let corr = d.correspondent.and_then(|id| lk.correspondents.get(&id)).cloned();
    Some(CalendarEntry {
        id: format!("added:{}", d.id),
        media_type: DOCUMENT.into(),
        title: if d.title.trim().is_empty() { format!("Document #{}", d.id) } else { d.title.clone() },
        subtitle: corr,
        label: "Added to Paperless-ngx".into(),
        at,
        all_day: true,
        available: true,
        image: doc_thumb(d.id),
        link: doc_link(d.id, public_url),
        content_rating: None,
        ..Default::default()
    })
}

impl Api for Paperless {
    fn api<'a>(&'a self, c: &'a Config) -> Endpoint<'a> {
        Endpoint { refused: "Paperless-ngx refused the API token", http: &self.http, url: &c.url, path: "api/" }
    }

    fn sign(c: &Config, req: http::RequestBuilder) -> http::RequestBuilder {
        req.header("Authorization", format!("Token {}", c.key))
    }
}

impl Paperless {
    async fn lookups(&self, c: &Config) -> Lookups {
        let fetch = |path: &'static str| async move {
            self.get::<Page<NamedId>>(c, path, &[("page_size", "500".into())])
                .await
                .inspect_err(|e| palantarr_sdk::log::warn!(asked = path, error = e; "names can't be read: documents are listed without them"))
                .map(|p| p.results.into_iter().map(|n| (n.id, n.name)).collect::<HashMap<_, _>>())
                .unwrap_or_default()
        };
        Lookups {
            correspondents: fetch("correspondents/").await,
            doc_types: fetch("document_types/").await,
            tags: fetch("tags/").await,
        }
    }

    async fn fetch_docs(
        &self,
        c: &Config,
        query: Option<&str>,
        page_size: usize,
    ) -> Result<Vec<DocumentDto>, PluginError> {
        let mut q = vec![("page_size", page_size.to_string()), ("ordering", "-added".into())];
        if let Some(s) = query {
            q.push(("query", s.to_owned()));
        }
        let page: Page<DocumentDto> = self.get(c, "documents/", &q).await?;
        Ok(page.results)
    }
}

impl Configured for Paperless {
    type Config = Config;

    fn config() -> Result<Config, PluginError> {
        config()
    }
}

#[async_trait]
impl Views for Paperless {
    async fn library(&self, c: &Config, q: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        if !q.wants_media(DOCUMENT) {
            return Ok(vec![]);
        }
        let docs = self.fetch_docs(c, None, 250).await?;
        let lk = self.lookups(c).await;
        Ok(docs.iter().map(|d| to_item(d, &lk, c.public_url.as_deref())).collect())
    }

    async fn calendar(&self, c: &Config, q: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        let docs = self.fetch_docs(c, None, 100).await?;
        let lk = self.lookups(c).await;
        Ok(docs.iter().filter_map(|d| to_calendar(d, &lk, q.start, q.end, c.public_url.as_deref())).collect())
    }

    async fn search(&self, c: &Config, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        if !q.wants_media(DOCUMENT) {
            return Ok(vec![]);
        }
        let docs = self.fetch_docs(c, Some(&q.q), 30).await?;
        let lk = self.lookups(c).await;
        Ok(held(docs.iter().map(|d| to_item(d, &lk, c.public_url.as_deref()))))
    }

    async fn recent(&self, c: &Config, n: usize) -> Result<Vec<ListItem>, PluginError> {
        let docs = self.fetch_docs(c, None, n).await?;
        let lk = self.lookups(c).await;
        Ok(docs
            .iter()
            .map(|d| ListItem {
                title: if d.title.trim().is_empty() { format!("Document #{}", d.id) } else { d.title.clone() },
                subtitle: d.correspondent.and_then(|id| lk.correspondents.get(&id)).cloned(),
                image: doc_thumb(d.id),
                link: doc_link(d.id, c.public_url.as_deref()),
                at: d.added,
                item: Some(to_item(d, &lk, c.public_url.as_deref()).into()),
            })
            .collect())
    }

    /// A document's thumbnail, for `document/<id>`: `None` for another ref
    /// or one Paperless-ngx hasn't.
    async fn image(&self, c: &Config, reference: &str, _size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        let Some(id) = reference.strip_prefix("document/").and_then(|id| id.parse::<u64>().ok()) else {
            return Ok(None);
        };
        let resp = self.send(c, self.http.get(self.api_url(c, &format!("documents/{id}/thumb/")))).await?;
        ImageResponse::passed_on(resp, "image/webp")
    }
}

#[async_trait]
impl Datasets for Paperless {
    async fn dataset(&self, c: &Config, id: &str) -> Result<DatasetRows, PluginError> {
        if id != "documents" {
            return Err(PluginError::Unsupported);
        }
        let docs = self.fetch_docs(c, None, 250).await?;
        let lk = self.lookups(c).await;
        let rows = docs
            .iter()
            .map(|d| {
                let corr = d
                    .correspondent
                    .and_then(|id| lk.correspondents.get(&id))
                    .map(String::as_str)
                    .unwrap_or("Unassigned");
                let dtype =
                    d.document_type.and_then(|id| lk.doc_types.get(&id)).map(String::as_str).unwrap_or("Untyped");
                let tags: Vec<&str> = d.tags.iter().filter_map(|id| lk.tags.get(id).map(String::as_str)).collect();
                let mut row = BTreeMap::from([
                    ("title".into(), json!(d.title)),
                    ("correspondent".into(), json!(corr)),
                    ("document_type".into(), json!(dtype)),
                    ("tag".into(), json!(tags)),
                ]);
                if let Some(y) = created_year(d) {
                    row.insert("year".into(), json!(y));
                }
                if let Some(asn) = d.archive_serial_number {
                    row.insert("asn".into(), json!(asn));
                }
                row
            })
            .collect();
        Ok(DatasetRows { rows })
    }
}

palantarr_sdk::lacks!(Paperless: Artwork, Watching, Assets, Requests, Arrivals, Brokered, Jobs);

#[async_trait]
impl Integration for Paperless {
    fn manifest(&self) -> Manifest {
        Manifest {
            media_types: media_types(
                &[(DOCUMENT, "Documents", DOC_ICON, Field::new("correspondent", "Correspondent", FieldKind::Enum))],
                &fields(),
            ),
            offers: OfferedCapability::everyones_library(offers(
                &[service::LIBRARY, service::CALENDAR, service::SEARCH],
                &[],
            )),
            fills: vec![recent_fill("Recent documents (Paperless-ngx)", 28)],
            settings: settings(),
            checks: vec![upstream_check("Paperless-ngx")],
            datasets: vec![Dataset {
                id: "documents".into(),
                label: "Paperless-ngx documents".into(),
                description: Some(
                    "Documents with correspondent, document type, tags, year and archive serial number.".into(),
                ),
                fields: [vec![Field::new("title", "Title", FieldKind::Text)], fields()].concat(),
                ..Default::default()
            }],
            reports: vec![
                PluginReport {
                    id: "paperless-by-correspondent".into(),
                    name: "Documents by correspondent".into(),
                    description: Some("Count of Paperless-ngx documents per correspondent.".into()),
                    spec: json!({
                        "render": "bar",
                        "series": [{
                            "label": "Documents",
                            "source": "dataset:paperless-integration:documents",
                            "metric": { "kind": "count" },
                            "group_by": "correspondent",
                            "filters": []
                        }]
                    }),
                    ..Default::default()
                },
                PluginReport {
                    id: "paperless-by-type".into(),
                    name: "Documents by type".into(),
                    description: Some("Breakdown of Paperless-ngx documents by document type.".into()),
                    spec: json!({
                        "render": "pie",
                        "series": [{
                            "label": "Documents",
                            "source": "dataset:paperless-integration:documents",
                            "metric": { "kind": "count" },
                            "group_by": "document_type",
                            "filters": []
                        }]
                    }),
                    ..Default::default()
                },
            ],
            docs: vec![
                Doc::operating(
                    "Paperless-ngx",
                    "Paperless-ngx brings your scanned and archived documents into palantarr.",
                ),
                Doc::administering("Paperless-ngx", "Documents, search and correspondents from Paperless-ngx."),
            ],
            ..manifest("paperless-integration", "Paperless-ngx", env!("CARGO_PKG_VERSION"))
        }
    }

    palantarr_sdk::guides!();

    async fn check_upstream(&self, c: &Config) -> CheckOutcome {
        CheckOutcome::of(self.get::<Page<DocumentDto>>(c, "documents/", &[("page_size", "1".into())]).await, |p| {
            format!("Paperless-ngx reachable ({} documents)", p.count)
        })
    }
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(
    palantarr_sdk::integration::Integrated<Paperless>,
    palantarr_sdk::integration::Integrated::default()
);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use palantarr_sdk::testing::everyones_library;

    use super::*;

    #[test]
    fn manifest_and_docs_are_valid() {
        let p = Paperless::default();
        assert!(p.manifest().problems().is_empty());
        assert!(p.doc_file("README.md").is_some());
    }

    #[tokio::test]
    async fn paperless_documents_search_calendar_and_dataset_work() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let up = Upstream::start(|asked| {
            if asked.header("authorization") != Some("Token ptok") {
                Answer::status(401)
            } else if asked.is("GET", "/api/correspondents/") {
                Answer::json(json!({"count":1,"results":[{"id":1,"name":"IRS"}]}))
            } else if asked.is("GET", "/api/document_types/") {
                Answer::json(json!({"count":1,"results":[{"id":2,"name":"Tax Return"}]}))
            } else if asked.is("GET", "/api/tags/") {
                Answer::json(json!({"count":1,"results":[{"id":3,"name":"2026"}]}))
            } else if asked.is("GET", "/api/documents/") {
                Answer::json(json!({"count":1,"results":[{
                    "id":10,"title":"2026 Federal Return","correspondent":1,"document_type":2,"tags":[3],
                    "created":"2026-04-15","added":"2026-11-05T12:00:00Z","archive_serial_number":101
                }]}))
            } else {
                Answer::status(404)
            }
        })
        .await;
        let url = up.url().to_owned();
        let plugin = Paperless::default();
        let cfg = Config { url, key: "ptok".into(), public_url: Some("https://paperless.example".into()) };
        assert!(plugin.check_upstream(&cfg).await.ok);
        let (item, _) =
            palantarr_sdk::testing::one_of_each(&plugin, &cfg, "document", CalendarQuery::month(2026, 11).unwrap())
                .await;
        assert_eq!(item.fields["correspondent"], "IRS");
        assert_eq!(item.fields["asn"], 101);
        let ds = plugin.dataset(&cfg, "documents").await.unwrap();
        assert_eq!(ds.rows[0]["document_type"], "Tax Return");
    }

    #[tokio::test]
    async fn a_documents_thumbnail_is_streamed_through_the_plugin_with_its_token() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let up = Upstream::start(|asked| {
            if asked.header("authorization") != Some("Token t") {
                Answer::status(401)
            } else if asked.path == "/api/documents/10/thumb/" {
                Answer::text("image/webp", "THUMB").with_header("etag", "\"d10\"")
            } else if asked.path == "/api/documents/" {
                Answer::json(json!({"count":1,"results":[{"id":10,"title":"Return","added":"2026-03-01T12:00:00Z"}]}))
            } else if asked.is("GET", "/api/") && !asked.path.starts_with("/api/documents/") {
                Answer::json(json!({"count":0,"results":[]}))
            } else {
                Answer::status(404)
            }
        })
        .await;
        let plugin = Paperless::default();
        let cfg = Config { url: up.url().into(), key: "t".into(), public_url: None };
        let lib = everyones_library(&plugin.manifest(), || plugin.library(&cfg, LibraryQuery::default())).await;
        assert_eq!(lib[0].image.as_deref(), Some("plugin-image:document/10"));
        assert!(lib[0].added_at.is_some(), "when it came in");

        let img = plugin.image(&cfg, "document/10", ImageSize::Card).await.unwrap().unwrap();
        assert_eq!((img.content_type.as_str(), img.body.as_slice()), ("image/webp", b"THUMB".as_slice()));
        assert_eq!(img.etag.as_deref(), Some("\"d10\""));
        assert!(plugin.image(&cfg, "document/11", ImageSize::Card).await.unwrap().is_none(), "none upstream");
        assert!(plugin.image(&cfg, "document/../10", ImageSize::Card).await.unwrap().is_none());
        assert!(plugin.image(&cfg, "tag/10", ImageSize::Card).await.unwrap().is_none());
    }
}
