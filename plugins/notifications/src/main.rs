//! The notifications plugin as a standalone native HTTP service.

use palantarr_plugin_notifications::Notifications;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(Notifications::default(), runtime::Config::from_env()).await?;
    Ok(())
}
