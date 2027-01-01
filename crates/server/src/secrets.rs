//! Plugins' secrets, sealed at rest: ChaCha20-Poly1305 under a key from the
//! environment (`PALANTARR_SECRET_KEY`) or a file kept apart from the data
//! (`PALANTARR_SECRET_KEY_FILE`). Never stored in the database or logged in
//! the clear. And the token plugins register with.

use std::{
    fs::{self, OpenOptions},
    io::{ErrorKind, Write},
    path::Path,
};

#[cfg(windows)]
mod windows;

/// Whether `sent` is `known`, taking as long whichever byte differs: a
/// token or key compared by `==` tells a guesser how much of it was right.
pub fn same_secret(sent: &str, known: &str) -> bool {
    let (a, b) = (sent.as_bytes(), known.as_bytes());
    let differ = a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y));
    std::hint::black_box(differ) == 0 && a.len() == b.len()
}

use chacha20poly1305::{
    ChaCha20Poly1305, Key, KeyInit, Nonce,
    aead::{Aead, Payload},
};

use crate::plugin_tokens::PluginTokens;

/// Seals and opens secrets with the deployment's key.
#[derive(Clone)]
pub struct Sealer {
    cipher: ChaCha20Poly1305,
}

/// What a 32-character key is hashed with: text isn't 32 random bytes.
const KEY_LABEL: &[u8] = b"palantarr secret key\0";

/// What's wrong with a key.
pub const KEY_FORMAT: &str = "PALANTARR_SECRET_KEY: 32 characters, 64 hex digits, or 32 bytes in base64";

impl Sealer {
    /// From the key's text: 32 characters (as the chart generates, hashed
    /// into the key), 64 hex digits, or base64 of 32 bytes.
    pub fn from_key(text: &str) -> Result<Self, &'static str> {
        let text = text.trim();
        let bytes: Vec<u8> = if text.len() == 64 && text.chars().all(|c| c.is_ascii_hexdigit()) {
            (0..32).map(|i| u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).expect("checked: 64 hex digits")).collect()
        } else if text.len() == 32 {
            use sha2::{Digest, Sha256};
            Sha256::new().chain_update(KEY_LABEL).chain_update(text).finalize().to_vec()
        } else {
            base64::Engine::decode(&base64::engine::general_purpose::STANDARD_NO_PAD, text.trim_end_matches('='))
                .ok()
                .filter(|b| b.len() == 32)
                .ok_or(KEY_FORMAT)?
        };
        Ok(Sealer { cipher: ChaCha20Poly1305::new(Key::from_slice(&bytes)) })
    }

    /// The key in `path` (`PALANTARR_SECRET_KEY_FILE`: a file kept apart from
    /// the data, as Compose's own volume), made with 32 random bytes (64 hex
    /// digits, its owner's alone) on first boot. Returns `(sealer, created)`.
    pub fn load_or_create_file(path: &Path) -> Result<(Self, bool), String> {
        let (key, created) = load_or_create_random(path)?;
        private(path)?;
        let sealer = Self::from_key(&key).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok((sealer, created))
    }

    /// `secret`, sealed for `context` (the plugin and setting it's for, so a
    /// sealed value can't be moved to another), as hex: nonce, then text.
    pub fn seal(&self, context: &str, secret: &str) -> String {
        let mut nonce = [0u8; 12];
        getrandom::fill(&mut nonce).expect("the OS has randomness");
        let sealed = self
            .cipher
            .encrypt(Nonce::from_slice(&nonce), Payload { msg: secret.as_bytes(), aad: context.as_bytes() })
            .expect("sealing doesn't fail");
        hex::encode(nonce) + &hex::encode(&sealed)
    }

    /// The secret in `sealed`, if it was sealed with this key for `context`.
    pub fn open(&self, context: &str, sealed: &str) -> Option<String> {
        let bytes = hex::decode(sealed).ok()?;
        if bytes.len() < 12 + 16 {
            return None;
        }
        let (nonce, text) = bytes.split_at(12);
        let plain =
            self.cipher.decrypt(Nonce::from_slice(nonce), Payload { msg: text, aad: context.as_bytes() }).ok()?;
        String::from_utf8(plain).ok()
    }
}

/// A key file only its owner can read (on Windows, the system and
/// administrators too): anyone else who can would open every sealed secret.
pub(crate) fn private(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?.permissions().mode();
        if mode & 0o077 != 0 {
            return Err(format!(
                "{} can be read or changed by others (mode {:o}): chmod 600 it",
                path.display(),
                mode & 0o777
            ));
        }
    }
    #[cfg(windows)]
    windows::check(path)?;
    #[cfg(not(any(unix, windows)))]
    let _ = path;
    Ok(())
}

