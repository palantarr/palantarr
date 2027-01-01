//! palantarr-plugin-coverartarchive-integration: albums' covers from the
//! Cover Art Archive (`https://coverartarchive.org`), by MusicBrainz release
//! or release group. No key.
//!
//! Offers `artwork`: for each music item whose `external_ids` has a
//! MusicBrainz release (else release group) id, a cover that's its own
//! `/v1/images` reference (`cover:release:<mbid>`,
//! `cover:release-group:<mbid>`), the archive not asked until it's shown;
//! then its front image streamed as the archive serves it, none when it has
//! no cover for that id.

use async_trait::async_trait;
use palantarr_sdk::{
    ArtworkMatch, ArtworkResolveRequest, ArtworkRole, CheckOutcome, Doc, ImageSize, Manifest, OfferedCapability,
    PluginCheck, Setting, SettingKind, http, image_ref,
    integration::{Artwork, Configured, Integration, Views},
    runtime::{self, ImageResponse, PluginError},
    service,
    uses::Use,
};
use palantarr_titles::{ids::is_uuid, media_type::MUSIC, scheme::MUSICBRAINZ_RELEASE};
use serde::Deserialize;

pub const ID: &str = "coverartarchive-integration";
const DEFAULT_URL: &str = "https://coverartarchive.org";
const DEFAULT_USER_AGENT: &str = "palantarr-coverartarchive-integration/0.1";
/// The `external_ids` scheme of a MusicBrainz release group's id: only this
/// plugin names it.
pub const MUSICBRAINZ_RELEASE_GROUP: &str = "musicbrainz_release_group";
/// What the archive files covers under, with the scheme naming each:
/// `cover:<kind>:<mbid>` is a cover's `/v1/images` reference, and
/// `/<kind>/<mbid>/front-<size>` the archive's front image.
const KINDS: [(&str, &str); 2] = [(MUSICBRAINZ_RELEASE, "release"), (MUSICBRAINZ_RELEASE_GROUP, "release-group")];
/// A release group the archive has a cover for, asked about by the upstream
/// check (Nirvana's "Nevermind").
const CHECKED_GROUP: &str = "1b022e01-4da6-387b-8658-8678046e4cef";

#[derive(Clone, Default)]
pub struct CoverArtArchive {
    http: http::Client,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub url: String,
    pub user_agent: String,
}

impl Default for Config {
    fn default() -> Self {
        Self { url: DEFAULT_URL.into(), user_agent: DEFAULT_USER_AGENT.into() }
    }
}

impl Config {
    pub fn now() -> Self {
        let s = runtime::settings();
        Self {
            url: s.text("url").unwrap_or(DEFAULT_URL).trim_end_matches('/').to_owned(),
            user_agent: s.text("userAgent").unwrap_or(DEFAULT_USER_AGENT).to_owned(),
        }
    }
}

fn settings() -> Vec<Setting> {
    vec![
        Setting::new("url", "Cover Art Archive URL", SettingKind::Url)
            .default_value(DEFAULT_URL)
            .describe("The Cover Art Archive"),
        Setting::new("userAgent", "User-Agent", SettingKind::Text)
            .default_value(DEFAULT_USER_AGENT)
            .describe("Generic User-Agent sent with Cover Art Archive requests"),
    ]
}

/// A release's covers, as the archive lists them.
#[derive(Debug, Deserialize)]
struct Listing {
    images: Vec<Image>,
    release: String,
}

#[derive(Debug, Deserialize)]
struct Image {
    front: bool,
}

/// `raw` as a MusicBrainz id: trimmed and lowercased, a UUID's shape.
pub fn mbid(raw: &str) -> Option<String> {
    let id = raw.trim().to_ascii_lowercase();
    is_uuid(&id).then_some(id)
}

/// The `/v1/images` reference of a `kind`'s cover by `raw`, if it's an id.
fn cover_ref(kind: &str, raw: &str) -> Option<String> {
    mbid(raw).map(|id| image_ref(format!("cover:{kind}:{id}")))
}

/// The archive's front image size nearest `size`.
fn front(size: ImageSize) -> &'static str {
    match size {
        ImageSize::Thumb => "front-250",
        ImageSize::Card => "front-500",
        ImageSize::Full => "front-1200",
    }
}

impl CoverArtArchive {
    /// A request to the archive at `path`, with the User-Agent.
    fn get(&self, c: &Config, path: &str) -> http::RequestBuilder {
        self.http.get(format!("{}{path}", c.url)).header("User-Agent", &c.user_agent)
    }
}

