//! End-to-end: cross-plugin `external_ids` merging, aliases,
//! parts, variants, richer request statuses, and the image proxy (without
//! duplication, `Capability::Artwork`, ordered artwork source resolution).

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use std::{collections::BTreeMap, sync::Arc};

use async_trait::async_trait;
use chrono::{TimeZone, Utc};
use palantarr_sdk::{
    ArtworkMatch, ArtworkResolveRequest, ArtworkRole, CalendarEntry, CalendarQuery, ContentRating, Fill, FillContent,
    FillContext, FillData, ImageSize, Item, ItemPart, LibraryQuery, ListItem, Manifest, MediaType, OfferedCapability,
    TitleAlias, Variant, image_ref,
    runtime::{self, ImageResponse, Plugin, PluginError},
    service,
};
use serde_json::{Value, json};

mod common;

/// A provider plugin (has `Request` capability), like a media manager/wrapper.
struct ProviderPlugin;

#[async_trait]
impl Plugin for ProviderPlugin {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "films-provider".into(),
            name: "Films Provider".into(),
            version: "1".into(),
            media_types: vec![MediaType::new("movie", "Movies").variant(Variant::new("4k", "4K UHD"))],
            offers: vec![
                OfferedCapability::new(service::LIBRARY),
                OfferedCapability::new(service::CALENDAR),
                OfferedCapability::new(service::REQUEST),
                // Its art comes with what it manages: after a media server's.
                OfferedCapability::new(service::ARTWORK).priority(10),
            ],
            artwork_roles: vec![ArtworkRole::Cover],
            artwork_schemes: vec!["filmref".into()],
            ..Default::default()
        }
    }

    async fn calendar(&self, _: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        let digital = CalendarEntry {
            id: "4031:digital".into(),
            media_type: "movie".into(),
            title: "Orbit Line".into(),
            label: "Digital release".into(),
            at: Utc.with_ymd_and_hms(2026, 12, 5, 0, 0, 0).unwrap(),
            all_day: true,
            external_ids: BTreeMap::from([("filmref".into(), "4031".into())]),
            ..Default::default()
        };
        // Its own art: kept before any source's.
        let physical = CalendarEntry {
            id: "4031:physical".into(),
            label: "Physical release".into(),
            image: Some(image_ref("4k/4031/poster")),
            ..digital.clone()
        };
        Ok(vec![digital, physical])
    }

    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        Ok(vec![
            Item {
                id: "4031".into(),
                media_type: "movie".into(),
                title: "Orbit Line".into(),
                subtitle: Some("1999".into()),
                image: Some(image_ref("4031/poster")),
                link: Some("https://provider.example/movie/4031".into()),
                available: false,
                external_ids: BTreeMap::from([("filmref".into(), "4031".into())]),
                aliases: vec![TitleAlias::new("オービットライン").lang("ja")],
                content_rating: ContentRating::of(Some("15".into()), Some(15)),
                variants: vec!["hd".into()],
                available_variants: vec!["hd".into()],
                files: vec![palantarr_sdk::ItemFile {
                    name: "Orbit Line (1999)/Orbit.Line.1999.1080p.mkv".into(),
                    variant: Some("hd".into()),
                    ..Default::default()
                }],
                parts: vec![ItemPart {
                    id: "disc-1".into(),
                    label: "Main Feature".into(),
                    kind: Some("disc".into()),
                    number: Some(1),
                    available: false,
                    released: None,
                    image: Some(image_ref("4031/disc-1")),
                    parts: vec![],
                    ..Default::default()
                }],
                ..Default::default()
            },
            // Second variant from the SAME plugin sharing `filmref:4031`: must NOT
            // be transitively collapsed into the first row when `media-server`
            // also carries `filmref:4031`.
            Item {
                id: "4k:4031".into(),
                media_type: "movie".into(),
                title: "Orbit Line".into(),
                subtitle: Some("1999 · 4k".into()),
                image: Some(image_ref("4k/4031/poster")),
                available: false,
                external_ids: BTreeMap::from([("filmref".into(), "4031".into())]),
                variants: vec!["4k".into()],
                ..Default::default()
            },
            Item {
                id: "999".into(),
                media_type: "movie".into(),
                title: "Provider Only".into(),
                image: Some(image_ref("999/poster")),
                available: true,
                external_ids: BTreeMap::from([("filmref".into(), "999".into())]),
                ..Default::default()
            },
        ])
    }

    async fn image(&self, reference: &str, size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        if reference == "bad-svg" {
            return Ok(Some(ImageResponse::new("image/svg+xml", b"<svg/>".to_vec())));
        }
        if let Some(ico) = reference.strip_prefix("favicon/") {
            return Ok(Some(ImageResponse::new(ico.replace('~', "/"), b"ICO".to_vec())));
        }
        Ok(Some(ImageResponse {
            content_type: "image/jpeg".into(),
            body: format!("provider:{reference}:{}", size.as_str()).into_bytes(),
            cache_control: Some("public, max-age=600".into()),
            etag: Some("\"prov-etag\"".into()),
        }))
    }

    async fn artwork_resolve(&self, req: ArtworkResolveRequest) -> Result<Vec<ArtworkMatch>, PluginError> {
        Ok(req
            .items
            .iter()
            .map(|l| {
                let mut roles = BTreeMap::new();
                if let Some(id) = l.external_ids.get("filmref") {
                    roles.insert(ArtworkRole::Cover, format!("{id}/poster"));
                }
                ArtworkMatch::from(roles)
            })
            .collect())
    }
}

