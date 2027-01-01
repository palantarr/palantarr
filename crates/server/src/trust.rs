//! Which plugins' screens run in the app, and which may reach the origins
//! they declare: the one rule, read everywhere it's needed.
//!
//! A signature proves who signed a plugin, and any registry can name its
//! own signer: it earns trust only from a signer this deployment trusts
//! (`PALANTARR_TRUSTED_SIGNERS`, and the signer of the registry the image
//! was built with). An admin's choice for a plugin (in-app, framed) wins,
//! and `PALANTARR_IN_APP_PLUGINS` forces one in-app (local development).

use std::collections::BTreeSet;

use palantarr_sdk::ExpectedSigner;
use palantarr_store::plugin_trust::{PluginTrust, UiMode};

use crate::signing::VerifiedSignature;

#[derive(Clone, Debug, Default)]
pub struct Trust {
    /// `PALANTARR_IN_APP_PLUGINS`.
    in_app: BTreeSet<String>,
    signers: Vec<ExpectedSigner>,
}

impl Trust {
    pub fn new(in_app: BTreeSet<String>, signers: Vec<ExpectedSigner>) -> Self {
        Trust { in_app, signers }
    }

    /// The same, trusting `signers`.
    pub fn with_signers(self, signers: Vec<ExpectedSigner>) -> Self {
        Trust { signers, ..self }
    }

    /// Whether the plugin is signed, by a signer this deployment trusts:
    /// its issuer and identity, and the source it pins, if it pins one.
    pub fn trusted_signer(&self, row: Option<&PluginTrust>) -> bool {
        let Some(signed) = row.and_then(VerifiedSignature::recorded) else { return false };
        self.signers.iter().any(|s| signed.signed_by(s).is_ok())
    }

    /// Whether the plugin's screens run in the app, not framed.
    pub fn in_app(&self, plugin: &str, row: Option<&PluginTrust>) -> bool {
        self.in_app.contains(plugin)
            || match row.map_or(UiMode::Default, |r| r.ui_mode) {
                UiMode::InApp => true,
                UiMode::Framed => false,
                UiMode::Default => self.trusted_signer(row),
            }
    }
}

/// Every plugin's stored trust, read once: none when the store can't say
/// (nothing trusted then).
#[derive(Clone, Debug, Default)]
pub struct Stored(Vec<PluginTrust>);

impl Stored {
    pub async fn read(store: &palantarr_store::Store) -> Self {
        let read = store.all_plugin_trust().await;
        Stored(
            read.inspect_err(|e| tracing::error!(error = %e, "the plugins' stored trust can't be read: none trusted"))
                .unwrap_or_default(),
        )
    }

    /// Plugin `id`'s.
    pub fn of(&self, id: &str) -> Option<&PluginTrust> {
        self.0.iter().find(|t| t.plugin == id)
    }
}

/// `PALANTARR_TRUSTED_SIGNERS`: comma-separated `<issuer> <identity>
/// [<source-repository> [<source-ref>]]` (the identity a certificate SAN,
/// or a pattern with `*`; the source what the certificate says it built).
pub fn signers_from(raw: Option<&str>) -> Result<Vec<ExpectedSigner>, String> {
    raw.unwrap_or_default()
        .split([',', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|pair| match pair.split_whitespace().collect::<Vec<_>>()[..] {
            [issuer, identity, ref source @ ..] if source.len() <= 2 => Ok(ExpectedSigner {
                source_repository: source.first().map(|r| (*r).to_owned()),
                source_ref: source.get(1).map(|r| (*r).to_owned()),
                ..ExpectedSigner::new(issuer, identity)
            }),
            _ => Err(format!(
                "PALANTARR_TRUSTED_SIGNERS: {pair:?} isn't \"<issuer> <identity> [<source-repository> [<source-ref>]]\""
            )),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signed(issuer: &str, identity: &str) -> PluginTrust {
        PluginTrust {
            plugin: "p".into(),
            signed: true,
            issuer: Some(issuer.into()),
            identity: Some(identity.into()),
            source_repository: None,
            source_ref: None,
            digest: None,
            ui_mode: UiMode::Default,
        }
    }

    #[test]
    fn a_trusted_signer_that_pins_a_source_trusts_only_that_source() {
        let trust = Trust::default().with_signers(
            signers_from(Some(
                "https://issuer.example https://repo.example/ci@* https://repo.example/org/repo refs/heads/main",
            ))
            .unwrap(),
        );
        let built = |repository: Option<&str>, git_ref: Option<&str>| PluginTrust {
            source_repository: repository.map(Into::into),
            source_ref: git_ref.map(Into::into),
            ..signed("https://issuer.example", "https://repo.example/ci@main")
        };
        assert!(trust.trusted_signer(Some(&built(Some("https://repo.example/org/repo"), Some("refs/heads/main")))));
        // The same workflow, run for another repository or from a branch.
        assert!(!trust.trusted_signer(Some(&built(Some("https://repo.example/else/repo"), Some("refs/heads/main")))));
        assert!(!trust.trusted_signer(Some(&built(Some("https://repo.example/org/repo"), Some("refs/heads/x")))));
        assert!(!trust.trusted_signer(Some(&built(None, None))), "a signature that names no source");
    }

    #[test]
    fn only_a_trusted_signer_earns_the_in_app_default() {
        let trust = Trust::default()
            .with_signers(signers_from(Some("https://issuer.example https://repo.example/ci@*")).unwrap());
        assert!(trust.in_app("p", Some(&signed("https://issuer.example", "https://repo.example/ci@main"))));
        assert!(!trust.in_app("p", Some(&signed("https://issuer.example", "https://elsewhere.example/ci"))));
        assert!(!trust.in_app("p", Some(&signed("https://other.example", "https://repo.example/ci"))));
        assert!(!trust.in_app("p", None));
        let framed =
            PluginTrust { ui_mode: UiMode::Framed, ..signed("https://issuer.example", "https://repo.example/x") };
        assert!(!trust.in_app("p", Some(&framed)), "an admin's choice wins");
        let chosen = PluginTrust { ui_mode: UiMode::InApp, signed: false, ..signed("", "") };
        assert!(trust.in_app("p", Some(&chosen)));
    }

    #[test]
    fn trusted_signers_are_pairs() {
        assert_eq!(signers_from(None).unwrap(), vec![]);
        assert_eq!(signers_from(Some("a b, c d")).unwrap().len(), 2);
        assert!(signers_from(Some("just-an-issuer")).is_err());
        let pinned = signers_from(Some("a b https://repo.example/org/repo refs/heads/main")).unwrap();
        assert_eq!(pinned[0].source_repository.as_deref(), Some("https://repo.example/org/repo"));
        assert_eq!(pinned[0].source_ref.as_deref(), Some("refs/heads/main"));
        assert!(signers_from(Some("a b c d e")).is_err());
    }
}
