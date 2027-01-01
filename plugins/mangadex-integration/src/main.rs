use palantarr_plugin_mangadex_integration::MangaDex;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(
        palantarr_sdk::integration::Integrated(palantarr_catalogue::Provider(MangaDex::default())),
        runtime::Config::from_env(),
    )
    .await?;
    Ok(())
}
