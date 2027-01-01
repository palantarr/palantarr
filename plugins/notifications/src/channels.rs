//! Notification channel parsing, payload formatting, secret redaction, and
//! dual-target HTTP dispatch via [`palantarr_sdk::http::Client`].

use std::time::Duration;

use chrono::{DateTime, Utc};
use palantarr_sdk::{
    http,
    plugin::{required_text, text},
    runtime::PluginError,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const DISPATCH_TIMEOUT: Duration = Duration::from_secs(10);
const DEFAULT_TELEGRAM_API: &str = "https://api.telegram.org";

/// Severity level for styling channel messages (colors, priorities, tags).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    #[default]
    Info,
    Ok,
    Warn,
    Err,
}

impl Severity {
    fn discord_color(self) -> u32 {
        match self {
            Severity::Info => 0x5E6AD2,
            Severity::Ok => 0x2DA44E,
            Severity::Warn => 0xD29922,
            Severity::Err => 0xF85149,
        }
    }

    fn ntfy_priority(self) -> &'static str {
        match self {
            Severity::Info | Severity::Ok => "default",
            Severity::Warn => "high",
            Severity::Err => "urgent",
        }
    }

    fn gotify_priority(self) -> u8 {
        match self {
            Severity::Info | Severity::Ok => 4,
            Severity::Warn => 6,
            Severity::Err => 8,
        }
    }

    fn apprise_type(self) -> &'static str {
        match self {
            Severity::Info => "info",
            Severity::Ok => "success",
            Severity::Warn => "warning",
            Severity::Err => "failure",
        }
    }
}

/// A rendered notification ready for dispatch to any channel.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notification {
    pub instance: String,
    pub event_kind: String,
    pub category: String,
    pub severity: Severity,
    pub title: String,
    pub body: String,
    pub at: DateTime<Utc>,
}

/// Supported outbound notification transports.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChannelKind {
    Webhook,
    Discord,
    Slack,
    Ntfy,
    Gotify,
    Telegram,
    Apprise,
}

impl ChannelKind {
    /// Every kind, with the name it's picked by.
    pub const NAMED: [(Self, &str); 7] = [
        (Self::Webhook, "Webhook"),
        (Self::Discord, "Discord"),
        (Self::Slack, "Slack"),
        (Self::Ntfy, "ntfy"),
        (Self::Gotify, "Gotify"),
        (Self::Telegram, "Telegram"),
        (Self::Apprise, "Apprise"),
    ];

    pub fn parse(raw: &str) -> Option<Self> {
        Self::NAMED.into_iter().map(|(kind, _)| kind).find(|k| k.as_str() == raw)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Webhook => "webhook",
            Self::Discord => "discord",
            Self::Slack => "slack",
            Self::Ntfy => "ntfy",
            Self::Gotify => "gotify",
            Self::Telegram => "telegram",
            Self::Apprise => "apprise",
        }
    }
}

/// One configured outbound notification channel from `SettingKind::List`.
#[derive(Clone, Debug)]
pub struct ChannelConfig {
    pub name: String,
    pub kind: ChannelKind,
    pub enabled: bool,
    pub url: Option<String>,
    pub secret: Option<String>,
    pub target: Option<String>,
    pub events: Option<String>,
}

/// Redacted view of a channel safe to send to the admin UI.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChannelSummary {
    pub name: String,
    pub kind: String,
    pub enabled: bool,
    pub has_secret: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub events: Option<String>,
}

impl ChannelConfig {
    /// Channel `name` of `kind` at `url`, on, with no secret, target or
    /// event filter.
    pub fn new(name: impl Into<String>, kind: ChannelKind, url: Option<&str>) -> Self {
        ChannelConfig {
            name: name.into(),
            kind,
            enabled: true,
            url: url.map(|u| u.trim_end_matches('/').to_owned()),
            secret: None,
            target: None,
            events: None,
        }
    }

