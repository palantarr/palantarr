//! WebView2: it says what it refused, a page's or anything a page reads, and
//! takes the answer for that host until it's told to forget.

use palantarr_server::certificates::in_file;
use webview2_com::{
    ClearServerCertificateErrorActionsCompletedHandler,
    Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_ALWAYS_ALLOW, COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_CANCEL,
        ICoreWebView2_14, ICoreWebView2ServerCertificateErrorDetectedEventArgs as Refused,
    },
    ServerCertificateErrorDetectedEventHandler, take_pwstr,
};
use windows::core::{Interface as _, PWSTR};

use super::WindowTrust;

/// Has `view` ask `trust` of what it refuses.
pub fn watch(view: &tauri::webview::PlatformWebview, trust: WindowTrust) -> Result<(), String> {
    let ask = ServerCertificateErrorDetectedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else { return Ok(()) };
        let takes = shown(&args).is_ok_and(|(host, chain)| match chain.split_first() {
            Some((leaf, rest)) => trust.takes(&host, leaf, rest),
            None => false,
        });
        // Refused is refused: WebView2's own page would offer to go on.
        let action = if takes {
            COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_ALWAYS_ALLOW
        } else {
            COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_CANCEL
        };
        // SAFETY: the event's own arguments, on the thread it came on.
        unsafe { args.SetAction(action) }
    }));
    let mut token = 0;
    // SAFETY: on the web view's thread, where `with_webview` runs this.
    unsafe { web_view(view)?.add_ServerCertificateErrorDetected(&ask, &raw mut token) }.map_err(|e| e.to_string())
}

/// Has `view` ask again of what it took.
pub fn forget(view: &tauri::webview::PlatformWebview) -> Result<(), String> {
    let done = ClearServerCertificateErrorActionsCompletedHandler::create(Box::new(|done| done));
    // SAFETY: as in `watch`.
    unsafe { web_view(view)?.ClearServerCertificateErrorActions(&done) }.map_err(|e| e.to_string())
}

fn web_view(view: &tauri::webview::PlatformWebview) -> Result<ICoreWebView2_14, String> {
    // SAFETY: as in `watch`.
    unsafe { view.controller().CoreWebView2() }.and_then(|v| v.cast()).map_err(|e| format!("WebView2 is too old: {e}"))
}

/// Who showed what was refused, and the certificates: its own first, then
/// those that signed it.
fn shown(args: &Refused) -> Result<(String, Vec<Vec<u8>>), String> {
    let text = |read: &dyn Fn(*mut PWSTR) -> windows::core::Result<()>| {
        let mut text = PWSTR::null();
        read(&raw mut text).map(|()| take_pwstr(text)).map_err(|e| e.to_string())
    };
    // SAFETY: each call writes a string it allocated, which `take_pwstr` frees.
    unsafe {
        let uri = text(&|to| args.RequestUri(to))?;
        let cert = args.ServerCertificate().map_err(|e| e.to_string())?;
        let mut pem = text(&|to| cert.ToPemEncoding(to))?;
        if let Ok(signers) = cert.PemEncodedIssuerCertificateChain() {
            let mut count = 0;
            signers.Count(&raw mut count).map_err(|e| e.to_string())?;
            for at in 0..count {
                pem.push_str(&text(&|to| signers.GetValueAtIndex(at, to))?);
            }
        }
        let host = reqwest::Url::parse(&uri).ok().and_then(|u| u.host_str().map(str::to_owned));
        Ok((host.ok_or("no host in its address")?, in_file(pem.as_bytes())?))
    }
}
