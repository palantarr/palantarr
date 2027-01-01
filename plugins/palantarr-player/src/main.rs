use palantarr_plugin_palantarr_player::PalantarrPlayer;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(PalantarrPlayer, runtime::Config::from_env()).await?;
    Ok(())
}
