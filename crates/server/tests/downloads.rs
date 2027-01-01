//! Permission-gated client media downloads & streaming `.zip` bundles end-to-end:
//! RBAC (`download_media`: granted to `admin`/`user`, denied to `guest`),
//! policy enforcement (fail-closed on age/content-restricted items),
//! single-file download + `Range` (`206 Partial Content`) passthrough,
//! streaming STORE-mode `.zip` bundle with CRC-32 verification and `?roles=...`
//! filtering, and custom-frontend scope enforcement (`X-Palantarr-Frontend`).

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use std::collections::HashMap;

use async_trait::async_trait;
use palantarr_sdk::{
    AssetRole, AssetsResponse, Item, Manifest, MediaAsset, MediaType, OfferedCapability, PolicyAnswer, PolicyQuery,
    runtime::{AssetBytes, Plugin, PluginError},
    service,
};
use serde_json::{Value, json};

const PRIMARY_PAYLOAD: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
const SUBTITLE_PAYLOAD: &[u8] = b"1\n00:00:01,000 --> 00:00:02,000\nHello world\n";
const ARTWORK_PAYLOAD: &[u8] = b"\xff\xd8\xff\xe0FAKEJPEG";
const ARTWORK_ALT_PAYLOAD: &[u8] = b"\xff\xd8\xff\xe0ALTJPEG2";
const META_PAYLOAD: &[u8] = br#"{"title":"Public Film","year":2026}"#;
const UTF8_FILENAME: &str = "Café — 千と千尋.mkv";

struct NoAssetsPlugin;

#[async_trait]
impl Plugin for NoAssetsPlugin {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "no-assets".into(),
            name: "No Assets".into(),
            version: "1.0.0".into(),
            media_types: vec![MediaType::new("movie", "Movies")],
            offers: vec![OfferedCapability::new(service::LOOKUP)],
            ..Default::default()
        }
    }
}

struct MediaVault;

