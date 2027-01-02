//! The palantarr app: the web UI (`web/`) in a native window, on desktop
//! and phones alike. On desktop and Android it also embeds
//! `palantarr-server` (`embedded`), so it runs with no server elsewhere;
//! iOS opens a server's own page instead, where that server's login applies.
//!
//! On first start the app's page asks what this device is (`device`): the
//! server, or a client opening another server's page. A client starts no
//! embedded server, unless it keeps a copy of its server on this device:
//! then the embedded server follows that server, and the page talks to it.

#[cfg(desktop)]
mod browser;
#[cfg(not(target_os = "ios"))]
mod device;
#[cfg(not(target_os = "ios"))]
mod embedded;
#[cfg(not(target_os = "ios"))]
mod probe;
#[cfg(not(target_os = "ios"))]
mod sign_in;
#[cfg(not(target_os = "ios"))]
mod suits;
#[cfg(not(target_os = "ios"))]
mod window_trust;

#[cfg(not(target_os = "ios"))]
use tauri::Manager;
use tauri::{WebviewUrl, WebviewWindowBuilder};

/// Where the app keeps its data: on Android, `palantarr` in the app's own
/// data folder (removed with the app); elsewhere as
/// [`embedded::resolve_data_dir`] says (portable beside the executable).
#[cfg(not(target_os = "ios"))]
fn data_dir(app: &tauri::App) -> Result<std::path::PathBuf, String> {
    #[cfg(target_os = "android")]
    return app
        .path()
        .app_data_dir()
        .map(|dir| dir.join("palantarr"))
        .map_err(|e| format!("the app's data folder: {e}"));
    #[cfg(not(target_os = "android"))]
    {
        let _ = app;
        embedded::resolve_data_dir()
    }
}

/// What this device is, asked and kept by the app's page over its
/// endpoint; the embedded server started now if it's the server.
#[cfg(not(target_os = "ios"))]
fn device(app: &tauri::App) -> Option<device::Endpoint> {
    let dir = data_dir(app);
    if let Err(e) = &dir {
        tracing::error!(error = %e, "no data folder: the choice can't be kept");
    }
    let lent = lent(app);
    let start = move |dir: &std::path::Path, follows: Option<palantarr_server::follow::Follow>| {
        embedded::start_embedded_server(dir, follows, lent.clone())
    };
    let device = device::Device::open(dir, Box::new(start), watcher(app));
    device::serve(device, home(app))
        .inspect_err(|e| tracing::error!(error = %e, "the device's endpoint didn't start"))
        .ok()
}

/// Asks to reach the home network, for a server on it: on Android, whose
/// version 17 has the user allow it.
#[cfg(not(target_os = "ios"))]
fn home(app: &tauri::App) -> probe::Home {
    #[cfg(target_os = "android")]
    return palantarr_android::Apps::of(app.handle()).map(
        |android| -> std::sync::Arc<dyn Fn() -> bool + Send + Sync> {
            std::sync::Arc::new(move || {
                // Not told: looked for anyway, and what's wrong said by that.
                let said = android.ask_home_network();
                said.inspect_err(|e| tracing::error!(error = %e, "the home network couldn't be asked for"))
                    .unwrap_or(true)
            })
        },
    );
    #[cfg(not(target_os = "android"))]
    {
        let _ = app;
        None
    }
}

/// Told when this device serves: on Android, the foreground service that
/// keeps it serving with the screen off, and its notification.
#[cfg(not(target_os = "ios"))]
fn watcher(app: &tauri::App) -> device::Watcher {
    #[cfg(target_os = "android")]
    return Box::new(palantarr_android::serving(app.handle()));
    #[cfg(not(target_os = "android"))]
    {
        let _ = app;
        Box::new(|_| {})
    }
}

