//! The requests plugin as its own service.

use palantarr_plugin_palantarr_requests::Requests;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(Requests, runtime::Config::from_env()).await?;
    Ok(())
}
