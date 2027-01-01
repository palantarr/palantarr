//! Links that leave the app: a page's new window (`window.open`, a
//! `_blank` link) is never one of the app's, but the address in this
//! machine's own browser. The page asks as it would of any browser, so
//! there's no command for it to call; when nothing here opens an address,
//! the page is told by an event (`web/lib/not-opened.js`).

use std::{
    ffi::{OsStr, OsString},
    path::Path,
    process::{Command, ExitStatus, Stdio},
    time::{Duration, Instant},
};

use tauri::{Manager, Url};

/// What opens an address in the user's browser, the first that does: a
/// program and what comes before the address.
#[cfg(target_os = "windows")]
const OPENERS: &[(&str, &[&str])] = &[("rundll32.exe", &["url.dll,FileProtocolHandler"])];
#[cfg(target_os = "macos")]
const OPENERS: &[(&str, &[&str])] = &[("/usr/bin/open", &[])];
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
const OPENERS: &[(&str, &[&str])] = &[("xdg-open", &[]), ("gio", &["open"])];

/// The variables an `AppImage`'s start sets that name no path of its own.
const APPIMAGE_ONLY: [&str; 9] = [
    "APPDIR",
    "APPIMAGE",
    "APPIMAGE_EXTRACT_AND_RUN",
    "APPIMAGE_GTK_THEME",
    "ARGV0",
    "OWD",
    "GST_REGISTRY_REUSE_PLUGIN_SCANNER",
    "GTK_THEME",
    "PYTHONDONTWRITEBYTECODE",
];

/// Opens `url`, which a page of the app's window asked a new window for, in
/// the machine's browser: a web address only, anything else refused.
pub fn open<R: tauri::Runtime>(app: &tauri::AppHandle<R>, url: &Url) {
    if !is_web(url) {
        // Its scheme alone: the rest may be anything.
        tracing::warn!(scheme = url.scheme(), "a new window refused: not a web address");
        return;
    }
    let (app, url) = (app.clone(), url.clone());
    // Off the window's thread: an opener may last as long as its browser.
    std::thread::spawn(move || {
        let Err(error) = open_with(OPENERS, url.as_str(), &own_env()) else { return };
        tracing::warn!(host = url.host_str(), %error, "nothing opened a web address in a browser");
        let event =
            format!("window.dispatchEvent(new CustomEvent('palantarr:not-opened', {{ detail: {} }}))", js(&url));
        if let Some(window) = app.get_webview_window("main")
            && let Err(e) = window.eval(event)
        {
            tracing::error!(error = %e, "the page wasn't told its link didn't open");
        }
    });
}

fn is_web(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
}

/// `url` as a JavaScript string.
fn js(url: &Url) -> String {
    serde_json::Value::from(url.as_str()).to_string()
}

/// Whether an opener that ended so after `ran` opened the address: one that
/// lasts is the browser itself, however it ends.
fn opened(status: ExitStatus, ran: Duration) -> bool {
    status.success() || ran > Duration::from_secs(20)
}

/// Runs the first of `openers` that opens `url`, in `env`; else why the
/// last didn't.
fn open_with(openers: &[(&str, &[&str])], url: &str, env: &[(OsString, OsString)]) -> Result<(), String> {
    let mut why = "no program here opens web addresses".to_owned();
    for (program, args) in openers {
        let started = Instant::now();
        let ran = Command::new(program)
            .args(*args)
            .arg(url)
            .env_clear()
            .envs(env.iter().map(|(k, v)| (k, v)))
            // Not the app's folder, which in an AppImage goes with the app.
            .current_dir(std::env::temp_dir())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        match ran {
            Ok(status) if opened(status, started.elapsed()) => return Ok(()),
            Ok(status) => why = format!("{program}: {status}"),
            Err(e) => why = format!("{program}: {e}"),
        }
    }
    Err(why)
}

/// The environment as the user has it: this app's own, less what its
/// `AppImage` put there.
fn own_env() -> Vec<(OsString, OsString)> {
    let appdir = std::env::var_os("APPDIR").filter(|dir| std::env::current_exe().is_ok_and(|exe| exe.starts_with(dir)));
    match appdir {
        Some(appdir) => without_appimage(std::env::vars_os(), Path::new(&appdir)),
        None => std::env::vars_os().collect(),
    }
}

