//! Custom CSS plugin: admin-wide and optional per-user custom CSS served safely
//! as a `shell.theme` stylesheet fill plus a `settings.section` editor.

use async_trait::async_trait;
use palantarr_sdk::{
    AppRequest, Doc, Fill, FillContent, Manifest, Setting, SettingKind, Ui, UserCollection,
    runtime::{self, Expect, Plugin, PluginError, UiFile},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const ID: &str = "custom-css";
const DEFAULT_MAX_BYTES: usize = 32_768;
const MIN_MAX_BYTES: usize = 256;
const MAX_MAX_BYTES: usize = 1_048_576;
const COLLECTION: &str = "custom-css";
const USER_KEY: &str = "mine";

/// Custom CSS plugin.
#[derive(Clone, Default)]
pub struct CustomCss;

/// Resolved runtime settings for Custom CSS.
#[derive(Clone, Debug)]
pub struct CssConfig {
    pub admin_css: String,
    pub allow_user_css: bool,
    pub max_bytes: usize,
}

impl CssConfig {
    pub fn now() -> Self {
        let s = runtime::settings();
        let max_bytes =
            s.number("maxBytes").map(|n| (n as usize).clamp(MIN_MAX_BYTES, MAX_MAX_BYTES)).unwrap_or(DEFAULT_MAX_BYTES);
        let allow_user_css = s.bool("allowUserCss").unwrap_or(true);
        let raw_admin = s.str("adminCss").unwrap_or("");
        let admin_css = sanitize_css_lossy(raw_admin, max_bytes);
        Self { admin_css, allow_user_css, max_bytes }
    }
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct StoredUserCss {
    #[serde(default)]
    css: String,
}

#[derive(Debug, Deserialize)]
struct PutCssRequest {
    css: String,
}

fn settings() -> Vec<Setting> {
    vec![
        Setting::new("adminCss", "Admin CSS", SettingKind::Text)
            .describe("Global custom CSS applied across the installation."),
        Setting::new("allowUserCss", "Allow per-user CSS", SettingKind::Bool)
            .default_value(true)
            .describe("Let signed-in users save personal CSS overrides in Your settings."),
        Setting::new("maxBytes", "Maximum CSS size (bytes)", SettingKind::Number)
            .default_value(DEFAULT_MAX_BYTES as i64)
            .describe("Maximum allowed UTF-8 byte length for admin or per-user custom CSS."),
    ]
}

/// Strictly validates and sanitizes user-submitted CSS.
///
/// Rejects null bytes, `</style` closing tags, `<script` tags, and payloads
/// exceeding `max_bytes`.
pub fn sanitize_css_strict(raw: &str, max_bytes: usize) -> Result<String, PluginError> {
    if raw.contains('\0') {
        return Err(PluginError::BadRequest("CSS must not contain null bytes".into()));
    }
    let lower = raw.to_ascii_lowercase();
    if lower.contains("</style") || lower.contains("<script") {
        return Err(PluginError::BadRequest("CSS must not contain </style> or <script> tags".into()));
    }
    if raw.len() > max_bytes {
        return Err(PluginError::BadRequest(format!(
            "CSS exceeds maximum size of {max_bytes} bytes ({} bytes provided)",
            raw.len()
        )));
    }
    Ok(raw.to_string())
}

/// Defensively sanitizes admin CSS read from settings: strips null bytes and
/// dangerous HTML breakout sequences, and truncates cleanly to `max_bytes`.
pub fn sanitize_css_lossy(raw: &str, max_bytes: usize) -> String {
    let mut cleaned = raw.replace('\0', "");
    // Strip any case-insensitive `</style` or `<script` occurrences.
    for needle in ["</style", "<script"] {
        while let Some(idx) = cleaned.to_ascii_lowercase().find(needle) {
            cleaned.replace_range(idx..idx + needle.len(), "");
        }
    }
    if cleaned.len() > max_bytes {
        let mut end = max_bytes;
        while end > 0 && !cleaned.is_char_boundary(end) {
            end -= 1;
        }
        cleaned.truncate(end);
    }
    cleaned
}

fn require_own_settings() -> Result<(), PluginError> {
    let caller = runtime::caller().ok_or_else(|| PluginError::Forbidden("sign in to manage custom CSS".into()))?;
    if !(caller.may("own_settings") || caller.may("admin")) {
        return Err(PluginError::Forbidden("own_settings permission required".into()));
    }
    Ok(())
}

/// The user's own CSS, empty when they have none.
async fn read_user_css(cfg: &CssConfig) -> Result<String, PluginError> {
    let Some(host) = runtime::host() else {
        return Ok(String::new());
    };
    let kept = host.user_store().get::<StoredUserCss>(COLLECTION, USER_KEY).await.map_err(PluginError::upstream)?;
    Ok(kept.map(|d| sanitize_css_lossy(&d.value.css, cfg.max_bytes)).unwrap_or_default())
}

impl CustomCss {
    pub async fn app_with(&self, cfg: &CssConfig, req: AppRequest) -> Result<Value, PluginError> {
        match (req.method.as_str(), req.path.as_str()) {
            ("GET", "effective.css") => Ok(json!({ "css": effective_css(cfg).await })),
            ("GET", "config") => Ok(json!({
                "admin_css": cfg.admin_css,
                "allow_user_css": cfg.allow_user_css,
                "max_bytes": cfg.max_bytes,
            })),
            ("GET", "mine") => {
                require_own_settings()?;
                let user_css = read_user_css(cfg).await?;
                Ok(json!({
                    "css": user_css,
                    "admin_css": cfg.admin_css,
                    "allow_user_css": cfg.allow_user_css,
                    "max_bytes": cfg.max_bytes,
                }))
            }
            ("PUT" | "POST", "mine") => save_user_css(cfg, req.body).await,
            ("DELETE", "mine") | ("POST", "mine/reset") => reset_user_css().await,
            _ => Err(PluginError::BadRequest(format!("no route {} {}", req.method, req.path))),
        }
    }
}

/// The admin's CSS, then the user's (when users may have their own).
async fn effective_css(cfg: &CssConfig) -> String {
    let user_css = if cfg.allow_user_css && require_own_settings().is_ok() {
        // The admin's still applies.
        read_user_css(cfg).await.unwrap_or_else(|e| {
            palantarr_sdk::log::warn!(error = e; "a user's own CSS can't be read: shown without it");
            String::new()
        })
    } else {
        String::new()
    };
    combined(&cfg.admin_css, user_css)
}

/// `admin`'s CSS then `user`'s, each only if it has any.
fn combined(admin: &str, user: String) -> String {
    match (admin.trim().is_empty(), user.trim().is_empty()) {
        (true, true) => String::new(),
        (false, true) => admin.to_owned(),
        (true, false) => user,
        (false, false) => format!("{admin}\n{user}"),
    }
}

/// The host's store, or an error saying there's none.
fn store_host() -> Result<runtime::Host, PluginError> {
    runtime::host().ok_or_else(|| PluginError::Upstream("host store unavailable".into()))
}

/// Keeps the user's CSS, sanitized.
async fn save_user_css(cfg: &CssConfig, body: Option<Value>) -> Result<Value, PluginError> {
    require_own_settings()?;
    if !cfg.allow_user_css {
        return Err(PluginError::Forbidden("per-user custom CSS is disabled by the administrator".into()));
    }
    let body: PutCssRequest = body
        .ok_or_else(|| PluginError::BadRequest("JSON body required".into()))
        .and_then(|v| serde_json::from_value(v).map_err(|e| PluginError::BadRequest(format!("invalid body: {e}"))))?;
    let cleaned = sanitize_css_strict(&body.css, cfg.max_bytes)?;
    let _ = store_host()?
        .user_store()
        .put(COLLECTION, USER_KEY, &StoredUserCss { css: cleaned.clone() }, Expect::Any)
        .await
        .map_err(|e| PluginError::Upstream(e.to_string()))?;
    Ok(json!({ "ok": true, "css": cleaned, "bytes": cleaned.len() }))
}

/// Drops the user's CSS: an error if the store can't.
async fn reset_user_css() -> Result<Value, PluginError> {
    require_own_settings()?;
    store_host()?
        .user_store()
        .delete(COLLECTION, USER_KEY, Expect::Any)
        .await
        .map_err(|e| PluginError::Upstream(e.to_string()))?
        .map_err(|c| PluginError::Upstream(c.error))?;
    Ok(json!({ "ok": true, "css": "", "bytes": 0 }))
}

#[async_trait]
impl Plugin for CustomCss {
    fn manifest(&self) -> Manifest {
        Manifest {
            uses: vec![palantarr_sdk::uses::Use::Tools],
            id: ID.into(),
            name: "Custom CSS".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            fills: vec![
                Fill {
                    id: "theme".into(),
                    slot: "shell.theme".into(),
                    label: "Custom CSS".into(),
                    order: 90,
                    content: FillContent::Stylesheet { stylesheet: "theme.css".into() },
                    ..Default::default()
                },
                Fill {
                    id: "style".into(),
                    slot: "shell.style".into(),
                    label: "Custom CSS".into(),
                    order: 90,
                    content: FillContent::Stylesheet { stylesheet: "app/effective.css".into() },
                    ..Default::default()
                },
                Fill {
                    id: "custom-css".into(),
                    slot: "settings.section".into(),
                    label: "Custom CSS".into(),
                    order: 80,
                    content: FillContent::Component {
                        ui: Ui { module: "custom-css.js".into(), element: "palantarr-custom-css".into() },
                    },
                    needs: Some("own_settings".into()),
                    ..Default::default()
                },
            ],
            settings: settings(),
            docs: vec![
                Doc::operating("Custom CSS", "Custom CSS restyles palantarr with your own CSS."),
                Doc::administering("Custom CSS", "Configure admin-wide CSS overrides and per-user Custom CSS limits."),
            ],
            user_collections: vec![UserCollection::new(COLLECTION).labelled("Your own CSS")],
            ..Default::default()
        }
    }

    fn ui_file(&self, path: &str) -> Option<UiFile> {
        match path {
            "theme.css" => Some(UiFile::css(include_str!("../ui/theme.css"))),
            "custom-css.js" => Some(UiFile::module(include_str!("../ui/custom-css.js"))),
            _ => None,
        }
    }

    palantarr_sdk::guides!();

    async fn app(&self, req: AppRequest) -> Result<Value, PluginError> {
        self.app_with(&CssConfig::now(), req).await
    }
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(CustomCss, CustomCss);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_validates_and_serves_ui_and_docs() {
        let p = CustomCss;
        let m = p.manifest();
        assert_eq!(m.id, "custom-css");
        assert_eq!(m.problems(), Vec::<String>::new());
        assert_eq!(m.fills.len(), 3);
        assert_eq!(m.fills[0].slot, "shell.theme");
        assert_eq!(m.fills[1].slot, "shell.style");
        assert_eq!(m.fills[2].slot, "settings.section");

        let css = p.ui_file("theme.css").expect("theme.css should exist");
        assert_eq!(css.content_type, "text/css; charset=utf-8");
        assert!(p.ui_file("custom-css.js").is_some());
        assert!(p.doc_file("README.md").is_some());
        assert!(p.ui_file("missing.css").is_none());
    }

    #[test]
    fn the_admins_css_comes_before_the_users_each_only_if_given() {
        assert_eq!(super::combined(" ", "\n".into()), "");
        assert_eq!(super::combined("a{}", " ".into()), "a{}");
        assert_eq!(super::combined("", "b{}".into()), "b{}");
        assert_eq!(super::combined("a{}", "b{}".into()), "a{}\nb{}");
    }

    #[test]
    fn its_collection_is_one_the_server_allows() {
        assert!(palantarr_sdk::store_query::collection_ok(COLLECTION), "{COLLECTION}");
    }

    #[test]
    fn strict_sanitizer_rejects_unsafe_and_oversized_css() {
        assert_eq!(
            sanitize_css_strict(":root { --accent-primary: #fff; }", 1024).unwrap(),
            ":root { --accent-primary: #fff; }"
        );
        assert!(sanitize_css_strict("a { color: red; }\0", 1024).is_err());
        assert!(sanitize_css_strict("a {} </style><script>alert(1)</script>", 1024).is_err());
        assert!(sanitize_css_strict("a {} </STYLE>", 1024).is_err());
        assert!(sanitize_css_strict("a {} <SCRIPT>", 1024).is_err());
        assert!(sanitize_css_strict("abcdefghijk", 5).is_err());
    }

    #[test]
    fn lossy_sanitizer_strips_unsafe_sequences_and_truncates() {
        let out = sanitize_css_lossy("body{}\0</STYLE><ScRiPt>", 100);
        assert!(!out.contains('\0'));
        assert!(!out.to_ascii_lowercase().contains("</style"));
        assert!(!out.to_ascii_lowercase().contains("<script"));
        assert_eq!(sanitize_css_lossy("abcdef", 3), "abc");
    }
}
