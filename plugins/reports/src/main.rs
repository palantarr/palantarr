//! The reports plugin as its own service, and a tool over given rows:
//!
//!   palantarr-plugin-reports evaluate   every template over the library,
//!                                       calendar and time on stdin
//!                                       (`{"library", "calendar", "now"}`),
//!                                       as `[{"spec", "result"}]`: the
//!                                       static demo's reports
//!   palantarr-plugin-reports options    the reports list on stdin
//!                                       (`GET reports`) as a widget's
//!                                       choices

use palantarr_plugin_reports::{Reports, engine, report_options};
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    if std::env::args().nth(1).as_deref() == Some("evaluate") {
        let over: engine::Evaluate = serde_json::from_reader(std::io::stdin())?;
        println!("{}", serde_json::to_string_pretty(&engine::evaluate(&over))?);
        return Ok(());
    }
    if std::env::args().nth(1).as_deref() == Some("options") {
        let list: serde_json::Value = serde_json::from_reader(std::io::stdin())?;
        println!("{}", serde_json::to_string_pretty(&report_options(&list))?);
        return Ok(());
    }
    runtime::serve(Reports, runtime::Config::from_env()).await?;
    Ok(())
}
