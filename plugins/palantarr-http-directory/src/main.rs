use palantarr_plugin_palantarr_http_directory::HttpDirectory;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(HttpDirectory::default(), runtime::Config::from_env()).await?;
    Ok(())
}
