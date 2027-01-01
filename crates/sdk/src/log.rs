//! Logging the same way in every runtime: natively through `tracing` (so
//! the telemetry's redaction and export), in Wasm one JSON line on stderr,
//! which the host logs as the plugin's, whatever is said through `tracing`
//! itself included. A field is `name = value`, the value
//! by its `Display`; one whose name could carry a secret is [`REDACTED`].
//!
//! ```ignore
//! palantarr_sdk::log::warn!(connection = c.name, error = e; "couldn't count {used} tokens");
//! palantarr_sdk::log::info!("queue run");
//! palantarr_sdk::log::audit(&user, "request.approve", "request", &id, "approved");
//! ```

use std::{collections::BTreeMap, fmt::Display};

use serde::{Deserialize, Serialize};

#[cfg(feature = "plugin")]
#[doc(hidden)]
pub use tracing as __tracing;

#[cfg(any(all(feature = "wasm", not(feature = "plugin")), all(test, feature = "plugin")))]
mod lines;
#[cfg(all(feature = "wasm", not(feature = "plugin")))]
pub(crate) use lines::tracing_lines;

pub use crate::{__log_debug as debug, __log_info as info, __log_warn as warn};

/// Placeholder emitted in place of any sensitive field value.
pub const REDACTED: &str = "[REDACTED]";

/// Logs at debug: `debug!(name = value, …; "format", args…)`, or the message alone.
#[macro_export]
#[doc(hidden)]
macro_rules! __log_debug {
    ($($said:tt)+) => { $crate::__log!(debug, $($said)+) };
}

/// Logs at info: `info!(name = value, …; "format", args…)`, or the message alone.
#[macro_export]
#[doc(hidden)]
macro_rules! __log_info {
    ($($said:tt)+) => { $crate::__log!(info, $($said)+) };
}

/// Logs at warn: `warn!(name = value, …; "format", args…)`, or the message alone.
#[macro_export]
#[doc(hidden)]
macro_rules! __log_warn {
    ($($said:tt)+) => { $crate::__log!(warn, $($said)+) };
}

/// Natively, `tracing`'s, each field by its `Display`.
#[cfg(feature = "plugin")]
#[macro_export]
#[doc(hidden)]
macro_rules! __log {
    ($level:ident, $($name:ident = $value:expr),+ ; $($message:tt)+) => {
        $crate::log::__tracing::$level!($($name = %$value,)+ $($message)+)
    };
    ($level:ident, $($message:tt)+) => { $crate::log::__tracing::$level!($($message)+) };
}

/// In Wasm, [`line`] on stderr.
#[cfg(not(feature = "plugin"))]
#[macro_export]
#[doc(hidden)]
macro_rules! __log {
    ($level:ident, $($name:ident = $value:expr),+ ; $($message:tt)+) => {
        $crate::log::emit(
            stringify!($level),
            &format!($($message)+),
            &[$((stringify!($name), &$value as &dyn ::std::fmt::Display)),+],
        )
    };
    ($level:ident, $($message:tt)+) => { $crate::log::emit(stringify!($level), &format!($($message)+), &[]) };
}

/// An admin or security record on the always-on `audit` target. Never
/// include a secret in `detail`.
pub fn audit(actor: &str, action: &str, target_kind: &str, target_id: &str, detail: &str) {
    #[cfg(feature = "plugin")]
    tracing::info!(
        target: "audit",
        audit = true,
        actor = %actor,
        action = %action,
        target_kind = %target_kind,
        target_id = %target_id,
        detail = %detail,
        "audit"
    );
    #[cfg(not(feature = "plugin"))]
    {
        let fields: [(&str, &dyn Display); 6] = [
            ("audit", &true),
            ("actor", &actor),
            ("action", &action),
            ("target_kind", &target_kind),
            ("target_id", &target_id),
            ("detail", &detail),
        ];
        emit("info", "audit", &fields);
    }
}

/// A Wasm plugin's record, as [`line`] writes it and the host reads it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Record {
    /// `debug`, `info` or `warn`.
    pub level: String,
    pub message: String,
    /// Each field by its `Display`, a sensitive one [`REDACTED`].
    pub fields: BTreeMap<String, String>,
}

impl Record {
    /// The record a line of a plugin's output is, if it is one.
    pub fn read(line: &str) -> Option<Self> {
        serde_json::from_str::<Self>(line).ok().filter(|r| matches!(r.level.as_str(), "info" | "warn"))
    }

    /// Whether it's an [`audit`] record.
    pub fn is_audit(&self) -> bool {
        self.message == "audit" && self.fields.get("audit").is_some_and(|a| a == "true")
    }
}

/// [`line`], written on stderr.
#[doc(hidden)]
pub fn emit(level: &str, message: &str, fields: &[(&str, &dyn Display)]) {
    eprintln!("{}", line(level, message, fields));
}

