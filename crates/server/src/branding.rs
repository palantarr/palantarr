//! Instance whitelabeling & branding: admin-configured app name,
//! custom logo (PNG/WebP/SVG, rendered as `<img>` only), built-in logo
//! animation mode, and instance default theme, with `env -> stored -> default`
//! resolution (`PALANTARR_APP_NAME`, `PALANTARR_APP_LOGO`).

use axum::{
    Json,
    extract::State,
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use base64::Engine as _;
use palantarr_api::{BrandingUpdate, BrandingView, LogoAnimation};
pub use palantarr_sdk::DEFAULT_APP_NAME;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    api::{AppState, error},
    sent::Sent,
    users::{Can, ToManagePlugins},
};

/// `instance_settings` key holding the persisted [`StoredBranding`] document.
pub const BRANDING_KEY: &str = "branding";

/// Maximum decoded custom logo size (256 KiB).
pub const LOGO_MAX_BYTES: usize = 256 * 1024;

/// Maximum length of a custom instance display name.
pub const APP_NAME_MAX_LEN: usize = 64;

/// Maximum length of a stored default theme id.
pub const DEFAULT_THEME_MAX_LEN: usize = 128;

/// Deployment-level environment overrides (`PALANTARR_APP_NAME`, `PALANTARR_APP_LOGO`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrandingOverrides {
    pub app_name: Option<String>,
    pub app_logo: Option<String>,
}

impl BrandingOverrides {
    /// Reads `PALANTARR_APP_NAME` and `PALANTARR_APP_LOGO` from the process environment.
    pub fn from_env() -> Self {
        let var = |k: &str| std::env::var(k).ok().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
        BrandingOverrides { app_name: var("PALANTARR_APP_NAME"), app_logo: var("PALANTARR_APP_LOGO") }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct StoredBranding {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    app_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    logo_data_url: Option<String>,
    #[serde(default)]
    logo_animation: LogoAnimation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    default_theme: Option<String>,
}

/// A validated custom logo: either decoded embedded bytes or an external URL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ValidatedLogo {
    DataUrl { content_type: &'static str, bytes: Vec<u8> },
    ExternalUrl(String),
}

/// Validates a custom logo string (PNG, WebP, or SVG `data:` URL or `http(s)://` URL).
pub fn validate_logo(raw: &str) -> Result<ValidatedLogo, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("logo is empty".into());
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        if trimmed.len() > 2048 {
            return Err("logo URL is too long (max 2048 characters)".into());
        }
        let parsed = reqwest::Url::parse(trimmed).map_err(|e| format!("invalid logo URL: {e}"))?;
        if !parsed.username().is_empty() || parsed.password().is_some() {
            return Err("logo URL must not contain credentials".into());
        }
        return Ok(ValidatedLogo::ExternalUrl(parsed.into()));
    }
    let Some(rest) = trimmed.strip_prefix("data:").or_else(|| trimmed.strip_prefix("DATA:")) else {
        return Err("logo must be a PNG, WebP, or SVG data URL (or an http/https URL)".into());
    };
    let Some((meta, payload)) = rest.split_once(',') else {
        return Err("malformed data URL for logo".into());
    };
    let meta_lower = meta.trim().to_ascii_lowercase();
    let content_type = match meta_lower.as_str() {
        "image/png;base64" => "image/png",
        "image/webp;base64" => "image/webp",
        "image/svg+xml;base64" => "image/svg+xml",
        _ => return Err("logo must be a base64 PNG, WebP, or SVG image".into()),
    };
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(payload.trim())
        .map_err(|e| format!("invalid base64 in logo: {e}"))?;
    if bytes.is_empty() {
        return Err("logo image is empty".into());
    }
    if bytes.len() > LOGO_MAX_BYTES {
        return Err(format!("logo image exceeds maximum size of {} KiB", LOGO_MAX_BYTES / 1024));
    }
    match content_type {
        "image/png" => {
            if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
                return Err("PNG logo has invalid file header".into());
            }
        }
        "image/webp" => {
            if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
                return Err("WebP logo has invalid file header".into());
            }
        }
        "image/svg+xml" => {
            let text = std::str::from_utf8(&bytes).map_err(|_| "SVG logo must be valid UTF-8".to_owned())?;
            let lower = text.to_ascii_lowercase();
            if !lower.contains("<svg") {
                return Err("SVG logo must contain an <svg> element".into());
            }
            if lower.contains("<script")
                || lower.contains("javascript:")
                || lower.contains("data:text/html")
                || lower.contains("<foreignobject")
                || has_inline_event_handler(&lower)
            {
                return Err("SVG logo must not contain scripts or event handlers".into());
            }
        }
        _ => unreachable!(),
    }
    Ok(ValidatedLogo::DataUrl { content_type, bytes })
}

