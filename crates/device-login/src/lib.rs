//! Signing in to a server behind a login, without a browser of one's own:
//! the OAuth device flow (RFC 8628) against the server's identity provider,
//! for an ID token its login proxy accepts as a bearer (the chart's
//! `auth.bearerTokens`), refreshed as it lapses. palantarr itself has no
//! OIDC code: this is a program standing in for a browser. What's signed in
//! ([`Login`]) is the program's to keep: the CLI's in a file of its user's,
//! the app's sealed in its data folder.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[cfg(any(test, feature = "testing"))]
pub mod testing;

/// A login: whose tokens, and the tokens.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Login {
    pub issuer: String,
    pub client_id: String,
    pub id_token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
}

// Its tokens sign in as the user: printed, they're only said to be there.
impl std::fmt::Debug for Login {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Login")
            .field("issuer", &self.issuer)
            .field("client_id", &self.client_id)
            .field("id_token", &"<set>")
            .field("refresh_token", &self.refresh_token.as_ref().map(|_| "<set>"))
            .finish()
    }
}

/// When an ID token expires (its `exp`, seconds since 1970), if it says.
pub fn expires(id_token: &str) -> Option<u64> {
    let payload = id_token.split('.').nth(1)?;
    let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(payload.trim_end_matches('=')).ok()?;
    serde_json::from_slice::<Value>(&raw).ok()?["exp"].as_u64()
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Whether a token is still good for a minute.
pub fn fresh(id_token: &str) -> bool {
    expires(id_token).is_some_and(|exp| exp > now() + 60)
}

/// The provider's endpoints, from its discovery document.
#[derive(Debug, Deserialize)]
pub struct Provider {
    pub device_authorization_endpoint: Option<String>,
    pub token_endpoint: String,
}

pub async fn discover(http: &reqwest::Client, issuer: &str) -> Result<Provider, String> {
    let url = format!("{}/.well-known/openid-configuration", issuer.trim_end_matches('/'));
    let res = http.get(&url).send().await.map_err(|e| format!("can't reach the provider at {url}: {e}"))?;
    if !res.status().is_success() {
        return Err(format!("the provider's discovery answered HTTP {} ({url})", res.status().as_u16()));
    }
    res.json().await.map_err(|e| format!("the provider's discovery isn't OIDC's: {e}"))
}

/// The token endpoint's answer.
#[derive(Debug, Deserialize)]
struct Tokens {
    id_token: Option<String>,
    refresh_token: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
}

async fn token_call(http: &reqwest::Client, endpoint: &str, form: &[(&str, &str)]) -> Result<Tokens, String> {
    let res = http.post(endpoint).form(form).send().await.map_err(|e| format!("can't reach {endpoint}: {e}"))?;
    // Out of order, or asked too often: no refusal, whatever it says.
    let status = res.status();
    if status.is_server_error() || status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Err(format!("the provider's token endpoint answered HTTP {}", status.as_u16()));
    }
    res.json::<Tokens>().await.map_err(|e| format!("the token endpoint's answer isn't JSON: {e}"))
}

/// What the device flow asks the user to do.
#[derive(Debug, Deserialize)]
pub struct DeviceCode {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub verification_uri_complete: Option<String>,
    #[serde(default = "five")]
    pub interval: u64,
    #[serde(default = "ten_minutes")]
    pub expires_in: u64,
}

fn five() -> u64 {
    5
}
fn ten_minutes() -> u64 {
    600
}

pub const SCOPES: &str = "openid email profile offline_access";

/// Asks for a code, as `client_id`: for [`SCOPES`], and `scope` too where
/// the provider wants more (blank: none).
pub async fn start(
    http: &reqwest::Client,
    provider: &Provider,
    client_id: &str,
    scope: &str,
) -> Result<DeviceCode, String> {
    let endpoint = provider
        .device_authorization_endpoint
        .as_deref()
        .ok_or("the provider offers no device flow (no device_authorization_endpoint)")?;
    let res = http
        .post(endpoint)
        .form(&[("client_id", client_id), ("scope", format!("{SCOPES} {scope}").trim_end())])
        .send()
        .await
        .map_err(|e| format!("can't reach {endpoint}: {e}"))?;
    let status = res.status();
    let body: Value = res.json().await.map_err(|e| format!("the device endpoint's answer isn't JSON: {e}"))?;
    if !status.is_success() {
        let why = body["error_description"].as_str().or(body["error"].as_str()).unwrap_or("refused");
        return Err(format!("the provider refused the device flow: {why}"));
    }
    serde_json::from_value(body).map_err(|e| format!("the device endpoint's answer isn't RFC 8628's: {e}"))
}

