//! palantarr-plugin-plex-integration: connects palantarr to a Plex Media Server
//! for movies and series, surfacing library items, recently added entries on the
//! Calendar and Home, search, and direct Plex watch links.

mod assets;
mod dataset;
mod refresh;
mod upstream;
mod views;
mod watching;

use std::collections::BTreeMap;

use palantarr_media_server::prelude::*;
use palantarr_media_server::video;
use palantarr_sdk::{ArtworkRole, http::RequestBuilder, sync::Locked as _};

use crate::upstream::{Envelope, ServerRoot};

/// The tags Plex's listing gives, besides its studio: a few of each.
fn tags() -> [Field; 4] {
    [Field::director(), Field::author(), Field::cast(), Field::collection()]
}

#[derive(Default)]
pub struct Plex {
    http: http::Client,
    /// Each server's machine identifier, by its URL: it doesn't change.
    machine_ids: std::sync::Mutex<BTreeMap<String, String>>,
}

impl Configured for Plex {
    type Config = Config;

    fn config() -> Result<Config, PluginError> {
        let s = runtime::settings();
        Ok(Config {
            url: s.need_url("url")?.to_owned(),
            token: s.need("token")?.to_owned(),
            public_url: s.url("publicUrl").map(str::to_owned),
            media_root: media_root(&s).map(str::to_owned),
        })
    }
}

palantarr_sdk::lacks!(Plex: Requests, Brokered, Jobs);

#[async_trait]
impl Integration for Plex {
    fn manifest(&self) -> Manifest {
        Manifest {
            settings: settings(),
            viewers: vec![Viewer::link("play", "Play in Plex", ViewerVerb::Play, ["*/*"])],
            datasets: vec![Dataset {
                id: "sections".into(),
                label: "Plex library sections".into(),
                description: Some("Plex library sections with media type and total item counts.".into()),
                fields: vec![
                    Field::new("section", "Section", FieldKind::Text),
                    Field::new("kind", "Type", FieldKind::Enum),
                    Field::new("items", "Items", FieldKind::Number),
                ],
                ..Default::default()
            }],
            reports: vec![PluginReport {
                id: "plex-items-by-section".into(),
                name: "Plex items by library section".into(),
                description: Some("Total item counts across every Plex library section.".into()),
                spec: json!({
                    "render": "bar",
                    "series": [{
                        "label": "Items",
                        "source": "dataset:plex-integration:sections",
                        "metric": { "kind": "sum", "field": "items" },
                        "group_by": "section",
                        "filters": []
                    }]
                }),
                ..Default::default()
            }],
            docs: vec![
                Doc::operating("Plex", "Plex brings the movies and series on your Plex server into palantarr."),
                Doc::administering("Plex", "Movies, series and direct Watch links from Plex."),
            ],
            ..video::manifest(
                "plex-integration",
                "Plex",
                env!("CARGO_PKG_VERSION"),
                21,
                vec![ArtworkRole::Cover, ArtworkRole::Backdrop],
                &tags(),
                &video::TYPES,
            )
        }
    }

    palantarr_sdk::guides!();

    async fn check_upstream(&self, c: &Config) -> CheckOutcome {
        let req =
            self.http.get(format!("{}/", c.url)).header("X-Plex-Token", &c.token).header("Accept", "application/json");
        match http::probe(req, "Plex", Some("token")).await {
            Err(failed) => failed,
            Ok(r) => match r.json::<Envelope<ServerRoot>>() {
                Ok(env) if !env.container.version.is_empty() && !env.container.friendly_name.is_empty() => {
                    CheckOutcome::ok(format!("{} (Plex v{})", env.container.friendly_name, env.container.version))
                }
                Ok(env) if !env.container.version.is_empty() => {
                    CheckOutcome::ok(format!("Plex v{}", env.container.version))
                }
                Ok(_) => CheckOutcome::ok("Connected"),
                Err(e) => CheckOutcome::failed(format!("unexpected status response: {e}")),
            },
        }
    }
}

