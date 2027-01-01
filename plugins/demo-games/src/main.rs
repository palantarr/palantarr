use palantarr_plugin_demo_games::DemoGames;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(DemoGames::default(), runtime::Config::from_env()).await?;
    Ok(())
}
