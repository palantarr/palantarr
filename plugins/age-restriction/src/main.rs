//! The age-restriction plugin as its own service.

use palantarr_plugin_age_restriction::AgeRestriction;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(AgeRestriction, runtime::Config::from_env()).await?;
    Ok(())
}
