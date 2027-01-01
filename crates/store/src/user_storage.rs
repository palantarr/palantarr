//! Storage of users' own, which copies of what's theirs are kept in: how
//! it's reached (sealed: nothing here opens it), when, and how it went.

use chrono::Utc;
use sqlx::FromRow;

use crate::{Result, Store};

/// One a user linked.
#[derive(Clone, Debug, PartialEq, Eq, FromRow)]
pub struct UserStorage {
    pub owner: String,
    pub id: String,
    /// The plugin that reaches it.
    pub plugin: String,
    pub link: String,
    pub options: String,
    pub state: String,
}

impl Store {
    /// Every one, for the server to keep copies in.
    pub async fn all_storage(&self) -> Result<Vec<UserStorage>> {
        Ok(sqlx::query_as("SELECT * FROM user_storage ORDER BY owner, created_at, id").fetch_all(&self.read).await?)
    }

    /// `owner`'s, the first linked first.
    pub async fn storage_of(&self, owner: &str) -> Result<Vec<UserStorage>> {
        Ok(sqlx::query_as("SELECT * FROM user_storage WHERE owner = ? ORDER BY created_at, id")
            .bind(owner)
            .fetch_all(&self.read)
            .await?)
    }

    pub async fn add_storage(&self, one: &UserStorage) -> Result<()> {
        sqlx::query(
            "INSERT INTO user_storage (owner, id, plugin, link, options, state, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&one.owner)
        .bind(&one.id)
        .bind(&one.plugin)
        .bind(&one.link)
        .bind(&one.options)
        .bind(&one.state)
        .bind(Utc::now())
        .execute(&self.write)
        .await?;
        Ok(())
    }

    /// Keeps another `link` in place of `was`. `false`: it isn't that any
    /// more (changed, or unlinked), and stays as it is.
    pub async fn relink_storage(&self, owner: &str, id: &str, was: &str, link: &str) -> Result<bool> {
        let query = sqlx::query("UPDATE user_storage SET link = ? WHERE owner = ? AND id = ? AND link = ?");
        let done = query.bind(link).bind(owner).bind(id).bind(was).execute(&self.write).await?;
        Ok(done.rows_affected() > 0)
    }

    pub async fn set_storage_options(&self, owner: &str, id: &str, options: &str) -> Result<()> {
        let query = sqlx::query("UPDATE user_storage SET options = ? WHERE owner = ? AND id = ?");
        query.bind(options).bind(owner).bind(id).execute(&self.write).await?;
        Ok(())
    }

    /// Says how it went: of one unlinked since, nothing.
    pub async fn set_storage_state(&self, owner: &str, id: &str, state: &str) -> Result<()> {
        let query = sqlx::query("UPDATE user_storage SET state = ? WHERE owner = ? AND id = ?");
        query.bind(state).bind(owner).bind(id).execute(&self.write).await?;
        Ok(())
    }

    /// `false`: there's no such one.
    pub async fn remove_storage(&self, owner: &str, id: &str) -> Result<bool> {
        let query = sqlx::query("DELETE FROM user_storage WHERE owner = ? AND id = ?");
        Ok(query.bind(owner).bind(id).execute(&self.write).await?.rows_affected() > 0)
    }

    /// Text that's another once something the server keeps of `owner`'s
    /// changed: their settings, documents or tags. What a plugin holds of
    /// them in its own store isn't seen.
    pub async fn changed_mark(&self, owner: &str) -> Result<String> {
        let (mark,): (String,) = sqlx::query_as(
            "SELECT (SELECT COALESCE(MAX(seq), 0) FROM plugin_data_changes WHERE owner = ?1)
                 || ' ' || (SELECT COALESCE(MAX(updated_at), '') FROM user_settings WHERE owner = ?1)
                 || ' ' || (SELECT COUNT(*) || ' ' || COALESCE(MAX(created_at), '') FROM user_tags WHERE owner = ?1)",
        )
        .bind(owner)
        .fetch_one(&self.read)
        .await?;
        Ok(mark)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::json;

    use super::*;
    use crate::plugin_data::Scope;

    fn one(owner: &str, id: &str) -> UserStorage {
        let text = |t: &str| t.to_owned();
        UserStorage {
            owner: text(owner),
            id: text(id),
            plugin: text("shelf"),
            link: text("sealed"),
            options: text("{}"),
            state: text("{}"),
        }
    }

    #[tokio::test]
    async fn one_is_its_users_and_what_comes_late_of_it_brings_none_back() {
        let s = Store::in_memory().await.unwrap();
        s.add_storage(&one("ada", "a")).await.unwrap();
        s.add_storage(&one("bo", "a")).await.unwrap();
        assert!(s.relink_storage("ada", "a", "sealed", "renewed").await.unwrap());
        assert!(!s.relink_storage("ada", "a", "sealed", "older").await.unwrap(), "changed since");
        s.set_storage_state("ada", "a", "went").await.unwrap();
        s.set_storage_options("ada", "a", "when").await.unwrap();
        let changed =
            UserStorage { link: "renewed".into(), state: "went".into(), options: "when".into(), ..one("ada", "a") };
        assert_eq!(s.storage_of("ada").await.unwrap(), std::slice::from_ref(&changed));
        assert_eq!(s.all_storage().await.unwrap(), [changed, one("bo", "a")]);

        assert!(s.remove_storage("ada", "a").await.unwrap() && !s.remove_storage("ada", "a").await.unwrap());
        s.set_storage_state("ada", "a", "went").await.unwrap();
        assert!(!s.relink_storage("ada", "a", "renewed", "late").await.unwrap());
        assert_eq!(s.all_storage().await.unwrap(), [one("bo", "a")]);
    }

    #[tokio::test]
    async fn the_mark_is_another_once_something_of_the_users_changed() {
        let s = Store::in_memory().await.unwrap();
        let mut last = s.changed_mark("ada").await.unwrap();
        let mut moved = async |s: &Store| {
            let now = s.changed_mark("ada").await.unwrap();
            std::mem::replace(&mut last, now.clone()) != now
        };
        let put = async |owner: &str| {
            let scope = Scope { plugin: "notes", owner };
            s.put_doc(scope, "n", "a", &json!({}), None).await.unwrap().unwrap();
        };
        put("bo").await;
        assert!(!moved(&s).await, "another's");
        put("ada").await;
        assert!(moved(&s).await);
        s.delete_doc(Scope { plugin: "notes", owner: "ada" }, "n", "a", None).await.unwrap().unwrap();
        assert!(moved(&s).await);
        let ids = BTreeMap::from([("x".to_owned(), "1".to_owned())]);
        s.put_user_tag("ada", "game", &ids, "liked").await.unwrap();
        assert!(moved(&s).await);
        s.delete_user_tag("ada", "game", &ids, "liked").await.unwrap();
        assert!(moved(&s).await);
        assert!(!moved(&s).await);
    }
}
