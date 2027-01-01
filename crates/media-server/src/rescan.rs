//! A server picking up a title that arrived: the libraries holding its
//! folder rescanned, found by where it sees the managers' media root.

use async_trait::async_trait;
use palantarr_sdk::{
    Resolved, Setting, SettingKind,
    events::{self, MediaAvailable},
    runtime::PluginError,
};
use serde::de::DeserializeOwned;

use crate::Gets;

/// The setting saying where the server sees the managers' media root.
pub const MEDIA_ROOT: &str = "mediaRoot";

/// The [`MEDIA_ROOT`] setting of `server`, `example` its folder: what a new
/// title has it rescan with one (`with`), and without one (`without`).
pub fn media_root_setting(server: &str, example: &str, with: &str, without: &str) -> Setting {
    Setting::new(MEDIA_ROOT, "Media root", SettingKind::Text)
        .example(example)
        .describe(format!(
            "The folder palantarr's managers keep every library in, by the path {server} has it at: a new title {with}. Empty: {without}"
        ))
}

/// Where the server sees the managers' media root, as `s` sets it.
pub fn media_root(s: &Resolved) -> Option<&str> {
    s.text(MEDIA_ROOT)
}

/// One of a server's libraries, as a rescan picks it.
pub trait Shelf: Send + Sync {
    fn name(&self) -> &str;

    /// Its folders, as the server sees them.
    fn folders(&self) -> Vec<&str>;

    /// Whether it holds `media_type`: any, unless it says.
    fn serves(&self, _media_type: &str) -> bool {
        true
    }
}

/// A server that rescans its libraries.
#[async_trait]
pub trait Rescans: Gets {
    type Library: Shelf + DeserializeOwned;

    /// Where its API lists its libraries.
    const LIBRARIES: &str = "libraries";

    /// Its libraries: what [`Self::LIBRARIES`] answers, unless it says.
    async fn libraries(&self, c: &Self::Config) -> Result<Vec<Self::Library>, PluginError> {
        self.get(c, Self::LIBRARIES, &[]).await
    }

    /// Has it rescan `library`: only `dir` (as the server sees it), when
    /// given and it scans one folder.
    async fn scan(&self, c: &Self::Config, library: &Self::Library, dir: Option<&str>) -> Result<(), PluginError>;

    /// Has it pick up a title that arrived, of `media_type`: the libraries
    /// of that type holding its folder (`media_root` being where the
    /// server sees the managers' media root), or without one every library
    /// of that type; never another type's. The libraries it rescans, by
    /// name.
    async fn rescan(
        &self,
        c: &Self::Config,
        media_root: Option<&str>,
        arrived: &MediaAvailable,
        media_type: &str,
    ) -> Result<Vec<String>, PluginError> {
        let mut libraries = self.libraries(c).await?;
        libraries.retain(|l| l.serves(media_type));
        let dir = arrived.dir_under(media_root);
        let mut scanned = vec![];
        for library in events::libraries_holding(dir.as_deref(), &libraries, Shelf::folders) {
            self.scan(c, library, dir.as_deref()).await?;
            scanned.push(library.name().to_owned());
        }
        if scanned.is_empty() {
            let at = dir.as_deref().unwrap_or("a folder not said");
            palantarr_sdk::log::warn!(kind = media_type; "`{}` isn't picked up: no library of its type holds {at}", arrived.title);
        }
        Ok(scanned)
    }
}

/// `$t` picks up a title that arrived by rescanning
/// ([`Rescans::rescan`]): `$root`, of its settings `$c`, being where it
/// sees the managers' media root.
///
/// ```ignore
/// palantarr_media_server::arrivals_by_rescan!(Acme, |c| c.media_root.as_deref());
/// ```
#[macro_export]
macro_rules! arrivals_by_rescan {
    ($t:ty, |$c:ident| $root:expr) => {
        #[$crate::prelude::async_trait]
        impl $crate::prelude::Arrivals for $t {
            async fn arrived(
                &self,
                $c: &<Self as $crate::prelude::Configured>::Config,
                arrived: &::palantarr_sdk::events::MediaAvailable,
                media_type: &str,
            ) -> Result<(), $crate::prelude::PluginError> {
                $crate::prelude::Rescans::rescan(self, $c, $root, arrived, media_type).await.map(drop)
            }
        }
    };
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use palantarr_sdk::Resolved;
    use serde_json::json;

    use super::*;

    #[test]
    fn the_media_root_is_one_setting_read_trimmed() {
        let s = media_root_setting("Some Server", "/media", "rescans only its library", "every library is rescanned");
        assert_eq!(s.id, MEDIA_ROOT);
        assert_eq!(s.example.as_deref(), Some("/media"));
        assert_eq!(
            s.description.as_deref(),
            Some(
                "The folder palantarr's managers keep every library in, by the path Some Server has it at: a new title \
                 rescans only its library. Empty: every library is rescanned"
            )
        );
        let set = |v: &str| {
            Resolved::resolve("p", std::slice::from_ref(&s), &BTreeMap::from([(MEDIA_ROOT.into(), json!(v))]), |_| None)
        };
        assert_eq!(media_root(&set(" /media ")), Some("/media"));
        assert_eq!(media_root(&set("  ")), None);
    }
}
