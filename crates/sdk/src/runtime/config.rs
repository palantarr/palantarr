//! How a plugin is configured: its environment, and an instance of it
//! under its own id and name.

use std::net::SocketAddr;

use serde_json::Value;

use crate::plugin::{AssetBytes, ImageResponse, Plugin, PluginError, UiFile};
use crate::{
    AppRequest, ArtworkMatch, ArtworkResolveRequest, AssetsResponse, CalendarEntry, CalendarQuery, CheckOutcome,
    FillContext, FillData, ImageSize, InstallKind, InstallSource, Item, ItemRef, ItemStatus, JobOutcome, LibraryQuery,
    Manifest, PluginEvent, RequestOutcome, SearchQuery, SearchResult,
};

/// Where the plugin listens and whom it registers with.
#[derive(Clone)]
pub struct Config {
    pub listen: SocketAddr,
    /// The server's base URL; `None` serves without registering.
    pub server: Option<String>,
    /// This plugin's base URL as the server reaches it.
    pub advertise: String,
    /// Sent as a bearer token when registering, if the server wants one.
    pub token: Option<String>,
    /// Without `token`, a file it's read from at each registration
    /// (`PALANTARR_PLUGIN_TOKEN_FILE`): the server may write it after the
    /// plugin starts.
    pub token_file: Option<std::path::PathBuf>,
    /// How this plugin was deployed, if passed in its environment.
    pub install: Option<InstallSource>,
    /// Optional instance id override (`PALANTARR_PLUGIN_ID`) so one plugin
    /// binary/image can run multiple instances side by side (e.g. `films-4k`).
    pub instance_id: Option<String>,
    /// Optional display name override (`PALANTARR_PLUGIN_NAME`, e.g. `Films 4K`).
    pub instance_name: Option<String>,
}

impl Config {
    /// From `PORT` (8080), `PALANTARR_SERVER_URL`, `PALANTARR_PLUGIN_URL`
    /// (default `http://localhost:$PORT`), `PALANTARR_PLUGIN_TOKEN` (or
    /// `PALANTARR_PLUGIN_TOKEN_FILE`),
    /// `PALANTARR_PLUGIN_ID`, `PALANTARR_PLUGIN_NAME`, and optionally
    /// `PALANTARR_INSTALL_SOURCE` (`helm` or `compose`),
    /// `PALANTARR_INSTALL_NAME` and `PALANTARR_INSTALL_NAMESPACE`.
    pub fn from_env() -> Self {
        let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        let port = port_from(var("PORT").as_deref()).unwrap_or_else(|why| {
            eprintln!("{why}");
            std::process::exit(2)
        });
        let install = install_from_vars(
            var("PALANTARR_INSTALL_SOURCE").as_deref(),
            var("PALANTARR_INSTALL_NAME"),
            var("PALANTARR_INSTALL_NAMESPACE"),
        );
        Config {
            listen: SocketAddr::from(([0, 0, 0, 0], port)),
            server: var("PALANTARR_SERVER_URL").map(|s| s.trim_end_matches('/').to_owned()),
            advertise: var("PALANTARR_PLUGIN_URL").unwrap_or_else(|| format!("http://localhost:{port}")),
            token: var("PALANTARR_PLUGIN_TOKEN"),
            token_file: var("PALANTARR_PLUGIN_TOKEN_FILE").map(Into::into),
            install,
            instance_id: var("PALANTARR_PLUGIN_ID"),
            instance_name: var("PALANTARR_PLUGIN_NAME"),
        }
    }
}

// The plugin token lets whoever has it act as the plugin: printed, it's
// only said to be there.
impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("listen", &self.listen)
            .field("server", &self.server)
            .field("advertise", &self.advertise)
            .field("token", &self.token.as_ref().map(|_| "<set>"))
            .field("token_file", &self.token_file)
            .field("install", &self.install)
            .field("instance_id", &self.instance_id)
            .field("instance_name", &self.instance_name)
            .finish()
    }
}

/// Wraps a [`Plugin`] with optional instance id/name overrides so every
/// endpoint (including `/v1/manifest`) reflects `PALANTARR_PLUGIN_ID` /
/// `PALANTARR_PLUGIN_NAME` without changing the plugin's own implementation.
pub struct InstancePlugin<P> {
    inner: P,
    id: Option<String>,
    name: Option<String>,
}

impl<P: Plugin> InstancePlugin<P> {
    pub fn new(inner: P, id: Option<String>, name: Option<String>) -> Self {
        InstancePlugin { inner, id, name }
    }
}