/// A media-server plugin (no `Request` capability): wins default artwork order
/// and merges with `ProviderPlugin` on `filmref:4031`.
struct MediaServerPlugin;

#[async_trait]
impl Plugin for MediaServerPlugin {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "media-server".into(),
            name: "Media Server".into(),
            version: "1".into(),
            media_types: vec![MediaType::new("movie", "Movies").variant(Variant::new("hd", "1080p"))],
            offers: vec![OfferedCapability::new(service::LIBRARY), OfferedCapability::new(service::ARTWORK)],
            fills: vec![Fill {
                id: "recent".into(),
                slot: "home.widget".into(),
                label: "Recent".into(),
                order: 0,
                content: FillContent::List,
                ..Default::default()
            }],
            artwork_roles: vec![ArtworkRole::Cover, ArtworkRole::Backdrop],
            artwork_schemes: vec!["filmref".into(), "titleref".into()],
            ..Default::default()
        }
    }

    async fn fill(&self, id: &str, _: FillContext) -> Result<FillData, PluginError> {
        if id != "recent" {
            return Err(PluginError::BadRequest("unknown".into()));
        }
        Ok(FillData::List {
            items: vec![ListItem {
                title: "Orbit Line".into(),
                subtitle: Some("Movie · 1999".into()),
                image: Some(image_ref("ms-orbit/Primary")),
                link: None,
                at: None,
                item: None,
            }],
        })
    }

    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        Ok(vec![Item {
            id: "ms-orbit".into(),
            media_type: "movie".into(),
            title: "Orbit Line".into(),
            overview: Some("Welcome to the real world.".into()),
            content_rating: ContentRating::of(Some("12".into()), Some(12)),
            image: Some(image_ref("ms-orbit/Primary")),
            link: Some("https://server.example/watch/ms-orbit".into()),
            available: true,
            external_ids: BTreeMap::from([("filmref".into(), "4031".into()), ("titleref".into(), "t0040310".into())]),
            ..Default::default()
        }])
    }

    async fn image(&self, reference: &str, size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        Ok(Some(ImageResponse {
            content_type: "image/webp".into(),
            body: format!("server:{reference}:{}", size.as_str()).into_bytes(),
            cache_control: Some("private, max-age=1200".into()),
            etag: Some("\"srv-etag\"".into()),
        }))
    }

    async fn artwork_resolve(&self, req: ArtworkResolveRequest) -> Result<Vec<ArtworkMatch>, PluginError> {
        Ok(req
            .items
            .iter()
            .map(|l| {
                let mut roles = BTreeMap::new();
                if l.external_ids.get("filmref").map(String::as_str) == Some("4031") {
                    roles.insert(ArtworkRole::Cover, "ms-orbit/Primary".into());
                    roles.insert(ArtworkRole::Backdrop, "ms-orbit/Backdrop".into());
                }
                ArtworkMatch::from(roles)
            })
            .collect())
    }
}

/// A server with both plugins registered, and a client for it.
async fn merging_server() -> (common::Server, reqwest::Client) {
    let s = common::Server::start(None, false).await;
    let p1 = common::spawn(runtime::router(Arc::new(ProviderPlugin))).await;
    let p2 = common::spawn(runtime::router(Arc::new(MediaServerPlugin))).await;
    assert!(s.register_url(&p1, None).await.status().is_success());
    assert!(s.register_url(&p2, None).await.status().is_success());
    (s, reqwest::Client::new())
}

#[tokio::test]
async fn media_types_merge_variants_from_every_plugin() {
    let (s, http) = merging_server().await;

    // Media types merge variants from both plugins.
    let mts: Vec<Value> = http.get(format!("{}/api/v1/media-types", s.ui)).send().await.unwrap().json().await.unwrap();
    let movie = mts.iter().find(|m| m["id"] == "movie").unwrap();
    let variant_ids: Vec<&str> =
        movie["variants"].as_array().unwrap().iter().map(|v| v["id"].as_str().unwrap()).collect();
    assert!(variant_ids.contains(&"4k") && variant_ids.contains(&"hd"), "{variant_ids:?}");
}

