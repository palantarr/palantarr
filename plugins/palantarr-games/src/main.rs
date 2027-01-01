use palantarr_plugin_palantarr_games::Games;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(Games::default(), runtime::Config::from_env()).await?;
    Ok(())
}
