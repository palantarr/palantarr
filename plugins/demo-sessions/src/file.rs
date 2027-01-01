//! The page's text as a file: the item's own, which a session reads back
//! through the server as it would another plugin's, and at an address on
//! this machine, as a program it ran would.

use palantarr_sdk::{
    AssetRole, MediaAsset,
    runtime::{AssetBytes, AssetStream, FileAddress, PluginError, host},
};

use crate::Session;

const ID: &str = "small-text.txt";
const TEXT: &str = include_str!("../data/small-text.txt");
const TYPE: &str = "text/plain; charset=utf-8";

/// The file, as the item lists it.
pub fn asset() -> MediaAsset {
    let size_bytes = Some(TEXT.len() as u64);
    MediaAsset { size_bytes, ..MediaAsset::new(ID, AssetRole::Primary, ID, TYPE) }
}

pub fn stream(asset_id: &str) -> Result<AssetStream, PluginError> {
    if asset_id != ID {
        return Err(PluginError::BadRequest(format!("no file {asset_id}")));
    }
    Ok(AssetStream::whole(AssetBytes::new(TYPE, TEXT.into())))
}

/// The page's lines, and how they were had.
#[derive(Debug, PartialEq)]
pub struct Read {
    pub lines: Vec<String>,
    pub how: String,
}

/// Reads the page's file for `session`'s user; its own copy when it can't,
/// saying why.
pub async fn read(session: &Session) -> Read {
    let (text, how) = match through_the_server(session).await {
        Ok(read) => read,
        Err(e) => {
            tracing::warn!(error = %e, "the page's file wasn't read through the server");
            (TEXT.to_owned(), format!("this plugin's own copy: {e}"))
        }
    };
    Read { lines: text.lines().map(str::to_owned).collect(), how }
}

async fn through_the_server(session: &Session) -> Result<(String, String), PluginError> {
    let host = host().ok_or_else(|| PluginError::Upstream("no server to read it from".into()))?;
    let (acting, item) = (&session.acting, &session.item);
    let files = acting.run(host.item_files(None, item)).await?;
    let file = files.into_iter().next().ok_or_else(|| PluginError::Upstream("the item has no file".into()))?;
    let part = acting.run(host.item_file(None, item, &file.id, 0, 64 << 10)).await?;
    let address = FileAddress::serve(host, acting.clone(), item.clone(), file).await?;
    let failed = |e: palantarr_sdk::http::HttpError| PluginError::Upstream(format!("its address: {e}"));
    let there = palantarr_sdk::http::Client::new().get(address.url()).send().await.map_err(failed)?;
    if there.bytes() != part.bytes {
        return Err(PluginError::Upstream("its address gave another file".into()));
    }
    let how = format!("{} bytes through the server, the same at an address here", part.bytes.len());
    Ok((String::from_utf8_lossy(&part.bytes).into_owned(), how))
}
