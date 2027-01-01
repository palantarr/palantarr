//! palantarr-plugin-openlibrary-integration: books' and audiobooks' covers
//! from Open Library (`https://covers.openlibrary.org`), by ISBN. No key.
//!
//! Offers `artwork`: for each item whose `external_ids` has a valid ISBN, a
//! cover that's its own `/v1/images` reference (`cover:isbn:<isbn>`), Open
//! Library not asked until it's shown; then streamed as Open Library serves
//! it, none when it has no cover for that ISBN.

use async_trait::async_trait;
use palantarr_sdk::integration::{Artwork, Configured, Integration, Views};
use palantarr_sdk::{
    ArtworkMatch, ArtworkResolveRequest, ArtworkRole, CheckOutcome, Doc, ImageSize, Manifest, OfferedCapability,
    PluginCheck, Setting, SettingKind, http, image_ref,
    runtime::{self, ImageResponse, PluginError},
    service,
};
use palantarr_titles::{
    media_type::{AUDIOBOOK, BOOK},
    scheme::ISBN,
};
use serde::Deserialize;

pub const ID: &str = "openlibrary-integration";
const DEFAULT_COVERS: &str = "https://covers.openlibrary.org";
const DEFAULT_USER_AGENT: &str = "palantarr-openlibrary-integration/0.1";
/// The `/v1/images` reference of an ISBN's cover: `cover:isbn:<isbn>`.
const COVER: &str = "cover:isbn:";
/// A cover Open Library has, asked about by the upstream check: by its id,
/// which Open Library answers without a redirect.
const CHECKED_COVER: u64 = 15_152_634;

#[derive(Clone, Default)]
pub struct OpenLibrary {
    http: http::Client,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub covers_url: String,
    pub user_agent: String,
}

impl Default for Config {
    fn default() -> Self {
        Self { covers_url: DEFAULT_COVERS.into(), user_agent: DEFAULT_USER_AGENT.into() }
    }
}

impl Config {
    pub fn now() -> Self {
        let s = runtime::settings();
        Self {
            covers_url: s.text("coversUrl").unwrap_or(DEFAULT_COVERS).trim_end_matches('/').to_owned(),
            user_agent: s.text("userAgent").unwrap_or(DEFAULT_USER_AGENT).to_owned(),
        }
    }
}

fn settings() -> Vec<Setting> {
    vec![
        Setting::new("coversUrl", "Open Library covers URL", SettingKind::Url)
            .default_value(DEFAULT_COVERS)
            .describe("Open Library's covers"),
        Setting::new("userAgent", "User-Agent", SettingKind::Text)
            .default_value(DEFAULT_USER_AGENT)
            .describe("Generic User-Agent sent with Open Library requests"),
    ]
}

/// A cover's details, as Open Library answers them.
#[derive(Debug, Deserialize)]
struct CoverDetails {
    id: u64,
}

/// `raw` as an ISBN: its hyphens and spaces dropped, a trailing `x` made
/// `X`; ten characters (nine digits and a digit or `X`) or thirteen digits,
/// whose check digit holds. `None` for anything else.
pub fn isbn(raw: &str) -> Option<String> {
    let normal: String = raw.chars().filter(|c| !matches!(c, '-' | ' ')).map(|c| c.to_ascii_uppercase()).collect();
    let last = normal.len().checked_sub(1)?;
    let digits: Vec<u32> = normal
        .chars()
        .enumerate()
        .map(|(i, c)| if c == 'X' && i == 9 && last == 9 { Some(10) } else { c.to_digit(10) })
        .collect::<Option<_>>()?;
    let holds = match digits.len() {
        10 => digits.iter().zip((1..=10).rev()).map(|(d, w)| d * w).sum::<u32>() % 11 == 0,
        13 => digits.iter().zip([1, 3].into_iter().cycle()).map(|(d, w)| d * w).sum::<u32>() % 10 == 0,
        _ => false,
    };
    holds.then_some(normal)
}

/// The `/v1/images` reference of `raw`'s cover, if it's an ISBN.
fn cover_ref(raw: &str) -> Option<String> {
    isbn(raw).map(|i| image_ref(format!("{COVER}{i}")))
}

