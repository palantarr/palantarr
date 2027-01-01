//! Whitelabeling (`GET`/`PUT /api/v1/branding`, `GET /api/v1/branding/logo`)
//! and `shell.theme` stylesheet fills through a real server.

mod common;

use async_trait::async_trait;
use base64::Engine as _;
use palantarr_sdk::{
    Fill, FillContent, Manifest,
    runtime::{Plugin, UiFile},
};
use palantarr_server::branding::BrandingOverrides;
use serde_json::{Value, json};

const TINY_PNG_B64: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";

#[tokio::test]
async fn branding_defaults_admin_updates_clearing_and_rbac() {
    // require_auth = true: verify GET /api/v1/branding and /branding/logo work on boot without auth.
    let server = common::Server::start(None, true).await;
    let http = reqwest::Client::new();

    let boot_res = http.get(format!("{}/api/v1/branding", server.ui)).send().await.unwrap();
    assert_eq!(boot_res.status().as_u16(), 200);
    let boot: Value = boot_res.json().await.unwrap();
    assert_eq!(boot["app_name"], "palantarr");
    assert_eq!(boot["has_custom_logo"], false);
    assert_eq!(boot["logo_animation"], "hover");
    assert_eq!(boot["app_name_locked"], false);
    assert_eq!(boot["logo_locked"], false);

    // No custom logo yet -> 404.
    let no_logo = http.get(format!("{}/api/v1/branding/logo", server.ui)).send().await.unwrap();
    assert_eq!(no_logo.status().as_u16(), 404);

    // Establish admin (ada) and regular user (bo).
    for who in ["ada@example.com", "bo@example.com"] {
        http.get(format!("{}/api/v1/me", server.ui)).header("X-Auth-Request-Email", who).send().await.unwrap();
    }

    // Non-admin cannot update branding (403).
    let forbid = http
        .put(format!("{}/api/v1/branding", server.ui))
        .header("X-Auth-Request-Email", "bo@example.com")
        .json(&json!({ "app_name": "Nope" }))
        .send()
        .await
        .unwrap();
    assert_eq!(forbid.status().as_u16(), 403);

    // Invalid SVG with script is rejected (400).
    let evil_svg = base64::engine::general_purpose::STANDARD
        .encode(r#"<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>"#);
    let bad = http
        .put(format!("{}/api/v1/branding", server.ui))
        .header("X-Auth-Request-Email", "ada@example.com")
        .json(&json!({ "logo_data_url": format!("data:image/svg+xml;base64,{evil_svg}") }))
        .send()
        .await
        .unwrap();
    assert_eq!(bad.status().as_u16(), 400);

    // Admin sets name, PNG logo, logo_animation=always, and default_theme=dark.
    // Because a custom logo is active, effective logo_animation is suppressed to "off".
    let updated: Value = http
        .put(format!("{}/api/v1/branding", server.ui))
        .header("X-Auth-Request-Email", "ada@example.com")
        .json(&json!({
            "app_name": "Media Hub",
            "logo_data_url": format!("data:image/png;base64,{TINY_PNG_B64}"),
            "logo_animation": "always",
            "default_theme": "dark"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(updated["app_name"], "Media Hub");
    assert_eq!(updated["has_custom_logo"], true);
    assert!(updated["logo_url"].as_str().unwrap().starts_with("/api/v1/branding/logo?v="));
    assert_eq!(updated["logo_animation"], "off", "animation must be suppressed when custom logo is active");
    assert_eq!(updated["stored_logo_animation"], "always");
    assert_eq!(updated["default_theme"], "dark");

    // Logo endpoint serves the PNG with nosniff + cache headers (no auth required).
    let logo_res = http.get(format!("{}/api/v1/branding/logo", server.ui)).send().await.unwrap();
    assert_eq!(logo_res.status().as_u16(), 200);
    assert_eq!(logo_res.headers().get("content-type").unwrap(), "image/png");
    assert_eq!(logo_res.headers().get("x-content-type-options").unwrap(), "nosniff");
    assert!(logo_res.headers().get("cache-control").unwrap().to_str().unwrap().contains("max-age="));

    // Clearing the logo restores default logo and re-activates stored logo_animation ("always").
    // Clearing app_name restores "palantarr".
    let cleared: Value = http
        .put(format!("{}/api/v1/branding", server.ui))
        .header("X-Auth-Request-Email", "ada@example.com")
        .json(&json!({ "app_name": "", "clear_logo": true, "default_theme": "" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(cleared["app_name"], "palantarr");
    assert_eq!(cleared["has_custom_logo"], false);
    assert!(cleared.get("logo_url").is_none());
    assert_eq!(cleared["logo_animation"], "always");
    assert!(cleared.get("default_theme").is_none());
}

#[tokio::test]
async fn branding_env_overrides_win_and_lock_fields() {
    let store = palantarr_store::Store::in_memory().await.unwrap();
    let registry = palantarr_server::registry::Registry::new();
    let state = palantarr_server::api::AppState::new(registry, store, None, true)
        .with_login_secret(common::LOGIN_SECRET)
        .with_branding_overrides(BrandingOverrides {
            app_name: Some("Acme Media".into()),
            app_logo: Some("https://cdn.example.com/acme.png".into()),
        });
    let base = common::spawn(palantarr_server::api::router(state)).await;
    let http = reqwest::Client::new();
    http.get(format!("{base}/api/v1/me")).header("X-Auth-Request-Email", "ada@example.com").send().await.unwrap();

    let view: Value = http.get(format!("{base}/api/v1/branding")).send().await.unwrap().json().await.unwrap();
    assert_eq!(view["app_name"], "Acme Media");
    assert_eq!(view["app_name_locked"], true);
    assert_eq!(view["logo_locked"], true);
    assert_eq!(view["has_custom_logo"], true);
    assert_eq!(view["logo_url"], "https://cdn.example.com/acme.png");
    assert_eq!(view["logo_animation"], "off");

    // Trying to overwrite env-locked fields returns 409 Conflict.
    let conflict_name = http
        .put(format!("{base}/api/v1/branding"))
        .header("X-Auth-Request-Email", "ada@example.com")
        .json(&json!({ "app_name": "Other" }))
        .send()
        .await
        .unwrap();
    assert_eq!(conflict_name.status().as_u16(), 409);

    let conflict_logo = http
        .put(format!("{base}/api/v1/branding"))
        .header("X-Auth-Request-Email", "ada@example.com")
        .json(&json!({ "clear_logo": true }))
        .send()
        .await
        .unwrap();
    assert_eq!(conflict_logo.status().as_u16(), 409);

    // Updating unlocked fields (default_theme) still works.
    let ok = http
        .put(format!("{base}/api/v1/branding"))
        .header("X-Auth-Request-Email", "ada@example.com")
        .json(&json!({ "default_theme": "light" }))
        .send()
        .await
        .unwrap();
    assert_eq!(ok.status().as_u16(), 200);
    let after: Value = ok.json().await.unwrap();
    assert_eq!(after["default_theme"], "light");
}

struct NordTheme;

#[async_trait]
impl Plugin for NordTheme {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "nord-theme".into(),
            name: "Nord Theme".into(),
            version: "1.0.0".into(),
            fills: vec![Fill {
                id: "nord".into(),
                slot: "shell.theme".into(),
                label: "Nord".into(),
                content: FillContent::Stylesheet { stylesheet: "nord.css".into() },
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    fn ui_file(&self, path: &str) -> Option<UiFile> {
        match path {
            "nord.css" => Some(UiFile::css(":root { --accent-primary: #88c0d0; }\n")),
            _ => None,
        }
    }
}

#[tokio::test]
async fn shell_theme_stylesheet_fill_merges_into_contributions_and_proxies_css_safely() {
    let server = common::Server::start(None, false).await;
    assert!(server.register(NordTheme, None).await.status().is_success());

    let http = reqwest::Client::new();
    let contrib: Value =
        http.get(format!("{}/api/v1/contributions", server.ui)).send().await.unwrap().json().await.unwrap();

    // `shell.theme` slot accepts `stylesheet`.
    let slot =
        contrib["slots"].as_array().unwrap().iter().find(|s| s["id"] == "shell.theme").expect("shell.theme slot");
    assert_eq!(slot["accepts"], json!(["stylesheet"]));

    // Plugin's stylesheet fill is present in contributions.
    let fill = contrib["fills"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["plugin"] == "nord-theme" && f["id"] == "nord")
        .expect("nord theme fill");
    assert_eq!(fill["slot"], "shell.theme");
    assert_eq!(fill["content"], json!({ "kind": "stylesheet", "stylesheet": "nord.css" }));

    // Stylesheet is served with text/css; charset=utf-8 and nosniff.
    let css = http.get(format!("{}/api/v1/plugins/nord-theme/ui/nord.css", server.ui)).send().await.unwrap();
    assert_eq!(css.status().as_u16(), 200);
    assert_eq!(css.headers().get("content-type").unwrap(), "text/css; charset=utf-8");
    assert_eq!(css.headers().get("x-content-type-options").unwrap(), "nosniff");
    assert!(css.text().await.unwrap().contains("--accent-primary: #88c0d0"));
}

#[tokio::test]
async fn branding_logo_validates_webp_svg_size_cap_and_external_redirect() {
    let server = common::Server::start(None, true).await;
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    http.get(format!("{}/api/v1/me", server.ui))
        .header("X-Auth-Request-Email", "ada@example.com")
        .send()
        .await
        .unwrap();

    // Oversized PNG (> 256 KiB) rejected with 400.
    let mut big_png = b"\x89PNG\r\n\x1a\n".to_vec();
    big_png.resize(palantarr_server::branding::LOGO_MAX_BYTES + 1, 0);
    let big_b64 = base64::engine::general_purpose::STANDARD.encode(&big_png);
    let too_big = http
        .put(format!("{}/api/v1/branding", server.ui))
        .header("X-Auth-Request-Email", "ada@example.com")
        .json(&json!({ "logo_data_url": format!("data:image/png;base64,{big_b64}") }))
        .send()
        .await
        .unwrap();
    assert_eq!(too_big.status().as_u16(), 400);

    // Corrupted PNG header rejected with 400.
    let fake_png = base64::engine::general_purpose::STANDARD.encode(b"not a png");
    let bad_hdr = http
        .put(format!("{}/api/v1/branding", server.ui))
        .header("X-Auth-Request-Email", "ada@example.com")
        .json(&json!({ "logo_data_url": format!("data:image/png;base64,{fake_png}") }))
        .send()
        .await
        .unwrap();
    assert_eq!(bad_hdr.status().as_u16(), 400);

    // Valid WebP accepted and served with image/webp.
    let webp_b64 = base64::engine::general_purpose::STANDARD.encode(b"RIFF\x04\x00\x00\x00WEBP");
    let ok_webp = http
        .put(format!("{}/api/v1/branding", server.ui))
        .header("X-Auth-Request-Email", "ada@example.com")
        .json(&json!({ "logo_data_url": format!("data:image/webp;base64,{webp_b64}") }))
        .send()
        .await
        .unwrap();
    assert_eq!(ok_webp.status().as_u16(), 200);
    let webp_res = http.get(format!("{}/api/v1/branding/logo", server.ui)).send().await.unwrap();
    assert_eq!(webp_res.status().as_u16(), 200);
    assert_eq!(webp_res.headers().get("content-type").unwrap(), "image/webp");

    // Valid SVG accepted and served with sandboxed CSP + nosniff.
    let svg_b64 = base64::engine::general_purpose::STANDARD
        .encode(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><rect width="16" height="16"/></svg>"#);
    let ok_svg = http
        .put(format!("{}/api/v1/branding", server.ui))
        .header("X-Auth-Request-Email", "ada@example.com")
        .json(&json!({ "logo_data_url": format!("data:image/svg+xml;base64,{svg_b64}") }))
        .send()
        .await
        .unwrap();
    assert_eq!(ok_svg.status().as_u16(), 200);
    let svg_res = http.get(format!("{}/api/v1/branding/logo", server.ui)).send().await.unwrap();
    assert_eq!(svg_res.status().as_u16(), 200);
    assert_eq!(svg_res.headers().get("content-type").unwrap(), "image/svg+xml");
    assert_eq!(svg_res.headers().get("content-security-policy").unwrap(), "default-src 'none'; sandbox");

    // External HTTPS logo URL redirects 307 from /api/v1/branding/logo.
    let ok_ext = http
        .put(format!("{}/api/v1/branding", server.ui))
        .header("X-Auth-Request-Email", "ada@example.com")
        .json(&json!({ "logo_data_url": "https://cdn.example.com/brand.png" }))
        .send()
        .await
        .unwrap();
    assert_eq!(ok_ext.status().as_u16(), 200);
    let redir = http.get(format!("{}/api/v1/branding/logo", server.ui)).send().await.unwrap();
    assert_eq!(redir.status().as_u16(), 307);
    assert_eq!(redir.headers().get("location").unwrap(), "https://cdn.example.com/brand.png");
}
