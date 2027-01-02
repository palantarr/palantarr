//! WebKit: its navigation delegate is asked of every certificate, a page's
//! or anything a page reads. wry's delegate leaves that to the system, so
//! the answer is added to its class.

use std::{ffi::c_void, ptr::NonNull, sync::OnceLock};

use block2::Block;
use objc2::{
    ffi::class_addMethod,
    msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject, Imp, Sel},
    sel,
};
use objc2_core_foundation::{CFArray, CFRetained};
use objc2_foundation::{
    NSURLAuthenticationChallenge, NSURLAuthenticationMethodServerTrust, NSURLCredential,
    NSURLSessionAuthChallengeDisposition,
};
use objc2_security::{SecCertificate, SecTrust};

use super::WindowTrust;

type Answer = Block<dyn Fn(NSURLSessionAuthChallengeDisposition, *mut NSURLCredential)>;

/// The one window's; the method added has nowhere of its own to keep it.
static TRUST: OnceLock<WindowTrust> = OnceLock::new();

/// Has `view` ask `trust` of what the system refuses.
pub fn watch(view: &tauri::webview::PlatformWebview, trust: WindowTrust) -> Result<(), String> {
    let _ = TRUST.set(trust); // told: one window, watched once
    let view = NonNull::new(view.inner().cast::<AnyObject>()).ok_or("there's no web view")?;
    let asked: unsafe extern "C-unwind" fn(
        NonNull<AnyObject>,
        Sel,
        NonNull<AnyObject>,
        NonNull<NSURLAuthenticationChallenge>,
        NonNull<Answer>,
    ) = challenged;
    // SAFETY: on the main thread, with the live WKWebView `with_webview`
    // gives. The method has the signature its selector is called with. WebKit
    // notes what a delegate answers as it's set, so it's set again.
    unsafe {
        let view = view.as_ref();
        let delegate: Option<Retained<AnyObject>> = msg_send![view, navigationDelegate];
        let delegate = delegate.ok_or("the web view has no navigation delegate")?;
        let added = class_addMethod(
            std::ptr::from_ref::<AnyClass>(delegate.class()).cast_mut(),
            sel!(webView:didReceiveAuthenticationChallenge:completionHandler:),
            std::mem::transmute::<*const c_void, Imp>(asked as *const c_void),
            c"v@:@@@?".as_ptr(),
        );
        if !added.as_bool() {
            return Err("the web view's delegate answers of certificates already".into());
        }
        let none: Option<&AnyObject> = None;
        let () = msg_send![view, setNavigationDelegate: none];
        let () = msg_send![view, setNavigationDelegate: &*delegate];
    }
    Ok(())
}

/// WebKit asks of each new connection: there's nothing to forget.
pub fn forget(_: &tauri::webview::PlatformWebview) -> Result<(), String> {
    Ok(())
}

unsafe extern "C-unwind" fn challenged(
    _: NonNull<AnyObject>,
    _: Sel,
    _: NonNull<AnyObject>,
    challenge: NonNull<NSURLAuthenticationChallenge>,
    answer: NonNull<Answer>,
) {
    // SAFETY: WebKit's own arguments, live for the call.
    let (challenge, answer) = unsafe { (challenge.as_ref(), answer.as_ref()) };
    match taken(challenge) {
        Some(credential) => {
            answer
                .call((NSURLSessionAuthChallengeDisposition::UseCredential, Retained::as_ptr(&credential).cast_mut()));
        }
        // The system's own answer: refused, if it doesn't trust it.
        None => answer.call((NSURLSessionAuthChallengeDisposition::PerformDefaultHandling, std::ptr::null_mut())),
    }
}

/// What lets the connection through, if the system refuses its certificate
/// and the user's word takes it.
fn taken(challenge: &NSURLAuthenticationChallenge) -> Option<Retained<NSURLCredential>> {
    let space = challenge.protectionSpace();
    // SAFETY: a constant of Foundation's.
    if *space.authenticationMethod() != *unsafe { NSURLAuthenticationMethodServerTrust } {
        return None;
    }
    // SAFETY: a server's trust, as its method says.
    let shown: Retained<SecTrust> = unsafe { msg_send![&*space, serverTrust] };
    // SAFETY: a live trust; no error asked for.
    if unsafe { shown.evaluate_with_error(std::ptr::null_mut()) } {
        return None;
    }
    // SAFETY: as above; an array of certificates, as Security has it.
    let chain: CFRetained<CFArray<SecCertificate>> = unsafe { CFRetained::cast_unchecked(shown.certificate_chain()?) };
    let mut chain: Vec<Vec<u8>> = chain.iter().map(|c| unsafe { c.data() }.to_vec()).collect();
    if chain.is_empty() {
        return None;
    }
    let leaf = chain.remove(0);
    TRUST.get()?.takes(&space.host().to_string(), &leaf, &chain).then(|| {
        // SAFETY: a live trust.
        unsafe { msg_send![objc2::class!(NSURLCredential), credentialForTrust: &*shown] }
    })
}
