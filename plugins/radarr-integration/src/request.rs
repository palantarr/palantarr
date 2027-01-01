//! Requests: adding a film to Radarr and searching for it, and what has
//! become of those asked for.

use palantarr_arr_client::prelude::*;

use crate::{Config, MOVIE, Radarr, upstream::Movie};

#[async_trait]
impl Requests for Radarr {
    async fn request(&self, c: &Config, r: ItemRef) -> Result<RequestOutcome, PluginError> {
        let tmdb_id = Self::tmdb_id(&r)?;
        c.variant.serves(r.variant.as_deref())?;
        if let Some(movie) = self.library_movie(c, tmdb_id).await? {
            let message = Some(if movie.has_file { "Already in Radarr" } else { "Already wanted in Radarr" }.into());
            return Ok(RequestOutcome { status: movie.status(), message });
        }
        let found: Value = self.client(c).get_json("movie/lookup/tmdb", &[("tmdbId", tmdb_id.to_string())]).await?;
        let movie: Movie = serde_json::from_value(found.clone()).map_err(PluginError::upstream)?;
        let placement = self.client(c).placement(c.quality_profile.as_deref(), c.root_folder.as_deref()).await?;
        let fields = [("addOptions", json!({ "searchForMovie": true }))];
        self.client(c).add("movie", found, &placement, &fields).await?;
        palantarr_sdk::log::info!(tmdb_id = tmdb_id, variant = c.variant.tag().unwrap_or_default(), title = movie.title; "added to Radarr");
        Ok(RequestOutcome { status: RequestStatus::Approved, message: Some("Added to Radarr; searching".into()) })
    }

