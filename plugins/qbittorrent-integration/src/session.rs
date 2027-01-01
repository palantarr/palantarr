//! Calls to qBittorrent's Web API behind its cookie login: signing in, and
//! signing in again when a session expires.

use palantarr_sdk::{http, runtime::PluginError};

use crate::{Config, QBittorrent};

impl QBittorrent {
    pub(crate) async fn get_raw(
        &self,
        c: &Config,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<http::Response, PluginError> {
        self.signed_in(c, || self.http.get(format!("{}/api/v2/{path}", c.url)).query_pairs(query)).await
    }

    pub(crate) async fn post_form(&self, c: &Config, path: &str, form: &[(&str, &str)]) -> Result<(), PluginError> {
        let _ = self.post_form_raw(c, path, form).await?;
        Ok(())
    }

    pub(crate) async fn post_form_raw(
        &self,
        c: &Config,
        path: &str,
        form: &[(&str, &str)],
    ) -> Result<http::Response, PluginError> {
        self.signed_in(c, || {
            self.http
                .post(format!("{}/api/v2/{path}", c.url))
                .header("Referer", &c.url)
                .header("Origin", &c.url)
                .form(form)
        })
        .await
    }

    /// What `request` makes, sent with the session's cookie; signed in
    /// again once if it's refused.
    async fn signed_in(
        &self,
        c: &Config,
        request: impl Fn() -> http::RequestBuilder,
    ) -> Result<http::Response, PluginError> {
        let send = |cookie: Option<String>| {
            let mut req = request();
            if let Some(s) = cookie {
                req = req.header("Cookie", s);
            }
            req.send()
        };
        let mut resp = send(self.cookie(c).await?).await.map_err(PluginError::upstream)?;
        if resp.status() == 403 && c.login.is_some() {
            let fresh = self.login(c).await?;
            resp = send(fresh).await.map_err(PluginError::upstream)?;
        }
        resp.error_for_status().map_err(PluginError::upstream)
    }

    async fn login(&self, c: &Config) -> Result<Option<String>, PluginError> {
        let Some((user, pass)) = &c.login else {
            return Ok(None);
        };
        let resp = self
            .http
            .post(format!("{}/api/v2/auth/login", c.url))
            .header("Referer", &c.url)
            .header("Origin", &c.url)
            .form(&[("username", user.as_str()), ("password", pass.as_str())])
            .send()
            .await
            .map_err(PluginError::upstream)?;
        let ok_body = resp.status() == 204 || resp.text().trim() == "Ok.";
        if !resp.is_success() || !ok_body {
            let detail = resp.text();
            return Err(PluginError::Upstream(format!(
                "qBittorrent refused the login (HTTP {}: {})",
                resp.status(),
                detail.trim()
            )));
        }
        let sid = extract_session_cookie(&resp)
            .ok_or_else(|| PluginError::Upstream("qBittorrent did not return a session cookie".into()))?;
        if let Ok(mut guard) = self.sid.lock() {
            *guard = Some(sid.clone());
        }
        Ok(Some(sid))
    }

    async fn cookie(&self, c: &Config) -> Result<Option<String>, PluginError> {
        if c.login.is_none() {
            return Ok(None);
        }
        if let Ok(guard) = self.sid.lock()
            && let Some(s) = guard.clone()
        {
            return Ok(Some(s));
        }
        self.login(c).await
    }
}

fn extract_session_cookie(resp: &http::Response) -> Option<String> {
    for raw in resp.headers_all("set-cookie") {
        if let Some(pair) = raw.split(';').next() {
            let trimmed = pair.trim();
            if let Some((name, val)) = trimmed.split_once('=')
                && !val.is_empty()
                && (name == "SID" || name.starts_with("QBT_SID"))
            {
                return Some(format!("{name}={val}"));
            }
        }
    }
    None
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use std::{collections::BTreeMap, sync::Arc};

    use palantarr_sdk::{AppRequest, FillData, Tone};
    use serde_json::json;

    use super::*;
    use crate::tests::FakeQbittorrent;
    use palantarr_sdk::integration::{Integration, Views};

    #[tokio::test]
    async fn an_expired_session_signs_in_again_for_the_check_and_widget() {
        let q = FakeQbittorrent::start().await;
        let plugin = QBittorrent::default();
        *plugin.sid.lock().unwrap() = Some("expired".into());
        let ok = plugin.check_upstream(&q.cfg).await;
        assert!(ok.ok && ok.message == "qBittorrent v5.0.3 (connected)", "{ok:?}");

        let FillData::Stat { value, caption, tone, .. } =
            plugin.fill(&q.cfg, "speed", Default::default()).await.unwrap()
        else {
            panic!()
        };
        assert_eq!(value, "1");
        assert!(caption.unwrap().contains("2.0 MiB/s"));
        assert_eq!(tone, Some(Tone::Ok));
    }

    #[tokio::test]
    async fn a_wrong_login_fails_the_check() {
        let q = FakeQbittorrent::start().await;
        let bad_cfg =
            Config { login: Some(("admin".into(), "wrong".into())), public_url: None, stalled_minutes: 30, ..q.cfg };
        assert!(!QBittorrent::default().check_upstream(&bad_cfg).await.ok);
    }

    #[tokio::test]
    async fn v53_login_204_port_scoped_sid_and_csrf_headers_work() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let origin = Arc::new(std::sync::OnceLock::<String>::new());
        let origin_srv = origin.clone();
        let up = Upstream::start(move |asked| {
            let expected = origin_srv.get().map(|o| o.to_ascii_lowercase()).unwrap_or_default();
            let from = |name| asked.header(name).is_some_and(|v| v.to_ascii_lowercase().starts_with(&expected));
            let has_csrf = from("origin") && from("referer");
            if asked.is("POST", "/api/v2/auth/login") {
                if has_csrf && asked.text().contains("username=admin&password=pw") {
                    Answer::status(204)
                        .with_header("Set-Cookie", "QBT_SID_8080=v53token; HttpOnly; Path=/; SameSite=Strict")
                } else {
                    Answer::status(403)
                }
            } else if !asked.header("cookie").is_some_and(|c| c.to_ascii_lowercase().contains("qbt_sid_8080=v53token"))
            {
                Answer::status(403)
            } else if asked.is("POST", "/api/v2/torrents/stop") {
                Answer::status(if has_csrf { 200 } else { 403 })
            } else if asked.is("GET", "/api/v2/app/version") {
                Answer::text("text/plain", "v5.3.1")
            } else if asked.is("GET", "/api/v2/transfer/info") {
                Answer::text(
                    "application/json",
                    r#"{"dl_info_speed":0,"up_info_speed":0,"connection_status":"connected"}"#,
                )
            } else {
                Answer::status(404)
            }
        })
        .await;
        let url = up.url().to_owned();
        origin.set(url.clone()).unwrap();
        let plugin = QBittorrent::default();
        let cfg = Config { url, login: Some(("admin".into(), "pw".into())), public_url: None, stalled_minutes: 30 };
        let ok = plugin.check_upstream(&cfg).await;
        assert!(ok.ok && ok.message == "qBittorrent v5.3.1 (connected)", "{ok:?}");
        plugin
            .pause_or_resume(
                &cfg,
                &AppRequest {
                    method: "POST".into(),
                    path: "pause".into(),
                    query: BTreeMap::new(),
                    body: Some(json!({"hash":"h1"})),
                },
            )
            .await
            .unwrap();
    }
}
