//! palantarr-plugin-github-integration: the files of chosen GitHub projects'
//! releases, for managers to fetch.
//!
//! An indexer only (`indexer.search`): an admin lists the projects, each of a
//! media type; it answers with their releases' files as direct links, for an
//! HTTP downloader. It never searches GitHub.

mod answers;
mod project;

use std::time::Duration;

use async_trait::async_trait;
use palantarr_sdk::{
    ArtworkMatch, ArtworkResolveRequest, ArtworkRole, CheckOutcome, Doc, ImageSize, IndexerSearchRequest,
    IndexerSearchResponse, Manifest, OfferedCapability, PluginCheck, Release, Setting, SettingKind, http,
    outbound::http_scheme,
    plugin::ImageResponse,
    protocol,
    runtime::{self, Plugin, PluginError},
    service,
    ttl_cache::TtlCache,
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::answers::{Limits, Published, answered};
pub use crate::project::Project;

const ID: &str = "github-integration";
/// The indexer's name on its releases.
const INDEXER: &str = "GitHub";
const DEFAULT_API: &str = "https://api.github.com";
/// GitHub refuses a request that names no client.
const USER_AGENT: &str = concat!("palantarr-github-integration/", env!("CARGO_PKG_VERSION"));
/// The newest releases of a project read: one page.
const RELEASES: usize = 30;
/// How long a project's releases answer searches before it's asked again:
/// without a token GitHub answers 60 requests an hour.
const FRESH_FOR: Duration = Duration::from_secs(3600);
/// How long they still do while GitHub fails or its limit is spent.
const KEPT_FOR: Duration = Duration::from_secs(24 * 3600);
/// How many projects' releases: more than an admin lists.
const PROJECTS_KEPT: usize = 300;

/// What a cover's image reference starts with: its project's
/// [`Project::cover_id`] after it.
const COVER: &str = "cover/";

/// The projects' releases, by API and repository.
type Listings = TtlCache<(String, String), Vec<Published>>;

#[derive(Clone)]
pub struct GitHub {
    http: http::Client,
    fresh: Listings,
    kept: Listings,
}

impl Default for GitHub {
    fn default() -> Self {
        Self {
            http: http::Client::new(),
            fresh: TtlCache::new(FRESH_FOR, PROJECTS_KEPT),
            kept: TtlCache::new(KEPT_FOR, PROJECTS_KEPT),
        }
    }
}

/// Its settings as they are. (It holds a token: it's never printed.)
#[derive(Clone)]
pub struct Config {
    pub api_url: String,
    pub token: Option<String>,
    pub projects: Vec<Project>,
}

impl Config {
    fn now() -> Self {
        let s = runtime::settings();
        Self {
            api_url: s.url("apiUrl").unwrap_or(DEFAULT_API).trim_end_matches('/').to_owned(),
            token: s.text("token").map(str::to_owned),
            projects: s.list("projects").map(projects).unwrap_or_default(),
        }
    }
}

/// The projects `entries` list; one that can't be read is left out, said in
/// the log.
fn projects(entries: &[Value]) -> Vec<Project> {
    let read = entries.iter().filter_map(|entry| {
        Project::from_value(entry).inspect_err(|e| tracing::warn!(error = %e, "a project is left out")).ok()
    });
    read.collect()
}

/// The project listed until an admin says otherwise: a game free under the
/// MIT licence, for the systems Games knows.
fn default_projects() -> Value {
    json!([{
        "repository": "joyrider3774/waternet_embedded",
        "media_type": palantarr_titles::media_type::GAME,
        "title": "Waternet",
        "include": "GBA_*.gba, N64_Waternet.z64, NDS_*.nds, PSP_*.PBP",
        "cover": "metadata/boxart.png",
    }])
}

fn settings() -> Vec<Setting> {
    vec![
        Setting::new("projects", "Projects", SettingKind::List)
            .default_value(default_projects())
            .describe("The GitHub projects whose releases' files managers can fetch.")
            .fields(vec![
                Setting::new("repository", "Repository", SettingKind::Text)
                    .required()
                    .example("owner/name")
                    .describe("owner/name, or its address on GitHub"),
                Setting::new("media_type", "Media type", SettingKind::MediaType)
                    .required()
                    .describe("What its files are: managers of that type are offered them"),
                Setting::new("title", "Title", SettingKind::Text).describe(
                    "The one title all its files are, when their names don't say it plainly; empty, each file goes by its own name",
                ),
                Setting::new("include", "Include", SettingKind::Text)
                    .example("*.epub, *.pdf")
                    .describe("Only files whose name matches one of these (* any run, ? any one character); empty, every file"),
                Setting::new("cover", "Cover", SettingKind::Text)
                    .example("art/cover.png")
                    .describe("Its files' cover: the path of an image in the repository; empty, none"),
                Setting::new("prereleases", "Pre-releases", SettingKind::Bool)
                    .default_value(false)
                    .describe("Its pre-releases' files too"),
            ])
            .testable(),
        Setting::new("token", "Token", SettingKind::Secret).describe(
            "A GitHub personal access token, read-only: for more requests an hour, and for private projects' release lists",
        ),
        Setting::new("apiUrl", "API URL", SettingKind::Url)
            .default_value(DEFAULT_API)
            .describe("GitHub's API, or a GitHub Enterprise Server's (https://host/api/v3)"),
    ]
}

impl GitHub {
    async fn ask<T: DeserializeOwned>(&self, cfg: &Config, path: &str) -> Result<T, PluginError> {
        answered(self.sent(cfg, path, "application/vnd.github+json").await?)?.json().map_err(PluginError::upstream)
    }

    /// What GitHub's API answers for `path`, as `accept` asks for it.
    async fn sent(&self, cfg: &Config, path: &str, accept: &str) -> Result<http::Response, PluginError> {
        let mut req =
            self.http.get(format!("{}{path}", cfg.api_url)).header("accept", accept).header("user-agent", USER_AGENT);
        if let Some(token) = &cfg.token {
            req = req.bearer_auth(token);
        }
        req.send().await.map_err(|e| e.failed("GitHub"))
    }

    /// The cover `reference` names, of a project listed, streamed from its
    /// repository; none for any other.
    async fn image_with(&self, cfg: &Config, reference: &str) -> Result<Option<ImageResponse>, PluginError> {
        let Some(id) = reference.strip_prefix(COVER) else { return Ok(None) };
        let Some((project, cover)) = cfg
            .projects
            .iter()
            .filter(|p| p.cover_id().as_deref() == Some(id))
            .find_map(|p| Some((p, p.cover.as_ref()?)))
        else {
            return Ok(None);
        };
        let path: Vec<String> = cover.split('/').map(http::encode_component).collect();
        let at = format!("/repos/{}/contents/{}", project.repository, path.join("/"));
        let answer = self.sent(cfg, &at, "application/vnd.github.raw+json").await?;
        if answer.status() == 404 {
            return Ok(None);
        }
        // GitHub calls it raw, whatever it is: its name says.
        let content_type = palantarr_sdk::content_type_of(cover).unwrap_or("application/octet-stream");
        let image = ImageResponse::passed_on(answered(answer)?, content_type)?;
        Ok(image.map(|i| ImageResponse { content_type: content_type.into(), ..i }))
    }

    /// `repository`'s newest releases, asked of GitHub.
    async fn releases(&self, cfg: &Config, repository: &str) -> Result<Vec<Published>, PluginError> {
        self.ask(cfg, &format!("/repos/{repository}/releases?per_page={RELEASES}")).await
    }

    /// `repository`'s newest releases: those read in the last [`FRESH_FOR`],
    /// else asked for; if that fails, those of the last [`KEPT_FOR`], said in
    /// the log.
    async fn listed(&self, cfg: &Config, repository: &str) -> Result<Vec<Published>, PluginError> {
        let key = (cfg.api_url.clone(), repository.to_owned());
        if let Some(releases) = self.fresh.get(&key) {
            return Ok(releases);
        }
        match self.releases(cfg, repository).await {
            Ok(releases) => {
                self.fresh.insert(key.clone(), releases.clone());
                self.kept.insert(key, releases.clone());
                Ok(releases)
            }
            Err(e) => {
                let kept = self.kept.get(&key).ok_or(e)?;
                tracing::warn!(repository, "GitHub didn't answer; its last releases stand");
                Ok(kept)
            }
        }
    }

    /// `projects`, each with its releases or why there are none.
    async fn asked<'a>(
        &self,
        cfg: &Config,
        projects: impl Iterator<Item = &'a Project>,
    ) -> Vec<(&'a Project, Result<Vec<Published>, PluginError>)> {
        futures::future::join_all(projects.map(async |p| (p, self.listed(cfg, &p.repository).await))).await
    }

    /// `indexer.search`: the projects' files whose release or repository
    /// name holds every word asked, newest first; with no query, all of
    /// them. IDs alone match nothing. One project failing is said in the
    /// log; every one failing is the answer.
    pub async fn indexer_search_with(
        &self,
        cfg: &Config,
        req: &IndexerSearchRequest,
    ) -> Result<IndexerSearchResponse, PluginError> {
        let words: Vec<String> = req.query.split_whitespace().map(palantarr_titles::key).collect();
        if words.is_empty() && !req.is_feed() {
            return Ok(IndexerSearchResponse::default());
        }
        let wanted = |p: &&Project| req.media_type.as_deref().is_none_or(|t| t == p.media_type);
        let mut results = Vec::new();
        let (mut any, mut failed) = (false, None);
        for (project, answer) in self.asked(cfg, cfg.projects.iter().filter(wanted)).await {
            match answer {
                Ok(releases) => {
                    any = true;
                    let holds = |r: &Release| {
                        let said = palantarr_titles::key(&format!("{} {}", r.title, project.repository));
                        words.iter().all(|w| said.contains(w.as_str()))
                    };
                    results.extend(files(project, &releases).filter(holds));
                }
                Err(e) => {
                    tracing::warn!(repository = %project.repository, error = %e, "a project's releases couldn't be read");
                    failed = Some(e);
                }
            }
        }
        if let Some(e) = failed.filter(|_| !any) {
            return Err(e);
        }
        if let Some(wanted) = &req.protocol {
            results.retain(|r| r.protocol_tag().is_some_and(|t| t.eq_ignore_ascii_case(wanted)));
        }
        results.sort_by(|a, b| b.publish_date.cmp(&a.publish_date));
        let results = results.into_iter().skip(req.offset.unwrap_or(0)).take(req.kept()).collect();
        Ok(IndexerSearchResponse { results })
    }

    /// Whether GitHub answers, and takes the token: asked what's left of its
    /// limit, which spends none of it.
    async fn check_upstream(&self, cfg: &Config) -> CheckOutcome {
        match self.ask::<Limits>(cfg, "/rate_limit").await {
            Ok(Limits { rate }) => CheckOutcome::ok(format!(
                "GitHub answers: {} of {} requests left this hour",
                rate.remaining, rate.limit
            )),
            Err(e) => CheckOutcome::failed(e.to_string()),
        }
    }

    /// Whether each project's releases can be read.
    async fn check_projects(&self, cfg: &Config) -> CheckOutcome {
        let asked = self.asked(cfg, cfg.projects.iter()).await;
        let failed: Vec<String> =
            asked.iter().filter_map(|(p, a)| Some(format!("{}: {}", p.repository, a.as_ref().err()?))).collect();
        match (asked.len(), failed.is_empty()) {
            (0, _) => CheckOutcome::ok("No projects listed"),
            (n, true) => CheckOutcome::ok(format!("{n} project(s) read")),
            (_, false) => CheckOutcome::failed(failed.join("; ")),
        }
    }

    /// What `project` offers, asked now.
    async fn try_project(&self, cfg: &Config, project: &Project) -> CheckOutcome {
        match self.releases(cfg, &project.repository).await {
            Ok(releases) => match files(project, &releases).count() {
                0 => CheckOutcome::failed(format!(
                    "{} has no release files these settings take ({} release(s))",
                    project.repository,
                    releases.len()
                )),
                n => CheckOutcome::ok(format!("{}: {n} file(s)", project.repository)),
            },
            Err(e) => CheckOutcome::failed(format!("{}: {e}", project.repository)),
        }
    }
}

