//! A remote as rclone's own configuration has it, pasted by its user: only
//! of a service ([`SPOKEN`]) and only the options that say which account
//! ([`OPTIONS`]). rclone has others that read this machine's files, run a
//! program or go round the proxy.

use std::collections::BTreeMap;

use palantarr_sdk::runtime::PluginError;

/// The services, by rclone's names for them.
pub const SPOKEN: &[&str] = &[
    "b2",
    "box",
    "drive",
    "dropbox",
    "hidrive",
    "jottacloud",
    "koofr",
    "onedrive",
    "pcloud",
    "premiumizeme",
    "putio",
    "yandex",
    "zoho",
];

/// What of a remote's options is taken.
const OPTIONS: &[&str] = &[
    "access_scopes",
    "account",
    "api_key",
    "app_folder",
    "auth_url",
    "box_sub_type",
    "client_id",
    "client_secret",
    "configVersion",
    "device",
    "drive_id",
    "drive_type",
    "endpoint",
    "hostname",
    "key",
    "mountid",
    "mountpoint",
    "password",
    "provider",
    "region",
    "root_folder_id",
    "scope",
    "scope_access",
    "team_drive",
    "tenant",
    "token",
    "tokenURL",
    "token_url",
    "user",
    "username",
];
/// Said by rclone, and nothing to it.
const IGNORED: &[&str] = &["description"];

/// A remote, as pasted.
#[derive(Debug, Default, PartialEq)]
pub struct Section {
    pub speaks: String,
    pub options: BTreeMap<String, String>,
}

/// A line's option and value: none for a heading, a comment or a blank.
fn option(line: &str) -> Option<(&str, &str)> {
    let line = line.trim();
    if line.starts_with(['[', '#', ';']) {
        return None;
    }
    line.split_once('=').map(|(k, v)| (k.trim(), v.trim()))
}

/// The remote `pasted` is.
pub fn read(pasted: &str) -> Result<Section, PluginError> {
    let no = |why: String| Err(PluginError::BadRequest(why));
    if pasted.lines().filter(|l| l.trim().starts_with('[')).count() > 1 {
        return no("that's more than one remote: paste one".into());
    }
    let mut said = Section::default();
    for (name, value) in pasted.lines().filter_map(option) {
        if name == "type" {
            value.clone_into(&mut said.speaks);
        } else if OPTIONS.contains(&name) {
            said.options.insert(name.to_owned(), value.to_owned());
        } else if !IGNORED.contains(&name) {
            return no(format!("the option {name:?} isn't taken here: remove its line"));
        }
    }
    if said.speaks.is_empty() {
        return no("that isn't a remote of rclone's: it has a line “type = …”".into());
    }
    if !SPOKEN.contains(&said.speaks.as_str()) {
        return no(format!("rclone's {:?} isn't one of those taken here: {}", said.speaks, SPOKEN.join(", ")));
    }
    Ok(said)
}

/// `pasted` with its option `name` as `value`.
pub fn with(pasted: &str, name: &str, value: &str) -> String {
    let line = |l: &str| if option(l).is_some_and(|(n, _)| n == name) { format!("{name} = {value}") } else { l.into() };
    pasted.lines().map(line).collect::<Vec<String>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_service_is_read_with_what_says_whose_it_is() {
        let said = read(
            "[mine]\r\ntype = onedrive\r\n# mine\r\ndescription = mine\r\ntoken = {\"a\":\"b=c\"}\r\ndrive_id = d\r\n",
        );
        let said = said.unwrap();
        assert_eq!((said.speaks.as_str(), said.options.len()), ("onedrive", 2));
        assert_eq!(said.options["token"], "{\"a\":\"b=c\"}");
    }

    #[test]
    fn nothing_that_reaches_this_machine_is_taken() {
        for (pasted, why) in [
            ("[a]\ntype = local", "isn't one of those"),
            ("[a]\ntype = alias\nremote = /etc", "isn't taken here"),
            ("[a]\ntype = sftp\nssh = sh -c id", "isn't taken here"),
            ("[a]\ntype = drive\nservice_account_file = /etc/passwd", "isn't taken here"),
            ("[a]\ntype = box\nbox_config_file = /etc/passwd", "isn't taken here"),
            ("[a]\ntype = box\n[b]\ntype = local", "more than one"),
            ("hello", "isn't a remote"),
        ] {
            let said = read(pasted).unwrap_err().to_string();
            assert!(said.contains(why), "{pasted:?}: {said}");
        }
    }
}
