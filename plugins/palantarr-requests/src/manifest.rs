//! What Requests declares: its view, fills, settings, jobs, portal,
//! dataset, reports and what it needs of other plugins.

use palantarr_sdk::{
    ANY_MEDIA_TYPE, Dataset, DispatchMode, Doc, Field, FieldKind, Fill, FillContent, FrontendViewRef, Manifest,
    NeededCapability, OfferedCapability, PluginReport, PremadeFrontend, ScheduledJob, Section, Setting, SettingKind,
    Ui, View, service,
};
use serde_json::json;

use crate::ID;

const ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpath d='M4 13l2.5-8h11L20 13v6H4z'/%3E%3Cpath d='M4 13h5l1 2h4l1-2h5'/%3E%3C/svg%3E";
const ASK_ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Ccircle cx='11' cy='11' r='7'/%3E%3Cpath d='M21 21l-4.3-4.3'/%3E%3Cpath d='M11 8v6M8 11h6'/%3E%3C/svg%3E";

/// Requests' manifest.
pub(crate) fn manifest() -> Manifest {
    Manifest {
        uses: vec![palantarr_sdk::uses::Use::Requests],
        id: ID.into(),
        name: "Palantarr Requests".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        views: views(),
        fills: fills(),
        settings: vec![
            Setting::new("autoApprove", "Auto-approve everyone's requests", SettingKind::Bool)
                .default_value(false)
                .describe(
                    "Off: a request waits for an approver, unless whoever asks may approve or a rule matches. On: \
                     every allowed request goes straight to its plugin.",
                ),
        ],
        needs: vec![
            NeededCapability::new(service::PROBLEM_REPORT)
                .mode(DispatchMode::All)
                .reason("Forward user problem reports to media plugins."),
            NeededCapability::new(service::MEDIA_REMOVE)
                .mode(DispatchMode::One)
                .reason("Forward approved removal requests to media plugins."),
            NeededCapability::new(service::REQUEST_STATUS)
                .mode(DispatchMode::One)
                .reason("Refresh where open requests stand, in the background."),
            NeededCapability::new(service::REQUEST).mode(DispatchMode::One).reason(
                "Ask who takes requests for a media type, in the admin's order, and send a followed tag's new \
                     titles in its follower's name.",
            ),
            NeededCapability::new(service::REQUEST_PARTS)
                .mode(DispatchMode::One)
                .reason("Offer a title's parts to ask for by themselves, where its plugin takes them."),
            NeededCapability::new(service::CATALOGUE_TAGGED)
                .reason("Ask the catalogues for the titles of the tags users follow, in the background."),
            NeededCapability::new(service::ARTWORK)
                .reason("Show the covers of what's asked for and followed, from the plugins that have them."),
        ],
        jobs: vec![
            ScheduledJob::every("refresh", "Refresh open requests", 300)
                .describe("Poll media plugins for open request status updates and emit availability events."),
            ScheduledJob::every("follows", "Check followed tags", 900).describe(
                "Ask the catalogues for the titles of the tags users follow, and notify, request or show each new one \
                 as its follow says.",
            ),
        ],
        frontends: vec![PremadeFrontend {
            id: "requests-portal".into(),
            name: "Requests".into(),
            description: Some("A page to search for media and request it, and to follow your requests.".into()),
            default_slug: "requests".into(),
            views: ["request", "mine"].map(|view| FrontendViewRef { plugin: ID.into(), view: view.into() }).to_vec(),
            widgets: vec![],
            // The request view is the search: the header's would be a second.
            allow_search: false,
            hide_sidebar: true,
            ..Default::default()
        }],
        datasets: vec![Dataset {
            id: "requests".into(),
            label: "Media requests".into(),
            description: Some("User media requests with status, plugin, media type and requester.".into()),
            fields: vec![
                Field::new("title", "Title", FieldKind::Text),
                Field::new("media_type", "Media type", FieldKind::Enum),
                Field::new("plugin", "Plugin", FieldKind::Enum),
                Field::status(),
                Field::new("owner", "Requester", FieldKind::Text),
                Field::new("decided_by", "Decided by", FieldKind::Text),
                Field::new("at", "Requested at", FieldKind::Date),
            ],
            needs: Some("request".into()),
        }],
        reports: reports(),
        docs: vec![
            Doc::operating("Requests", "Request new titles and track their status.").with_needs("request"),
            Doc::administering("Requests", "User media requests with optional admin approval."),
        ],
        user_data: true,
        names_users: crate::own::names_users(),
        user_collections: crate::own::user_collections(),
        acts_with: vec!["manage_users".into()],
        // The titles of the tags a user follows, theirs in Discover and the
        // calendar; and what each asked for.
        offers: OfferedCapability::each(&[service::CALENDAR, service::DISCOVER, service::REQUESTED]),
        ..Default::default()
    }
}