/// Polls until the user has approved (or refused, or let it expire).
pub async fn finish(
    http: &reqwest::Client,
    provider: &Provider,
    client_id: &str,
    code: &DeviceCode,
    issuer: &str,
) -> Result<Login, String> {
    let mut interval = code.interval.max(1);
    let deadline = now() + code.expires_in;
    loop {
        tokio::time::sleep(Duration::from_secs(interval)).await;
        let t = token_call(
            http,
            &provider.token_endpoint,
            &[
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                ("device_code", &code.device_code),
                ("client_id", client_id),
            ],
        )
        .await?;
        match (t.id_token, t.error.as_deref()) {
            (Some(id_token), _) => {
                return Ok(Login {
                    issuer: issuer.to_owned(),
                    client_id: client_id.to_owned(),
                    id_token,
                    refresh_token: t.refresh_token,
                });
            }
            (None, Some("authorization_pending")) => {}
            (None, Some("slow_down")) => interval += 5,
            (None, Some(e)) => {
                return Err(format!("not signed in: {}", t.error_description.unwrap_or_else(|| e.to_owned())));
            }
            (None, None) => return Err("the token endpoint gave no ID token (was `openid` refused?)".into()),
        }
        if now() > deadline {
            return Err("the code expired before it was approved".into());
        }
    }
}

/// A fresh ID token for a kept login, refreshed if it's about to lapse.
/// `Ok(None)`: it lapsed and can't be refreshed (sign in again).
pub async fn current(http: &reqwest::Client, login: &Login) -> Result<Option<Login>, String> {
    if fresh(&login.id_token) {
        return Ok(Some(login.clone()));
    }
    let Some(refresh) = login.refresh_token.as_deref() else {
        return Ok(None);
    };
    let provider = discover(http, &login.issuer).await?;
    let t = token_call(
        http,
        &provider.token_endpoint,
        &[("grant_type", "refresh_token"), ("refresh_token", refresh), ("client_id", &login.client_id)],
    )
    .await?;
    Ok(t.id_token.map(|id_token| Login {
        id_token,
        refresh_token: t.refresh_token.or_else(|| login.refresh_token.clone()),
        ..login.clone()
    }))
}

#[cfg(test)]
mod tests {
    use super::{
        testing::{Provider, jwt},
        *,
    };

    fn login(issuer: &str, id_token: String) -> Login {
        Login {
            issuer: issuer.into(),
            client_id: "an-app".into(),
            id_token,
            refresh_token: Some("refresh-hunter2".into()),
        }
    }

    #[test]
    fn a_login_never_prints_its_tokens() {
        let shown = format!("{:?}", login("https://id.example", "id-hunter2".into()));
        assert!(!shown.contains("hunter2") && shown.contains("https://id.example"), "{shown}");
    }

    #[test]
    fn a_token_is_fresh_until_a_minute_before_it_expires() {
        assert!(fresh(&jwt("a@example.com", now() + 3600)));
        assert!(!fresh(&jwt("a@example.com", now() + 30)));
        assert!(!fresh("not.a.jwt"));
        assert_eq!(expires(&jwt("a@example.com", 42)), Some(42));
    }

    /// A provider that's down hasn't refused: the login is kept, to be
    /// refreshed once it's back. One that refuses has.
    #[tokio::test]
    async fn a_provider_out_of_order_is_not_a_refusal() {
        let provider = Provider::start("an-app").await;
        let http = reqwest::Client::new();
        let lapsed = login(&provider.issuer, jwt("a@example.com", now() - 10));
        provider.breaks(true);
        let down = current(&http, &lapsed).await.unwrap_err();
        assert!(down.contains("503"), "{down}");
        provider.breaks(false);
        assert_eq!(current(&http, &lapsed).await, Ok(None), "a refresh token it never gave");
    }

    #[tokio::test]
    async fn a_login_asks_for_the_scope_it_is_told_to_too() {
        let provider = Provider::start("an-app").await;
        let http = reqwest::Client::new();
        let at = discover(&http, &provider.issuer).await.unwrap();
        for (told, asked) in [("", SCOPES.to_owned()), ("for:an-app", format!("{SCOPES} for:an-app"))] {
            start(&http, &at, "an-app", told).await.unwrap();
            assert_eq!(provider.scope(), asked);
        }
    }
}
