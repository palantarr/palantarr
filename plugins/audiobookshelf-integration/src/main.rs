use palantarr_plugin_audiobookshelf_integration::Audiobookshelf;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(palantarr_sdk::integration::Integrated(Audiobookshelf::default()), runtime::Config::from_env())
        .await?;
    Ok(())
}
