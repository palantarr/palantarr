use palantarr_plugin_palantarr_movies::Movies;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(Movies::default(), runtime::Config::from_env()).await?;
    Ok(())
}