#[async_trait]
impl Plugin for MediaVault {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "vault".into(),
            name: "Vault".into(),
            version: "1.0.0".into(),
            media_types: vec![MediaType::new("movie", "Movies")],
            offers: vec![OfferedCapability::new(service::LOOKUP), OfferedCapability::new(service::ASSETS)],
            ..Default::default()
        }
    }

    async fn item(&self, _media_type: &str, id: &str) -> Result<Option<Item>, PluginError> {
        let min_age = match id {
            "public-1" | "utf8-1" => Some(0),
            "adult-1" => Some(18),
            _ => return Ok(None),
        };
        Ok(Some(Item {
            id: id.into(),
            media_type: "movie".into(),
            title: id.into(),
            available: true,
            content_rating: palantarr_sdk::ContentRating::of(min_age.map(|a| format!("{a}+")), min_age),
            ..Default::default()
        }))
    }

    async fn assets(&self, _media_type: &str, item_id: &str) -> Result<AssetsResponse, PluginError> {
        if item_id == "utf8-1" {
            return Ok(AssetsResponse {
                assets: vec![
                    MediaAsset {
                        size_bytes: Some(PRIMARY_PAYLOAD.len() as u64),
                        ..MediaAsset::new("primary:utf8-1", AssetRole::Primary, UTF8_FILENAME, "video/x-matroska")
                    },
                    MediaAsset {
                        size_bytes: Some(ARTWORK_PAYLOAD.len() as u64),
                        ..MediaAsset::new("art:utf8-1:poster", AssetRole::Artwork, "poster.jpg", "image/jpeg")
                    },
                    MediaAsset {
                        size_bytes: Some(ARTWORK_ALT_PAYLOAD.len() as u64),
                        ..MediaAsset::new("art2:utf8-1:poster", AssetRole::Artwork, "poster.jpg", "image/jpeg")
                    },
                    // Listed, but its file can't be fetched.
                    MediaAsset::new("gone:utf8-1", AssetRole::Other, "Behind the Scenes.mkv", "video/x-matroska"),
                ],
            });
        }
        if item_id != "public-1" && item_id != "adult-1" {
            return Err(PluginError::BadRequest("unknown item".into()));
        }
        Ok(AssetsResponse {
            assets: vec![
                // Intentionally includes path-traversal segments to verify sanitization.
                MediaAsset {
                    size_bytes: Some(PRIMARY_PAYLOAD.len() as u64),
                    ..MediaAsset::new(
                        format!("primary:{item_id}"),
                        AssetRole::Primary,
                        "../../Public Film.mkv",
                        "video/x-matroska",
                    )
                },
                MediaAsset {
                    size_bytes: Some(SUBTITLE_PAYLOAD.len() as u64),
                    language: Some("en".into()),
                    ..MediaAsset::new(
                        format!("sub:{item_id}:en"),
                        AssetRole::Subtitle,
                        "Public Film.en.srt",
                        "application/x-subrip",
                    )
                },
                MediaAsset {
                    size_bytes: Some(ARTWORK_PAYLOAD.len() as u64),
                    ..MediaAsset::new(format!("art:{item_id}:poster"), AssetRole::Artwork, "poster.jpg", "image/jpeg")
                },
                MediaAsset {
                    size_bytes: Some(META_PAYLOAD.len() as u64),
                    ..MediaAsset::new(
                        format!("meta:{item_id}"),
                        AssetRole::Metadata,
                        "metadata.json",
                        "application/json",
                    )
                },
            ],
        })
    }

    async fn asset(&self, asset_id: &str, range: Option<&str>) -> Result<AssetBytes, PluginError> {
        if asset_id == "primary:utf8-1" {
            return Ok(AssetBytes {
                bytes: PRIMARY_PAYLOAD.to_vec(),
                content_type: "video/x-matroska".into(),
                filename: Some(UTF8_FILENAME.into()),
                total_size: Some(PRIMARY_PAYLOAD.len() as u64),
                content_range: None,
                etag: None,
            });
        }
        if asset_id.starts_with("art2:") {
            return Ok(AssetBytes {
                bytes: ARTWORK_ALT_PAYLOAD.to_vec(),
                content_type: "image/jpeg".into(),
                filename: Some("poster.jpg".into()),
                total_size: Some(ARTWORK_ALT_PAYLOAD.len() as u64),
                content_range: None,
                etag: None,
            });
        }
        if asset_id.starts_with("primary:") {
            if let Some(r) = range.and_then(|s| s.strip_prefix("bytes="))
                && let Some((start_s, end_s)) = r.split_once('-')
                && let (Ok(start), Ok(end)) = (start_s.parse::<usize>(), end_s.parse::<usize>())
                && start <= end
                && end < PRIMARY_PAYLOAD.len()
            {
                let slice = PRIMARY_PAYLOAD[start..=end].to_vec();
                return Ok(AssetBytes {
                    bytes: slice,
                    content_type: "video/x-matroska".into(),
                    filename: Some("../../Public Film.mkv".into()),
                    total_size: Some(PRIMARY_PAYLOAD.len() as u64),
                    content_range: Some(format!("bytes {start}-{end}/{}", PRIMARY_PAYLOAD.len())),
                    etag: Some("\"v1-primary\"".into()),
                });
            }
            return Ok(AssetBytes {
                bytes: PRIMARY_PAYLOAD.to_vec(),
                content_type: "video/x-matroska".into(),
                filename: Some("../../Public Film.mkv".into()),
                total_size: Some(PRIMARY_PAYLOAD.len() as u64),
                content_range: None,
                etag: Some("\"v1-primary\"".into()),
            });
        }
        if asset_id.starts_with("sub:") {
            return Ok(AssetBytes {
                bytes: SUBTITLE_PAYLOAD.to_vec(),
                content_type: "application/x-subrip".into(),
                filename: Some("Public Film.en.srt".into()),
                total_size: Some(SUBTITLE_PAYLOAD.len() as u64),
                content_range: None,
                etag: None,
            });
        }
        if asset_id.starts_with("art:") {
            return Ok(AssetBytes {
                bytes: ARTWORK_PAYLOAD.to_vec(),
                content_type: "image/jpeg".into(),
                filename: Some("poster.jpg".into()),
                total_size: Some(ARTWORK_PAYLOAD.len() as u64),
                content_range: None,
                etag: None,
            });
        }
        if asset_id.starts_with("meta:") {
            return Ok(AssetBytes {
                bytes: META_PAYLOAD.to_vec(),
                content_type: "application/json".into(),
                filename: Some("metadata.json".into()),
                total_size: Some(META_PAYLOAD.len() as u64),
                content_range: None,
                etag: None,
            });
        }
        Err(PluginError::BadRequest("unknown asset".into()))
    }
}

