use palantarr_plugin_dashboard::Dashboard;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(Dashboard::default(), runtime::Config::from_env()).await?;
    Ok(())
}
