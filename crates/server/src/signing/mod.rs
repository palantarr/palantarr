//! Keyless cosign / Sigstore OCI signature verification.
//!
//! Verifies cosign signatures published alongside container images and OCI
//! `.wasm` artifacts in registries like GHCR, supporting both:
//! - classic cosign `.sig` tag manifests (`sha256-<hex>.sig`, SimpleSigning), and
//! - OCI 1.1 referrers carrying Sigstore bundles (`application/vnd.dev.sigstore.bundle.v0.3+json`).
//!
//! Each signature is verified by `sigstore-verify` against Sigstore's trusted
//! root (fetched through its TUF repository, refreshed daily, with the root
//! built in as the fallback): the certificate chains to Fulcio, the
//! transparency log proves the entry, the signature fell within the
//! certificate's validity, and it's over this artifact. Then the
//! certificate's OIDC issuer and identity are matched against the
//! registry's expected signer.
//!
//! `PALANTARR_VERIFY_SIGNATURES`: `auto` (the default) verifies OCI references
//! whenever a registry declares a signer, and lets files, mounted
//! `PALANTARR_PLUGINS_DIR` files and what's on loopback run unverified;
//! `strict` verifies every install and refuses what it can't;
//! `false` verifies nothing (the Doctor warns).

mod bundle;
mod fetch;

use palantarr_sdk::{ExpectedSigner, HostInstallRequest, index};
use palantarr_store::plugin_trust::{PluginTrust, SignedBy};
use sha2::{Digest, Sha256};

pub use self::{
    bundle::{TrustedRoot, trusted_root, verify_cosign_layer, verify_sigstore_bundle},
    fetch::{verify_oci_signature, verify_oci_signature_with_scheme},
};

/// Server-wide signature verification mode (`PALANTARR_VERIFY_SIGNATURES`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SignaturePolicy {
    /// Verify what a signer is declared for; install a local build as it
    /// is; refuse anything else unless its source is waived.
    #[default]
    Auto,
    /// Always require valid cosign verification for OCI installs with a signer.
    Strict,
    /// Disable cosign verification (offline / local development). Doctor warns.
    Disabled,
}

