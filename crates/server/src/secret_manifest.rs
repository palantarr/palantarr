//! `secret-manifest`: a Kubernetes Secret written as a manifest, for the
//! chart's bootstrap Job to apply with kubectl alone (its image has no
//! shell). Each entry is a literal, a file's contents, or a value already
//! kept (an optional `secretKeyRef` in the Job's environment) else a random
//! one: applied again, a kept value stays as it was.

use std::{fs, path::Path};

use serde_json::{Map, Value, json};

pub const USAGE: &str = "usage: palantarr-server secret-manifest <file> <name> <key>=<literal> | <key><<path> | <key>?<VAR>[:<length> | <<path>]...";

/// A random value's length in hex digits, unless an entry gives one.
const RANDOM_LENGTH: usize = 64;

/// `secret-manifest <file> <name> <entry>...`: Secret `name` written to
/// `file` as JSON, which kubectl applies. `var` reads the environment.
/// None for any other command.
pub fn command(args: &[String], var: impl Fn(&str) -> Option<String>) -> Option<Result<String, String>> {
    if args.first().map(String::as_str) != Some("secret-manifest") {
        return None;
    }
    let [_, file, name, entries @ ..] = args else { return Some(Err(USAGE.to_owned())) };
    if entries.is_empty() {
        return Some(Err(USAGE.to_owned()));
    }
    Some((|| {
        let mut data = Map::new();
        for entry in entries {
            let (key, value) = entry_value(entry, &var)?;
            data.insert(key, Value::String(value));
        }
        let manifest = json!({
            "apiVersion": "v1",
            "kind": "Secret",
            "metadata": { "name": name },
            "type": "Opaque",
            "stringData": data,
        });
        // Its owner's alone (0600), as the secrets it holds: an earlier one
        // goes first.
        match fs::remove_file(file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("replace {file}: {e}")),
            _ => {}
        }
        crate::secrets::write_new(Path::new(file), &manifest.to_string()).map_err(|e| format!("write {file}: {e}"))?;
        Ok(String::new())
    })())
}

/// One entry's key and value: `key=literal`, `key<path` (the file's
/// contents, trimmed), `key?VAR[:length]` (`VAR`'s value, else a random
/// one of `length` hex digits) or `key?VAR<path` (`VAR`'s, else the file's).
fn entry_value(entry: &str, var: &impl Fn(&str) -> Option<String>) -> Result<(String, String), String> {
    let at = entry.find(['=', '<', '?']).ok_or_else(|| format!("{entry:?}: {USAGE}"))?;
    let (key, rest) = entry.split_at(at);
    if key.is_empty() {
        return Err(format!("{entry:?}: no key"));
    }
    let given = &rest[1..];
    let value = match &rest[..1] {
        "=" => given.to_owned(),
        "<" => read(given)?,
        _ if given.contains('<') => {
            let (name, path) = given.split_once('<').unwrap_or_default();
            match var(name) {
                Some(kept) => kept,
                None => read(path)?,
            }
        }
        _ => {
            let (name, length) = match given.split_once(':') {
                Some((name, n)) => (name, n.parse().map_err(|_| format!("{entry:?}: {n:?} isn't a length"))?),
                None => (given, RANDOM_LENGTH),
            };
            var(name).unwrap_or_else(|| random_hex(length))
        }
    };
    Ok((key.to_owned(), value))
}

/// File `path`'s contents, trimmed.
fn read(path: &str) -> Result<String, String> {
    Ok(fs::read_to_string(Path::new(path)).map_err(|e| format!("read {path}: {e}"))?.trim().to_owned())
}

/// `length` random hex digits.
fn random_hex(length: usize) -> String {
    let mut out = String::new();
    while out.len() < length {
        out.push_str(&crate::secrets::random_hex());
    }
    out.truncate(length);
    out
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::testing::{TempDir, args, env};

    use super::*;

    fn written(tmp: &TempDir, entries: &[&str], vars: &[(&str, String)]) -> Value {
        let file = tmp.path().join("m").join("secret.json").display().to_string();
        let mut a = vec!["secret-manifest", &file, "acme-keys"];
        a.extend_from_slice(entries);
        command(&args(&a), env(vars)).unwrap().unwrap();
        serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap()
    }

    #[test]
    fn a_secret_of_literals_files_and_kept_or_random_values() {
        let tmp = TempDir::new("secret-manifest");
        let key_file = tmp.path().join("key");
        fs::write(&key_file, "k3y\n").unwrap();
        let from = format!("key<{}", key_file.display());
        let m = written(
            &tmp,
            &["client-id=acme", &from, "kept?KEPT", "fresh?NONE", "cookie?NONE:32"],
            &[("KEPT", "s3cret".into())],
        );
        assert_eq!((m["kind"].as_str(), m["metadata"]["name"].as_str()), (Some("Secret"), Some("acme-keys")));
        let data = &m["stringData"];
        assert_eq!((data["client-id"].as_str(), data["key"].as_str()), (Some("acme"), Some("k3y")));
        assert_eq!(data["kept"], "s3cret", "a kept value stays as it was");
        assert_eq!(data["fresh"].as_str().unwrap().len(), 64);
        assert_eq!(data["cookie"].as_str().unwrap().len(), 32);

        let from = format!("made?NONE<{}", key_file.display());
        let kept = format!("given?KEPT<{}", key_file.display());
        let m = written(&tmp, &[&from, &kept], &[("KEPT", "s3cret".into())]);
        assert_eq!(
            (m["stringData"]["made"].as_str(), m["stringData"]["given"].as_str()),
            (Some("k3y"), Some("s3cret"))
        );
    }

    #[test]
    fn the_manifest_is_its_owners_alone() {
        let tmp = TempDir::new("secret-manifest-mode");
        written(&tmp, &["a=b"], &[]);
        let file = tmp.path().join("m").join("secret.json");
        assert_eq!(crate::secrets::private(&file), Ok(()));
    }

    #[test]
    fn a_random_value_differs_each_time() {
        let tmp = TempDir::new("secret-manifest");
        let one = written(&tmp, &["k?NONE"], &[]);
        let two = written(&tmp, &["k?NONE"], &[]);
        assert_ne!(one["stringData"]["k"], two["stringData"]["k"]);
    }

    #[test]
    fn a_bad_entry_or_no_entry_is_refused() {
        let run = |a: &[&str]| command(&args(a), env(&[])).unwrap();
        assert!(run(&["secret-manifest", "f", "n"]).is_err());
        assert!(run(&["secret-manifest", "f"]).is_err());
        assert!(run(&["secret-manifest", "f", "n", "nokey"]).is_err());
        assert!(run(&["secret-manifest", "f", "n", "=v"]).is_err());
        assert!(run(&["secret-manifest", "f", "n", "k?V:x"]).is_err());
        assert!(command(&args(&["plugin-token"]), env(&[])).is_none(), "another command's");
    }
}