/// `env` without what an `AppImage` unpacked to `appdir` added to it, which
/// would have another program load its libraries: each path in there taken
/// out of the lists, a variable with nothing left gone.
fn without_appimage(env: impl Iterator<Item = (OsString, OsString)>, appdir: &Path) -> Vec<(OsString, OsString)> {
    env.filter(|(name, _)| !APPIMAGE_ONLY.iter().any(|only| name == only))
        .filter_map(|(name, value)| {
            let paths: Vec<_> = std::env::split_paths(&value).collect();
            if !paths.iter().any(|p| p.starts_with(appdir)) {
                return Some((name, value));
            }
            // An empty one is the current folder: left by an unset list.
            let own = paths.iter().filter(|p| !p.starts_with(appdir) && p.as_os_str() != OsStr::new(""));
            let own = std::env::join_paths(own).ok().filter(|own| !own.is_empty())?;
            Some((name, own))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_web_address_leaves_the_app() {
        let is = |url: &str| is_web(&url.parse().unwrap());
        assert!(is("https://login.example.com/device?code=AB") && is("http://media.example.com"));
        for bad in
            ["file:///etc/passwd", "javascript:alert(1)", "tauri://localhost/app.html", "steam://run/1", "about:blank"]
        {
            assert!(!is(bad), "{bad}");
        }
    }

    #[test]
    fn an_address_told_to_the_page_cannot_end_its_string() {
        let url: Url = "https://example.com/?q='\"</script>".parse().unwrap();
        let said = js(&url);
        assert_eq!(serde_json::from_str::<String>(&said).unwrap(), url.as_str());
    }

    #[cfg(unix)]
    #[test]
    fn a_browser_gets_the_users_environment_and_not_the_appimages() {
        let app = "/tmp/.mount_x";
        let env = [
            ("HOME", "/home/user".to_owned()),
            ("PATH", format!("{app}/usr/bin/:{app}/bin/:/usr/local/bin:/usr/bin")),
            ("LD_LIBRARY_PATH", format!("{app}/usr/lib/:{app}/lib64/:")),
            ("XDG_DATA_DIRS", format!("{app}/usr/share:/usr/share:/var/lib/flatpak/exports/share")),
            ("GIO_MODULE_DIR", format!("{app}/usr/lib/gio/modules")),
            ("GTK_PATH", format!("{app}//usr/lib/gtk-3.0")),
            ("GTK_THEME", "Adwaita:light".to_owned()),
            ("APPDIR", app.to_owned()),
            ("APPIMAGE", "/home/user/palantarr.AppImage".to_owned()),
            // A list of the user's own, its empty part kept.
            ("MANPATH", ":/opt/man".to_owned()),
        ];
        let env = env.into_iter().map(|(k, v)| (k.into(), v.into()));
        let left = without_appimage(env, Path::new(app));
        let left: Vec<_> = left.iter().map(|(k, v)| (k.to_str().unwrap(), v.to_str().unwrap())).collect();
        let users = [
            ("HOME", "/home/user"),
            ("PATH", "/usr/local/bin:/usr/bin"),
            ("XDG_DATA_DIRS", "/usr/share:/var/lib/flatpak/exports/share"),
            ("MANPATH", ":/opt/man"),
        ];
        assert_eq!(left, users);
    }

    #[cfg(unix)]
    #[test]
    fn the_first_program_that_opens_it_does_with_that_environment_alone() {
        use std::os::unix::fs::PermissionsExt;

        let tmp = palantarr_sdk::testing::TempDir::new("desktop-browser");
        let said = tmp.path().join("said");
        let browser = tmp.path().join("browser");
        std::fs::write(&browser, format!("#!/bin/sh\n/usr/bin/env > {0}\necho \"url=$1\" >> {0}\n", said.display()))
            .unwrap();
        std::fs::set_permissions(&browser, std::fs::Permissions::from_mode(0o755)).unwrap();
        let env = [("HOME".into(), "/home/user".into())];
        let url = "https://example.com/?a=1&b=$(id)";
        let openers: [(&str, &[&str]); 3] = [("/nowhere/open", &[]), ("false", &[]), (browser.to_str().unwrap(), &[])];

        open_with(&openers, url, &env).unwrap();
        let said = std::fs::read_to_string(said).unwrap();
        assert!(said.contains("HOME=/home/user\n") && said.ends_with(&format!("url={url}\n")), "{said}");
        assert!(!said.contains("CARGO"), "none of this process's own: {said}");
        assert!(open_with(&openers[..2], url, &env).unwrap_err().starts_with("false: "));
        assert!(open_with(&[], url, &env).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn an_opener_that_ran_as_long_as_its_browser_did_open_it() {
        let failed = Command::new("false").status().unwrap();
        assert!(!opened(failed, Duration::from_secs(1)));
        assert!(opened(failed, Duration::from_secs(600)), "not opened again as the browser closes");
        assert!(opened(Command::new("true").status().unwrap(), Duration::ZERO));
    }
}
