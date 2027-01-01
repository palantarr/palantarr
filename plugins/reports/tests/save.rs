#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

//! A user's report is kept under its name: a new one, or one renamed, never
//! takes the place of another of theirs unless they said to replace it.

use palantarr_plugin_reports::{engine, keep};
use palantarr_sdk::{runtime::PluginStore, testing::FakeServer};

fn named(name: &str, description: &str) -> engine::ReportSpec {
    let mut spec = engine::templates().into_iter().next().unwrap();
    spec.name = name.into();
    spec.builtin = false;
    spec.description = Some(description.into());
    spec
}

async fn kept(store: &PluginStore, name: &str) -> Option<String> {
    let doc = store.get::<engine::ReportSpec>("reports", name).await.unwrap()?;
    doc.value.description
}

#[tokio::test]
async fn a_new_report_of_a_name_already_kept_is_refused_and_the_old_one_stays() {
    let server = FakeServer::start().await;
    let store = server.host().store_of("ada");
    keep(&store, named("Mine", "first"), None, false).await.unwrap();
    let refused = keep(&store, named("Mine", "second"), None, false).await.unwrap_err();
    assert!(refused.to_string().contains("\"Mine\""), "{refused}");
    assert_eq!(kept(&store, "Mine").await.as_deref(), Some("first"));
}

#[tokio::test]
async fn asked_to_replace_it_a_new_report_takes_the_old_ones_place() {
    let server = FakeServer::start().await;
    let store = server.host().store_of("ada");
    keep(&store, named("Mine", "first"), None, false).await.unwrap();
    keep(&store, named("Mine", "second"), None, true).await.unwrap();
    assert_eq!(kept(&store, "Mine").await.as_deref(), Some("second"));
}

#[tokio::test]
async fn a_report_saved_again_under_its_own_name_is_changed() {
    let server = FakeServer::start().await;
    let store = server.host().store_of("ada");
    keep(&store, named("Mine", "first"), None, false).await.unwrap();
    keep(&store, named("Mine", "edited"), Some("Mine".into()), false).await.unwrap();
    assert_eq!(kept(&store, "Mine").await.as_deref(), Some("edited"));
}

#[tokio::test]
async fn renaming_onto_another_report_is_refused_and_both_stay() {
    let server = FakeServer::start().await;
    let store = server.host().store_of("ada");
    keep(&store, named("Mine", "mine"), None, false).await.unwrap();
    keep(&store, named("Other", "other"), None, false).await.unwrap();
    assert!(keep(&store, named("Other", "renamed"), Some("Mine".into()), false).await.is_err());
    assert_eq!(kept(&store, "Mine").await.as_deref(), Some("mine"));
    assert_eq!(kept(&store, "Other").await.as_deref(), Some("other"));
    keep(&store, named("New", "renamed"), Some("Mine".into()), false).await.unwrap();
    assert_eq!(kept(&store, "Mine").await, None);
    assert_eq!(kept(&store, "New").await.as_deref(), Some("renamed"));
}
