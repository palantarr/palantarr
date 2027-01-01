//! The kinds of storage a user links, what each asks for, and the remote of
//! rclone's it is ([`remote`]).

use std::collections::BTreeMap;

use palantarr_sdk::{
    Setting, SettingKind, StorageKind, StorageLink, outbound::http_scheme, runtime::PluginError, stored_path_ok,
};
use serde_json::Value;
use url::Url;

use crate::section::{self, Section};

/// The fields every kind has.
const FOLDER: &str = "folder";
const ENCRYPT: &str = "encryptWith";
/// The fields a storage may change while it's open.
const HOST_KEY: &str = "hostKey";
const TOKEN: &str = "token";
const CONFIG: &str = "config";

/// A remote of rclone's, as a link says it.
#[derive(Debug, Default, PartialEq)]
pub struct Remote {
    /// rclone's own name for what it speaks (`sftp`).
    pub speaks: String,
    /// Its options, by rclone's names.
    pub options: BTreeMap<String, String>,
    /// Whether the passwords among them are as rclone keeps them already.
    pub obscured: bool,
    /// Where rclone opens it: a share, a bucket, a folder.
    pub top: String,
    /// The folder in that which the copies go in, if it isn't that one.
    pub within: String,
    /// The password its files are encrypted with, if they are.
    pub encrypt: Option<String>,
    /// The host the user named, and its port: none for a service's own.
    pub host: Option<(String, u16)>,
}

fn secret(id: &str, label: &str) -> Setting {
    Setting::new(id, label, SettingKind::Secret)
}

fn text(id: &str, label: &str) -> Setting {
    Setting::new(id, label, SettingKind::Text)
}

fn kind(id: &str, label: &str, description: &str, fields: impl IntoIterator<Item = Setting>) -> StorageKind {
    let every = [
        text(FOLDER, "Folder").default_value("palantarr").describe("Where the copies go. It's made if it isn't there."),
        secret(ENCRYPT, "Encrypt with a password").describe(
            "Left empty, the copies are ordinary files anyone who can open this storage can read. With one, nobody \
             reads them without it, you included: rclone opens them (a “crypt” remote with this password), palantarr \
             isn't needed. If it's lost, so are the copies.",
        ),
    ];
    StorageKind {
        id: id.into(),
        label: label.into(),
        description: Some(description.into()),
        fields: fields.into_iter().chain(every).collect(),
    }
}

fn token(command: &str) -> Setting {
    secret(TOKEN, "Token").required().multiline().describe(format!(
        "On a computer with a browser and rclone (rclone.org), run {command}, sign in, and paste what it prints here."
    ))
}