/// `artwork`: the cover of each item its release named here
/// ([`Project::cover_id`]). GitHub isn't asked until it's shown.
fn artwork(req: &ArtworkResolveRequest) -> Vec<ArtworkMatch> {
    req.covers(ID, |id| Some(palantarr_sdk::image_ref(format!("{COVER}{id}"))))
}

/// The files `project` offers of `releases`.
fn files<'a>(project: &'a Project, releases: &'a [Published]) -> impl Iterator<Item = Release> + 'a {
    releases.iter().filter(|published| project.offers(published)).flat_map(move |published| {
        let offered = |a: &&answers::Asset| project.includes(&a.name) && http_scheme(&a.browser_download_url).is_some();
        published.assets.iter().filter(offered).map(move |asset| Release {
            title: project.release_name(published, asset),
            guid: asset.browser_download_url.clone(),
            indexer: INDEXER.into(),
            size_bytes: asset.size,
            download_url: Some(asset.browser_download_url.clone()),
            info_url: published.html_url.clone(),
            publish_date: published.published_at.clone(),
            external_ids: project.cover_id().map(|id| (ID.to_owned(), id)).into_iter().collect(),
            ..Default::default()
        })
    })
}

fn manifest_for(cfg: &Config) -> Manifest {
    let mut indexed: Vec<&str> = cfg.projects.iter().map(|p| p.media_type.as_str()).collect();
    indexed.sort_unstable();
    indexed.dedup();
    Manifest {
        uses: vec![palantarr_sdk::uses::Use::Indexer],
        id: ID.into(),
        name: "GitHub".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        offers: vec![
            OfferedCapability::new(service::INDEXER_SEARCH)
                .media_types(&indexed)
                .tag(protocol::HTTP)
                .tag(protocol::HTTPS),
            OfferedCapability::new(service::ARTWORK).media_types(&indexed),
        ],
        artwork_roles: vec![ArtworkRole::Cover],
        artwork_schemes: vec![ID.into()],
        allowed_hosts: vec!["api.github.com".into()],
        settings: settings(),
        checks: vec![
            PluginCheck { id: "upstream".into(), label: "GitHub reachable".into() },
            PluginCheck { id: "projects".into(), label: "GitHub projects readable".into() },
        ],
        docs: vec![
            Doc::operating(
                "GitHub",
                "GitHub makes the files your administrator's chosen projects release available to fetch.",
            ),
            Doc::administering("GitHub", "The files of chosen GitHub projects' releases, as an indexer."),
        ],
        ..Default::default()
    }
}