    pub fn from_value(v: &Value) -> Result<Self, PluginError> {
        let obj = v.as_object().ok_or_else(|| PluginError::BadRequest("channel entry must be an object".into()))?;
        let str_opt = |k: &str| text(v, k).map(str::to_owned);

        let name = required_text(v, "name", "channel name")?.to_owned();
        let raw_kind = required_text(v, "kind", "channel kind")?;
        let kind = ChannelKind::parse(raw_kind)
            .ok_or_else(|| PluginError::BadRequest(format!("unsupported channel kind {raw_kind:?}")))?;
        let enabled = obj.get("enabled").and_then(Value::as_bool).unwrap_or(true);
        let url = str_opt("url").map(|u| u.trim_end_matches('/').to_owned());
        if let Some(u) = url.as_deref() {
            if !is_http(u) {
                return Err(PluginError::BadRequest("channel url must start with http:// or https://".into()));
            }
            if u.contains('?') || u.contains('@') {
                return Err(PluginError::BadRequest(
                    "channel url carries a key (a query or credentials): give the whole URL as the secret".into(),
                ));
            }
        }
        let secret = str_opt("secret");
        let target = str_opt("target");
        let events = str_opt("events");
        let secret_url = secret.as_deref().is_some_and(is_http);

        match kind {
            ChannelKind::Discord | ChannelKind::Slack => {
                if url.is_some() || !secret_url {
                    return Err(PluginError::BadRequest(format!(
                        "a {} webhook URL is its key: give it as the secret, with no url",
                        kind.as_str()
                    )));
                }
            }
            ChannelKind::Webhook => {
                if url.is_none() && !secret_url {
                    return Err(PluginError::BadRequest(
                        "webhook channel requires url, or its URL as the secret when the URL is its key".into(),
                    ));
                }
            }
            ChannelKind::Apprise => {
                if url.is_none() {
                    return Err(PluginError::BadRequest("apprise channel requires url".into()));
                }
            }
            ChannelKind::Ntfy => {
                if url.is_none() || target.is_none() {
                    return Err(PluginError::BadRequest("ntfy channel requires url and target (topic)".into()));
                }
            }
            ChannelKind::Gotify => {
                if url.is_none() || secret.is_none() {
                    return Err(PluginError::BadRequest("gotify channel requires url and secret (app token)".into()));
                }
            }
            ChannelKind::Telegram => {
                if secret.is_none() || target.is_none() {
                    return Err(PluginError::BadRequest(
                        "telegram channel requires secret (bot token) and target (chat ID)".into(),
                    ));
                }
            }
        }

        Ok(Self { name, kind, enabled, url, secret, target, events })
    }

    pub fn summary(&self) -> ChannelSummary {
        ChannelSummary {
            name: self.name.clone(),
            kind: self.kind.as_str().into(),
            enabled: self.enabled,
            has_secret: self.secret.is_some(),
            target: self.target.clone(),
            events: self.events.clone(),
        }
    }

    /// What's scrubbed from its messages: its secret (a URL carrying a key
    /// is one, never its `url`).
    pub fn secrets(&self) -> Vec<&str> {
        self.secret.as_deref().into_iter().collect()
    }

    /// Its secret, when that is the URL it's posted to: a Discord or Slack
    /// webhook's, or a webhook's with no `url`.
    fn secret_url(&self) -> Option<&str> {
        let posts_to_secret = match self.kind {
            ChannelKind::Discord | ChannelKind::Slack => true,
            ChannelKind::Webhook => self.url.is_none(),
            _ => false,
        };
        self.secret.as_deref().filter(|s| posts_to_secret && is_http(s))
    }
}

fn is_http(u: &str) -> bool {
    u.starts_with("http://") || u.starts_with("https://")
}

/// Replaces any known secret values in `text` with `[REDACTED]`.
pub fn redact_secrets(text: &str, secrets: &[&str]) -> String {
    let mut out = text.to_owned();
    for secret in secrets {
        if secret.len() >= 4 {
            out = out.replace(secret, "[REDACTED]");
        }
    }
    out
}

/// Formats the JSON payload for JSON-based channels (`webhook`, `discord`,
/// `slack`, `gotify`, `telegram`, `apprise`). Returns `None` for `ntfy`, which
/// uses plain text + HTTP headers.
pub fn format_json_payload(channel: &ChannelConfig, n: &Notification) -> Option<Value> {
    match channel.kind {
        ChannelKind::Webhook => Some(json!({
            "instance": n.instance,
            "event": n.event_kind,
            "category": n.category,
            "severity": n.severity,
            "title": n.title,
            "body": n.body,
            "timestamp": n.at.to_rfc3339(),
        })),
        ChannelKind::Discord => Some(json!({
            "username": n.instance,
            "embeds": [{
                "title": n.title,
                "description": n.body,
                "color": n.severity.discord_color(),
                "timestamp": n.at.to_rfc3339(),
                "footer": { "text": format!("{} · {}", n.instance, n.event_kind) },
            }],
        })),
        ChannelKind::Slack => Some(json!({
            "text": format!("*{}*\n{}", n.title, n.body),
            "blocks": [
                {
                    "type": "header",
                    "text": { "type": "plain_text", "text": n.title, "emoji": true }
                },
                {
                    "type": "section",
                    "text": { "type": "mrkdwn", "text": if n.body.is_empty() { n.event_kind.clone() } else { n.body.clone() } }
                }
            ]
        })),
        ChannelKind::Gotify => Some(json!({
            "title": n.title,
            "message": n.body,
            "priority": n.severity.gotify_priority(),
        })),
        ChannelKind::Telegram => Some(json!({
            "chat_id": channel.target.as_deref().unwrap_or_default(),
            "text": format!("{}\n\n{}", n.title, n.body),
            "disable_web_page_preview": true,
        })),
        ChannelKind::Apprise => {
            let mut body = json!({
                "title": n.title,
                "body": n.body,
                "type": n.severity.apprise_type(),
            });
            if let Some(tags) = channel.target.as_deref() {
                body["tag"] = json!(tags);
            }
            Some(body)
        }
        ChannelKind::Ntfy => None,
    }
}