#[tokio::test]
async fn the_library_merges_by_external_ids_and_resolves_ordered_artwork() {
    let (s, http) = merging_server().await;

    // Merged library deduplicates `filmref:4031` across the two distinct plugins
    // WITHOUT transitively collapsing `films-provider`'s second variant (`4k:4031`),
    // and default artwork order picks `media-server` (non-request) over `films-provider`.
    let lib: Value = http.get(format!("{}/api/v1/library/page", s.ui)).send().await.unwrap().json().await.unwrap();
    let items = lib["rows"].as_array().unwrap();
    assert_eq!(items.len(), 3, "expected 3 items (merged HD + uncollapsed 4K + Provider Only), got {items:?}");
    let orbit = items.iter().find(|i| i["title"] == "Orbit Line" && i["available"] == true).unwrap();
    assert_eq!(orbit["available"], true);
    assert_eq!(orbit["external_ids"]["filmref"], "4031");
    assert_eq!(orbit["external_ids"]["titleref"], "t0040310");
    assert_eq!(orbit["sources"].as_array().unwrap().len(), 2);
    assert_eq!(orbit["parts"].as_array().unwrap().len(), 1);
    // A part's image is served from the plugin that gave it.
    assert_eq!(orbit["parts"][0]["image"], "/api/v1/plugins/films-provider/images/4031/disc-1");
    assert_eq!(orbit["available_variants"], json!(["hd"]), "the variants on hand, from every source");
    assert_eq!(orbit["files"][0]["variant"], "hd", "files, from a source that has them");
    assert_eq!(orbit["image"], "/api/v1/plugins/media-server/images/ms-orbit/Primary");
    assert_eq!(orbit["artwork"]["backdrop"], "/api/v1/plugins/media-server/images/ms-orbit/Backdrop");
    // A rating is taken like any other value, never compared: the server
    // doesn't know what one means.
    assert_eq!(orbit["content_rating"], json!({"min_age": 12, "label": "12"}));

    let orbit_4k = items.iter().find(|i| i["id"] == "4k:4031").unwrap();
    assert!(orbit_4k.get("sources").is_none(), "same-plugin variant should remain standalone: {orbit_4k:?}");
    // Its own image goes before any source's cover; a source fills only
    // what it lacks (`media-server`'s backdrop, by `filmref:4031`).
    assert_eq!(orbit_4k["image"], "/api/v1/plugins/films-provider/images/4k/4031/poster");
    assert_eq!(orbit_4k["artwork"]["cover"], "/api/v1/plugins/films-provider/images/4k/4031/poster");
    assert_eq!(orbit_4k["artwork"]["backdrop"], "/api/v1/plugins/media-server/images/ms-orbit/Backdrop");

    // Provider-only item falls back to `films-provider`'s proxied image.
    let only = items.iter().find(|i| i["title"] == "Provider Only").unwrap();
    assert_eq!(only["image"], "/api/v1/plugins/films-provider/images/999/poster");

    // The summary counts deduplicated items (3 total, 2 available).
    let summary: Value =
        http.get(format!("{}/api/v1/library/summary", s.ui)).send().await.unwrap().json().await.unwrap();
    assert_eq!(summary["counts"][0]["total"], 3);
    assert_eq!(summary["counts"][0]["available"], 2);
}

#[tokio::test]
async fn the_library_page_searches_aliases_and_filters_by_any_source() {
    let (s, http) = merging_server().await;

    // Library page searches aliases, deduplicates plugin facets, and filters by any source plugin.
    let by_alias: Value = http
        .get(format!("{}/api/v1/library/page", s.ui))
        .query(&[("q", "オービットライン")])
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(by_alias["total"], 1);
    assert_eq!(by_alias["rows"][0]["title"], "Orbit Line");

    let by_provider: Value = http
        .get(format!("{}/api/v1/library/page", s.ui))
        .query(&[("plugins", "films-provider")])
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(by_provider["total"], 3);
    assert_eq!(by_provider["facets"]["plugins"]["films-provider"], 3);
    assert_eq!(by_provider["facets"]["plugins"]["media-server"], 1);
}

#[tokio::test]
async fn calendar_entries_and_fills_get_resolved_artwork() {
    let (s, http) = merging_server().await;

    // Calendar entries and declarative list fills also get artwork rewriting/enrichment.
    let cal: Value = http
        .get(format!("{}/api/v1/calendar?start=2026-12-01&end=2026-12-31", s.ui))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let entry = |id: &str| cal["entries"].as_array().unwrap().iter().find(|e| e["id"] == id).unwrap().clone();
    assert_eq!(entry("4031:digital")["image"], "/api/v1/plugins/media-server/images/ms-orbit/Primary");
    assert_eq!(entry("4031:physical")["image"], "/api/v1/plugins/films-provider/images/4k/4031/poster", "its own");

    let fill: Value =
        http.get(format!("{}/api/v1/fills/media-server/recent", s.ui)).send().await.unwrap().json().await.unwrap();
    assert_eq!(fill["items"][0]["image"], "/api/v1/plugins/media-server/images/ms-orbit/Primary");
}

#[tokio::test]
async fn the_image_proxy_passes_caching_through_and_refuses_unsafe_images() {
    let (s, http) = merging_server().await;

    // Image proxy streams bytes with size, Cache-Control, ETag, 304 Not Modified, nosniff,
    // rejects unsafe SVG/HTML types, and refuses path traversal.
    let img = http
        .get(format!("{}/api/v1/plugins/media-server/images/ms-orbit/Primary?size=thumb", s.ui))
        .send()
        .await
        .unwrap();
    assert_eq!(img.status(), 200);
    assert_eq!(img.headers().get("content-type").unwrap(), "image/webp");
    assert_eq!(img.headers().get("cache-control").unwrap(), "private, max-age=1200");
    assert_eq!(img.headers().get("etag").unwrap(), "\"srv-etag\"");
    assert_eq!(img.headers().get("x-content-type-options").unwrap(), "nosniff");
    // Opened on its own, an image runs nothing.
    assert_eq!(img.headers().get("content-security-policy").unwrap(), "default-src 'none'; sandbox");
    assert_eq!(img.text().await.unwrap(), "server:ms-orbit/Primary:thumb");

    // Behind login, so a shared cache never keeps it, whatever the plugin says.
    let public = http.get(format!("{}/api/v1/plugins/films-provider/images/4031/poster", s.ui)).send().await.unwrap();
    assert_eq!(public.headers().get("cache-control").unwrap(), "private, max-age=600");

    let not_mod = http
        .get(format!("{}/api/v1/plugins/media-server/images/ms-orbit/Primary?size=thumb", s.ui))
        .header("If-None-Match", "\"srv-etag\"")
        .send()
        .await
        .unwrap();
    assert_eq!(not_mod.status(), 304);
    assert_eq!(not_mod.headers().get("etag").unwrap(), "\"srv-etag\"");

    let svg = http.get(format!("{}/api/v1/plugins/films-provider/images/bad-svg", s.ui)).send().await.unwrap();
    assert_eq!(svg.status(), 502);
    // A favicon's .ico is a raster image, passed on under either of its names.
    for ico in ["image/x-icon", "image/vnd.microsoft.icon"] {
        let url = format!("{}/api/v1/plugins/films-provider/images/favicon/{}", s.ui, ico.replace('/', "~"));
        let got = http.get(url).send().await.unwrap();
        assert_eq!(got.status(), 200, "{ico}");
        assert_eq!(got.headers().get("content-type").unwrap(), ico);
    }

    let traversal = http.get(format!("{}/api/v1/plugins/films-provider/images/a/..%2Fb", s.ui)).send().await.unwrap();
    assert!(matches!(traversal.status().as_u16(), 400 | 404), "status={}", traversal.status());
}

