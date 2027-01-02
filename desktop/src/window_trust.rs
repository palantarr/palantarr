//! The app's window and a server's own certificate: what the system's web
//! view refuses is asked of the one rule the app's calls go by
//! ([`palantarr_server::certificates`]), and refused on any doubt. Each
//! system asks in its own way, in a file of its own; Android's is in
//! `palantarr-android`.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use palantarr_server::certificates::Rule;

#[cfg(target_os = "linux")]
#[path = "window_trust/linux.rs"]
mod system;
#[cfg(target_os = "macos")]
#[path = "window_trust/macos.rs"]
mod system;
#[cfg(windows)]
#[path = "window_trust/windows.rs"]
mod system;

/// Has the window forget what it took before, and show what it's told now.
type Changed = Box<dyn Fn() + Send>;

/// Held by who is telling Kotlin of a change.
#[cfg(target_os = "android")]
static TELLING: Mutex<()> = Mutex::new(());

/// What the window takes of its server's certificates, as the user last
/// said; nothing, until they do.
#[derive(Clone, Default)]
pub struct WindowTrust {
    /// And the address of the server it's for.
    rule: Arc<Mutex<Option<(Rule, String)>>>,
    changed: Arc<Mutex<Option<Changed>>>,
}

impl WindowTrust {
    /// Goes by `rule`, said of `server`, from now on, whatever was taken
    /// before forgotten.
    pub fn follow(&self, rule: Rule, server: &str) {
        *locked(&self.rule) = Some((rule, server.to_owned()));
        if let Some(changed) = locked(&self.changed).as_ref() {
            changed();
        }
    }

    /// The server nothing is checked of, its host and any port.
    pub fn unchecked(&self) -> Option<String> {
        let rule = locked(&self.rule);
        let (_, server) = rule.as_ref().filter(|(rule, _)| rule.checks_nothing())?;
        Some(server.split_once("://").map_or(server.as_str(), |(_, host)| host).to_owned())
    }

    /// Whether the window takes `leaf`, shown by `host` with `rest` of its
    /// chain, which the system refused.
    pub fn takes(&self, host: &str, leaf: &[u8], rest: &[Vec<u8>]) -> bool {
        let takes = locked(&self.rule).as_ref().is_some_and(|(rule, _)| rule.takes(host, leaf, rest));
        if !takes {
            tracing::warn!(%host, "the window was shown a certificate that isn't trusted");
        }
        takes
    }

    /// `title`, saying so while nothing's checked.
    #[cfg(desktop)]
    pub fn titled(&self, title: &str) -> String {
        if self.unchecked().is_some() { format!("{title} (certificate not checked)") } else { title.to_owned() }
    }

    /// Has the system's web view in `window` ask here.
    #[cfg(desktop)]
    pub fn watch(&self, window: &tauri::WebviewWindow) {
        let trust = self.clone();
        let asked = window.with_webview(move |view| {
            if let Err(e) = system::watch(&view, trust) {
                tracing::error!(error = %e, "a server's own certificate can't be trusted in the window");
            }
        });
        if let Err(e) = asked {
            tracing::error!(error = %e, "the window's web view wasn't there to ask");
        }
        let window = window.clone();
        *locked(&self.changed) = Some(Box::new(move || {
            let forgot = window.with_webview(|view| {
                if let Err(e) = system::forget(&view) {
                    tracing::error!(error = %e, "the window may still take the certificates it did");
                }
            });
            if let Err(e) = forgot {
                tracing::error!(error = %e, "the window's web view wasn't there to forget");
            }
        }));
    }

    /// Has the web view ask here, through the app's Android plugin, which
    /// marks a server that isn't checked over whatever page is shown, a
    /// sign-in provider's too: a phone has no title to say it in.
    #[cfg(target_os = "android")]
    pub fn watch(&self, app: &tauri::AppHandle) {
        let trust = self.clone();
        palantarr_android::certificates(Box::new(move |host, leaf| trust.takes(host, leaf, &[])));
        let Some(android) = palantarr_android::Apps::of(app).map(Arc::new) else { return };
        let trust = self.clone();
        let changed: Changed = Box::new(move || {
            let (android, trust) = (android.clone(), trust.clone());
            // Kotlin answers on the main thread, which may be waiting here.
            // Each says what holds as it runs: the last says the last.
            std::thread::spawn(move || {
                let _in_turn = locked(&TELLING);
                if let Err(e) = android.trust_changed(trust.unchecked().as_deref(), crate::HOME) {
                    tracing::error!(error = %e, "the window may still take the certificates it did, or not be marked");
                }
            });
        });
        changed();
        *locked(&self.changed) = Some(changed);
    }
}

fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use palantarr_server::certificates::{Trust, testing::Authority};

    use super::*;

    #[test]
    fn the_window_goes_by_what_was_last_said_and_forgets_the_rest() {
        let (window, home) = (WindowTrust::default(), Authority::new("Home"));
        let leaf = home.signs("nas.example.com").0;
        let takes = || window.takes("nas.example.com", &leaf, &[]);
        assert!(!takes(), "nothing said yet");
        let (forgot, times) = (Arc::new(AtomicUsize::new(0)), |n: &AtomicUsize| n.load(Ordering::SeqCst));
        let count = forgot.clone();
        *locked(&window.changed) = Some(Box::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
        }));
        window.follow(
            Trust { authority: Some(home.pem()), ..Trust::default() }.rule().unwrap(),
            "https://nas.example.com",
        );
        assert!(takes());
        window.follow(Trust::default().rule().unwrap(), "");
        assert!(!takes(), "another server's is not this one's");
        assert_eq!(times(&forgot), 2);
        assert_eq!(window.titled("Home"), "Home");
        assert_eq!(window.unchecked(), None);
        window.follow(Trust { unchecked: true, ..Trust::default() }.rule().unwrap(), "https://nas.example.com:8443");
        assert_eq!(window.unchecked().as_deref(), Some("nas.example.com:8443"));
        assert!(takes() && window.titled("Home").contains("not checked"));
    }
}
