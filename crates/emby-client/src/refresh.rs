//! Having the server pick up a title that arrived: its folder updated, or
//! without one the libraries of its type refreshed
//! ([`Rescans::rescan`]). The server keeps nothing of a folder it found empty
//! when it last scanned, and passes over either call for one: its first
//! title has everything scanned.

use async_trait::async_trait;
use palantarr_media_server::{
    Gets,
    rescan::{Rescans, Shelf},
};
use palantarr_sdk::{
    events::{MediaAvailable, folder_holds},
    integration::Arrivals,
    runtime::PluginError,
};
use palantarr_titles::media_type::{MOVIE, SERIES};
use serde::Deserialize;
use serde_json::json;

use crate::{Client, Config, Server};

/// How many of a library's titles are read at a time ([`Client::knows`]).
const PAGE: usize = 500;

/// One of the server's libraries (a virtual folder).
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct VirtualFolder {
    #[serde(default)]
    name: String,
    #[serde(default)]
    item_id: String,
    /// `movies`, `tvshows`, `music`, ...; none for one of films and series
    /// mixed.
    #[serde(default)]
    collection_type: Option<String>,
    #[serde(default)]
    locations: Vec<String>,
}

impl Shelf for VirtualFolder {
    fn name(&self) -> &str {
        &self.name
    }

    fn folders(&self) -> Vec<&str> {
        self.locations.iter().map(String::as_str).collect()
    }

    fn serves(&self, media_type: &str) -> bool {
        match self.collection_type.as_deref() {
            Some("movies") => media_type == MOVIE,
            Some("tvshows") => media_type == SERIES,
            None | Some("mixed") => [MOVIE, SERIES].contains(&media_type),
            Some(_) => false,
        }
    }
}