impl SignaturePolicy {
    /// `PALANTARR_VERIFY_SIGNATURES`: `auto` (or unset), `strict` or
    /// `false`, and nothing else.
    pub fn parse(raw: Option<&str>) -> Result<Self, String> {
        match raw.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
            None | Some("" | "auto") => Ok(SignaturePolicy::Auto),
            Some("strict") => Ok(SignaturePolicy::Strict),
            Some("false") => Ok(SignaturePolicy::Disabled),
            Some(other) => Err(format!("PALANTARR_VERIFY_SIGNATURES is {other:?}: auto, strict or false")),
        }
    }

    /// The configured mode. The server refuses to start with one that
    /// isn't (`parse`); were one to slip through, it's strict, never laxer.
    pub fn from_env() -> Self {
        Self::parse(std::env::var("PALANTARR_VERIFY_SIGNATURES").ok().as_deref()).unwrap_or(SignaturePolicy::Strict)
    }

    pub fn is_disabled(self) -> bool {
        self == SignaturePolicy::Disabled
    }

    /// What installing `source` takes: `Strict` verifies everything and
    /// refuses what it can't (this machine's images, plain URLs, files, or
    /// no declared signer), whatever a registry's waiver; `Auto` skips what
    /// a source waives (`require_flag` false), verifies what has a signer,
    /// installs a local build (a file, or from this machine) as it is, and
    /// refuses the rest.
    pub fn check(self, source: &str, signer: Option<&ExpectedSigner>, require_flag: Option<bool>) -> SignatureCheck {
        let verifiable = is_remote_oci_ref(source) && signer.is_some();
        match self {
            SignaturePolicy::Disabled => SignatureCheck::Skip,
            SignaturePolicy::Strict if verifiable => SignatureCheck::Verify,
            SignaturePolicy::Strict => SignatureCheck::Refuse(format!(
                "strict signature checks: {source} can't be verified (a signed registry's OCI reference is needed)"
            )),
            SignaturePolicy::Auto if require_flag == Some(false) => SignatureCheck::Skip,
            SignaturePolicy::Auto if verifiable => SignatureCheck::Verify,
            SignaturePolicy::Auto if is_local(source) => SignatureCheck::Skip,
            SignaturePolicy::Auto => SignatureCheck::Refuse(format!(
                "{source} has no signature to verify: install it from a registry that signs, \
                 allow unsigned installs from its source, or set PALANTARR_VERIFY_SIGNATURES=false"
            )),
        }
    }

    /// Does what installing `source` as `req` asks takes ([`Self::check`]),
    /// an index's (`listed`) only from another machine: its verified
    /// signature, which must bind the version installed
    /// ([`claimed_version`]); none when it's skipped; or why it can't
    /// install.
    pub async fn verified(
        self,
        http: &reqwest::Client,
        source: &str,
        req: &HostInstallRequest,
    ) -> Result<Option<VerifiedSignature>, String> {
        // An index's is another machine's, never a local build installed as it is.
        if req.listed {
            index::remote_artifact(source)?;
        }
        let signer = req.signer.as_ref();
        match self.check(source, signer, req.require_signature) {
            SignatureCheck::Verify => {
                let expected = signer.expect("Verify means a signer");
                let claimed = claimed_version(source, req)?;
                // An index's is asked of the public internet only.
                let http = crate::oci::client_for(req.listed, http);
                let verified = verify_oci_signature(http, source, expected).await?;
                index::holds_version(verified.version.as_deref(), &claimed).map_err(|e| format!("{source}: {e}"))?;
                Ok(Some(verified))
            }
            SignatureCheck::Skip => Ok(None),
            SignatureCheck::Refuse(why) => Err(why),
        }
    }

    /// Whether plugin `id` may run from the module of the server a device
    /// follows, which has no signature to check: not when every install
    /// needs one.
    pub fn followed(self, id: &str) -> Result<(), String> {
        match self {
            SignaturePolicy::Strict => {
                Err(format!("strict signature checks: {id}, taken from the server followed, can't be verified"))
            }
            SignaturePolicy::Auto | SignaturePolicy::Disabled => Ok(()),
        }
    }

    /// What plugin `id`, installed before from `source`, starts again with:
    /// the signature verified then (`trust`'s, when `source` is pinned to
    /// its digest), none, or refused when strict checks need one.
    pub fn kept(
        self,
        id: &str,
        source: &str,
        trust: Option<&PluginTrust>,
    ) -> Result<Option<VerifiedSignature>, String> {
        let verified = trust
            .and_then(VerifiedSignature::recorded)
            .filter(|v| !v.digest.is_empty() && source.ends_with(&format!("@{}", v.digest)));
        match verified {
            None if self == SignaturePolicy::Strict => Err(format!(
                "strict signature checks: {id} was installed unverified: install it again from a signed registry"
            )),
            kept => Ok(kept),
        }
    }
}

/// What an install does about its signature.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignatureCheck {
    /// Verify it, and refuse the install if it doesn't verify.
    Verify,
    /// Install without checking: nothing to check, or waived.
    Skip,
    /// Refuse the install: it can't be verified and must be.
    Refuse(String),
}

/// The version installing `source` as `req` states, which its signature
/// must bind: `req`'s own, else the tag `source` names. One that states
/// none is refused: there's no version to hold its signature to.
fn claimed_version(source: &str, req: &HostInstallRequest) -> Result<String, String> {
    req.version
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .or_else(|| crate::oci::tag(source))
        .map(str::to_owned)
        .ok_or_else(|| format!("{source} names no version for its signature to bind: state the version installed"))
}

