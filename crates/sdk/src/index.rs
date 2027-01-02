//! A registry's index: a YAML file listing plugins, those that exist and
//! those planned (see this repository's `registry/index.yaml`). The plugin
//! store reads it to show what can be installed; the server reads it to
//! install a deployment's plugins by id. With the `index` feature.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::HostInstallRequest;

/// The index format read here.
pub const FORMAT: u32 = 1;

/// palantarr's own registry.
pub const DEFAULT_INDEX: &str = "https://raw.githubusercontent.com/palantarr/palantarr/main/registry/index.yaml";

/// Whose host [`DEFAULT_INDEX`] is.
pub const DEFAULT_HOST: &str = "raw.githubusercontent.com";

/// The index an image was built with (the repository's `registry/`): read
/// when palantarr's own registry can't be, and by a local stack to list
/// the working tree's plugins.
pub const BUNDLED_INDEX: &str = "file:///usr/share/palantarr/registry/index.yaml";

/// The indexes read when none are configured, in order, for a build of
/// `version` (its `PALANTARR_VERSION`): a release's (`1.2.3`) image carries
/// an index of that release's artifacts and reads it first; any other build
/// reads palantarr's own registry first. Each falls back to the other.
pub fn default_indexes(version: &str) -> [&'static str; 2] {
    if is_release(version) { [BUNDLED_INDEX, DEFAULT_INDEX] } else { [DEFAULT_INDEX, BUNDLED_INDEX] }
}

/// Whether a build of `version` is a release's (`1.2.3`), rather than main's
/// or a local one.
pub fn is_release(version: &str) -> bool {
    let core = version.split(['-', '+']).next().unwrap_or_default();
    core.split('.').count() == 3 && core.split('.').all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Where the index a build of `version` carries is in palantarr's
/// repository: at the release's tag, else main's. Its icons and pictures
/// are beside it there.
pub fn published_at(version: &str) -> String {
    if is_release(version) {
        DEFAULT_INDEX.replacen("/main/", &format!("/v{version}/"), 1)
    } else {
        DEFAULT_INDEX.into()
    }
}

/// Expected keyless cosign OIDC signer for artifacts in a registry (or
/// plugin): what an install is held to.
pub use crate::ExpectedSigner as Signer;

#[derive(Debug, Clone, Deserialize)]
pub struct Index {
    pub version: u32,
    /// Default cosign OIDC signer for plugins in this registry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signer: Option<Signer>,
    #[serde(default)]
    pub plugins: Vec<Listing>,
    /// Other registries read with this one, after it. Theirs aren't followed.
    #[serde(default)]
    pub registries: Vec<Named>,
}

/// A registry another names.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Named {
    pub url: String,
    /// Who signs its plugins, whatever its own index says: the registry that
    /// names it vouches for this signer and no other.
    pub signer: Signer,
}

impl Named {
    /// Its listings, each held to the signer it's named with.
    pub fn held(&self, mut listings: Vec<Listing>) -> Vec<Listing> {
        for l in &mut listings {
            l.signer = None;
        }
        listings
    }
}

