//! Each plugin's token, derived from the deployment's plugin token key and
//! the plugin's id: a token registers its own id alone, and a new id needs
//! someone holding the key to derive one for it. The key itself is never
//! a token, and never given to a plugin.
//!
//! A token is `<id>.<HMAC-SHA256(key, id) in hex>`: the server reads the id
//! from it and checks it before it asks anything of the plugin.

use std::{fs, path::Path};

use ring::hmac;

/// Each token's file in a plugin's directory (`PALANTARR_PLUGIN_TOKEN_DIR`).
pub const TOKEN_FILE: &str = "plugin-token";

pub const USAGE: &str = "usage: palantarr-server plugin-token <id>..., plugin-token --write";

/// Derives and checks plugins' tokens with the deployment's key.
#[derive(Clone)]
pub struct PluginTokens {
    key: hmac::Key,
}

impl PluginTokens {
    /// From the key's text, as given (trimmed).
    pub fn new(key: &str) -> Self {
        PluginTokens { key: hmac::Key::new(hmac::HMAC_SHA256, key.trim().as_bytes()) }
    }

    /// The key a deployment gives: `PALANTARR_PLUGIN_TOKEN_KEY`, else the one
    /// in `PALANTARR_PLUGIN_TOKEN_KEY_FILE` (made there if it isn't). None
    /// with neither.
    pub fn given(var: impl Fn(&str) -> Option<String>) -> Result<Option<Self>, String> {
        let var = |k: &str| var(k).filter(|v| !v.trim().is_empty());
        Ok(match (var("PALANTARR_PLUGIN_TOKEN_KEY"), var("PALANTARR_PLUGIN_TOKEN_KEY_FILE")) {
            (Some(key), _) => Some(Self::new(&key)),
            (None, Some(file)) => Some(Self::new(&crate::secrets::load_or_create_random(Path::new(&file))?.0)),
            (None, None) => None,
        })
    }

    /// A key made for this run alone: no plugin outside the server registers.
    pub fn random() -> Self {
        Self::new(&crate::secrets::random_hex())
    }

    /// Plugin `id`'s token.
    pub fn token(&self, id: &str) -> String {
        format!("{id}.{}", hex::encode(hmac::sign(&self.key, id.as_bytes())))
    }

    /// The id `sent` was derived for with this key, if it was; compared in
    /// constant time.
    pub fn id_of(&self, sent: &str) -> Option<String> {
        let (id, _) = sent.rsplit_once('.')?;
        crate::secrets::same_secret(sent, &self.token(id)).then(|| id.to_owned())
    }

    /// Each of `ids`' token in `dir/<id>/plugin-token` (mode `0600` on
    /// Unix), replacing what was there: where Compose hands each plugin its
    /// own, and nothing else.
    pub fn write(&self, dir: &Path, ids: &[String]) -> Result<(), String> {
        for id in ids {
            if !palantarr_sdk::is_id(id) {
                return Err(format!("{id:?} isn't a plugin's id"));
            }
            let file = dir.join(id).join(TOKEN_FILE);
            let fresh = file.with_extension("new");
            palantarr_sdk::disk::discard(&fresh);
            crate::secrets::write_new(&fresh, &self.token(id))
                .and_then(|()| fs::rename(&fresh, &file))
                .map_err(|e| format!("write {}: {e}", file.display()))?;
        }
        Ok(())
    }
}

/// The plugins the deployment runs itself (`PALANTARR_DEPLOYED_PLUGINS`,
/// comma-separated ids): its word that each may be on.
pub fn deployed(var: impl Fn(&str) -> Option<String>) -> Vec<String> {
    var("PALANTARR_DEPLOYED_PLUGINS").map(|v| ids(&v)).unwrap_or_default()
}

/// Those of `deployed` the deployment starts now, so the Doctor says when
/// one doesn't come: `PALANTARR_EXPECTED_PLUGINS`, or unset, all of them.
pub fn expected(var: impl Fn(&str) -> Option<String>, deployed: &[String]) -> Vec<String> {
    let Some(named) = var("PALANTARR_EXPECTED_PLUGINS").map(|v| ids(&v)) else {
        return deployed.to_vec();
    };
    deployed.iter().filter(|id| named.contains(id)).cloned().collect()
}

/// Comma-separated ids.
fn ids(listed: &str) -> Vec<String> {
    listed.split(',').map(str::trim).filter(|id| !id.is_empty()).map(str::to_owned).collect()
}