/// Every kind there is.
pub fn kinds() -> Vec<StorageKind> {
    vec![
        kind("webdav", "WebDAV", "A folder on a server that speaks WebDAV: Nextcloud, ownCloud, many NASes.", [
            Setting::new("url", "Address", SettingKind::Url).required().example("https://cloud.example/dav/files/ada"),
            text("user", "User"),
            secret("password", "Password").describe("An app password, where the server makes those."),
        ]),
        kind("sftp", "SFTP", "A folder on a machine you can sign in to over SSH.", [
            text("host", "Host").required().example("files.example"),
            Setting::new("port", "Port", SettingKind::Number).default_value(22),
            text("user", "User").required(),
            secret("password", "Password").describe("Or a private key, below."),
            secret("key", "Private key").multiline().describe("The key's file, whole. Make one for this alone."),
            secret("keyPassword", "Private key's password"),
            text(HOST_KEY, "The host's key").describe(
                "Left empty, the one it shows when you link it is kept here, and any other is refused from then on.",
            ),
        ]),
        kind("s3", "S3", "A bucket on Amazon S3, or on anything that speaks as it does.", [
            Setting::new("endpoint", "Address", SettingKind::Url)
                .example("https://s3.example")
                .describe("Left empty: Amazon's own."),
            text("region", "Region").example("eu-west-1"),
            text("bucket", "Bucket").required().describe("One that's there already."),
            text("accessKey", "Access key").required(),
            secret("secretKey", "Secret key").required(),
        ]),
        kind("smb", "SMB", "A folder shared by Windows, Samba or a NAS.", [
            text("host", "Host").required().example("nas.example"),
            Setting::new("port", "Port", SettingKind::Number).default_value(445),
            text("share", "Share").required(),
            text("user", "User").required(),
            secret("password", "Password").required(),
            text("domain", "Domain").example("WORKGROUP"),
        ]),
        kind("dropbox", "Dropbox", "Your Dropbox, signed in to with rclone's own app.", [token(
            "rclone authorize dropbox",
        )]),
        kind(
            "drive",
            "Google Drive",
            "Your Google Drive, by a client ID of your own: Google is ending the one rclone shares \
             (rclone.org/drive/#making-your-own-client-id says how to make one). It sees only the files it put there.",
            [
                text("clientId", "Client ID").required(),
                secret("clientSecret", "Client secret").required(),
                token(
                    "rclone authorize drive <client ID> <client secret> --drive-scope drive.file (with your own two)",
                ),
            ],
        ),
        kind(
            "other",
            "OneDrive, pCloud, Box and others",
            "Set it up with rclone on a computer of yours (rclone config), then paste what it kept for it.",
            [secret(CONFIG, "Its part of rclone.conf").required().multiline().describe(format!(
                "What rclone config show <its name> prints: a line in brackets and those under it. One of: {}.",
                section::SPOKEN.join(", ")
            ))],
        ),
    ]
}

fn wrong(why: impl Into<String>) -> PluginError {
    PluginError::BadRequest(why.into())
}

/// The text in field `id`, which a kind can't do without.
fn need<'a>(link: &'a StorageLink, id: &str, label: &str) -> Result<&'a str, PluginError> {
    link.text(id).ok_or_else(|| wrong(format!("{label} is needed")))
}

/// A host as it's typed: a name or an address, nothing of a URL's.
fn host(link: &StorageLink, port: u16) -> Result<(String, u16), PluginError> {
    let host = need(link, "host", "Host")?.trim_start_matches('[').trim_end_matches(']');
    if host.contains(|c: char| c.is_whitespace() || c.is_control() || matches!(c, '/' | '@' | '\\' | '?' | '#')) {
        return Err(wrong(format!("{host:?} isn't a host: a name or an address alone, such as files.example")));
    }
    let port = match link.values.get("port").and_then(Value::as_f64) {
        None => port,
        Some(p) if p.fract() == 0.0 && (1.0..=65535.0).contains(&p) => p as u16,
        Some(p) => return Err(wrong(format!("{p} isn't a port"))),
    };
    Ok((host.to_owned(), port))
}

/// The host and port `url` leads to.
fn led_to(url: &str) -> Result<(String, u16), PluginError> {
    let no = || wrong(format!("{url:?} isn't an address: such as https://files.example"));
    http_scheme(url).ok_or_else(no)?;
    let url = Url::parse(url).map_err(|_| no())?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err(wrong("the address has a user or password in it: give them in their own fields"));
    }
    Ok((url.host_str().ok_or_else(no)?.to_owned(), url.port_or_known_default().ok_or_else(no)?))
}

/// The folder of a link's: from the top where the storage has one.
fn folder(link: &StorageLink) -> Result<String, PluginError> {
    let typed = link.text(FOLDER).unwrap_or_default().trim_end_matches('/');
    let path = typed.trim_start_matches('/');
    if !path.is_empty() && !stored_path_ok(path) {
        return Err(wrong(format!("{typed:?} isn't a folder's path")));
    }
    Ok(if link.kind == "sftp" { typed } else { path }.to_owned())
}

/// The token `rclone authorize` printed, with what it says around it.
fn token_in(typed: &str) -> Result<String, PluginError> {
    let json = typed.find('{').zip(typed.rfind('}')).filter(|(a, b)| a < b).map(|(a, b)| &typed[a..=b]);
    let token = json.and_then(|t| serde_json::from_str::<Value>(t).ok()).filter(|t| t["access_token"].is_string());
    token.map(|t| t.to_string()).ok_or_else(|| {
        wrong("that isn't a token: paste what rclone authorize printed, from { to }, on a computer with a browser")
    })
}

