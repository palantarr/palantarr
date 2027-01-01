//! A plugin's UI files and its UI's calls to its backend, through a real
//! server's app port.

mod common;

use async_trait::async_trait;
use palantarr_sdk::{
    AppRequest, Doc, DocSection, Manifest,
    runtime::{Plugin, PluginError, UiFile, caller},
};
use serde_json::{Value, json};

/// An SVG is a document: opened on its own, its script runs.
const SHADY_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg"><script>alert(document.cookie)</script></svg>"#;

struct Shelf;

#[async_trait]
impl Plugin for Shelf {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "shelf".into(),
            name: "Shelf".into(),
            version: "0".into(),
            docs: vec![
                Doc {
                    id: "guide".into(),
                    label: "Shelf".into(),
                    path: "README.md".into(),
                    section: DocSection::Operating,
                    blurb: Some("Shelf guide.".into()),
                    needs: None,
                },
                Doc {
                    id: "admin".into(),
                    label: "Shelf admin".into(),
                    path: "admin.md".into(),
                    section: DocSection::Administering,
                    blurb: None,
                    needs: Some("manage_plugins".into()),
                },
            ],
            ..Default::default()
        }
    }
    fn ui_file(&self, path: &str) -> Option<UiFile> {
        match path {
            "shelf.js" => Some(UiFile::module("customElements.define('x-shelf', class extends HTMLElement {});")),
            "old.js" => Some(UiFile {
                content_type: "application/javascript",
                body: std::borrow::Cow::Borrowed(b"export const old = 1;"),
                tag: None,
            }),
            "shady.html" => Some(UiFile {
                content_type: "text/html",
                body: std::borrow::Cow::Borrowed(b"<script>alert(1)</script>"),
                tag: None,
            }),
            "shady.svg" => {
                Some(UiFile { content_type: "image/svg+xml", body: std::borrow::Cow::Borrowed(SHADY_SVG), tag: None })
            }
            _ => None,
        }
    }
    fn doc_file(&self, path: &str) -> Option<UiFile> {
        match path {
            "README.md" => Some(UiFile::markdown("# Shelf\n\nAll about shelves.\n")),
            "admin.md" => Some(UiFile::markdown("# Admin\n\nAdmins only.\n")),
            "shady.html" => Some(UiFile {
                content_type: "text/html",
                body: std::borrow::Cow::Borrowed(b"<script>alert(1)</script>"),
                tag: None,
            }),
            "shady.svg" => {
                Some(UiFile { content_type: "image/svg+xml", body: std::borrow::Cow::Borrowed(SHADY_SVG), tag: None })
            }
            _ => None,
        }
    }
    async fn app(&self, r: AppRequest) -> Result<Value, PluginError> {
        if r.path == "refuse" {
            return Err(PluginError::BadRequest("no".into()));
        }
        Ok(
            json!({"user": caller().map(|c| c.user), "method": r.method, "path": r.path, "query": r.query, "body": r.body}),
        )
    }
}

#[tokio::test]
async fn a_plugins_ui_files_come_through_the_app_port() {
    let s = common::Server::start(None, true).await;
    assert!(s.register(Shelf, None).await.status().is_success());
    let get = |path: &str| {
        reqwest::Client::new()
            .get(format!("{}/api/v1/plugins/{path}", s.ui))
            .header("X-Auth-Request-Email", "ada@example.com")
            .send()
    };
    let js = get("shelf/ui/shelf.js").await.unwrap();
    assert_eq!(js.status(), 200);
    assert!(js.text().await.unwrap().contains("x-shelf"));
    // Only types a UI file may be; HTML goes out as bytes, never as a page.
    let html = get("shelf/ui/shady.html").await.unwrap();
    assert_eq!(html.headers()["content-type"], "application/octet-stream");
    assert_eq!(get("shelf/ui/missing.js").await.unwrap().status(), 404);
    // Clients drop dot segments before sending; an empty one gets through.
    assert_eq!(get("shelf/ui/a//shelf.js").await.unwrap().status(), 400);
    assert_eq!(get("nobody/ui/shelf.js").await.unwrap().status(), 404);
    // Not without a user.
    let anonymous = reqwest::get(format!("{}/api/v1/plugins/shelf/ui/shelf.js", s.ui)).await.unwrap();
    assert_eq!(anonymous.status(), 401);
}

/// A plugin's script goes out as text, never as one the browser would run:
/// `script-src 'self'` would otherwise cover every plugin's code, so a page
/// (or an `srcdoc` frame) that injected a `<script src>` ran it as the app.
/// The shell imports a module from its text, by a `blob:` URL.
#[tokio::test]
async fn a_plugins_script_is_served_as_text_not_as_script() {
    let s = common::Server::start(None, true).await;
    assert!(s.register(Shelf, None).await.status().is_success());
    for path in ["shelf.js", "old.js"] {
        let js = reqwest::Client::new()
            .get(format!("{}/api/v1/plugins/shelf/ui/{path}", s.ui))
            .header("X-Auth-Request-Email", "ada@example.com")
            .send()
            .await
            .unwrap();
        assert_eq!(js.status(), 200, "{path}");
        assert_eq!(js.headers()["content-type"], "text/plain; charset=utf-8", "{path}");
        assert_eq!(js.headers()["x-content-type-options"], "nosniff", "{path}");
    }
}

