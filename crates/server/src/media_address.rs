//! The address large media comes by, when it isn't the app's: an app behind
//! something that won't carry films still plays them, by an address that
//! reaches this server another way.
//!
//! The rule is one: the address, from what size ([`FilesGo`] per media
//! type), and what's done when it can't be reached. Nothing set,
//! everything comes by the app's address. What of it is set by the
//! environment wins over what an admin keeps in Settings; the address is
//! the environment's alone, since its name, certificate, route and the
//! pages' policies are the deployment's too.
//!
//! What goes there goes by a grant ([`crate::grants`]), minted by the app's
//! address behind its login, and the address serves grants alone
//! ([`serves`]). A certificate nobody public signed will do: its SHA-256
//! is told to the apps by the app's address, and they trust that one there
//! ([`crate::certificates`]). A browser can't be told: it goes by what its device
//! trusts, and the page tries the address before it uses it.

use std::path::PathBuf;

use axum::{
    Json, Router,
    extract::State,
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing,
};
use palantarr_api::{FilesGo, MediaAddressUpdate, MediaAddressView, OutOfReach};
use serde::Deserialize;

use crate::{
    api::{AppState, error},
    certificates, downloads, hosts,
    sent::Sent,
    sessions,
    users::store_failed,
    users::{Can, ToBrowse, ToManagePlugins},
};

/// The instance setting holding what an admin keeps ([`MediaAddressUpdate`]).
const KEY: &str = "media_address";
/// Answered with nothing, to whoever tries whether the address is reached.
pub const TRY: &str = "/api/v1/asset-grants/-";
/// A megabyte, as the rule counts.
const MB: u64 = 1024 * 1024;

/// What the deployment says of it (`PALANTARR_MEDIA_...`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Deployed {
    /// Its origin, as a browser writes one.
    pub address: Option<String>,
    pub set: MediaAddressUpdate,
    /// Its certificate, read for its fingerprint each time, as it may have
    /// been renewed; not where `set` has the fingerprints.
    pub certificate: Option<PathBuf>,
}

impl Deployed {
    /// `PALANTARR_MEDIA_ADDRESS`, `PALANTARR_MEDIA_CERT_SHA256`
    /// (comma-separated), `PALANTARR_MEDIA_FROM_MB`, `PALANTARR_MEDIA_TYPES`
    /// (`<type>=size|app|media`, comma-separated),
    /// `PALANTARR_MEDIA_OUT_OF_REACH` (`say` or `app`) and
    /// `PALANTARR_MEDIA_CERT_FILE` (PEM).
    pub fn from_env(var: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let var = |name: &str| var(name).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
        let said = |name: &'static str| move |why: String| format!("{name}: {why}");
        let list = |v: String| -> Vec<String> {
            v.split(',').map(|one| one.trim().to_owned()).filter(|one| !one.is_empty()).collect()
        };
        let set = MediaAddressUpdate {
            certificates: var("PALANTARR_MEDIA_CERT_SHA256")
                .map(|v| fingerprints(&list(v)))
                .transpose()
                .map_err(said("PALANTARR_MEDIA_CERT_SHA256"))?,
            from_mb: var("PALANTARR_MEDIA_FROM_MB")
                .map(|v| v.parse().map_err(|_| format!("{v:?} isn't a number of megabytes")))
                .transpose()
                .map_err(said("PALANTARR_MEDIA_FROM_MB"))?,
            types: var("PALANTARR_MEDIA_TYPES")
                .map(|v| list(v).iter().map(|one| type_goes(one)).collect())
                .transpose()
                .map_err(said("PALANTARR_MEDIA_TYPES"))?,
            out_of_reach: match var("PALANTARR_MEDIA_OUT_OF_REACH").as_deref() {
                None => None,
                Some("say") => Some(OutOfReach::Say),
                Some("app") => Some(OutOfReach::App),
                Some(other) => return Err(format!("PALANTARR_MEDIA_OUT_OF_REACH: {other:?} isn't say or app")),
            },
        };
        let address = var("PALANTARR_MEDIA_ADDRESS").map(|v| origin(&v)).transpose();
        Ok(Deployed {
            address: address.map_err(said("PALANTARR_MEDIA_ADDRESS"))?,
            set,
            certificate: var("PALANTARR_MEDIA_CERT_FILE").map(PathBuf::from),
        })
    }

