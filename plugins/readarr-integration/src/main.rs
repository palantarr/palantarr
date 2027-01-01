use palantarr_plugin_readarr_integration::Readarr;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(
        palantarr_sdk::integration::Integrated(palantarr_arr_client::integration::Managed(Readarr::default())),
        runtime::Config::from_env(),
    )
    .await?;
    Ok(())
}