/// The options of `all` that are said, by rclone's names.
fn options<const N: usize>(all: [(&str, Option<&str>); N]) -> BTreeMap<String, String> {
    all.into_iter().filter_map(|(k, v)| Some((k.to_owned(), v?.to_owned()))).collect()
}

/// `name`, if it's one folder's and no path: `what` says of what.
fn one_name<'a>(name: &'a str, what: &str) -> Result<&'a str, PluginError> {
    if name.contains('/') || !stored_path_ok(name) {
        return Err(wrong(format!("{name:?} isn't {what} name: a folder in it goes under Folder")));
    }
    Ok(name)
}

fn webdav(link: &StorageLink, folder: String) -> Result<Remote, PluginError> {
    let url = need(link, "url", "Address")?;
    let options = options([
        ("url", Some(url)),
        ("vendor", Some("other")),
        ("user", link.text("user")),
        ("pass", link.text("password")),
    ]);
    Ok(Remote { options, top: folder, host: Some(led_to(url)?), ..Remote::default() })
}

fn sftp(link: &StorageLink, folder: String) -> Result<Remote, PluginError> {
    let (host, port) = host(link, 22)?;
    if link.text("password").or(link.text("key")).is_none() {
        return Err(wrong("a password or a private key is needed"));
    }
    // A key goes on one line, as rclone reads it.
    let key = link.text("key").map(|k| k.replace("\r\n", "\n").replace('\n', "\\n"));
    let pin = if link.text(HOST_KEY).is_some() { "false" } else { "true" };
    let options = options([
        ("host", Some(&host)),
        ("port", Some(&port.to_string())),
        ("user", link.text("user")),
        ("pass", link.text("password")),
        ("key_pem", key.as_deref()),
        ("key_file_pass", link.text("keyPassword")),
        ("host_keys", link.text(HOST_KEY)),
        ("pin_host_key", Some(pin)),
        // No command is run there, for sums or anything else.
        ("shell_type", Some("none")),
        ("disable_hashcheck", Some("true")),
    ]);
    Ok(Remote { options, top: folder, host: Some((host, port)), ..Remote::default() })
}

fn s3(link: &StorageLink, folder: String) -> Result<Remote, PluginError> {
    let endpoint = link.text("endpoint");
    let options = options([
        ("provider", Some(if endpoint.is_some() { "Other" } else { "AWS" })),
        ("endpoint", endpoint),
        ("region", link.text("region")),
        ("access_key_id", Some(need(link, "accessKey", "Access key")?)),
        ("secret_access_key", Some(need(link, "secretKey", "Secret key")?)),
        ("no_check_bucket", Some("true")),
        ("env_auth", Some("false")),
    ]);
    let top = one_name(need(link, "bucket", "Bucket")?, "a bucket's")?.to_owned();
    Ok(Remote { options, top, within: folder, host: endpoint.map(led_to).transpose()?, ..Remote::default() })
}

fn smb(link: &StorageLink, folder: String) -> Result<Remote, PluginError> {
    let (host, port) = host(link, 445)?;
    let top = one_name(need(link, "share", "Share")?.trim_matches(['/', '\\']), "a share's")?.to_owned();
    let options = options([
        ("host", Some(&host)),
        ("port", Some(&port.to_string())),
        ("user", link.text("user")),
        ("pass", link.text("password")),
        ("domain", link.text("domain")),
    ]);
    Ok(Remote { options, top, within: folder, host: Some((host, port)), ..Remote::default() })
}

/// Dropbox, and Google Drive by a client of the user's own.
fn signed_in(link: &StorageLink, folder: String) -> Result<Remote, PluginError> {
    let token = token_in(need(link, TOKEN, "Token")?)?;
    let mut options = options([("token", Some(&token))]);
    if link.kind == "drive" {
        options.extend(self::options([
            ("client_id", Some(need(link, "clientId", "Client ID")?)),
            ("client_secret", Some(need(link, "clientSecret", "Client secret")?)),
            ("scope", Some("drive.file")),
        ]));
    }
    Ok(Remote { options, top: folder, ..Remote::default() })
}