/// Dispatches `notification` to `channel` over `http`. Any secret embedded in
/// URLs or tokens is redacted from returned error messages.
pub async fn dispatch(http: &http::Client, channel: &ChannelConfig, n: &Notification) -> Result<(), String> {
    let secrets = channel.secrets();
    let res = dispatch_inner(http, channel, n).await;
    res.map_err(|e| redact_secrets(&e, &secrets))
}

async fn dispatch_inner(http: &http::Client, channel: &ChannelConfig, n: &Notification) -> Result<(), String> {
    let mut req = http.post(endpoint(channel)?).json(&body(channel, n)).map_err(|e| e.to_string())?;
    for (name, value) in headers(channel, n)? {
        req = req.header(name, value);
    }
    let resp = req.timeout(DISPATCH_TIMEOUT).send().await.map_err(|e| format!("request failed: {e}"))?;
    if !resp.is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    Ok(())
}

/// Where a channel's notifications are posted.
fn endpoint(channel: &ChannelConfig) -> Result<String, String> {
    let kind = channel.kind.as_str();
    let url = || channel.url.as_deref().ok_or_else(|| format!("missing {kind} url"));
    let secret = |what: &str| channel.secret.as_deref().ok_or_else(|| format!("missing {kind} {what}"));
    Ok(match channel.kind {
        ChannelKind::Webhook | ChannelKind::Discord | ChannelKind::Slack => match channel.secret_url() {
            Some(keyed) => keyed.to_owned(),
            None => url()?.to_owned(),
        },
        ChannelKind::Ntfy => {
            let topic = channel.target.as_deref().ok_or("missing ntfy topic")?;
            format!("{}/{}", url()?, topic.trim_start_matches('/'))
        }
        ChannelKind::Gotify => format!("{}/message", url()?),
        ChannelKind::Telegram => {
            let base = channel.url.as_deref().unwrap_or(DEFAULT_TELEGRAM_API);
            format!("{base}/bot{}/sendMessage", secret("bot token")?)
        }
        ChannelKind::Apprise => {
            let base = url()?;
            match channel.secret.as_deref() {
                Some(key) if !base.contains("/notify/") => format!("{base}/notify/{key}"),
                _ => base.to_owned(),
            }
        }
    })
}

/// What a channel is posted: its JSON payload; ntfy's message is its text
/// and title.
fn body(channel: &ChannelConfig, n: &Notification) -> Value {
    format_json_payload(channel, n).unwrap_or_else(|| json!({ "message": n.body, "title": n.title }))
}

