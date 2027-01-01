use palantarr_plugin_opensubtitles_integration::OpenSubtitles;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(
        palantarr_sdk::integration::Integrated(palantarr_identify_hints::Hints(OpenSubtitles::default())),
        runtime::Config::from_env(),
    )
    .await?;
    Ok(())
}
