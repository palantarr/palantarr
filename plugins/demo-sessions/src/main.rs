use palantarr_plugin_demo_sessions::DemoSessions;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(DemoSessions::default(), runtime::Config::from_env()).await?;
    Ok(())
}
