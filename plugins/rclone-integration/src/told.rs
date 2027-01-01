//! What rclone says went wrong, as a user is told it: without a secret, or
//! rclone's own commands for it.

use palantarr_sdk::runtime::PluginError;

/// What a storage says when it won't have the sign-in.
const REFUSED: [&str; 14] = [
    "401",
    "403",
    "accessdenied",
    "attempted logon is invalid",
    "handshake failed",
    "host key",
    "invalid_client",
    "invalid_grant",
    "invalidaccesskeyid",
    "key mismatch",
    "signaturedoesnotmatch",
    "unable to authenticate",
    "unauthorized",
    "forbidden",
];
/// What one with no room left says, some of it as a refusal (403).
const FULL: [&str; 6] = [
    "insufficient storage",
    "insufficient_space",
    "no space left",
    "quotaexceeded",
    "quotalimitreached",
    "disk is full",
];
/// The longest of it that's told.
const LONGEST: usize = 400;

/// `said` without any of the `secrets`, however long it was.
fn without(said: &str, secrets: &[String]) -> String {
    let mut said = said.to_owned();
    for secret in secrets.iter().filter(|s| s.len() > 3) {
        said = said.replace(secret.as_str(), "…");
    }
    said
}

/// A failure of rclone's, told.
pub fn failure(said: &str, secrets: &[String]) -> PluginError {
    let said = without(said, secrets);
    let said = said.split(" - try refreshing with").next().unwrap_or_default();
    let said = ["error in ListJSON: ", "failed to make Fs: ", "NewFs: "]
        .iter()
        .fold(said, |s, p| s.strip_prefix(p).unwrap_or(s));
    let low = said.to_lowercase();
    let told: String = said.chars().take(LONGEST).collect();
    if low.contains("host key") || low.contains("key mismatch") {
        return PluginError::refused(format!(
            "the host shows another key than the one kept. If that's as it should be, clear The host's key and give \
             the sign-in again ({told})"
        ));
    }
    if FULL.iter().any(|w| low.contains(w)) {
        return PluginError::Upstream(format!("the storage is full: make room there, or keep fewer copies ({told})"));
    }
    // A host that isn't there may have any number in its name.
    let unreached = ["no such host", "connection refused", "i/o timeout"].iter().any(|w| low.contains(w));
    if !unreached && REFUSED.iter().any(|w| low.contains(w)) {
        return PluginError::refused(format!("the storage refused the sign-in: {told}"));
    }
    PluginError::Upstream(told)
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::FailureKind;

    use super::*;

    #[test]
    fn a_refused_sign_in_is_told_from_a_storage_that_isnt_there() {
        for refused in [
            "error in ListJSON: read metadata failed: 401 Unauthorized: 401 Unauthorized",
            "NewFs: couldn't connect SSH: ssh: handshake failed: ssh: unable to authenticate",
            "couldn't connect SMB: response error: The attempted logon is invalid.",
            "couldn't fetch token: invalid_grant: maybe token expired? - try refreshing with \"rclone config\"",
            "ssh: handshake failed: knownhosts: key mismatch",
        ] {
            let told = failure(refused, &[]);
            assert_eq!(told.why().kind, FailureKind::Refused, "{refused}");
            assert!(!told.to_string().contains("try refreshing"), "{told}");
        }
        for unreached in ["dial tcp: lookup a401.example: no such host", "dial tcp 192.0.2.1:22: connection refused"] {
            assert_eq!(failure(unreached, &[]).why().kind, FailureKind::Unanswered, "{unreached}");
        }
    }

    #[test]
    fn a_full_storage_is_no_refused_sign_in() {
        for full in [
            "googleapi: Error 403: The user's Drive storage quota has been exceeded., storageQuotaExceeded",
            "too_many_write: path/insufficient_space/..",
            "507 Insufficient Storage",
            "sftp: write /srv/a: no space left on device",
        ] {
            let told = failure(full, &[]);
            assert_eq!(told.why().kind, FailureKind::Unanswered, "{full}");
            assert!(told.to_string().contains("make room there"), "{told}");
        }
    }

    #[test]
    fn no_secret_is_told() {
        let said = failure("Get https://files.example/?key=hunter22: 500", &["hunter22".into(), "e".into()]);
        assert_eq!(said.to_string(), "upstream: Get https://files.example/?key=…: 500");
    }
}