#[async_trait::async_trait]
impl<P: Plugin> Plugin for InstancePlugin<P> {
    fn manifest(&self) -> Manifest {
        apply_instance_overrides(self.inner.manifest(), self.id.as_deref(), self.name.as_deref())
    }
    async fn calendar(&self, q: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        self.inner.calendar(q).await
    }
    async fn library(&self, q: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        self.inner.library(q).await
    }
    async fn search(&self, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        self.inner.search(q).await
    }
    async fn request(&self, item: ItemRef) -> Result<RequestOutcome, PluginError> {
        self.inner.request(item).await
    }
    async fn check(&self, id: &str) -> Result<CheckOutcome, PluginError> {
        self.inner.check(id).await
    }
    async fn check_for(&self, id: &str, types: &[String]) -> Result<CheckOutcome, PluginError> {
        self.inner.check_for(id, types).await
    }
    fn ui_file(&self, path: &str) -> Option<UiFile> {
        self.inner.ui_file(path)
    }
    async fn made_ui_file(&self, path: &str) -> Result<Option<UiFile>, PluginError> {
        self.inner.made_ui_file(path).await
    }
    async fn made_ui_file_tag(&self, path: &str) -> Result<Option<String>, PluginError> {
        self.inner.made_ui_file_tag(path).await
    }
    fn doc_file(&self, path: &str) -> Option<UiFile> {
        self.inner.doc_file(path)
    }
    /// Under another id it's another plugin than its module says.
    fn module(&self) -> Option<std::path::PathBuf> {
        (self.manifest().id == self.inner.manifest().id).then(|| self.inner.module()).flatten()
    }
    async fn app(&self, request: AppRequest) -> Result<Value, PluginError> {
        self.inner.app(request).await
    }
    async fn fill(&self, id: &str, context: FillContext) -> Result<FillData, PluginError> {
        self.inner.fill(id, context).await
    }
    async fn request_status(&self, items: Vec<ItemRef>) -> Result<Vec<ItemStatus>, PluginError> {
        self.inner.request_status(items).await
    }
    async fn item(&self, media_type: &str, id: &str) -> Result<Option<Item>, PluginError> {
        self.inner.item(media_type, id).await
    }
    async fn policy(&self, query: crate::PolicyQuery) -> Result<crate::PolicyAnswer, PluginError> {
        self.inner.policy(query).await
    }
    async fn dataset(&self, id: &str) -> Result<crate::DatasetRows, PluginError> {
        self.inner.dataset(id).await
    }
    async fn test_setting(&self, id: &str, entry: Value) -> Result<CheckOutcome, PluginError> {
        self.inner.test_setting(id, entry).await
    }
    async fn image(&self, reference: &str, size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        self.inner.image(reference, size).await
    }
    async fn artwork_resolve(&self, req: ArtworkResolveRequest) -> Result<Vec<ArtworkMatch>, PluginError> {
        self.inner.artwork_resolve(req).await
    }
    async fn handle_capability(&self, capability: &str, payload: Value) -> Result<Value, PluginError> {
        self.inner.handle_capability(capability, payload).await
    }
    async fn on_event(&self, event: PluginEvent) -> Result<(), PluginError> {
        self.inner.on_event(event).await
    }
    async fn run_job(&self, id: &str) -> Result<JobOutcome, PluginError> {
        self.inner.run_job(id).await
    }
    async fn bring_data_forward(&self, from: u32) -> Result<(), PluginError> {
        self.inner.bring_data_forward(from).await
    }
    async fn assets(&self, media_type: &str, item_id: &str) -> Result<AssetsResponse, PluginError> {
        self.inner.assets(media_type, item_id).await
    }
    async fn asset(&self, asset_id: &str, range: Option<&str>) -> Result<AssetBytes, PluginError> {
        self.inner.asset(asset_id, range).await
    }
    async fn asset_stream(
        &self,
        asset_id: &str,
        range: Option<&str>,
    ) -> Result<crate::plugin::AssetStream, PluginError> {
        self.inner.asset_stream(asset_id, range).await
    }
    async fn open_viewer(&self, viewer: &str, item: &str) -> Result<crate::ViewerOpenResponse, PluginError> {
        self.inner.open_viewer(viewer, item).await
    }
    async fn viewer_needs(&self, viewer: &str, item: crate::ViewedItem) -> Result<crate::ViewerNeeds, PluginError> {
        self.inner.viewer_needs(viewer, item).await
    }
    async fn take_user_data(&self) -> Result<crate::UserData, PluginError> {
        self.inner.take_user_data().await
    }
    async fn bring_user_doc(&self, doc: crate::BringDoc) -> Result<crate::BroughtDoc, PluginError> {
        self.inner.bring_user_doc(doc).await
    }
    async fn bring_user_data(&self, brought: crate::BringRecords) -> Result<crate::RecordsBrought, PluginError> {
        self.inner.bring_user_data(brought).await
    }
    async fn start_session(&self, asked: crate::SessionRequest) -> Result<crate::SessionStart, PluginError> {
        self.inner.start_session(asked).await
    }
    async fn session_alive(&self, id: &str) -> Result<crate::SessionState, PluginError> {
        self.inner.session_alive(id).await
    }
    async fn end_session(&self, id: &str) -> Result<(), PluginError> {
        self.inner.end_session(id).await
    }
    async fn session_stream(&self, id: &str) -> Result<super::SessionStream, PluginError> {
        self.inner.session_stream(id).await
    }
    fn own_storage(&self) -> Option<&dyn crate::OwnStorage> {
        self.inner.own_storage()
    }
}