fn has_inline_event_handler(lower_svg: &str) -> bool {
    let bytes = lower_svg.as_bytes();
    for i in 0..bytes.len().saturating_sub(4) {
        if bytes[i] == b'o'
            && bytes[i + 1] == b'n'
            && (i == 0 || bytes[i - 1].is_ascii_whitespace() || bytes[i - 1] == b'<')
        {
            let mut j = i + 2;
            while j < bytes.len() && bytes[j].is_ascii_lowercase() {
                j += 1;
            }
            if j > i + 2 {
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < bytes.len() && bytes[j] == b'=' {
                    return true;
                }
            }
        }
    }
    false
}

fn logo_hash(raw: &str) -> String {
    let digest = Sha256::digest(raw.as_bytes());
    hex::encode(&digest[..8])
}

fn resolve_view(stored: &StoredBranding, overrides: &BrandingOverrides) -> BrandingView {
    let app_name_locked = overrides.app_name.is_some();
    let app_name = overrides
        .app_name
        .as_deref()
        .or(stored.app_name.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_APP_NAME)
        .to_owned();

    let logo_locked = overrides.app_logo.is_some();
    let resolved_logo = overrides
        .app_logo
        .as_deref()
        .or(stored.logo_data_url.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty() && validate_logo(s).is_ok());
    let has_custom_logo = resolved_logo.is_some();
    let logo_url = resolved_logo.map(|raw| {
        if raw.starts_with("http://") || raw.starts_with("https://") {
            raw.to_owned()
        } else {
            format!("/api/v1/branding/logo?v={}", logo_hash(raw))
        }
    });

    let stored_logo_animation = stored.logo_animation;
    // Logo animation only applies when using the built-in palantarr logo.
    let logo_animation = if has_custom_logo { LogoAnimation::Off } else { stored_logo_animation };

    BrandingView {
        app_name,
        has_custom_logo,
        logo_url,
        logo_animation,
        stored_logo_animation,
        default_theme: stored.default_theme.clone(),
        app_name_locked,
        logo_locked,
    }
}

async fn load_stored(store: &palantarr_store::Store) -> Result<StoredBranding, String> {
    store.instance_setting_as(BRANDING_KEY).await.map(Option::unwrap_or_default).map_err(|e| e.to_string())
}

/// The current instance [`BrandingView`], for internal callers (custom
/// frontends, the desktop app's title); stored branding that can't be read
/// is an error.
pub async fn resolve_current(s: &AppState) -> Result<BrandingView, String> {
    Ok(resolve_view(&load_stored(&s.store).await?, &s.branding_overrides))
}

