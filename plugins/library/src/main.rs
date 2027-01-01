//! The library plugin as its own service.

use palantarr_plugin_library::Library;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(Library, runtime::Config::from_env()).await?;
    Ok(())
}
