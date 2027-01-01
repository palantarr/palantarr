//! The assistant plugin as a standalone native HTTP service.

use palantarr_plugin_llm::Llm;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(Llm::default(), runtime::Config::from_env()).await?;
    Ok(())
}
