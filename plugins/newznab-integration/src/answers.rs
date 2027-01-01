//! What a Newznab or Torznab indexer answers, read: its capabilities, and
//! its releases.

use std::collections::BTreeMap;

use chrono::DateTime;
use palantarr_sdk::{Release, runtime::PluginError};
use palantarr_xml::Element;

/// Parsed summary of a `?t=caps` response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapsInfo {
    pub title: Option<String>,
    pub categories: usize,
    pub search_supported: bool,
}

/// An indexer's answer read, or its `<error>` as the error. Names are matched
/// ignoring case, as indexers vary.
fn read_answer(xml: &str) -> Result<Element, PluginError> {
    let doc =
        palantarr_xml::parse(xml).map_err(|e| PluginError::Upstream(format!("indexer answered malformed XML: {e}")))?;
    if let Some(error) = named(&doc, "error") {
        let code = attr(error, "code").unwrap_or_default();
        let desc = attr(error, "description").unwrap_or_else(|| "indexer returned error".into());
        return Err(PluginError::Upstream(if code.is_empty() {
            desc
        } else {
            format!("Newznab error {code}: {desc}")
        }));
    }
    Ok(doc)
}

/// The first element inside `el` named `name`.
fn named<'a>(el: &'a Element, name: &str) -> Option<&'a Element> {
    el.descendants().find(|e| e.name.eq_ignore_ascii_case(name))
}

fn attr(el: &Element, name: &str) -> Option<String> {
    el.attributes.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.clone())
}

/// The trimmed text of the first element inside `el` named `name`.
fn text(el: &Element, name: &str) -> Option<String> {
    named(el, name).map(|e| e.text().trim().to_owned())
}

/// Parses a Newznab / Torznab `<caps>` XML document.
pub fn parse_caps_xml(xml: &str) -> Result<CapsInfo, PluginError> {
    let doc = read_answer(xml)?;
    if named(&doc, "caps").is_none() {
        return Err(PluginError::Upstream("response is not a valid Newznab/Torznab <caps> document".into()));
    }
    let title = named(&doc, "server").and_then(|s| attr(s, "title"));
    let is = |e: &Element, n: &str| e.name.eq_ignore_ascii_case(n);
    let categories = doc.descendants().filter(|e| is(e, "category") || is(e, "subcat")).count();
    let search_supported = doc.descendants().any(|e| e.name.to_ascii_lowercase().starts_with("search"))
        && !doc.descendants().any(|e| attr(e, "available").as_deref() == Some("no"));
    Ok(CapsInfo { title, categories, search_supported })
}

/// What an item's enclosure and `newznab:` / `torznab:` attributes say.
#[derive(Default)]
struct ItemAttrs {
    size_bytes: i64,
    download_url: Option<String>,
    magnet_url: Option<String>,
    seeders: Option<i64>,
    leechers: Option<i64>,
    peers: Option<i64>,
    grabs: Option<i64>,
    categories: Vec<i64>,
    external_ids: BTreeMap<String, String>,
    /// A torrent's enclosure type or any `torznab:attr` was seen.
    saw_torznab_attr: bool,
    seed_goal: palantarr_sdk::SeedGoal,
}

impl ItemAttrs {
    /// Reads an `<item>`, starting from the size its `<size>` gives.
    fn read(body: &Element, size_bytes: i64) -> Self {
        let mut it = ItemAttrs { size_bytes, ..Default::default() };
        if let Some(enc_tag) = named(body, "enclosure") {
            it.enclosure(enc_tag);
        }
        // All <newznab:attr .../>, then all <torznab:attr .../> elements.
        let prefixed = ["newznab", "torznab"].into_iter().flat_map(|ns| {
            body.descendants()
                .filter(move |e| e.name.eq_ignore_ascii_case(&format!("{ns}:attr")))
                .filter_map(move |e| Some((ns, attr(e, "name")?, attr(e, "value")?)))
        });
        for (ns, name, value) in prefixed {
            if ns == "torznab" {
                it.saw_torznab_attr = true;
            }
            it.attr(&name, value);
        }
        if it.leechers.is_none()
            && let (Some(p), Some(s)) = (it.peers, it.seeders)
        {
            it.leechers = Some((p - s).max(0));
        }
        it
    }