/// `GET /api/v1/branding`: resolved whitelabel name, logo URL, animation mode,
/// and default theme. Accessible on boot without requiring user auth.
pub async fn get(State(s): State<AppState>) -> Response {
    let stored = match load_stored(&s.store).await {
        Ok(b) => b,
        Err(e) => {
            tracing::error!(error = %e, "branding store read failed");
            return error(StatusCode::INTERNAL_SERVER_ERROR, "storage failed: see the server log");
        }
    };
    let view = resolve_view(&stored, &s.branding_overrides);
    ([(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"))], Json(view)).into_response()
}

/// `GET /api/v1/branding/logo`: serves the custom logo image with safe headers
/// (`nosniff`, sandboxed CSP, cacheable). Returns 404 when using the default logo.
pub async fn logo(State(s): State<AppState>) -> Response {
    let stored = match load_stored(&s.store).await {
        Ok(b) => b,
        Err(e) => {
            tracing::error!(error = %e, "branding logo read failed");
            return error(StatusCode::INTERNAL_SERVER_ERROR, "storage failed: see the server log");
        }
    };
    let Some(raw) = s
        .branding_overrides
        .app_logo
        .as_deref()
        .or(stored.logo_data_url.as_deref())
        .map(str::trim)
        .filter(|v| !v.is_empty())
    else {
        return error(StatusCode::NOT_FOUND, "no custom logo configured");
    };
    match validate_logo(raw) {
        Ok(ValidatedLogo::DataUrl { content_type, bytes }) => (
            [
                (header::CONTENT_TYPE, HeaderValue::from_static(content_type)),
                (header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff")),
                (header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("default-src 'none'; sandbox")),
                (header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=3600")),
            ],
            bytes,
        )
            .into_response(),
        Ok(ValidatedLogo::ExternalUrl(url)) => match HeaderValue::from_str(&url) {
            Ok(loc) => (StatusCode::TEMPORARY_REDIRECT, [(header::LOCATION, loc)]).into_response(),
            Err(_) => error(StatusCode::BAD_REQUEST, "invalid logo redirect URL"),
        },
        Err(e) => error(StatusCode::BAD_REQUEST, e),
    }
}

/// `PUT /api/v1/branding` (admins with `manage_plugins`): updates stored
/// branding settings and logs an audit event.
pub async fn put(
    Can(admin, _): Can<ToManagePlugins>,
    State(s): State<AppState>,
    Sent(update): Sent<BrandingUpdate>,
) -> Response {
    let mut stored = match load_stored(&s.store).await {
        Ok(b) => b,
        Err(e) => {
            tracing::error!(error = %e, "branding store read failed");
            return error(StatusCode::INTERNAL_SERVER_ERROR, "storage failed: see the server log");
        }
    };

    if let Some(name) = update.app_name {
        if s.branding_overrides.app_name.is_some() {
            return error(StatusCode::CONFLICT, "app_name is locked by PALANTARR_APP_NAME");
        }
        let trimmed = name.trim();
        if trimmed.is_empty() {
            stored.app_name = None;
        } else {
            if trimmed.chars().count() > APP_NAME_MAX_LEN {
                return error(
                    StatusCode::BAD_REQUEST,
                    format!("app_name must be at most {APP_NAME_MAX_LEN} characters"),
                );
            }
            if trimmed.chars().any(char::is_control) {
                return error(StatusCode::BAD_REQUEST, "app_name must not contain control characters");
            }
            stored.app_name = Some(trimmed.to_owned());
        }
    }

    if update.clear_logo || update.logo_data_url.is_some() {
        if s.branding_overrides.app_logo.is_some() {
            return error(StatusCode::CONFLICT, "logo is locked by PALANTARR_APP_LOGO");
        }
        if update.clear_logo {
            stored.logo_data_url = None;
        } else if let Some(raw) = update.logo_data_url {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                stored.logo_data_url = None;
            } else {
                if let Err(why) = validate_logo(trimmed) {
                    return error(StatusCode::BAD_REQUEST, why);
                }
                stored.logo_data_url = Some(trimmed.to_owned());
            }
        }
    }

    if let Some(anim) = update.logo_animation {
        stored.logo_animation = anim;
    }

    if let Some(theme) = update.default_theme {
        let trimmed = theme.trim();
        if trimmed.is_empty() {
            stored.default_theme = None;
        } else {
            if trimmed.len() > DEFAULT_THEME_MAX_LEN || trimmed.chars().any(char::is_control) {
                return error(StatusCode::BAD_REQUEST, "invalid default_theme");
            }
            stored.default_theme = Some(trimmed.to_owned());
        }
    }

    let val = match serde_json::to_value(&stored) {
        Ok(v) => v,
        Err(e) => return error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    if let Err(e) = s.store.put_instance_setting(BRANDING_KEY, &val).await {
        tracing::error!(error = %e, "branding store write failed");
        return error(StatusCode::INTERNAL_SERVER_ERROR, "storage failed: see the server log");
    }

    let view = resolve_view(&stored, &s.branding_overrides);
    crate::telemetry::audit(
        &admin.id,
        "branding.update",
        "branding",
        "instance",
        &format!(
            "app_name={} has_custom_logo={} logo_animation={:?} default_theme={:?}",
            view.app_name, view.has_custom_logo, view.logo_animation, view.default_theme
        ),
    );
    Json(view).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TINY_PNG_B64: &str =
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";

    #[test]
    fn validate_logo_accepts_png_svg_and_https_and_rejects_scripts() {
        let png = format!("data:image/png;base64,{TINY_PNG_B64}");
        assert!(matches!(validate_logo(&png), Ok(ValidatedLogo::DataUrl { content_type: "image/png", .. })));

        let safe_svg = base64::engine::general_purpose::STANDARD.encode(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><circle cx="8" cy="8" r="6"/></svg>"#,
        );
        assert!(matches!(
            validate_logo(&format!("data:image/svg+xml;base64,{safe_svg}")),
            Ok(ValidatedLogo::DataUrl { content_type: "image/svg+xml", .. })
        ));

        let evil_svg = base64::engine::general_purpose::STANDARD
            .encode(r#"<svg xmlns="http://www.w3.org/2000/svg" onload="alert(1)"></svg>"#);
        assert!(validate_logo(&format!("data:image/svg+xml;base64,{evil_svg}")).is_err());

        let script_svg = base64::engine::general_purpose::STANDARD
            .encode(r#"<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>"#);
        assert!(validate_logo(&format!("data:image/svg+xml;base64,{script_svg}")).is_err());

        assert!(matches!(validate_logo("https://cdn.example.com/logo.png"), Ok(ValidatedLogo::ExternalUrl(_))));
        assert!(validate_logo("javascript:alert(1)").is_err());
        assert!(validate_logo("data:text/html;base64,PGh0bWw+").is_err());
    }

    #[test]
    fn logo_animation_is_suppressed_when_custom_logo_is_active() {
        let stored = StoredBranding {
            app_name: Some("Home Cinema".into()),
            logo_data_url: Some(format!("data:image/png;base64,{TINY_PNG_B64}")),
            logo_animation: LogoAnimation::Always,
            default_theme: Some("dark".into()),
        };
        let view = resolve_view(&stored, &BrandingOverrides::default());
        assert_eq!(view.app_name, "Home Cinema");
        assert!(view.has_custom_logo);
        assert_eq!(view.logo_animation, LogoAnimation::Off);
        assert_eq!(view.stored_logo_animation, LogoAnimation::Always);

        let cleared = StoredBranding { logo_data_url: None, ..stored };
        let restored = resolve_view(&cleared, &BrandingOverrides::default());
        assert!(!restored.has_custom_logo);
        assert_eq!(restored.logo_animation, LogoAnimation::Always);
    }
}
