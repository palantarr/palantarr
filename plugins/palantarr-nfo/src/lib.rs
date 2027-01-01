//! palantarr-plugin-palantarr-nfo: writes canonical
//! `.nfo` XML metadata files and artwork sidecars (`poster.*`, `fanart.*`, `logo.*`,
//! `thumb.*`) next to media items on the shared media volume using `palantarr-file-ops`.
//!
//! Compiles to both a native HTTP service (`plugin` feature) and a
//! `wasm32-wasip2` component (`wasm` feature), which writes in the media
//! root an admin gave it.

use async_trait::async_trait;
use chrono::Utc;
use palantarr_sdk::{
    Artwork, CheckOutcome, Doc, Manifest, OfferedCapability, PluginCheck, PluginEvent, Setting, SettingKind,
    SidecarFile, SidecarWriteRequest, SidecarsWritten, answering,
    events::{MEDIA_AVAILABLE, MediaAvailable},
    http,
    runtime::{self, Plugin, PluginError},
    service,
};
use serde_json::Value;

pub const ID: &str = "palantarr-nfo";
const DEFAULT_MEDIA_ROOT: &str = "/media/library";
const DEFAULT_MAX_ARTWORK_BYTES: usize = 10_485_760;
/// How long a file may take to be written.
const WRITTEN_IN: std::time::Duration = std::time::Duration::from_secs(30);

/// Resolved runtime configuration for `palantarr-nfo`.
#[derive(Clone, Debug)]
pub struct SidecarConfig {
    pub media_root: String,
    pub overwrite: bool,
    pub max_artwork_bytes: usize,
}

impl Default for SidecarConfig {
    fn default() -> Self {
        Self { media_root: DEFAULT_MEDIA_ROOT.into(), overwrite: false, max_artwork_bytes: DEFAULT_MAX_ARTWORK_BYTES }
    }
}

impl SidecarConfig {
    pub fn now() -> Self {
        let s = runtime::settings();
        let media_root = s.text("mediaRoot").unwrap_or(DEFAULT_MEDIA_ROOT).to_owned();
        let overwrite = s.bool("overwrite").unwrap_or(false);
        let max_artwork_bytes = s
            .number("maxArtworkBytes")
            .map(|n| (n as usize).clamp(1024, 100 * 1024 * 1024))
            .unwrap_or(DEFAULT_MAX_ARTWORK_BYTES);
        Self { media_root, overwrite, max_artwork_bytes }
    }
}

/// Canonical `.nfo` and artwork sidecar writer plugin.
#[derive(Clone, Default)]
pub struct SidecarMetadata {
    http: http::Client,
}

impl SidecarMetadata {
    pub async fn handle_capability_with(
        &self,
        cfg: &SidecarConfig,
        capability: &str,
        payload: Value,
    ) -> Result<Value, PluginError> {
        match capability {
            service::SIDECAR_WRITE => {
                let req: SidecarWriteRequest = serde_json::from_value(payload)
                    .map_err(|e| PluginError::BadRequest(format!("invalid sidecar.write body: {e}")))?;
                serde_json::to_value(self.write(cfg, &req).await?).map_err(PluginError::upstream)
            }
            _ => Err(PluginError::Unsupported),
        }
    }

    /// An item that became available gets its sidecars: `Some` with what
    /// was written.
    pub async fn on_event_with(
        &self,
        cfg: &SidecarConfig,
        event: &PluginEvent,
    ) -> Result<Option<SidecarsWritten>, PluginError> {
        if event.kind != MEDIA_AVAILABLE {
            return Ok(None);
        }
        let Some(m) = event.payload_as::<MediaAvailable>() else { return Ok(None) };
        let asked = sidecars_for(event.media_type.as_deref().unwrap_or_default(), &m);
        if asked.is_empty() {
            return Ok(None);
        }
        let mut written = SidecarsWritten::default();
        for req in &asked {
            written.files.extend(self.write(cfg, req).await?.files);
        }
        Ok(Some(written))
    }

