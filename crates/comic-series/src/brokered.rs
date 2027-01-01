//! The capabilities a comic manager answers brokered, alike whichever it
//! is: its history, its downloads where it lists them, removing a series
//! and searching again for one with a problem. How each is asked of the
//! manager is its [`Manager`]'s.

use std::fmt::Display;

use async_trait::async_trait;
use palantarr_sdk::{
    AboutTitle, Download, DownloadQueue, HistoryPage, HistoryRequest, MediaRemoveRequest, OfferedCapability,
    ProblemHandled, ProblemReportRequest, QueueRequest, announce,
    integration::Configured,
    runtime::{self, PluginError},
    service,
};
use palantarr_titles::media_type::COMIC;
use serde_json::{Value, json};

/// An issue's part id: `issue-<its id in the manager>`.
pub fn issue_part(id: impl Display) -> String {
    format!("issue-{id}")
}

/// The manager's id of the issue `part` names, if it names one.
pub fn issue_of(part: &str) -> Option<&str> {
    part.strip_prefix("issue-").map(str::trim).filter(|id| !id.is_empty())
}

/// A series a manager has: its id there and its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
    pub id: String,
    pub title: String,
}

/// A comic manager, as its brokered capabilities ask it.
#[async_trait]
pub trait Manager: Configured {
    /// Its plugin's declared id: a call for another instance isn't its.
    const PLUGIN: &'static str;
    /// The manager's name.
    const NAME: &'static str;
    /// Whether it lists its downloads (`queue`).
    const QUEUES: bool = false;

    /// Its downloads, where it lists them.
    async fn downloads(&self, _c: &Self::Config) -> Result<Vec<Download>, PluginError> {
        Err(PluginError::Unsupported)
    }

    /// The page of its history `asked` asks for.
    async fn history(&self, c: &Self::Config, asked: HistoryRequest) -> Result<HistoryPage, PluginError>;

    /// The series it has whose item id (a Comic Vine volume id) is `item_id`.
    async fn held(&self, c: &Self::Config, item_id: &str) -> Result<Option<Held>, PluginError>;

    /// Deletes `held`, and its files if `delete_files`.
    async fn delete(&self, c: &Self::Config, held: &Held, delete_files: bool) -> Result<(), PluginError>;

    /// Has it search again for `held`, or for its issue `issue` (the
    /// manager's id of it): what it searches for, or `None` when it can't
    /// search for that.
    async fn search_again(
        &self,
        c: &Self::Config,
        held: &Held,
        issue: Option<&str>,
    ) -> Result<Option<String>, PluginError>;
}

/// The capabilities `M` answers brokered, for comics.
pub fn offers<M: Manager>() -> Vec<OfferedCapability> {
    let queue = M::QUEUES.then_some(service::QUEUE);
    let rest = [service::HISTORY, service::MEDIA_REMOVE, service::PROBLEM_REPORT];
    let names: Vec<&str> = queue.into_iter().chain(rest).collect();
    OfferedCapability::each_for(&names, &[COMIC])
}

/// What `manager` answers to the brokered `capability`, with `payload`.
pub async fn answer<M: Manager>(
    manager: &M,
    c: &M::Config,
    capability: &str,
    payload: Value,
) -> Result<Value, PluginError> {
    match capability {
        service::QUEUE if M::QUEUES => queue(manager, c, payload).await,
        service::HISTORY => {
            HistoryRequest::paged(payload, &[COMIC], async |asked| manager.history(c, asked).await).await
        }
        service::MEDIA_REMOVE => remove(manager, c, payload).await,
        service::PROBLEM_REPORT => problem(manager, c, payload).await,
        _ => Err(PluginError::Unsupported),
    }
}

/// `queue`: its downloads, when comics are asked for.
async fn queue<M: Manager>(manager: &M, c: &M::Config, payload: Value) -> Result<Value, PluginError> {
    let asked =
        QueueRequest::from_payload(payload).map_err(|e| PluginError::BadRequest(format!("bad queue payload: {e}")))?;
    let items = if asked.wants(Some(COMIC)) { manager.downloads(c).await? } else { vec![] };
    serde_json::to_value(DownloadQueue { items }).map_err(PluginError::upstream)
}