/// `reference` pinned to `digest` (`registry/repo@sha256:…`): fetching it is
/// fetching what was verified, whatever its tag points at by then.
pub fn pinned(reference: &str, digest: &str) -> String {
    let base = reference.split('@').next().unwrap_or(reference);
    let (head, last) = base.rsplit_once('/').map_or(("", base), |(h, l)| (h, l));
    let name = last.split(':').next().unwrap_or(last);
    if head.is_empty() { format!("{name}@{digest}") } else { format!("{head}/{name}@{digest}") }
}

/// Whether `bytes` are what `digest` (`sha256:<hex>`) names.
pub fn matches_digest(bytes: &[u8], digest: &str) -> bool {
    digest.strip_prefix("sha256:").is_some_and(|hex| hex.eq_ignore_ascii_case(&format!("{:x}", Sha256::digest(bytes))))
}

/// Cryptographically verified signature details for an OCI artifact.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VerifiedSignature {
    pub issuer: String,
    pub identity: String,
    /// The repository the certificate says it was built from (Fulcio's
    /// `1.3.6.1.4.1.57264.1.12`), if it says.
    pub source_repository: Option<String>,
    /// The ref it was built from (`1.3.6.1.4.1.57264.1.14`), if it says.
    pub source_ref: Option<String>,
    pub digest: String,
    /// The version it binds (`org.opencontainers.image.version`), if any:
    /// what an install holds it to ([`index::holds_version`]).
    pub version: Option<String>,
}

impl VerifiedSignature {
    /// The signature a stored trust row records, if it records one.
    pub fn recorded(trust: &PluginTrust) -> Option<Self> {
        let PluginTrust { signed: true, issuer: Some(issuer), identity: Some(identity), .. } = trust else {
            return None;
        };
        Some(VerifiedSignature {
            issuer: issuer.clone(),
            identity: identity.clone(),
            source_repository: trust.source_repository.clone(),
            source_ref: trust.source_ref.clone(),
            digest: trust.digest.clone().unwrap_or_default(),
            // Held to its version when it was installed, by its digest since.
            version: None,
        })
    }

    /// Who signed, as the store records it.
    pub fn signer(&self) -> SignedBy<'_> {
        SignedBy {
            issuer: &self.issuer,
            identity: &self.identity,
            source_repository: self.source_repository.as_deref(),
            source_ref: self.source_ref.as_deref(),
        }
    }

    /// Whether it's `expected`'s: its issuer, its identity, and, where
    /// `expected` pins them, the repository and ref it was built from. A
    /// signer's identity names the workflow that signed, which another
    /// repository can run too: only the source says whose build it was.
    pub fn signed_by(&self, expected: &ExpectedSigner) -> Result<(), String> {
        if self.issuer != expected.issuer {
            return Err(format!("certificate issuer '{}' does not match expected '{}'", self.issuer, expected.issuer));
        }
        if !identity_matches(&expected.identity, &self.identity) {
            return Err(format!(
                "certificate identity '{}' does not match expected '{}'",
                self.identity, expected.identity
            ));
        }
        if let Some(want) = &expected.source_repository
            && self.source_repository.as_ref() != Some(want)
        {
            let got = self.source_repository.as_deref().unwrap_or("none");
            return Err(format!("certificate source repository '{got}' does not match expected '{want}'"));
        }
        if let Some(want) = &expected.source_ref
            && !self.source_ref.as_deref().is_some_and(|got| identity_matches(want, got))
        {
            let got = self.source_ref.as_deref().unwrap_or("none");
            return Err(format!("certificate source ref '{got}' does not match expected '{want}'"));
        }
        Ok(())
    }
}

/// Whether `source` is an OCI reference on another machine: anything but a
/// file, a path, a plain URL or this machine's registry. A short name is a
/// public registry's or another host's, and a `:dev` tag is only a tag.
pub fn is_remote_oci_ref(source: &str) -> bool {
    let s = source.trim();
    !(s.is_empty() || s.starts_with("http://") || s.starts_with("https://") || is_local(s))
}