impl OpenLibrary {
    /// A request to Open Library's covers at `path`, with the User-Agent.
    fn get(&self, c: &Config, path: &str) -> http::RequestBuilder {
        self.http.get(format!("{}{path}", c.covers_url)).header("User-Agent", &c.user_agent)
    }
}

#[async_trait]
impl Views for OpenLibrary {
    /// An ISBN's cover, for `cover:isbn:<isbn>`, as Open Library serves it;
    /// `None` when it has none, or for another reference.
    async fn image(&self, c: &Config, reference: &str, _size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        // Only an ISBN as cover_ref writes it: one reference for each cover.
        let Some(number) = reference.strip_prefix(COVER).filter(|i| isbn(i).as_deref() == Some(*i)) else {
            return Ok(None);
        };
        let resp = self.get(c, &format!("/b/isbn/{number}-L.jpg?default=false")).send().await;
        ImageResponse::passed_on(resp.map_err(PluginError::upstream)?, "image/jpeg")
    }
}

#[async_trait]
impl Artwork for OpenLibrary {
    /// A cover for each item with an ISBN: its `/v1/images` reference, Open
    /// Library not asked until it's shown.
    async fn artwork_resolve(&self, _c: &Config, req: ArtworkResolveRequest) -> Result<Vec<ArtworkMatch>, PluginError> {
        Ok(req.covers(ISBN, cover_ref))
    }
}

impl Configured for OpenLibrary {
    type Config = Config;

    fn config() -> Result<Config, PluginError> {
        Ok(Config::now())
    }
}

#[async_trait]
impl Integration for OpenLibrary {
    fn manifest(&self) -> Manifest {
        Manifest {
            uses: vec![palantarr_sdk::uses::Use::Metadata],
            offers: vec![OfferedCapability::new(service::ARTWORK).media_types(&[BOOK, AUDIOBOOK])],
            artwork_roles: vec![ArtworkRole::Cover],
            artwork_schemes: vec![ISBN.into()],
            // Open Library redirects a cover to where the Archive keeps it.
            allowed_hosts: vec!["covers.openlibrary.org".into(), "archive.org".into(), "*.archive.org".into()],
            settings: settings(),
            checks: vec![PluginCheck { id: "upstream".into(), label: "Open Library reachable".into() }],
            docs: vec![
                Doc::operating("Open Library", "Covers for books and audiobooks, by their ISBN."),
                Doc::administering("Open Library", "Books' and audiobooks' covers by ISBN, from Open Library."),
            ],
            ..Manifest::new(ID, "Open Library", env!("CARGO_PKG_VERSION"))
        }
    }

    palantarr_sdk::guides!();

    async fn check_upstream(&self, c: &Config) -> CheckOutcome {
        match http::probe(self.get(c, &format!("/b/id/{CHECKED_COVER}.json")), "Open Library", None).await {
            Err(failed) => failed,
            Ok(r) => match r.json::<CoverDetails>() {
                Ok(d) => CheckOutcome::ok(format!("Open Library answered (cover {})", d.id)),
                Err(e) => CheckOutcome::failed(format!("unexpected Open Library answer: {e}")),
            },
        }
    }
}

