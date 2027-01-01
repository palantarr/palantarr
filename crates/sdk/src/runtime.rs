//! Serves a [`Plugin`] over the contract and keeps it registered; and, for
//! plugins that build on others, a [`Host`] to ask the server for the merged
//! calendar, library and search, acting for the user the plugin was called
//! for.

pub use crate::host::{Expect, FilePart, HostError, Kept, PluginImage, PluginStore};
pub use crate::plugin::{
    AssetBytes, AssetSource, AssetStream, ImageResponse, Plugin, PluginError, UiFile, Upstream, asset_parts, blocking,
    instance_id,
};
pub use crate::plugin::{Caller, require, visible};

mod caller;
mod config;
mod file_address;
mod own_storage;
mod routes;
mod serve;
mod server;
mod sessions;

pub use caller::*;
pub use config::*;
pub use file_address::{FileAddress, FileReader};
pub use routes::*;
pub use serve::*;
pub use server::*;
pub use sessions::{KeptSessions, SessionOut, SessionPlayer, SessionStream};
