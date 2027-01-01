//! A user's own tags on items. An item is named by its media type and its
//! `external_ids`, as the merged library links copies: a tag is kept
//! against each of its ids, so it's on whichever copy shares one. Ids are
//! opaque pairs, as the merge compares them ([`palantarr_sdk::external_id`]).

use std::collections::BTreeMap;

use chrono::Utc;
use sqlx::FromRow;

use crate::{Result, Store};

/// One of a user's tags, against one of an item's ids.
#[derive(Clone, Debug, PartialEq, Eq, FromRow)]
pub struct UserTag {
    pub media_type: String,
    pub scheme: String,
    pub value: String,
    pub tag: String,
}

/// `ids` as they're kept ([`palantarr_sdk::external_id`]).
fn kept_ids(ids: &BTreeMap<String, String>) -> Vec<(String, String)> {
    ids.iter().filter_map(|(s, v)| palantarr_sdk::external_id(s, v)).collect()
}

impl Store {
    /// Tags the item of `media_type` with `ids` as `tag` for `owner`: one
    /// they have already, ignoring case, is kept as it was. `false`: the
    /// item has no id to keep it by.
    #[tracing::instrument(skip_all, fields(db.system = "sqlite", db.operation = "user_tags.put"))]
    pub async fn put_user_tag(
        &self,
        owner: &str,
        media_type: &str,
        ids: &BTreeMap<String, String>,
        tag: &str,
    ) -> Result<bool> {
        let ids = kept_ids(ids);
        if ids.is_empty() {
            return Ok(false);
        }
        let mut tx = self.write.begin().await?;
        for (scheme, value) in ids {
            sqlx::query(
                "INSERT INTO user_tags (owner, media_type, scheme, value, tag, created_at)
                 VALUES (?, ?, ?, ?, ?, ?) ON CONFLICT DO NOTHING",
            )
            .bind(owner)
            .bind(media_type)
            .bind(scheme)
            .bind(value)
            .bind(tag)
            .bind(Utc::now())
            .execute(&mut *tx)
            .await?;
        }
        self.kept_within(&mut tx, owner).await?;
        tx.commit().await?;
        Ok(true)
    }

    /// Takes `tag` off the item of `media_type` with `ids`, by any of them.
    #[tracing::instrument(skip_all, fields(db.system = "sqlite", db.operation = "user_tags.delete"))]
    pub async fn delete_user_tag(
        &self,
        owner: &str,
        media_type: &str,
        ids: &BTreeMap<String, String>,
        tag: &str,
    ) -> Result<()> {
        let mut tx = self.write.begin().await?;
        for (scheme, value) in kept_ids(ids) {
            sqlx::query(
                "DELETE FROM user_tags
                  WHERE owner = ? AND media_type = ? AND scheme = ? AND value = ? AND tag = ?",
            )
            .bind(owner)
            .bind(media_type)
            .bind(scheme)
            .bind(value)
            .bind(tag)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Every tag `owner` keeps, against every id it's kept by.
    #[tracing::instrument(skip_all, fields(db.system = "sqlite", db.operation = "user_tags.list"))]
    pub async fn user_tags(&self, owner: &str) -> Result<Vec<UserTag>> {
        Ok(sqlx::query_as(
            "SELECT media_type, scheme, value, tag FROM user_tags WHERE owner = ?
              ORDER BY media_type, scheme, value, tag",
        )
        .bind(owner)
        .fetch_all(&self.read)
        .await?)
    }

    /// The tags `owner` uses, each once (ignoring case), in order.
    #[tracing::instrument(skip_all, fields(db.system = "sqlite", db.operation = "user_tags.names"))]
    pub async fn user_tag_names(&self, owner: &str) -> Result<Vec<String>> {
        let rows: Vec<(String,)> = sqlx::query_as(
            "SELECT MIN(tag) FROM user_tags WHERE owner = ? GROUP BY tag COLLATE NOCASE ORDER BY tag COLLATE NOCASE",
        )
        .bind(owner)
        .fetch_all(&self.read)
        .await?;
        Ok(rows.into_iter().map(|(t,)| t).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
    }

    #[tokio::test]
    async fn a_tag_is_kept_per_user_against_each_of_an_items_ids() {
        let s = Store::in_memory().await.unwrap();
        let film = ids(&[(" FilmRef ", " 7 "), ("other", "x"), ("blank", " ")]);
        assert!(s.put_user_tag("ada", "film", &film, "Watch with kids").await.unwrap());
        // Again, ignoring case: still the one.
        assert!(s.put_user_tag("ada", "film", &ids(&[("filmref", "7")]), "watch WITH kids").await.unwrap());
        assert!(s.put_user_tag("ada", "book", &ids(&[("isbn", "1")]), "cosy").await.unwrap());
        let kept: Vec<(String, String, String, String)> =
            s.user_tags("ada").await.unwrap().into_iter().map(|t| (t.media_type, t.scheme, t.value, t.tag)).collect();
        let row = |m: &str, s: &str, v: &str, t: &str| (m.into(), s.into(), v.into(), t.into());
        assert_eq!(
            kept,
            [
                row("book", "isbn", "1", "cosy"),
                row("film", "filmref", "7", "Watch with kids"),
                row("film", "other", "x", "Watch with kids"),
            ]
        );
        assert_eq!(s.user_tag_names("ada").await.unwrap(), ["cosy", "Watch with kids"]);
        assert!(s.user_tags("bo").await.unwrap().is_empty());
        assert!(s.user_tag_names("bo").await.unwrap().is_empty());
        // Nothing to keep it by.
        assert!(!s.put_user_tag("ada", "game", &ids(&[("x", " ")]), "mine").await.unwrap());
    }

    #[tokio::test]
    async fn a_tag_comes_off_by_any_of_the_items_ids() {
        let s = Store::in_memory().await.unwrap();
        s.put_user_tag("ada", "film", &ids(&[("filmref", "7"), ("other", "x")]), "noir").await.unwrap();
        s.put_user_tag("bo", "film", &ids(&[("filmref", "7")]), "noir").await.unwrap();
        s.delete_user_tag("ada", "film", &ids(&[("FILMREF", "7"), ("other", "x"), ("new", "1")]), "NOIR")
            .await
            .unwrap();
        assert!(s.user_tags("ada").await.unwrap().is_empty());
        assert_eq!(s.user_tag_names("bo").await.unwrap(), ["noir"], "another user's stays");
    }
}