/// Whether `source` is on this machine: a file, a path, or a URL or
/// registry on loopback. The host is the one a URL parser reads, and one
/// with a user (`http://localhost@elsewhere.example/`) is never local.
fn is_local(source: &str) -> bool {
    let s = source.trim();
    if s.starts_with("file://") || std::path::Path::new(s).is_absolute() || s.starts_with('/') {
        return true;
    }
    if s.starts_with("http://") || s.starts_with("https://") {
        return url::Url::parse(s).is_ok_and(|u| is_loopback(&u));
    }
    // An OCI reference's registry is a bare `host[:port]`: anything more
    // (a user, a path trick) isn't one, and isn't this machine.
    let Some((registry, _)) = s.strip_prefix("oci://").unwrap_or(s).split_once('/') else { return false };
    !registry.contains(['@', '\\', '?', '#'])
        && url::Url::parse(&format!("http://{registry}/")).is_ok_and(|u| is_loopback(&u))
}

/// Whether a parsed URL is this machine's, with no user.
fn is_loopback(url: &url::Url) -> bool {
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    match url.host() {
        Some(url::Host::Domain(d)) => d.eq_ignore_ascii_case("localhost"),
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

/// Matches a signer identity against a glob pattern: `*` matches any
/// sequence within one segment (never a `/` or `@`), `{a,b}` either
/// alternative.
pub fn identity_matches(pattern: &str, actual: &str) -> bool {
    if let Some((head, rest)) = pattern.split_once('{')
        && let Some((alternatives, tail)) = rest.split_once('}')
    {
        return alternatives.split(',').any(|alt| identity_matches(&format!("{head}{alt}{tail}"), actual));
    }
    star_matches(pattern, actual)
}

fn star_matches(pattern: &str, actual: &str) -> bool {
    let p = pattern.as_bytes();
    let a = actual.as_bytes();
    let (mut pi, mut ai) = (0usize, 0usize);
    let (mut star_p, mut star_a) = (None, 0usize);
    while ai < a.len() {
        if pi < p.len() && p[pi] == a[ai] {
            pi += 1;
            ai += 1;
        } else if pi < p.len() && p[pi] == b'*' {
            star_p = Some(pi);
            pi += 1;
            star_a = ai;
        } else if let Some(sp) = star_p
            && !matches!(a[star_a], b'/' | b'@')
        {
            pi = sp + 1;
            star_a += 1;
            ai = star_a;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == b'*' {
        pi += 1;
    }
    pi == p.len()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use base64::Engine as _;
    use serde_json::Value;

    use super::*;

    #[test]
    fn the_signature_mode_is_one_of_three_and_a_typo_is_strict() {
        assert_eq!(SignaturePolicy::parse(None), Ok(SignaturePolicy::Auto));
        assert_eq!(SignaturePolicy::parse(Some(" Auto ")), Ok(SignaturePolicy::Auto));
        assert_eq!(SignaturePolicy::parse(Some("strict")), Ok(SignaturePolicy::Strict));
        assert_eq!(SignaturePolicy::parse(Some("false")), Ok(SignaturePolicy::Disabled));
        for other in ["off", "0", "required", "stirct"] {
            assert!(SignaturePolicy::parse(Some(other)).is_err(), "{other}");
        }
    }

    #[test]
    fn palantarrs_signer_is_main_and_version_tags_only() {
        let signer = palantarr_sdk::index::Index::parse(include_str!("../../../../registry/index.yaml"))
            .unwrap()
            .signer
            .unwrap();
        // Its workflow can be called from any repository: only palantarr's
        // own build, from main or a version tag, is palantarr's.
        let built = |repository: &str, git_ref: &str| VerifiedSignature {
            issuer: signer.issuer.clone(),
            identity: "https://github.com/palantarr/palantarr/.github/workflows/images.yml@refs/heads/main".into(),
            source_repository: Some(repository.into()),
            source_ref: Some(git_ref.into()),
            ..VerifiedSignature::default()
        };
        let home = "https://github.com/palantarr/palantarr";
        for ok in ["refs/heads/main", "refs/tags/v1.2.0"] {
            assert_eq!(built(home, ok).signed_by(&signer), Ok(()), "{ok}");
        }
        assert!(built("https://github.com/someone/else", "refs/heads/main").signed_by(&signer).is_err());
        assert!(built(home, "refs/heads/feature").signed_by(&signer).is_err());
        let ours = signer.identity;
        let ci = "https://github.com/palantarr/palantarr/.github/workflows/images.yml@";
        for ok in ["refs/heads/main", "refs/tags/v1.2.0"] {
            assert!(identity_matches(&ours, &format!("{ci}{ok}")), "{ok}");
        }
        // Another workflow on main can't sign as palantarr.
        assert!(!identity_matches(
            &ours,
            "https://github.com/palantarr/palantarr/.github/workflows/ci.yml@refs/heads/main"
        ));
        // A branch or a pull request's build can't sign as palantarr.
        for no in ["refs/heads/feature", "refs/pull/7/merge", "refs/tags/latest", "refs/heads/main-x"] {
            assert!(!identity_matches(&ours, &format!("{ci}{no}")), "{no}");
        }
    }

    #[test]
    fn a_plugin_repositorys_signer_is_the_workflow_at_a_commit() {
        // As tools/lift/write.mjs names it.
        let named = "https://github.com/palantarr/palantarr/.github/workflows/images.yml@*";
        let ci = "https://github.com/palantarr/palantarr/.github/workflows/images.yml@";
        assert!(identity_matches(named, &format!("{ci}0123456789abcdef0123456789abcdef01234567")));
        for no in ["refs/heads/main", "refs/heads/feature", "refs/tags/v1.2.0"] {
            assert!(!identity_matches(named, &format!("{ci}{no}")), "{no}");
        }
    }

    #[test]
    fn an_identity_may_name_alternatives() {
        let p = "https://ci.example/w.yml@refs/{heads/main,tags/v*}";
        assert!(identity_matches(p, "https://ci.example/w.yml@refs/heads/main"));
        assert!(identity_matches(p, "https://ci.example/w.yml@refs/tags/v2"));
        assert!(!identity_matches(p, "https://ci.example/w.yml@refs/heads/dev"));
        assert!(!identity_matches(p, "https://ci.example/w.yml@refs/{heads/main,tags/v*}"));
    }

    #[test]
    fn a_star_stays_within_its_segment() {
        let p = "https://ci.example/org/*/.github/workflows/release.yml@refs/tags/*";
        assert!(identity_matches(p, "https://ci.example/org/repo/.github/workflows/release.yml@refs/tags/v1"));
        for no in [
            "https://ci.example/org/repo/fork/.github/workflows/release.yml@refs/tags/v1",
            "https://ci.example/org/repo/.github/workflows/release.yml@refs/tags/v1/x",
        ] {
            assert!(!identity_matches(p, no), "{no}");
        }
        assert!(!identity_matches("https://ci.example/org/*", "https://ci.example/org/repo@refs/heads/main"));
        assert!(identity_matches("*@example.com", "someone@example.com"));
        assert!(!identity_matches("*@example.com", "someone@evil.example@example.com"));
        for anyone in ["https://ci.example/org/repo", "someone@example.com"] {
            assert!(!identity_matches("*", anyone), "a bare star is no one: {anyone}");
        }
    }

    #[test]
    fn glob_identity_and_remote_oci_detection_work() {
        assert!(identity_matches(
            "https://github.com/palantarr/palantarr/.github/workflows/ci.yml@refs/heads/*",
            "https://github.com/palantarr/palantarr/.github/workflows/ci.yml@refs/heads/main"
        ));
        assert!(!identity_matches(
            "https://github.com/palantarr/palantarr/.github/workflows/ci.yml@refs/heads/*",
            "https://github.com/attacker/palantarr/.github/workflows/ci.yml@refs/heads/main"
        ));
        assert!(is_remote_oci_ref("ghcr.io/palantarr/images/palantarr-plugin-requests-wasm:main"));
        assert!(!is_remote_oci_ref("file:///tmp/demo.wasm"));
        assert!(!is_remote_oci_ref("http://127.0.0.1:8080/demo.wasm"));
        assert!(!is_remote_oci_ref("localhost:5000/demo:main"));
    }

    fn signer() -> ExpectedSigner {
        ExpectedSigner::new("https://issuer.example", "https://ci.example/*")
    }

    #[test]
    fn strict_verifies_every_install_and_refuses_what_it_cant_verify() {
        let p = SignaturePolicy::Strict;
        assert_eq!(p.check("ghcr.io/org/plugin-wasm:1.0", Some(&signer()), None), SignatureCheck::Verify);
        // Waiving a registry doesn't waive Strict.
        assert_eq!(p.check("ghcr.io/org/plugin-wasm:1.0", Some(&signer()), Some(false)), SignatureCheck::Verify);
        for unverifiable in
            ["localhost:5000/org/plugin:1.0", "https://downloads.example/plugin.wasm", "file:///plugins/plugin.wasm"]
        {
            assert!(
                matches!(p.check(unverifiable, Some(&signer()), None), SignatureCheck::Refuse(_)),
                "{unverifiable}"
            );
        }
        assert!(matches!(p.check("ghcr.io/org/plugin-wasm:1.0", None, None), SignatureCheck::Refuse(_)));
    }

    #[test]
    fn auto_verifies_signed_registries_and_skips_waived_and_local_ones() {
        let p = SignaturePolicy::Auto;
        assert_eq!(p.check("ghcr.io/org/plugin-wasm:1.0", Some(&signer()), None), SignatureCheck::Verify);
        assert_eq!(p.check("ghcr.io/org/plugin-wasm:1.0", Some(&signer()), Some(false)), SignatureCheck::Skip);
        for local in ["file:///plugins/plugin.wasm", "http://127.0.0.1:8080/demo.wasm", "localhost:5000/org/plugin:1.0"]
        {
            assert_eq!(p.check(local, None, None), SignatureCheck::Skip, "{local}");
        }
        assert_eq!(SignaturePolicy::Disabled.check("ghcr.io/org/p:1", Some(&signer()), None), SignatureCheck::Skip);
    }

    #[test]
    fn only_this_machine_is_local() {
        let p = SignaturePolicy::Auto;
        for local in [
            "file:///plugins/plugin.wasm",
            "/plugins/plugin.wasm",
            "http://localhost:8080/demo.wasm",
            "http://127.0.0.1:8080/demo.wasm",
            "https://[::1]:8443/demo.wasm",
            "localhost:5000/org/plugin:1.0",
            "127.0.0.1:5000/org/plugin:1.0",
            "[::1]:5000/org/plugin:1.0",
        ] {
            assert_eq!(p.check(local, None, None), SignatureCheck::Skip, "{local}");
        }
        // A short name is a public registry's or another host's, and a
        // `:dev` tag is a tag: none is this machine's.
        for remote in
            ["org/plugin:1.0", "plugin:1.0", "registry/org/plugin:1.0", "ghcr.io/org/plugin:dev", "plugins/plugin.wasm"]
        {
            assert!(matches!(p.check(remote, None, None), SignatureCheck::Refuse(_)), "{remote}");
            assert_eq!(p.check(remote, Some(&signer()), None), SignatureCheck::Verify, "{remote}");
        }
    }

    #[test]
    fn a_loopback_name_in_userinfo_is_not_this_machine() {
        let p = SignaturePolicy::Auto;
        for elsewhere in [
            "http://localhost:1@evil.example/p.wasm",
            "https://127.0.0.1@evil.example/p.wasm",
            "http://user:pw@localhost/p.wasm",
            "http://localhost@evil.example:8080/p.wasm",
            "http://evil.example\\@localhost/p.wasm",
            "localhost@evil.example/org/plugin:1.0",
            "oci://localhost:1@evil.example/org/plugin:1.0",
            "user@localhost:5000/org/plugin:1.0",
        ] {
            assert!(matches!(p.check(elsewhere, None, None), SignatureCheck::Refuse(_)), "{elsewhere}");
        }
    }

    #[test]
    fn auto_refuses_an_unsigned_remote_install_unless_its_waived() {
        let p = SignaturePolicy::Auto;
        for remote in ["ghcr.io/org/plugin-wasm:1.0", "https://downloads.example/plugin.wasm"] {
            assert!(matches!(p.check(remote, None, None), SignatureCheck::Refuse(_)), "{remote}");
            assert_eq!(p.check(remote, None, Some(false)), SignatureCheck::Skip, "{remote}: waived");
        }
    }

    #[test]
    fn what_is_fetched_is_held_to_its_digest() {
        assert_eq!(pinned("ghcr.io/org/plugin-wasm:1.0", "sha256:ab"), "ghcr.io/org/plugin-wasm@sha256:ab");
        assert_eq!(pinned("localhost:5000/org/p:1@sha256:00", "sha256:ab"), "localhost:5000/org/p@sha256:ab");
        let digest = format!("sha256:{:x}", Sha256::digest(b"the manifest"));
        assert!(matches_digest(b"the manifest", &digest));
        assert!(!matches_digest(b"another manifest", &digest));
        assert!(!matches_digest(b"the manifest", "sha512:00"));
    }

    #[test]
    fn a_verified_install_states_its_version() {
        let req = |version: Option<&str>| HostInstallRequest {
            version: version.map(str::to_owned),
            ..HostInstallRequest::image("p", "unused")
        };
        let digest = format!("sha256:{}", "a".repeat(64));
        assert_eq!(claimed_version("ghcr.io/o/p:main", &req(Some("1.2.0"))).as_deref(), Ok("1.2.0"), "its own first");
        assert_eq!(claimed_version("ghcr.io/o/p:main", &req(None)).as_deref(), Ok("main"), "else its tag");
        assert_eq!(claimed_version(&format!("ghcr.io/o/p:1.2.0@{digest}"), &req(Some(" "))).as_deref(), Ok("1.2.0"));
        for none in [format!("ghcr.io/o/p@{digest}"), "ghcr.io/o/p".into(), "localhost:5000/o/p".into()] {
            let err = claimed_version(&none, &req(None)).unwrap_err();
            assert!(err.contains("names no version"), "{none}: {err}");
        }
    }

    #[tokio::test]
    async fn a_signed_install_with_no_version_is_refused_before_anything_is_fetched() {
        let req = HostInstallRequest {
            signer: Some(signer()),
            ..HostInstallRequest::image("p", format!("unreachable.invalid/o/p@sha256:{}", "a".repeat(64)))
        };
        let source = req.image.clone().unwrap();
        for policy in [SignaturePolicy::Auto, SignaturePolicy::Strict] {
            let err = policy.verified(&reqwest::Client::new(), &source, &req).await.unwrap_err();
            assert!(err.contains("names no version"), "{policy:?}: {err}");
        }
    }

    /// The corpus's first case: cosign v3.0.2's real keyless signature.
    pub(super) fn real_case() -> (Vec<u8>, BTreeMap<String, String>, String, ExpectedSigner) {
        let cases: Vec<Value> = serde_json::from_str(include_str!("../../tests/signatures/cosign.json")).unwrap();
        let c = &cases[0];
        let payload = base64::engine::general_purpose::STANDARD.decode(c["payload"].as_str().unwrap()).unwrap();
        let annotations = serde_json::from_value(c["annotations"].clone()).unwrap();
        let signer = serde_json::from_value(c["signer"].clone()).unwrap();
        (payload, annotations, c["digest"].as_str().unwrap().to_owned(), signer)
    }
}
