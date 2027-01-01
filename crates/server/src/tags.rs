//! A user's own tags on items: the library's `tag` field
//! ([`palantarr_sdk::Field::tag`]), which the server declares for every
//! media type and fills per user, so a page filters by them (`tag:cosy`)
//! as by any tag. An item is named by its media type and `external_ids`,
//! as the merge links copies; nothing here reads what a tag means.

use std::collections::HashMap;

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use palantarr_api::{TaggedItem, UserTags};
use palantarr_sdk::{Failure, TAG, external_id};
use palantarr_store::user_tags::UserTag;
use serde_json::Value;

use crate::{
    api::{AppState, error},
    auth::User,
    media::Shared,
    plugin_store::store_failed,
    sent::Sent,
    users::{Can, ToKeepSettings},
};

/// The longest a tag may be, in characters.
const TAG_MAX: usize = 100;

/// `tag` as kept, if it's one: trimmed, some text, not too long, without
/// control characters.
pub(crate) fn tag_named(tag: &str) -> Option<&str> {
    let tag = tag.trim();
    (!tag.is_empty() && tag.chars().count() <= TAG_MAX && !tag.chars().any(char::is_control)).then_some(tag)
}

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/v1/tags", get(list)).route("/api/v1/tags/{tag}", axum::routing::put(put).delete(delete))
}

/// `GET /api/v1/tags`: their tags, each once.
pub async fn list(Can(user, _): Can<ToKeepSettings>, State(s): State<AppState>) -> Response {
    match s.store.user_tag_names(&user.id).await {
        Ok(tags) => Json(UserTags { tags }).into_response(),
        Err(e) => store_failed(e),
    }
}

/// `PUT /api/v1/tags/{tag}`: tags the item sent.
pub async fn put(
    Can(user, _): Can<ToKeepSettings>,
    State(s): State<AppState>,
    Path(tag): Path<String>,
    Sent(item): Sent<TaggedItem>,
) -> Response {
    let Some(tag) = tag_named(&tag) else {
        return error(StatusCode::BAD_REQUEST, format!("a tag is some text, up to {TAG_MAX} characters"));
    };
    match s.store.put_user_tag(&user.id, &item.media_type, &item.external_ids, tag).await {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => error(StatusCode::BAD_REQUEST, "an item without external ids can't be tagged"),
        Err(e) => store_failed(e),
    }
}

/// `DELETE /api/v1/tags/{tag}`: takes it off the item sent.
pub async fn delete(
    Can(user, _): Can<ToKeepSettings>,
    State(s): State<AppState>,
    Path(tag): Path<String>,
    Sent(item): Sent<TaggedItem>,
) -> Response {
    match s.store.delete_user_tag(&user.id, &item.media_type, &item.external_ids, tag.trim()).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => store_failed(e),
    }
}

/// `user`'s tags added to the `tag` field of each of `items` they're on;
/// failing to read them, the page goes on without, said in `failures`.
pub async fn fill(s: &AppState, user: &User, items: &mut [Shared<'_>], failures: &mut Vec<Failure>) {
    match s.store.user_tags(&user.id).await {
        Ok(tags) => onto(&tags, items),
        Err(e) => {
            tracing::warn!(error = %e, user = %user.id, "tags: couldn't read the user's tags");
            failures.push(Failure::new(TAG, "your tags couldn't be read: see the server log"));
        }
    }
}

/// `tags` added to the `tag` field of each of `items` that has one of their
/// ids, after any its plugin gave, each once ignoring case.
pub fn onto(tags: &[UserTag], items: &mut [Shared<'_>]) {
    if tags.is_empty() {
        return;
    }
    let mut by_id: HashMap<(&str, &str, &str), Vec<&str>> = HashMap::new();
    for t in tags {
        by_id.entry((&t.media_type, &t.scheme, &t.value)).or_default().push(&t.tag);
    }
    for i in items {
        let mut found: Vec<&str> = vec![];
        for (scheme, value) in i.external_ids().filter_map(|(s, v)| external_id(s, v)) {
            for t in by_id.get(&(i.media_type(), scheme.as_str(), value.as_str())).into_iter().flatten() {
                if !found.iter().any(|f| f.to_lowercase() == t.to_lowercase()) {
                    found.push(t);
                }
            }
        }
        if found.is_empty() {
            continue;
        }
        let mut all = match i.field(TAG) {
            None | Some(Value::Null) => vec![],
            Some(Value::Array(a)) => a.clone(),
            Some(v) => vec![v.clone()],
        };
        for t in found {
            if !all.iter().any(|v| v.as_str().is_some_and(|v| v.to_lowercase() == t.to_lowercase())) {
                all.push(Value::from(t));
            }
        }
        i.tag(Value::Array(all));
    }
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::{FromPlugin, Item};
    use serde_json::json;

    use super::*;
    use crate::media::held;

    fn tagged(media_type: &str, scheme: &str, value: &str, tag: &str) -> UserTag {
        UserTag { media_type: media_type.into(), scheme: scheme.into(), value: value.into(), tag: tag.into() }
    }

    fn copy(media_type: &str, ids: &[(&str, &str)], fields: Value) -> FromPlugin<Item> {
        let item = Item {
            media_type: media_type.into(),
            external_ids: ids.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect(),
            fields: serde_json::from_value(fields).unwrap_or_default(),
            ..Default::default()
        };
        FromPlugin { plugin: "p".into(), item }
    }

    #[test]
    fn a_users_tags_follow_a_plugins_on_the_items_their_ids_name() {
        let tags = [
            tagged("film", "filmref", "1", "noir"),
            tagged("film", "titleref", "t1", "Noir"),
            tagged("film", "titleref", "t1", "rainy day"),
            tagged("book", "filmref", "2", "shelf"),
        ];
        let items = held(vec![
            copy("film", &[("FilmRef", " 1 "), ("titleref", "t1")], json!({"tag": ["Noir", "mine"]})),
            copy("film", &[("filmref", "2")], json!({})),
            copy("book", &[("filmref", "2")], json!({"tag": "kept"})),
        ]);
        let mut items: Vec<Shared<'_>> = items.iter().map(Shared::from).collect();
        onto(&tags, &mut items);
        assert_eq!(items[0].field("tag"), Some(&json!(["Noir", "mine", "rainy day"])));
        assert_eq!(items[1].field("tag"), None, "another item of the type");
        assert_eq!(items[2].field("tag"), Some(&json!(["kept", "shelf"])));
    }
}
