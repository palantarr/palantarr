use palantarr_plugin_demo_books::DemoBooks;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(DemoBooks::default(), runtime::Config::from_env()).await?;
    Ok(())
}
