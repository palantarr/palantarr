//! The requests plugin's `autoApprove` setting, from its environment: every
//! user's request goes straight to its plugin. (Its own test binary: the
//! variable is the whole process's.)

use palantarr_stack_tests::requests::stack;

#[tokio::test]
async fn with_auto_approve_a_users_request_goes_straight_through() {
    // SAFETY: set before anything else in this process reads the environment.
    unsafe { std::env::set_var("PALANTARR_REQUESTS_AUTO_APPROVE", "true") };
    let ui = stack().await;
    let (status, made) = ui.ask("bo@example.com", "7").await;
    assert_eq!(status, 200, "{made}");
    assert_eq!(made["status"], "approved");
    assert_eq!(made["decided_by"], "auto");
}
