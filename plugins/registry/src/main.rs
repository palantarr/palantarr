//! The registry plugin as its own service, and two tools over an index file:
//!
//!   palantarr-plugin-registry check <index.yaml>   its problems, if any (CI runs it)
//!   palantarr-plugin-registry print <index.yaml>   its listings as the store gets them

use palantarr_plugin_registry::{
    Registry, apply_demo_screenshots, capability_words, load, shown, source_rows, use_choices, verify_loaded,
};
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["check", file] => {
            let loaded = load(file).await;
            if let Some(e) = loaded.error {
                anyhow::bail!("{file}: {e}");
            }
            if let Err(e) = verify_loaded(file, &loaded).await {
                anyhow::bail!("{e}");
            }
            println!("{file}: {} plugins, no problems", loaded.listings.len());
        }
        ["print", file] | ["print", "--demo", file] => {
            let loaded = load(file).await;
            let mut listings = shown(std::slice::from_ref(&loaded), &[], &[]);
            apply_demo_screenshots(&mut listings, &loaded.listings, args.len() == 3);
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "registries": source_rows(std::slice::from_ref(&loaded), &[]),
                    "uses": use_choices(),
                    "capabilities": capability_words(&listings),
                    "listings": listings,
                }))?
            );
        }
        [] | ["--manifest" | "--env" | "--healthcheck"] | ["--ui-file" | "--doc-file", _] => {
            runtime::serve(Registry::new(), runtime::Config::from_env()).await?;
        }
        _ => anyhow::bail!("usage: palantarr-plugin-registry [check <index.yaml> | print <index.yaml>]"),
    }
    Ok(())
}