    async fn request_status(&self, c: &Config, items: Vec<ItemRef>) -> Result<Vec<ItemStatus>, PluginError> {
        let movies: Vec<Movie> = self.client(c).get_json("movie", &[]).await?;
        Ok(items
            .into_iter()
            .filter(|i| i.media_type == MOVIE && c.variant.holds(i))
            .filter_map(|item| {
                let tmdb_id = Self::tmdb_id(&item).ok()?;
                let m = movies.iter().find(|m| m.tmdb_id == tmdb_id)?;
                Some(ItemStatus { status: m.status(), item, ..Default::default() })
            })
            .collect())
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use palantarr_arr_client::testing::answering_posts;
    use palantarr_sdk::testing::Upstream;

    use super::*;
    use crate::tests::{config, film};
    use palantarr_arr_client::integration::Managed;

    #[test]
    fn only_films_by_tmdb_id_can_be_requested() {
        let r = |t: &str, id: &str| ItemRef::new(t, id);
        assert_eq!(Radarr::tmdb_id(&r("movie", "603")).unwrap(), 603);
        assert!(Radarr::tmdb_id(&r("book", "603")).is_err());
        assert!(Radarr::tmdb_id(&r("movie", "abc")).is_err());
    }

    const FIGHT_CLUB: &str = "550";

    /// A Radarr answering a GET of exactly a path in `routes` with its JSON,
    /// a POST with `posted`, and 404 else.
    async fn radarr(routes: Vec<(&'static str, Value)>, posted: u16) -> (Upstream, Config) {
        let up = answering_posts(routes, posted).await;
        let c = config(up.url());
        (up, c)
    }

    /// Fight Club, not in the library, and where Radarr can put it.
    fn addable() -> Vec<(&'static str, Value)> {
        vec![
            ("/api/v3/movie", json!([])),
            ("/api/v3/movie/lookup/tmdb", json!({ "title": "Fight Club", "tmdbId": 550, "year": 1999 })),
            ("/api/v3/qualityprofile", json!([{ "id": 1, "name": "Any" }, { "id": 4, "name": "HD-1080p" }])),
            ("/api/v3/rootfolder", json!([{ "id": 2, "path": "/films" }, { "id": 5, "path": "/movies" }])),
        ]
    }

    fn added(up: &Upstream) -> Vec<Value> {
        up.asked().iter().filter(|a| a.is("POST", "/api/v3/movie")).map(|a| a.json()).collect()
    }

    #[tokio::test]
    async fn a_new_film_is_added_monitored_and_searched_for() {
        let (up, c) = radarr(addable(), 201).await;
        let out = Managed(Radarr::default()).request(&c, film(FIGHT_CLUB)).await.unwrap();
        assert_eq!(out.status, RequestStatus::Approved);
        assert_eq!(out.message.as_deref(), Some("Added to Radarr; searching"));
        let looked_up = up.asked().into_iter().find(|a| a.path == "/api/v3/movie/lookup/tmdb").unwrap();
        assert_eq!(looked_up.query_value("tmdbId").as_deref(), Some("550"));
        assert_eq!(
            added(&up),
            [json!({
                "title": "Fight Club", "tmdbId": 550, "year": 1999,
                "qualityProfileId": 1, "rootFolderPath": "/films", "monitored": true,
                "addOptions": { "searchForMovie": true }
            })]
        );
    }

    #[tokio::test]
    async fn the_settings_place_it() {
        let (up, mut c) = radarr(addable(), 201).await;
        c.quality_profile = Some("4".into());
        c.root_folder = Some("/movies".into());
        Managed(Radarr::default()).request(&c, film(FIGHT_CLUB)).await.unwrap();
        let body = &added(&up)[0];
        assert_eq!((&body["qualityProfileId"], &body["rootFolderPath"]), (&json!(4), &json!("/movies")));
        c.root_folder = Some("/nowhere".into());
        let err = Managed(Radarr::default()).request(&c, film(FIGHT_CLUB)).await.unwrap_err();
        assert_eq!(err.to_string(), "upstream: Radarr has no root folder /nowhere");
        assert_eq!(added(&up).len(), 1, "nothing added for it");
    }

    #[tokio::test]
    async fn a_film_it_has_is_not_added_again() {
        for (has_file, status, message) in [
            (false, RequestStatus::Approved, "Already wanted in Radarr"),
            (true, RequestStatus::Available, "Already in Radarr"),
        ] {
            let held = json!([{ "id": 9, "title": "Fight Club", "tmdbId": 550, "hasFile": has_file }]);
            let (up, c) = radarr(vec![("/api/v3/movie", held)], 201).await;
            let out = Managed(Radarr::default()).request(&c, film(FIGHT_CLUB)).await.unwrap();
            assert_eq!((out.status, out.message.as_deref()), (status, Some(message)));
            assert!(added(&up).is_empty());
        }
    }

    #[tokio::test]
    async fn what_it_cannot_request_says_why() {
        let (up, c) = radarr(addable(), 201).await;
        let r = Managed(Radarr::default());
        let show = r.request(&c, ItemRef::new("series", "1")).await.unwrap_err();
        assert!(matches!(show, PluginError::BadRequest(_)), "{show:?}");
        let id = r.request(&c, film("tt0137523")).await.unwrap_err();
        assert!(matches!(id, PluginError::BadRequest(_)), "{id:?}");
        let other = ItemRef { variant: Some("4k".into()), ..film(FIGHT_CLUB) };
        let err = r.request(&c, other).await.unwrap_err();
        assert!(matches!(err, PluginError::BadRequest(m) if m == "no Radarr instance for variant \"4k\""));
        assert!(added(&up).is_empty());

        // Radarr's lookup doesn't know it.
        let mut routes = addable();
        routes.retain(|(p, _)| *p != "/api/v3/movie/lookup/tmdb");
        let (_, c) = radarr(routes, 201).await;
        let err = r.request(&c, film("1")).await.unwrap_err();
        assert_eq!(err.to_string(), "upstream: Radarr answered HTTP 404");

        // An answer that isn't a film.
        let mut routes = addable();
        routes[1].1 = json!({ "tmdbId": 550 });
        let (_, c) = radarr(routes, 201).await;
        assert!(matches!(r.request(&c, film(FIGHT_CLUB)).await, Err(PluginError::Upstream(_))));

        // Radarr refusing the add.
        let (_, c) = radarr(addable(), 400).await;
        let err = r.request(&c, film(FIGHT_CLUB)).await.unwrap_err();
        assert_eq!(err.to_string(), "upstream: Radarr answered HTTP 400");
    }
}
