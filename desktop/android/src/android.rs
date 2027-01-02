//! JNI and the Kotlin plugin: the certificate verifier's initialisation,
//! the serving notices, the launcher's apps, and the network.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};

use jni::objects::JObject;
use serde::{Deserialize, Serialize};
use tauri::{
    AppHandle, Manager, Runtime,
    ipc::{Channel, InvokeResponseBody},
    plugin::{PluginApi, PluginHandle},
};

/// The Kotlin plugin's package and class.
const PACKAGE: &str = "io.github.palantarr.android";
const CLASS: &str = "AndroidPlugin";

/// What the app keeps running for, out of sight: the foreground service is
/// up for it. A device is a server or keeps a copy of one, never both.
#[derive(Debug, PartialEq)]
enum Busy {
    /// Serving, as the instance of this name.
    Serving(String),
    /// Fetching what's kept offline.
    Fetching,
    /// Nothing: the service stops.
    No,
}

/// Where the notices of it go: in order, to a thread of their own,
/// since a call into Kotlin waits on the main thread (and on the user,
/// when it asks for a permission).
struct Notices(mpsc::Sender<Busy>);

/// What the Kotlin plugin's `serve` is told.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Serve {
    /// The instance's name while serving.
    app_name: Option<String>,
    /// Whether it's fetching what's kept offline. Neither: the service stops.
    fetching: bool,
    /// Sent to when the notification's Stop is pressed.
    on_stop: Channel<InvokeResponseBody>,
}

/// Initialises the certificate verifier, then loads the Kotlin plugin.
pub(crate) fn setup<R: Runtime, C: serde::de::DeserializeOwned>(
    app: &AppHandle<R>,
    api: &PluginApi<R, C>,
    on_stop: fn(&AppHandle<R>),
) -> Result<(), Box<dyn std::error::Error>> {
    // Without it, the first TLS handshake panics its task: said, and the
    // app goes on without HTTPS.
    if let Err(e) = init_verifier() {
        tracing::error!(error = %e, "Android's certificate verifier isn't initialised: HTTPS will fail");
    }
    let plugin = api.register_android_plugin(PACKAGE, CLASS)?;
    app.manage(Apps(plugin.clone()));
    let (notices, received) = mpsc::channel();
    let (app_closing, stopped) = (app.clone(), Arc::new(AtomicBool::new(false)));
    let stopping = stopped.clone();
    // Answered once the app has stopped, for Kotlin to end the process:
    // not `exit`, whose C exit handlers abort the WebView's running threads.
    let on_stop = Channel::new(move |_| {
        tracing::info!("stopped from the serving notification: the app closes");
        stopping.store(true, Ordering::SeqCst);
        on_stop(&app_closing);
        Ok(())
    });
    let deliverer = move || deliver(&plugin, &received, &on_stop, &stopped);
    std::thread::Builder::new().name("android-service".into()).spawn(deliverer)?;
    app.manage(Notices(notices));
    Ok(())
}

/// The device's watcher: each start and stop of serving, sent on to the
/// Kotlin plugin.
pub fn serving<R: Runtime>(app: &AppHandle<R>) -> impl Fn(Option<&str>) + Send + Sync + 'static {
    let notify = notifier(app);
    move |app_name| notify(app_name.map_or(Busy::No, |name| Busy::Serving(name.to_owned())))
}

/// Each start and stop of fetching what's kept offline, sent on to the
/// Kotlin plugin.
pub fn fetching<R: Runtime>(app: &AppHandle<R>) -> impl Fn(bool) + Send + Sync + 'static {
    let notify = notifier(app);
    move |fetching| notify(if fetching { Busy::Fetching } else { Busy::No })
}

/// Sends what the app is busy with to the notices' thread.
fn notifier<R: Runtime>(app: &AppHandle<R>) -> impl Fn(Busy) + Send + Sync + 'static {
    let notices = app.try_state::<Notices>().map(|n| n.0.clone());
    if notices.is_none() {
        tracing::error!("the Android plugin didn't load: no foreground service");
    }
    move |busy| {
        if let Some(notices) = &notices
            && notices.send(busy).is_err()
        {
            tracing::error!("the notices' thread is gone");
        }
    }
}

/// The device, through the Kotlin plugin: for the server on it, an app's
/// signing certificates and starting an intent, for its launcher, and
/// whether the network is metered; for setup, reaching the home network. Each
/// call waits on the main thread: never make one there.
pub struct Apps<R: Runtime>(PluginHandle<R>);

