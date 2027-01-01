//! palantarr-plugin-rclone-integration: storage of users' own, reached with
//! rclone, for the server to keep copies of what's theirs in. rclone runs
//! here ([`daemon`]), fetched once an admin approves it ([`program`]).

mod daemon;
mod kinds;
mod program;
mod section;
mod storage;
mod told;

use std::path::PathBuf;

use async_trait::async_trait;
use palantarr_sdk::{
    CheckOutcome, Doc, Manifest, OfferedCapability, OwnStorage, PluginCheck, Setting, SettingKind,
    runtime::{Plugin, PluginError},
    service, uses,
};

pub const ID: &str = "rclone-integration";

/// The plugin: the storage open now.
pub struct Rclone {
    storages: storage::Storages,
}

impl Default for Rclone {
    fn default() -> Self {
        Rclone::unpacking_in(std::env::temp_dir().join("rclone"))
    }
}

impl Rclone {
    /// The plugin, rclone unpacked into `folder` and run from it.
    pub fn unpacking_in(folder: PathBuf) -> Self {
        Rclone { storages: storage::Storages::unpacking_in(folder) }
    }
}

#[async_trait]
impl Plugin for Rclone {
    fn manifest(&self) -> Manifest {
        Manifest {
            uses: vec![uses::Use::Tools],
            offers: vec![OfferedCapability::new(service::OWN_STORAGE)],
            file_sets: vec![program::files()],
            settings: vec![
                Setting::new("localHosts", "Hosts on your own network", SettingKind::Text)
                    .example("nas.example, 192.168.1.5")
                    .describe(
                        "Which hosts of your own network users may link, by the name or address they type, \
                     separated by commas. Any other storage is reached on the public internet only.",
                    ),
            ],
            checks: vec![PluginCheck { id: "rclone".into(), label: "rclone approved and fetched".into() }],
            docs: vec![
                Doc::operating("Storage of your own", "Copies of your saves and the rest, somewhere that's yours"),
                Doc::administering("rclone", "Lets each user keep copies of their own data in storage of theirs."),
            ],
            ..Manifest::new(ID, "rclone", env!("CARGO_PKG_VERSION"))
        }
    }

    palantarr_sdk::guides!();

    async fn check(&self, id: &str) -> Result<CheckOutcome, PluginError> {
        match id {
            "rclone" => Ok(match program::not_ready().await? {
                None => CheckOutcome::ok(format!("rclone {}", program::VERSION)),
                Some(why) => CheckOutcome::failed(why),
            }),
            _ => Err(PluginError::Unsupported),
        }
    }

    fn own_storage(&self) -> Option<&dyn OwnStorage> {
        Some(&self.storages)
    }
}