/// `plugin-token <id>...`: each id's token, a line each, for an admin or a
/// script to hand a plugin. `plugin-token --write`: the deployed plugins'
/// (`PALANTARR_DEPLOYED_PLUGINS`) written into `PALANTARR_PLUGIN_TOKEN_DIR`,
/// as the server does when it starts. Either with the key the server reads.
/// None for any other command.
pub fn command(args: &[String], var: impl Fn(&str) -> Option<String>) -> Option<Result<String, String>> {
    if args.first().map(String::as_str) != Some("plugin-token") {
        return None;
    }
    let ids = &args[1..];
    Some((|| {
        let tokens =
            PluginTokens::given(&var)?.ok_or("no PALANTARR_PLUGIN_TOKEN_KEY or PALANTARR_PLUGIN_TOKEN_KEY_FILE")?;
        match ids {
            [write] if write == "--write" => {
                let dir = var("PALANTARR_PLUGIN_TOKEN_DIR").ok_or("--write: no PALANTARR_PLUGIN_TOKEN_DIR")?;
                tokens.write(Path::new(&dir), &deployed(&var))?;
                Ok(String::new())
            }
            [] => Err(USAGE.to_owned()),
            ids => match ids.iter().find(|id| !palantarr_sdk::is_id(id)) {
                Some(bad) => Err(format!("{bad:?} isn't a plugin's id")),
                None => Ok(ids.iter().map(|id| tokens.token(id) + "\n").collect()),
            },
        }
    })())
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::testing::{TempDir, args, env};

    use super::*;

    #[test]
    fn a_token_is_its_ids_alone() {
        let tokens = PluginTokens::new("k3y");
        let acme = tokens.token("acme");
        assert!(acme.starts_with("acme."), "{acme}");
        assert_eq!(acme.len(), "acme.".len() + 64);
        assert_eq!(tokens.id_of(&acme).as_deref(), Some("acme"));
        assert_ne!(tokens.token("other"), acme);
        // Another id's name on this one's mark, or another key's token: none.
        assert_eq!(tokens.id_of(&acme.replacen("acme", "other", 1)), None);
        assert_eq!(tokens.id_of(&PluginTokens::new("another").token("acme")), None);
        // The key itself is no token.
        assert_eq!(tokens.id_of("k3y"), None);
        assert_eq!(tokens.id_of(""), None);
        assert_eq!(PluginTokens::new(" k3y\n").token("acme"), acme, "the key's text, trimmed");
    }

    #[test]
    fn the_key_is_given_or_kept_in_its_file() {
        let tmp = TempDir::new("token-key");
        assert!(PluginTokens::given(env(&[])).unwrap().is_none());
        let given = PluginTokens::given(env(&[("PALANTARR_PLUGIN_TOKEN_KEY", "k3y".into())])).unwrap().unwrap();
        assert_eq!(given.token("acme"), PluginTokens::new("k3y").token("acme"));

        let file = tmp.path().join("key").join("plugin-token-key");
        let by_file = env(&[("PALANTARR_PLUGIN_TOKEN_KEY_FILE", file.display().to_string())]);
        let made = PluginTokens::given(&by_file).unwrap().unwrap();
        let kept = fs::read_to_string(&file).unwrap();
        assert_eq!(made.token("acme"), PluginTokens::new(&kept).token("acme"));
        assert_eq!(PluginTokens::given(&by_file).unwrap().unwrap().token("acme"), made.token("acme"), "made once");
    }

    #[test]
    fn every_deployed_plugin_is_expected_unless_some_are_named() {
        let all = ["acme".to_owned(), "films".to_owned()];
        assert_eq!(expected(env(&[]), &all), all);
        let named = env(&[("PALANTARR_EXPECTED_PLUGINS", "films, other".into())]);
        assert_eq!(expected(named, &all), ["films"], "one the deployment can't run is never expected");
    }

    #[test]
    fn each_plugin_gets_a_file_of_its_own() {
        let tmp = TempDir::new("token-files");
        let tokens = PluginTokens::new("k3y");
        tokens.write(tmp.path(), &["acme".into(), "films".into()]).unwrap();
        let read = |id: &str| fs::read_to_string(tmp.path().join(id).join(TOKEN_FILE)).unwrap();
        assert_eq!(read("acme"), tokens.token("acme"), "nothing after it: it's taken whole into a header");
        assert_eq!(read("films").trim(), tokens.token("films"));
        // Written again under another key: replaced.
        PluginTokens::new("new").write(tmp.path(), &["acme".into()]).unwrap();
        assert_eq!(read("acme").trim(), PluginTokens::new("new").token("acme"));
        assert!(tokens.write(tmp.path(), &["../up".into()]).is_err(), "never outside its directory");
    }

    #[test]
    fn the_command_derives_what_the_server_checks() {
        let key = env(&[("PALANTARR_PLUGIN_TOKEN_KEY", "k3y".into())]);
        let out = command(&args(&["plugin-token", "acme", "films"]), &key).unwrap().unwrap();
        let tokens = PluginTokens::new("k3y");
        assert_eq!(out, format!("{}\n{}\n", tokens.token("acme"), tokens.token("films")));
        assert!(command(&args(&["plugin-token"]), &key).unwrap().is_err());
        assert!(command(&args(&["plugin-token", "Not An Id"]), &key).unwrap().is_err());
        assert!(command(&args(&["plugin-token", "acme"]), env(&[])).unwrap().is_err(), "no key, no token");
        assert!(command(&args(&["backup", "-"]), &key).is_none());
    }

    #[test]
    fn the_command_writes_the_deployed_plugins_tokens() {
        let tmp = TempDir::new("token-write");
        let given = env(&[
            ("PALANTARR_PLUGIN_TOKEN_KEY", "k3y".into()),
            ("PALANTARR_DEPLOYED_PLUGINS", "acme, films,".into()),
            ("PALANTARR_PLUGIN_TOKEN_DIR", tmp.path().display().to_string()),
        ]);
        assert_eq!(command(&args(&["plugin-token", "--write"]), &given).unwrap().as_deref(), Ok(""));
        let acme = fs::read_to_string(tmp.path().join("films").join(TOKEN_FILE)).unwrap();
        assert_eq!(acme.trim(), PluginTokens::new("k3y").token("films"));
        assert_eq!(deployed(&given), ["acme", "films"]);
    }
}
