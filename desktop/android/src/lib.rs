//! The palantarr app's Android side, as a Tauri plugin so it needs nothing
//! in the generated Android project (`desktop/gen`, made by
//! `cargo tauri android init`): its Kotlin library (`android/`) brings the
//! manifest's permissions, the network security config and the serving
//! foreground service, and `rustls-platform-verifier`'s Kotlin half.
//!
//! - HTTPS: reqwest's rustls checks certificates with Android's own
//!   verifier, over JNI; it's initialised here, as the plugin loads, before
//!   the embedded server starts.
//! - Serving: while this device is the server, a `dataSync` foreground
//!   service keeps the process running with the screen off, its
//!   notification saying so, with a Stop action: the app's `on_stop`
//!   (the server drained), then the process ends.
//! - Its own certificate: what the WebView refuses of a server is asked of
//!   the app ([`certificates`]).
//! - Apps: the server's launcher reads an installed app's signing
//!   certificates and starts its intents through it ([`Apps`]).
//! - The network: whether it's metered, for the user's rules of what's
//!   kept offline (`Apps::metered`); and Android 17's permission to reach
//!   the home network, for a server on it (`Apps::ask_home_network`).
//!
//! On other targets it's an empty plugin.

use tauri::{
    AppHandle, Runtime,
    plugin::{Builder, TauriPlugin},
};

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "android")]
pub use android::{Apps, fetching, serving};
#[cfg(target_os = "android")]
mod certificates;
#[cfg(target_os = "android")]
pub use certificates::certificates;

/// The plugin, for `tauri::Builder::plugin`; `on_stop` is run when the
/// serving notification's Stop is pressed, before the process ends.
pub fn init<R: Runtime>(on_stop: fn(&AppHandle<R>)) -> TauriPlugin<R> {
    let plugin = Builder::new("android");
    #[cfg(target_os = "android")]
    let plugin = plugin.setup(move |app, api| android::setup(app, &api, on_stop));
    #[cfg(not(target_os = "android"))]
    let _ = on_stop;
    plugin.build()
}
