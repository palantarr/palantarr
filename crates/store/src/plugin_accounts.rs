//! Whose each plugin's upstream account is, as an admin says: none kept,
//! it's nobody's.

use std::collections::HashMap;

use chrono::Utc;

use crate::{Result, Store};

impl Store {
    /// The user each plugin's account is, by plugin.
    pub async fn plugin_accounts(&self) -> Result<HashMap<String, String>> {
        let all: Vec<(String, String)> =
            sqlx::query_as("SELECT plugin, user FROM plugin_accounts").fetch_all(&self.read).await?;
        Ok(all.into_iter().collect())
    }

    /// Says `plugin`'s account is `user`'s, or nobody's.
    pub async fn set_plugin_account(&self, plugin: &str, user: Option<&str>) -> Result<()> {
        let query = match user {
            Some(user) => sqlx::query(
                "INSERT INTO plugin_accounts (plugin, user, updated_at) VALUES (?, ?, ?)
                 ON CONFLICT (plugin) DO UPDATE SET user = excluded.user, updated_at = excluded.updated_at",
            )
            .bind(plugin)
            .bind(user)
            .bind(Utc::now()),
            None => sqlx::query("DELETE FROM plugin_accounts WHERE plugin = ?").bind(plugin),
        };
        query.execute(&self.write).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn an_account_is_one_users_until_it_is_anothers_or_nobodys() {
        let s = Store::in_memory().await.unwrap();
        assert!(s.plugin_accounts().await.unwrap().is_empty());
        s.set_plugin_account("acme", Some("ada")).await.unwrap();
        s.set_plugin_account("acme", Some("bo")).await.unwrap();
        s.set_plugin_account("other", Some("ada")).await.unwrap();
        let all = s.plugin_accounts().await.unwrap();
        assert_eq!((all["acme"].as_str(), all["other"].as_str()), ("bo", "ada"));
        s.set_plugin_account("acme", None).await.unwrap();
        assert!(!s.plugin_accounts().await.unwrap().contains_key("acme"));
    }
}