#[async_trait]
impl Views for CoverArtArchive {
    /// A release's or release group's front cover, for
    /// `cover:<kind>:<mbid>`, as the archive serves it; `None` when it has
    /// none, or for another reference.
    async fn image(&self, c: &Config, reference: &str, size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        // Only an id as cover_ref writes it: one reference for each cover.
        let Some((kind, id)) = reference
            .strip_prefix("cover:")
            .and_then(|r| r.split_once(':'))
            .filter(|(kind, id)| KINDS.iter().any(|(_, k)| k == kind) && mbid(id).as_deref() == Some(*id))
        else {
            return Ok(None);
        };
        let resp = self.get(c, &format!("/{kind}/{id}/{}", front(size))).send().await;
        ImageResponse::passed_on(resp.map_err(PluginError::upstream)?, "image/jpeg")
    }
}

#[async_trait]
impl Artwork for CoverArtArchive {
    /// A cover for each item with a MusicBrainz release id, else a release
    /// group's: its `/v1/images` reference, the archive not asked until
    /// it's shown.
    async fn artwork_resolve(&self, _c: &Config, req: ArtworkResolveRequest) -> Result<Vec<ArtworkMatch>, PluginError> {
        let [(release, r), (group, g)] = KINDS;
        let groups = req.covers(group, |id| cover_ref(g, id));
        let releases = req.covers(release, |id| cover_ref(r, id));
        Ok(releases.into_iter().zip(groups).map(|(r, g)| if r.roles.is_empty() { g } else { r }).collect())
    }
}

impl Configured for CoverArtArchive {
    type Config = Config;

    fn config() -> Result<Config, PluginError> {
        Ok(Config::now())
    }
}

#[async_trait]
impl Integration for CoverArtArchive {
    fn manifest(&self) -> Manifest {
        Manifest {
            uses: vec![Use::Metadata],
            offers: vec![OfferedCapability::new(service::ARTWORK).media_types(&[MUSIC])],
            artwork_roles: vec![ArtworkRole::Cover],
            artwork_schemes: KINDS.iter().map(|(scheme, _)| (*scheme).to_owned()).collect(),
            // The archive redirects a cover, and a release's listing, to
            // where the Internet Archive keeps them.
            allowed_hosts: vec!["coverartarchive.org".into(), "archive.org".into(), "*.archive.org".into()],
            settings: settings(),
            checks: vec![PluginCheck { id: "upstream".into(), label: "Cover Art Archive reachable".into() }],
            docs: vec![
                Doc::operating("Cover Art Archive", "Covers for music, by its MusicBrainz release."),
                Doc::administering(
                    "Cover Art Archive",
                    "Albums' covers by MusicBrainz release, from the Cover Art Archive.",
                ),
            ],
            ..Manifest::new(ID, "Cover Art Archive", env!("CARGO_PKG_VERSION"))
        }
    }

    palantarr_sdk::guides!();

    async fn check_upstream(&self, c: &Config) -> CheckOutcome {
        match http::probe(self.get(c, &format!("/release-group/{CHECKED_GROUP}")), "the Cover Art Archive", None).await
        {
            Err(failed) => failed,
            Ok(r) => match r.json::<Listing>() {
                Ok(l) => CheckOutcome::ok(format!(
                    "Cover Art Archive answered ({} of {} images a front cover, for {})",
                    l.images.iter().filter(|i| i.front).count(),
                    l.images.len(),
                    l.release
                )),
                Err(e) => CheckOutcome::failed(format!("unexpected Cover Art Archive answer: {e}")),
            },
        }
    }
}