    /// `<enclosure ... />`: the download, its length, and whether it's a torrent.
    fn enclosure(&mut self, enc_tag: &Element) {
        if let Some(u) = attr(enc_tag, "url").filter(|s| !s.is_empty()) {
            if u.starts_with("magnet:") {
                self.magnet_url = Some(u);
            } else {
                self.download_url = Some(u);
            }
        }
        if self.size_bytes == 0
            && let Some(len) = attr(enc_tag, "length").and_then(|s| s.parse::<i64>().ok())
        {
            self.size_bytes = len;
        }
        if let Some(t) = attr(enc_tag, "type")
            && t.to_ascii_lowercase().contains("bittorrent")
        {
            self.saw_torznab_attr = true;
        }
    }

    /// One `newznab:attr` or `torznab:attr`.
    fn attr(&mut self, name: &str, value: String) {
        let number = || value.parse::<i64>().ok();
        match name.to_ascii_lowercase().as_str() {
            "size" => {
                if let Some(n) = number() {
                    self.size_bytes = n;
                }
            }
            "seeders" => self.seeders = number().or(self.seeders),
            "leechers" => self.leechers = number().or(self.leechers),
            "peers" => self.peers = number().or(self.peers),
            "grabs" => self.grabs = number().or(self.grabs),
            "category" => {
                if let Some(c) = number()
                    && c > 0
                    && !self.categories.contains(&c)
                {
                    self.categories.push(c);
                }
            }
            "minimumratio" => self.seed_goal.ratio = value.trim().parse::<f64>().ok(),
            // Seconds; a goal is whole minutes, rounded up.
            "minimumseedtime" => {
                self.seed_goal.minutes =
                    value.trim().parse::<f64>().ok().filter(|s| *s > 0.0).map(|s| (s / 60.0).ceil() as u64);
            }
            "magneturl" if !value.is_empty() => {
                self.magnet_url = Some(value);
            }
            palantarr_titles::scheme::IMDB | "imdbid" => {
                let clean = value.trim();
                if !clean.is_empty() {
                    let normalized = if clean.starts_with("tt") { clean.to_owned() } else { format!("tt{clean}") };
                    self.external_ids.insert(palantarr_titles::scheme::IMDB.into(), normalized);
                }
            }
            "tmdbid" | palantarr_titles::scheme::TMDB if !value.trim().is_empty() => {
                self.external_ids.insert(palantarr_titles::scheme::TMDB.into(), value.trim().to_owned());
            }
            "tvdbid" | palantarr_titles::scheme::TVDB if !value.trim().is_empty() => {
                self.external_ids.insert(palantarr_titles::scheme::TVDB.into(), value.trim().to_owned());
            }
            _ => {}
        }
    }
}

/// Parses a Newznab / Torznab RSS XML feed into normalized [`Release`]s.
pub fn parse_rss_xml(
    xml: &str,
    indexer_name: &str,
    indexer_id: i64,
    default_protocol: &str,
) -> Result<Vec<Release>, PluginError> {
    let doc = read_answer(xml)?;
    let mut results = Vec::new();
    for body in doc.descendants().filter(|e| e.name.eq_ignore_ascii_case("item")) {
        let title = text(body, "title").unwrap_or_default();
        if title.is_empty() {
            continue;
        }
        let guid = text(body, "guid").unwrap_or_else(|| title.clone());
        let link = text(body, "link").filter(|s| !s.is_empty());
        let mut info_url = text(body, "comments").filter(|s| !s.is_empty());
        let pub_date_raw = text(body, "pubDate").filter(|s| !s.is_empty());
        let published_rfc3339 = pub_date_raw.as_deref().and_then(normalize_rfc2822_to_rfc3339).or(pub_date_raw);
        let size = text(body, "size").and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
        let ItemAttrs {
            size_bytes,
            mut download_url,
            mut magnet_url,
            seeders,
            leechers,
            peers: _,
            grabs,
            categories,
            external_ids,
            saw_torznab_attr,
            seed_goal,
        } = ItemAttrs::read(body, size);

        if let Some(l) = link {
            if l.starts_with("magnet:") {
                if magnet_url.is_none() {
                    magnet_url = Some(l);
                }
            } else if download_url.is_none() {
                download_url = Some(l);
            } else if info_url.is_none() {
                info_url = Some(l);
            }
        }
        if info_url.is_none() && (guid.starts_with("http://") || guid.starts_with("https://")) {
            info_url = Some(guid.clone());
        }

        let protocol = if saw_torznab_attr || magnet_url.is_some() || seeders.is_some() {
            "torrent".to_owned()
        } else {
            default_protocol.to_owned()
        };

        results.push(Release {
            title,
            guid,
            indexer: indexer_name.to_owned(),
            indexer_id,
            protocol,
            size_bytes: size_bytes.max(0),
            seeders,
            leechers,
            grabs,
            download_url,
            magnet_url,
            info_url,
            publish_date: published_rfc3339,
            categories,
            external_ids,
            seed_goal: seed_goal.given(),
            ..Default::default()
        });
    }

    Ok(results)
}