/// Its views: asking for something (the portal's first), the user's own
/// requests (the portal's second; the Requests view lists them in the app),
/// and the Requests view.
fn views() -> Vec<View> {
    let view = |id: &str, label: &str, element: &str, module: &str| View {
        id: id.into(),
        label: label.into(),
        icon: Some(ICON.into()),
        section: Section::Main,
        order: 0,
        ui: Ui { module: module.into(), element: element.into() },
        needs: Some("request".into()),
        by_media_type: false,
        unlisted: false,
        search_results: false,
        plugins_page: false,
        reads: vec![],
    };
    vec![
        View {
            icon: Some(ASK_ICON.into()),
            unlisted: true,
            ..view("request", "Request media", "palantarr-request-search", "request.js")
        },
        View { order: 1, unlisted: true, ..view("mine", "My requests", "palantarr-my-requests", "requests.js") },
        view("requests", "Requests", "palantarr-requests", "requests.js"),
    ]
}

fn fill(
    id: &str,
    slot: &str,
    label: &str,
    order: i32,
    content: FillContent,
    needs: &str,
    size: Option<palantarr_sdk::WidgetSize>,
) -> Fill {
    Fill {
        id: id.into(),
        slot: slot.into(),
        label: label.into(),
        order,
        content,
        needs: Some(needs.into()),
        size,
        ..Default::default()
    }
}

/// The home widgets and the item actions Requests fills.
fn fills() -> Vec<Fill> {
    vec![
        fill(
            "open",
            "home.widget",
            "Open requests",
            0,
            FillContent::Stat,
            "request",
            Some(palantarr_sdk::WidgetSize::new(3, 2).min(2, 2)),
        ),
        fill(
            "waiting",
            "home.widget",
            "Waiting for approval",
            1,
            FillContent::Stat,
            "approve_requests",
            Some(palantarr_sdk::WidgetSize::new(3, 2).min(2, 2)),
        ),
        fill(
            "latest",
            "home.widget",
            "Latest requests",
            10,
            FillContent::List,
            "request",
            Some(palantarr_sdk::WidgetSize::new(6, 4).min(3, 2)),
        ),
        // Anything can be asked for, of whichever plugin has it.
        fill("request", "item.action", "Request", 0, component("palantarr-request-button"), "request", None)
            .for_media_types(&[ANY_MEDIA_TYPE]),
        fill("request-row", "item.row_action", "Request", 0, component("palantarr-request-row"), "request", None)
            .for_media_types(&[ANY_MEDIA_TYPE]),
        // Any tag can be followed.
        fill("follow-tag", "tag.action", "Follow", 0, component("palantarr-follow-tag"), "request", None),
    ]
}

/// The reports Requests offers on its `requests` dataset.
fn reports() -> Vec<PluginReport> {
    vec![
        PluginReport {
            id: "requests-by-status".into(),
            name: "Requests by status".into(),
            description: Some("Breakdown of media requests by approval and delivery status.".into()),
            spec: json!({
                "render": "donut",
                "series": [{
                    "label": "Requests",
                    "source": "dataset:requests:requests",
                    "metric": { "kind": "count" },
                    "group_by": "status",
                    "filters": []
                }]
            }),
            needs: Some("request".into()),
            ..Default::default()
        },
        PluginReport {
            id: "requests-recent".into(),
            name: "Recent requests".into(),
            description: Some("Most recent media requests with status and requester.".into()),
            spec: json!({
                "render": "list",
                "series": [{
                    "label": "Recent requests",
                    "source": "dataset:requests:requests",
                    "metric": { "kind": "rows" },
                    "filters": [],
                    "sort_by": "at",
                    "sort": "desc",
                    "limit": 15,
                    "columns": ["title", "media_type", "status", "owner"]
                }]
            }),
            needs: Some("request".into()),
            ..Default::default()
        },
        PluginReport {
            id: "requests-by-type".into(),
            name: "Requests by media type".into(),
            description: Some("Count of media requests grouped by media type.".into()),
            spec: json!({
                "render": "bar",
                "series": [{
                    "label": "Requests",
                    "source": "dataset:requests:requests",
                    "metric": { "kind": "count" },
                    "group_by": "media_type",
                    "filters": []
                }]
            }),
            needs: Some("request".into()),
            ..Default::default()
        },
    ]
}

fn component(element: &str) -> FillContent {
    FillContent::Component { ui: Ui { module: "requests.js".into(), element: element.into() } }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use palantarr_sdk::runtime::Plugin;

    use crate::Requests;

    #[test]
    fn its_manifest_is_valid() {
        assert_eq!(Requests.manifest().problems(), Vec::<String>::new());
    }
}
