//! Remote path mappings: a download client's paths as a manager sees them.
//! A client may report a finished download's folder by a path of its own
//! (`/downloads/x` in its container, `D:\Downloads\x` on another host)
//! that the manager sees elsewhere (`/media/downloads/x`).

use palantarr_sdk::{Download, Resolved, Setting, SettingKind};

/// The setting declaring them.
pub const SETTING: &str = "remotePathMappings";

/// One client's prefix, rewritten to the manager's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mapping {
    /// The download client's plugin id (or the name its downloads give).
    pub client: String,
    /// A path prefix as the client reports it.
    pub remote: String,
    /// The same folder as the manager sees it.
    pub local: String,
}

/// A manager's remote path mappings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RemotePaths(Vec<Mapping>);

impl RemotePaths {
    pub fn new(mappings: Vec<Mapping>) -> Self {
        Self(mappings)
    }

    /// Its setting, as a manager declares it.
    pub fn setting() -> Setting {
        Setting::new(SETTING, "Remote path mappings", SettingKind::List)
            .describe(
                "Where a download client reports finished downloads by paths this manager sees elsewhere: \
                 the longest remote prefix a path starts with is rewritten to its local one.",
            )
            .example(r#"[{"client":"a-client","remote":"/downloads","local":"/media/downloads"}]"#)
            .fields(vec![
                Setting::new("client", "Client", SettingKind::Text)
                    .required()
                    .describe("The download client's plugin id."),
                Setting::new("remote", "Remote path", SettingKind::Text)
                    .required()
                    .example("/downloads")
                    .describe("A path prefix as the client reports it; `\\` or `/`."),
                Setting::new("local", "Local path", SettingKind::Directory)
                    .required()
                    .example("/media/downloads")
                    .describe("The same folder as this manager sees it."),
            ])
    }

    /// As [`Self::setting`] has them; an entry missing a part is left out.
    pub fn read(settings: &Resolved) -> Self {
        let part = |e: &serde_json::Value, id: &str| {
            e.get(id).and_then(serde_json::Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned)
        };
        let entries = settings.list(SETTING).unwrap_or_default();
        Self(
            entries
                .iter()
                .filter_map(|e| {
                    Some(Mapping { client: part(e, "client")?, remote: part(e, "remote")?, local: part(e, "local")? })
                })
                .collect(),
        )
    }

    /// Each mapping.
    pub fn mappings(&self) -> impl Iterator<Item = &Mapping> {
        self.0.iter()
    }

    /// `path` as reported by a client going by `clients`, as the manager
    /// sees it: the longest remote prefix of that client's it starts with
    /// rewritten to its local one, with that one's separators. With the
    /// mapping used; none if none fits.
    pub fn mapped(&self, clients: &[&str], path: &str) -> Option<(String, &Mapping)> {
        let theirs = |m: &&Mapping| clients.iter().any(|c| c.trim().eq_ignore_ascii_case(&m.client));
        let (rest, m) = self
            .0
            .iter()
            .filter(theirs)
            .filter_map(|m| Some((under(&m.remote, path)?, m)))
            .max_by_key(|(_, m)| normal(&m.remote).len())?;
        let sep = if m.local.contains('\\') && !m.local.contains('/') { '\\' } else { '/' };
        let base = m.local.trim_end_matches(['/', '\\']);
        let rest: Vec<&str> = rest.split('/').filter(|p| !p.is_empty()).collect();
        let local = format!("{base}{sep}{}", rest.join(&sep.to_string()));
        let local = if rest.is_empty() && !base.is_empty() { base.to_owned() } else { local };
        Some((local, m))
    }

    /// Finished download `d`, reported by a client going by `clients`, its
    /// path as the manager sees it ([`Self::mapped`]); unmapped, as it is.
    /// Confined to `downloads_root` (a download a plugin only reported), a
    /// path outside it and every mapping's local folder ([`Self::takes`]) is
    /// refused, as is one mapped somewhere that isn't there: why, readably.
    pub async fn arrived(
        &self,
        d: Download,
        clients: &[&str],
        downloads_root: Option<&str>,
    ) -> Result<Download, String> {
        let clients: Vec<String> = clients.iter().map(|c| (*c).to_owned()).collect();
        let (paths, root) = (self.clone(), downloads_root.map(str::to_owned));
        let here = move || {
            let clients: Vec<&str> = clients.iter().map(String::as_str).collect();
            paths.arrived_now(d, &clients, root.as_deref())
        };
        crate::off_runtime(here).await.map_err(|e| e.to_string())?
    }

    /// [`Self::arrived`], on the thread it's called on.
    fn arrived_now(&self, mut d: Download, clients: &[&str], downloads_root: Option<&str>) -> Result<Download, String> {
        let Some(path) = d.path.as_deref().map(str::trim).filter(|p| !p.is_empty()) else { return Ok(d) };
        let local = match self.mapped(clients, path) {
            Some((local, m)) if !palantarr_sdk::local_path(&local).exists() => {
                return Err(format!("{}'s {path} is {local} here, which doesn't exist", m.client));
            }
            Some((local, _)) => local,
            None => path.to_owned(),
        };
        if downloads_root.is_some_and(|root| !self.takes(root, &local)) {
            return Err(format!("{path} is outside downloadsRoot and every remote path mapping"));
        }
        d.path = Some(local);
        Ok(d)
    }

    /// Whether `path` (as the manager sees it) is inside `downloads_root`
    /// or a mapping's local folder: under it by whole names, none of them
    /// `..`, and no link on the way leading out
    /// ([`palantarr_file_ops::safe_join`]); or, named as a downloader
    /// may name it (a Windows `\\?\` path, its links resolved), its
    /// canonical name under the folder's.
    pub fn takes(&self, downloads_root: &str, path: &str) -> bool {
        use palantarr_file_ops::fs::canonicalize;
        let path = palantarr_sdk::local_path(path);
        let canonical = canonicalize(&path).ok();
        let roots = std::iter::once(std::path::PathBuf::from(downloads_root))
            .chain(self.0.iter().map(|m| palantarr_sdk::local_path(&m.local)));
        roots.filter(|root| !root.as_os_str().is_empty()).any(|root| {
            let named = path.strip_prefix(&root).is_ok_and(|rest| palantarr_file_ops::safe_join(&root, rest).is_ok());
            named || canonical.as_ref().zip(canonicalize(&root).ok()).is_some_and(|(p, r)| p.starts_with(r))
        })
    }
}

/// Whether `path` is a Windows one (a drive, or `\`): its names compared
/// whatever their case.
fn windows(path: &str) -> bool {
    let b = path.trim().as_bytes();
    path.contains('\\') || (b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':')
}

/// `path`'s separators as `/`, without a trailing one; a Windows path in
/// lower case.
fn normal(path: &str) -> String {
    let p = path.trim().replace('\\', "/");
    let p = p.trim_end_matches('/');
    if windows(path) { p.to_ascii_lowercase() } else { p.to_owned() }
}

/// What of `path` is under `prefix`, `/`-separated, if it is: whole names
/// only (`/downloads` isn't under `/down`), none of them `..`.
fn under(prefix: &str, path: &str) -> Option<String> {
    let full = path.trim().replace('\\', "/");
    let compared = if windows(prefix) { full.to_ascii_lowercase() } else { full.clone() };
    let prefix = normal(prefix);
    if !compared.starts_with(&prefix) {
        return None;
    }
    let rest = &full[prefix.len()..];
    let whole = rest.is_empty() || rest.starts_with('/');
    (whole && !rest.split('/').any(|name| name == "..")).then(|| rest.to_owned())
}