/// Each of `all` once by its address, but for those already `read`.
pub fn named<'a>(all: impl Iterator<Item = &'a Named>, read: impl Fn(&str) -> bool) -> Vec<Named> {
    let mut out: Vec<Named> = vec![];
    for r in all {
        if !read(&r.url) && !out.iter().any(|o| o.url == r.url) {
            out.push(r.clone());
        }
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Listing {
    pub id: String,
    pub name: String,
    pub description: String,
    pub kind: Kind,
    pub status: Status,
    /// Relative to the index, or a URL. Served to the browser as a `data:`
    /// URL, so the store doesn't load from the registry's host.
    pub icon: String,
    /// Screenshots of the plugin's views and Home widgets, shown in the store
    /// before install.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub screenshots: Vec<Screenshot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub media_types: Vec<String>,
    /// What it's for, from its manifest (generated).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uses: Vec<crate::uses::Use>,
    /// The services it offers, from its manifest (generated).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub offers: Vec<String>,
    /// Where its outside tool usually runs, from its manifest (generated).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream: Option<crate::Upstream>,
    /// What of the contract it can't do without ([`crate::Manifest::requires`]),
    /// from its manifest (generated).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requires: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contract: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub docs: Option<String>,
    /// Optional per-plugin cosign OIDC signer overriding the registry default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signer: Option<Signer>,
    /// Newest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub versions: Vec<Version>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScreenshotKind {
    View,
    Widget,
}

/// A screenshot of a plugin's view or Home widget, shown in the store before
/// install.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Screenshot {
    /// Relative to the index (e.g. `screenshots/library.png`), or an
    /// `http(s)://` URL on the index's own origin.
    pub src: String,
    /// Short caption naming the view or widget shown.
    pub caption: String,
    /// Whether this shows a view or a Home widget.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<ScreenshotKind>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Integration,
    Native,
    Demo,
}

/// How far a plugin is proven, by what's been run against it
/// (docs/PROJECT_STATUS.md), or that it's yet to come or on its way out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    /// Someone runs it for real, on their own upstream and media.
    InUse,
    /// Its end-to-end test runs it against the real upstream.
    TestedUpstream,
    /// No upstream; the deployed stack's `verify` exercises it.
    TestedDeployed,
    /// Unit tests and mocked upstreams only.
    Prototype,
    Deprecated,
    Planned,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Version {
    /// What its artifacts' signatures bind: a release's version, or
    /// [`MAIN`] for a build of palantarr's main branch.
    pub version: String,
    /// The container image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// The values file for the generic plugin chart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub values: Option<String>,
    /// The WebAssembly (`wasi:http`) component artifact (OCI ref or URL).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wasm: Option<String>,
    /// Optional expected `sha256:<64 hex>` digest of the `.wasm` component.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wasm_sha256: Option<String>,
    /// What it asks for, shown before it's installed: acting permissions
    /// (`acts-with.<permission>`) and the capabilities it needs. It gets
    /// only those an admin approves.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub permissions: Vec<String>,
}

impl Index {
    pub fn parse(yaml: &str) -> Result<Index, String> {
        serde_norway::from_str(yaml).map_err(|e| e.to_string())
    }

    /// Every signer its plugins may have: its own, a listing's, and those of
    /// the registries it names.
    pub fn signers(&self) -> Vec<Signer> {
        let mut out: Vec<Signer> = vec![];
        let listed = self.plugins.iter().filter_map(|l| l.signer.as_ref());
        for s in self.signer.iter().chain(listed).chain(self.registries.iter().map(|r| &r.signer)) {
            if !out.contains(s) {
                out.push(s.clone());
            }
        }
        out
    }

    /// What's wrong with it, if anything: each problem a sentence.
    pub fn problems(&self) -> Vec<String> {
        let mut p = vec![];
        if self.version != FORMAT {
            p.push(format!("format version {} (this reads {FORMAT})", self.version));
        }
        if let Some(s) = &self.signer {
            check_signer("registry", s, &mut p);
        }
        for r in &self.registries {
            check_signer(&r.url, &r.signer, &mut p);
            if !r.url.starts_with("https://") || crate::outbound::check_public_url(&r.url).is_err() {
                p.push(format!("{}: a registry named here is an https:// URL on another machine", r.url));
            }
        }
        let mut seen = BTreeSet::new();
        for l in &self.plugins {
            let at = &l.id;
            if let Some(s) = &l.signer {
                check_signer(at, s, &mut p);
            }
            if !plain_id(&l.id) {
                p.push(format!("{at}: an id is lower-case letters, digits and hyphens"));
            }
            if !seen.insert(l.id.as_str()) {
                p.push(format!("{at}: listed twice"));
            }
            if l.name.trim().is_empty() || l.description.trim().is_empty() {
                p.push(format!("{at}: needs a name and a description"));
            }
            if !l.icon.ends_with(".svg") && !l.icon.starts_with("data:image/") {
                p.push(format!("{at}: an icon is an SVG file or a data: URL"));
            }
            check_screenshots(at, &l.screenshots, &mut p);
            for (what, link) in [("source", &l.source), ("docs", &l.docs)] {
                if link.as_deref().is_some_and(|u| !web_url(u)) {
                    p.push(format!("{at}: {what} isn't an http(s) URL"));
                }
            }
            match l.status {
                Status::Planned if !l.versions.is_empty() => {
                    p.push(format!("{at}: a planned plugin has no versions yet"));
                }
                Status::Planned => {}
                _ if l.versions.is_empty() => {
                    p.push(format!("{at}: a released plugin lists at least one version"));
                }
                _ => {}
            }
            let signed = l.signer.is_some() || self.signer.is_some();
            for v in &l.versions {
                check_version(at, v, signed, &mut p);
            }
        }
        p
    }
}

/// What's wrong with version `v` of plugin `at`, signed by its listing's or
/// registry's signer when `signed`.
fn check_version(at: &str, v: &Version, signed: bool, problems: &mut Vec<String>) {
    let at = format!("{at} {}", v.version);
    if v.image.is_none() && v.wasm.is_none() {
        problems.push(format!("{at}: a version needs an image or a wasm artifact"));
    }
    if v.values.as_deref().is_some_and(|u| !web_url(u)) {
        problems.push(format!("{at}: values isn't an http(s) URL"));
    }
    for artifact in [&v.image, &v.wasm].into_iter().flatten() {
        if let Err(e) = remote_artifact(artifact) {
            problems.push(format!("{at}: {e}"));
        }
    }
    match (&v.wasm, &v.wasm_sha256) {
        (_, Some(d)) if !valid_sha256(d) => problems.push(format!("{at}: wasm_sha256 must be sha256:<64 hex digits>")),
        // Nothing else pins what's fetched: not a signature over its
        // digest, nor a reference by it.
        (Some(w), None) if crate::outbound::http_scheme(w).is_some() || !(signed || w.contains("@sha256:")) => {
            problems.push(format!("{at}: {w} needs wasm_sha256: neither a signature nor its reference pins it"));
        }
        _ => {}
    }
}

/// Whether an index's artifact (`image` or `wasm`) is another machine's:
/// an OCI reference or an http(s) URL, never a file, a path, this machine or
/// a private address. A local build installs unverified, so an index can't
/// name one, nor send its reader to fetch from its own network.
pub fn remote_artifact(reference: &str) -> Result<(), String> {
    let r = reference.trim();
    let remote = if crate::outbound::http_scheme(r).is_some() {
        crate::outbound::check_public_url(r).is_ok()
    } else {
        let name = r.strip_prefix("oci://").unwrap_or(r);
        // An OCI reference's registry is a bare `host[:port]`, judged as a URL's host.
        let registry_remote = |registry: &str| {
            let port_ok = registry.ends_with(']')
                || registry
                    .rsplit_once(':')
                    .is_none_or(|(_, p)| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
            port_ok
                && !registry.contains(['@', '?', '#'])
                && crate::outbound::check_public_url(&format!("https://{registry}/")).is_ok()
        };
        !name.is_empty()
            && !name.contains("://")
            && !name.contains('\\')
            && !name.starts_with(['/', '.'])
            && name.split_once('/').is_none_or(|(registry, _)| registry_remote(registry))
    };
    if remote { Ok(()) } else { Err(format!("{r:?} isn't on another machine: an OCI reference or an http(s) URL")) }
}

/// Which of a version's artifacts to install.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Artifact {
    /// The WebAssembly component, for the in-process plugin host.
    Wasm,
    /// The container image, for the Kubernetes installer.
    Image,
}

/// A plugin as a deployment names it: `id`, or `id@version`.
pub fn parse_spec(spec: &str) -> (&str, Option<&str>) {
    match spec.split_once('@') {
        Some((id, version)) => (id.trim(), Some(version.trim())),
        None => (spec.trim(), None),
    }
}

/// How to install `version` of `listing` (its newest if none is named) as
/// `artifact`: another machine's ([`remote_artifact`]), fetched as a
/// listing's. Signed by the listing's signer, else its registry's; with
/// either, the signature is required. On a server that `has` all it
/// requires: refused before it's fetched on any other.
pub fn install_request(
    listing: &Listing,
    registry_signer: Option<&Signer>,
    version: Option<&str>,
    artifact: Artifact,
    has: impl Fn(&str) -> bool,
) -> Result<HostInstallRequest, String> {
    let id = &listing.id;
    let lacks = crate::features::lacking(&listing.requires, has);
    if !lacks.is_empty() {
        return Err(crate::features::refusal(&listing.name, &lacks));
    }
    let v = match version {
        Some(want) => {
            listing.versions.iter().find(|v| v.version == want).ok_or(format!("{id} has no version {want}"))?
        }
        None => listing.versions.first().ok_or(format!("{id} has no versions"))?,
    };
    let signer = listing.signer.as_ref().or(registry_signer).cloned();
    let require_signature = signer.is_some().then_some(true);
    let artifact = match artifact {
        Artifact::Wasm => {
            let w = v.wasm.clone().ok_or(format!("{id} {} has no WebAssembly component", v.version))?;
            HostInstallRequest { sha256: v.wasm_sha256.clone(), ..HostInstallRequest::wasm(id, w) }
        }
        Artifact::Image => {
            let i = v.image.clone().ok_or(format!("{id} {} has no container image", v.version))?;
            HostInstallRequest::image(id, i)
        }
    };
    remote_artifact(artifact.image.as_deref().unwrap_or(&artifact.wasm))
        .map_err(|e| format!("{id} {}: {e}", v.version))?;
    Ok(HostInstallRequest { version: Some(v.version.clone()), signer, require_signature, listed: true, ..artifact })
}

/// The version an index lists a build of palantarr's `main` as: its
/// signature binds `main-<commit>`, a release's its own version.
pub const MAIN: &str = "main";

/// Whether a plugin whose Helm values file ([`Version::values`]) is `values`
/// needs more of its pod than another: folders and memory of its own
/// (`runs`), or other limits (`resources`).
pub fn asks_of_its_pod(values: &str) -> Result<bool, String> {
    fn says(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Null => false,
            serde_json::Value::Object(o) => o.values().any(says),
            serde_json::Value::Array(a) => !a.is_empty(),
            serde_json::Value::String(s) => !s.is_empty(),
            _ => true,
        }
    }
    let values: serde_json::Value = serde_norway::from_str(values).map_err(|e| e.to_string())?;
    Ok(["runs", "resources"].iter().filter_map(|k| values.get(k)).any(says))
}

