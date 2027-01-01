//! Every server starts the same way: the deployment's binary and the
//! desktop app's embedded server alike run plugins' scheduled jobs.

use std::time::Duration;

use async_trait::async_trait;
use palantarr_sdk::testing::env;
use palantarr_sdk::{
    JobOutcome, Manifest, ScheduledJob,
    runtime::{self, Plugin, PluginError},
};
use palantarr_server::{api, branding::BrandingOverrides, defaults::DefaultPlugins, registry::Registry, start};

struct Job;

#[async_trait]
impl Plugin for Job {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "jobber".into(),
            name: "Jobber".into(),
            version: "1.0.0".into(),
            jobs: vec![ScheduledJob::every("sweep", "Sweep", 3600)],
            ..Default::default()
        }
    }

    async fn run_job(&self, _id: &str) -> Result<JobOutcome, PluginError> {
        Ok(JobOutcome::ok("swept"))
    }
}

#[test]
fn without_login_the_ui_listens_on_this_machine_alone() {
    assert_eq!(start::ui_host(None, false), "127.0.0.1");
    assert_eq!(start::ui_host(None, true), "0.0.0.0", "behind a login, the proxy reaches it");
    assert_eq!(start::ui_host(Some("server-ui".into()), false), "server-ui", "a given host wins");
    assert_eq!(start::ui_host(Some("0.0.0.0".into()), false), "0.0.0.0");
}

#[test]
fn behind_a_login_the_deployment_names_its_admins() {
    let refused = start::admins(true, None).unwrap_err();
    assert!(refused.contains("PALANTARR_ADMINS"), "{refused}");
    assert!(start::admins(true, Some(" , ")).is_err(), "no admin in it");
    assert_eq!(
        start::admins(true, Some("ada@example.com, bo@example.com")).unwrap(),
        ["ada@example.com", "bo@example.com"]
    );
    assert!(start::admins(false, None).unwrap().is_empty(), "without a login, everyone is admin");
}

#[test]
fn preparing_refuses_a_signature_policy_it_does_not_know() {
    let bad = env(&[("PALANTARR_VERIFY_SIGNATURES", "sometimes".into())]);
    let refused = start::prepare(bad).err().expect("an unknown policy is refused");
    assert!(refused.contains("PALANTARR_VERIFY_SIGNATURES"), "{refused}");
    for known in ["auto", "strict", "false"] {
        assert!(start::prepare(env(&[("PALANTARR_VERIFY_SIGNATURES", known.into())])).is_ok(), "{known}");
    }
    let prepared = start::prepare(env(&[])).unwrap();
    assert!(prepared.data_dir.is_none(), "nothing given, kept in memory");
}

#[test]
fn preparing_reads_the_login_switch_and_refuses_one_it_cant() {
    let on = env(&[("PALANTARR_REQUIRE_AUTH", "TRUE".into())]);
    assert!(start::prepare(&on).is_ok() && start::require_auth(&on).unwrap());
    assert!(!start::require_auth(env(&[])).unwrap(), "no login unless asked");
    let refused = start::prepare(env(&[("PALANTARR_REQUIRE_AUTH", "sure".into())])).err().unwrap_or_default();
    assert!(refused.contains("PALANTARR_REQUIRE_AUTH"), "{refused}");
}

#[tokio::test]
async fn the_app_name_is_trimmed_or_the_default() {
    let store = palantarr_store::Store::in_memory().await.unwrap();
    let state = api::AppState::new(Registry::new(), store, None, false);
    assert_eq!(start::app_name(&state).await, palantarr_server::branding::DEFAULT_APP_NAME);
    let named = state.with_branding_overrides(BrandingOverrides {
        app_name: Some(
            "  Home Cinema 
"
            .into(),
        ),
        app_logo: None,
    });
    assert_eq!(start::app_name(&named).await, "Home Cinema");
}

#[tokio::test]
async fn a_started_server_runs_its_plugins_jobs() {
    let state = api::AppState::new(Registry::new(), palantarr_store::Store::in_memory().await.unwrap(), None, false);
    let ui = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let plugins = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let plugins_url = format!("http://{}", plugins.local_addr().unwrap());
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(start::run(
        start::Start {
            state: state.clone(),
            ui,
            plugins,
            defaults: DefaultPlugins::new(vec![], vec![]),
            jobs_every: Duration::from_millis(100),
        },
        async move {
            let _ = stopped.await;
        },
    ));
    let plugin = runtime::bind().await.unwrap().serve(Job, &plugins_url, None);
    plugin.host.register().await.unwrap();

    let runs = palantarr_sdk::testing::eventually(
        || async { state.store.recent_job_runs(10).await.unwrap() },
        |r| !r.is_empty(),
    )
    .await;
    assert!(!runs.is_empty(), "the job never ran");
    let _ = stop.send(());
    server.await.unwrap().unwrap();
}
