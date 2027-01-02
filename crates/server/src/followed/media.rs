//! What the server followed sends by its media address
//! ([`crate::media_address`]), fetched by this device: its films played,
//! its files saved and kept. The webview never goes there: it asks here.
//!
//! The server is asked which address that is and what certificates it
//! shows, behind its login; the address is held to them (told of none, to
//! what the device and the user trust), and sent nothing
//! of the user's but the grant. One that can't be reached is said, or the
//! server asked again by its own address, as its rule has it.

use palantarr_api::MediaAddressView;
use palantarr_sdk::sync::Locked as _;
use reqwest::{Method, Response, StatusCode, Url, header};

use crate::{
    certificates::{exactly, why},
    downloads::GRANTS,
    follow::{Follow, NoAnswer},
    media_address::{TRY, carries_media},
};

/// The path and query asking a file by the server's own address again.
const BY_APP: (&str, &str) = ("by", "app");

/// The media address as the server last told of it, and a client for it.
#[derive(Clone)]
struct Told {
    rule: MediaAddressView,
    client: reqwest::Client,
}

/// What the server followed told of its media address, until it's found wrong.
#[derive(Default)]
pub(crate) struct Media(std::sync::Mutex<Option<Told>>);

/// Where `r` sends what was asked on to: a grant at another address. Any
/// other redirect is a login's.
pub(crate) fn sent_on(r: &Response) -> Option<Url> {
    if r.status() != StatusCode::TEMPORARY_REDIRECT {
        return None;
    }
    let to = Url::parse(r.headers().get(header::LOCATION)?.to_str().ok()?).ok()?;
    (carries_media(&to) && to.path().starts_with(GRANTS)).then_some(to)
}

/// `url`, asked for by the server's own address.
pub(crate) fn by_app(mut url: Url) -> Url {
    url.query_pairs_mut().append_pair(BY_APP.0, BY_APP.1);
    url
}

impl Follow {
    /// What's at `url`, a grant on the media address, asked with `headers`
    /// (which part) and nothing else.
    pub(crate) async fn by_grant(&self, url: &Url, headers: &header::HeaderMap) -> Result<Response, NoAnswer> {
        let known = self.media.0.locked().clone().filter(|t| at(&t.rule, url));
        let (told, before) = match known {
            Some(told) => (told, true),
            None => (self.told(url).await?, false),
        };
        let ask = |told: &Told| told.client.get(url.clone()).headers(headers.clone()).send();
        let failed = match ask(&told).await {
            Ok(r) => return Ok(r),
            Err(e) => e,
        };
        if before && failed.is_connect() {
            // Its certificate may have changed since.
            let now = self.told(url).await?;
            if now.rule.certificates != told.rule.certificates {
                return ask(&now).await.map_err(|e| unreached(url, why(e)));
            }
        }
        Err(unreached(url, why(failed)))
    }

    /// Whether the media address of `url`, a grant there, is reached from here.
    pub(crate) async fn reaches(&self, url: &Url) -> Result<(), NoAnswer> {
        let mut at = url.clone();
        at.set_path(TRY);
        let r = self.by_grant(&at, &header::HeaderMap::new()).await?;
        match r.status() {
            StatusCode::NO_CONTENT => Ok(()),
            other => Err(unreached(url, format!("HTTP {other}: something else answers there"))),
        }
    }

    /// Asks the server what its media address is now, which `url` has to be at.
    async fn told(&self, url: &Url) -> Result<Told, NoAnswer> {
        const PATH: &str = "/api/v1/media-address";
        let r = self.ask_there(self.call(Method::GET, PATH)).await?;
        let wrong = |why: String| unreached(url, why);
        let rule: MediaAddressView = crate::body::json(r, crate::body::PLUGIN_ERROR_MAX)
            .await
            .map_err(|e| wrong(format!("{}'s {PATH}: {e}", self.server)))?;
        if !at(&rule, url) {
            return Err(wrong(format!("{} doesn't say it's its media address", self.server)));
        }
        let client = exactly(&rule.certificates, &self.trust).map_err(wrong)?;
        let told = Told { rule, client };
        *self.media.0.locked() = Some(told.clone());
        Ok(told)
    }
}

/// Whether `url` is on `rule`'s address.
fn at(rule: &MediaAddressView, url: &Url) -> bool {
    rule.address.as_deref() == Some(url.origin().ascii_serialization().as_str())
}

fn unreached(url: &Url, why: String) -> NoAnswer {
    NoAnswer::Media { address: url.origin().ascii_serialization(), why }
}
