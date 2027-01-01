//! Having Plex pick up a title that arrived: its folder refreshed in the
//! sections of its type holding it ([`Rescans::rescan`]).

use async_trait::async_trait;
use palantarr_media_server::{
    Gets,
    rescan::{Rescans, Shelf},
};
use palantarr_sdk::runtime::PluginError;

use crate::{
    Config, Plex,
    upstream::{Envelope, SectionDir, Sections, media_type_of},
};

impl Shelf for SectionDir {
    fn name(&self) -> &str {
        &self.title
    }

    fn folders(&self) -> Vec<&str> {
        self.locations.iter().map(|l| l.path.as_str()).collect()
    }

    fn serves(&self, media_type: &str) -> bool {
        media_type_of(&self.kind) == Some(media_type)
    }
}

#[async_trait]
impl Rescans for Plex {
    type Library = SectionDir;

    async fn libraries(&self, c: &Config) -> Result<Vec<SectionDir>, PluginError> {
        let sections: Envelope<Sections> = self.get(c, "library/sections", &[]).await?;
        Ok(sections.container.directories)
    }

    /// Refreshes the section: only `dir`, when given.
    async fn scan(&self, c: &Config, section: &SectionDir, dir: Option<&str>) -> Result<(), PluginError> {
        let query: Vec<_> = dir.map(|d| ("path", d.to_owned())).into_iter().collect();
        self.http
            .get(format!("{}/library/sections/{}/refresh", c.url, section.key))
            .header("X-Plex-Token", &c.token)
            .query_pairs(&query)
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(PluginError::upstream)?;
        Ok(())
    }
}

palantarr_media_server::arrivals_by_rescan!(Plex, |c| c.media_root.as_deref());

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use palantarr_sdk::{
        events::MediaAvailable,
        integration::Arrivals,
        testing::{Answer, Upstream},
    };
    use palantarr_titles::media_type::{MOVIE, SERIES};
    use serde_json::json;

    use super::*;

    #[tokio::test]
    async fn a_title_that_arrived_refreshes_its_folder_in_the_sections_of_its_type_holding_it() {
        let up = Upstream::start(|asked| {
            if asked.header("x-plex-token") != Some("t") {
                Answer::status(401)
            } else if asked.is("GET", "/library/sections") {
                Answer::json(json!({ "MediaContainer": { "Directory": [
                    { "key": "1", "title": "Films", "type": "movie", "Location": [{ "path": "/data/media/Films" }] },
                    { "key": "2", "title": "Shows", "type": "show", "Location": [{ "path": "/data/media/Shows" }] },
                    { "key": "3", "title": "Music", "type": "artist", "Location": [{ "path": "/data/media" }] }
                ] } }))
            } else {
                Answer::status(200)
            }
        })
        .await;
        let refreshed = |from: usize| -> Vec<(String, Option<String>)> {
            let asked = up.asked().into_iter().filter(|a| a.path.ends_with("/refresh"));
            asked.skip(from).map(|a| (a.path.clone(), a.query_value("path"))).collect()
        };
        let arrived =
            MediaAvailable { title: "Dune".into(), dir: Some("Films/Dune (2021)".into()), ..Default::default() };
        let mut c = Config { url: up.url().into(), token: "t".into(), public_url: None, media_root: None };

        Plex::default().arrived(&c, &arrived, MOVIE).await.unwrap();
        assert_eq!(refreshed(0), [("/library/sections/1/refresh".into(), None)], "no root: the type's sections");

        c.media_root = Some("/data/media".into());
        Plex::default().arrived(&c, &arrived, MOVIE).await.unwrap();
        let only = ("/library/sections/1/refresh".into(), Some("/data/media/Films/Dune (2021)".into()));
        assert_eq!(refreshed(1), [only], "its folder, in the section of its type holding it");

        Plex::default().arrived(&c, &arrived, SERIES).await.unwrap();
        c.media_root = Some("/elsewhere".into());
        Plex::default().arrived(&c, &arrived, MOVIE).await.unwrap();
        assert!(refreshed(2).is_empty(), "no section of its type holds it: none, never every section");
    }
}