/// A UI or doc file is tagged; one the browser kept, by its tag, is 304
/// with nothing sent, from the plugin through the server.
#[tokio::test]
async fn a_kept_ui_or_doc_file_is_not_sent_again() {
    let s = common::Server::start(None, true).await;
    assert!(s.register(Shelf, None).await.status().is_success());
    let get = |path: &str, kept: Option<&str>| {
        let req = reqwest::Client::new()
            .get(format!("{}/api/v1/plugins/shelf/{path}", s.ui))
            .header("X-Auth-Request-Email", "ada@example.com");
        match kept {
            Some(tag) => req.header("If-None-Match", tag),
            None => req,
        }
        .send()
    };
    for path in ["ui/shelf.js", "docs/README.md"] {
        let first = get(path, None).await.unwrap();
        assert_eq!(first.status(), 200, "{path}");
        assert_eq!(first.headers()["cache-control"], "no-cache", "{path}: asked again each time");
        let tag = first.headers()["etag"].to_str().unwrap().to_owned();
        let again = get(path, Some(&tag)).await.unwrap();
        assert_eq!(again.status(), 304, "{path}");
        assert_eq!(again.headers()["etag"], tag.as_str());
        assert!(again.bytes().await.unwrap().is_empty());
        assert_eq!(get(path, Some("\"other\"")).await.unwrap().status(), 200, "{path}: another tag");
    }
    let (js, md) = (get("ui/shelf.js", None).await.unwrap(), get("docs/README.md", None).await.unwrap());
    assert_ne!(js.headers()["etag"], md.headers()["etag"], "each file its own tag");
}

#[tokio::test]
async fn a_plugins_ui_calls_its_backend_for_the_user() {
    let s = common::Server::start(None, true).await;
    assert!(s.register(Shelf, None).await.status().is_success());
    let call = |method: reqwest::Method, path: &str| {
        reqwest::Client::new()
            .request(method, format!("{}/api/v1/plugins/shelf/app/{path}", s.ui))
            .header("X-Auth-Request-Email", "ada@example.com")
    };
    let got: Value = call(reqwest::Method::GET, "books/recent?limit=3").send().await.unwrap().json().await.unwrap();
    assert_eq!(
        got,
        json!({"user": "ada@example.com", "method": "GET", "path": "books/recent", "query": {"limit": "3"}, "body": null})
    );
    let posted: Value =
        call(reqwest::Method::POST, "notes").json(&json!({"text": "hi"})).send().await.unwrap().json().await.unwrap();
    assert_eq!((posted["method"].as_str(), &posted["body"]), (Some("POST"), &json!({"text": "hi"})));
    // The plugin's own refusal, as it gave it.
    let refused = call(reqwest::Method::GET, "refuse").send().await.unwrap();
    assert_eq!(refused.status(), 422);
    assert_eq!(refused.json::<Value>().await.unwrap()["error"], "no");
}

#[tokio::test]
async fn a_plugins_docs_come_through_the_app_port() {
    let s = common::Server::start(None, true).await;
    assert!(s.register(Shelf, None).await.status().is_success());
    let get = |email: &str, path: &str| {
        reqwest::Client::new()
            .get(format!("{}/api/v1/plugins/{path}", s.ui))
            .header("X-Auth-Request-Email", email)
            .send()
    };
    let md = get("ada@example.com", "shelf/docs/README.md").await.unwrap();
    assert_eq!(md.status(), 200);
    assert_eq!(md.headers()["content-type"], "text/markdown");
    assert_eq!(md.headers()["x-content-type-options"], "nosniff");
    assert!(md.text().await.unwrap().contains("All about shelves."));

    // Admin (first user) can read admin.md; second user is forbidden.
    assert_eq!(get("ada@example.com", "shelf/docs/admin.md").await.unwrap().status(), 200);
    assert_eq!(get("bob@example.com", "shelf/docs/admin.md").await.unwrap().status(), 403);
    // However it is spelled: a plugin may find its files case-blind.
    assert_eq!(get("bob@example.com", "shelf/docs/ADMIN.md").await.unwrap().status(), 403);
    assert_eq!(get("bob@example.com", "shelf/docs/adm%69n.md").await.unwrap().status(), 403);

    // HTML goes out as bytes, never as a page.
    let html = get("ada@example.com", "shelf/docs/shady.html").await.unwrap();
    assert_eq!(html.headers()["content-type"], "application/octet-stream");

    assert_eq!(get("ada@example.com", "shelf/docs/missing.md").await.unwrap().status(), 404);
    assert_eq!(get("ada@example.com", "shelf/docs/a//README.md").await.unwrap().status(), 400);
    assert_eq!(get("ada@example.com", "nobody/docs/README.md").await.unwrap().status(), 404);

    let anonymous = reqwest::get(format!("{}/api/v1/plugins/shelf/docs/README.md", s.ui)).await.unwrap();
    assert_eq!(anonymous.status(), 401);
}

#[tokio::test]
async fn a_plugins_svg_runs_no_script_on_the_apps_origin() {
    let s = common::Server::start(None, true).await;
    assert!(s.register(Shelf, None).await.status().is_success());
    for area in ["ui", "docs"] {
        let r = reqwest::Client::new()
            .get(format!("{}/api/v1/plugins/shelf/{area}/shady.svg", s.ui))
            .header("X-Auth-Request-Email", "ada@example.com")
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200, "{area}");
        let csp =
            r.headers().get("content-security-policy").map(|v| v.to_str().unwrap().to_owned()).unwrap_or_default();
        assert!(csp.contains("default-src 'none'") && csp.contains("sandbox"), "{area}: {csp:?}");
        let disposition = r.headers().get("content-disposition").map(|v| v.to_str().unwrap().to_owned());
        assert!(disposition.is_some_and(|d| d.starts_with("attachment")), "{area}");
    }
}