#[async_trait]
impl Plugin for GitHub {
    fn manifest(&self) -> Manifest {
        manifest_for(&Config::now())
    }

    async fn indexer_search(&self, req: IndexerSearchRequest) -> Result<IndexerSearchResponse, PluginError> {
        self.indexer_search_with(&Config::now(), &req).await
    }

    async fn artwork_resolve(&self, req: ArtworkResolveRequest) -> Result<Vec<ArtworkMatch>, PluginError> {
        Ok(artwork(&req))
    }

    async fn image(&self, reference: &str, _size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        self.image_with(&Config::now(), reference).await
    }

    async fn check(&self, id: &str) -> Result<CheckOutcome, PluginError> {
        let cfg = Config::now();
        match id {
            "upstream" => Ok(self.check_upstream(&cfg).await),
            "projects" => Ok(self.check_projects(&cfg).await),
            _ => Err(PluginError::BadRequest(format!("no check {id}"))),
        }
    }

    async fn test_setting(&self, id: &str, entry: Value) -> Result<CheckOutcome, PluginError> {
        if id != "projects" {
            return Err(PluginError::BadRequest(format!("setting {id} is not testable")));
        }
        Ok(self.try_project(&Config::now(), &Project::from_value(&entry)?).await)
    }

    palantarr_sdk::guides!();
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(GitHub, GitHub::default());

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;
