//! palantarr-plugin-palantarr-opds: OPDS 1.2 Atom XML catalog server for e-readers.
//!
//! Reads the calling user's merged library through `runtime::host()` (honouring
//! caller permissions and active policies), a feed's page at a time, and
//! renders OPDS 1.2 navigation, acquisition, search, and OpenSearch XML feeds
//! using pure-Rust XML escaping.

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use palantarr_sdk::{
    AppRequest, Doc, Fill, FillContext, FillData, FromPlugin, Item, Manifest, Setting, SettingKind, Tone,
    runtime::{self, AssetBytes, Host, Plugin, PluginError},
};
use palantarr_titles::media_type::{AUDIOBOOK, BOOK, COMIC, MANGA};
use serde_json::{Value, json};

pub const ID: &str = "palantarr-opds";
const DEFAULT_TITLE: &str = "palantarr OPDS";
const DEFAULT_MEDIA_TYPES: &str = "book,comic,manga";
const DEFAULT_PAGE_SIZE: usize = 50;
const MIN_PAGE_SIZE: usize = 10;
const MAX_PAGE_SIZE: usize = 200;

pub const OPDS_NAV_CT: &str = "application/atom+xml;profile=opds-catalog;kind=navigation";
pub const OPDS_ACQ_CT: &str = "application/atom+xml;profile=opds-catalog;kind=acquisition";
pub const OPENSEARCH_CT: &str = "application/opensearchdescription+xml";

/// Resolved runtime configuration for OPDS.
#[derive(Clone, Debug)]
pub struct OpdsConfig {
    pub title: String,
    pub media_types: Vec<String>,
    pub page_size: usize,
}

impl Default for OpdsConfig {
    fn default() -> Self {
        Self {
            title: DEFAULT_TITLE.into(),
            media_types: parse_media_types(DEFAULT_MEDIA_TYPES),
            page_size: DEFAULT_PAGE_SIZE,
        }
    }
}

impl OpdsConfig {
    pub fn now() -> Self {
        let s = runtime::settings();
        let title = s.text("title").unwrap_or(DEFAULT_TITLE).to_owned();
        let media_types = s
            .str("mediaTypes")
            .map(parse_media_types)
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| parse_media_types(DEFAULT_MEDIA_TYPES));
        let page_size =
            s.number("pageSize").map(|n| (n as usize).clamp(MIN_PAGE_SIZE, MAX_PAGE_SIZE)).unwrap_or(DEFAULT_PAGE_SIZE);
        Self { title, media_types, page_size }
    }
}

/// One page of a feed: its items, its number (from 1), and how many items
/// the feed has in all.
#[derive(Clone, Debug, Default)]
pub struct FeedPage {
    pub items: Vec<FromPlugin<Item>>,
    pub number: usize,
    pub total: usize,
}

pub fn parse_media_types(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in raw.split(',') {
        let mt = part.trim().to_ascii_lowercase();
        if !mt.is_empty() && !out.iter().any(|x| x == &mt) {
            out.push(mt);
        }
    }
    out
}

/// OPDS 1.2 catalog server plugin.
#[derive(Clone, Default)]
pub struct Opds;

impl Opds {
    /// Page `number` (from 1) of the library of `media_types` (none
    /// exposed: none, where an empty ask would be every type), by title,
    /// of those the library's `q` finds if given.
    async fn fetch_page(
        h: &Host,
        media_types: &[String],
        q: Option<&str>,
        number: usize,
        page_size: usize,
    ) -> Result<FeedPage, PluginError> {
        let number = number.max(1);
        if media_types.is_empty() {
            return Ok(FeedPage { items: vec![], number, total: 0 });
        }
        let types: Vec<&str> = media_types.iter().map(String::as_str).collect();
        let offset = (number - 1).saturating_mul(page_size);
        let page =
            h.library_page(&types, q, offset, page_size).await.map_err(|e| PluginError::Upstream(e.to_string()))?;
        Ok(FeedPage { items: page.rows.into_iter().map(|r| r.item).collect(), number, total: page.total })
    }