/// A library's titles, by where they are.
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Held {
    #[serde(default)]
    items: Vec<HeldItem>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct HeldItem {
    #[serde(default)]
    path: Option<String>,
}

impl<S: Server> Client<S> {
    /// Whether the server has titles in the folder of `library` that holds
    /// `dir`; without a `dir`, in any of its folders. The server lists none by
    /// their folder, so they're read a [`PAGE`] at a time, the newest first
    /// (the likeliest beside one arriving), as far as the first there.
    async fn knows(&self, c: &Config, library: &VirtualFolder, dir: Option<&str>) -> Result<bool, PluginError> {
        let mut folders = library.folders();
        folders.retain(|f| dir.is_none_or(|d| folder_holds(f, d)));
        for from in (0..).step_by(PAGE) {
            let query = [
                ("ParentId", library.item_id.clone()),
                ("Fields", "Path".into()),
                ("EnableImages", "false".into()),
                ("EnableUserData", "false".into()),
                ("EnableTotalRecordCount", "false".into()),
                ("SortBy", "DateCreated".into()),
                ("SortOrder", "Descending".into()),
                ("StartIndex", from.to_string()),
                ("Limit", PAGE.to_string()),
            ];
            let held: Held = self.get(c, "Items", &query).await?;
            let mut paths = held.items.iter().filter_map(|i| i.path.as_deref());
            if paths.any(|p| folders.iter().any(|f| folder_holds(f, p))) {
                return Ok(true);
            }
            if held.items.len() < PAGE {
                break;
            }
        }
        Ok(false)
    }
}

#[async_trait]
impl<S: Server> Rescans for Client<S> {
    type Library = VirtualFolder;

    const LIBRARIES: &str = "Library/VirtualFolders";

    /// Updates `dir` when given, else refreshes the library; has everything
    /// scanned while the server doesn't know the folder.
    async fn scan(&self, c: &Config, library: &VirtualFolder, dir: Option<&str>) -> Result<(), PluginError> {
        let req = match dir {
            _ if !self.knows(c, library, dir).await? => self.http.post(format!("{}/Library/Refresh", c.url)),
            Some(path) => self
                .http
                .post(format!("{}/Library/Media/Updated", c.url))
                .json(&json!({ "Updates": [{ "Path": path, "UpdateType": "Created" }] }))
                .map_err(PluginError::upstream)?,
            None => self
                .http
                .post(format!("{}/Items/{}/Refresh", c.url, library.item_id))
                .query_pairs(&[("Recursive", "true".to_owned())]),
        };
        req.header("Authorization", c.auth_header())
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(PluginError::upstream)?;
        Ok(())
    }
}

#[async_trait]
impl<S: Server> Arrivals for Client<S> {
    async fn arrived(&self, c: &Config, arrived: &MediaAvailable, media_type: &str) -> Result<(), PluginError> {
        self.rescan(c, c.media_root.as_deref(), arrived, media_type).await.map(drop)
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use palantarr_sdk::{
        events::MediaAvailable,
        integration::Arrivals,
        testing::{Answer, Upstream},
    };

    use super::*;
    use crate::tests::{TestClient, token_is_good};

    #[tokio::test]
    async fn a_title_that_arrived_updates_its_folder_or_refreshes_the_libraries_of_its_type() {
        let up = Upstream::start(|asked| {
            if !token_is_good(asked) {
                Answer::status(401)
            } else if asked.is("GET", "/Library/VirtualFolders") {
                Answer::json(json!([
                    { "Name": "Films", "ItemId": "f1", "CollectionType": "movies", "Locations": ["/data/media/Films"] },
                    { "Name": "Shows", "ItemId": "s1", "CollectionType": "tvshows", "Locations": ["/data/media/Shows"] },
                    { "Name": "Music", "ItemId": "m1", "CollectionType": "music", "Locations": ["/data/media"] }
                ]))
            } else if asked.path == "/Items" {
                Answer::json(json!({ "Items": [
                    { "Id": "i1", "Name": "Alien", "Type": "Movie", "Path": "/data/media/Films/Alien (1979)/Alien.mkv" }
                ] }))
            } else {
                Answer::status(204)
            }
        })
        .await;
        let posted = |from: usize| -> Vec<String> {
            up.asked().into_iter().filter(|a| a.method == "POST").skip(from).map(|a| a.path).collect()
        };
        let arrived =
            MediaAvailable { title: "Dune".into(), dir: Some("Films/Dune (2021)".into()), ..Default::default() };
        let mut c =
            Config { url: up.url().into(), api_key: "good".into(), public_url: None, user_id: None, media_root: None };

        TestClient::default().arrived(&c, &arrived, MOVIE).await.unwrap();
        assert_eq!(posted(0), ["/Items/f1/Refresh"], "no root: the libraries of its type, never the whole server");

        c.media_root = Some("/data/media".into());
        TestClient::default().arrived(&c, &arrived, MOVIE).await.unwrap();
        assert_eq!(posted(1), ["/Library/Media/Updated"]);
        let updated = up.asked().into_iter().rfind(|a| a.method == "POST").unwrap();
        assert_eq!(
            updated.json(),
            json!({ "Updates": [{ "Path": "/data/media/Films/Dune (2021)", "UpdateType": "Created" }] })
        );

        TestClient::default().arrived(&c, &arrived, SERIES).await.unwrap();
        assert!(posted(2).is_empty(), "no library of its type holds it: nothing");
    }

    /// The server keeps no folder that was empty when it last scanned: told
    /// of one, or to refresh its library, it answers 204 and does nothing.
    #[tokio::test]
    async fn the_first_title_of_a_library_jellyfin_found_empty_has_everything_scanned() {
        let up = Upstream::start(|asked| {
            if asked.is("GET", "/Library/VirtualFolders") {
                Answer::json(json!([
                    { "Name": "Films", "ItemId": "f1", "CollectionType": "movies",
                      "Locations": ["/data/media/Films", "/data/media/More"] },
                    { "Name": "Shows", "ItemId": "s1", "CollectionType": "tvshows", "Locations": ["/data/media/Shows"] }
                ]))
            } else if asked.path == "/Items" && asked.query_value("ParentId").as_deref() == Some("f1") {
                Answer::json(json!({ "Items": [
                    { "Id": "i1", "Name": "Alien", "Type": "Movie", "Path": "/data/media/Films/Alien (1979)/Alien.mkv" }
                ] }))
            } else if asked.path == "/Items" {
                Answer::json(json!({ "Items": [] }))
            } else {
                Answer::status(204)
            }
        })
        .await;
        let c = |media_root: Option<&str>| Config {
            url: up.url().into(),
            api_key: "good".into(),
            public_url: None,
            user_id: None,
            media_root: media_root.map(str::to_owned),
        };
        let mut posted = 0;
        for (dir, media_type, root, wants) in [
            ("Shows/Dark (2017)", SERIES, Some("/data/media"), "/Library/Refresh"),
            ("Shows/Dark (2017)", SERIES, None, "/Library/Refresh"),
            ("More/Dune (2021)", MOVIE, Some("/data/media"), "/Library/Refresh"),
            ("Films/Dune (2021)", MOVIE, Some("/data/media"), "/Library/Media/Updated"),
        ] {
            let arrived = MediaAvailable { title: "New".into(), dir: Some(dir.into()), ..Default::default() };
            TestClient::default().arrived(&c(root), &arrived, media_type).await.unwrap();
            let all: Vec<String> = up.asked().into_iter().filter(|a| a.method == "POST").map(|a| a.path).collect();
            assert_eq!(all[posted..], [wants], "{dir}, with {root:?}");
            posted = all.len();
        }
    }

    /// A library is read for an arrival only as far as a title in its
    /// folder: the newest first, and the rest only while none is.
    #[tokio::test]
    async fn a_large_library_is_read_only_as_far_as_a_title_in_the_folder() {
        const TITLES: usize = 950;
        let up = Upstream::start(|asked| {
            if asked.is("GET", "/Library/VirtualFolders") {
                return Answer::json(json!([
                    { "Name": "Films", "ItemId": "f1", "CollectionType": "movies",
                      "Locations": ["/data/media/Films", "/data/media/More", "/data/media/None"] }
                ]));
            }
            if asked.path != "/Items" {
                return Answer::status(204);
            }
            let number = |of: &str| asked.query_value(of).and_then(|v| v.parse::<usize>().ok());
            let from = number("StartIndex").unwrap_or(0);
            let to = number("Limit").map_or(TITLES, |n| (from + n).min(TITLES));
            // The oldest is the one title in the second folder.
            let folder = |n: usize| if n + 1 == TITLES { "More" } else { "Films" };
            let items: Vec<_> =
                (from..to).map(|n| json!({ "Path": format!("/data/media/{}/{n}/{n}.mkv", folder(n)) })).collect();
            Answer::json(json!({ "Items": items }))
        })
        .await;
        let c = Config {
            url: up.url().into(),
            api_key: "good".into(),
            public_url: None,
            user_id: None,
            media_root: Some("/data/media".into()),
        };
        for (folder, most, wants) in [
            ("Films", PAGE, "/Library/Media/Updated"),
            ("More", 2 * PAGE, "/Library/Media/Updated"),
            ("None", 2 * PAGE, "/Library/Refresh"),
        ] {
            let before = up.asked().len();
            let arrived =
                MediaAvailable { title: "New".into(), dir: Some(format!("{folder}/New")), ..Default::default() };
            TestClient::default().arrived(&c, &arrived, MOVIE).await.unwrap();
            let asked = up.asked().split_off(before);
            let reads: Vec<_> = asked.iter().filter(|a| a.path == "/Items").collect();
            let read: usize = reads.iter().map(|a| a.query_value("Limit").map_or(TITLES, |n| n.parse().unwrap())).sum();
            assert!(read <= most, "{folder}: {read} titles");
            assert!(reads.iter().all(|a| a.query_value("SortBy").as_deref() == Some("DateCreated")), "{folder}");
            assert_eq!(asked.iter().rfind(|a| a.method == "POST").unwrap().path, wants, "{folder}");
        }
    }
}