palantarr_sdk::lacks!(OpenLibrary: Datasets, Watching, Brokered, Assets, Requests, Arrivals, Jobs);

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(
    palantarr_sdk::integration::Integrated<OpenLibrary>,
    palantarr_sdk::integration::Integrated::default()
);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use palantarr_sdk::ArtworkLookup;
    use palantarr_sdk::testing::{Answer, Upstream, artwork_lookup, resolved_covers};

    use super::*;

    fn lookup(ids: &[(&str, &str)], roles: Vec<ArtworkRole>) -> ArtworkLookup {
        artwork_lookup(BOOK, ids, roles)
    }

    /// Resolved with nowhere to ask: resolving asks nothing upstream.
    async fn covers(items: Vec<ArtworkLookup>) -> Vec<Option<String>> {
        let c = Config { covers_url: "http://unused.example".into(), ..Config::default() };
        resolved_covers(&OpenLibrary::default(), &c, items).await
    }

    #[test]
    fn manifest_and_docs_are_valid() {
        let p = OpenLibrary::default();
        assert!(p.manifest().problems().is_empty(), "{:?}", p.manifest().problems());
        assert!(p.doc_file("README.md").is_some());
    }

    #[test]
    fn artwork_is_offered_for_books_and_audiobooks_by_isbn() {
        let m = OpenLibrary::default().manifest();
        assert_eq!(m.offers[0].media_types, [BOOK, AUDIOBOOK]);
        assert_eq!((m.artwork_roles, m.artwork_schemes), (vec![ArtworkRole::Cover], vec![ISBN.to_owned()]));
    }

    #[test]
    fn an_isbn_is_normalised_and_its_check_digit_held() {
        for (raw, normal) in [
            ("9780140328721", Some("9780140328721")),
            ("978-0-14-032872-1", Some("9780140328721")),
            ("978 0 14 032872 1", Some("9780140328721")),
            ("0-14-032872-6", Some("0140328726")),
            ("0-8044-2957-x", Some("080442957X")),
            ("080442957X", Some("080442957X")),
            ("9780140328722", None),
            ("0140328727", None),
            ("X804429570", None),
            ("978014032872X", None),
            ("97801403287", None),
            ("", None),
            ("isbn 9780140328721", None),
            ("９780140328721", None),
        ] {
            assert_eq!(isbn(raw).as_deref(), normal, "{raw}");
        }
    }

    #[tokio::test]
    async fn artwork_answers_a_cover_for_an_isbn_and_nothing_for_others() {
        let got = covers(vec![
            lookup(&[(ISBN, "9780140328721"), ("other", "1")], vec![ArtworkRole::Cover]),
            lookup(&[(ISBN, "978-0-14-032872-1")], vec![]),
            lookup(&[(ISBN, "0-14-032872-6")], vec![ArtworkRole::Cover]),
            lookup(&[(ISBN, "9780140328722")], vec![ArtworkRole::Cover]),
            lookup(&[("other", "9780140328721")], vec![ArtworkRole::Cover]),
            lookup(&[(ISBN, "9780140328721")], vec![ArtworkRole::Backdrop]),
        ])
        .await;
        assert_eq!(
            got,
            [
                Some("plugin-image:cover:isbn:9780140328721".to_owned()),
                Some("plugin-image:cover:isbn:9780140328721".to_owned()),
                Some("plugin-image:cover:isbn:0140328726".to_owned()),
                None,
                None,
                None,
            ]
        );
    }

    #[tokio::test]
    async fn a_cover_is_open_librarys_streamed_as_it_comes() {
        let up = Upstream::start(|asked| {
            let large = asked.query_value("default").as_deref() == Some("false");
            if asked.is("GET", "/b/isbn/9780140328721-L.jpg") && large {
                Answer::text("image/jpeg", b"jpg".to_vec()).with_header("cache-control", "max-age=60")
            } else {
                Answer::status(404)
            }
        })
        .await;
        let c = Config { covers_url: up.url().into(), ..Config::default() };
        let p = OpenLibrary::default();
        let img = p.image(&c, "cover:isbn:9780140328721", ImageSize::Card).await.unwrap().unwrap();
        assert_eq!((img.content_type.as_str(), img.body.as_slice()), ("image/jpeg", b"jpg".as_slice()));
        assert_eq!(img.cache_control.as_deref(), Some("max-age=60"));
        assert_eq!(up.asked()[0].header("user-agent"), Some(DEFAULT_USER_AGENT));
        assert_eq!(p.image(&c, "cover:isbn:0140328726", ImageSize::Card).await.unwrap(), None, "none there");
        for refused in [
            "cover:isbn:",
            "cover:isbn:9780140328722",
            "cover:isbn:978-0-14-032872-1",
            "cover:isbn:../9780140328721",
            "cover:olid:OL7353617M",
            "9780140328721",
        ] {
            assert_eq!(p.image(&c, refused, ImageSize::Card).await.unwrap(), None, "{refused}");
        }
        assert_eq!(up.asked().len(), 2, "a reference not an ISBN's cover asks nothing");
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod upstream_corpus {
    use palantarr_corpus::Upstream;

    use super::*;

    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/upstream");

    #[tokio::test]
    async fn held_to_what_openlibrary_answers() {
        // Who added a cover, and from where, is a person, and nothing the check reads.
        let up = Upstream::start(DIR).await.hiding(&["author", "ip"]);
        let c = Config { covers_url: up.url().into(), ..Config::default() };
        let p = OpenLibrary::default();
        up.hold(async |case| palantarr_corpus::answered(&p, &c, case).await).await;
    }
}