    async fn resolve_feed(
        &self,
        cfg: &OpdsConfig,
        path: &str,
        query: &std::collections::BTreeMap<String, String>,
    ) -> Result<(&'static str, String), PluginError> {
        let now = Utc::now();
        let base_path = &format!("/api/v1/plugins/{ID}/app");
        let page = query.get("page").and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(1).max(1);

        if path == "opds.xml" {
            let xml = render_root_feed(cfg, base_path, now);
            return Ok((OPDS_NAV_CT, xml));
        }
        if path == "opds/opensearch.xml" {
            let xml = render_opensearch(cfg, base_path);
            return Ok((OPENSEARCH_CT, xml));
        }

        // A type's feed is refused for a type not exposed, with a host or not.
        let asked = match path.strip_prefix("opds/type/").and_then(|rest| rest.strip_suffix(".xml")) {
            Some(mt) => {
                let mt_l = mt.trim().to_ascii_lowercase();
                if !cfg.media_types.iter().any(|m| m == &mt_l) {
                    return Err(PluginError::BadRequest(format!("media type {mt:?} is not exposed in OPDS")));
                }
                Some(mt_l)
            }
            None => None,
        };
        let q = query.get("q").map(String::as_str).unwrap_or("").trim();
        let (feed_id, title, self_path, of, search) = if path == "opds/all.xml" {
            (
                "urn:palantarr:opds:all".to_owned(),
                format!("{} — All titles", cfg.title),
                format!("{base_path}/opds/all.xml"),
                None,
                None,
            )
        } else if let Some(mt_l) = &asked {
            (
                format!("urn:palantarr:opds:type:{mt_l}"),
                format!("{} — {}", cfg.title, capitalize(mt_l)),
                format!("{base_path}/opds/type/{mt_l}.xml"),
                Some(mt_l),
                None,
            )
        } else if path == "opds/search.xml" {
            let title = if q.is_empty() {
                format!("{} — Search", cfg.title)
            } else {
                format!("{} — Search: {q}", cfg.title)
            };
            let self_path = format!("{base_path}/opds/search.xml?q={}", palantarr_sdk::http::encode_component(q));
            ("urn:palantarr:opds:search".to_owned(), title, self_path, None, Some(q).filter(|q| !q.is_empty()))
        } else {
            return Err(PluginError::BadRequest(format!("unknown OPDS feed: {path}")));
        };
        let types = of.map_or_else(|| cfg.media_types.clone(), |mt| vec![mt.clone()]);
        let fetched = match runtime::host() {
            Some(h) => {
                Self::fetch_page(&h, &types, search, page, cfg.page_size.clamp(MIN_PAGE_SIZE, MAX_PAGE_SIZE)).await?
            }
            None => FeedPage { items: vec![], number: page, total: 0 },
        };
        let xml = render_acquisition_feed(cfg, &feed_id, &title, &self_path, base_path, &fetched, now);
        Ok((OPDS_ACQ_CT, xml))
    }
}

#[async_trait]
impl Plugin for Opds {
    fn manifest(&self) -> Manifest {
        Manifest {
            uses: vec![palantarr_sdk::uses::Use::MediaServer],
            id: ID.into(),
            name: "Palantarr OPDS".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            fills: vec![Fill::stat("opds-catalog", "OPDS catalog", 38)],
            settings: vec![
                Setting::new("title", "Catalog title", SettingKind::Text)
                    .default_value(DEFAULT_TITLE)
                    .describe("Title shown in e-reader OPDS clients."),
                Setting::new("mediaTypes", "Exposed media types", SettingKind::Text)
                    .default_value(DEFAULT_MEDIA_TYPES)
                    .describe("Comma-separated media types exposed in the OPDS 1.2 catalog (e.g. book,comic,manga,audiobook)."),
                Setting::new("pageSize", "Entries per page", SettingKind::Number)
                    .default_value(DEFAULT_PAGE_SIZE as i64)
                    .describe("Maximum number of items per OPDS page (10–200)."),
            ],
            docs: vec![Doc::operating("OPDS", "OPDS lets e-reader and reading apps browse your library."), Doc::administering(
                "OPDS",
                "OPDS 1.2 Atom XML feed endpoints and e-reader client setup (KOReader, Thorium, Moon+ Reader, Panels).",
            )],
            ..Default::default()
        }
    }

    async fn fill(&self, id: &str, _context: FillContext) -> Result<FillData, PluginError> {
        if id != "opds-catalog" {
            return Err(PluginError::Unsupported);
        }
        let cfg = OpdsConfig::now();
        let count = if let Some(h) = runtime::host() {
            Self::fetch_page(&h, &cfg.media_types, None, 1, 1).await?.total
        } else {
            0
        };
        Ok(FillData::Stat {
            value: count.to_string(),
            caption: Some(format!("OPDS · {}", cfg.media_types.join(", "))),
            tone: Some(Tone::Ok),
            link: Some(format!("/api/v1/plugins/{ID}/app/opds.xml")),
        })
    }

