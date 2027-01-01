//! Requests: users ask for items other plugins offer, and approvers approve
//! them. It speaks the contract like any other plugin.
//!
//! Portal features:
//! - Granular per-media-type & per-variant auto-approve rules and group gating
//! - Rolling-window quotas (per media type, variant, group, with part weighting)
//! - Delegation (`on_behalf_of` by approvers, recording `owner` + `requested_by`)
//! - Routing rules (target plugin selection by variant, user, group, or item fields)
//! - Following (any user can follow/unfollow an item; emits `request.updated`
//!   on status transitions, and `follow.available` to followers)
//! - Following a tag (`director:Ada Vance`), each in its follower's mode:
//!   told of its new titles (`follow.titled`), requested, or only shown in
//!   Discover and the calendar (`follows` job, asking `catalogue.tagged`)
//! - Problem reports (tracked in Requests, forwarded to `problem.report` capability)
//! - Removal requests (own request or any item for approvers, approved and
//!   forwarded to `media.remove` capability)
//! - Background request refresh scheduled job (`POST /v1/jobs/refresh`)

mod ask;
mod following;
mod follows;
mod manifest;
mod own;
mod parts;
mod problems;
mod record;
mod refresh;
mod removals;
mod routes;
mod rules;
mod store;
mod tags;

pub use crate::record::{
    Cover, FollowRecord, ProblemReport, ProblemStatus, Record, RemovalRequest, RemovalStatus, Status,
};
pub use crate::rules::{
    AutoApproveRule, PortalConfig, QuotaRule, RouteContext, RoutingRule, check_quotas, evaluate_access, request_weight,
    resolve_target_plugin,
};
pub use crate::tags::{FollowMode, TagFollow};

/// The plugin's id: also where the app reaches its screens.
pub const ID: &str = "palantarr-requests";
const COLLECTION: &str = "requests";
const CONFIG_COLLECTION: &str = "config";
const CONFIG_KEY: &str = "portal";
const FOLLOWS_COLLECTION: &str = "follows";
const PROBLEMS_COLLECTION: &str = "problems";
const REMOVALS_COLLECTION: &str = "removals";
/// Each user's followed tags, and what the `follows` job last found for
/// each (by the same key).
const TAG_FOLLOWS_COLLECTION: &str = "tag-follows";
const TAG_CHECKS_COLLECTION: &str = "tag-checks";
/// The catalogues not to be asked yet, by id.
const CATALOGUE_REST_COLLECTION: &str = "catalogue-rest";

/// The requests plugin.
#[derive(Clone)]
pub struct Requests;

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(Requests, Requests);
