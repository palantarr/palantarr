//! WebKitGTK: a page that failed for its certificate is loaded again, that
//! certificate let through for that host alone.
//!
//! Only a page is asked about. What a page reads from another address (a
//! media address with a certificate of its own) goes by what the system
//! trusts, whatever the user said.

use webkit2gtk::{WebContextExt as _, WebViewExt as _, gio::prelude::TlsCertificateExt as _};

use super::WindowTrust;

/// Has `view` ask `trust` of what it refuses.
pub fn watch(view: &tauri::webview::PlatformWebview, trust: WindowTrust) -> Result<(), String> {
    view.inner().connect_load_failed_with_tls_errors(move |view, uri, cert, _| {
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
        if !trust.takes(&host, &leaf, &rest) {
            return false;
        }
        // WebKit has its hosts without an IPv6 address's brackets.
        context.allow_tls_certificate_for_host(cert, host.trim_start_matches('[').trim_end_matches(']'));
        view.load_uri(uri);
        true
    });
    Ok(())
}

/// WebKit has no way to: what was let through is, for its host, until the
/// app is closed.
pub fn forget(_: &tauri::webview::PlatformWebview) -> Result<(), String> {
    Ok(())
}