#[tokio::test]
async fn reordering_artwork_sources_switches_covers_at_once() {
    let (s, http) = merging_server().await;

    // Admin reorders artwork sources (`films-provider` first, `media-server` disabled)
    // and library cover switches immediately.
    let sources: Vec<Value> =
        http.get(format!("{}/api/v1/providers/artwork", s.ui)).send().await.unwrap().json().await.unwrap();
    assert_eq!(sources[0]["plugin"], "media-server");
    assert_eq!(sources[1]["plugin"], "films-provider");

    let put = http
        .put(format!("{}/api/v1/providers/artwork", s.ui))
        .json(&json!([
            {"plugin": "films-provider", "enabled": true},
            {"plugin": "media-server", "enabled": false}
        ]))
        .send()
        .await
        .unwrap();
    assert!(put.status().is_success());

    // An entry with no art of its own takes the first source's.
    let cal: Value = http
        .get(format!("{}/api/v1/calendar?start=2026-12-01&end=2026-12-31", s.ui))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let digital = cal["entries"].as_array().unwrap().iter().find(|e| e["id"] == "4031:digital").unwrap();
    assert_eq!(digital["image"], "/api/v1/plugins/films-provider/images/4031/poster");
}

#[tokio::test]
async fn only_admins_may_reorder_providers() {
    let s = common::Server::start(None, true).await;
    let p = common::spawn(runtime::router(Arc::new(MediaServerPlugin))).await;
    assert!(s.register_url(&p, None).await.status().is_success());

    let http = reqwest::Client::new();
    // First user is admin; second is regular user.
    assert_eq!(
        http.get(format!("{}/api/v1/me", s.ui))
            .header("X-Auth-Request-Email", "ada@example.com")
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    assert_eq!(
        http.get(format!("{}/api/v1/me", s.ui))
            .header("X-Auth-Request-Email", "bo@example.com")
            .send()
            .await
            .unwrap()
            .status(),
        200
    );

    // Regular user can read artwork sources, but cannot change order.
    let list = http
        .get(format!("{}/api/v1/providers/artwork", s.ui))
        .header("X-Auth-Request-Email", "bo@example.com")
        .send()
        .await
        .unwrap();
    assert_eq!(list.status(), 200);

    let denied = http
        .put(format!("{}/api/v1/providers/artwork", s.ui))
        .header("X-Auth-Request-Email", "bo@example.com")
        .json(&json!([{"plugin": "media-server", "enabled": false}]))
        .send()
        .await
        .unwrap();
    assert_eq!(denied.status(), 403);

    // Admin succeeds.
    let allowed = http
        .put(format!("{}/api/v1/providers/artwork", s.ui))
        .header("X-Auth-Request-Email", "ada@example.com")
        .json(&json!([{"plugin": "media-server", "enabled": false}]))
        .send()
        .await
        .unwrap();
    assert_eq!(allowed.status(), 200);
}

/// An artwork source that takes its time, offering one role.
/// An artwork source that answers only once the other has been asked too.
struct SlowArtwork {
    id: &'static str,
    role: ArtworkRole,
    both_asked: Arc<tokio::sync::Barrier>,
}

#[async_trait]
impl Plugin for SlowArtwork {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: self.id.into(),
            name: self.id.into(),
            version: "1".into(),
            media_types: vec![MediaType::new("movie", "Movies")],
            offers: vec![OfferedCapability::new(service::LIBRARY), OfferedCapability::new(service::ARTWORK)],
            artwork_roles: vec![self.role],
            artwork_schemes: vec!["filmref".into()],
            ..Default::default()
        }
    }

    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        Ok(vec![Item {
            id: "1".into(),
            media_type: "movie".into(),
            title: "Slow Film".into(),
            external_ids: BTreeMap::from([("filmref".into(), "1".into())]),
            ..Default::default()
        }])
    }

    async fn artwork_resolve(&self, req: ArtworkResolveRequest) -> Result<Vec<ArtworkMatch>, PluginError> {
        let met = tokio::time::timeout(palantarr_sdk::testing::COMES_IN, self.both_asked.wait()).await;
        met.map_err(|_| PluginError::Upstream("asked alone: the other source wasn't asked meanwhile".into()))?;
        Ok(req.items.iter().map(|_| ArtworkMatch::from(BTreeMap::from([(self.role, "art".to_owned())]))).collect())
    }
}