    /// The rule: the deployment's, then `kept`'s, then the defaults.
    async fn over(&self, kept: MediaAddressUpdate) -> MediaAddressView {
        let mut set = self.set.clone();
        if let (None, Some(file)) = (&set.certificates, &self.certificate) {
            let read = tokio::fs::read(file).await.map_err(|e| e.to_string());
            match read.and_then(|pem| certificates::first_print(&pem)) {
                Ok(print) => set.certificates = Some(vec![print]),
                Err(why) => tracing::warn!("the media address's certificate, {}: {why}", file.display()),
            }
        }
        let by_deployment = [
            ("address", self.address.is_some()),
            ("certificates", set.certificates.is_some()),
            ("from_mb", set.from_mb.is_some()),
            ("types", set.types.is_some()),
            ("out_of_reach", set.out_of_reach.is_some()),
        ];
        MediaAddressView {
            address: self.address.clone(),
            certificates: set.certificates.or(kept.certificates).unwrap_or_default(),
            from_mb: set.from_mb.or(kept.from_mb).unwrap_or_default(),
            types: set.types.or(kept.types).unwrap_or_default(),
            out_of_reach: set.out_of_reach.or(kept.out_of_reach).unwrap_or_default(),
            set_by_deployment: by_deployment.iter().filter(|(_, set)| *set).map(|(name, _)| (*name).into()).collect(),
        }
    }
}

/// `one`, a `<type>=size|app|media`.
fn type_goes(one: &str) -> Result<(String, FilesGo), String> {
    let goes = |how: &str| match how.trim() {
        "size" => Some(FilesGo::BySize),
        "app" => Some(FilesGo::App),
        "media" => Some(FilesGo::Media),
        _ => None,
    };
    let (media_type, how) = one.split_once('=').unwrap_or((one, ""));
    match (media_type.trim(), goes(how)) {
        (name, Some(how)) if !name.is_empty() => Ok((name.to_owned(), how)),
        _ => Err(format!("{one:?} isn't <media type>=size, =app or =media")),
    }
}

/// `address`, if it's an origin media can come by: https, or http on this
/// machine alone (a page on https can't load what comes by http).
fn origin(address: &str) -> Result<String, String> {
    let url = url::Url::parse(address).map_err(|e| format!("{address:?}: {e}"))?;
    if !carries_media(&url) {
        return Err(format!("{address:?} isn't https (http is for localhost alone)"));
    }
    let origin = url.origin().ascii_serialization();
    // nginx and the page's policies take it as it's written.
    if origin != address {
        return Err(format!("{address:?}: write it as {origin:?}, an origin alone"));
    }
    Ok(origin)
}

/// Whether media may come by `url`: https, or http on this machine.
pub(crate) fn carries_media(url: &url::Url) -> bool {
    url.scheme() == "https" || (url.scheme() == "http" && url.host_str().is_some_and(hosts::loopback))
}

/// Certificates' SHA-256s as `given` (hex, with colons or not), each in
/// plain lower-case hex.
fn fingerprints(given: &[String]) -> Result<Vec<String>, String> {
    let one = |given: &String| {
        let hex: String = given.chars().filter(|c| *c != ':').collect::<String>().trim().to_ascii_lowercase();
        let whole = hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit());
        whole.then_some(hex).ok_or_else(|| format!("{given:?} isn't a SHA-256: 64 hex digits, colons between or not"))
    };
    given.iter().map(one).collect()
}

/// Where a file of `media_type` and `size` comes by: the media address, or
/// `None`, the app's. One whose size isn't known, one converted as it
/// plays and a session's stream have none, and count as large.
pub fn sends<'a>(rule: &'a MediaAddressView, media_type: &str, size: Option<u64>) -> Option<&'a str> {
    let address = rule.address.as_deref()?;
    let large = size.is_none_or(|size| size >= rule.from_mb.saturating_mul(MB));
    match rule.types.get(media_type).copied().unwrap_or_default() {
        FilesGo::Media => true,
        FilesGo::App => false,
        FilesGo::BySize => large,
    }
    .then_some(address)
}

/// How whoever asks for a file wants it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    /// As the rule says.
    #[default]
    Rule,
    /// By the app's address, having failed to reach the other: the rule
    /// lets it or not ([`OutOfReach`]).
    App,
    /// Told a grant's address, to ask there itself: a page can't follow a
    /// redirect and say what became of it.
    Grant,
}

/// `?by=`, on what may come by either address.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
pub struct ByQuery {
    #[serde(default)]
    pub by: By,
}

/// The rule as it is now.
pub async fn rule(s: &AppState) -> palantarr_store::Result<MediaAddressView> {
    let kept = s.store.instance_setting_as::<MediaAddressUpdate>(KEY).await?.unwrap_or_default();
    Ok(s.media_address.over(kept).await)
}

