//! What a server following another moves: each user's documents as they
//! changed (`plugin_data_changes`, kept by triggers), as stored text never
//! read; on the follower, how far it got and which versions were last in
//! step on both sides; and each user's settings, merged by top-level key,
//! the one written last winning (never read deeper than its keys).

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use futures::TryStreamExt as _;
use serde_json::Value;
use sqlx::FromRow;

use crate::{Result, Settings, Store, page::Page, plugin_data::Scope};

/// When each of a user's top-level settings was last written, or removed.
pub type Stamps = BTreeMap<String, DateTime<Utc>>;

/// The last change to one of a user's documents.
#[derive(Clone, Debug, PartialEq, Eq, FromRow)]
pub struct Change {
    /// Where it is in the order changes were made.
    pub seq: i64,
    pub plugin: String,
    pub collection: String,
    pub key: String,
    /// Its version now; for a deletion, one more than its last.
    pub version: i64,
    pub written_at: DateTime<Utc>,
    /// The document as stored; none, deleted.
    pub body: Option<String>,
}

impl Change {
    /// About the bytes it takes.
    pub(crate) fn long(&self) -> usize {
        self.key.len() + self.body.as_ref().map_or(0, String::len)
    }
}

/// How far a follower got with one user's changes: the other server's
/// (`pulled`) and its own (`pushed`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cursor {
    pub pulled: i64,
    pub pushed: i64,
    /// The other server's `seq` of the last change sent it
    /// ([`Store::sync_seen_at`]).
    pub sent: i64,
    /// While everything is pulled again: see [`Store::set_sync_runs`].
    pub common: Option<i64>,
}

/// A document's versions last in step: here, and on the server followed.
/// `local` 0: changed here since, to send over `remote`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Base {
    pub local: i64,
    pub remote: i64,
}

/// A follower's view of one document: which server, and whose it is here.
#[derive(Clone, Copy, Debug)]
pub struct Followed<'a> {
    pub server: &'a str,
    pub scope: Scope<'a>,
    pub collection: &'a str,
    pub key: &'a str,
}

/// Documents of a collection read at a time.
const STANDING_AT_ONCE: u32 = 500;
const CHANGES: &str = "SELECT c.seq, c.plugin, c.collection, c.key, c.version, c.changed_at AS written_at,
        CASE WHEN c.deleted THEN NULL ELSE d.value END AS body
     FROM plugin_data_changes c
     LEFT JOIN plugin_data d
       ON d.plugin = c.plugin AND d.owner = c.owner AND d.collection = c.collection AND d.key = c.key";

impl Store {
    /// A user's settings, with when each top-level key was last written
    /// (or removed): empty, none saved.
    pub async fn stamped_settings(&self, owner: &str) -> Result<(Settings, Stamps)> {
        let row: Option<(String, String)> =
            sqlx::query_as("SELECT settings, written_at FROM user_settings WHERE owner = ?")
                .bind(owner)
                .fetch_optional(&self.read)
                .await?;
        Ok(match row {
            Some((settings, stamps)) => (serde_json::from_str(&settings)?, serde_json::from_str(&stamps)?),
            None => (Settings::new(), Stamps::new()),
        })
    }

    /// Another copy of a user's settings (`theirs`, each key `stamps`
    /// said) into theirs here, each top-level key the one written last
    /// ([`newest`]): the settings then, their stamps, and the keys taken.
    /// Nothing to take, nothing is written.
    pub async fn merge_settings(
        &self,
        owner: &str,
        theirs: &Settings,
        stamps: &Stamps,
    ) -> Result<(Settings, Stamps, usize)> {
        let (mut settings, mut ours) = self.stamped_settings(owner).await?;
        if newest(&mut settings, &mut ours, theirs, stamps) == 0 {
            return Ok((settings, ours, 0));
        }
        self.update_stamped(owner, |settings, ours| newest(settings, ours, theirs, stamps)).await
    }

    /// A page of `owner`'s changes after `since`, in order.
    pub async fn changes_since(&self, owner: &str, since: i64, limit: u32) -> Result<Page<Change>> {
        let sql = format!("{CHANGES} WHERE c.owner = ? AND c.seq > ? ORDER BY c.seq LIMIT ?");
        let rows = sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(owner)
            .bind(since)
            .bind(i64::from(limit) + 1)
            .fetch(&self.read);
        Page::of(rows.err_into(), limit, Change::long).await
    }