#[tokio::test]
async fn artwork_sources_are_asked_at_once() {
    let s = common::Server::start(None, false).await;
    // Each answers only once both are asked: asked in turn, neither would.
    let both_asked = Arc::new(tokio::sync::Barrier::new(2));
    for (id, role) in [("slow-covers", ArtworkRole::Cover), ("slow-backdrops", ArtworkRole::Backdrop)] {
        let source = SlowArtwork { id, role, both_asked: both_asked.clone() };
        let p = common::spawn(runtime::router(Arc::new(source))).await;
        assert!(s.register_url(&p, None).await.status().is_success());
    }
    let lib: Value =
        reqwest::Client::new().get(format!("{}/api/v1/library/page", s.ui)).send().await.unwrap().json().await.unwrap();
    let item = &lib["rows"][0];
    assert!(item["artwork"]["cover"].is_string() && item["artwork"]["backdrop"].is_string(), "{lib}");
}

/// A library of one film, answered after `delay`, with a calendar entry.
struct Shelf {
    delay: std::time::Duration,
}

#[async_trait]
impl Plugin for Shelf {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "shelf".into(),
            name: "Shelf".into(),
            version: "1".into(),
            media_types: vec![MediaType::new("movie", "Movies")],
            offers: vec![OfferedCapability::new(service::LIBRARY), OfferedCapability::new(service::CALENDAR)],
            ..Default::default()
        }
    }

    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        tokio::time::sleep(self.delay).await;
        Ok(vec![Item {
            id: "1".into(),
            media_type: "movie".into(),
            title: "Shelved Film".into(),
            image: Some(image_ref("1/poster")),
            external_ids: BTreeMap::from([("filmref".into(), "1".into())]),
            ..Default::default()
        }])
    }

    async fn calendar(&self, _: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        Ok(vec![CalendarEntry {
            id: "1:digital".into(),
            media_type: "movie".into(),
            title: "Shelved Film".into(),
            label: "Digital release".into(),
            at: Utc.with_ymd_and_hms(2026, 12, 5, 0, 0, 0).unwrap(),
            all_day: true,
            external_ids: BTreeMap::from([("filmref".into(), "1".into())]),
            ..Default::default()
        }])
    }
}

/// An artwork source that fails, or answers after `delay`.
struct LateArtwork {
    delay: std::time::Duration,
    fails: bool,
}

#[async_trait]
impl Plugin for LateArtwork {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "late-art".into(),
            name: "Late art".into(),
            version: "1".into(),
            offers: vec![OfferedCapability::new(service::ARTWORK)],
            artwork_roles: vec![ArtworkRole::Cover],
            artwork_schemes: vec!["filmref".into()],
            ..Default::default()
        }
    }

    async fn artwork_resolve(&self, req: ArtworkResolveRequest) -> Result<Vec<ArtworkMatch>, PluginError> {
        tokio::time::sleep(self.delay).await;
        if self.fails {
            return Err(PluginError::Upstream("no art today".into()));
        }
        Ok(req.items.iter().map(|_| ArtworkMatch::from(BTreeMap::from([(ArtworkRole::Cover, "art".into())]))).collect())
    }
}

/// The plugins that failed in a merged view's answer.
fn failed(answer: &Value) -> Vec<&str> {
    answer["failures"].as_array().unwrap().iter().map(|f| f["plugin"].as_str().unwrap()).collect()
}

#[tokio::test]
async fn an_artwork_source_failing_is_reported_beside_the_results() {
    let s = common::Server::start(None, false).await;
    let none = std::time::Duration::ZERO;
    assert!(s.register(Shelf { delay: none }, None).await.status().is_success());
    assert!(s.register(LateArtwork { delay: none, fails: true }, None).await.status().is_success());
    let http = reqwest::Client::new();
    for view in ["library/page", "calendar?start=2026-12-01&end=2026-12-31"] {
        let got: Value = http.get(format!("{}/api/v1/{view}", s.ui)).send().await.unwrap().json().await.unwrap();
        assert_eq!(failed(&got), ["late-art"], "{view}: {got}");
        let shown = if view.starts_with("calendar") { &got["entries"][0] } else { &got["rows"][0] };
        assert_eq!(shown["title"], "Shelved Film", "{view}: its own image kept: {got}");
    }
}

#[tokio::test]
async fn a_merged_view_has_one_deadline() {
    use std::time::Duration;
    let state = palantarr_server::api::AppState::new(
        palantarr_server::registry::Registry::new(),
        palantarr_store::Store::in_memory().await.unwrap(),
        None,
        false,
    )
    .with_view_deadline(Duration::from_secs(5));
    let s = common::Server::serve(state).await;
    // Each within the deadline alone; together, past it.
    let delay = Duration::from_secs(3);
    assert!(s.register(Shelf { delay }, None).await.status().is_success());
    assert!(s.register(LateArtwork { delay, fails: false }, None).await.status().is_success());
    let lib: Value =
        reqwest::Client::new().get(format!("{}/api/v1/library/page", s.ui)).send().await.unwrap().json().await.unwrap();
    assert_eq!(lib["rows"][0]["title"], "Shelved Film", "{lib}");
    assert_eq!(failed(&lib), ["late-art"], "{lib}");
}

