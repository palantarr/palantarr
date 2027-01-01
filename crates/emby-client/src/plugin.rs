//! What the plugin is and says of itself: its manifest and settings, and
//! whether its server answers.

use palantarr_media_server::{prelude::*, video};
use palantarr_sdk::{ArtworkRole, plugin::UiFile};
use palantarr_titles::media_type::MOVIE;

use crate::{Client, Config, Server, upstream::SystemInfo};

palantarr_sdk::lacks!(impl[S: Server] Client<S>: Requests, Brokered, Jobs);

#[async_trait]
impl<S: Server> Integration for Client<S> {
    fn manifest(&self) -> Manifest {
        let (name, id) = (S::NAME, format!("{}-integration", S::SLUG));
        Manifest {
            settings: settings::<S>(),
            viewers: vec![Viewer::link("play", format!("Play in {name}"), ViewerVerb::Play, ["*/*"])],
            datasets: vec![Dataset {
                id: "counts".into(),
                label: format!("{name} item counts"),
                description: Some(
                    "Total item counts across movies, series, episodes, collections, music and books.".into(),
                ),
                fields: vec![
                    Field::new("kind", "Media kind", FieldKind::Enum),
                    Field::new("count", "Items", FieldKind::Number),
                ],
                ..Default::default()
            }],
            reports: vec![PluginReport {
                id: format!("{}-item-counts", S::SLUG),
                name: format!("{name} library counts"),
                description: Some(format!(
                    "Total items in {name} broken down by media kind (including episodes and collections)."
                )),
                spec: json!({
                    "render": "bar",
                    "series": [{
                        "label": "Items",
                        "source": format!("dataset:{id}:counts"),
                        "metric": { "kind": "sum", "field": "count" },
                        "group_by": "kind",
                        "filters": []
                    }]
                }),
                ..Default::default()
            }],
            docs: vec![
                Doc::operating(name, format!("{name} adds the movies and series on your {name} server to palantarr.")),
                Doc::administering(name, format!("Movies, series, artwork and Watch links from {name}.")),
            ],
            ..video::manifest(
                &id,
                name,
                S::VERSION,
                20,
                vec![ArtworkRole::Cover, ArtworkRole::Backdrop, ArtworkRole::Logo],
                &[],
                &[MOVIE],
            )
        }
    }

    fn doc_file(&self, path: &str) -> Option<UiFile> {
        self.server.doc_file(path)
    }

    async fn check_upstream(&self, c: &Config) -> CheckOutcome {
        let req = Self::sign(c, self.http.get(self.api_url(c, "System/Info")));
        match http::probe(req, S::NAME, Some("API key")).await {
            Err(failed) => failed,
            Ok(r) => match r.json::<SystemInfo>() {
                Ok(s) if !s.version.is_empty() && !s.server_name.is_empty() => {
                    CheckOutcome::ok(format!("{} ({} v{})", s.server_name, S::NAME, s.version))
                }
                Ok(s) if !s.version.is_empty() => CheckOutcome::ok(format!("{} v{}", S::NAME, s.version)),
                Ok(_) => CheckOutcome::ok("Connected"),
                Err(e) => CheckOutcome::failed(format!("unexpected status response: {e}")),
            },
        }
    }
}

fn settings<S: Server>() -> Vec<Setting> {
    let (name, at) = (S::NAME, format!("http://{}:8096", S::SLUG));
    vec![
        Setting::new("url", format!("{name} URL"), SettingKind::Url)
            .example(&at)
            .required()
            .describe(format!("{name} as the plugin reaches it, e.g. {at}")),
        Setting::new("apiKey", "API key", SettingKind::Secret).required().describe(S::KEYS_AT),
        Setting::new("publicUrl", "Public URL", SettingKind::Url)
            .example(format!("https://{}.example", S::SLUG))
            .describe(format!("{name} as a browser reaches it, for Watch links and posters")),
        Setting::new("userId", "User ID", SettingKind::Text)
            .describe(format!("Optional {name} user id to scope library visibility")),
        media_root_setting(name, "/media", "updates only its folder", "the libraries of its type are refreshed"),
    ]
}
