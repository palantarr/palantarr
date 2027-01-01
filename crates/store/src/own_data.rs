//! All that's a user's, for them to take away: which tables hold it, and
//! their documents a plugin at a time.

use futures::TryStreamExt as _;
use sqlx::FromRow;

use crate::{Result, Store, page::Page, sync::Change};

/// Whether a table holds what a user may take away with them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whose {
    /// Theirs: in the archive, and where.
    Theirs(&'static str),
    /// Not theirs, and why.
    NotTheirs(&'static str),
}

use Whose::{NotTheirs, Theirs};

/// Every table of the schema. One added is said here, or the tests fail:
/// what's a user's is never left out of their archive unnoticed.
pub const TABLES: &[(&str, Whose)] = &[
    ("user_settings", Theirs("settings.json")),
    ("plugin_data", Theirs("documents/, places.json; what a plugin holds of them itself, records/")),
    ("user_files", Theirs("files/")),
    ("user_tags", Theirs("tags.json")),
    ("user_storage", NotTheirs("how to reach storage of theirs, a secret: linked again where they go")),
    ("users", NotTheirs("who they are to this server, and the group an admin put them in")),
    ("expected_users", NotTheirs("an admin's list of who may come")),
    ("groups", NotTheirs("the groups and what each may do, an admin's")),
    ("instance_settings", NotTheirs("the instance's settings")),
    ("plugin_settings", NotTheirs("the instance's settings of its plugins, secrets among them")),
    ("plugin_settings_version", NotTheirs("counts changes to the plugins' settings")),
    ("plugin_data_versions", NotTheirs("which version of a plugin wrote what it keeps")),
    ("plugin_accounts", NotTheirs("whose the account a plugin is signed in to is, an admin's choice")),
    ("plugin_data_changes", NotTheirs("the order documents changed in: each one's time is with it in documents/")),
    ("sync_cursors", NotTheirs("how far a device got following its server")),
    ("sync_bases", NotTheirs("what a device and its server last had alike")),
    ("store_runs", NotTheirs("when this server's data began")),
    ("user_bytes", NotTheirs("what theirs takes, added up")),
    ("user_file_bytes", NotTheirs("the bytes of files/ while they're in a backup")),
    ("known_plugins", NotTheirs("the plugins here")),
    ("doctor_checks", NotTheirs("the plugins' checks")),
    ("plugin_trust", NotTheirs("which plugins an admin trusts")),
    ("hosted_plugins", NotTheirs("the plugins here")),
    ("pod_plugins", NotTheirs("the plugins here")),
    ("plugin_capability_grants", NotTheirs("what an admin lets plugins do")),
    ("scheduled_job_leases", NotTheirs("which server runs a job; its owner is a server")),
    ("scheduled_job_runs", NotTheirs("how jobs went")),
];

/// What a collection of a plugin's documents of a user comes to.
#[derive(Clone, Debug, PartialEq, Eq, FromRow)]
pub struct Held {
    pub plugin: String,
    pub collection: String,
    pub documents: i64,
    pub bytes: i64,
}

impl Store {
    /// The collections with documents of `owner`'s, and what those come to: all
    /// but the server's own, in a collection no plugin can name.
    pub async fn held_of(&self, owner: &str) -> Result<Vec<Held>> {
        Ok(sqlx::query_as(
            "SELECT plugin, collection, COUNT(*) AS documents, SUM(octet_length(value)) AS bytes FROM plugin_data
              WHERE owner = ? AND owner <> '' AND collection NOT LIKE '@%' GROUP BY plugin, collection
              ORDER BY plugin, collection",
        )
        .bind(owner)
        .fetch_all(&self.read)
        .await?)
    }

    /// A page of `owner`'s documents of `plugin` after the change `since`, in
    /// the order they changed: with the server's own.
    pub async fn documents_of(&self, owner: &str, plugin: &str, since: i64, limit: u32) -> Result<Page<Change>> {
        let rows = sqlx::query_as(
            "SELECT c.seq, c.plugin, c.collection, c.key, d.version, d.updated_at AS written_at, d.value AS body
               FROM plugin_data_changes c JOIN plugin_data d
                 ON d.plugin = c.plugin AND d.owner = c.owner AND d.collection = c.collection AND d.key = c.key
              WHERE c.owner = ? AND c.owner <> '' AND c.plugin = ? AND c.seq > ? ORDER BY c.seq LIMIT ?",
        )
        .bind(owner)
        .bind(plugin)
        .bind(since)
        .bind(i64::from(limit) + 1)
        .fetch(&self.read);
        Page::of(rows.err_into(), limit, Change::long).await
    }

    /// How many bytes `owner`'s files are, every plugin's, and how many.
    pub async fn files_of(&self, owner: &str) -> Result<(i64, i64)> {
        Ok(sqlx::query_as("SELECT COUNT(*), COALESCE(SUM(size), 0) FROM user_files WHERE owner = ? AND owner <> ''")
            .bind(owner)
            .fetch_one(&self.read)
            .await?)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use palantarr_sdk::{DocQuery, UserFile};
    use serde_json::json;

    use super::*;
    use crate::{
        StoreError,
        page::PAGE_BYTES,
        plugin_data::Scope,
        user_files::{FileLimits, Refused, digest_of},
    };

    /// Fails for a table added to the schema and not to [`TABLES`]: say
    /// where it is in a user's archive (and put it there), or why it isn't
    /// theirs.
    #[tokio::test]
    async fn every_table_is_the_users_and_in_their_archive_or_says_why_not() {
        let s = Store::in_memory().await.unwrap();
        let tables: Vec<(String,)> = sqlx::query_as(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' AND name NOT LIKE '\\_%' ESCAPE '\\'",
        )
        .fetch_all(&s.read)
        .await
        .unwrap();
        let there: BTreeSet<&str> = tables.iter().map(|(t,)| t.as_str()).collect();
        let said: BTreeSet<&str> = TABLES.iter().map(|(t, _)| *t).collect();
        assert_eq!(there, said);
        assert_eq!(said.len(), TABLES.len(), "each once");
        // One keyed by a user is theirs, or its reason was written for that.
        for (table, whose) in TABLES {
            let owned: Vec<(String,)> = sqlx::query_as("SELECT name FROM pragma_table_info(?) WHERE name = 'owner'")
                .bind(table)
                .fetch_all(&s.read)
                .await
                .unwrap();
            let known = [
                "user_storage",
                "user_bytes",
                "plugin_data_changes",
                "sync_cursors",
                "sync_bases",
                "scheduled_job_leases",
            ];
            let theirs = matches!(whose, Theirs(_));
            assert!(owned.is_empty() || theirs || known.contains(table), "{table} has an owner, and isn't theirs?");
        }
    }

    #[tokio::test]
    async fn a_users_documents_are_theirs_alone_a_plugin_at_a_time() {
        let s = Store::in_memory().await.unwrap();
        let put = async |plugin, owner, collection, key| {
            s.put_doc(Scope { plugin, owner }, collection, key, &json!({ "of": owner }), None).await.unwrap().unwrap();
        };
        put("notes", "ada", "n", "a").await;
        put("notes", "ada", "n", "b").await;
        put("notes", "ada", "@places", "p").await;
        put("notes", "", "n", "own").await;
        put("notes", "bo", "n", "a").await;
        put("saves", "ada", "s", "a").await;
        s.delete_doc(Scope { plugin: "notes", owner: "ada" }, "n", "a", None).await.unwrap().unwrap();
        let held: Vec<_> =
            s.held_of("ada").await.unwrap().into_iter().map(|h| (h.plugin, h.collection, h.documents)).collect();
        assert_eq!(held, [("notes".to_owned(), "n".to_owned(), 1), ("saves".to_owned(), "s".to_owned(), 1)]);
        let docs = s.documents_of("ada", "notes", 0, 10).await.unwrap();
        assert_eq!(docs.iter().map(|d| d.key.as_str()).collect::<Vec<_>>(), ["b", "p"]);
        assert!(s.documents_of("ada", "notes", docs[1].seq, 10).await.unwrap().is_empty());
        assert!(
            s.held_of("").await.unwrap().is_empty() && s.documents_of("", "notes", 0, 10).await.unwrap().is_empty()
        );
    }

    /// What `ada`'s things that are read together come to.
    async fn listed(s: &Store) -> i64 {
        sqlx::query_scalar("SELECT listed FROM user_bytes WHERE owner = 'ada'").fetch_one(&s.read).await.unwrap()
    }

    #[tokio::test]
    async fn what_is_read_together_is_held_to_a_limit_and_gives_its_room_back() {
        let limits = FileLimits { listed: 5_000, ..FileLimits::default() };
        let s = Store::in_memory().await.unwrap().limiting_files(limits);
        let ada = Scope { plugin: "notes", owner: "ada" };
        let too_many = |e: StoreError| assert!(matches!(e, StoreError::NoRoom(Refused::TooMany)), "{e}");
        let ids = |n: usize| [("ref".to_owned(), n.to_string())].into();

        let mut n = 0;
        while s.put_doc(ada, "@places", &n.to_string(), &json!({ "at": n }), None).await.is_ok() {
            n += 1;
        }
        assert!((5..40).contains(&n), "{n} places");
        too_many(s.put_user_tag("ada", "game", &ids(1), "cosy").await.unwrap_err());
        too_many(s.put_doc(ada, "another", "a", &json!(1), None).await.unwrap_err());
        let file = UserFile { sha256: digest_of(b"x"), size: 1 };
        assert_eq!(s.add_to_user_file(ada, &file, 0, b"x".to_vec()).await.unwrap(), Err(Refused::TooMany));
        let bo = Scope { owner: "bo", ..ada };
        s.put_doc(bo, "another", "a", &json!(1), None).await.unwrap().unwrap();

        // Written over by less, then gone: room again, to the byte.
        s.put_doc(ada, "@places", "0", &json!({}), None).await.unwrap().unwrap();
        for k in 0..n {
            s.delete_doc(ada, "@places", &k.to_string(), None).await.unwrap().unwrap();
        }
        assert_eq!(listed(&s).await, 0);
        assert!(s.put_user_tag("ada", "game", &ids(1), "cosy").await.unwrap());
        s.put_doc(ada, "another", "a", &json!(1), None).await.unwrap().unwrap();
        s.put_doc(ada, "another", "b", &json!(1), None).await.unwrap().unwrap();
        assert!(s.add_to_user_file(ada, &file, 0, b"x".to_vec()).await.unwrap().unwrap().held);
        s.delete_user_tag("ada", "game", &ids(1), "cosy").await.unwrap();
        s.delete_doc(ada, "another", "a", None).await.unwrap().unwrap();
        assert_eq!(listed(&s).await, 1_500, "a collection there's one thing in still, and a file");
        s.delete_doc(ada, "another", "b", None).await.unwrap().unwrap();
        assert_eq!(listed(&s).await, 500);
    }

    #[tokio::test]
    async fn a_page_is_held_to_its_bytes_and_says_there_are_more() {
        let s = Store::in_memory().await.unwrap();
        let ada = Scope { plugin: "notes", owner: "ada" };
        let long = json!({ "t": "x".repeat(PAGE_BYTES / 3) });
        for k in ["a", "b", "c", "d"] {
            s.put_doc(ada, "notes", k, &long, None).await.unwrap().unwrap();
        }
        let changes = s.changes_since("ada", 0, 100).await.unwrap();
        assert_eq!((changes.len(), changes.more), (2, true));
        let rest = s.changes_since("ada", changes[1].seq, 100).await.unwrap();
        assert_eq!((rest.len(), rest.more), (2, false), "to the end, no more");
        assert!(s.changes_since("ada", 0, 1).await.unwrap().more, "and to how many are asked for");
        assert_eq!(s.documents_of("ada", "notes", 0, 100).await.unwrap().len(), 2);
        let list = s.docs(ada, "notes", "", None, 100).await.unwrap();
        assert_eq!((list.len(), list.more), (2, true));
        let (found, total) = s.query_docs(ada, "notes", &DocQuery::default()).await.unwrap();
        assert_eq!((found.len(), total), (2, 4));
        let fields = DocQuery { fields: vec!["n".into()], ..DocQuery::default() };
        assert_eq!(s.query_docs(ada, "notes", &fields).await.unwrap().0.len(), 4, "as large as what's answered");
        let mut every = vec![];
        s.each_standing("ada", "notes", |c| every.push(c.key)).await.unwrap();
        assert_eq!(every, ["a", "b", "c", "d"]);
    }
}
