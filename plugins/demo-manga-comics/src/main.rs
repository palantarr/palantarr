//! Native HTTP server entrypoint for `palantarr-plugin-demo-manga-comics`.

use palantarr_plugin_demo_manga_comics::DemoMangaComics;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(DemoMangaComics::default(), runtime::Config::from_env()).await?;
    Ok(())
}
