//! The Requests frontend opens on asking for something, then the user's own
//! requests; approving and the rules stay in the app's Requests view.

use palantarr_plugin_palantarr_requests::{ID, Requests};
use palantarr_sdk::runtime::Plugin;

#[test]
fn the_portal_opens_on_asking_then_the_users_own_requests() {
    let m = Requests.manifest();
    let portal = m.frontends.iter().find(|f| f.id == "requests-portal").expect("the portal is declared");
    let views: Vec<(&str, &str)> = portal.views.iter().map(|v| (v.plugin.as_str(), v.view.as_str())).collect();
    assert_eq!(views, [(ID, "request"), (ID, "mine")]);
    // Its own search box is the page: the header's would be a second one.
    assert!(!portal.allow_search);
}

#[test]
fn only_requests_is_listed_in_the_app_and_request_plus_mine_are_unlisted() {
    let m = Requests.manifest();
    let view = |id: &str| m.views.iter().find(|v| v.id == id).unwrap_or_else(|| panic!("no view {id}"));
    for id in ["request", "mine", "requests"] {
        assert_eq!(view(id).needs.as_deref(), Some("request"), "{id}");
    }
    assert!(view("request").unlisted, "opened from Requests via New request and in the portal");
    assert!(view("mine").unlisted, "the app's Requests view lists the user's own already");
    assert!(!view("requests").unlisted);
    // The portal's tabs follow the views' order: asking first.
    assert!(view("request").order < view("mine").order);
}