    /// Gives `each` of `owner`'s documents in `collection`, every plugin's,
    /// as they are: a page is held at a time.
    pub async fn each_standing(&self, owner: &str, collection: &str, mut each: impl FnMut(Change)) -> Result<()> {
        let sql = format!(
            "{CHANGES} WHERE c.owner = ? AND c.seq > ? AND c.collection = ? AND NOT c.deleted ORDER BY c.seq LIMIT ?"
        );
        let mut since = 0;
        loop {
            let rows = sqlx::query_as(sqlx::AssertSqlSafe(sql.clone()))
                .bind(owner)
                .bind(since)
                .bind(collection)
                .bind(i64::from(STANDING_AT_ONCE) + 1)
                .fetch(&self.read);
            let page = Page::of(rows.err_into(), STANDING_AT_ONCE, Change::long).await?;
            let more = page.more;
            for c in page {
                since = c.seq;
                each(c);
            }
            if !more {
                return Ok(());
            }
        }
    }

    /// The last change to one document of a user's: none, never written.
    pub async fn last_change(&self, s: Scope<'_>, collection: &str, key: &str) -> Result<Option<Change>> {
        let sql = format!("{CHANGES} WHERE c.plugin = ? AND c.owner = ? AND c.collection = ? AND c.key = ?");
        Ok(sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(s.plugin)
            .bind(s.owner)
            .bind(collection)
            .bind(key)
            .fetch_optional(&self.read)
            .await?)
    }

    /// How far following `server` got for `owner`: nowhere yet, both 0.
    pub async fn sync_cursor(&self, server: &str, owner: &str) -> Result<Cursor> {
        let row: Option<(i64, i64, i64, Option<i64>)> =
            sqlx::query_as("SELECT pulled, pushed, sent, common FROM sync_cursors WHERE server = ? AND owner = ?")
                .bind(server)
                .bind(owner)
                .fetch_optional(&self.read)
                .await?;
        Ok(row.map(|(pulled, pushed, sent, common)| Cursor { pulled, pushed, sent, common }).unwrap_or_default())
    }

    /// Keeps where `c` got to, pulling and pushing.
    pub async fn set_sync_cursor(&self, server: &str, owner: &str, c: Cursor) -> Result<()> {
        sqlx::query(
            "INSERT INTO sync_cursors (server, owner, pulled, pushed) VALUES (?, ?, ?, ?)
             ON CONFLICT (server, owner) DO UPDATE SET pulled = excluded.pulled, pushed = excluded.pushed",
        )
        .bind(server)
        .bind(owner)
        .bind(c.pulled)
        .bind(c.pushed)
        .execute(&self.write)
        .await?;
        Ok(())
    }

    /// The versions of a document last in step: none, never.
    pub async fn sync_base(&self, f: Followed<'_>) -> Result<Option<Base>> {
        let row: Option<(i64, i64)> = self.sync_base_row("local_version, remote_version", f).await?;
        Ok(row.map(|(local, remote)| Base { local, remote }))
    }

    /// `columns` of what's kept of a document in step.
    pub(crate) async fn sync_base_row<T>(&self, columns: &'static str, f: Followed<'_>) -> Result<Option<T>>
    where
        T: for<'r> sqlx::FromRow<'r, sqlx::sqlite::SqliteRow> + Send + Unpin,
    {
        let sql = format!(
            "SELECT {columns} FROM sync_bases
             WHERE server = ? AND plugin = ? AND owner = ? AND collection = ? AND key = ?"
        );
        Ok(sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(f.server)
            .bind(f.scope.plugin)
            .bind(f.scope.owner)
            .bind(f.collection)
            .bind(f.key)
            .fetch_optional(&self.read)
            .await?)
    }