/// What the embedded server has of the device on Android, through the
/// app's Android plugin: its apps, for the launcher to start by intent,
/// whether its network is metered, and the foreground service while it
/// fetches. Nothing elsewhere: the launcher runs files, the network isn't
/// known, and an app out of sight runs on.
#[cfg(not(target_os = "ios"))]
fn lent(app: &tauri::App) -> embedded::Lent {
    #[cfg(target_os = "android")]
    return match palantarr_android::Apps::of(app.handle()) {
        Some(apps) => {
            let device = std::sync::Arc::new(AndroidDevice(apps));
            let fetching = std::sync::Arc::new(palantarr_android::fetching(app.handle()));
            embedded::Lent { apps: Some(device.clone()), network: Some(device), fetching: Some(fetching) }
        }
        None => embedded::Lent::default(),
    };
    #[cfg(not(target_os = "android"))]
    {
        let _ = app;
        embedded::Lent::default()
    }
}

/// The device as the Android plugin has it, as the server asks it.
#[cfg(target_os = "android")]
struct AndroidDevice(palantarr_android::Apps<tauri::Wry>);

#[cfg(target_os = "android")]
impl palantarr_server::offline::Network for AndroidDevice {
    fn metered(&self) -> Option<bool> {
        let said = self.0.metered();
        said.inspect_err(|e| tracing::warn!(error = %e, "the device didn't say whether its network is metered")).ok()
    }
}

#[cfg(target_os = "android")]
impl palantarr_server::launcher::Apps for AndroidDevice {
    fn signer(&self, package: &str) -> Result<String, String> {
        self.0.signer(package)
    }

    fn start(&self, intent: &palantarr_sdk::Intent) -> Result<(), String> {
        self.0.start(intent)
    }
}

/// The server's logging (`RUST_LOG`, `PALANTARR_LOG_FORMAT`, OTLP), sent on
/// as the app ends. Android passes stdout to logcat.
#[cfg(not(target_os = "ios"))]
struct Telemetry(std::sync::Mutex<Option<palantarr_sdk::telemetry::TelemetryGuard>>);

