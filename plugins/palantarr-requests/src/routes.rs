//! Requests' plugin surface: its dataset, fills, refresh job and its app's
//! routes.

use std::collections::BTreeMap;

use async_trait::async_trait;
use palantarr_sdk::{
    AppRequest, CalendarEntry, CalendarQuery, DatasetRows, FillContext, FillData, ImageSize, JobOutcome, ListItem,
    Manifest, Tone,
    relay::Relayed,
    runtime::{ImageResponse, Plugin, PluginError, UiFile},
    service,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::record::{ProblemReport, RemovalRequest, Status, latest_subtitle, requester_label, shown};
use crate::refresh::refresh_with_count;
use crate::store::{list_asked, load, the_host};
use crate::{PROBLEMS_COLLECTION, REMOVALS_COLLECTION, Requests};

const VIEW_ROUTE: &str = "#view?plugin=palantarr-requests&id=requests";

#[async_trait]
impl Plugin for Requests {
    fn manifest(&self) -> Manifest {
        crate::manifest::manifest()
    }

    async fn dataset(&self, id: &str) -> Result<DatasetRows, PluginError> {
        if id != "requests" {
            return Err(PluginError::Unsupported);
        }
        let c = palantarr_sdk::runtime::require("request")?;
        let h = the_host()?;
        let prefix = if c.may("approve_requests") { String::new() } else { format!("{}|", c.user) };
        let docs = load(&h, &prefix).await?;
        let rows = shown(docs)
            .into_iter()
            .map(|s| {
                let r = s.record;
                let mut m = BTreeMap::from([
                    ("title".into(), json!(r.title)),
                    ("media_type".into(), json!(r.media_type)),
                    ("plugin".into(), json!(r.plugin)),
                    ("status".into(), json!(r.status.label())),
                    ("owner".into(), json!(requester_label(&r))),
                    ("at".into(), json!(r.created_at.to_rfc3339())),
                ]);
                if let Some(by) = r.decided_by {
                    m.insert("decided_by".into(), json!(by));
                }
                m
            })
            .collect();
        Ok(DatasetRows { rows })
    }

    async fn take_user_data(&self) -> Result<palantarr_sdk::UserData, PluginError> {
        crate::own::take().await
    }

    async fn bring_user_doc(&self, doc: palantarr_sdk::BringDoc) -> Result<palantarr_sdk::BroughtDoc, PluginError> {
        crate::own::fit(doc)
    }

    async fn bring_user_data(
        &self,
        brought: palantarr_sdk::BringRecords,
    ) -> Result<palantarr_sdk::RecordsBrought, PluginError> {
        crate::own::bring(brought).await
    }

    async fn app(&self, r: AppRequest) -> Result<Value, PluginError> {
        match (r.method.as_str(), r.path.as_str()) {
            ("GET", "mine") => self.mine().await,
            ("GET", "all") => self.all().await,
            ("GET", "takers") => self.takers().await,
            ("GET", "types") => self.types().await,
            ("GET", "parts") => self.parts(&r).await,
            ("GET", "config") => self.get_config().await,
            ("POST", "config") => self.save_config(&r).await,
            ("POST", "requests") => self.ask(&r).await,
            ("POST", "approve") => self.decide(&r, true).await,
            ("POST", "decline") => self.decide(&r, false).await,
            ("POST", "withdraw") => self.withdraw(&r).await,
            ("GET", "follows") => self.list_follows().await,
            ("POST", "follow") => self.follow(&r).await,
            ("POST", "unfollow") => self.unfollow(&r).await,
            ("POST", "tags/follow") => self.follow_tag(&r).await,
            ("POST", "tags/unfollow") => self.unfollow_tag(&r).await,
            ("GET", "problems") => list_asked::<ProblemReport>(PROBLEMS_COLLECTION, "problems").await,
            ("POST", "problems") => self.report_problem(&r).await,
            ("POST", "problems/resolve") => self.resolve_problem(&r).await,
            ("GET", "removals") => list_asked::<RemovalRequest>(REMOVALS_COLLECTION, "removals").await,
            ("POST", "removals") => self.request_removal(&r).await,
            ("POST", "removals/approve") => self.decide_removal(&r, true).await,
            ("POST", "removals/decline") => self.decide_removal(&r, false).await,
            _ => Err(PluginError::BadRequest(format!("no {} {}", r.method, r.path))),
        }
    }

    async fn calendar(&self, query: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        crate::tags::calendar(query).await
    }

    async fn handle_capability(&self, capability: &str, payload: Value) -> Result<Value, PluginError> {
        match capability {
            service::DISCOVER => crate::tags::discover(payload).await,
            service::REQUESTED => crate::store::requested().await,
            _ => Err(PluginError::Unsupported),
        }
    }

    async fn run_job(&self, id: &str) -> Result<JobOutcome, PluginError> {
        let h = the_host()?;
        match id {
            "refresh" => {}
            "follows" => return crate::following::check_follows(&h).await,
            _ => return Err(PluginError::Unsupported),
        }
        let mut docs = load(&h, "").await?;
        let in_flight = docs.iter().filter(|d| d.value.status.in_flight()).count();
        let (failures, changed) = refresh_with_count(&h, &mut docs).await;
        if failures.is_empty() {
            Ok(JobOutcome::ok(format!("checked {in_flight} in-flight request(s), {changed} updated")))
        } else {
            let summary = failures.iter().map(|f| format!("{}: {}", f.plugin, f.error)).collect::<Vec<_>>().join("; ");
            Ok(JobOutcome::failed(format!(
                "checked {in_flight} in-flight request(s), {changed} updated, {} plugin error(s): {summary}",
                failures.len()
            )))
        }
    }

    async fn fill(&self, id: &str, _context: FillContext) -> Result<FillData, PluginError> {
        let stat = |n: usize, tone: Option<Tone>| FillData::Stat {
            value: n.to_string(),
            caption: None,
            tone,
            link: Some(VIEW_ROUTE.into()),
        };
        let h = the_host()?;
        match id {
            "open" => {
                let c = palantarr_sdk::runtime::require("request")?;
                let docs = load(&h, &format!("{}|", c.user)).await?;
                Ok(stat(docs.iter().filter(|d| d.value.status.open()).count(), None))
            }
            "waiting" => {
                palantarr_sdk::runtime::require("approve_requests")?;
                let n = load(&h, "").await?.iter().filter(|d| d.value.status == Status::Waiting).count();
                Ok(stat(n, (n > 0).then_some(Tone::Warn)))
            }
            "latest" => {
                let c = palantarr_sdk::runtime::require("request")?;
                let approver = c.may("approve_requests");
                let prefix = if approver { String::new() } else { format!("{}|", c.user) };
                let docs = load(&h, &prefix).await?;
                let items = shown(docs)
                    .into_iter()
                    .take(5)
                    .map(|s| ListItem {
                        subtitle: Some(latest_subtitle(&s.record, approver)),
                        title: s.record.title,
                        image: s.image,
                        link: Some(VIEW_ROUTE.into()),
                        at: None,
                        item: None,
                    })
                    .collect();
                Ok(FillData::List { items })
            }
            _ => Err(PluginError::BadRequest(format!("no fill {id}"))),
        }
    }

    /// The covers of what's asked for and followed: other plugins' images,
    /// relayed. One whose plugin serves no `artwork` is read as from one
    /// that takes requests, the other need it shows covers by.
    async fn image(&self, reference: &str, size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        let refused = match palantarr_sdk::relay::image(reference, size, &[service::ARTWORK]).await {
            Err(refused) => refused,
            answered => return answered,
        };
        let Some(cover) = Relayed::parse(reference) else { return Err(refused) };
        let taken = Relayed { capability: service::REQUEST.into(), ..cover };
        palantarr_sdk::relay::image(&taken.path(), size, &[service::REQUEST]).await.map_err(|_| refused)
    }

    fn ui_file(&self, path: &str) -> Option<UiFile> {
        match path {
            "requests.js" => Some(UiFile::module(include_str!("../ui/requests.js"))),
            "request.js" => Some(UiFile::module(include_str!("../ui/request.js"))),
            "asking.js" => Some(UiFile::module(include_str!("../ui/asking.js"))),
            _ => None,
        }
    }

    palantarr_sdk::guides!();
}

/// The item a request's body names: its plugin, media type and id.
#[derive(Deserialize)]
pub(crate) struct ItemNamed {
    pub plugin: String,
    pub media_type: String,
    pub item_id: String,
}

impl ItemNamed {
    /// Refused unless it names each.
    pub fn given(&self) -> Result<(), PluginError> {
        if [&self.plugin, &self.media_type, &self.item_id].iter().any(|s| s.trim().is_empty()) {
            return Err(PluginError::BadRequest("plugin, media_type, and item_id are required".into()));
        }
        Ok(())
    }
}

pub(crate) fn body<T: for<'de> Deserialize<'de>>(r: &AppRequest) -> Result<T, PluginError> {
    serde_json::from_value(r.body.clone().unwrap_or(Value::Null)).map_err(|e| PluginError::BadRequest(e.to_string()))
}
