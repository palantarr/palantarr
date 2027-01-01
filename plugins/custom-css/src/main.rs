use palantarr_plugin_custom_css::CustomCss;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(CustomCss, runtime::Config::from_env()).await?;
    Ok(())
}