/// An artwork source taking art from a title's own files, asked `times`.
struct FromFiles {
    schemes: Vec<String>,
    times: Arc<std::sync::atomic::AtomicUsize>,
}

#[async_trait]
impl Plugin for FromFiles {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "from-files".into(),
            name: "From files".into(),
            version: "1".into(),
            offers: vec![OfferedCapability::new(service::ARTWORK)],
            artwork_roles: vec![ArtworkRole::Backdrop],
            artwork_schemes: self.schemes.clone(),
            artwork_from_files: true,
            ..Default::default()
        }
    }

    async fn artwork_resolve(&self, req: ArtworkResolveRequest) -> Result<Vec<ArtworkMatch>, PluginError> {
        self.times.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        assert!(
            req.items.iter().all(|l| l.item.is_none() && !l.external_ids.is_empty()),
            "a page names no title's files"
        );
        Ok(req.items.iter().map(|_| ArtworkMatch::default()).collect())
    }
}

#[tokio::test]
async fn a_page_never_has_art_taken_from_a_titles_files() {
    for (schemes, asked) in [(vec![], 0), (vec!["filmref".to_owned()], 1)] {
        let s = common::Server::start(None, false).await;
        let times = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        assert!(s.register(Shelf { delay: std::time::Duration::ZERO }, None).await.status().is_success());
        let source = FromFiles { schemes: schemes.clone(), times: times.clone() };
        assert!(s.register(source, None).await.status().is_success());
        let got = reqwest::Client::new().get(format!("{}/api/v1/library/page", s.ui)).send().await.unwrap();
        let got: Value = got.json().await.unwrap();
        assert_eq!(got["rows"][0]["title"], "Shelved Film", "{got}");
        assert_eq!(times.load(std::sync::atomic::Ordering::SeqCst), asked, "one naming {schemes:?}");
    }
}

/// An artwork source that also takes requests, but says to come first.
struct EagerSource;

#[async_trait]
impl Plugin for EagerSource {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "eager-source".into(),
            name: "Eager".into(),
            version: "1".into(),
            offers: vec![
                OfferedCapability::new(service::ARTWORK).priority(-1),
                OfferedCapability::new(service::REQUEST),
            ],
            ..Default::default()
        }
    }
}

/// An artwork source that doesn't, at the default place.
struct PlainSource;

#[async_trait]
impl Plugin for PlainSource {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "a-plain-source".into(),
            name: "Plain".into(),
            version: "1".into(),
            offers: vec![OfferedCapability::new(service::ARTWORK)],
            ..Default::default()
        }
    }
}

#[tokio::test]
async fn a_source_says_where_it_comes_in_the_default_order() {
    let s = common::Server::start(None, false).await;
    for router in [runtime::router(Arc::new(PlainSource)), runtime::router(Arc::new(EagerSource))] {
        let p = common::spawn(router).await;
        assert!(s.register_url(&p, None).await.status().is_success());
    }
    let sources: Vec<Value> = reqwest::Client::new()
        .get(format!("{}/api/v1/providers/artwork", s.ui))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let order: Vec<&str> = sources.iter().map(|v| v["plugin"].as_str().unwrap()).collect();
    // Its own place, not a guess from what else it does.
    assert_eq!(order, ["eager-source", "a-plain-source"]);
}

/// A copy of a manager (its own plugin id) holding one variant: its one
/// film tagged as `palantarr_sdk::variant` tags an instance's, on hand
/// where `owned`.
struct ManagerCopy {
    id: &'static str,
    variant: &'static str,
    owned: bool,
}

#[async_trait]
impl Plugin for ManagerCopy {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: self.id.into(),
            name: "Films".into(),
            version: "1".into(),
            media_types: vec![MediaType::new("movie", "Movies")],
            offers: vec![OfferedCapability::new(service::LIBRARY)],
            ..Default::default()
        }
    }

    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        let film = Item {
            id: "ref-603".into(),
            media_type: "movie".into(),
            title: "Orbit Line".into(),
            available: self.owned,
            external_ids: BTreeMap::from([("filmref".into(), "603".into())]),
            files: self.owned.then(|| palantarr_sdk::ItemFile::new("Orbit Line.mkv", None)).into_iter().collect(),
            ..Default::default()
        };
        Ok(vec![palantarr_sdk::variant::tagged(Some(self.variant), film)])
    }
}