/// Whether a signature that binds version `bound` (its
/// `org.opencontainers.image.version`) is one of `claimed`, a leading `v`
/// aside: a build of main (`main-<commit>`) is one of [`MAIN`] and never a
/// release, so a registry can serve neither it nor an older release as the
/// version installed. One that binds none stands for no version.
pub fn holds_version(bound: Option<&str>, claimed: &str) -> Result<(), String> {
    let bare = |v: &str| v.trim().strip_prefix('v').unwrap_or(v.trim()).to_owned();
    let Some(bound) = bound else {
        return Err(format!("its signature binds no version, so it can't stand for {claimed}"));
    };
    let of_main = claimed.trim() == MAIN && bound.strip_prefix("main-").is_some_and(|commit| !commit.is_empty());
    if of_main || bare(bound) == bare(claimed) {
        Ok(())
    } else {
        Err(format!("signed for version {bound}, not {claimed}"))
    }
}

/// A screenshot's MIME type by its name: PNG, JPEG or WebP, which the
/// server's image proxy passes (no SVG); `None` for anything else.
pub fn screenshot_type(src: &str) -> Option<&'static str> {
    let lower = src.split(['?', '#']).next().unwrap_or_default().to_ascii_lowercase();
    let ext = lower.rsplit_once('.').map(|(_, e)| e)?;
    match ext {
        "png" => Some("image/png"),
        "webp" => Some("image/webp"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        _ => None,
    }
}

