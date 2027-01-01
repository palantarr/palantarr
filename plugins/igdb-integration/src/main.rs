use palantarr_plugin_igdb_integration::Igdb;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(
        palantarr_sdk::integration::Integrated(palantarr_catalogue::Provider(Igdb::default())),
        runtime::Config::from_env(),
    )
    .await?;
    Ok(())
}
