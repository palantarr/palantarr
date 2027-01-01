//! The activity plugin as a standalone native HTTP service.

use palantarr_plugin_activity::Activity;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(Activity::default(), runtime::Config::from_env()).await?;
    Ok(())
}
