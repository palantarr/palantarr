//! Tile icons, served as this plugin's own images: a screen in a frame
//! shows only its own plugin's images (or inline `data:` ones), so the
//! board hands out a tile's icon on the web as one of its own, named by the
//! tile, never by its address (`GET /v1/images/icon/...`). Asked for, the
//! tile is looked up as the caller sees it and its icon fetched: a manual
//! tile's, which an admin saved, wherever their services live but this
//! machine; a provider's, from the public internet only. Images only and
//! small, their `Cache-Control` and `ETag` passed on and nothing kept. A
//! provider's own image is relayed from the plugin that gave the tile.

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use palantarr_sdk::{
    IMAGE_TYPES, http,
    outbound::{self, Reach},
    relay::Relayed,
    runtime::{ImageResponse, PluginError},
    service,
};

/// The first segment of a tile's icon fetched from where it lives.
const ICON: &str = "icon";
/// The next: a manual tile's, or a provider plugin's.
const MANUAL: &str = "manual";
const PROVIDED: &str = "plugin";
/// The most of an icon passed on: an icon, not a poster.
pub const ICON_MAX_BYTES: u64 = 1024 * 1024;

/// The tile an icon reference names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tile {
    /// A manual tile, by its id.
    Manual(String),
    /// A tile `plugin` gave in its `dashboard.tiles` answer, by its id.
    Provided { plugin: String, id: String },
}

impl Tile {
    /// The tile `reference` (one of this plugin's images) names, if it
    /// names one.
    pub fn named(reference: &str) -> Option<Self> {
        let parts: Vec<&str> = reference.trim_start_matches('/').split('/').collect();
        let id =
            |encoded: &str| String::from_utf8(URL_SAFE_NO_PAD.decode(encoded).ok()?).ok().filter(|id| !id.is_empty());
        match parts.as_slice() {
            [ICON, MANUAL, tile, _version] => Some(Tile::Manual(id(tile)?)),
            [ICON, PROVIDED, plugin, tile, _version] if !plugin.is_empty() => {
                Some(Tile::Provided { plugin: (*plugin).to_owned(), id: id(tile)? })
            }
            _ => None,
        }
    }

    /// This plugin's image reference for the tile's `icon`: versioned by
    /// the icon's address, so an icon changed is a new image to a browser.
    fn reference(&self, icon: &str) -> String {
        let version =
            icon.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
        let tile = match self {
            Tile::Manual(id) => format!("{MANUAL}/{}", URL_SAFE_NO_PAD.encode(id)),
            Tile::Provided { plugin, id } => format!("{PROVIDED}/{plugin}/{}", URL_SAFE_NO_PAD.encode(id)),
        };
        format!("{ICON}/{tile}/{version:016x}")
    }
}

/// How a tile's icon is fetched, by whose word its address is.
#[derive(Clone)]
pub struct Fetchers {
    /// A manual tile's: an admin saved it, so wherever their services live,
    /// but never this machine or a link-local (metadata) address, however
    /// its name resolves ([`Reach::Network`]).
    pub(crate) saved: http::Client,
    /// A provider's: what a plugin read from elsewhere, so the public
    /// internet only.
    pub(crate) provided: http::Client,
}

impl Default for Fetchers {
    fn default() -> Self {
        Fetchers {
            saved: http::Client::builder().reach(Reach::Network).build(),
            provided: http::Client::builder().reach(Reach::Public).build(),
        }
    }
}

impl Fetchers {
    /// `tile`'s icon at `url`, as far as whoever gave it may reach: none
    /// when it isn't there; refused when it's no image passed on, or too big.
    pub async fn fetch(&self, tile: &Tile, url: &str) -> Result<Option<ImageResponse>, PluginError> {
        let client = match tile {
            Tile::Manual(_) => &self.saved,
            Tile::Provided { .. } => &self.provided,
        };
        let resp = client
            .get(url)
            .header("accept", IMAGE_TYPES.join(", "))
            .timeout(http::PROBE_TIMEOUT)
            .max_bytes(ICON_MAX_BYTES)
            .send()
            .await
            .map_err(|e| PluginError::Upstream(format!("icon: {e}")))?;
        let Some(icon) = ImageResponse::passed_on(resp, "")? else {
            return Ok(None);
        };
        let essence = icon.content_type.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
        if !IMAGE_TYPES.contains(&essence.as_str()) {
            return Err(PluginError::Upstream(format!("icon: not an image passed on ({essence:?})")));
        }
        Ok(Some(ImageResponse { content_type: essence, ..icon }))
    }
}