    async fn app(&self, req: AppRequest) -> Result<Value, PluginError> {
        if req.method != "GET" {
            return Err(PluginError::BadRequest(format!("unsupported method {} for {}", req.method, req.path)));
        }
        let cfg = OpdsConfig::now();
        let (ct, xml) = self.resolve_feed(&cfg, &req.path, &req.query).await?;
        Ok(json!({
            "content_type": ct,
            "xml": xml,
        }))
    }

    async fn asset(&self, asset_id: &str, _range: Option<&str>) -> Result<AssetBytes, PluginError> {
        let cfg = OpdsConfig::now();
        let (ct, xml) = self.resolve_feed(&cfg, asset_id, &std::collections::BTreeMap::new()).await?;
        Ok(AssetBytes::new(ct, xml.into_bytes()))
    }

    palantarr_sdk::guides!();
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(Opds, Opds);

// ── OPDS 1.2 Atom XML rendering ──────────────────────────────────────────────

/// Renders the root OPDS 1.2 Navigation Feed (`opds.xml`).
pub fn render_root_feed(cfg: &OpdsConfig, base_path: &str, updated: DateTime<Utc>) -> String {
    let ts = updated.to_rfc3339();
    let title = palantarr_xml::escape(&cfg.title);
    let self_href = palantarr_xml::escape(&format!("{base_path}/opds.xml"));
    let search_href = palantarr_xml::escape(&format!("{base_path}/opds/opensearch.xml"));

    let mut xml = String::with_capacity(1024);
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str("<feed xmlns=\"http://www.w3.org/2005/Atom\" xmlns:opds=\"http://opds-spec.org/2010/catalog\">\n");
    xml.push_str("  <id>urn:palantarr:opds:root</id>\n");
    xml.push_str(&format!("  <title>{title}</title>\n"));
    xml.push_str(&format!("  <updated>{ts}</updated>\n"));
    xml.push_str(&format!("  <link rel=\"self\" href=\"{self_href}\" type=\"{OPDS_NAV_CT}\"/>\n"));
    xml.push_str(&format!("  <link rel=\"start\" href=\"{self_href}\" type=\"{OPDS_NAV_CT}\"/>\n"));
    xml.push_str(&format!("  <link rel=\"search\" href=\"{search_href}\" type=\"{OPENSEARCH_CT}\"/>\n"));

    // All titles entry
    let all_href = palantarr_xml::escape(&format!("{base_path}/opds/all.xml"));
    xml.push_str("  <entry>\n");
    xml.push_str("    <id>urn:palantarr:opds:nav:all</id>\n");
    xml.push_str("    <title>All titles</title>\n");
    xml.push_str(&format!("    <updated>{ts}</updated>\n"));
    xml.push_str("    <content type=\"text\">Browse all titles across configured media types.</content>\n");
    xml.push_str(&format!("    <link rel=\"subsection\" href=\"{all_href}\" type=\"{OPDS_ACQ_CT}\"/>\n"));
    xml.push_str("  </entry>\n");

    for mt in &cfg.media_types {
        let label = palantarr_xml::escape(&capitalize(mt));
        let href = palantarr_xml::escape(&format!("{base_path}/opds/type/{mt}.xml"));
        let id = palantarr_xml::escape(&format!("urn:palantarr:opds:nav:{mt}"));
        xml.push_str("  <entry>\n");
        xml.push_str(&format!("    <id>{id}</id>\n"));
        xml.push_str(&format!("    <title>{label}</title>\n"));
        xml.push_str(&format!("    <updated>{ts}</updated>\n"));
        xml.push_str(&format!("    <content type=\"text\">Browse {label} titles.</content>\n"));
        xml.push_str(&format!("    <link rel=\"subsection\" href=\"{href}\" type=\"{OPDS_ACQ_CT}\"/>\n"));
        xml.push_str("  </entry>\n");
    }

    xml.push_str("</feed>\n");
    xml
}

/// Renders a page of an OPDS 1.2 Acquisition Feed (`all.xml`, `type/{mt}.xml`, `search.xml`).
pub fn render_acquisition_feed(
    cfg: &OpdsConfig,
    feed_id: &str,
    title: &str,
    self_path: &str,
    base_path: &str,
    fetched: &FeedPage,
    updated: DateTime<Utc>,
) -> String {
    let page = fetched.number.max(1);
    let page_size = cfg.page_size.clamp(MIN_PAGE_SIZE, MAX_PAGE_SIZE);
    let end = (page - 1).saturating_mul(page_size).saturating_add(fetched.items.len());
    let total = fetched.total;

    let ts = updated.to_rfc3339();
    let sep = if self_path.contains('?') { "&" } else { "?" };
    let self_href = palantarr_xml::escape(&format!("{self_path}{sep}page={page}"));
    let start_href = palantarr_xml::escape(&format!("{base_path}/opds.xml"));
    let search_href = palantarr_xml::escape(&format!("{base_path}/opds/opensearch.xml"));

    let mut xml = String::with_capacity(2048);
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str("<feed xmlns=\"http://www.w3.org/2005/Atom\" xmlns:opds=\"http://opds-spec.org/2010/catalog\">\n");
    xml.push_str(&format!("  <id>{}</id>\n", palantarr_xml::escape(feed_id)));
    xml.push_str(&format!("  <title>{}</title>\n", palantarr_xml::escape(title)));
    xml.push_str(&format!("  <updated>{ts}</updated>\n"));
    xml.push_str(&format!("  <link rel=\"self\" href=\"{self_href}\" type=\"{OPDS_ACQ_CT}\"/>\n"));
    xml.push_str(&format!("  <link rel=\"start\" href=\"{start_href}\" type=\"{OPDS_NAV_CT}\"/>\n"));
    xml.push_str(&format!("  <link rel=\"search\" href=\"{search_href}\" type=\"{OPENSEARCH_CT}\"/>\n"));

    if page > 1 {
        let prev_href = palantarr_xml::escape(&format!("{self_path}{sep}page={}", page - 1));
        xml.push_str(&format!("  <link rel=\"previous\" href=\"{prev_href}\" type=\"{OPDS_ACQ_CT}\"/>\n"));
    }
    if end < total {
        let next_href = palantarr_xml::escape(&format!("{self_path}{sep}page={}", page + 1));
        xml.push_str(&format!("  <link rel=\"next\" href=\"{next_href}\" type=\"{OPDS_ACQ_CT}\"/>\n"));
    }

    for entry in &fetched.items {
        let it = &entry.item;
        let entry_id = palantarr_xml::escape(&format!("urn:palantarr:{}:{}:{}", entry.plugin, it.media_type, it.id));
        xml.push_str("  <entry>\n");
        xml.push_str(&format!("    <id>{entry_id}</id>\n"));
        xml.push_str(&format!("    <title>{}</title>\n", palantarr_xml::escape(&it.title)));
        if let Some(author) = extract_author(it) {
            xml.push_str(&format!("    <author><name>{}</name></author>\n", palantarr_xml::escape(&author)));
        }
        xml.push_str(&format!("    <updated>{ts}</updated>\n"));
        if let Some(summary) =
            it.overview.as_deref().or(it.subtitle.as_deref()).map(str::trim).filter(|s| !s.is_empty())
        {
            xml.push_str(&format!("    <summary type=\"text\">{}</summary>\n", palantarr_xml::escape(summary)));
        }
        if let Some(img) = it.image.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let img_esc = palantarr_xml::escape(img);
            xml.push_str(&format!(
                "    <link rel=\"http://opds-spec.org/image\" href=\"{img_esc}\" type=\"image/jpeg\"/>\n"
            ));
            xml.push_str(&format!(
                "    <link rel=\"http://opds-spec.org/image/thumbnail\" href=\"{img_esc}\" type=\"image/jpeg\"/>\n"
            ));
        }
        let acq_href =
            it.link.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).unwrap_or_else(|| {
                format!(
                    "/api/v1/downloads/{}/{}/{}/bundle",
                    palantarr_sdk::http::encode_component(&entry.plugin),
                    palantarr_sdk::http::encode_component(&it.media_type),
                    palantarr_sdk::http::encode_component(&it.id)
                )
            });
        let acq_mime = infer_acquisition_mime(&it.media_type, &acq_href);
        xml.push_str(&format!(
            "    <link rel=\"http://opds-spec.org/acquisition\" href=\"{}\" type=\"{acq_mime}\"/>\n",
            palantarr_xml::escape(&acq_href)
        ));
        xml.push_str("  </entry>\n");
    }

    xml.push_str("</feed>\n");
    xml
}