    /// A title's sidecars: its details (given a title), then its artwork.
    pub async fn write(&self, cfg: &SidecarConfig, req: &SidecarWriteRequest) -> Result<SidecarsWritten, PluginError> {
        validate_relative_path(&req.dir)?;
        let title = req.title.trim();
        if title.is_empty() && req.artwork.is_empty() {
            return Err(PluginError::BadRequest("nothing to write: no title and no artwork".into()));
        }
        let overwrite = req.overwrite.unwrap_or(cfg.overwrite);
        let mut files = vec![];
        if !title.is_empty() {
            let kind = normalize_kind(req.kind.as_deref());
            let filename = match req.filename.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(f) => validate_filename(f)?,
                None => default_nfo_filename(kind, title),
            };
            files.push(put(cfg, &req.dir, &filename, render_nfo_xml(req, kind).into_bytes(), overwrite).await?);
        }
        for art in &req.artwork {
            let (filename, bytes) = self.fetch_artwork(cfg, art).await?;
            files.push(put(cfg, &req.dir, &filename, bytes, overwrite).await?);
        }
        Ok(SidecarsWritten { files })
    }

    /// An image's file name (its role's, with the type's extension) and bytes.
    async fn fetch_artwork(&self, cfg: &SidecarConfig, art: &Artwork) -> Result<(String, Vec<u8>), PluginError> {
        let stem = map_artwork_role(&art.role)?;
        let url = validate_http_url(&art.url)?;
        let resp = self
            .http
            .get(&url)
            .send()
            .await
            .map_err(|e| PluginError::Upstream(format!("artwork download failed: {e}")))?;
        let status = resp.status();
        if !(200..300).contains(&status) {
            return Err(PluginError::Upstream(format!("artwork URL returned HTTP {status}")));
        }
        let ct_raw =
            resp.header("content-type").unwrap_or("").split(';').next().unwrap_or("").trim().to_ascii_lowercase();
        let ext = map_image_content_type(&ct_raw)?;
        let bytes = resp.into_bytes();
        if bytes.is_empty() {
            return Err(PluginError::Upstream("artwork response body was empty".into()));
        }
        if bytes.len() > cfg.max_artwork_bytes {
            return Err(PluginError::BadRequest(format!(
                "artwork exceeds maxArtworkBytes ({} > {})",
                bytes.len(),
                cfg.max_artwork_bytes
            )));
        }
        Ok((format!("{stem}.{ext}"), bytes.to_vec()))
    }

    pub async fn check_storage_with(&self, cfg: &SidecarConfig) -> CheckOutcome {
        let (root, shown) = (palantarr_sdk::local_path(&cfg.media_root), cfg.media_root.clone());
        let at = root.clone();
        let look = move || {
            if !at.is_dir() {
                return CheckOutcome::failed(format!("mediaRoot {shown} does not exist or is not a directory"));
            }
            match palantarr_file_ops::probe_writable(&at) {
                Ok(()) => CheckOutcome::ok(format!("mediaRoot {shown} is readable and writable")),
                Err(e) => CheckOutcome::failed(format!("mediaRoot {shown} is not writable: {e}")),
            }
        };
        answering::checked(&root, look).await
    }
}

/// Writes `bytes` as `filename` in `dir`, under the media root; unless that
/// doesn't answer.
async fn put(
    cfg: &SidecarConfig,
    dir: &str,
    filename: &str,
    bytes: Vec<u8>,
    overwrite: bool,
) -> Result<SidecarFile, PluginError> {
    let root = palantarr_sdk::local_path(&cfg.media_root);
    let rel_dir = std::path::Path::new(dir.trim());
    let (at, rel_dir, rel, len) = (root.clone(), rel_dir.to_path_buf(), rel_dir.join(filename), bytes.len());
    let write = move || {
        let dir_path = palantarr_file_ops::safe_join(&at, &rel_dir)
            .map_err(|e| PluginError::BadRequest(format!("invalid sidecar dir: {e}")))?;
        let dest = palantarr_file_ops::safe_join(&at, &rel)
            .map_err(|e| PluginError::BadRequest(format!("invalid sidecar path: {e}")))?;
        std::fs::create_dir_all(&dir_path)
            .map_err(|e| PluginError::Upstream(format!("failed to create {}: {e}", dir_path.display())))?;
        palantarr_file_ops::atomic_write(&dest, &bytes, overwrite).map_err(map_file_ops_err)?;
        Ok::<_, PluginError>(dest)
    };
    let dest = answering::within(&root, WRITTEN_IN, write).await.map_err(PluginError::upstream)??;
    let path = palantarr_sdk::host_path(&dest);
    palantarr_sdk::log::info!(path = path, bytes = len; "wrote sidecar");
    Ok(SidecarFile { path, filename: filename.into(), bytes: len })
}

