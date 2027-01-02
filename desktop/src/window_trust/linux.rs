//! WebKitGTK: it says what it refused, a page's or anything a page reads,
//! once that has failed. What's taken is let through from then on, that
//! certificate for that host alone: a page is loaded again here, and what a
//! page reads, it asks for again itself (`web/lib/media-address.js`).

use webkit2gtk::{
    WebContextExt as _, WebResourceExt as _, WebView, WebViewExt as _,
    gio::{TlsCertificate, prelude::TlsCertificateExt as _},
};

use super::WindowTrust;

/// Has `view` ask `trust` of what it refuses.
pub fn watch(view: &tauri::webview::PlatformWebview, trust: WindowTrust) -> Result<(), String> {
    let (view, parts) = (view.inner(), trust.clone());
    view.connect_load_failed_with_tls_errors(move |view, uri, cert, _| {
        let lets = let_through(view, &trust, uri, cert);
        if lets {
            view.load_uri(uri);
        }
        lets
    });
    view.connect_resource_load_started(move |view, part, _| {
        let (view, trust) = (view.clone(), parts.clone());
        part.connect_failed_with_tls_errors(move |part, cert, _| {
            if let Some(uri) = part.uri() {
                let_through(&view, &trust, &uri, cert);
            }
        });
    });
    Ok(())
}

/// Whether `trust` takes `cert`, refused at `uri`: then it's let through for
/// its host.
fn let_through(view: &WebView, trust: &WindowTrust, uri: &str, cert: &TlsCertificate) -> bool {
    let host = reqwest::Url::parse(uri).ok().and_then(|u| u.host_str().map(str::to_owned));
    let (Some(host), Some(leaf), Some(context)) = (host, cert.certificate(), view.context()) else {
        return false;
    };
    let mut rest = vec![];
    let mut by = cert.issuer();
    while let Some(issuer) = by {
        rest.extend(issuer.certificate().map(|der| der.to_vec()));
        by = issuer.issuer();
    }
    let takes = trust.takes(&host, &leaf, &rest);
    if takes {
        // WebKit has its hosts without an IPv6 address's brackets.
        context.allow_tls_certificate_for_host(cert, host.trim_start_matches('[').trim_end_matches(']'));
    }
    takes
}

/// WebKit has no way to: what was let through is, for its host, until the
/// app is closed.
pub fn forget(_: &tauri::webview::PlatformWebview) -> Result<(), String> {
    Ok(())
}