/// What a deployment's server keeps secrets with and lets plugins register
/// by, from its environment.
pub struct Keys {
    /// None only when nothing is kept (no `PALANTARR_DATA_DIR`): then
    /// secrets can't be stored.
    pub sealer: Option<Sealer>,
    /// Where the key came from: `env`, `file` or `none`.
    pub sealer_source: &'static str,
    pub plugin_tokens: PluginTokens,
}

impl Keys {
    /// The sealing key: `PALANTARR_SECRET_KEY`, else the one in
    /// `PALANTARR_SECRET_KEY_FILE` (made on first boot); a server that keeps
    /// data (`PALANTARR_DATA_DIR`) with neither refuses to start, as never
    /// keeping its key beside its data. The plugin token key: as
    /// [`PluginTokens::given`], else one made for this run, so no plugin
    /// outside the server registers.
    pub fn from_env(var: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let var = |k: &str| var(k).filter(|v| !v.trim().is_empty());
        let (sealer, sealer_source) = match (var("PALANTARR_SECRET_KEY"), var("PALANTARR_SECRET_KEY_FILE")) {
            (Some(key), _) => (Some(Sealer::from_key(&key).map_err(str::to_owned)?), "env"),
            (None, Some(file)) => (Some(Sealer::load_or_create_file(Path::new(&file))?.0), "file"),
            (None, None) if var("PALANTARR_DATA_DIR").is_some() => {
                return Err("PALANTARR_DATA_DIR keeps plugins' secrets: set PALANTARR_SECRET_KEY, \
                     or PALANTARR_SECRET_KEY_FILE to a file kept apart from the data"
                    .into());
            }
            (None, None) => (None, "none"),
        };
        let plugin_tokens = PluginTokens::given(var)?.unwrap_or_else(PluginTokens::random);
        Ok(Keys { sealer, sealer_source, plugin_tokens })
    }
}

/// The sealing key a command run against the data is given, as
/// [`Keys::from_env`] reads it, but never made: `PALANTARR_SECRET_KEY`, else
/// the text in `PALANTARR_SECRET_KEY_FILE` if it's there, refused as the
/// server refuses it if others can read it.
pub fn given_key(var: impl Fn(&str) -> Option<String>) -> Result<Option<String>, String> {
    let var = |k: &str| var(k).filter(|v| !v.trim().is_empty());
    let given = match (var("PALANTARR_SECRET_KEY"), var("PALANTARR_SECRET_KEY_FILE")) {
        (Some(key), _) => Some(key),
        (None, Some(file)) if Path::new(&file).exists() => {
            private(Path::new(&file))?;
            Some(fs::read_to_string(&file).map_err(|e| format!("read {file}: {e}"))?)
        }
        (None, _) => None,
    };
    Ok(given.map(|k| k.trim().to_owned()).filter(|k| !k.is_empty()))
}

/// The text in `path`, or 32 random bytes in hex written there (its owner's
/// alone) if it doesn't exist. Returns `(text, created)`. An empty file is
/// an error, never a value.
pub(crate) fn load_or_create_random(path: &Path) -> Result<(String, bool), String> {
    let read = |path: &Path| -> Result<(String, bool), String> {
        let text = fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
        let text = text.trim();
        if text.is_empty() {
            return Err(format!("{} is empty", path.display()));
        }
        Ok((text.to_owned(), false))
    };
    if path.exists() {
        return read(path);
    }
    let encoded = random_hex();
    match write_new(path, &encoded) {
        Ok(()) => Ok((encoded, true)),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => read(path),
        Err(e) => Err(format!("create {}: {e}", path.display())),
    }
}

/// 32 random bytes, in hex.
pub(crate) fn random_hex() -> String {
    let mut raw = [0u8; 32];
    getrandom::fill(&mut raw).expect("the OS has randomness");
    hex::encode(raw)
}

