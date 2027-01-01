use palantarr_plugin_palantarr_http_download::HttpDownload;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(HttpDownload::default(), runtime::Config::from_env()).await?;
    Ok(())
}