/// One set up with rclone elsewhere, its passwords as rclone keeps them.
fn pasted(link: &StorageLink, folder: String) -> Result<Remote, PluginError> {
    let Section { speaks, options } = section::read(need(link, CONFIG, "Its part of rclone.conf")?)?;
    Ok(Remote { speaks, options, obscured: true, top: folder, ..Remote::default() })
}

/// The remote `link` is, or why it can't be one: nothing is reached by it.
pub fn remote(link: &StorageLink) -> Result<Remote, PluginError> {
    let kinds = kinds();
    for field in kinds.iter().filter(|k| k.id == link.kind).flat_map(|k| &k.fields).filter(|f| f.required) {
        need(link, &field.id, &field.label)?;
    }
    let folder = folder(link)?;
    let made = match link.kind.as_str() {
        "webdav" => webdav(link, folder),
        "sftp" => sftp(link, folder),
        "s3" => s3(link, folder),
        "smb" => smb(link, folder),
        "dropbox" | "drive" => signed_in(link, folder),
        "other" => pasted(link, folder),
        other => Err(wrong(format!("there's no storage of the kind {other:?}"))),
    }?;
    let speaks = if made.speaks.is_empty() { link.kind.clone() } else { made.speaks };
    Ok(Remote { speaks, encrypt: link.text(ENCRYPT).map(str::to_owned), ..made })
}