/// Applies optional `PALANTARR_PLUGIN_ID` / `PALANTARR_PLUGIN_NAME` overrides
/// to a plugin's manifest, rewriting slot prefixes and canned report dataset
/// references from the original id to the overridden id.
pub fn apply_instance_overrides(mut manifest: Manifest, id: Option<&str>, name: Option<&str>) -> Manifest {
    if let Some(new_id) = id.map(str::trim).filter(|s| !s.is_empty())
        && new_id != manifest.id
    {
        let old_id = manifest.id.clone();
        let old_slot_prefix = format!("{old_id}.");
        let new_slot_prefix = format!("{new_id}.");
        for s in &mut manifest.slots {
            if let Some(rest) = s.id.strip_prefix(&old_slot_prefix) {
                s.id = format!("{new_slot_prefix}{rest}");
            }
        }
        for f in &mut manifest.fills {
            if let Some(rest) = f.slot.strip_prefix(&old_slot_prefix) {
                f.slot = format!("{new_slot_prefix}{rest}");
            }
        }
        let old_ds_prefix = format!("dataset:{old_id}:");
        let new_ds_prefix = format!("dataset:{new_id}:");
        for r in &mut manifest.reports {
            if let Some(series) = r.spec.get_mut("series").and_then(Value::as_array_mut) {
                for s in series {
                    if let Some(src) = s.get("source").and_then(Value::as_str)
                        && let Some(rest) = src.strip_prefix(&old_ds_prefix)
                    {
                        s["source"] = Value::String(format!("{new_ds_prefix}{rest}"));
                    }
                }
            }
        }
        manifest.id = new_id.to_owned();
    }
    if let Some(new_name) = name.map(str::trim).filter(|s| !s.is_empty()) {
        manifest.name = new_name.to_owned();
    }
    manifest
}

pub(super) fn install_from_vars(
    source: Option<&str>,
    name: Option<String>,
    namespace: Option<String>,
) -> Option<InstallSource> {
    let kind = match source?.trim().to_ascii_lowercase().as_str() {
        "helm" => InstallKind::Helm,
        "compose" => InstallKind::Compose,
        "kubernetes" => InstallKind::Kubernetes,
        _ => return None,
    };
    Some(InstallSource { kind, name, namespace })
}

/// `PORT`, 8080 if unset; anything but a port number is refused, not
/// quietly 8080.
fn port_from(raw: Option<&str>) -> Result<u16, String> {
    match raw {
        None => Ok(8080),
        Some(p) => p.trim().parse().map_err(|_| format!("PORT is {p:?}: a port number, 1 to 65535")),
    }
}

#[cfg(test)]
mod tests {

    use crate::plugin::Caller;

    use super::*;