/// The headers a channel's posts carry: its secret, as the channel takes it
/// (a webhook's `target` names its header; else a bearer token), and ntfy's
/// title, priority and tags.
fn headers(channel: &ChannelConfig, n: &Notification) -> Result<Vec<(String, String)>, String> {
    let bearer = |token: &str| ("authorization".to_owned(), format!("Bearer {token}"));
    let secret = channel.secret.as_deref();
    Ok(match channel.kind {
        ChannelKind::Webhook => match (secret.filter(|_| channel.secret_url().is_none()), channel.target.as_deref()) {
            (Some(s), Some(header)) => vec![(header.to_owned(), s.to_owned())],
            (Some(s), None) => vec![bearer(s)],
            (None, _) => vec![],
        },
        ChannelKind::Ntfy => {
            let mut h = vec![
                ("Title".to_owned(), n.title.clone()),
                ("Priority".to_owned(), n.severity.ntfy_priority().to_owned()),
                ("Tags".to_owned(), n.category.clone()),
            ];
            h.extend(secret.map(bearer));
            h
        }
        ChannelKind::Gotify => vec![("X-Gotify-Key".to_owned(), secret.ok_or("missing gotify token")?.to_owned())],
        ChannelKind::Discord | ChannelKind::Slack | ChannelKind::Telegram | ChannelKind::Apprise => vec![],
    })
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    fn channel(kind: ChannelKind, url: Option<&str>, secret: Option<&str>, target: Option<&str>) -> ChannelConfig {
        ChannelConfig {
            secret: secret.map(str::to_owned),
            target: target.map(str::to_owned),
            ..ChannelConfig::new("c", kind, url)
        }
    }

    fn notification() -> Notification {
        Notification {
            instance: "Lab".into(),
            event_kind: "media.available".into(),
            category: "media".into(),
            severity: Severity::Err,
            title: "Now available: Dune".into(),
            body: "Type: movie".into(),
            at: Utc::now(),
        }
    }

    #[test]
    fn each_kind_posts_where_it_takes_notifications() {
        use ChannelKind::*;
        let base = Some("https://n.example");
        for (c, want) in [
            (channel(Webhook, base, None, None), Ok("https://n.example")),
            (channel(Discord, base, None, None), Ok("https://n.example")),
            (channel(Slack, base, None, None), Ok("https://n.example")),
            (channel(Ntfy, base, None, Some("/alerts")), Ok("https://n.example/alerts")),
            (channel(Gotify, base, Some("k"), None), Ok("https://n.example/message")),
            (channel(Telegram, base, Some("1:B"), Some("9")), Ok("https://n.example/bot1:B/sendMessage")),
            (channel(Telegram, None, Some("1:B"), Some("9")), Ok("https://api.telegram.org/bot1:B/sendMessage")),
            (channel(Apprise, base, Some("key"), None), Ok("https://n.example/notify/key")),
            (
                channel(Apprise, Some("https://n.example/notify/own"), Some("key"), None),
                Ok("https://n.example/notify/own"),
            ),
            (channel(Apprise, base, None, None), Ok("https://n.example")),
            // What a channel can't be posted without.
            (channel(Webhook, None, None, None), Err("missing webhook url")),
            (channel(Discord, None, None, None), Err("missing discord url")),
            (channel(Ntfy, base, None, None), Err("missing ntfy topic")),
            (channel(Ntfy, None, None, Some("t")), Err("missing ntfy url")),
            (channel(Gotify, None, Some("k"), None), Err("missing gotify url")),
            (channel(Telegram, None, None, Some("9")), Err("missing telegram bot token")),
            (channel(Apprise, None, None, None), Err("missing apprise url")),
        ] {
            let got = endpoint(&c);
            assert_eq!(got.as_deref(), want.map_err(str::to_owned).as_deref(), "{:?}", c.kind);
        }
    }

    #[test]
    fn a_secret_goes_as_the_channel_takes_it() {
        use ChannelKind::*;
        let n = notification();
        let h = |c: ChannelConfig| headers(&c, &n);
        let pair = |k: &str, v: &str| (k.to_owned(), v.to_owned());
        assert_eq!(h(channel(Webhook, None, None, None)), Ok(vec![]));
        assert_eq!(h(channel(Webhook, None, Some("s1"), None)), Ok(vec![pair("authorization", "Bearer s1")]));
        assert_eq!(h(channel(Webhook, None, Some("s1"), Some("X-Key"))), Ok(vec![pair("X-Key", "s1")]));
        assert_eq!(h(channel(Gotify, None, Some("gk"), None)), Ok(vec![pair("X-Gotify-Key", "gk")]));
        assert_eq!(h(channel(Gotify, None, None, None)), Err("missing gotify token".to_owned()));
        let ntfy = [pair("Title", "Now available: Dune"), pair("Priority", "urgent"), pair("Tags", "media")];
        assert_eq!(h(channel(Ntfy, None, None, Some("t"))), Ok(ntfy.to_vec()));
        let mut with_token = ntfy.to_vec();
        with_token.push(pair("authorization", "Bearer nt"));
        assert_eq!(h(channel(Ntfy, None, Some("nt"), Some("t"))), Ok(with_token));
        for kind in [Discord, Slack, Telegram, Apprise] {
            assert_eq!(h(channel(kind, None, Some("s"), Some("t"))), Ok(vec![]), "{kind:?}");
        }
        // ntfy's body is its message; the rest, their JSON payloads.
        assert_eq!(
            body(&channel(Ntfy, None, None, Some("t")), &n),
            json!({ "message": "Type: movie", "title": "Now available: Dune" })
        );
        assert_eq!(body(&channel(Gotify, None, Some("k"), None), &n)["priority"], 8);
    }

    #[tokio::test]
    async fn a_channel_that_cant_be_reached_or_posted_says_why_without_its_secret() {
        let n = notification();
        let client = http::Client::new();
        // Nothing listens on port 9.
        let down = channel(ChannelKind::Telegram, Some("http://127.0.0.1:9"), Some("123:SECRET"), Some("1"));
        let err = dispatch(&client, &down, &n).await.unwrap_err();
        assert!(err.starts_with("request failed") && !err.contains("SECRET"), "{err}");
        let missing = channel(ChannelKind::Gotify, Some("http://127.0.0.1:9"), None, None);
        assert_eq!(dispatch(&client, &missing, &n).await.unwrap_err(), "missing gotify token");
    }
}