#[derive(Serialize)]
struct Package<'a> {
    package: &'a str,
}

#[derive(Serialize)]
struct TrustNow<'a> {
    unchecked: Option<&'a str>,
    home: &'a str,
}

#[derive(Deserialize)]
struct Signer {
    sha256: String,
}

#[derive(Deserialize)]
struct Metered {
    metered: bool,
}

#[derive(Deserialize)]
struct Allowed {
    allowed: bool,
}

impl<R: Runtime> Apps<R> {
    /// The app's, once its plugin has loaded.
    pub fn of(app: &AppHandle<R>) -> Option<Apps<R>> {
        let apps = app.try_state::<Apps<R>>().map(|a| Apps(a.0.clone()));
        if apps.is_none() {
            tracing::error!("the Android plugin didn't load: no launcher");
        }
        apps
    }

    /// The SHA-256s of `package`'s signing certificates, in order,
    /// `,`-joined; why not.
    pub fn signer(&self, package: &str) -> Result<String, String> {
        let signer: Signer = self.0.run_mobile_plugin("signer", Package { package }).map_err(|e| e.to_string())?;
        Ok(signer.sha256)
    }

    /// Whether the network in use is metered, as Android has it (mobile
    /// data, a hotspot, or one the user marked); why it isn't known.
    pub fn metered(&self) -> Result<bool, String> {
        let said: Metered = self.0.run_mobile_plugin("metered", ()).map_err(|e| e.to_string())?;
        Ok(said.metered)
    }

    /// Asks the user to let the app reach the home network, unless they
    /// have or this Android doesn't ask: whether it may, once they've
    /// answered; why it isn't known.
    pub fn ask_home_network(&self) -> Result<bool, String> {
        let said: Allowed = self.0.run_mobile_plugin("askHomeNetwork", ()).map_err(|e| e.to_string())?;
        Ok(said.allowed)
    }

    /// Has the WebView ask again of the certificates it took, and marks
    /// `unchecked`, a server nothing is checked of, over every page until
    /// told otherwise: pressed, it opens `home` to choose again.
    pub fn trust_changed(&self, unchecked: Option<&str>, home: &str) -> Result<(), String> {
        let now = TrustNow { unchecked, home };
        self.0.run_mobile_plugin::<serde_json::Value>("trustChanged", now).map(drop).map_err(|e| e.to_string())
    }

    /// Starts `intent` (its `package`, `action`, and `activity`, `data`,
    /// `mime` and string `extras` where given); why not.
    pub fn start(&self, intent: &impl Serialize) -> Result<(), String> {
        self.0.run_mobile_plugin::<serde_json::Value>("startIntent", intent).map(drop).map_err(|e| e.to_string())
    }
}

/// Sends each notice to the Kotlin plugin's `serve`, in order; none once
/// the notification's Stop was pressed: the service stopped itself, and the
/// app's activity is going.
fn deliver<R: Runtime>(
    plugin: &PluginHandle<R>,
    notices: &mpsc::Receiver<Busy>,
    on_stop: &Channel<InvokeResponseBody>,
    stopped: &AtomicBool,
) {
    for busy in notices {
        if stopped.load(Ordering::SeqCst) {
            continue;
        }
        let said = format!("{busy:?}");
        let fetching = busy == Busy::Fetching;
        let app_name = if let Busy::Serving(name) = busy { Some(name) } else { None };
        let serve = Serve { app_name, fetching, on_stop: on_stop.clone() };
        match plugin.run_mobile_plugin::<serde_json::Value>("serve", serve) {
            Ok(_) => tracing::info!(busy = said, "the foreground service follows"),
            Err(e) => tracing::error!(error = %e, busy = said, "the foreground service didn't follow"),
        }
    }
}

/// Gives `rustls-platform-verifier` the JVM and the application's
/// Context, which tao keeps in `ndk-context` from the activity's creation.
fn init_verifier() -> Result<(), jni::errors::Error> {
    let android = ndk_context::android_context();
    // SAFETY: tao set both before the app's code runs: the process's JavaVM,
    // and a global reference to the application's Context it never deletes.
    let vm = unsafe { jni::JavaVM::from_raw(android.vm().cast()) };
    vm.attach_current_thread(|env| {
        // SAFETY: a global reference is valid on every thread; the wrapper
        // deletes nothing on drop, and the verifier takes its own global
        // reference to it.
        let context = unsafe { JObject::from_raw(env, android.context().cast()) };
        rustls_platform_verifier::android::init_with_env(env, context)
    })
}