#[async_trait]
impl Plugin for SidecarMetadata {
    fn manifest(&self) -> Manifest {
        Manifest {
            media_volume: true,
            uses: vec![palantarr_sdk::uses::Use::Metadata],
            id: ID.into(),
            name: "Palantarr NFO".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            offers: vec![OfferedCapability::new(service::SIDECAR_WRITE)],
            subscriptions: vec![MEDIA_AVAILABLE.into()],
            settings: vec![
                Setting::new("mediaRoot", "Media root directory", SettingKind::Directory)
                    .default_value(DEFAULT_MEDIA_ROOT)
                    .describe("Root directory on the shared media volume inside which sidecars may be written."),
                Setting::new("overwrite", "Overwrite existing sidecars", SettingKind::Bool)
                    .default_value(false)
                    .describe("Allow replacing existing .nfo or artwork files by default."),
                Setting::new("maxArtworkBytes", "Max artwork size (bytes)", SettingKind::Number)
                    .default_value(DEFAULT_MAX_ARTWORK_BYTES as i64)
                    .describe("Maximum allowed size in bytes for downloaded sidecar artwork."),
            ],
            checks: vec![PluginCheck { id: "storage".into(), label: "Shared media root writable".into() }],
            docs: vec![
                Doc::operating(
                    "Sidecar metadata",
                    "Writes each new title's details file and artwork beside it, for other media players.",
                ),
                Doc::administering(
                    "Sidecar metadata",
                    "Write .nfo metadata and artwork sidecars, as media servers read them, on shared media storage.",
                ),
            ],
            ..Default::default()
        }
    }

    async fn check(&self, id: &str) -> Result<CheckOutcome, PluginError> {
        match id {
            "storage" => Ok(self.check_storage_with(&SidecarConfig::now()).await),
            _ => Err(PluginError::Unsupported),
        }
    }

    async fn handle_capability(&self, capability: &str, payload: Value) -> Result<Value, PluginError> {
        self.handle_capability_with(&SidecarConfig::now(), capability, payload).await
    }

    async fn on_event(&self, event: PluginEvent) -> Result<(), PluginError> {
        if let Err(e) = self.on_event_with(&SidecarConfig::now(), &event).await {
            palantarr_sdk::log::warn!(event_kind = event.kind, error = e; "auto sidecar write failed");
        }
        Ok(())
    }

    palantarr_sdk::guides!();
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(SidecarMetadata, SidecarMetadata::default());

// ── Helpers ──────────────────────────────────────────────────────────────────

fn map_file_ops_err(e: palantarr_file_ops::FileOpsError) -> PluginError {
    match e {
        palantarr_file_ops::FileOpsError::AlreadyExists { .. }
        | palantarr_file_ops::FileOpsError::PathTraversal { .. }
        | palantarr_file_ops::FileOpsError::InvalidDirectory { .. } => PluginError::BadRequest(e.to_string()),
        other => PluginError::Upstream(other.to_string()),
    }
}

/// What's written for a title that became available, as `kind`: its
/// details and artwork in its folder, given one, and beside each of its
/// files with a title of its own, that file's.
fn sidecars_for(kind: &str, m: &MediaAvailable) -> Vec<SidecarWriteRequest> {
    let title = m.dir.as_deref().filter(|d| !d.trim().is_empty()).map(|dir| SidecarWriteRequest {
        dir: dir.into(),
        kind: Some(kind.into()),
        title: m.title.clone(),
        year: m.year,
        overview: m.overview.clone(),
        genres: m.genres.clone(),
        rating: m.rating,
        external_ids: m.external_ids.clone(),
        artwork: m.artwork.clone(),
        ..Default::default()
    });
    let files = m.files.iter().filter_map(|f| {
        let title = f.title.clone().filter(|t| !t.trim().is_empty())?;
        let (dir, name) = f.path.rsplit_once('/')?;
        let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
        Some(SidecarWriteRequest {
            dir: dir.into(),
            filename: Some(format!("{stem}.nfo")),
            kind: f.kind.clone(),
            title,
            year: m.year,
            external_ids: m.external_ids.clone(),
            ..Default::default()
        })
    });
    title.into_iter().chain(files).collect()
}

fn normalize_kind(raw: Option<&str>) -> &'static str {
    match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("movie") => "movie",
        Some("tvshow" | "series" | "show") => "tvshow",
        Some("episode") => "episode",
        Some("album") => "album",
        Some("book") => "book",
        _ => "generic",
    }
}