/// The icon of the tile `id`, as the board hands it to a browser, given by
/// `from` (the plugin whose `dashboard.tiles` answer it was in; none for a
/// manual tile): an inline `data:image/` as it is; an `http(s)` URL as one
/// of this plugin's images, named by the tile; a provider's own image
/// relayed through this plugin; anything else, none.
pub fn served(icon: &str, id: &str, from: Option<&str>) -> Option<String> {
    let icon = icon.trim();
    if is_inline(icon) {
        return Some(icon.to_owned());
    }
    if outbound::http_scheme(icon).is_some() {
        let tile = match from {
            Some(plugin) => Tile::Provided { plugin: plugin.to_owned(), id: id.to_owned() },
            None => Tile::Manual(id.to_owned()),
        };
        return Some(http::image_path(crate::ID, &tile.reference(icon)));
    }
    let plugin = from?;
    palantarr_sdk::parse_image_ref(icon)
        .map(|_| Relayed::image(crate::ID, service::DASHBOARD_TILES, None, plugin, icon))
}

/// Whether `icon` is an image given inline.
pub fn is_inline(icon: &str) -> bool {
    icon.get(..11).is_some_and(|p| p.eq_ignore_ascii_case("data:image/"))
}

/// Why `icon`, as an admin gives it for a manual tile, can't be shown;
/// none when it can: inline, or on the web anywhere but this machine.
pub fn refused(icon: &str) -> Option<String> {
    if is_inline(icon) {
        return None;
    }
    outbound::check_network_url(icon)
        .err()
        .map(|why| format!("tile icon must be a data:image/ or a web address beyond this machine: {why}"))
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::{
        BrokerAnswer, BrokerResponse, ImageSize,
        http::Method,
        runtime::{Expect, Plugin as _},
        testing::{Answer, FakeServer, Serving, Upstream},
    };
    use serde_json::json;

    use super::*;
    use crate::{BoardConfig, CONFIG_COLLECTION, CONFIG_KEY, Dashboard, ManualTile};

    /// A client reaching the test's own upstream, on this machine.
    fn local() -> http::Client {
        http::Client::builder().reach(Reach::Upstream).build()
    }

    /// A board whose icons are fetched from this machine: where a test's
    /// upstream stands in for a service on the admin's network.
    fn reaching_here() -> Dashboard {
        Dashboard { icons: Fetchers { saved: local(), provided: local() }, ..Dashboard::default() }
    }

    /// The reference a board hands out for tile `id`'s `icon`, under this plugin.
    fn handed_out(icon: &str, id: &str, from: Option<&str>) -> String {
        let served = served(icon, id, from).unwrap();
        served.strip_prefix("/api/v1/plugins/dashboard/images/").unwrap().to_owned()
    }

    /// What `plugin` answers its image `reference`, asked by someone with
    /// `permissions` (no one, for none).
    async fn asked(plugin: &Serving, reference: &str, permissions: Option<&str>) -> http::Response {
        plugin.call(Method::Get, &format!("/v1/images/{reference}"), permissions, None).await
    }

    /// `tiles`, saved as the admin's manual tiles.
    async fn saved(server: &FakeServer, tiles: Vec<ManualTile>) {
        let cfg = BoardConfig { tiles, ..BoardConfig::default() };
        server.host().store().put(CONFIG_COLLECTION, CONFIG_KEY, &cfg, Expect::Any).await.unwrap().unwrap();
    }

    fn manual(id: &str, icon: &str) -> ManualTile {
        ManualTile { id: id.into(), group: "g".into(), name: id.into(), icon: Some(icon.into()), ..Default::default() }
    }

    #[test]
    fn a_tiles_icon_on_the_web_is_handed_out_by_the_tile_not_its_address() {
        let got = handed_out("https://icons.example/a b.png?v=2", "nas", None);
        assert!(got.starts_with("icon/manual/"), "{got}");
        assert!(!got.contains("aWNvbnMuZXhhbXBsZ"), "no address in it: {got}");
        assert_eq!(Tile::named(&got), Some(Tile::Manual("nas".into())));
        let provided = handed_out("https://icons.example/a.png", "web 1", Some("rack"));
        assert_eq!(Tile::named(&provided), Some(Tile::Provided { plugin: "rack".into(), id: "web 1".into() }));
        // An icon changed is a new image, for the same tile.
        let changed = handed_out("https://icons.example/b.png", "nas", None);
        assert_ne!(changed, got);
        assert_eq!(Tile::named(&changed), Some(Tile::Manual("nas".into())));
        // Inline stays inline; a provider's own image is relayed; nothing else is shown.
        assert_eq!(served("data:image/png;base64,AA==", "a", None).as_deref(), Some("data:image/png;base64,AA=="));
        assert_eq!(
            served("plugin-image:icons/rack.png", "a", Some("rack")).as_deref(),
            Some("/api/v1/plugins/dashboard/images/relay/dashboard.tiles/-/rack/icons/rack.png")
        );
        for not in ["javascript:alert(1)", "data:text/html,<b>", "plugin-image:icons/rack.png", "/etc/passwd"] {
            assert_eq!(served(not, "a", None), None, "{not}");
        }
    }

    #[tokio::test]
    async fn a_manual_tiles_icon_on_the_admins_network_is_served_with_its_caching() {
        let up = Upstream::start(|_| {
            Answer::text("image/png; charset=binary", "PNG")
                .with_header("cache-control", "max-age=600")
                .with_header("etag", "\"i1\"")
        })
        .await;
        let server = FakeServer::start().await;
        let icon = format!("{}/favicon.png", up.url());
        saved(&server, vec![manual("nas", &icon)]).await;
        let plugin = server.serve(reaching_here()).await;
        let got = asked(&plugin, &handed_out(&icon, "nas", None), Some("browse")).await;
        assert_eq!(got.status(), 200, "{}", got.text());
        assert_eq!(got.header("content-type"), Some("image/png"));
        assert_eq!(got.header("etag"), Some("\"i1\""));
        assert_eq!(got.text(), "PNG");
        // An icon gone from where it was is no image.
        let gone = Upstream::start(|_| Answer::status(404)).await;
        let tile = Tile::Manual("nas".into());
        let at = format!("{}/gone.png", gone.url());
        assert_eq!(reaching_here().icons.fetch(&tile, &at).await.unwrap(), None);
    }

    #[tokio::test]
    async fn a_reference_naming_no_tile_one_hidden_or_an_address_is_refused() {
        let up = Upstream::start(|_| Answer::text("image/png", "PNG")).await;
        let server = FakeServer::start().await;
        let icon = format!("{}/favicon.png", up.url());
        let mut admins_only = manual("vault", &icon);
        admins_only.allowed_groups = vec!["admins".into()];
        saved(&server, vec![manual("nas", &icon), admins_only]).await;
        let plugin = server.serve(reaching_here()).await;
        let old_shape = format!("icon/{}", URL_SAFE_NO_PAD.encode(&icon));
        for reference in [
            handed_out(&icon, "nowhere", None),
            handed_out(&icon, "vault", None),
            old_shape,
            "icon/manual/!!/0".into(),
            "icon/plugin//bmFz/0".into(),
        ] {
            let got = asked(&plugin, &reference, Some("browse")).await;
            assert_eq!(got.status(), 404, "{reference}: {}", got.text());
        }
        assert!(up.asked().is_empty(), "{:?}", up.asked());
        // Only for someone signed in.
        assert_eq!(asked(&plugin, &handed_out(&icon, "nas", None), None).await.status(), 403);
    }

    #[tokio::test]
    async fn an_ico_is_passed_through_and_an_svg_page_or_huge_answer_is_refused() {
        let up = Upstream::start(|asked| match asked.path.as_str() {
            "/favicon.ico" => Answer::text("image/x-icon", "ICO"),
            "/ms.ico" => Answer::text("image/vnd.microsoft.icon", "ICO"),
            "/page" => Answer::text("text/html", "<script>alert(1)</script>"),
            "/vector.svg" => Answer::text("image/svg+xml", "<svg onload='alert(1)'/>"),
            _ => Answer::text("image/png", vec![0u8; ICON_MAX_BYTES as usize + 1]),
        })
        .await;
        let (board, tile) = (reaching_here(), Tile::Manual("nas".into()));
        for (path, kind) in [("favicon.ico", "image/x-icon"), ("ms.ico", "image/vnd.microsoft.icon")] {
            let got = board.icons.fetch(&tile, &format!("{}/{path}", up.url())).await.unwrap().unwrap();
            assert_eq!((got.content_type.as_str(), got.body.as_slice()), (kind, b"ICO".as_slice()));
        }
        for (path, says) in [("page", "text/html"), ("vector.svg", "image/svg+xml"), ("huge.png", "byte cap")] {
            let got = board.icons.fetch(&tile, &format!("{}/{path}", up.url())).await;
            assert!(matches!(&got, Err(PluginError::Upstream(why)) if why.contains(says)), "{path}: {got:?}");
        }
    }

    #[tokio::test]
    async fn a_metadata_address_or_this_machine_is_refused_and_a_providers_must_be_public() {
        let up = Upstream::start(|_| Answer::text("image/png", "PNG")).await;
        let icons = Fetchers::default();
        let manual = Tile::Manual("nas".into());
        for url in [
            format!("{}/favicon.png", up.url()),
            "http://localhost/favicon.png".into(),
            "http://169.254.169.254/latest/meta-data".into(),
            "http://[fd00:ec2::254]/latest".into(),
        ] {
            let got = icons.fetch(&manual, &url).await;
            assert!(matches!(&got, Err(PluginError::Upstream(why)) if why.contains("not allowed")), "{url}: {got:?}");
        }
        // A provider's icon is no admin's word: the public internet only.
        let provided = Tile::Provided { plugin: "rack".into(), id: "a".into() };
        let got = icons.fetch(&provided, "http://192.168.1.10/favicon.png").await;
        assert!(matches!(&got, Err(PluginError::Upstream(why)) if why.contains("not allowed")), "{got:?}");
        assert!(up.asked().is_empty(), "{:?}", up.asked());
        // An admin is told so as they save one; their own network is theirs.
        for icon in
            ["http://localhost/a.png", "http://169.254.169.254/a.png", "javascript:alert(1)", "data:text/html,x"]
        {
            assert!(refused(icon).is_some(), "{icon}");
        }
        for icon in ["http://192.168.1.10/favicon.ico", "https://icons.example/a.png", "data:image/svg+xml,%3Csvg/%3E"]
        {
            assert_eq!(refused(icon), None, "{icon}");
        }
    }

    #[tokio::test]
    async fn a_manual_tiles_icon_is_judged_where_its_name_leads_not_how_its_spelled() {
        // A name that leads to this machine (DNS rebinding) is refused once
        // it resolves, every redirect too: `localhost` is such a name.
        let up = Upstream::start(|_| Answer::text("image/png", "PNG")).await;
        let port = up.url().rsplit(':').next().unwrap().to_owned();
        let got =
            Fetchers::default().fetch(&Tile::Manual("nas".into()), &format!("http://localhost:{port}/a.png")).await;
        assert!(matches!(&got, Err(PluginError::Upstream(why)) if why.contains("resolves to")), "{got:?}");
        assert!(up.asked().is_empty(), "{:?}", up.asked());
    }

    #[tokio::test]
    async fn a_providers_icon_is_looked_up_from_it_and_its_own_image_relayed() {
        let up = Upstream::start(|_| Answer::text("image/webp", "WEBP")).await;
        let server = FakeServer::start().await;
        let icon = format!("{}/web.webp", up.url());
        let tiles = json!({ "tiles": [
            { "id": "web", "group": "g", "name": "Web", "icon": icon },
            { "id": "hidden", "group": "g", "name": "Hidden", "icon": icon, "allowed_groups": ["admins"] }
        ] });
        server.answer_broker(move |asked| {
            assert_eq!((asked.capability.as_str(), asked.plugin.as_deref()), ("dashboard.tiles", Some("rack")));
            Ok(BrokerResponse {
                answers: vec![BrokerAnswer { plugin: "rack".into(), payload: tiles.clone() }],
                failures: vec![],
            })
        });
        server.image("rack", "icons/rack.png", "image/png", b"RACK");
        let plugin = server.serve(reaching_here()).await;
        let got = asked(&plugin, &handed_out(&icon, "web", Some("rack")), Some("browse")).await;
        assert_eq!((got.status(), got.text()), (200, "WEBP".to_owned()));
        for not in [handed_out(&icon, "hidden", Some("rack")), handed_out(&icon, "missing", Some("rack"))] {
            assert_eq!(asked(&plugin, &not, Some("browse")).await.status(), 404, "{not}");
        }
        // Its own image, relayed under `dashboard.tiles`.
        let relayed = handed_out("plugin-image:icons/rack.png", "web", Some("rack"));
        let got = asked(&plugin, &relayed, Some("browse")).await;
        assert_eq!((got.status(), got.text()), (200, "RACK".to_owned()));
        let (from, read, query) = &server.image_reads()[0];
        assert_eq!((from.as_str(), read.as_str()), ("rack", "icons/rack.png"));
        assert_eq!(query.get("capability").map(String::as_str), Some("dashboard.tiles"));
        // Any other reference is no image of this plugin's.
        for not in ["icon/!!", "poster/1.jpg", "icon/amF2YXNjcmlwdDphbGVydCgxKQ"] {
            let got = server.within(reaching_here().image(not, ImageSize::Thumb)).await.unwrap();
            assert_eq!(got, None, "{not}");
        }
    }
}
