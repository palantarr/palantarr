//! The search plugin as its own service. Framed, its rows carry no other
//! plugins' actions.

use palantarr_plugin_search::Search;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(Search, runtime::Config::from_env()).await?;
    Ok(())
}