fn default_nfo_filename(kind: &str, title: &str) -> String {
    match kind {
        "movie" => "movie.nfo".into(),
        "tvshow" => "tvshow.nfo".into(),
        "album" => "album.nfo".into(),
        _ => format!("{}.nfo", sanitize_filename_segment(title)),
    }
}

fn sanitize_filename_segment(raw: &str) -> String {
    let seg = palantarr_file_ops::sanitize_segment(raw);
    if seg.is_empty() { "metadata".into() } else { seg }
}

pub fn validate_relative_path(raw: &str) -> Result<(), PluginError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(PluginError::BadRequest("dir is required".into()));
    }
    if trimmed.starts_with('/') || trimmed.starts_with('\\') || trimmed.contains('\0') {
        return Err(PluginError::BadRequest("dir must be a relative path inside mediaRoot".into()));
    }
    if trimmed.len() >= 2 && trimmed.as_bytes()[1] == b':' {
        return Err(PluginError::BadRequest("dir must not contain a drive prefix".into()));
    }
    for part in trimmed.split(['/', '\\']) {
        if part == ".." {
            return Err(PluginError::BadRequest("dir must not contain '..' path traversal".into()));
        }
    }
    Ok(())
}

fn validate_filename(raw: &str) -> Result<String, PluginError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || trimmed.contains('\0')
    {
        return Err(PluginError::BadRequest(format!("invalid filename {raw:?}")));
    }
    Ok(trimmed.to_owned())
}

pub fn map_artwork_role(role: &str) -> Result<&'static str, PluginError> {
    match role.trim().to_ascii_lowercase().as_str() {
        "cover" | "poster" => Ok("poster"),
        "backdrop" | "fanart" => Ok("fanart"),
        "logo" => Ok("logo"),
        "thumbnail" | "thumb" => Ok("thumb"),
        other => Err(PluginError::BadRequest(format!("unsupported artwork role {other:?}"))),
    }
}

pub fn map_image_content_type(ct: &str) -> Result<&'static str, PluginError> {
    match ct {
        "image/jpeg" | "image/jpg" => Ok("jpg"),
        "image/png" => Ok("png"),
        "image/webp" => Ok("webp"),
        "image/svg+xml" => Ok("svg"),
        other => Err(PluginError::BadRequest(format!(
            "unsupported artwork content-type {other:?} (expected jpeg, png, webp, or svg)"
        ))),
    }
}

fn validate_http_url(raw: &str) -> Result<String, PluginError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(PluginError::BadRequest("invalid artwork URL".into()));
    }
    let lower = trimmed.to_ascii_lowercase();
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return Err(PluginError::BadRequest("artwork URL must use http:// or https://".into()));
    }
    Ok(trimmed.to_owned())
}

