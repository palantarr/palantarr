//! The calendar plugin as its own service.

use palantarr_plugin_calendar::Calendar;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(Calendar, runtime::Config::from_env()).await?;
    Ok(())
}