fn normalize_rfc2822_to_rfc3339(raw: &str) -> Option<String> {
    DateTime::parse_from_rfc2822(raw.trim()).ok().map(|dt| dt.to_utc().to_rfc3339())
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::*;

    #[derive(Deserialize)]
    struct RssCorpusCase {
        name: String,
        protocol: String,
        xml: String,
        #[serde(default)]
        expect_error: bool,
        #[serde(default)]
        expected: Vec<ExpectedRelease>,
    }

    #[derive(Deserialize)]
    struct ExpectedRelease {
        title: String,
        protocol: String,
        size_bytes: i64,
        seeders: Option<i64>,
        leechers: Option<i64>,
        categories: Vec<i64>,
        #[serde(default)]
        seed_goal: Option<palantarr_sdk::SeedGoal>,
        // Held to only where a case gives them (null included).
        #[serde(default, deserialize_with = "given")]
        grabs: Option<Option<i64>>,
        #[serde(default, deserialize_with = "given")]
        magnet_url: Option<Option<String>>,
        #[serde(default)]
        external_ids: Option<BTreeMap<String, String>>,
    }

    /// A field a case gives, even as null.
    fn given<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
        T::deserialize(d).map(Some)
    }

    #[test]
    fn parses_real_world_rss_xml_corpus() {
        let raw = include_str!("../tests/rss_corpus.json");
        let cases: Vec<RssCorpusCase> = serde_json::from_str(raw).expect("valid RSS corpus JSON");
        assert!(cases.len() >= 4);

        for case in cases {
            let res = parse_rss_xml(&case.xml, "TestIndexer", 1, &case.protocol);
            if case.expect_error {
                assert!(res.is_err(), "case `{}` expected error, got {res:?}", case.name);
                continue;
            }
            let got = res.unwrap_or_else(|e| panic!("case `{}` failed: {e}", case.name));
            assert_eq!(got.len(), case.expected.len(), "case `{}` count mismatch", case.name);
            for (g, w) in got.iter().zip(&case.expected) {
                assert_eq!(g.title, w.title, "case `{}` title", case.name);
                assert_eq!(g.protocol, w.protocol, "case `{}` protocol", case.name);
                assert_eq!(g.size_bytes, w.size_bytes, "case `{}` size_bytes", case.name);
                assert_eq!(g.seeders, w.seeders, "case `{}` seeders", case.name);
                assert_eq!(g.leechers, w.leechers, "case `{}` leechers", case.name);
                assert_eq!(g.categories, w.categories, "case `{}` categories", case.name);
                assert_eq!(g.seed_goal, w.seed_goal, "case `{}` seed_goal", case.name);
                if let Some(grabs) = w.grabs {
                    assert_eq!(g.grabs, grabs, "case `{}` grabs", case.name);
                }
                if let Some(magnet) = &w.magnet_url {
                    assert_eq!(&g.magnet_url, magnet, "case `{}` magnet_url", case.name);
                }
                if let Some(ids) = &w.external_ids {
                    assert_eq!(&g.external_ids, ids, "case `{}` external_ids", case.name);
                }
            }
        }
    }

    #[test]
    fn parses_caps_xml_and_errors() {
        let caps_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<caps>
  <server title="NZBGeek" />
  <searching><search available="yes" supportedParams="q"/></searching>
  <categories>
    <category id="2000" name="Movies"><subcat id="2040" name="HD"/></category>
  </categories>
</caps>"#;
        let caps = parse_caps_xml(caps_xml).unwrap();
        assert_eq!(caps.title.as_deref(), Some("NZBGeek"));
        assert_eq!(caps.categories, 2);
        assert!(caps.search_supported);

        let err_xml = r#"<?xml version="1.0"?><error code="100" description="Incorrect user credentials"/>"#;
        assert!(parse_caps_xml(err_xml).is_err());
    }
}