/// Renders a canonical `.nfo` XML document, as media servers read it.
pub fn render_nfo_xml(req: &SidecarWriteRequest, kind: &str) -> String {
    let root_tag = match kind {
        "movie" => "movie",
        "tvshow" => "tvshow",
        "episode" => "episodedetails",
        "album" => "album",
        "book" => "book",
        _ => "metadata",
    };

    let mut xml = String::with_capacity(512);
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n");
    xml.push_str(&format!("<{root_tag}>\n"));
    xml.push_str(&format!("  <title>{}</title>\n", palantarr_xml::escape(req.title.trim())));
    if let Some(year) = req.year {
        xml.push_str(&format!("  <year>{year}</year>\n"));
    }
    if let Some(overview) = req.overview.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        xml.push_str(&format!("  <plot>{}</plot>\n", palantarr_xml::escape(overview)));
    }
    if let Some(rating) = req.rating
        && rating.is_finite()
    {
        xml.push_str(&format!("  <rating>{rating:.1}</rating>\n"));
    }
    for g in &req.genres {
        let g = g.trim();
        if !g.is_empty() {
            xml.push_str(&format!("  <genre>{}</genre>\n", palantarr_xml::escape(g)));
        }
    }

    // Choose default uniqueid preference: imdb > tmdb > tvdb > first key.
    let default_key: Option<&str> =
        [palantarr_titles::scheme::IMDB, palantarr_titles::scheme::TMDB, palantarr_titles::scheme::TVDB]
            .into_iter()
            .find(|k| req.external_ids.contains_key(*k))
            .or_else(|| req.external_ids.keys().next().map(String::as_str));

    for (k, v) in &req.external_ids {
        let k_clean = k.trim();
        let v_clean = v.trim();
        if k_clean.is_empty() || v_clean.is_empty() {
            continue;
        }
        let is_default = default_key == Some(k.as_str());
        if is_default {
            xml.push_str(&format!(
                "  <uniqueid type=\"{}\" default=\"true\">{}</uniqueid>\n",
                palantarr_xml::escape(k_clean),
                palantarr_xml::escape(v_clean)
            ));
        } else {
            xml.push_str(&format!(
                "  <uniqueid type=\"{}\">{}</uniqueid>\n",
                palantarr_xml::escape(k_clean),
                palantarr_xml::escape(v_clean)
            ));
        }
    }

    xml.push_str(&format!("  <dateadded>{}</dateadded>\n", Utc::now().format("%Y-%m-%d %H:%M:%S")));
    xml.push_str(&format!("</{root_tag}>\n"));
    xml
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    #[test]
    fn manifest_is_valid_and_declares_capabilities_and_subscriptions() {
        let m = palantarr_sdk::testing::sound_manifest(&SidecarMetadata::default(), ID);
        assert_eq!(m.offers.len(), 1);
        assert_eq!(m.subscriptions, vec![MEDIA_AVAILABLE]);
    }

    #[test]
    fn renders_escaped_nfo_for_movie_tvshow_and_book() {
        let req = SidecarWriteRequest {
            dir: "Movies/Dune (2021)".into(),
            kind: Some("movie".into()),
            title: "Dune & Part One <4K>".into(),
            year: Some(2021),
            overview: Some("Spice \"must\" flow.".into()),
            genres: vec!["Sci-Fi".into(), "Adventure".into()],
            rating: Some(8.2),
            external_ids: BTreeMap::from([("tmdb".into(), "438631".into()), ("imdb".into(), "tt1160419".into())]),
            ..Default::default()
        };
        let xml = render_nfo_xml(&req, "movie");
        assert!(xml.contains("<movie>"));
        assert!(xml.contains("<title>Dune &amp; Part One &lt;4K&gt;</title>"));
        assert!(xml.contains("<year>2021</year>"));
        assert!(xml.contains("<plot>Spice &quot;must&quot; flow.</plot>"));
        assert!(xml.contains("<genre>Sci-Fi</genre>"));
        assert!(xml.contains("<uniqueid type=\"imdb\" default=\"true\">tt1160419</uniqueid>"));
        assert!(xml.contains("<uniqueid type=\"tmdb\">438631</uniqueid>"));
        assert!(xml.contains("</movie>"));

        let tv_xml = render_nfo_xml(&req, "tvshow");
        assert!(tv_xml.contains("<tvshow>") && tv_xml.contains("</tvshow>"));

        let book_xml = render_nfo_xml(&req, "book");
        assert!(book_xml.contains("<book>") && book_xml.contains("</book>"));
    }

    #[test]
    fn maps_roles_content_types_and_rejects_traversal() {
        assert_eq!(map_artwork_role("cover").unwrap(), "poster");
        assert_eq!(map_artwork_role("poster").unwrap(), "poster");
        assert_eq!(map_artwork_role("backdrop").unwrap(), "fanart");
        assert_eq!(map_artwork_role("fanart").unwrap(), "fanart");
        assert_eq!(map_artwork_role("logo").unwrap(), "logo");
        assert_eq!(map_artwork_role("thumbnail").unwrap(), "thumb");
        assert!(map_artwork_role("unknown").is_err());

        assert_eq!(map_image_content_type("image/jpeg").unwrap(), "jpg");
        assert_eq!(map_image_content_type("image/png").unwrap(), "png");
        assert_eq!(map_image_content_type("image/webp").unwrap(), "webp");
        assert_eq!(map_image_content_type("image/svg+xml").unwrap(), "svg");
        assert!(map_image_content_type("text/html").is_err());

        assert!(validate_relative_path("../escape").is_err());
        assert!(validate_relative_path("/etc/passwd").is_err());
        assert!(validate_relative_path("Movies/Dune (2021)").is_ok());
    }
}