/// Renders the OpenSearch 1.1 description XML for OPDS search.
pub fn render_opensearch(cfg: &OpdsConfig, base_path: &str) -> String {
    let title = palantarr_xml::escape(&cfg.title);
    let template = palantarr_xml::escape(&format!("{base_path}/opds/search.xml?q={{searchTerms}}"));
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <OpenSearchDescription xmlns=\"http://a9.com/-/spec/opensearch/1.1/\">\n\
           <ShortName>{title}</ShortName>\n\
           <Description>Search {title}</Description>\n\
           <Url type=\"{OPDS_ACQ_CT}\" template=\"{template}\"/>\n\
         </OpenSearchDescription>\n"
    )
}

fn extract_author(item: &Item) -> Option<String> {
    for key in ["author", "creator", "writer"] {
        if let Some(val) = item.fields.get(key) {
            if let Some(s) = val.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                return Some(s.to_owned());
            }
            if let Some(arr) = val.as_array() {
                let joined: Vec<&str> =
                    arr.iter().filter_map(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).collect();
                if !joined.is_empty() {
                    return Some(joined.join(", "));
                }
            }
        }
    }
    None
}

fn infer_acquisition_mime(media_type: &str, href: &str) -> &'static str {
    let path = href.split(['?', '#']).next().unwrap_or(href);
    palantarr_sdk::content_type_of(path).unwrap_or(match media_type {
        BOOK => "application/epub+zip",
        COMIC | MANGA => "application/vnd.comicbook+zip",
        AUDIOBOOK => "audio/mpeg",
        _ => "application/octet-stream",
    })
}

fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn sample_item(id: &str, mt: &str, title: &str, author: &str) -> FromPlugin<Item> {
        let mut fields = BTreeMap::new();
        fields.insert("author".into(), json!(author));
        FromPlugin {
            plugin: "books".into(),
            item: Item {
                id: id.into(),
                media_type: mt.into(),
                title: title.into(),
                subtitle: None,
                overview: Some(format!("Summary for {title}")),
                image: Some(format!("https://img.example/{id}.jpg")),
                link: Some(format!("https://books.example/download/{id}.epub")),
                fields,
                ..Default::default()
            },
        }
    }

    #[test]
    fn manifest_is_valid_and_serves_docs() {
        let p = Opds;
        let m = p.manifest();
        assert_eq!(m.id, ID);
        assert_eq!(m.problems(), Vec::<String>::new());
        assert_eq!(m.fills.len(), 1);
        assert_eq!(m.fills[0].id, "opds-catalog");
        assert!(p.doc_file("README.md").is_some());
    }

    #[test]
    fn renders_opds_root_acquisition_pagination_and_opensearch() {
        let cfg = OpdsConfig {
            title: "My & Books <OPDS>".into(),
            media_types: vec!["book".into(), "manga".into()],
            page_size: 10,
        };
        let now = Utc::now();

        let root = render_root_feed(&cfg, "/api/v1/plugins/palantarr-opds/app", now);
        assert!(root.contains("xmlns=\"http://www.w3.org/2005/Atom\""));
        assert!(root.contains("My &amp; Books &lt;OPDS&gt;"));
        assert!(root.contains("/opds/all.xml"));
        assert!(root.contains("/opds/type/book.xml"));
        assert!(root.contains("/opds/type/manga.xml"));
        assert!(root.contains("/opds/opensearch.xml"));

        // 15 items with page_size=10 -> page 1 has rel="next", page 2 has rel="previous".
        let items = |of: std::ops::RangeInclusive<usize>| -> Vec<FromPlugin<Item>> {
            of.map(|i| sample_item(&format!("b{i}"), "book", &format!("Book & #{i}"), "Frank Herbert")).collect()
        };
        let page1 = render_acquisition_feed(
            &cfg,
            "urn:palantarr:opds:all",
            "All",
            "/api/v1/plugins/palantarr-opds/app/opds/all.xml",
            "/api/v1/plugins/palantarr-opds/app",
            &FeedPage { items: items(1..=10), number: 1, total: 15 },
            now,
        );
        assert!(page1.contains("rel=\"next\""));
        assert!(!page1.contains("rel=\"previous\""));
        assert!(page1.contains("Book &amp; #1"));
        assert!(page1.contains("rel=\"http://opds-spec.org/acquisition\""));
        assert!(page1.contains("rel=\"http://opds-spec.org/image\""));
        assert!(page1.contains("<author><name>Frank Herbert</name></author>"));

        let page2 = render_acquisition_feed(
            &cfg,
            "urn:palantarr:opds:all",
            "All",
            "/api/v1/plugins/palantarr-opds/app/opds/all.xml",
            "/api/v1/plugins/palantarr-opds/app",
            &FeedPage { items: items(11..=15), number: 2, total: 15 },
            now,
        );
        assert!(page2.contains("rel=\"previous\""));
        assert!(!page2.contains("rel=\"next\""));
        assert!(page2.contains("Book &amp; #15"));

        let os = render_opensearch(&cfg, "/api/v1/plugins/palantarr-opds/app");
        assert!(os.contains("<OpenSearchDescription"));
        assert!(os.contains("{searchTerms}"));
    }
}