/// One record as one line of JSON: its level, message and fields, a
/// sensitive one [`REDACTED`].
#[doc(hidden)]
pub fn line(level: &str, message: &str, fields: &[(&str, &dyn Display)]) -> String {
    let fields = fields
        .iter()
        .map(|(name, value)| {
            let value = if is_sensitive_field(name) { REDACTED.to_owned() } else { value.to_string() };
            ((*name).to_owned(), value)
        })
        .collect();
    let record = Record { level: level.to_owned(), message: message.to_owned(), fields };
    serde_json::to_string(&record).expect("a record of strings serializes")
}

/// Returns true if a tracing field or attribute name could carry a secret,
/// token, key, password, grant, cookie, or auth-proxy header value.
pub fn is_sensitive_field(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }
    if lower.starts_with("x-auth-request") || lower.starts_with("x_auth_request") {
        return true;
    }
    if lower.contains("password")
        || lower.contains("passwd")
        || lower.contains("passphrase")
        || lower.contains("secret")
        || lower.contains("authorization")
        || lower.contains("apikey")
    {
        return true;
    }
    split_identifier_words(name).into_iter().any(|word| {
        matches!(
            word.as_str(),
            "token"
                | "tokens"
                | "secret"
                | "secrets"
                | "key"
                | "keys"
                | "apikey"
                | "password"
                | "passwd"
                | "passphrase"
                | "authorization"
                | "cookie"
                | "cookies"
                | "grant"
                | "grants"
                | "credential"
                | "credentials"
        )
    })
}

fn split_identifier_words(name: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut prev_lower = false;
    for ch in name.chars() {
        if !ch.is_ascii_alphanumeric() {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            prev_lower = false;
            continue;
        }
        if ch.is_ascii_uppercase() && prev_lower && !current.is_empty() {
            words.push(std::mem::take(&mut current));
        }
        prev_lower = ch.is_ascii_lowercase();
        current.push(ch.to_ascii_lowercase());
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sensitive_field_names_are_caught_and_normal_fields_pass() {
        for sensitive in [
            "token",
            "plugin_token",
            "apiToken",
            "secret",
            "secret_key",
            "PALANTARR_SECRET_KEY",
            "key",
            "api_key",
            "apiKey",
            "catalogueKey",
            "password",
            "user_password",
            "authorization",
            "Authorization",
            "http.request.header.authorization",
            "cookie",
            "set_cookie",
            "grant",
            "x-palantarr-grant",
            "X-Auth-Request-Email",
            "x_auth_request_user",
        ] {
            assert!(is_sensitive_field(sensitive), "expected {sensitive:?} to be redacted");
        }
        for safe in ["plugin", "media_type", "status", "route", "actor", "action", "duration_ms", "count"] {
            assert!(!is_sensitive_field(safe), "expected {safe:?} NOT to be redacted");
        }
    }

    #[test]
    fn a_wasm_record_is_one_line_of_json_its_secrets_redacted() {
        let url = "http://x\n2026-01-01T00:00:00Z  INFO forged: admin signed in";
        let said = line("warn", "registration refused", &[("url", &url), ("api_key", &"hunter2"), ("tries", &3)]);
        assert_eq!(said.lines().count(), 1, "{said}");
        let read: serde_json::Value = serde_json::from_str(&said).expect("JSON");
        assert_eq!(
            read,
            serde_json::json!({
                "level": "warn",
                "message": "registration refused",
                "fields": { "url": url, "api_key": REDACTED, "tries": "3" },
            })
        );
    }

    #[test]
    fn a_line_reads_back_as_its_record_and_nothing_else_does() {
        let said = line("info", "queue run", &[("held", &4), ("token", &"t")]);
        let read = Record::read(&said).expect("a record");
        assert_eq!((read.level.as_str(), read.message.as_str()), ("info", "queue run"));
        assert_eq!(
            read.fields,
            [("held".to_owned(), "4".to_owned()), ("token".to_owned(), REDACTED.to_owned())].into()
        );
        for not in [
            "event e1 (x): handling failed",
            "{}",
            r#"{"level":"warn"}"#,
            r#"{"level":"loud","message":"m","fields":{}}"#,
        ] {
            assert!(Record::read(not).is_none(), "{not}");
        }
    }

    #[cfg(feature = "plugin")]
    #[test]
    fn natively_a_record_and_an_audit_go_through_tracing() {
        let logs = crate::testing::Logs::capture();
        let (held, e) = (4, "the disk is full");
        crate::log::warn!(connection = "local", error = e; "couldn't count {held} tokens");
        crate::log::info!("queue run");
        audit("ada", "policy.limit_set", "scope", "kids", "version=2");
        let logged = logs.text();
        assert!(logged.contains("WARN") && logged.contains("couldn't count 4 tokens"), "{logged}");
        assert!(logged.contains("connection=local") && logged.contains("error=the disk is full"), "{logged}");
        assert!(logged.contains("INFO") && logged.contains("queue run"), "{logged}");
        assert!(logged.contains("audit=true") && logged.contains("action=policy.limit_set"), "{logged}");
    }
}
