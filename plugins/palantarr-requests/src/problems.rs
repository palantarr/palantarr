//! Problem reports: filed by a user, forwarded to the plugins taking
//! `problem.report`, resolved by an approver.

use chrono::Utc;
use palantarr_sdk::{
    AppRequest, BrokerRequest, ProblemReportRequest, announce,
    events::{PROBLEM_REPORTED, PROBLEM_UPDATED},
    runtime::{Expect, PluginError},
    service,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::record::{ProblemReport, ProblemStatus, Shown, unique_id};
use crate::routes::{ItemNamed, body};
use crate::store::the_host;
use crate::{PROBLEMS_COLLECTION, Requests};

#[derive(Deserialize)]
struct NewProblem {
    #[serde(flatten)]
    item: ItemNamed,
    #[serde(default)]
    part: Option<String>,
    title: String,
    #[serde(default)]
    kind: Option<String>,
    message: String,
}

#[derive(Deserialize)]
struct ResolveProblem {
    key: String,
    #[serde(default)]
    status: Option<ProblemStatus>,
    #[serde(default)]
    resolution: Option<String>,
}

impl Requests {
    pub(crate) async fn report_problem(&self, r: &AppRequest) -> Result<Value, PluginError> {
        let c = palantarr_sdk::runtime::require("request")?;
        let input: NewProblem = body(r)?;
        input.item.given()?;
        if input.message.trim().is_empty() {
            return Err(PluginError::BadRequest("problem description is required".into()));
        }
        let h = the_host()?;
        let now = Utc::now();
        let id = unique_id("problem", now);
        let kind = input.kind.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or("other").to_owned();
        let mut rec = ProblemReport {
            id: id.clone(),
            reporter: c.user.clone(),
            reporter_name: Some(c.name.clone()).filter(|n| !n.is_empty()),
            plugin: input.item.plugin,
            media_type: input.item.media_type,
            item_id: input.item.item_id,
            part: input.part.filter(|p| !p.trim().is_empty()),
            title: input.title,
            kind,
            message: input.message.trim().to_owned(),
            status: ProblemStatus::Open,
            resolution: None,
            resolved_by: None,
            forwarded_to: vec![],
            created_at: now,
            updated_at: now,
        };
        // Forward to any plugin offering `problem.report` (best effort).
        let forwarded = h
            .call_capability(&BrokerRequest::new(service::PROBLEM_REPORT).media_type(&rec.media_type).payload(json!(
                ProblemReportRequest {
                    id: Some(rec.id.clone()),
                    plugin: Some(rec.plugin.clone()),
                    media_type: rec.media_type.clone(),
                    item_id: rec.item_id.clone(),
                    part: rec.part.clone(),
                    title: Some(rec.title.clone()),
                    kind: Some(rec.kind.clone()),
                    message: rec.message.clone(),
                    reporter: Some(rec.reporter.clone()),
                }
            )))
            .await;
        match forwarded {
            Ok(resp) => rec.forwarded_to = resp.answers.into_iter().map(|a| a.plugin).collect(),
            Err(e) => palantarr_sdk::log::warn!(problem = id, error = e; "a problem is kept here, passed on to no one"),
        }
        let _ = h.store().put(PROBLEMS_COLLECTION, &id, &rec, Expect::Any).await.map_err(PluginError::upstream)?;
        announce::emit(PROBLEM_REPORTED, &rec.media_type, &rec.item_id, &rec.told()).await;
        Ok(json!(Shown::new(id, rec)))
    }

    pub(crate) async fn resolve_problem(&self, r: &AppRequest) -> Result<Value, PluginError> {
        let c = palantarr_sdk::runtime::require("approve_requests")?;
        let input: ResolveProblem = body(r)?;
        let h = the_host()?;
        let Some(d) =
            h.store().get::<ProblemReport>(PROBLEMS_COLLECTION, &input.key).await.map_err(PluginError::upstream)?
        else {
            return Err(PluginError::BadRequest("no such problem report".into()));
        };
        let mut rec = d.value;
        rec.status = input.status.unwrap_or(ProblemStatus::Resolved);
        rec.resolution = input.resolution.filter(|s| !s.trim().is_empty());
        rec.resolved_by = Some(c.user.clone());
        rec.updated_at = Utc::now();
        match h
            .store()
            .put(PROBLEMS_COLLECTION, &input.key, &rec, Expect::Version(d.version))
            .await
            .map_err(PluginError::upstream)?
        {
            Ok(_) => {
                announce::emit(PROBLEM_UPDATED, &rec.media_type, &rec.item_id, &rec.told()).await;
                Ok(json!(Shown::new(input.key, rec)))
            }
            Err(_) => Err(PluginError::BadRequest("someone else updated it first: look again".into())),
        }
    }
}