/// Blocks `min_age >= 18` for `bo@example.com`.
struct AgeGate;

#[async_trait]
impl Plugin for AgeGate {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "age-gate".into(),
            name: "Age Gate".into(),
            version: "1.0.0".into(),
            offers: vec![OfferedCapability::new(service::POLICY)],
            ..Default::default()
        }
    }

    async fn policy(&self, q: PolicyQuery) -> Result<PolicyAnswer, PluginError> {
        if q.user.id == "broken@example.com" {
            return Err(PluginError::Upstream("policy backend down".into()));
        }
        let hide = q.user.id == "bo@example.com";
        Ok(PolicyAnswer { allowed: q.items.into_iter().map(|it| !(hide && it.min_age().unwrap_or(0) >= 18)).collect() })
    }
}

/// Parses a STORE-mode ZIP archive with data descriptors (our streaming format),
/// verifying local headers, data descriptors, central directory, EOCD, and
/// IEEE CRC-32 for every entry. Returns `filename -> payload`.
fn parse_and_verify_zip(buf: &[u8]) -> HashMap<String, Vec<u8>> {
    let u16le = |off: usize| u16::from_le_bytes(buf[off..off + 2].try_into().unwrap());
    let u32le = |off: usize| u32::from_le_bytes(buf[off..off + 4].try_into().unwrap());

    // Locate EOCD (`0x06054b50`) at the end of the archive.
    assert!(buf.len() >= 22, "zip too short: {}", buf.len());
    let eocd_off = buf.len() - 22;
    assert_eq!(u32le(eocd_off), 0x0605_4b50, "missing EOCD signature");
    let total_entries = u16le(eocd_off + 10) as usize;
    let cd_size = u32le(eocd_off + 12) as usize;
    let cd_offset = u32le(eocd_off + 16) as usize;
    assert_eq!(cd_offset + cd_size, eocd_off, "central directory bounds mismatch");

    // Walk central directory and verify each entry against its local header + data descriptor.
    let mut entries = HashMap::new();
    let mut pos = cd_offset;
    for _ in 0..total_entries {
        assert_eq!(u32le(pos), 0x0201_4b50, "missing central directory signature");
        let flags = u16le(pos + 8);
        let method = u16le(pos + 10);
        let crc = u32le(pos + 16);
        let comp_size = u32le(pos + 20) as usize;
        let uncomp_size = u32le(pos + 24) as usize;
        let name_len = u16le(pos + 28) as usize;
        let extra_len = u16le(pos + 30) as usize;
        let comment_len = u16le(pos + 32) as usize;
        let local_off = u32le(pos + 42) as usize;

        assert_eq!(method, 0, "expected STORE compression method");
        assert_eq!(comp_size, uncomp_size, "STORE entry sizes must match");
        let name = std::str::from_utf8(&buf[pos + 46..pos + 46 + name_len]).unwrap().to_owned();
        pos += 46 + name_len + extra_len + comment_len;

        // Verify local file header.
        assert_eq!(u32le(local_off), 0x0403_4b50, "missing local file header");
        let l_name_len = u16le(local_off + 26) as usize;
        let l_extra_len = u16le(local_off + 28) as usize;
        let data_start = local_off + 30 + l_name_len + l_extra_len;
        let data = buf[data_start..data_start + comp_size].to_vec();

        // Data descriptor present when bit 3 is set.
        if flags & 0x0008 != 0 {
            let dd_off = data_start + comp_size;
            assert_eq!(u32le(dd_off), 0x0807_4b50, "missing data descriptor signature");
            assert_eq!(u32le(dd_off + 4), crc, "data descriptor CRC mismatch for {name}");
            assert_eq!(u32le(dd_off + 8) as usize, comp_size, "data descriptor size mismatch for {name}");
        }

        // Verify IEEE CRC-32 independently.
        assert_eq!(crc32_ieee(&data), crc, "CRC-32 mismatch for {name}");
        entries.insert(name, data);
    }
    assert_eq!(pos, eocd_off);
    entries
}

fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xedb8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

/// A server with the vault, a plugin without assets and the age gate; its
/// users ada (admin), bo (user), cy (a guest) and broken (the policy fails).
async fn downloads_server() -> (common::Server, reqwest::Client) {
    let server = common::Server::start(None, true).await;
    assert!(server.register(MediaVault, None).await.status().is_success());
    assert!(server.register(NoAssetsPlugin, None).await.status().is_success());
    assert!(server.register(AgeGate, None).await.status().is_success());

    let http = reqwest::Client::new();

    // Provision users: ada (admin), bo (user), cy (moved to guest), broken (policy fails).
    for who in ["ada@example.com", "bo@example.com", "cy@example.com", "broken@example.com"] {
        let r = http.get(format!("{}/api/v1/me", server.ui)).header("X-Auth-Request-Email", who).send().await.unwrap();
        assert_eq!(r.status(), 200);
    }
    let r = http
        .put(format!("{}/api/v1/users/cy@example.com", server.ui))
        .header("X-Auth-Request-Email", "ada@example.com")
        .json(&json!({ "group": "guest" }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    (server, http)
}

#[tokio::test]
async fn a_guest_may_not_download() {
    let (server, http) = downloads_server().await;

    // Guest is denied `download_media` on all three endpoints.
    for path in [
        "downloads/vault/movie/public-1/assets",
        "downloads/vault/movie/public-1/file/primary:public-1",
        "downloads/vault/movie/public-1/bundle",
    ] {
        let r = http
            .get(format!("{}/api/v1/{path}", server.ui))
            .header("X-Auth-Request-Email", "cy@example.com")
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 403, "guest should be denied on {path}");
    }
}

/// What `who` gets asking for `path`: its status.
async fn asked_as(server: &common::Server, http: &reqwest::Client, who: &str, path: &str) -> u16 {
    let r = http.get(format!("{}/api/{path}", server.ui)).header("X-Auth-Request-Email", who).send().await.unwrap();
    r.status().as_u16()
}

/// Puts bo in a new group that may browse and `permission`.
async fn bo_may_only(server: &common::Server, http: &reqwest::Client, permission: &str) {
    let admin = |r: reqwest::RequestBuilder| r.header("X-Auth-Request-Email", "ada@example.com").send();
    let group = json!({ "label": "Only", "permissions": ["browse", permission] });
    let made = admin(http.post(format!("{}/api/v1/groups", server.ui)).json(&group)).await.unwrap();
    assert_eq!(made.status(), 201);
    let made: Value = made.json().await.unwrap();
    let to = json!({ "group": made["id"] });
    let put = admin(http.put(format!("{}/api/v1/users/bo@example.com", server.ui)).json(&to)).await.unwrap();
    assert_eq!(put.status(), 200);
}

/// Item `public-1`'s routes to take a file away by.
const TAKING_AWAY: [&str; 5] = [
    "v1/downloads/vault/movie/public-1/file/primary:public-1",
    "v1/downloads/vault/movie/public-1/bundle",
    "media/v1/downloads/vault/movie/public-1/assets",
    "media/v1/downloads/vault/movie/public-1/file/primary:public-1",
    "media/v1/downloads/vault/movie/public-1/bundle",
];
/// And to keep it by, in the app.
const KEEPING: [&str; 2] =
    ["v1/downloads/vault/movie/public-1/keep", "v1/downloads/vault/movie/public-1/keep/primary:public-1"];

/// Whether bo is minted a viewer's grant for `public-1`, and it plays.
async fn bo_plays(server: &common::Server, http: &reqwest::Client) -> bool {
    assert_eq!(asked_as(server, http, "bo@example.com", "v1/downloads/vault/movie/public-1/assets").await, 200);
    let mint = format!("{}/api/v1/downloads/vault/movie/public-1/grant/primary:public-1", server.ui);
    let r = http.post(mint).header("X-Auth-Request-Email", "bo@example.com").send().await.unwrap();
    assert_eq!(r.status(), 200);
    let grant: Value = r.json().await.unwrap();
    let r = http.get(format!("{}{}", server.ui, grant["url"].as_str().unwrap())).send().await.unwrap();
    r.bytes().await.unwrap() == PRIMARY_PAYLOAD
}

#[tokio::test]
async fn keeping_offline_needs_no_download_permission() {
    let (server, http) = downloads_server().await;
    bo_may_only(&server, &http, "keep_offline").await;
    for path in KEEPING {
        assert_eq!(asked_as(&server, &http, "bo@example.com", path).await, 200, "{path}");
        assert_eq!(asked_as(&server, &http, "cy@example.com", path).await, 403, "a guest: {path}");
    }
    assert!(bo_plays(&server, &http).await, "what may be kept plays here too");
    // The policies hold for it as for a download.
    for path in ["v1/downloads/vault/movie/adult-1/keep", "v1/downloads/vault/movie/adult-1/keep/primary:adult-1"] {
        assert_eq!(asked_as(&server, &http, "bo@example.com", path).await, 403, "{path}");
    }
}

#[tokio::test]
async fn download_is_refused_to_one_who_may_only_keep() {
    let (server, http) = downloads_server().await;
    bo_may_only(&server, &http, "keep_offline").await;
    for path in TAKING_AWAY {
        assert_eq!(asked_as(&server, &http, "bo@example.com", path).await, 403, "{path}");
    }
}

#[tokio::test]
async fn keeping_is_refused_to_one_who_may_only_download() {
    let (server, http) = downloads_server().await;
    bo_may_only(&server, &http, "download_media").await;
    for path in KEEPING {
        assert_eq!(asked_as(&server, &http, "bo@example.com", path).await, 403, "{path}");
    }
    for path in TAKING_AWAY {
        assert_eq!(asked_as(&server, &http, "bo@example.com", path).await, 200, "{path}");
    }
    assert!(bo_plays(&server, &http).await);
}

#[tokio::test]
async fn a_policy_hides_an_item_from_every_download() {
    let (server, http) = downloads_server().await;

    // Policy enforcement: bo is blocked from `adult-1` on all three endpoints; ada is allowed.
    for path in [
        "downloads/vault/movie/adult-1/assets",
        "downloads/vault/movie/adult-1/file/primary:adult-1",
        "downloads/vault/movie/adult-1/bundle",
    ] {
        let r_bo = http
            .get(format!("{}/api/v1/{path}", server.ui))
            .header("X-Auth-Request-Email", "bo@example.com")
            .send()
            .await
            .unwrap();
        assert_eq!(r_bo.status(), 403, "policy-hidden item should be 403 for bo on {path}");

        let r_ada = http
            .get(format!("{}/api/v1/{path}", server.ui))
            .header("X-Auth-Request-Email", "ada@example.com")
            .send()
            .await
            .unwrap();
        assert_eq!(r_ada.status(), 200, "admin should be allowed on {path}");
    }
}

#[tokio::test]
async fn a_file_downloads_whole_or_by_range_under_its_own_name() {
    let (server, http) = downloads_server().await;

    // Asset listing for bo on `public-1`.
    let list_res = http
        .get(format!("{}/api/v1/downloads/vault/movie/public-1/assets", server.ui))
        .header("X-Auth-Request-Email", "bo@example.com")
        .send()
        .await
        .unwrap();
    assert_eq!(list_res.status(), 200);
    let list_json: Value = list_res.json().await.unwrap();
    assert_eq!(list_json["assets"].as_array().unwrap().len(), 4);

    // Single-file download: sanitized Content-Disposition, Accept-Ranges, ETag, exact bytes.
    let file_res = http
        .get(format!("{}/api/v1/downloads/vault/movie/public-1/file/primary:public-1", server.ui))
        .header("X-Auth-Request-Email", "bo@example.com")
        .send()
        .await
        .unwrap();
    assert_eq!(file_res.status(), 200);
    assert_eq!(file_res.headers().get("accept-ranges").unwrap().to_str().unwrap(), "bytes");
    assert_eq!(
        file_res.headers().get("content-disposition").unwrap().to_str().unwrap(),
        "attachment; filename=\"Public Film.mkv\""
    );
    assert_eq!(file_res.headers().get("etag").unwrap().to_str().unwrap(), "\"v1-primary\"");
    assert_eq!(file_res.bytes().await.unwrap().as_ref(), PRIMARY_PAYLOAD);

    // Byte-range passthrough -> 206 Partial Content.
    let range_res = http
        .get(format!("{}/api/v1/downloads/vault/movie/public-1/file/primary:public-1", server.ui))
        .header("X-Auth-Request-Email", "bo@example.com")
        .header("Range", "bytes=0-4")
        .send()
        .await
        .unwrap();
    assert_eq!(range_res.status(), 206);
    assert_eq!(
        range_res.headers().get("content-range").unwrap().to_str().unwrap(),
        format!("bytes 0-4/{}", PRIMARY_PAYLOAD.len())
    );
    assert_eq!(range_res.bytes().await.unwrap().as_ref(), &PRIMARY_PAYLOAD[0..=4]);
}

#[tokio::test]
async fn a_bundle_is_a_valid_zip_of_the_roles_asked_for() {
    let (server, http) = downloads_server().await;

    // Full `.zip` bundle download: valid ZIP structure, sanitized filenames, matching CRC-32.
    let zip_res = http
        .get(format!("{}/api/v1/downloads/vault/movie/public-1/bundle", server.ui))
        .header("X-Auth-Request-Email", "bo@example.com")
        .send()
        .await
        .unwrap();
    assert_eq!(zip_res.status(), 200);
    assert_eq!(zip_res.headers().get("content-type").unwrap().to_str().unwrap(), "application/zip");
    let zip_bytes = zip_res.bytes().await.unwrap();
    let entries = parse_and_verify_zip(&zip_bytes);
    assert_eq!(entries.len(), 4);
    assert_eq!(entries.get("Public Film.mkv").unwrap().as_slice(), PRIMARY_PAYLOAD);
    assert_eq!(entries.get("Public Film.en.srt").unwrap().as_slice(), SUBTITLE_PAYLOAD);
    assert_eq!(entries.get("poster.jpg").unwrap().as_slice(), ARTWORK_PAYLOAD);
    assert_eq!(entries.get("metadata.json").unwrap().as_slice(), META_PAYLOAD);

    // Filtered `.zip` bundle (`?roles=primary,subtitle`).
    let sub_zip_res = http
        .get(format!("{}/api/v1/downloads/vault/movie/public-1/bundle?roles=primary,subtitle", server.ui))
        .header("X-Auth-Request-Email", "bo@example.com")
        .send()
        .await
        .unwrap();
    assert_eq!(sub_zip_res.status(), 200);
    let sub_entries = parse_and_verify_zip(&sub_zip_res.bytes().await.unwrap());
    assert_eq!(sub_entries.len(), 2);
    assert!(sub_entries.contains_key("Public Film.mkv"));
    assert!(sub_entries.contains_key("Public Film.en.srt"));
}

#[tokio::test]
async fn a_frontend_lets_downloads_through_only_from_its_plugins() {
    let (server, http) = downloads_server().await;

    // Custom frontend scope: a frontend that doesn't include `vault` blocks downloads;
    // a frontend that includes `vault` allows them.
    let fe_other = http
        .post(format!("{}/api/v1/frontends", server.ui))
        .header("X-Auth-Request-Email", "ada@example.com")
        .json(&json!({
            "slug": "restricted-portal",
            "name": "Restricted",
            "views": [{ "plugin": "other", "view": "home" }]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(fe_other.status(), 201);

    let blocked = http
        .get(format!("{}/api/v1/downloads/vault/movie/public-1/assets", server.ui))
        .header("X-Auth-Request-Email", "bo@example.com")
        .header("X-Palantarr-Frontend", "restricted-portal")
        .send()
        .await
        .unwrap();
    assert_eq!(blocked.status(), 403);

    let fe_vault = http
        .post(format!("{}/api/v1/frontends", server.ui))
        .header("X-Auth-Request-Email", "ada@example.com")
        .json(&json!({
            "slug": "vault-portal",
            "name": "Vault Portal",
            "views": [{ "plugin": "vault", "view": "home" }]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(fe_vault.status(), 201);

    let allowed = http
        .get(format!("{}/api/v1/downloads/vault/movie/public-1/assets", server.ui))
        .header("X-Auth-Request-Email", "bo@example.com")
        .header("X-Palantarr-Frontend", "vault-portal")
        .send()
        .await
        .unwrap();
    assert_eq!(allowed.status(), 200);
}

#[tokio::test]
async fn non_ascii_and_duplicate_names_download_cleanly() {
    let (server, http) = downloads_server().await;

    // Non-ASCII UTF-8 filenames never 500: ASCII fallback + RFC 5987 filename*=UTF-8''...,
    // and duplicate entry names in `.zip` bundles are deduplicated cleanly.
    let utf8_file = http
        .get(format!("{}/api/v1/downloads/vault/movie/utf8-1/file/primary:utf8-1", server.ui))
        .header("X-Auth-Request-Email", "bo@example.com")
        .send()
        .await
        .unwrap();
    assert_eq!(utf8_file.status(), 200);
    let cd = utf8_file.headers().get("content-disposition").unwrap().to_str().unwrap();
    assert!(cd.contains("filename*=UTF-8''Caf%C3%A9"), "expected RFC 5987 UTF-8 header, got: {cd}");
    assert_eq!(utf8_file.bytes().await.unwrap().as_ref(), PRIMARY_PAYLOAD);

    let utf8_zip = http
        .get(format!("{}/api/v1/downloads/vault/movie/utf8-1/bundle", server.ui))
        .header("X-Auth-Request-Email", "bo@example.com")
        .send()
        .await
        .unwrap();
    assert_eq!(utf8_zip.status(), 200);
    let utf8_entries = parse_and_verify_zip(&utf8_zip.bytes().await.unwrap());
    // The file that couldn't be fetched is named in the bundle, not left out unsaid.
    assert_eq!(utf8_entries.len(), 4);
    let missing = String::from_utf8(utf8_entries["MISSING.txt"].clone()).unwrap();
    assert!(missing.contains("Behind the Scenes.mkv"), "{missing}");
    assert_eq!(utf8_entries.get(UTF8_FILENAME).unwrap().as_slice(), PRIMARY_PAYLOAD);
    assert_eq!(utf8_entries.get("poster.jpg").unwrap().as_slice(), ARTWORK_PAYLOAD);
    assert_eq!(utf8_entries.get("poster (2).jpg").unwrap().as_slice(), ARTWORK_ALT_PAYLOAD);
}

#[tokio::test]
async fn download_errors_say_what_failed_and_a_failing_policy_refuses() {
    let (server, http) = downloads_server().await;

    // Error paths: unknown asset -> 404, empty role filter -> 404, plugin without Capability::Assets -> 501,
    // and fail-closed policy error -> 403.
    let missing_asset = http
        .get(format!("{}/api/v1/downloads/vault/movie/public-1/file/does-not-exist", server.ui))
        .header("X-Auth-Request-Email", "bo@example.com")
        .send()
        .await
        .unwrap();
    assert_eq!(missing_asset.status(), 404);

    let empty_roles = http
        .get(format!("{}/api/v1/downloads/vault/movie/public-1/bundle?roles=other", server.ui))
        .header("X-Auth-Request-Email", "bo@example.com")
        .send()
        .await
        .unwrap();
    assert_eq!(empty_roles.status(), 404);

    let no_cap = http
        .get(format!("{}/api/v1/downloads/no-assets/movie/public-1/assets", server.ui))
        .header("X-Auth-Request-Email", "bo@example.com")
        .send()
        .await
        .unwrap();
    assert_eq!(no_cap.status(), 501);

    for path in [
        "downloads/vault/movie/public-1/assets",
        "downloads/vault/movie/public-1/file/primary:public-1",
        "downloads/vault/movie/public-1/bundle",
    ] {
        let fail_closed = http
            .get(format!("{}/api/v1/{path}", server.ui))
            .header("X-Auth-Request-Email", "broken@example.com")
            .send()
            .await
            .unwrap();
        assert_eq!(fail_closed.status(), 403, "policy failure must fail closed on {path}");
    }
}

#[tokio::test]
async fn ranges_of_one_file_check_and_list_it_once_while_nothing_changes() {
    let state = palantarr_server::api::AppState::new(
        palantarr_server::registry::Registry::new(),
        palantarr_store::Store::in_memory().await.unwrap(),
        None,
        true,
    )
    .with_login_secret(common::LOGIN_SECRET);
    let server = common::Server::serve(state.clone()).await;
    let (vault, gate) = (common::Answers::default(), common::Answers::default());
    assert!(server.register_watched(MediaVault, None, vault.clone()).await.status().is_success());
    assert!(server.register_watched(AgeGate, None, gate.clone()).await.status().is_success());
    let http = reqwest::Client::new();
    let asked = |answers: &common::Answers, path: &str| {
        answers.lock().unwrap().iter().filter(|(p, _)| p.starts_with(path)).count()
    };
    let range = |who: &'static str, item: &'static str, bytes: &'static str| {
        let req = http
            .get(format!("{}/api/v1/downloads/vault/movie/{item}/file/primary:{item}", server.ui))
            .header("X-Auth-Request-Email", who)
            .header("Range", bytes);
        async move { req.send().await.unwrap().status().as_u16() }
    };
    let counts = || {
        (
            asked(&vault, "/v1/capabilities/lookup"),
            asked(&vault, "/v1/assets/"),
            asked(&gate, "/v1/capabilities/policy"),
        )
    };

    for bytes in ["bytes=0-4", "bytes=5-9", "bytes=10-14"] {
        assert_eq!(range("bo@example.com", "public-1", bytes).await, 206);
    }
    assert_eq!(asked(&vault, "/v1/asset/"), 3, "each range is fetched");
    assert_eq!(counts(), (1, 1, 1), "checked and listed once");

    // Someone else: checked for them.
    assert_eq!(range("ada@example.com", "public-1", "bytes=0-4").await, 206);
    assert_eq!(counts(), (2, 2, 2));

    // A refusal is never kept.
    for _ in 0..2 {
        assert_eq!(range("bo@example.com", "adult-1", "bytes=0-4").await, 403);
    }
    assert_eq!(asked(&gate, "/v1/capabilities/policy"), 4);

    // The plugin or a policy changes, or a while passes: checked again.
    state.changed("vault");
    assert_eq!(range("bo@example.com", "public-1", "bytes=0-4").await, 206);
    assert_eq!(counts(), (5, 5, 5));
    state.changed("age-gate");
    assert_eq!(range("bo@example.com", "public-1", "bytes=0-4").await, 206);
    assert_eq!(counts(), (6, 6, 6));
    state.clock().advance(std::time::Duration::from_secs(60));
    assert_eq!(range("bo@example.com", "public-1", "bytes=0-4").await, 206);
    assert_eq!(counts(), (7, 7, 7));
}
