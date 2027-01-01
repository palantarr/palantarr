use palantarr_plugin_sonarr_integration::Sonarr;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(
        palantarr_sdk::integration::Integrated(palantarr_arr_client::integration::Managed(Sonarr::default())),
        runtime::Config::from_env(),
    )
    .await?;
    Ok(())
}
