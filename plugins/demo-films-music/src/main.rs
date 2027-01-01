//! Native HTTP server entrypoint for `palantarr-plugin-demo-films-music`.

use palantarr_plugin_demo_films_music::DemoFilmsMusic;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(DemoFilmsMusic::default(), runtime::Config::from_env()).await?;
    Ok(())
}
