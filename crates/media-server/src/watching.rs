//! What `discover`, `discover.personal` and `progress` take and answer alike
//! on every server.

use palantarr_sdk::{
    DiscoverItem, DiscoverList, DiscoverRequest, Discovered, Progress, ProgressItem, ProgressQuery,
    runtime::PluginError,
};
use serde_json::{Value, json};

/// A `progress` answer: what `items` lists for the payload's
/// [`ProgressQuery`] (one that isn't is refused), only what it asks for.
pub async fn progress_of<F, Fut>(payload: &Value, items: F) -> Result<Value, PluginError>
where
    F: FnOnce(ProgressQuery) -> Fut,
    Fut: Future<Output = Result<Vec<ProgressItem>, PluginError>>,
{
    let query = ProgressQuery::from_payload(payload.clone()).map_err(PluginError::BadRequest)?;
    let items = items(query.clone()).await?;
    Ok(json!(Progress { items }.only(&query)))
}

/// What `query` asks for from a server: `some` of its titles, or `all`
/// when it names none.
pub async fn some_or_all<T>(
    query: &ProgressQuery,
    some: impl AsyncFnOnce(&[String]) -> Result<T, PluginError>,
    all: impl AsyncFnOnce() -> Result<T, PluginError>,
) -> Result<T, PluginError> {
    match query.items() {
        Some(ids) => some(ids).await,
        None => all().await,
    }
}

/// A `discover` answer of the `recent` list alone, of `media_types`:
/// `newest` takes the request and how many it wants, and lists what the
/// server added last (any past that many are dropped).
pub async fn discover_recent<F, Fut>(payload: Value, media_types: &[&str], newest: F) -> Result<Value, PluginError>
where
    F: FnOnce(DiscoverRequest, usize) -> Fut,
    Fut: Future<Output = Result<Vec<DiscoverItem>, PluginError>>,
{
    one_list(("recent", "Recently added"), payload, media_types, newest).await
}

/// A `discover.personal` answer, the `recommended` list: what the server
/// suggests from what its account did, by `suggested` as [`discover_recent`].
pub async fn discover_recommended<F, Fut>(
    payload: Value,
    media_types: &[&str],
    suggested: F,
) -> Result<Value, PluginError>
where
    F: FnOnce(DiscoverRequest, usize) -> Fut,
    Fut: Future<Output = Result<Vec<DiscoverItem>, PluginError>>,
{
    one_list(("recommended", "Recommended"), payload, media_types, suggested).await
}

/// The list `id`, `label`ed, alone: `list`'s, when it's asked for.
async fn one_list<F, Fut>(
    (id, label): (&str, &str),
    payload: Value,
    media_types: &[&str],
    list: F,
) -> Result<Value, PluginError>
where
    F: FnOnce(DiscoverRequest, usize) -> Fut,
    Fut: Future<Output = Result<Vec<DiscoverItem>, PluginError>>,
{
    let req = DiscoverRequest::from_payload(payload).map_err(PluginError::BadRequest)?;
    if req.lists(&[id], media_types).is_empty() {
        return Ok(json!(Discovered::default()));
    }
    let limit = req.limit_or(20, 50);
    let mut items = list(req, limit).await?;
    items.truncate(limit);
    let list = DiscoverList { id: id.into(), label: label.into(), items };
    Ok(json!(Discovered { lists: vec![list], ..Default::default() }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn progress_takes_an_object_or_nothing() {
        let none = async |_| Ok(vec![]);
        assert_eq!(progress_of(&Value::Null, none).await.unwrap(), json!({ "items": [] }));
        assert!(progress_of(&json!({}), none).await.is_ok());
        assert!(matches!(progress_of(&json!([]), none).await, Err(PluginError::BadRequest(_))));
        assert!(matches!(progress_of(&json!({"items": "b1"}), none).await, Err(PluginError::BadRequest(_))));
    }

    #[tokio::test]
    async fn progress_hands_on_the_query_and_answers_only_what_it_asks() {
        let read = |id: &str| ProgressItem { item_id: id.into(), media_type: "movie".into(), ..Default::default() };
        let asked = json!({ "media_type": "movie", "items": ["10"] });
        let got = progress_of(&asked, async |q: ProgressQuery| {
            assert_eq!(q.items(), Some(&["10".to_owned()][..]), "the query reaches the server's own");
            Ok(vec![read("10"), read("11")])
        })
        .await
        .unwrap();
        assert_eq!(got, json!(Progress { items: vec![read("10")] }), "more than asked is dropped");
    }

    #[tokio::test]
    async fn the_recent_list_is_asked_for_only_when_wanted_and_kept_to_its_limit() {
        let item = |id: &str| DiscoverItem { id: id.into(), ..Default::default() };
        let newest = |_: DiscoverRequest, _| async { Ok(vec![item("a"), item("b"), item("c")]) };
        let got = discover_recent(json!({"limit": 2}), &["movie"], newest).await.unwrap();
        assert_eq!(got["lists"][0]["id"], "recent");
        assert_eq!(got["lists"][0]["items"].as_array().unwrap().len(), 2);
        let none =
            discover_recent(json!({"media_type": "book"}), &["movie"], |_, _| async { panic!("not asked") }).await;
        assert_eq!(none.unwrap(), json!(Discovered::default()));
        let got = discover_recommended(Value::Null, &["movie"], newest).await.unwrap();
        assert_eq!((&got["lists"][0]["id"], got["lists"].as_array().unwrap().len()), (&json!("recommended"), 1));
    }
}
