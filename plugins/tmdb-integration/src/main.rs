use palantarr_plugin_tmdb_integration::Tmdb;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(
        palantarr_sdk::integration::Integrated(palantarr_catalogue::Provider(Tmdb::default())),
        runtime::Config::from_env(),
    )
    .await?;
    Ok(())
}
