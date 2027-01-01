use palantarr_plugin_openlibrary_integration::OpenLibrary;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(palantarr_sdk::integration::Integrated(OpenLibrary::default()), runtime::Config::from_env()).await?;
    Ok(())
}