/// `text` in a new file at `path` (its directory made), its owner's alone
/// before it's written (mode `0600` on Unix, an access list of the owner on
/// Windows); never over one that exists. No newline after it: a file taken
/// whole into a Secret, and from there into a header, must have none.
pub(crate) fn write_new(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(path)?;
    #[cfg(windows)]
    if let Err(e) = windows::restrict(path) {
        drop(file);
        palantarr_sdk::disk::discard(path);
        return Err(e);
    }
    write!(file, "{text}")
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::testing::env;

    use super::*;

    #[test]
    fn a_command_is_given_the_key_as_the_server_reads_it_and_never_makes_one() {
        let dir = palantarr_sdk::testing::TempDir::new("given-key");
        let file = dir.path().join("key");
        let path = file.to_string_lossy().into_owned();
        assert_eq!(given_key(env(&[("PALANTARR_SECRET_KEY_FILE", path.clone())])), Ok(None));
        assert!(!file.exists(), "no key made");
        write_new(&file, "from-file\n").unwrap();
        let given = |e| given_key(e).unwrap();
        assert_eq!(given(env(&[("PALANTARR_SECRET_KEY_FILE", path.clone())])).as_deref(), Some("from-file"));
        let both = env(&[("PALANTARR_SECRET_KEY", "given".into()), ("PALANTARR_SECRET_KEY_FILE", path.clone())]);
        assert_eq!(given(both).as_deref(), Some("given"));
        let blank = env(&[("PALANTARR_SECRET_KEY", " ".into()), ("PALANTARR_SECRET_KEY_FILE", path)]);
        assert_eq!(given(blank).as_deref(), Some("from-file"), "a blank key is none");
    }

    #[test]
    fn a_secret_is_the_same_only_byte_for_byte() {
        assert!(same_secret("k3y-abc", "k3y-abc"));
        assert!(!same_secret("k3y-abc", "k3y-abd"));
        assert!(!same_secret("k3y-abc", "k3y-ab"));
        assert!(!same_secret("", "x"));
    }

    #[test]
    fn a_key_file_is_made_once_and_kept() {
        let keys = palantarr_sdk::testing::TempDir::new("keyfile");
        let file = keys.path().join("secret-key");
        let (made, created) = Sealer::load_or_create_file(&file).unwrap();
        assert!(created);
        let sealed = made.seal("acme/apiKey", "hunter2");
        let (again, created) = Sealer::load_or_create_file(&file).unwrap();
        assert!(!created);
        assert_eq!(again.open("acme/apiKey", &sealed).as_deref(), Some("hunter2"));
    }

    #[test]
    fn a_secret_opens_only_with_its_key_and_context() {
        let s = Sealer::from_key("0123456789abcdefghijklmnopqrstuv").unwrap();
        let sealed = s.seal("acme/apiKey", "hunter2");
        assert!(!sealed.contains("hunter2"));
        assert_ne!(sealed, s.seal("acme/apiKey", "hunter2"), "a new nonce each time");
        assert_eq!(s.open("acme/apiKey", &sealed).as_deref(), Some("hunter2"));
        assert_eq!(s.open("other/apiKey", &sealed), None, "not for another plugin");
        let other = Sealer::from_key(&"ab".repeat(32)).unwrap();
        assert_eq!(other.open("acme/apiKey", &sealed), None, "not with another key");
        assert_eq!(s.open("acme/apiKey", "zz"), None);
    }

    #[test]
    fn keys_come_in_three_forms() {
        assert!(Sealer::from_key("0123456789abcdefghijklmnopqrstuv").is_ok());
        assert!(Sealer::from_key(&"0f".repeat(32)).is_ok());
        assert!(Sealer::from_key("AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=").is_ok());
        assert!(Sealer::from_key("short").is_err());
    }

    #[test]
    fn a_32_character_key_is_hashed_into_the_key() {
        // Text isn't 32 random bytes: it's hashed into them (SHA-256 of a
        // label and the text), the same as giving that hash in hex.
        use sha2::{Digest, Sha256};
        let text = "0123456789abcdefghijklmnopqrstuv";
        let hashed = hex::encode(Sha256::new().chain_update(KEY_LABEL).chain_update(text).finalize());
        let sealed = Sealer::from_key(&hashed).unwrap().seal("acme/apiKey", "hunter2");
        assert_eq!(Sealer::from_key(text).unwrap().open("acme/apiKey", &sealed).as_deref(), Some("hunter2"));
    }

    #[cfg(unix)]
    #[test]
    fn a_key_file_others_can_read_is_refused() {
        use std::os::unix::fs::PermissionsExt;
        let keys = palantarr_sdk::testing::TempDir::new("keymode");
        let file = keys.path().join("secret-key");
        Sealer::load_or_create_file(&file).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        let err = Sealer::load_or_create_file(&file).err().unwrap_or_default();
        assert!(err.contains("chmod 600"), "{err}");
        fs::set_permissions(&file, fs::Permissions::from_mode(0o400)).unwrap();
        assert!(Sealer::load_or_create_file(&file).is_ok());
    }

    #[cfg(windows)]
    #[test]
    fn a_key_file_others_can_read_is_refused_on_windows() {
        let grant = |path: &std::path::Path, to: &str| {
            let ok = std::process::Command::new("icacls").arg(path).args(["/grant", to]).output().unwrap();
            assert!(ok.status.success(), "{}", String::from_utf8_lossy(&ok.stdout));
        };
        let keys = palantarr_sdk::testing::TempDir::new("keyacl");
        // A folder everyone may read (a portable app's, beside its exe): the
        // key made there is its owner's alone all the same.
        grant(keys.path(), "*S-1-1-0:(OI)(CI)R");
        let file = keys.path().join("secret-key");
        Sealer::load_or_create_file(&file).unwrap();
        assert!(Sealer::load_or_create_file(&file).is_ok());
        grant(&file, "*S-1-1-0:R");
        let err = Sealer::load_or_create_file(&file).err().unwrap_or_default();
        assert!(err.contains("by others"), "{err}");
        // One others may write, or give themselves the right to read, is
        // theirs as much.
        for (n, right) in ["(W)", "(WDAC)", "(WO)", "(D)"].into_iter().enumerate() {
            let file = keys.path().join(format!("secret-key-{n}"));
            Sealer::load_or_create_file(&file).unwrap();
            grant(&file, &format!("*S-1-1-0:{right}"));
            let err = Sealer::load_or_create_file(&file).err().unwrap_or_default();
            assert!(err.contains("by others"), "{right}: {err}");
        }
    }

    #[test]
    fn a_command_is_given_no_key_others_can_read() {
        let keys = palantarr_sdk::testing::TempDir::new("given-key-private");
        let file = keys.path().join("secret-key");
        Sealer::load_or_create_file(&file).unwrap();
        let path = file.to_string_lossy().into_owned();
        assert!(given_key(env(&[("PALANTARR_SECRET_KEY_FILE", path.clone())])).unwrap().is_some());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        }
        #[cfg(windows)]
        {
            let ok = std::process::Command::new("icacls").arg(&file).args(["/grant", "*S-1-1-0:R"]).output().unwrap();
            assert!(ok.status.success());
        }
        let refused = given_key(env(&[("PALANTARR_SECRET_KEY_FILE", path)])).unwrap_err();
        assert!(refused.contains("by others"), "{refused}");
    }

    #[test]
    fn a_random_file_is_made_once_then_reused() {
        let tmp = palantarr_sdk::testing::TempDir::new("random-file");
        let dir = tmp.path().join("new");
        let path = dir.join("plugin-token-key");
        let (key, created) = load_or_create_random(&path).unwrap();
        assert!(created);
        assert_eq!(key.len(), 64);
        assert!(key.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(load_or_create_random(&path).unwrap(), (key, false));

        fs::write(&path, "  \n").unwrap();
        assert!(load_or_create_random(&path).is_err(), "an empty key file is refused, not trusted");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn kept_data_needs_a_key_kept_apart() {
        let tmp = palantarr_sdk::testing::TempDir::new("keys-data");
        let data = tmp.path().join("data").display().to_string();
        let err = Keys::from_env(env(&[("PALANTARR_DATA_DIR", data.clone())])).err().unwrap_or_default();
        assert!(err.contains("PALANTARR_SECRET_KEY"), "{err}");
        assert!(!tmp.path().join("data").exists(), "nothing made beside the data");

        let file = tmp.path().join("key").join("secret-key");
        let keys = Keys::from_env(env(&[
            ("PALANTARR_DATA_DIR", data),
            ("PALANTARR_SECRET_KEY_FILE", file.display().to_string()),
        ]))
        .unwrap();
        assert!(keys.sealer.is_some() && file.is_file());
        assert_eq!(keys.sealer_source, "file");
    }

    #[test]
    fn in_memory_a_key_is_optional() {
        let keys = Keys::from_env(env(&[])).unwrap();
        assert!(keys.sealer.is_none());
        let given = Keys::from_env(env(&[("PALANTARR_SECRET_KEY", "0f".repeat(32))])).unwrap();
        assert_eq!((given.sealer.is_some(), given.sealer_source), (true, "env"));
    }

    #[test]
    fn there_is_always_a_plugin_token_key() {
        let given = Keys::from_env(env(&[("PALANTARR_PLUGIN_TOKEN_KEY", "k3y".into())])).unwrap();
        assert_eq!(given.plugin_tokens.token("acme"), PluginTokens::new("k3y").token("acme"));
        // Neither: one for this run, which no plugin outside the server knows.
        let (a, b) = (Keys::from_env(env(&[])).unwrap(), Keys::from_env(env(&[])).unwrap());
        assert_ne!(a.plugin_tokens.token("acme"), b.plugin_tokens.token("acme"));
    }
}