    #[test]
    fn an_instance_id_renames_its_own_slots_fills_and_datasets_and_nothing_else() {
        let fill = |slot: &str| -> crate::Fill {
            serde_json::from_value(serde_json::json!({
                "id": "f", "slot": slot, "label": "F", "content": {"kind": "stat"}
            }))
            .unwrap()
        };
        let slot = |id: &str| crate::Slot { id: id.into(), label: "S".into(), accepts: vec![] };
        let manifest = Manifest {
            id: "acme".into(),
            name: "Acme".into(),
            slots: vec![slot("acme.badge"), slot("acmex.badge")],
            fills: vec![fill("acme.badge"), fill("shell.theme"), fill("other.acme.badge")],
            reports: vec![crate::PluginReport {
                id: "r".into(),
                name: "R".into(),
                description: None,
                spec: serde_json::json!({"series": [
                    {"source": "dataset:acme:rows"},
                    {"source": "dataset:other:rows"},
                    {"source": "library"},
                    {"label": "no source"}
                ]}),
                needs: None,
                personal: false,
            }],
            ..Default::default()
        };

        let renamed = apply_instance_overrides(manifest.clone(), Some(" acme-4k "), Some(" Acme 4K "));
        assert_eq!(renamed.id, "acme-4k");
        assert_eq!(renamed.name, "Acme 4K");
        let slots: Vec<_> = renamed.slots.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(slots, ["acme-4k.badge", "acmex.badge"]);
        let fills: Vec<_> = renamed.fills.iter().map(|f| f.slot.as_str()).collect();
        assert_eq!(fills, ["acme-4k.badge", "shell.theme", "other.acme.badge"]);
        assert_eq!(
            renamed.reports[0].spec["series"],
            serde_json::json!([
                {"source": "dataset:acme-4k:rows"},
                {"source": "dataset:other:rows"},
                {"source": "library"},
                {"label": "no source"}
            ])
        );

        assert_eq!(apply_instance_overrides(manifest.clone(), None, None), manifest, "nothing asked");
        assert_eq!(apply_instance_overrides(manifest.clone(), Some("  "), Some("")), manifest, "blank is unset");
        assert_eq!(apply_instance_overrides(manifest.clone(), Some("acme"), None), manifest, "its own id");
        let named = apply_instance_overrides(manifest, None, Some("Other"));
        assert_eq!((named.id.as_str(), named.name.as_str()), ("acme", "Other"), "a name alone keeps the id");
    }

    #[test]
    fn a_port_is_a_port_or_refused() {
        assert_eq!(port_from(None), Ok(8080));
        assert_eq!(port_from(Some("9000")), Ok(9000));
        assert!(port_from(Some("80a")).is_err());
        assert!(port_from(Some("70000")).is_err());
    }

    #[test]
    fn the_plugin_token_and_a_callers_grant_never_print() {
        let config = Config {
            listen: "127.0.0.1:0".parse().unwrap(),
            server: None,
            advertise: "http://plugin".into(),
            token: Some("hunter2".into()),
            token_file: None,
            install: None,
            instance_id: None,
            instance_name: None,
        };
        let shown = format!("{config:?}");
        assert!(!shown.contains("hunter2") && shown.contains("http://plugin"), "{shown}");
        let caller = Caller {
            user: "ada".into(),
            name: "Ada".into(),
            group: "user".into(),
            permissions: vec![],
            grant: "the-grant".into(),
        };
        let shown = format!("{caller:?}");
        assert!(!shown.contains("the-grant") && shown.contains("ada"), "{shown}");
    }

    #[test]
    fn install_vars_parse_helm_and_compose_and_ignore_builtin_or_unknown() {
        assert_eq!(
            install_from_vars(Some("helm"), Some("my-rel".into()), Some("media".into())),
            Some(InstallSource {
                kind: InstallKind::Helm,
                name: Some("my-rel".into()),
                namespace: Some("media".into())
            })
        );
        assert_eq!(
            install_from_vars(Some("COMPOSE"), Some("plugin-books".into()), None),
            Some(InstallSource { kind: InstallKind::Compose, name: Some("plugin-books".into()), namespace: None })
        );
        assert_eq!(install_from_vars(Some("builtin"), None, None), None);
        assert_eq!(install_from_vars(Some("other"), None, None), None);
        assert_eq!(install_from_vars(None, Some("x".into()), None), None);
    }

    #[tokio::test]
    async fn configured_forwards_asset_stream_without_buffering_via_asset() {
        struct StreamOnly;
        #[async_trait::async_trait]
        impl Plugin for StreamOnly {
            fn manifest(&self) -> Manifest {
                Manifest {
                    id: "stream-only".into(),
                    name: "Stream".into(),
                    version: "0.1".into(),
                    ..Default::default()
                }
            }
            async fn asset(&self, _: &str, _: Option<&str>) -> Result<AssetBytes, PluginError> {
                panic!("Configured::asset_stream must not fall back to buffered asset()");
            }
            async fn asset_stream(&self, _: &str, _: Option<&str>) -> Result<crate::plugin::AssetStream, PluginError> {
                let (tx, chunks) = tokio::sync::mpsc::channel(2);
                let _ = tx.send(Ok(b"hello ".to_vec())).await;
                let _ = tx.send(Ok(b"world".to_vec())).await;
                Ok(crate::plugin::AssetStream { content_type: "video/mp4".into(), chunks, ..Default::default() })
            }
        }
        let wrapped = InstancePlugin::new(StreamOnly, None, None);
        let mut stream = wrapped.asset_stream("a:1", None).await.unwrap();
        let mut out = Vec::new();
        while let Some(chunk) = stream.chunks.recv().await {
            out.extend_from_slice(&chunk.unwrap());
        }
        assert_eq!(out, b"hello world");
    }
}