#[tokio::test]
async fn two_copies_of_a_manager_with_different_variants_merge_into_one_item_with_both() {
    let s = common::Server::start(None, false).await;
    let copies = [
        ManagerCopy { id: "films", variant: "hd", owned: true },
        ManagerCopy { id: "films-4k", variant: "4k", owned: false },
    ];
    for copy in copies {
        let p = common::spawn(runtime::router(Arc::new(copy))).await;
        assert!(s.register_url(&p, None).await.status().is_success());
    }
    let lib: Value =
        reqwest::Client::new().get(format!("{}/api/v1/library/page", s.ui)).send().await.unwrap().json().await.unwrap();
    let items = lib["rows"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{items:?}");
    let mut variants: Vec<&str> = items[0]["variants"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    variants.sort_unstable();
    assert_eq!(variants, ["4k", "hd"]);
    assert_eq!(items[0]["available_variants"], json!(["hd"]), "only the copy on hand's");
    assert_eq!(items[0]["sources"].as_array().unwrap().len(), 2);
}

/// Two films and their art, but one film's lookup fails; counts what it's
/// asked for.
struct HalfArt {
    asked: Arc<std::sync::Mutex<Vec<String>>>,
}

#[async_trait]
impl Plugin for HalfArt {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "half-art".into(),
            name: "Half art".into(),
            version: "1".into(),
            media_types: vec![MediaType::new("movie", "Movies")],
            offers: vec![OfferedCapability::new(service::LIBRARY), OfferedCapability::new(service::ARTWORK)],
            artwork_roles: vec![ArtworkRole::Cover],
            artwork_schemes: vec!["filmref".into()],
            ..Default::default()
        }
    }

    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        Ok(["1", "2"]
            .map(|id| Item {
                id: id.into(),
                media_type: "movie".into(),
                title: format!("Film {id}"),
                external_ids: BTreeMap::from([("filmref".into(), id.into())]),
                ..Default::default()
            })
            .into())
    }

    async fn artwork_resolve(&self, req: ArtworkResolveRequest) -> Result<Vec<ArtworkMatch>, PluginError> {
        Ok(req
            .items
            .iter()
            .map(|i| {
                let id = i.external_ids["filmref"].clone();
                self.asked.lock().unwrap().push(id.clone());
                match id.as_str() {
                    "2" => ArtworkMatch::failed("lookup timed out"),
                    _ => ArtworkMatch::from(BTreeMap::from([(ArtworkRole::Cover, format!("{id}/cover"))])),
                }
            })
            .collect())
    }
}

#[tokio::test]
async fn one_items_failed_artwork_is_reported_and_the_others_resolve() {
    let s = common::Server::start(None, false).await;
    let asked = Arc::new(std::sync::Mutex::new(vec![]));
    assert!(s.register(HalfArt { asked: asked.clone() }, None).await.status().is_success());
    let http = reqwest::Client::new();
    let library = || async {
        http.get(format!("{}/api/v1/library/page", s.ui)).send().await.unwrap().json::<Value>().await.unwrap()
    };

    let lib = library().await;
    let cover = |title: &str| {
        lib["rows"].as_array().unwrap().iter().find(|i| i["title"] == title).unwrap()["artwork"]["cover"].clone()
    };
    assert!(cover("Film 1").as_str().is_some_and(|c| c.contains("1/cover")), "{lib}");
    assert!(cover("Film 2").is_null(), "{lib}");
    assert_eq!(failed(&lib), ["half-art"], "{lib}");
    assert!(lib["failures"][0]["error"].as_str().unwrap().contains("lookup timed out"), "{lib}");

    // The failed one isn't kept: asked again, alone.
    asked.lock().unwrap().clear();
    library().await;
    assert_eq!(*asked.lock().unwrap(), ["2"]);
}

/// A source with no art of its own, naming its items in a catalogue's scheme.
struct Artless;

#[async_trait]
impl Plugin for Artless {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "artless".into(),
            name: "Artless".into(),
            version: "1".into(),
            media_types: vec![MediaType::new("audiobook", "Audiobooks")],
            offers: vec![OfferedCapability::new(service::LIBRARY), OfferedCapability::new(service::SEARCH)],
            ..Default::default()
        }
    }

    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        Ok(vec![Item {
            id: "7".into(),
            media_type: "audiobook".into(),
            title: "A Recording".into(),
            external_ids: BTreeMap::from([("shelfref".into(), "a_recording".into())]),
            ..Default::default()
        }])
    }

    async fn search(&self, _: palantarr_sdk::SearchQuery) -> Result<Vec<palantarr_sdk::SearchResult>, PluginError> {
        let item = self.library(LibraryQuery::default()).await?.remove(0);
        Ok(vec![palantarr_sdk::SearchResult { item, in_library: false }])
    }
}

/// A catalogue offering covers for `shelfref`, served from its own images.
struct ShelfCatalogue;

#[async_trait]
impl Plugin for ShelfCatalogue {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "shelf-catalogue".into(),
            name: "Shelf catalogue".into(),
            version: "1".into(),
            offers: vec![OfferedCapability::new(service::ARTWORK)],
            artwork_roles: vec![ArtworkRole::Cover],
            artwork_schemes: vec!["shelfref".into()],
            ..Default::default()
        }
    }

    async fn artwork_resolve(&self, req: ArtworkResolveRequest) -> Result<Vec<ArtworkMatch>, PluginError> {
        Ok(req
            .items
            .iter()
            .map(|l| match l.external_ids.get("shelfref") {
                Some(id) => ArtworkMatch::from(BTreeMap::from([(ArtworkRole::Cover, image_ref(format!("item/{id}")))])),
                None => ArtworkMatch::default(),
            })
            .collect())
    }

    async fn image(&self, reference: &str, _: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        Ok(Some(ImageResponse::new("image/jpeg", format!("cover:{reference}").into_bytes())))
    }
}

