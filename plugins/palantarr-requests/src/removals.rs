//! Removal requests: a user's for an item they asked for (an approver's for
//! any), carried out through `media.remove` once approved.

use chrono::Utc;
use palantarr_sdk::{
    AppRequest, BrokerRequest, MediaRemoveRequest, TitleRemoved, announce,
    events::REMOVAL_UPDATED,
    runtime::{Expect, Host, PluginError},
    service,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::ask::Act;
use crate::record::{RemovalRequest, RemovalStatus, Shown, unique_id};
use crate::routes::{ItemNamed, body};
use crate::store::{load, the_host};
use crate::{REMOVALS_COLLECTION, Requests};

#[derive(Deserialize)]
struct NewRemoval {
    #[serde(flatten)]
    item: ItemNamed,
    title: String,
    #[serde(default)]
    reason: Option<String>,
}

impl Requests {
    pub(crate) async fn request_removal(&self, r: &AppRequest) -> Result<Value, PluginError> {
        let c = palantarr_sdk::runtime::require("request")?;
        let input: NewRemoval = body(r)?;
        input.item.given()?;
        let h = the_host()?;
        let approver = c.may("approve_requests");
        if !approver {
            let mine = load(&h, &format!("{}|{}|{}", c.user, input.item.plugin, input.item.item_id)).await?;
            let owns_item =
                mine.iter().any(|d| d.value.plugin == input.item.plugin && d.value.item_id == input.item.item_id);
            if !owns_item {
                return Err(PluginError::Forbidden("you can only request removal of items you requested".into()));
            }
        }
        let now = Utc::now();
        let id = unique_id("removal", now);
        let mut rec = RemovalRequest {
            id: id.clone(),
            requester: c.user.clone(),
            requester_name: Some(c.name.clone()).filter(|n| !n.is_empty()),
            plugin: input.item.plugin,
            media_type: input.item.media_type,
            item_id: input.item.item_id,
            title: input.title,
            reason: input.reason.filter(|s| !s.trim().is_empty()),
            status: RemovalStatus::Waiting,
            decided_by: None,
            message: None,
            forwarded_to: None,
            created_at: now,
            updated_at: now,
        };
        if approver {
            execute_removal(&h, &mut rec, &c.user).await;
        }
        let _ = h.store().put(REMOVALS_COLLECTION, &id, &rec, Expect::Any).await.map_err(PluginError::upstream)?;
        announce::emit(REMOVAL_UPDATED, &rec.media_type, &rec.item_id, &rec.told()).await;
        Ok(json!(Shown::new(id, rec)))
    }

    pub(crate) async fn decide_removal(&self, r: &AppRequest, approve: bool) -> Result<Value, PluginError> {
        let c = palantarr_sdk::runtime::require("approve_requests")?;
        let a: Act = body(r)?;
        let h = the_host()?;
        let Some(d) =
            h.store().get::<RemovalRequest>(REMOVALS_COLLECTION, &a.key).await.map_err(PluginError::upstream)?
        else {
            return Err(PluginError::BadRequest("no such removal request".into()));
        };
        if d.value.status != RemovalStatus::Waiting {
            return Err(PluginError::BadRequest("removal request is already decided".into()));
        }
        let mut rec = d.value;
        if approve {
            execute_removal(&h, &mut rec, &c.user).await;
        } else {
            rec.status = RemovalStatus::Declined;
            rec.decided_by = Some(c.user.clone());
            rec.message = a.reason.filter(|s| !s.trim().is_empty());
            rec.updated_at = Utc::now();
        }
        match h
            .store()
            .put(REMOVALS_COLLECTION, &a.key, &rec, Expect::Version(d.version))
            .await
            .map_err(PluginError::upstream)?
        {
            Ok(_) => {
                announce::emit(REMOVAL_UPDATED, &rec.media_type, &rec.item_id, &rec.told()).await;
                Ok(json!(Shown::new(a.key, rec)))
            }
            Err(_) => Err(PluginError::BadRequest("someone else decided it first: look again".into())),
        }
    }
}

async fn execute_removal(h: &Host, rec: &mut RemovalRequest, approver: &str) {
    rec.decided_by = Some(approver.to_owned());
    rec.updated_at = Utc::now();
    match h
        .call_capability(&BrokerRequest::new(service::MEDIA_REMOVE).media_type(&rec.media_type).payload(json!(
            MediaRemoveRequest {
                id: Some(rec.id.clone()),
                plugin: Some(rec.plugin.clone()),
                media_type: rec.media_type.clone(),
                item_id: rec.item_id.clone(),
                title: Some(rec.title.clone()),
                reason: rec.reason.clone(),
                requester: Some(rec.requester.clone()),
                approved_by: Some(approver.to_owned()),
                delete_files: true,
                ..Default::default()
            }
        )))
        .await
    {
        Ok(resp) => {
            if let Some(ans) = resp.answers.into_iter().next() {
                rec.status = RemovalStatus::Approved;
                rec.forwarded_to = Some(ans.plugin);
                rec.message = serde_json::from_value::<TitleRemoved>(ans.payload).ok().and_then(|r| r.message);
            } else if let Some(fail) = resp.failures.into_iter().next() {
                rec.status = RemovalStatus::Failed;
                rec.message = Some(format!("{}: {}", fail.plugin, fail.error));
            } else {
                rec.status = RemovalStatus::Approved;
                rec.message = Some("Approved (no media.remove handler registered)".into());
            }
        }
        Err(e) => {
            rec.status = RemovalStatus::Failed;
            rec.message = Some(e.to_string());
        }
    }
}