fn check_screenshots(at: &str, shots: &[Screenshot], problems: &mut Vec<String>) {
    for s in shots {
        let valid_ext = screenshot_type(&s.src).is_some();
        let safe_path =
            !s.src.is_empty() && !s.src.starts_with(['/', '\\']) && !s.src.split(['/', '\\']).any(|seg| seg == "..");
        let valid_scheme = !s.src.contains("://") || web_url(&s.src);
        if !valid_ext || !safe_path || !valid_scheme {
            problems.push(format!("{at}: screenshot '{}' must be a relative or http(s) PNG, JPEG or WebP", s.src));
        }
        if s.caption.trim().is_empty() {
            problems.push(format!("{at}: screenshot '{}' needs a caption", s.src));
        }
    }
}

fn valid_sha256(d: &str) -> bool {
    d.strip_prefix("sha256:").is_some_and(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn check_signer(at: &str, s: &Signer, problems: &mut Vec<String>) {
    if !s.issuer.starts_with("https://") {
        problems.push(format!("{at}: signer.issuer must be an https:// URL"));
    }
    let given = [
        ("identity", Some(s.identity.as_str())),
        ("source_repository", s.source_repository.as_deref()),
        ("source_ref", s.source_ref.as_deref()),
    ];
    for (field, value) in given {
        if value.is_some_and(|v| v.trim().is_empty()) {
            problems.push(format!("{at}: signer.{field} must not be empty"));
        }
    }
}

fn plain_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Whether a link is an `http(s)` URL: an index's links, and what's safe
/// to put in a page's `href` (not `javascript:` or `data:`).
pub fn web_url(u: &str) -> bool {
    u.starts_with("https://") || u.starts_with("http://")
}

/// An icon reference resolved against the index's own location: a `data:`
/// URL, a path below the index, or a URL on the index's own origin. An index
/// that's a file is the deployment's own (a release's lists other
/// repositories' plugins): any public https:// URL too. Anything else is
/// none: an index mustn't send its reader to fetch elsewhere (an internal
/// address) or to read a file of its own.
pub fn resolve(base: &str, icon: &str) -> Option<String> {
    if icon.starts_with("data:") {
        return Some(icon.to_string());
    }
    if icon.contains("://") {
        fn origin(u: &str) -> Option<(&str, &str)> {
            u.split_once("://").map(|(scheme, rest)| (scheme, rest.split('/').next().unwrap_or_default()))
        }
        let allowed = if base.starts_with("http://") || base.starts_with("https://") {
            origin(icon) == origin(base)
        } else {
            icon.starts_with("https://") && crate::outbound::check_public_url(icon).is_ok()
        };
        return allowed.then(|| icon.to_string());
    }
    if icon.starts_with(['/', '\\']) || icon.split(['/', '\\']).any(|segment| segment == "..") {
        return None;
    }
    Some(match base.rfind(['/', '\\']) {
        Some(i) => format!("{}/{icon}", &base[..i]),
        None => icon.to_string(),
    })
}

/// An SVG as a `data:` URL, percent-encoding only what a URL can't hold.
pub fn svg_data_url(svg: &str) -> String {
    let mut out = String::from("data:image/svg+xml,");
    for c in svg.trim().chars() {
        match c {
            '%' => out.push_str("%25"),
            '#' => out.push_str("%23"),
            '<' => out.push_str("%3C"),
            '>' => out.push_str("%3E"),
            '"' => out.push('\''),
            '\n' | '\r' | '\t' => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_registry_names_others_by_their_address_and_signer() {
        let named = |url: &str| {
            let signer = "{issuer: https://issuer.example, identity: theirs}";
            Index::parse(&format!("version: 1\nregistries:\n  - {{url: '{url}', signer: {signer}}}\n")).unwrap()
        };
        let index = named("https://registry.example/index.yaml");
        assert_eq!(index.problems(), Vec::<String>::new());
        assert_eq!(index.signers(), [Signer::new("https://issuer.example", "theirs")], "trusted as its own");
        for near in ["http://registry.example/i.yaml", "file:///srv/i.yaml", "https://127.0.0.1/i.yaml"] {
            assert_eq!(named(near).problems().len(), 1, "{near}");
        }
        let unsigned = "version: 1\nregistries:\n  - {url: https://registry.example/i.yaml}\n";
        assert!(Index::parse(unsigned).unwrap_err().contains("signer"), "its signer is named with it");
    }

    #[test]
    fn a_named_registry_chooses_no_signer_of_its_own() {
        let named =
            Named { url: "https://registry.example/i.yaml".into(), signer: Signer::new("https://issuer.example", "a") };
        let theirs = Index::parse(
            "version: 1\nplugins:\n  - {id: x, name: X, description: d, kind: native, status: planned, icon: x.svg, signer: {issuer: https://else.example, identity: b}}\n",
        )
        .unwrap();
        assert!(theirs.plugins[0].signer.is_some());
        let twice = [named.clone(), named.clone()];
        assert_eq!(super::named(twice.iter(), |_| false).as_slice(), &twice[..1]);
        assert!(super::named(twice.iter(), |url| url == named.url).is_empty(), "one that's been read");
        assert_eq!(named.held(theirs.plugins)[0].signer, None);
    }

    #[test]
    fn a_values_file_asks_of_its_pod_only_what_it_says() {
        for (values, asks) in [
            ("image: { repository: x }\n", false),
            ("", false),
            ("runs: {}\nresources: {}\n", false),
            ("runs:\n  writable: []\n  sharedMemory: ''\n", false),
            ("runs:\n  writable:\n    - { path: /tmp, sizeLimit: 1Gi }\n", true),
            ("runs:\n  sharedMemory: 1Gi\n", true),
            ("resources:\n  limits: { memory: 1Gi }\n", true),
        ] {
            assert_eq!(asks_of_its_pod(values), Ok(asks), "{values}");
        }
        assert!(asks_of_its_pod("runs: [").is_err());
    }

    #[test]
    fn a_release_reads_the_index_it_was_built_with_first() {
        // A release's image carries an index of that release's artifacts.
        assert_eq!(default_indexes("1.2.0"), [BUNDLED_INDEX, DEFAULT_INDEX]);
        assert_eq!(default_indexes("1.2.0-rc.1"), [BUNDLED_INDEX, DEFAULT_INDEX]);
        assert_eq!(
            published_at("1.2.0"),
            "https://raw.githubusercontent.com/palantarr/palantarr/v1.2.0/registry/index.yaml"
        );
        assert_eq!(published_at("main"), DEFAULT_INDEX);
        assert!(DEFAULT_INDEX.starts_with(&format!("https://{DEFAULT_HOST}/")));
        // Any other build follows palantarr's own registry, on main.
        for other in ["main", "local", "sha-abc1234", "pr-12", "1.2", ""] {
            assert_eq!(default_indexes(other), [DEFAULT_INDEX, BUNDLED_INDEX], "{other}");
        }
    }

    const GOOD: &str = r#"
version: 1
plugins:
  - id: demo-films
    name: Demo films
    description: Films to try it with.
    kind: demo
    status: tested-upstream
    icon: icons/film.svg
    media_types: [movie]
    source: https://example.com/demo-films
    versions:
      - version: 1.0.0
        image: example.com/demo-films:1.0.0
        values: https://example.com/demo-films/values.yaml
  - id: someday
    name: Someday
    description: Not yet.
    kind: native
    status: planned
    icon: icons/someday.svg
"#;

    #[test]
    fn a_listing_says_where_its_upstream_usually_runs() {
        let index = Index::parse(&GOOD.replace("    media_types: [movie]\n", "    upstream: local\n")).unwrap();
        assert_eq!(index.plugins[0].upstream, Some(crate::Upstream::Local));
        assert_eq!(serde_json::to_value(&index.plugins[0]).unwrap()["upstream"], "local");
        assert_eq!(index.plugins[1].upstream, None);
        assert!(serde_json::to_value(&index.plugins[1]).unwrap().get("upstream").is_none());
    }

    #[test]
    fn a_good_index_has_no_problems() {
        let index = Index::parse(GOOD).unwrap();
        assert_eq!(index.plugins.len(), 2);
        assert_eq!(index.plugins[0].kind, Kind::Demo);
        assert_eq!(index.problems(), Vec::<String>::new());
    }

    #[test]
    fn problems_are_named_by_plugin() {
        let bad = GOOD
            .replace("id: someday", "id: Some Day")
            .replace("    icon: icons/someday.svg", "    icon: icons/someday.png\n    versions: [{version: 0.1.0}]");
        let p = Index::parse(&bad).unwrap().problems();
        assert!(p.iter().any(|x| x.starts_with("Some Day: an id")), "{p:?}");
        assert!(p.iter().any(|x| x.contains("an icon is an SVG")), "{p:?}");
        assert!(p.iter().any(|x| x.contains("planned plugin has no versions")), "{p:?}");
        assert!(p.iter().any(|x| x.contains("needs an image or a wasm artifact")), "{p:?}");
    }

    #[test]
    fn wasm_only_versions_and_sha256_are_validated() {
        let yaml = r#"
version: 1
plugins:
  - id: wasm-only
    name: Wasm only
    description: Runs in-process.
    kind: demo
    status: tested-upstream
    icon: icons/book.svg
    versions:
      - version: 0.1.0
        wasm: ghcr.io/palantarr/wasm-only:0.1.0
        wasm_sha256: sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
"#;
        assert_eq!(Index::parse(yaml).unwrap().problems(), Vec::<String>::new());
        let bad = yaml.replace("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef", "nope");
        assert!(Index::parse(&bad).unwrap().problems().iter().any(|x| x.contains("wasm_sha256")));
    }

    /// `GOOD` with the registry's signer, when `signed`, and its released
    /// plugin's one version listing `artifact` (`wasm: …`, `image: …`, …).
    fn listing_artifact(signed: bool, artifact: &str) -> String {
        let signer = if signed { "signer: {issuer: https://issuer.example, identity: ci}\n" } else { "" };
        let yaml = GOOD.replace("        image: example.com/demo-films:1.0.0\n", &format!("        {artifact}\n"));
        format!("{signer}{yaml}")
    }

    #[test]
    fn an_index_lists_artifacts_on_other_machines_only() {
        // A file, a path or this machine's would install unverified as a
        // local build; a private address sends its reader into its own network.
        for local in [
            "file:///etc/passwd",
            "/plugins/p.wasm",
            "C:/plugins/p.wasm",
            "..\\p.wasm",
            "http://127.0.0.1:8080/p.wasm",
            "https://localhost/p.wasm",
            "https://10.0.0.5/p.wasm",
            "localhost:5000/o/p:1",
            "127.0.0.1:5000/o/p:1",
            "oci://[::1]:5000/o/p:1",
            "192.168.1.5/o/p:1",
            "user@ghcr.io/o/p:1",
            "",
        ] {
            for field in ["wasm", "image"] {
                let yaml = listing_artifact(true, &format!("{field}: '{local}'"));
                let p = Index::parse(&yaml).unwrap().problems();
                assert!(p.iter().any(|x| x.contains("isn't on another machine")), "{field} {local}: {p:?}");
            }
            let listing = Listing {
                versions: vec![Version { wasm: Some(local.into()), ..version("1.0.0") }],
                ..Index::parse(GOOD).unwrap().plugins[0].clone()
            };
            assert!(install_request(&listing, None, None, Artifact::Wasm, |_| true).is_err(), "{local}");
        }
        for remote in ["ghcr.io/o/p:1", "oci://ghcr.io/o/p:1", "registry.example:5000/o/p:1", "nginx:1"] {
            let p = Index::parse(&listing_artifact(true, &format!("wasm: {remote}"))).unwrap().problems();
            assert_eq!(p, Vec::<String>::new(), "{remote}");
        }
    }

    #[test]
    fn a_wasm_artifact_its_signature_doesnt_pin_names_its_digest() {
        let digest = format!("sha256:{}", "a".repeat(64));
        let missing = |signed, wasm: &str| {
            let p = Index::parse(&listing_artifact(signed, &format!("wasm: {wasm}"))).unwrap().problems();
            p.iter().any(|x| x.contains("needs wasm_sha256"))
        };
        // A signed registry's OCI reference is held to its signature's digest.
        assert!(!missing(true, "ghcr.io/o/p:1"));
        // A reference by digest pins itself.
        assert!(!missing(false, &format!("ghcr.io/o/p@{digest}")));
        // Anything else names it: an unsigned tag, or a URL, signed or not.
        assert!(missing(false, "ghcr.io/o/p:1"));
        assert!(missing(true, "https://downloads.example/p.wasm"));
        let named =
            listing_artifact(false, &format!("wasm: https://downloads.example/p.wasm\n        wasm_sha256: {digest}"));
        assert_eq!(Index::parse(&named).unwrap().problems(), Vec::<String>::new());
    }

    fn version(v: &str) -> Version {
        Version { version: v.into(), image: None, values: None, wasm: None, wasm_sha256: None, permissions: vec![] }
    }

    #[test]
    fn a_released_plugin_lists_a_version() {
        let p = Index::parse(&GOOD.replace("    versions:\n", "    old_versions:\n")).unwrap().problems();
        assert_eq!(p, ["demo-films: a released plugin lists at least one version"]);
    }

    #[test]
    fn a_status_is_how_far_the_plugin_is_proven() {
        for (status, want) in [
            ("prototype", Status::Prototype),
            ("tested-deployed", Status::TestedDeployed),
            ("tested-upstream", Status::TestedUpstream),
            ("in-use", Status::InUse),
            ("planned", Status::Planned),
            ("deprecated", Status::Deprecated),
        ] {
            let index = Index::parse(&GOOD.replace("status: tested-upstream", &format!("status: {status}"))).unwrap();
            assert_eq!(index.plugins[0].status, want);
        }
        assert!(Index::parse(&GOOD.replace("status: tested-upstream", "status: available")).is_err());
    }

    #[test]
    fn a_spec_names_an_id_and_maybe_a_version() {
        assert_eq!(parse_spec("demo-films"), ("demo-films", None));
        assert_eq!(parse_spec(" demo-films@1.0.0 "), ("demo-films", Some("1.0.0")));
    }

    #[test]
    fn an_install_is_of_the_named_or_newest_version_signed_by_its_registry() {
        let mut index = Index::parse(GOOD).unwrap();
        let signer = Signer {
            source_repository: Some("https://repo.example/org/plugins".into()),
            source_ref: Some("refs/heads/main".into()),
            ..Signer::new("https://issuer.example", "ci")
        };
        let films = &mut index.plugins[0];
        films.versions.insert(
            0,
            Version {
                version: "2.0.0".into(),
                image: Some("example.com/demo-films:2.0.0".into()),
                values: None,
                wasm: Some("example.com/demo-films-wasm:2.0.0".into()),
                wasm_sha256: None,
                permissions: vec![],
            },
        );
        let needing = Listing { requires: vec!["programs".into(), "something-newer".into()], ..films.clone() };
        let why = install_request(&needing, Some(&signer), None, Artifact::Wasm, crate::features::known).unwrap_err();
        assert!(why.contains("can't do without something-newer"), "refused before it's fetched: {why}");

        let any = |_: &str| true;
        let newest = install_request(films, Some(&signer), None, Artifact::Wasm, any).unwrap();
        assert_eq!(newest.version.as_deref(), Some("2.0.0"));
        assert_eq!(newest.wasm, "example.com/demo-films-wasm:2.0.0");
        assert_eq!(newest.signer.as_ref(), Some(&signer), "with the source it pins");
        assert_eq!(newest.require_signature, Some(true));
        assert!(newest.listed, "fetched as an index's, from the public internet");

        let older = install_request(films, None, Some("1.0.0"), Artifact::Image, any).unwrap();
        assert_eq!(older.image.as_deref(), Some("example.com/demo-films:1.0.0"));
        assert_eq!((older.signer, older.require_signature), (None, None));

        assert!(
            install_request(films, None, Some("1.0.0"), Artifact::Wasm, any).unwrap_err().contains("no WebAssembly")
        );
        assert!(install_request(films, None, Some("9"), Artifact::Image, any).unwrap_err().contains("no version 9"));
    }

    #[test]
    fn a_signature_holds_the_version_it_binds_and_no_other() {
        assert_eq!(holds_version(Some("1.2.0"), "1.2.0"), Ok(()));
        assert_eq!(holds_version(Some("v1.2.0"), "1.2.0"), Ok(()), "a leading v aside");
        assert_eq!(holds_version(Some("1.2.0"), "v1.2.0"), Ok(()));
        let older = holds_version(Some("1.1.0"), "1.2.0").unwrap_err();
        assert!(older.contains("1.1.0") && older.contains("1.2.0"), "{older}");
        // A build of main is main's, never a release's.
        assert_eq!(holds_version(Some("main-0123abc"), MAIN), Ok(()));
        assert_eq!(holds_version(Some("main-0123abc"), "main-0123abc"), Ok(()));
        assert!(holds_version(Some("main-0123abc"), "1.2.0").is_err());
        assert!(holds_version(Some("main-0123abc"), "main-4567def").is_err());
        for not_main in ["main-", "mainline", "1.2.0"] {
            assert!(holds_version(Some(not_main), MAIN).is_err(), "{not_main}");
        }
        // One that binds none stands for no version.
        let unbound = holds_version(None, "1.2.0").unwrap_err();
        assert!(unbound.contains("binds no version"), "{unbound}");
        assert!(holds_version(None, MAIN).is_err());
    }

    #[test]
    fn icons_resolve_against_the_index_and_nowhere_else() {
        let remote = "https://h.example/r/index.yaml";
        assert_eq!(resolve(remote, "icons/a.svg").as_deref(), Some("https://h.example/r/icons/a.svg"));
        assert_eq!(resolve("C:/x/registry/index.yaml", "icons/a.svg").as_deref(), Some("C:/x/registry/icons/a.svg"));
        assert_eq!(
            resolve(remote, "https://h.example/i/a.svg").as_deref(),
            Some("https://h.example/i/a.svg"),
            "its origin"
        );
        assert_eq!(resolve(remote, "data:image/svg+xml,<svg/>").as_deref(), Some("data:image/svg+xml,<svg/>"));
        // Never somewhere else for the registry to fetch, or a file of its own.
        for elsewhere in [
            "https://cdn.example/a.svg",
            "http://10.0.0.1/a.svg",
            "https://h.example.evil/a.svg",
            "file:///etc/passwd.svg",
            "/etc/a.svg",
            "../../etc/a.svg",
            "icons/../../a.svg",
        ] {
            assert_eq!(resolve(remote, elsewhere), None, "{elsewhere}");
        }
        // A file is the deployment's own: a release's lists other repositories' plugins.
        let own = BUNDLED_INDEX;
        assert_eq!(resolve(own, "https://cdn.example/a.svg").as_deref(), Some("https://cdn.example/a.svg"));
        for refused in ["http://cdn.example/a.svg", "https://10.0.0.1/a.svg", "file:///etc/passwd.svg"] {
            assert_eq!(resolve(own, refused), None, "{refused}");
        }
    }

    #[test]
    fn screenshots_are_parsed_and_validated() {
        let with_shots = GOOD.replace(
            "    icon: icons/film.svg\n",
            "    icon: icons/film.svg\n    screenshots:\n      - src: screenshots/films.png\n        caption: Films view\n        kind: view\n      - src: screenshots/films-widget.png\n        caption: Coming up widget\n        kind: widget\n",
        );
        let index = Index::parse(&with_shots).unwrap();
        assert_eq!(index.problems(), Vec::<String>::new());
        assert_eq!(index.plugins[0].screenshots.len(), 2);
        assert_eq!(index.plugins[0].screenshots[0].kind, Some(ScreenshotKind::View));
        assert_eq!(index.plugins[0].screenshots[1].kind, Some(ScreenshotKind::Widget));

        let bad = with_shots
            .replace("screenshots/films.png", "../etc/passwd.png")
            .replace("caption: Coming up widget", "caption: \"\"");
        let p = Index::parse(&bad).unwrap().problems();
        assert!(p.iter().any(|x| x.contains("must be a relative or http(s) PNG, JPEG or WebP")), "{p:?}");
        assert!(p.iter().any(|x| x.contains("needs a caption")), "{p:?}");

        // The server's image proxy passes no SVG: a store could never show one.
        let svg = with_shots.replace("screenshots/films.png", "screenshots/films.svg");
        let p = Index::parse(&svg).unwrap().problems();
        assert!(p.iter().any(|x| x.contains("films.svg")), "{p:?}");
        assert_eq!(screenshot_type("a/b.PNG?x=1"), Some("image/png"));
        assert_eq!(screenshot_type("b.jpeg"), Some("image/jpeg"));
        assert_eq!(screenshot_type("b.webp#top"), Some("image/webp"));
        assert_eq!(screenshot_type("b.svg"), None);
    }

    #[test]
    fn an_svg_becomes_a_data_url() {
        assert_eq!(
            svg_data_url("<svg stroke=\"#fff\">\n</svg>"),
            "data:image/svg+xml,%3Csvg stroke='%23fff'%3E %3C/svg%3E"
        );
    }
}
