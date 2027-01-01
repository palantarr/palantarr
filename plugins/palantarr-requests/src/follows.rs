//! Following an item, to hear when it's available: each follow kept as its
//! follower's.

use std::collections::BTreeMap;

use chrono::Utc;
use palantarr_sdk::{
    AppRequest,
    runtime::{Expect, Host, HostError, PluginError},
    share_an_id,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::record::{Cover, FollowRecord, Record, Shown, follow_key};
use crate::routes::{ItemNamed, body};
use crate::store::the_host;
use crate::{FOLLOWS_COLLECTION, Requests};

#[derive(Deserialize)]
struct FollowInput {
    #[serde(flatten)]
    item: ItemNamed,
    title: String,
    #[serde(default)]
    external_ids: BTreeMap<String, String>,
    #[serde(default)]
    image: Option<String>,
}

#[derive(Deserialize)]
struct UnfollowInput {
    #[serde(default)]
    key: Option<String>,
    #[serde(default)]
    plugin: Option<String>,
    #[serde(default)]
    item_id: Option<String>,
}

impl Requests {
    /// The caller's follows, newest first: items, and tags.
    pub(crate) async fn list_follows(&self) -> Result<Value, PluginError> {
        let c = palantarr_sdk::runtime::require("request")?;
        let h = the_host()?;
        let mine = h.user_store();
        let mut docs =
            mine.list_all::<FollowRecord>(FOLLOWS_COLLECTION, "", None).await.map_err(PluginError::upstream)?;
        docs.sort_by(|a, b| b.value.created_at.cmp(&a.value.created_at).then_with(|| a.key.cmp(&b.key)));
        let follows: Vec<Shown<FollowRecord>> = docs.into_iter().map(|d| Shown::new(d.key, d.value)).collect();
        Ok(json!({ "follows": follows, "tags": crate::tags::shown_follows(&h, &c.user).await? }))
    }

    pub(crate) async fn follow(&self, r: &AppRequest) -> Result<Value, PluginError> {
        palantarr_sdk::runtime::require("request")?;
        let input: FollowInput = body(r)?;
        input.item.given()?;
        let k = follow_key(&input.item.plugin, &input.item.item_id);
        let rec = FollowRecord {
            plugin: input.item.plugin,
            media_type: input.item.media_type,
            item_id: input.item.item_id,
            external_ids: input.external_ids,
            title: input.title,
            cover: input.image.as_deref().and_then(Cover::sent),
            created_at: Utc::now(),
        };
        let mine = the_host()?.user_store();
        let _ = mine.put(FOLLOWS_COLLECTION, &k, &rec, Expect::Any).await.map_err(PluginError::upstream)?;
        Ok(json!(Shown::new(k, rec)))
    }

    pub(crate) async fn unfollow(&self, r: &AppRequest) -> Result<Value, PluginError> {
        palantarr_sdk::runtime::require("request")?;
        let input: UnfollowInput = body(r)?;
        let k = match (input.key, input.plugin, input.item_id) {
            (Some(k), _, _) => k,
            (None, Some(plugin), Some(item_id)) => follow_key(&plugin, &item_id),
            _ => return Err(PluginError::BadRequest("provide key or plugin + item_id".into())),
        };
        let mine = the_host()?.user_store();
        let _ = mine.delete(FOLLOWS_COLLECTION, &k, Expect::Any).await.map_err(PluginError::upstream)?;
        Ok(json!({ "unfollowed": k }))
    }
}

/// Who follows the title `r` asks for, by id: the copy of it asked for, or
/// another, by an external id they share.
pub(crate) async fn followers(h: &Host, r: &Record) -> Result<Vec<String>, HostError> {
    let is_it = |f: &FollowRecord| {
        f.media_type == r.media_type
            && ((f.plugin == r.plugin && f.item_id == r.item_id) || share_an_id(&f.external_ids, &r.external_ids))
    };
    let mut out = vec![];
    for user in h.store_users(FOLLOWS_COLLECTION).await? {
        let theirs = h.store_of(&user).list_all::<FollowRecord>(FOLLOWS_COLLECTION, "", None).await?;
        if theirs.iter().any(|d| is_it(&d.value)) {
            out.push(user);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::testing::FakeServer;

    use super::*;
    use crate::record::tests::sample_record;

    #[tokio::test]
    async fn a_titles_followers_are_the_users_following_any_copy_of_it() {
        let server = FakeServer::start().await;
        let h = server.host();
        let ids = |v: &str| BTreeMap::from([("ref".to_owned(), v.to_owned())]);
        let follow = |plugin: &str, item_id: &str, external_ids| FollowRecord {
            plugin: plugin.into(),
            media_type: "thing".into(),
            item_id: item_id.into(),
            external_ids,
            title: "A thing".into(),
            cover: None,
            created_at: Utc::now(),
        };
        let follows = [
            ("bo@example.com", follow("shelf", "1", BTreeMap::new())),
            ("ada@example.com", follow("player", "a9", BTreeMap::from([("REF".into(), " alpha".into())]))),
            ("cy@example.com", follow("shelf", "2", ids("beta"))),
            ("di@example.com", follow("player", "1", ids("gamma"))),
        ];
        for (user, f) in follows {
            let k = follow_key(&f.plugin, &f.item_id);
            let kept = h.store_of(user).put(FOLLOWS_COLLECTION, &k, &f, Expect::Absent).await;
            assert!(matches!(kept, Ok(Ok(1))), "{user} follows {k}");
        }
        let asked = |item_id: &str, external_ids| Record {
            plugin: "shelf".into(),
            item_id: item_id.into(),
            external_ids,
            ..sample_record("thing", None, vec![], Utc::now())
        };
        let (first, third) = (asked("1", ids("alpha")), asked("3", BTreeMap::new()));
        let both = vec!["ada@example.com".to_owned(), "bo@example.com".to_owned()];
        assert_eq!(followers(&h, &first).await.ok(), Some(both));
        assert_eq!(followers(&h, &third).await.ok(), Some(vec![]));
        server.fail_store(Some("down"));
        assert!(followers(&h, &first).await.is_err());
    }
}
