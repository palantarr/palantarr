//! Another site's page can't change anything: a browser says where a
//! request comes from (`Sec-Fetch-Site`, or `Origin`), and a write from
//! another site is refused. A body is JSON, so a form can't pose as one.
//! The desktop and mobile apps are their own origins, and allowed.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

async fn post(ui: &str, path: &str, headers: &[(&str, &str)], body: Option<(&str, &str)>) -> u16 {
    let mut req = reqwest::Client::new().post(format!("{ui}{path}"));
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    if let Some((kind, text)) = body {
        req = req.header("content-type", kind).body(text.to_owned());
    }
    req.send().await.unwrap().status().as_u16()
}

#[tokio::test]
async fn a_write_from_another_site_is_refused() {
    let s = common::Server::start(None, false).await;
    let fix = "/api/v1/doctor/fix/nothing";
    for from in [
        &[("sec-fetch-site", "cross-site")][..],
        &[("sec-fetch-site", "same-site")][..],
        &[("origin", "http://attacker.example")][..],
        &[("origin", "null")][..],
        // Whatever answers on loopback port 80 is at this origin.
        &[("sec-fetch-site", "cross-site"), ("origin", "http://tauri.localhost")][..],
    ] {
        assert_eq!(post(&s.ui, fix, from, None).await, 403, "{from:?}");
    }
    // This app's own page, the desktop app, and a client that isn't a
    // browser (it says nothing) get as far as the handler.
    for from in [
        &[("sec-fetch-site", "same-origin")][..],
        &[("sec-fetch-site", "cross-site"), ("origin", "tauri://localhost")][..],
        &[("sec-fetch-site", "cross-site"), ("origin", "https://tauri.localhost")][..],
        &[][..],
    ] {
        assert_ne!(post(&s.ui, fix, from, None).await, 403, "{from:?}");
    }
    // Reading is CORS's to guard.
    let read = reqwest::Client::new()
        .get(format!("{}/api/v1/health", s.ui))
        .header("sec-fetch-site", "cross-site")
        .send()
        .await
        .unwrap();
    assert_eq!(read.status(), 200);
}

#[tokio::test]
async fn another_site_cant_call_a_plugins_app_even_to_read() {
    // A plugin's app answers its own UI; a GET there is the plugin's code,
    // so another site's page can't make one either.
    let s = common::Server::start(None, false).await;
    let get = |headers: &'static [(&'static str, &'static str)]| {
        let mut req = reqwest::Client::new().get(format!("{}/api/v1/plugins/nobody/app/list", s.ui));
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        async move { req.send().await.unwrap().status().as_u16() }
    };
    assert_eq!(get(&[("sec-fetch-site", "cross-site")]).await, 403);
    assert_eq!(get(&[("origin", "http://attacker.example")]).await, 403);
    // This app's own page, and a client that isn't a browser: no such plugin.
    assert_eq!(get(&[("sec-fetch-site", "same-origin")]).await, 404);
    assert_eq!(get(&[]).await, 404);
}

#[tokio::test]
async fn without_sec_fetch_site_the_whole_origin_is_compared() {
    // A browser that sends only `Origin`: another port on the same name is
    // another site.
    let s = common::Server::start(None, false).await;
    let fix = "/api/v1/doctor/fix/nothing";
    let from = |origin, host| [("origin", origin), ("host", host)];
    for h in [
        from("http://palantarr.localhost:9999", "palantarr.localhost:8080"),
        from("http://a.example:8443", "a.example"),
        from("https://a.example", "a.example:80"),
        from("http://b.example:8080", "a.example:8080"),
    ] {
        assert_eq!(post(&s.ui, fix, &h, None).await, 403, "{h:?}");
    }
    for h in [
        from("http://palantarr.localhost:8080", "palantarr.localhost:8080"),
        from("https://a.example", "a.example"),
        from("https://A.example:443", "a.example"),
        from("http://a.example", "a.example:80"),
    ] {
        assert_ne!(post(&s.ui, fix, &h, None).await, 403, "{h:?}");
    }
}

#[tokio::test]
async fn a_body_that_isnt_json_is_refused() {
    // A plugin's app takes its body as it comes: a form posted as
    // `text/plain` would reach it as JSON.
    let s = common::Server::start(None, false).await;
    let app = "/api/v1/plugins/nobody/app/save";
    assert_eq!(post(&s.ui, app, &[], Some(("text/plain", r#"{"a":1}"#))).await, 415);
    assert_eq!(post(&s.ui, app, &[], Some(("application/x-www-form-urlencoded", "a=1"))).await, 415);
    assert_eq!(post(&s.ui, app, &[], Some(("multipart/form-data; boundary=x", "--x--"))).await, 415);
    // JSON, or no body at all, gets as far as the handler (no such plugin).
    assert_eq!(post(&s.ui, app, &[], Some(("application/json", r#"{"a":1}"#))).await, 404);
    assert_eq!(post(&s.ui, app, &[], Some(("application/merge-patch+json", r#"{"a":1}"#))).await, 404);
    assert_eq!(post(&s.ui, app, &[], None).await, 404);
    // A form with no fields has no body, but says it's a form.
    assert_eq!(post(&s.ui, app, &[], Some(("application/x-www-form-urlencoded", ""))).await, 415);
    assert_eq!(post(&s.ui, app, &[], Some(("text/plain", ""))).await, 415);
}

#[tokio::test]
async fn a_read_that_does_something_is_held_to_this_app_too() {
    // Opening a viewer asks its plugin to; the Doctor asked afresh asks
    // every plugin: another site's page can't make either happen.
    let s = common::Server::start(None, false).await;
    let get = |path: &'static str, headers: &'static [(&'static str, &'static str)]| {
        let mut req = reqwest::Client::new().get(format!("{}{path}", s.ui));
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        async move { req.send().await.unwrap().status().as_u16() }
    };
    for path in ["/api/v1/viewers/nobody/player/open?item=1", "/api/v1/doctor?fresh=true", "/api/v1/doctor"] {
        assert_eq!(get(path, &[("sec-fetch-site", "cross-site")]).await, 403, "{path}");
        assert_eq!(get(path, &[("origin", "http://attacker.example")]).await, 403, "{path}");
        assert_ne!(get(path, &[("sec-fetch-site", "same-origin")]).await, 403, "{path}");
        assert_ne!(get(path, &[]).await, 403, "{path}");
    }
}