#[tokio::test]
async fn an_item_without_art_takes_its_cover_from_the_catalogue_its_ids_name() {
    let s = common::Server::start(None, false).await;
    assert!(s.register(Artless, None).await.status().is_success());
    assert!(s.register(ShelfCatalogue, None).await.status().is_success());
    let http = reqwest::Client::new();
    let get = |path: &str| http.get(format!("{}{path}", s.ui)).send();

    let cover = "/api/v1/plugins/shelf-catalogue/images/item/a_recording";
    let lib: Value = get("/api/v1/library/page").await.unwrap().json().await.unwrap();
    assert_eq!(lib["rows"][0]["image"], cover, "{lib}");
    assert_eq!(lib["rows"][0]["artwork"]["cover"], cover, "{lib}");
    let found: Value = get("/api/v1/search?q=recording").await.unwrap().json().await.unwrap();
    assert!(found.to_string().contains(cover), "{found}");

    let served = get(cover).await.unwrap();
    assert_eq!(served.headers()["content-type"], "image/jpeg");
    assert_eq!(served.bytes().await.unwrap(), "cover:item/a_recording".as_bytes());
}

/// A keeper of audiobooks that writes their art beside them, so reads a
/// source's images.
fn keeper() -> common::Fixed {
    common::Fixed(Manifest {
        id: "keeper".into(),
        name: "Keeper".into(),
        version: "1".into(),
        needs: vec![palantarr_sdk::NeededCapability::new(service::ARTWORK).media_type("audiobook")],
        ..Default::default()
    })
}

#[tokio::test]
async fn a_plugin_reads_an_artwork_sources_image_through_the_server() {
    let s = common::Server::start(None, false).await;
    assert!(s.register(ShelfCatalogue, None).await.status().is_success());
    assert!(s.register(Artless, None).await.status().is_success());
    let keeper = runtime::bind().await.unwrap().serve(keeper(), &s.plugins, None);
    keeper.host.register().await.unwrap();
    let read = |plugin: &'static str| keeper.host.plugin_image(plugin, "item/a_recording", Some("audiobook"));

    // Only once an admin approves its need of artwork.
    let refused = read("shelf-catalogue").await.err().unwrap();
    assert!(matches!(refused, runtime::HostError::PermissionDenied { .. }), "{refused}");
    s.approve("keeper", service::ARTWORK).await;

    let image = read("shelf-catalogue").await.unwrap();
    assert_eq!(image.content_type, "image/jpeg");
    assert_eq!(image.bytes, b"cover:item/a_recording");

    // Only of a plugin serving artwork.
    assert!(read("artless").await.is_err(), "not an artwork source");
    assert!(keeper.host.plugin_image("shelf-catalogue", "../x", Some("audiobook")).await.is_err());
    // Only for the media types its need names.
    assert!(keeper.host.plugin_image("shelf-catalogue", "item/a_recording", Some("movie")).await.is_err());
    keeper.stop();
}

/// A plugin listing films to discover, whose covers say what was asked.
struct Lister;

#[async_trait]
impl Plugin for Lister {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "lister".into(),
            name: "Lister".into(),
            version: "1".into(),
            offers: vec![OfferedCapability::new(service::DISCOVER).media_type("movie")],
            ..Default::default()
        }
    }

    async fn image(&self, reference: &str, size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        if reference == "gone" {
            return Ok(None);
        }
        let mut image = ImageResponse::new("image/jpeg", format!("{reference}:{}", size.as_str()).into_bytes());
        image.cache_control = Some("public, max-age=60".into());
        image.etag = Some("\"e1\"".into());
        Ok(Some(image))
    }
}

#[tokio::test]
async fn a_plugin_passes_on_the_images_of_a_capability_it_needs_with_their_caching() {
    let s = common::Server::start(None, false).await;
    assert!(s.register(Lister, None).await.status().is_success());
    assert!(s.register(ShelfCatalogue, None).await.status().is_success());
    let lists = common::Fixed(Manifest {
        id: "lists".into(),
        name: "Lists".into(),
        version: "1".into(),
        needs: vec![palantarr_sdk::NeededCapability::new(service::DISCOVER)],
        ..Default::default()
    });
    let lists = runtime::bind().await.unwrap().serve(lists, &s.plugins, None);
    lists.host.register().await.unwrap();
    let read = |capability: &str, plugin: &str, media_type: Option<&str>, reference: &str| {
        let image = palantarr_sdk::relay::Relayed::new(capability, media_type, plugin, reference);
        let host = lists.host.clone();
        async move { host.relayed_image(&image, ImageSize::Card).await }
    };

    // Only once an admin approves its need of the capability.
    let refused = read(service::DISCOVER, "lister", Some("movie"), "poster/1").await.err().unwrap();
    assert!(matches!(refused, runtime::HostError::PermissionDenied { .. }), "{refused}");
    s.approve("lists", service::DISCOVER).await;

    let image = read(service::DISCOVER, "lister", Some("movie"), "poster/1").await.unwrap().unwrap();
    assert_eq!(image.content_type, "image/jpeg");
    assert_eq!(image.body, b"poster/1:card", "at the size asked");
    assert_eq!(image.cache_control.as_deref(), Some("public, max-age=60"));
    assert_eq!(image.etag.as_deref(), Some("\"e1\""));
    assert!(read(service::DISCOVER, "lister", Some("movie"), "gone").await.unwrap().is_none());

    // Only of a plugin serving that capability, for the media type, and
    // only a capability it was approved for.
    assert!(read(service::DISCOVER, "shelf-catalogue", None, "item/a_recording").await.is_err(), "lists no discover");
    assert!(read(service::DISCOVER, "lister", Some("book"), "poster/1").await.is_err(), "lists no books");
    assert!(read(service::ARTWORK, "shelf-catalogue", None, "item/a_recording").await.is_err(), "no need of artwork");
    lists.stop();
}