    /// Records the versions now in step; none, the document is gone from both.
    pub async fn set_sync_base(&self, f: Followed<'_>, base: Option<Base>) -> Result<()> {
        let Some(b) = base else {
            sqlx::query(
                "DELETE FROM sync_bases WHERE server = ? AND plugin = ? AND owner = ? AND collection = ? AND key = ?",
            )
            .bind(f.server)
            .bind(f.scope.plugin)
            .bind(f.scope.owner)
            .bind(f.collection)
            .bind(f.key)
            .execute(&self.write)
            .await?;
            return Ok(());
        };
        sqlx::query(
            "INSERT INTO sync_bases (server, plugin, owner, collection, key, local_version, remote_version)
             VALUES (?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (server, plugin, owner, collection, key) DO UPDATE SET
                local_version = excluded.local_version, remote_version = excluded.remote_version,
                remote_seq = NULL, unmet = 0",
        )
        .bind(f.server)
        .bind(f.scope.plugin)
        .bind(f.scope.owner)
        .bind(f.collection)
        .bind(f.key)
        .bind(b.local)
        .bind(b.remote)
        .execute(&self.write)
        .await?;
        Ok(())
    }
}

/// Stamps `now` each top-level key of `after` that isn't as it was `before`,
/// or is gone.
pub(crate) fn stamp_changes(before: &Settings, after: &Settings, stamps: &mut Stamps, now: DateTime<Utc>) {
    for key in before.keys().chain(after.keys()) {
        if before.get(key) != after.get(key) {
            stamps.insert(key.clone(), now);
        }
    }
}

/// Takes each top-level key of `theirs` written after ours (by `stamps`
/// against `ours`): its value, or its removal. Written at the same time,
/// the greater as JSON text wins, so both sides settle alike. The keys
/// taken (their value, or only when it was written).
fn newest(settings: &mut Settings, ours: &mut Stamps, theirs: &Settings, stamps: &Stamps) -> usize {
    let text = |v: Option<&Value>| v.map(Value::to_string);
    let mut taken = 0;
    for (key, at) in stamps {
        let (mine, other) = (settings.get(key), theirs.get(key));
        let wins = match ours.get(key) {
            None => true,
            Some(when) => at > when || (at == when && text(other) > text(mine)),
        };
        if !wins || (mine == other && ours.get(key) == Some(at)) {
            continue;
        }
        taken += 1;
        match other {
            Some(v) => settings.insert(key.clone(), v.clone()),
            None => settings.remove(key),
        };
        ours.insert(key.clone(), *at);
    }
    taken
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::test_support::obj;

    const ADA: Scope = Scope { plugin: "notes", owner: "ada@example.com" };

    fn keys(changes: &[Change]) -> Vec<(&str, i64, bool)> {
        changes.iter().map(|c| (c.key.as_str(), c.version, c.body.is_none())).collect()
    }

    #[tokio::test]
    async fn a_users_changes_are_listed_in_order_deletions_too() {
        let s = Store::in_memory().await.unwrap();
        s.put_doc(ADA, "n", "a", &json!(1), None).await.unwrap().unwrap();
        s.put_doc(ADA, "n", "b", &json!(2), None).await.unwrap().unwrap();
        s.put_doc(ADA, "n", "a", &json!(3), None).await.unwrap().unwrap();
        s.delete_doc(ADA, "n", "b", None).await.unwrap().unwrap();
        // A plugin's own data, and another user's, aren't ada's.
        s.put_doc(Scope { owner: "", ..ADA }, "n", "own", &json!(0), None).await.unwrap().unwrap();
        s.put_doc(Scope { owner: "bo@example.com", ..ADA }, "n", "c", &json!(0), None).await.unwrap().unwrap();
        let all = s.changes_since(ADA.owner, 0, 10).await.unwrap();
        assert_eq!(keys(&all), [("a", 2, false), ("b", 2, true)], "the last change to each, in order");
        assert_eq!(all[0].body.as_deref(), Some("3"));
        let after = s.changes_since(ADA.owner, all[0].seq, 10).await.unwrap();
        assert_eq!(keys(&after), [("b", 2, true)]);
        assert!(s.changes_since("", 0, 10).await.unwrap().is_empty(), "a plugin's own never moves");
    }

    #[tokio::test]
    async fn a_document_written_again_after_a_deletion_goes_on_from_its_version() {
        let s = Store::in_memory().await.unwrap();
        s.put_doc(ADA, "n", "a", &json!(1), None).await.unwrap().unwrap();
        s.delete_doc(ADA, "n", "a", None).await.unwrap().unwrap();
        assert_eq!(s.last_change(ADA, "n", "a").await.unwrap().unwrap().version, 2);
        assert_eq!(s.put_doc(ADA, "n", "a", &json!(2), Some(0)).await.unwrap(), Ok(3));
    }

    #[tokio::test]
    async fn stored_text_is_kept_as_it_came() {
        let s = Store::in_memory().await.unwrap();
        let at = DateTime::parse_from_rfc3339("2026-01-02T03:04:05.678Z").unwrap().to_utc();
        assert_eq!(s.put_text(ADA, "n", "raw", "not { json", at, Some(0)).await.unwrap(), Ok(1));
        let c = s.last_change(ADA, "n", "raw").await.unwrap().unwrap();
        assert_eq!((c.body.as_deref(), c.written_at), (Some("not { json"), at));
        assert_eq!(
            s.put_text(ADA, "n", "raw", "x", at, Some(7)).await.unwrap(),
            Err(crate::plugin_data::Conflict { current: Some(1) })
        );
    }

    fn stamps(pairs: &[(&str, &str)]) -> Stamps {
        pairs.iter().map(|(k, at)| ((*k).to_owned(), DateTime::parse_from_rfc3339(at).unwrap().to_utc())).collect()
    }

    #[tokio::test]
    async fn a_settings_key_is_stamped_when_it_changes_and_only_then() {
        let s = Store::in_memory().await.unwrap();
        s.patch_settings("ada", &obj(json!({ "theme": "dark", "order": [1] }))).await.unwrap();
        let (_, first) = s.stamped_settings("ada").await.unwrap();
        assert_eq!(first.keys().collect::<Vec<_>>(), ["order", "theme"]);
        // The whole document again, one key changed and one removed.
        s.put_settings("ada", &obj(json!({ "theme": "light" }))).await.unwrap();
        let (settings, then) = s.stamped_settings("ada").await.unwrap();
        assert_eq!(settings, obj(json!({ "theme": "light" })));
        assert!(then["theme"] > first["theme"] && then["order"] > first["order"], "changed, and removed");
        s.put_settings("ada", &obj(json!({ "theme": "light" }))).await.unwrap();
        assert_eq!(s.stamped_settings("ada").await.unwrap().1, then, "the same again changes nothing");
    }

    #[tokio::test]
    async fn settings_merge_newest_per_top_level_key() {
        let s = Store::in_memory().await.unwrap();
        let ours = obj(json!({ "a": "ours", "b": "ours", "c": "ours", "tie": "x" }));
        let at = |t: &str| format!("2026-12-15T10:00:0{t}Z");
        let ours_at = stamps(&[("a", &at("1")), ("b", &at("5")), ("c", &at("1")), ("tie", &at("3"))]);
        assert_eq!(s.merge_settings("ada", &ours, &ours_at).await.unwrap().2, 4, "all new here");
        let theirs = obj(json!({ "a": "theirs", "b": "theirs", "d": "theirs", "tie": "y" }));
        // `c` removed there, later; `tie` written at the same time: the greater wins, on both sides.
        let theirs_at =
            stamps(&[("a", &at("2")), ("b", &at("4")), ("c", &at("2")), ("d", &at("1")), ("tie", &at("3"))]);
        let (merged, merged_at, taken) = s.merge_settings("ada", &theirs, &theirs_at).await.unwrap();
        assert_eq!(merged, obj(json!({ "a": "theirs", "b": "ours", "d": "theirs", "tie": "y" })));
        assert_eq!(taken, 4);
        assert_eq!(merged_at["c"], theirs_at["c"], "a removal is kept as when");
        assert_eq!(s.merge_settings("ada", &merged, &merged_at).await.unwrap().2, 0, "in step");
        let none = Store::in_memory().await.unwrap();
        assert_eq!(none.merge_settings("bo", &Settings::new(), &Stamps::new()).await.unwrap().2, 0);
        assert!(none.owners().await.unwrap().is_empty(), "nothing taken, nothing written");
    }

    #[tokio::test]
    async fn a_followers_cursor_and_bases_are_per_server_and_user() {
        let s = Store::in_memory().await.unwrap();
        assert_eq!(s.sync_cursor("https://a", "default").await.unwrap(), Cursor::default());
        s.set_sync_cursor("https://a", "default", Cursor { pulled: 4, pushed: 2, ..Cursor::default() }).await.unwrap();
        let got = s.sync_cursor("https://a", "default").await.unwrap();
        assert_eq!((got.pulled, got.pushed), (4, 2));
        assert_eq!(s.sync_cursor("https://b", "default").await.unwrap(), Cursor::default());
        let f = Followed { server: "https://a", scope: ADA, collection: "n", key: "a" };
        assert_eq!(s.sync_base(f).await.unwrap(), None);
        s.set_sync_base(f, Some(Base { local: 1, remote: 5 })).await.unwrap();
        assert_eq!(s.sync_base(f).await.unwrap(), Some(Base { local: 1, remote: 5 }));
        assert_eq!(s.sync_base(Followed { server: "https://b", ..f }).await.unwrap(), None);
        s.set_sync_base(f, None).await.unwrap();
        assert_eq!(s.sync_base(f).await.unwrap(), None);
    }
}