palantarr_sdk::lacks!(CoverArtArchive: Datasets, Watching, Brokered, Assets, Requests, Arrivals, Jobs);

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(
    palantarr_sdk::integration::Integrated<CoverArtArchive>,
    palantarr_sdk::integration::Integrated::default()
);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use palantarr_sdk::ArtworkLookup;
    use palantarr_sdk::testing::{Answer, Upstream, artwork_lookup, resolved_covers};

    use super::*;

    const RELEASE: &str = "c771f7fc-9e62-4349-a2e3-ceaf7122bf5b";
    const GROUP: &str = "1b022e01-4da6-387b-8658-8678046e4cef";

    fn lookup(ids: &[(&str, &str)], roles: Vec<ArtworkRole>) -> ArtworkLookup {
        artwork_lookup(MUSIC, ids, roles)
    }

    /// Resolved with nowhere to ask: resolving asks nothing upstream.
    async fn covers(items: Vec<ArtworkLookup>) -> Vec<Option<String>> {
        let c = Config { url: "http://unused.example".into(), ..Config::default() };
        resolved_covers(&CoverArtArchive::default(), &c, items).await
    }

    #[test]
    fn manifest_and_docs_are_valid() {
        let p = CoverArtArchive::default();
        assert!(p.manifest().problems().is_empty(), "{:?}", p.manifest().problems());
        assert!(p.doc_file("README.md").is_some());
    }

    #[test]
    fn artwork_is_offered_for_music_by_release_and_release_group() {
        let m = CoverArtArchive::default().manifest();
        assert_eq!(m.offers[0].media_types, [MUSIC]);
        assert_eq!(m.artwork_roles, [ArtworkRole::Cover]);
        assert_eq!(m.artwork_schemes, ["musicbrainz_release", "musicbrainz_release_group"]);
    }

    #[test]
    fn an_mbid_is_trimmed_and_lowercased() {
        assert_eq!(mbid(RELEASE).as_deref(), Some(RELEASE));
        assert_eq!(mbid(" C771F7FC-9E62-4349-A2E3-CEAF7122BF5B ").as_deref(), Some(RELEASE));
        for not in ["", "c771f7fc9e624349a2e3ceaf7122bf5b", "../c771f7fc-9e62-4349-a2e3-ceaf7122bf5", "mbid-1"] {
            assert_eq!(mbid(not), None, "{not}");
        }
    }

    #[tokio::test]
    async fn artwork_answers_a_release_cover_else_its_groups_and_nothing_for_others() {
        let got = covers(vec![
            lookup(&[(MUSICBRAINZ_RELEASE, RELEASE), (MUSICBRAINZ_RELEASE_GROUP, GROUP)], vec![ArtworkRole::Cover]),
            lookup(&[(MUSICBRAINZ_RELEASE_GROUP, GROUP)], vec![]),
            lookup(&[(MUSICBRAINZ_RELEASE, "not-an-id"), (MUSICBRAINZ_RELEASE_GROUP, GROUP)], vec![]),
            lookup(&[(MUSICBRAINZ_RELEASE, &RELEASE.to_uppercase())], vec![]),
            lookup(&[("musicbrainz", RELEASE)], vec![ArtworkRole::Cover]),
            lookup(&[(MUSICBRAINZ_RELEASE, RELEASE)], vec![ArtworkRole::Backdrop]),
        ])
        .await;
        assert_eq!(
            got,
            [
                Some(format!("plugin-image:cover:release:{RELEASE}")),
                Some(format!("plugin-image:cover:release-group:{GROUP}")),
                Some(format!("plugin-image:cover:release-group:{GROUP}")),
                Some(format!("plugin-image:cover:release:{RELEASE}")),
                None,
                None,
            ]
        );
    }

    #[tokio::test]
    async fn a_cover_is_the_archives_front_image_streamed_as_it_comes() {
        let up = Upstream::start(|asked| {
            if asked.is("GET", &format!("/release/{RELEASE}/front-500")) {
                Answer::text("image/jpeg", b"jpg".to_vec()).with_header("cache-control", "max-age=60")
            } else if asked.is("GET", &format!("/release-group/{GROUP}/front-250")) {
                Answer::text("image/png", b"png".to_vec())
            } else {
                // As the archive answers a release it has no cover for.
                Answer::text("text/html; charset=utf-8", b"<p>No cover art found for release</p>".to_vec())
                    .with_status(404)
            }
        })
        .await;
        let c = Config { url: up.url().into(), ..Config::default() };
        let p = CoverArtArchive::default();
        let img = p.image(&c, &format!("cover:release:{RELEASE}"), ImageSize::Card).await.unwrap().unwrap();
        assert_eq!((img.content_type.as_str(), img.body.as_slice()), ("image/jpeg", b"jpg".as_slice()));
        assert_eq!(img.cache_control.as_deref(), Some("max-age=60"));
        assert_eq!(up.asked()[0].header("user-agent"), Some(DEFAULT_USER_AGENT));
        let thumb = p.image(&c, &format!("cover:release-group:{GROUP}"), ImageSize::Thumb).await.unwrap().unwrap();
        assert_eq!((thumb.content_type.as_str(), thumb.body.as_slice()), ("image/png", b"png".as_slice()));
        let missing = "cover:release:00000000-0000-0000-0000-000000000000";
        assert_eq!(p.image(&c, missing, ImageSize::Full).await.unwrap(), None, "none there");
        assert!(up.asked()[2].is("GET", "/release/00000000-0000-0000-0000-000000000000/front-1200"));
        for refused in [
            "cover:release:",
            "cover:release:not-an-id",
            &format!("cover:release:{}", RELEASE.to_uppercase()),
            &format!("cover:release:../{RELEASE}"),
            &format!("cover:artist:{RELEASE}"),
            &format!("cover:isbn:{RELEASE}"),
            RELEASE,
        ] {
            assert_eq!(p.image(&c, refused, ImageSize::Card).await.unwrap(), None, "{refused}");
        }
        assert_eq!(up.asked().len(), 3, "a reference not a cover's asks nothing");
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod upstream_corpus {
    use palantarr_corpus::Upstream;

    use super::*;

    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/upstream");

    #[tokio::test]
    async fn held_to_what_coverartarchive_answers() {
        let up = Upstream::start(DIR).await;
        let c = Config { url: up.url().into(), ..Config::default() };
        let p = CoverArtArchive::default();
        up.hold(async |case| palantarr_corpus::answered(&p, &c, case).await).await;
    }
}