/// The app's end: the embedded server drains (requests in flight, running
/// jobs), then what telemetry holds is sent. On exit, and on Android from
/// the serving notification's Stop.
#[cfg(not(target_os = "ios"))]
fn shut_down<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    if let Some(device) = app.try_state::<device::Endpoint>() {
        device.stop();
    }
    if let Some(telemetry) = app.try_state::<Telemetry>() {
        drop(telemetry.0.lock().ok().and_then(|mut t| t.take()));
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default();
    #[cfg(not(target_os = "ios"))]
    let app = app.manage(Telemetry(std::sync::Mutex::new(Some(palantarr_server::start::telemetry()))));
    // Android's side: HTTPS through the system's trust store, the manifest's
    // permissions and network config, and the foreground service.
    #[cfg(target_os = "android")]
    let app = app.plugin(palantarr_android::init(shut_down));
    let app = app
        .setup(|app| {
            #[cfg(not(target_os = "ios"))]
            let device = device(app);
            #[cfg(not(target_os = "ios"))]
            let init_script = init_script(device.as_ref().map(|d| (d.url.as_str(), d.token.as_str())));
            #[cfg(target_os = "ios")]
            let init_script = init_script(None);
            // The window's title is the page's: whatever page it shows, the
            // app's or a server's, with no command for a page to call.
            // On Windows and Android, `https://tauri.localhost`: the server
            // trusts the app's origin, and `http://` there is any page on
            // loopback port 80.
            #[cfg(desktop)]
            let trust = device.as_ref().and_then(device::Endpoint::window).unwrap_or_default();
            let win = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("app.html".into()))
                .use_https_scheme(true)
                .initialization_script(&init_script)
                .on_document_title_changed(move |window, title| {
                    #[cfg(desktop)]
                    if !title.trim().is_empty() {
                        let _ = window.set_title(&trust.titled(title.trim()));
                    }
                    #[cfg(mobile)]
                    let _ = (window, title);
                });
            #[cfg(desktop)]
            let opener = app.handle().clone();
            #[cfg(desktop)]
            let (width, height) = window_size(work_area(app));
            #[cfg(desktop)]
            let win = win
                .on_new_window(move |url, _| {
                    browser::open(&opener, &url);
                    tauri::webview::NewWindowResponse::Deny
                })
                .title(
                    device
                        .as_ref()
                        .and_then(device::Endpoint::app_name)
                        .unwrap_or_else(|| palantarr_server::branding::DEFAULT_APP_NAME.to_owned()),
                )
                .inner_size(width, height);
            let win = win.build()?;
            #[cfg(target_os = "ios")]
            let _ = win;
            #[cfg(not(target_os = "ios"))]
            if let Some(device) = device {
                if let Some(trust) = device.window() {
                    #[cfg(desktop)]
                    trust.watch(&win);
                    #[cfg(target_os = "android")]
                    trust.watch(win.app_handle());
                }
                app.manage(device);
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("palantarr failed to start");
    app.run(|app, event| {
        #[cfg(not(target_os = "ios"))]
        if let tauri::RunEvent::Exit = event {
            shut_down(app);
        }
        #[cfg(target_os = "ios")]
        let _ = (app, event);
    });
}

/// The part of the main screen no taskbar or panel is on, by the size its
/// windows are drawn at; none if the system doesn't say.
#[cfg(desktop)]
fn work_area(app: &tauri::App) -> Option<(f64, f64)> {
    // Not every desktop says which screen is the main one.
    let main = app.primary_monitor().ok().flatten();
    let screen = main.or_else(|| app.available_monitors().ok()?.into_iter().next())?;
    let area = screen.work_area().size.to_logical::<f64>(screen.scale_factor());
    Some((area.width, area.height))
}

/// How large the window opens: 1200 by 780, or what fits in `area` with
/// its title bar.
#[cfg(desktop)]
fn window_size(area: Option<(f64, f64)>) -> (f64, f64) {
    /// Room for a title bar, which the window's size leaves out.
    const TITLE_BAR: f64 = 40.0;
    /// One that's no screen: said by a system that doesn't know.
    const LEAST: f64 = 200.0;
    let (width, height) = (1200.0, 780.0);
    match area {
        Some((w, h)) if w > LEAST && h > LEAST => (w.min(width), (h - TITLE_BAR).min(height)),
        _ => (width, height),
    }
}

/// Where the app's own pages are served: Tauri's custom protocol, which
/// Windows and Android reach over `https://tauri.localhost`.
const HOME: &str = if cfg!(any(windows, target_os = "android")) {
    "https://tauri.localhost/app.html"
} else {
    "tauri://localhost/app.html"
};

/// Runs before every page the window opens, the app's own and a remote
/// server's alike: it tells the page it's inside the app, where the
/// app's home is, and whether its window `marks` a server that isn't checked
/// itself, over whatever page it shows. The device's endpoint (its address
/// and token) is only given to the app's own pages: a remote server's page
/// never holds it.
fn init_script(device: Option<(&str, &str)>) -> String {
    let device = match device {
        Some((url, token)) => format!(
            "if (location.origin === home.origin) window.__PALANTARR_SHELL__.device = {{ url: {url:?}, token: {token:?} }};"
        ),
        None => String::new(),
    };
    format!(
        "(function () {{ window.__PALANTARR_SHELL__ = {{ home: {HOME:?}, marks: {} }}; var home = new URL({HOME:?}); {device} }})();",
        cfg!(target_os = "android")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_fits_the_screen_beside_its_taskbar() {
        assert_eq!(window_size(Some((1920.0, 1040.0))), (1200.0, 780.0));
        // A handheld's screen, 1280 by 800, less a panel 44 high.
        assert_eq!(window_size(Some((1280.0, 756.0))), (1200.0, 716.0));
        assert_eq!(window_size(Some((1024.0, 600.0))), (1024.0, 560.0));
        for unknown in [None, Some((0.0, 0.0))] {
            assert_eq!(window_size(unknown), (1200.0, 780.0));
        }
    }

    #[test]
    fn every_page_knows_the_home_and_only_home_gets_the_device() {
        let with = init_script(Some(("http://127.0.0.1:5050", "t0ken")));
        assert!(with.contains(&format!("__PALANTARR_SHELL__ = {{ home: {HOME:?}, marks: false }}")), "{with}");
        assert!(with.contains("if (location.origin === home.origin) window.__PALANTARR_SHELL__.device"), "{with}");
        assert!(with.contains(r#"{ url: "http://127.0.0.1:5050", token: "t0ken" }"#), "{with}");
        let without = init_script(None);
        assert!(without.contains("__PALANTARR_SHELL__") && !without.contains("device"), "{without}");
    }
}