/// The fields of `link` that `now`, the options its remote has since, says
/// are others: a renewed token, the key a host showed.
pub fn changed(link: &StorageLink, now: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let was = remote(link).map(|r| r.options).unwrap_or_default();
    let other = |option: &str| now.get(option).filter(|v| !v.is_empty() && was.get(option) != Some(v));
    let found = match link.kind.as_str() {
        "sftp" => other("host_keys").map(|keys| (HOST_KEY, keys.clone())),
        "dropbox" | "drive" => other("token").map(|token| (TOKEN, token.clone())),
        "other" => other("token").and_then(|token| Some((CONFIG, section::with(link.text(CONFIG)?, "token", token)))),
        _ => None,
    };
    found.map(|(id, value)| (id.to_owned(), value)).into_iter().collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const TOKEN_SAID: &str =
        r#"{"access_token":"at","token_type":"Bearer","refresh_token":"rt","expiry":"2026-12-29T10:00:00Z"}"#;

    fn link(kind: &str, values: &[(&str, Value)]) -> StorageLink {
        StorageLink { kind: kind.into(), values: values.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect() }
    }

    fn why(kind: &str, values: &[(&str, Value)]) -> String {
        remote(&link(kind, values)).unwrap_err().to_string()
    }

    #[test]
    fn what_a_kind_asks_for_is_what_its_remote_is_made_of() {
        for kind in kinds() {
            let filled = |f: &Setting| match (kind.id.as_str(), f.id.as_str()) {
                (_, "url" | "endpoint") => json!("https://files.example"),
                (_, "port") => json!(2022),
                (_, "token") => json!(TOKEN_SAID),
                (_, "config") => json!(format!("[mine]\ntype = box\ntoken = {TOKEN_SAID}")),
                _ => json!("x"),
            };
            let all: Vec<_> = kind.fields.iter().map(|f| (f.id.as_str(), filled(f))).collect();
            let made = remote(&link(&kind.id, &all)).unwrap();
            assert!(!made.speaks.is_empty() && made.encrypt.is_some(), "{}", kind.id);
            // Without what isn't required, which SFTP's password or key is.
            let least =
                kind.fields.iter().filter(|f| f.required || f.id == "password").map(|f| (f.id.as_str(), filled(f)));
            let made = remote(&link(&kind.id, &least.collect::<Vec<_>>())).unwrap();
            assert_eq!(made.encrypt, None, "{}: not unless it's asked for", kind.id);
            for f in kind.fields.iter().filter(|f| f.required) {
                let rest: Vec<_> = all.iter().filter(|(id, _)| *id != f.id).cloned().collect();
                assert!(why(&kind.id, &rest).contains("is needed"), "{} without {}", kind.id, f.id);
            }
        }
    }

    #[test]
    fn where_the_copies_go_is_a_folder_of_the_storage() {
        let sftp = [("host", json!("files.example")), ("user", json!("ada")), ("password", json!("p"))];
        let at = |folder: &str| {
            let mut all = sftp.to_vec();
            all.push(("folder", json!(folder)));
            remote(&link("sftp", &all))
        };
        assert_eq!(at("/srv/copies/").unwrap().top, "/srv/copies", "a machine's own folder");
        assert_eq!((at("a/b").unwrap().top, at("").unwrap().top), ("a/b".into(), String::new()));
        assert!(at("../up").is_err());
        let s3 =
            [("bucket", json!("b")), ("accessKey", json!("k")), ("secretKey", json!("s")), ("folder", json!("/a"))];
        let made = remote(&link("s3", &s3)).unwrap();
        assert_eq!((made.top.as_str(), made.within.as_str(), made.host), ("b", "a", None));
        assert_eq!(made.options["provider"], "AWS");
    }

    #[test]
    fn what_cant_be_a_host_or_an_address_is_refused() {
        for host in ["https://files.example", "a b", "ada@files.example"] {
            let said = why("sftp", &[("host", json!(host)), ("user", json!("a")), ("password", json!("p"))]);
            assert!(said.contains("isn't a host"), "{said}");
        }
        assert!(why("webdav", &[("url", json!("ftp://files.example"))]).contains("isn't an address"));
        assert!(why("webdav", &[("url", json!("https://a:b@files.example"))]).contains("their own fields"));
        let port = [("host", json!("h")), ("port", json!(0)), ("user", json!("a")), ("password", json!("p"))];
        assert!(why("sftp", &port).contains("isn't a port"));
        assert!(why("sftp", &[("host", json!("h")), ("user", json!("a"))]).contains("password or a private key"));
        assert!(why("tape", &[]).contains("no storage of the kind"));
    }

    #[test]
    fn a_token_is_taken_out_of_what_rclone_says_around_it() {
        let said = format!("Paste the following into your remote machine --->\r\n{TOKEN_SAID}\r\n<---End paste\r\n");
        let made = remote(&link("dropbox", &[("token", json!(said))])).unwrap();
        let token: Value = serde_json::from_str(&made.options["token"]).unwrap();
        assert_eq!(token["refresh_token"], "rt");
        assert!(why("dropbox", &[("token", json!("hunter2"))]).contains("isn't a token"));
    }

    #[test]
    fn a_renewed_sign_in_and_a_hosts_key_are_kept_for_the_next_time() {
        let now = |k: &str, v: &str| BTreeMap::from([(k.to_owned(), v.to_owned())]);
        let sftp = link("sftp", &[("host", json!("h")), ("user", json!("a")), ("password", json!("p"))]);
        assert_eq!(remote(&sftp).unwrap().options["pin_host_key"], "true");
        let shown = changed(&sftp, &now("host_keys", "ssh-ed25519 AAAA"));
        assert_eq!(shown, now("hostKey", "ssh-ed25519 AAAA"));
        let mut held = sftp;
        held.values.insert("hostKey".into(), json!("ssh-ed25519 AAAA"));
        assert_eq!(remote(&held).unwrap().options["pin_host_key"], "false", "no other is taken");
        assert!(changed(&held, &now("host_keys", "ssh-ed25519 AAAA")).is_empty());

        let config = format!("[mine]\ntype = box\ntoken = {TOKEN_SAID}\n");
        let other = link("other", &[("config", json!(config))]);
        let same = remote(&other).unwrap().options;
        assert!(changed(&other, &same).is_empty());
        let newer = changed(&other, &now("token", r#"{"access_token":"b"}"#));
        assert_eq!(newer["config"], "[mine]\ntype = box\ntoken = {\"access_token\":\"b\"}");
    }
}