impl Plex {
    async fn machine_id(&self, c: &Config) -> Option<String> {
        if let Some(id) = self.machine_ids.locked().get(&c.url) {
            return Some(id.clone());
        }
        let root = self.get::<Envelope<ServerRoot>>(c, "", &[]).await;
        let root = root.inspect_err(
            |e| tracing::warn!(error = %e, "which server this is can't be read: a link opens its web app's own"),
        );
        let root = root.ok()?;
        let id = root.container.machine_identifier;
        if id.is_empty() {
            return None;
        }
        self.machine_ids.locked().insert(c.url.clone(), id.clone());
        Some(id)
    }
}

pub struct Config {
    url: String,
    token: String,
    public_url: Option<String>,
    media_root: Option<String>,
}

impl Api for Plex {
    fn api<'a>(&'a self, c: &'a Config) -> Endpoint<'a> {
        Endpoint { refused: "Plex refused the token", http: &self.http, url: &c.url, path: "" }
    }

    /// Its token, and JSON asked for.
    fn sign(c: &Config, req: RequestBuilder) -> RequestBuilder {
        req.header("X-Plex-Token", &c.token).header("Accept", "application/json")
    }
}

fn settings() -> Vec<Setting> {
    vec![
        Setting::new("url", "Plex URL", SettingKind::Url)
            .example("http://plex:32400")
            .required()
            .describe("Plex as the plugin reaches it, e.g. http://plex:32400"),
        Setting::new("token", "Plex token", SettingKind::Secret).required().describe(
            "Your server's X-Plex-Token: in Plex Web, a title's Get Info, View XML, at the end of that page's address",
        ),
        Setting::new("publicUrl", "Public URL", SettingKind::Url)
            .example("https://plex.example")
            .describe("Plex web URL as your browser reaches it, for Watch links"),
        media_root_setting(
            "Plex",
            "/media",
            "refreshes only its folder, in the libraries of its type that hold it",
            "every library of its type is refreshed",
        ),
    ]
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(
    palantarr_sdk::integration::Integrated<Plex>,
    palantarr_sdk::integration::Integrated::default()
);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use palantarr_sdk::integration::Views;
    use palantarr_sdk::{
        LibraryQuery,
        testing::{Answer, Upstream},
    };

    use super::*;

    #[tokio::test]
    async fn a_servers_machine_id_is_asked_once() {
        let up = Upstream::start(|asked| {
            if asked.is("GET", "/library/sections") {
                Answer::json(json!({ "MediaContainer": { "Directory": [] } }))
            } else {
                Answer::json(json!({ "MediaContainer": { "machineIdentifier": "m1" } }))
            }
        })
        .await;
        let (plex, c) =
            (Plex::default(), Config { url: up.url().into(), token: "t".into(), public_url: None, media_root: None });
        for _ in 0..2 {
            plex.library(&c, LibraryQuery::default()).await.unwrap();
        }
        assert_eq!(plex.machine_id(&c).await.as_deref(), Some("m1"));
        assert_eq!(up.asked().iter().filter(|a| a.path == "/").count(), 1);
    }

    #[test]
    fn manifest_and_docs_are_valid() {
        let p = Plex::default();
        assert!(p.manifest().problems().is_empty());
        assert!(p.doc_file("README.md").is_some());
        assert!(p.doc_file("other.md").is_none());
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod upstream_corpus {
    use palantarr_corpus::Upstream;

    use super::*;

    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/upstream");

    #[tokio::test]
    async fn held_to_what_plex_answers() {
        // What says whose server it is, which, and where its files are.
        let up = Upstream::start(DIR).await.hiding(&[
            "friendlyName",
            "machineIdentifier",
            "myPlexUsername",
            "ownerFeatures",
            "platformVersion",
            "countryCode",
            "file",
            "path",
        ]);
        let c = Config {
            url: up.url().into(),
            token: up.secret().into(),
            public_url: Some("https://plex.example".into()),
            media_root: None,
        };
        let p = Plex::default();
        up.hold(async |case| palantarr_corpus::answered(&p, &c, case).await).await;
    }
}