/// The media address, if that's what a file of `media_type` and `size`
/// asked for `by` comes by now.
#[allow(clippy::result_large_err)]
pub(crate) async fn for_file(
    s: &AppState,
    media_type: &str,
    size: Option<u64>,
    by: By,
) -> Result<Option<String>, Response> {
    if s.media_address.address.is_none() {
        return Ok(None);
    }
    let rule = rule(s).await.map_err(store_failed)?;
    if by == By::App && rule.out_of_reach == OutOfReach::App {
        return Ok(None);
    }
    Ok(sends(&rule, media_type, size).map(str::to_owned))
}

/// Whether the media address serves `path`: a grant, and nothing else.
pub fn serves(path: &str) -> bool {
    path.starts_with(downloads::GRANTS) || path.starts_with(sessions::GRANTS)
}

/// Whether a request by `host` came in by the media address.
pub fn came_by(address: Option<&str>, host: Option<&str>) -> bool {
    let (Some(address), Some(host)) = (address, host) else { return false };
    address.split_once("://").is_some_and(|(_, its)| its.eq_ignore_ascii_case(host))
}

pub fn routes() -> Router<AppState> {
    Router::new().route(TRY, routing::get(reached)).route("/api/v1/media-address", routing::get(get).put(put))
}

/// `GET /api/v1/asset-grants/-`: that the address is reached, and no more.
async fn reached() -> Response {
    let headers = [
        (header::ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*")),
        (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
    ];
    (StatusCode::NO_CONTENT, headers).into_response()
}

/// `GET /api/v1/media-address`: the rule, for the pages and apps that go by it.
pub async fn get(_: Can<ToBrowse>, State(s): State<AppState>) -> Response {
    match rule(&s).await {
        Ok(rule) => Json(rule).into_response(),
        Err(e) => store_failed(e),
    }
}

/// `PUT /api/v1/media-address`: what an admin keeps of it. Answers the rule.
pub async fn put(
    Can(user, _): Can<ToManagePlugins>,
    State(s): State<AppState>,
    Sent(mut kept): Sent<MediaAddressUpdate>,
) -> Response {
    match kept.certificates.as_deref().map(fingerprints).transpose() {
        Ok(read) => kept.certificates = read,
        Err(why) => return error(StatusCode::UNPROCESSABLE_ENTITY, why),
    }
    let value = match serde_json::to_value(&kept) {
        Ok(value) => value,
        Err(e) => return store_failed(e),
    };
    if let Err(e) = s.store.put_instance_setting(KEY, &value).await {
        return store_failed(e);
    }
    crate::telemetry::audit(&user.id, "media_address.save", "instance", KEY, &value.to_string());
    Json(s.media_address.over(kept).await).into_response()
}

impl AppState {
    /// With what the deployment says of the media address.
    #[must_use]
    pub fn with_media_address(self, media_address: Deployed) -> Self {
        AppState { media_address, ..self }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use base64::Engine as _;
    use palantarr_sdk::testing::env;
    use sha2::{Digest as _, Sha256};

    use super::*;

    const AT: &str = "https://media.example.com";

    fn ruled(from_mb: u64, types: &[(&str, FilesGo)]) -> MediaAddressView {
        let types: BTreeMap<_, _> = types.iter().map(|(t, how)| ((*t).to_owned(), *how)).collect();
        MediaAddressView { address: Some(AT.into()), from_mb, types, ..Default::default() }
    }

    fn deployed(vars: &[(&str, &str)]) -> Result<Deployed, String> {
        let vars: Vec<(&str, String)> = vars.iter().map(|(k, v)| (*k, (*v).to_owned())).collect();
        Deployed::from_env(env(&vars))
    }

    #[test]
    fn a_file_goes_by_its_size_or_as_its_type_is_set_to() {
        let all = ruled(0, &[]);
        assert_eq!(sends(&all, "film", Some(0)), Some(AT), "from 0, every file");
        let some = ruled(10, &[("zine", FilesGo::App), ("tape", FilesGo::Media), ("film", FilesGo::BySize)]);
        for (media_type, size, goes) in [
            ("film", Some(10 * MB), true),
            ("film", Some(10 * MB - 1), false),
            ("film", None, true),
            ("unnamed", Some(1), false),
            ("zine", Some(u64::MAX), false),
            ("zine", None, false),
            ("tape", Some(1), true),
        ] {
            assert_eq!(sends(&some, media_type, size).is_some(), goes, "{media_type} {size:?}");
        }
        assert!(sends(&ruled(u64::MAX, &[]), "film", Some(1)).is_none(), "no size overflows");
        let none = MediaAddressView { types: ruled(0, &[("tape", FilesGo::Media)]).types, ..Default::default() };
        assert!(sends(&none, "tape", None).is_none(), "with no address, always the app's");
    }

    #[test]
    fn an_address_is_an_origin_a_page_can_load_media_from() {
        for good in [AT, "https://media.example.com:8443", "http://localhost:9000", "http://media.localhost"] {
            assert_eq!(origin(good).as_deref(), Ok(good));
        }
        for bad in [
            "media.example.com",
            "http://media.example.com",
            "ftp://media.example.com",
            "https://media.example.com/",
            "https://media.example.com/films",
            "https://media.example.com:443",
            "https://MEDIA.example.com",
            "https://me@media.example.com",
            "https://media.example.com; script-src *",
        ] {
            assert!(origin(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_malformed_setting_stops_the_server_by_its_name() {
        for (name, bad) in [
            ("PALANTARR_MEDIA_ADDRESS", "http://media.example.com"),
            ("PALANTARR_MEDIA_CERT_SHA256", "abcd"),
            ("PALANTARR_MEDIA_FROM_MB", "lots"),
            ("PALANTARR_MEDIA_TYPES", "film=sometimes"),
            ("PALANTARR_MEDIA_TYPES", "=app"),
            ("PALANTARR_MEDIA_OUT_OF_REACH", "shrug"),
        ] {
            let why = deployed(&[(name, bad)]).unwrap_err();
            assert!(why.starts_with(name), "{name}={bad}: {why}");
        }
        assert_eq!(deployed(&[("PALANTARR_MEDIA_ADDRESS", " ")]), Ok(Deployed::default()), "blank is unset");
    }

    #[tokio::test]
    async fn its_certificates_fingerprint_is_read_from_the_file_as_it_is_now() {
        let dir = palantarr_sdk::testing::TempDir::new("media-certificate");
        let file = dir.path().join("tls.crt");
        let at = |more: &[(&str, &str)]| {
            let path = file.to_str().unwrap();
            deployed(&[&[("PALANTARR_MEDIA_ADDRESS", AT), ("PALANTARR_MEDIA_CERT_FILE", path)], more].concat()).unwrap()
        };
        let told = async |env: &Deployed| env.over(MediaAddressUpdate::default()).await.certificates;
        let env = at(&[]);
        assert!(told(&env).await.is_empty(), "no file yet: what the device trusts");
        for named in ["first", "renewed"] {
            let cert = rcgen::generate_simple_self_signed([format!("{named}.example.com")]).unwrap().cert;
            let inside = base64::engine::general_purpose::STANDARD.encode(cert.der());
            let pem = format!("-----BEGIN CERTIFICATE-----\n{inside}\n-----END CERTIFICATE-----\n");
            std::fs::write(&file, pem).unwrap();
            assert_eq!(told(&env).await, [hex::encode(Sha256::digest(cert.der()))], "{named}");
        }
        let given = "ab".repeat(32);
        assert_eq!(told(&at(&[("PALANTARR_MEDIA_CERT_SHA256", &given)])).await, [given], "what's given wins");
    }

    #[tokio::test]
    async fn the_deployments_wins_over_whats_kept_field_by_field() {
        let colons = ["AB"; 32].join(":");
        let env = deployed(&[
            ("PALANTARR_MEDIA_ADDRESS", AT),
            ("PALANTARR_MEDIA_TYPES", "film = media, zine=app"),
            ("PALANTARR_MEDIA_CERT_SHA256", &format!("{colons}, {}", "0c".repeat(32))),
        ])
        .unwrap();
        let kept = MediaAddressUpdate {
            certificates: Some(vec![]),
            from_mb: Some(50),
            types: Some(BTreeMap::new()),
            out_of_reach: None,
        };
        let rule = env.over(kept).await;
        assert_eq!(rule.certificates, ["ab".repeat(32), "0c".repeat(32)]);
        assert_eq!((rule.from_mb, rule.out_of_reach), (50, OutOfReach::Say));
        assert_eq!(rule.types.len(), 2);
        assert_eq!(rule.set_by_deployment, ["address", "certificates", "types"]);
    }

    #[test]
    fn the_address_serves_grants_alone_and_is_told_by_its_port() {
        assert!(serves(TRY) && serves("/api/v1/session-grants/abc"));
        for path in ["/", "/api/v1/me", "/api/v1/asset-grants", "/api/v1/downloads/a/b/c/file/d"] {
            assert!(!serves(path), "{path}");
        }
        let at = Some("https://media.example.com:8443");
        assert!(came_by(at, Some("MEDIA.example.com:8443")));
        assert!(!came_by(at, Some("media.example.com")) && !came_by(None, Some("x")) && !came_by(at, None));
    }
}