/// `media.remove`: the series asked for, deleted from the manager.
async fn remove<M: Manager>(manager: &M, c: &M::Config, payload: Value) -> Result<Value, PluginError> {
    let req = MediaRemoveRequest::for_me(payload, M::PLUGIN, &[COMIC])?;
    let item_id = req.item_id.trim();
    let Some(held) = manager.held(c, item_id).await? else {
        return Err(PluginError::BadRequest(format!("series {item_id} not found in {}", M::NAME)));
    };
    manager.delete(c, &held, req.delete_files).await?;
    Ok(json!(announce::removed(&req, COMIC, item_id, &held.title, M::NAME).await))
}

/// `problem.report`: the series asked for, or the issue it names, searched
/// for again.
async fn problem<M: Manager>(manager: &M, c: &M::Config, payload: Value) -> Result<Value, PluginError> {
    let req = ProblemReportRequest::from_payload(payload).map_err(PluginError::BadRequest)?;
    if !req.is_for(&runtime::instance_id(M::PLUGIN)) {
        return Ok(json!(ProblemHandled::not("addressed to another plugin")));
    }
    if req.media_type != COMIC {
        return Ok(json!(ProblemHandled::not("unsupported media type")));
    }
    let Some(held) = manager.held(c, req.item_id.trim()).await? else {
        return Ok(json!(ProblemHandled::not("Item not in library")));
    };
    let issue = req.part.as_deref().and_then(issue_of);
    let Some(what) = manager.search_again(c, &held, issue).await? else {
        return Ok(json!(ProblemHandled::not(&format!("{} searches again only for an issue", M::NAME))));
    };
    Ok(json!(ProblemHandled {
        handled: true,
        action: Some("search_triggered".into()),
        message: format!("Triggered a {} search for {what}", M::NAME),
    }))
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use std::sync::Mutex;

    use palantarr_sdk::HistoryEntry;

    use palantarr_sdk::sync::Locked as _;

    use super::*;

    /// A manager holding Saga (Comic Vine 49901, its own 1), recording what
    /// it's asked; it searches again only for an issue unless `series`.
    #[derive(Default)]
    struct Fake {
        asked: Mutex<Vec<String>>,
    }

    impl Configured for Fake {
        type Config = bool;

        fn config() -> Result<bool, PluginError> {
            Ok(false)
        }
    }

    #[async_trait]
    impl Manager for Fake {
        const PLUGIN: &'static str = "fake-comics";
        const NAME: &'static str = "Fake";

        async fn history(&self, _: &bool, asked: HistoryRequest) -> Result<HistoryPage, PluginError> {
            let at = chrono::DateTime::from_timestamp(0, 0).expect("a time");
            let entry = HistoryEntry {
                id: "1".into(),
                title: "Saga #1".into(),
                media_type: Some(COMIC.into()),
                event_type: "imported".into(),
                at,
                quality: None,
                details: None,
                disagrees: vec![],
            };
            Ok(asked.answer([entry]))
        }

        async fn held(&self, _: &bool, item_id: &str) -> Result<Option<Held>, PluginError> {
            Ok((item_id == "49901").then(|| Held { id: "1".into(), title: "Saga".into() }))
        }

        async fn delete(&self, _: &bool, held: &Held, delete_files: bool) -> Result<(), PluginError> {
            self.asked.locked().push(format!("delete {} {delete_files}", held.id));
            Ok(())
        }

        async fn search_again(
            &self,
            series: &bool,
            held: &Held,
            issue: Option<&str>,
        ) -> Result<Option<String>, PluginError> {
            self.asked.locked().push(format!("search {} {issue:?}", held.id));
            Ok(match issue {
                Some(i) => Some(format!("{} issue {i}", held.title)),
                None => series.then(|| held.title.clone()),
            })
        }
    }

    fn asked(f: &Fake) -> Vec<String> {
        f.asked.locked().clone()
    }

    #[test]
    fn an_issue_part_names_the_managers_issue() {
        assert_eq!(issue_part(11), "issue-11");
        assert_eq!(issue_of("issue-11"), Some("11"));
        assert_eq!((issue_of("s1"), issue_of("issue-")), (None, None));
    }

    #[test]
    fn it_offers_a_queue_only_where_the_manager_lists_its_downloads() {
        let names: Vec<_> = offers::<Fake>().into_iter().map(|o| (o.capability, o.media_types)).collect();
        let comics = || vec![COMIC.to_owned()];
        assert_eq!(
            names,
            [("history".into(), comics()), ("media.remove".into(), comics()), ("problem.report".into(), comics())]
        );
    }

    #[tokio::test]
    async fn a_problem_searches_again_for_the_series_or_its_issue() {
        let f = Fake::default();
        let report = |part: Option<&str>| json!({ "media_type": "comic", "item_id": "49901", "part": part, "message": "bad scan" });
        let issue = answer(&f, &false, "problem.report", report(Some("issue-12"))).await.unwrap();
        assert_eq!((issue["handled"].clone(), issue["action"].clone()), (json!(true), json!("search_triggered")));
        assert_eq!(issue["message"], "Triggered a Fake search for Saga issue 12");
        let series = answer(&f, &true, "problem.report", report(None)).await.unwrap();
        assert_eq!(series["message"], "Triggered a Fake search for Saga");
        // One it can't search for alone, one it hasn't, one for another media type.
        let alone = answer(&f, &false, "problem.report", report(None)).await.unwrap();
        assert_eq!(
            (alone["handled"].clone(), alone["message"].clone()),
            (json!(false), json!("Fake searches again only for an issue"))
        );
        assert_eq!(asked(&f), ["search 1 Some(\"12\")", "search 1 None", "search 1 None"]);
        let missing = json!({ "media_type": "comic", "item_id": "1", "message": "x" });
        assert_eq!(answer(&f, &true, "problem.report", missing).await.unwrap()["handled"], false);
        let book = json!({ "media_type": "book", "item_id": "49901", "message": "x" });
        assert_eq!(answer(&f, &true, "problem.report", book).await.unwrap()["handled"], false);
        let elsewhere = json!({ "media_type": "comic", "item_id": "49901", "message": "x", "plugin": "other" });
        assert_eq!(answer(&f, &true, "problem.report", elsewhere).await.unwrap()["handled"], false);
        assert_eq!(asked(&f).len(), 3, "none searched for");
    }

    #[tokio::test]
    async fn a_removal_deletes_the_series_it_has() {
        let f = Fake::default();
        let removed = answer(
            &f,
            &false,
            "media.remove",
            json!({ "media_type": "comic", "item_id": "49901", "delete_files": true }),
        )
        .await
        .unwrap();
        assert_eq!(
            (removed["deleted_files"].clone(), removed["message"].clone()),
            (json!(true), json!("Removed Saga from Fake"))
        );
        assert_eq!(asked(&f), ["delete 1 true"]);
        let unknown = answer(&f, &false, "media.remove", json!({ "media_type": "comic", "item_id": "2" })).await;
        assert!(matches!(unknown, Err(PluginError::BadRequest(m)) if m == "series 2 not found in Fake"));
    }

    #[tokio::test]
    async fn its_history_is_paged_and_a_queue_it_doesnt_list_is_unsupported() {
        let f = Fake::default();
        let h = answer(&f, &false, "history", json!({})).await.unwrap();
        assert_eq!(h["items"][0]["title"], "Saga #1");
        assert_eq!(answer(&f, &false, "history", json!({ "media_type": "book" })).await.unwrap()["items"], json!([]));
        assert!(matches!(answer(&f, &false, "queue", json!({})).await, Err(PluginError::Unsupported)));
        assert!(matches!(answer(&f, &false, "grab", json!({})).await, Err(PluginError::Unsupported)));
    }
}
