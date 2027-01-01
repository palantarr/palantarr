//! Devices signing in to a real deployment's login, as the app does: the
//! Compose stack with `compose.auth.yaml`, its bundled Dex and its test
//! accounts, its ID tokens lasting seconds (`.github/scripts/check-app-login.sh`
//! starts it and runs this).
#![allow(clippy::unwrap_used)]

use std::time::Duration;

use palantarr_device_login::{Login, current, discover, finish, start};
use reqwest::{Client, StatusCode, redirect::Policy};
use serde_json::Value;

/// The accounts and the password the bundled Dex has to try it with.
const ADMIN: &str = "admin@example.com";
const USER: &str = "user@example.com";
const PASSWORD: &str = "password";

fn told(key: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| panic!("{key} is set by check-app-login.sh"))
}

/// What the server tells an app to sign in with.
struct As {
    issuer: String,
    client_id: String,
    scope: String,
}

/// The deployment, and what a device asks it with.
struct Site {
    url: String,
    http: Client,
}

impl Site {
    fn new() -> Site {
        Site { url: told("PALANTARR_TEST_LOGIN_URL"), http: Client::new() }
    }

    async fn app_login(&self) -> As {
        let said: Value = self.http.get(format!("{}/app-login", self.url)).send().await.unwrap().json().await.unwrap();
        let text = |k: &str| said[k].as_str().unwrap_or_default().to_owned();
        As { issuer: text("issuer"), client_id: text("client_id"), scope: text("scope") }
    }

    /// A device signed in as `email`, who approves its code in a browser.
    async fn sign_in(&self, at: &As, email: &str) -> Result<Login, String> {
        let provider = discover(&self.http, &at.issuer).await?;
        let code = start(&self.http, &provider, &at.client_id, &at.scope).await?;
        let form = self
            .http
            .post(format!("{}/device/auth/verify_code", at.issuer))
            .form(&[("user_code", code.user_code.as_str())])
            .send()
            .await
            .unwrap();
        let page = self.http.post(form.url().clone()).form(&[("login", email), ("password", PASSWORD)]).send();
        let page = page.await.unwrap().text().await.unwrap();
        if !page.contains("Login Successful") {
            return Err(format!("{email} isn't let in"));
        }
        finish(&self.http, &provider, &at.client_id, &code, &at.issuer).await
    }

    /// A device of `email`'s, on a client none of `others` has: two drawing
    /// the same is one in 4,096, so it's asked again.
    async fn device(&self, email: &str, others: &[&Login]) -> Login {
        let mut at = self.app_login().await;
        for _ in 0..3 {
            if others.iter().any(|o| o.client_id == at.client_id) {
                at = self.app_login().await;
            }
        }
        self.sign_in(&at, email).await.unwrap()
    }

    /// Who the server says `login`'s token is; none where it isn't taken.
    async fn who(&self, login: &Login) -> Option<String> {
        let http = Client::builder().redirect(Policy::none()).build().unwrap();
        let r = http.get(format!("{}/api/v1/me", self.url)).bearer_auth(&login.id_token).send().await.unwrap();
        if r.status() != StatusCode::OK {
            return None;
        }
        r.json::<Value>().await.unwrap()["id"].as_str().map(str::to_owned)
    }

    async fn renewed(&self, login: &Login) -> Option<Login> {
        current(&self.http, login).await.unwrap()
    }
}

/// Past the ID tokens' expiry.
async fn past_expiry() {
    let lasts: u64 = told("PALANTARR_TEST_LOGIN_LASTS").parse().unwrap();
    tokio::time::sleep(Duration::from_secs(lasts + 1)).await;
}

/// Each of a user's devices stays signed in, however many there are, until
/// it's the one signed out.
#[tokio::test]
#[ignore = "needs the Compose stack behind its login: check-app-login.sh"]
async fn devices_of_one_user_stay_signed_in_apart() {
    let site = Site::new();
    let mut deck = site.device(ADMIN, &[]).await;
    let mut phone = site.device(ADMIN, &[&deck]).await;
    for _ in 0..2 {
        past_expiry().await;
        for device in [&mut deck, &mut phone] {
            assert_eq!(site.who(device).await, None, "{}: lapsed", device.client_id);
            *device = site.renewed(device).await.unwrap_or_else(|| panic!("{} is signed out", device.client_id));
            assert_eq!(site.who(device).await.as_deref(), Some(ADMIN));
        }
    }

    // The deck's login ended at the provider, as when another device draws
    // its client: the deck's is refused, the phone's isn't.
    let its = As { client_id: deck.client_id.clone(), ..site.app_login().await };
    site.sign_in(&its, ADMIN).await.unwrap();
    past_expiry().await;
    assert_eq!(site.renewed(&deck).await, None);
    assert_eq!(site.who(&deck).await, None);
    let phone = site.renewed(&phone).await.expect("the phone stays signed in");
    assert_eq!(site.who(&phone).await.as_deref(), Some(ADMIN));
}

/// The devices' clients sign in by the device flow and no other way.
#[tokio::test]
#[ignore = "needs the Compose stack behind its login: check-app-login.sh"]
async fn a_devices_client_is_for_the_device_flow_alone() {
    let site = Site::new();
    let at = site.app_login().await;
    for to in ["http://localhost:9999/callback", "urn:ietf:wg:oauth:2.0:oob"] {
        let asked = [
            ("client_id", at.client_id.as_str()),
            ("redirect_uri", to),
            ("response_type", "code"),
            ("scope", "openid"),
        ];
        let r = site.http.get(format!("{}/auth", at.issuer)).query(&asked).send().await.unwrap();
        assert_eq!(r.status(), StatusCode::BAD_REQUEST, "{to}");
    }
    let provider = discover(&site.http, &at.issuer).await.unwrap();
    for grant in ["urn:ietf:params:oauth:grant-type:token-exchange", "password", "client_credentials"] {
        let asked = [("grant_type", grant), ("client_id", at.client_id.as_str()), ("scope", "openid")];
        let r = site.http.post(&provider.token_endpoint).form(&asked).send().await.unwrap();
        assert!(r.status().is_client_error(), "{grant}: {}", r.status());
    }
}

/// A user taken out of the provider is refused on the devices they had, and
/// can't sign in again; who's left can. Run last: it restarts the provider.
#[tokio::test]
#[ignore = "needs the Compose stack behind its login: check-app-login.sh"]
async fn a_removed_user_is_refused() {
    let site = Site::new();
    // Its token lasts from the approval, maybe a poll ago: renewed.
    let gone = site.renewed(&site.device(USER, &[]).await).await.unwrap();
    assert_eq!(site.who(&gone).await.as_deref(), Some(USER));

    let shell = told("PALANTARR_TEST_LOGIN_SHELL");
    let removed =
        std::process::Command::new(shell).args([&told("PALANTARR_TEST_LOGIN_REMOVE"), USER]).status().unwrap();
    assert!(removed.success());
    past_expiry().await;
    assert_eq!(site.renewed(&gone).await, None);
    assert_eq!(site.who(&gone).await, None);
    let at = site.app_login().await;
    assert!(site.sign_in(&at, USER).await.is_err());
    let stays = site.renewed(&site.sign_in(&at, ADMIN).await.unwrap()).await.unwrap();
    assert_eq!(site.who(&stays).await.as_deref(), Some(ADMIN));
}
