//! What plugins keep: JSON documents in named collections, each plugin in
//! its own namespace, either its own (`owner` empty) or per user. Every
//! document has a version, counting writes, so a write can require the
//! version it read and refuse to overwrite a change it didn't see.

use std::future::ready;

use chrono::{DateTime, Utc};
use futures::TryStreamExt as _;
use palantarr_sdk::{DocFilter, DocQuery, FilterOp, StoreIndex};
use serde::Serialize;
use serde_json::{Value, value::RawValue};
use sqlx::FromRow;

use crate::{Result, Store, page::Page};

/// Whose data: a plugin's own (`owner` empty), or what it keeps for a user.
#[derive(Clone, Copy, Debug)]
pub struct Scope<'a> {
    pub plugin: &'a str,
    pub owner: &'a str,
}

/// A stored document: its value read, or the text of it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Doc<T = Value> {
    pub key: String,
    pub value: T,
    /// 1 for a new document, and one more on each write.
    pub version: i64,
    pub updated_at: DateTime<Utc>,
}

/// A write that needed another version: what's there now (`None`: nothing).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Conflict {
    pub current: Option<i64>,
}

#[derive(FromRow)]
struct DocRow {
    key: String,
    value: String,
    version: i64,
    updated_at: DateTime<Utc>,
}

impl DocRow {
    fn read<T>(self, value: impl FnOnce(String) -> serde_json::Result<T>) -> Result<Doc<T>> {
        Ok(Doc { key: self.key, value: value(self.value)?, version: self.version, updated_at: self.updated_at })
    }
}

impl Doc<Box<RawValue>> {
    /// About the bytes it takes.
    fn long(&self) -> usize {
        self.key.len() + self.value.get().len()
    }
}

impl Store {
    /// One document, if there is one.
    pub async fn doc(&self, s: Scope<'_>, collection: &str, key: &str) -> Result<Option<Doc>> {
        let row: Option<DocRow> = sqlx::query_as(
            "SELECT key, value, version, updated_at FROM plugin_data
             WHERE plugin = ? AND owner = ? AND collection = ? AND key = ?",
        )
        .bind(s.plugin)
        .bind(s.owner)
        .bind(collection)
        .bind(key)
        .fetch_optional(&self.read)
        .await?;
        row.map(|r| r.read(|text| serde_json::from_str(&text))).transpose()
    }

    /// Writes a document, and returns its new version. With `expect`, only if
    /// it's at that version now (`Some(0)`: only if there's none yet).
    pub async fn put_doc(
        &self,
        s: Scope<'_>,
        collection: &str,
        key: &str,
        value: &Value,
        expect: Option<i64>,
    ) -> Result<std::result::Result<i64, Conflict>> {
        self.put_text(s, collection, key, &serde_json::to_string(value)?, Utc::now(), expect).await
    }

    /// [`Store::put_doc`] with the document as stored text, never read, and
    /// when it was written: what a server following another moves.
    pub async fn put_text(
        &self,
        s: Scope<'_>,
        collection: &str,
        key: &str,
        text: &str,
        written_at: DateTime<Utc>,
        expect: Option<i64>,
    ) -> Result<std::result::Result<i64, Conflict>> {
        // A new document goes on from a deleted one's version.
        const NEW: &str = "INSERT INTO plugin_data (plugin, owner, collection, key, value, version, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, COALESCE((SELECT version + 1 FROM plugin_data_changes
                 WHERE plugin = ?1 AND owner = ?2 AND collection = ?3 AND key = ?4), 1), ?6)";
        let sql = match expect {
            None => format!(
                "{NEW} ON CONFLICT (plugin, owner, collection, key) DO UPDATE SET
                    value = excluded.value, version = plugin_data.version + 1, updated_at = excluded.updated_at
                 RETURNING version"
            ),
            Some(0) => format!("{NEW} ON CONFLICT (plugin, owner, collection, key) DO NOTHING RETURNING version"),
            Some(_) => "UPDATE plugin_data SET value = ?5, version = version + 1, updated_at = ?6
                 WHERE plugin = ?1 AND owner = ?2 AND collection = ?3 AND key = ?4 AND version = ?7
                 RETURNING version"
                .into(),
        };
        let mut query = sqlx::query_as(audited(sql))
            .bind(s.plugin)
            .bind(s.owner)
            .bind(collection)
            .bind(key)
            .bind(text)
            .bind(written_at);
        if let Some(v) = expect.filter(|v| *v > 0) {
            query = query.bind(v);
        }
        let mut tx = self.write.begin().await?;
        let written: Option<(i64,)> = query.fetch_optional(&mut *tx).await?;
        if written.is_some() {
            self.kept_within(&mut tx, s.owner).await?;
        }
        tx.commit().await?;
        match written {
            Some((version,)) => Ok(Ok(version)),
            None => Ok(Err(Conflict { current: self.doc_version(s, collection, key).await? })),
        }
    }

    /// The version of a document, if there is one.
    async fn doc_version(&self, s: Scope<'_>, collection: &str, key: &str) -> Result<Option<i64>> {
        let row: Option<(i64,)> = sqlx::query_as(
            "SELECT version FROM plugin_data WHERE plugin = ? AND owner = ? AND collection = ? AND key = ?",
        )
        .bind(s.plugin)
        .bind(s.owner)
        .bind(collection)
        .bind(key)
        .fetch_optional(&self.read)
        .await?;
        Ok(row.map(|(v,)| v))
    }

    /// Deletes a document. With `expect`, only if it's at that version now.
    /// `Ok(false)`: there was none.
    pub async fn delete_doc(
        &self,
        s: Scope<'_>,
        collection: &str,
        key: &str,
        expect: Option<i64>,
    ) -> Result<std::result::Result<bool, Conflict>> {
        let done = sqlx::query(
            "DELETE FROM plugin_data
             WHERE plugin = ? AND owner = ? AND collection = ? AND key = ? AND version = COALESCE(?, version)",
        )
        .bind(s.plugin)
        .bind(s.owner)
        .bind(collection)
        .bind(key)
        .bind(expect)
        .execute(&self.write)
        .await?;
        if done.rows_affected() > 0 {
            return Ok(Ok(true));
        }
        let current = self.doc_version(s, collection, key).await?;
        Ok(match (expect, current) {
            (_, None) => Ok(false),
            (_, Some(_)) => Err(Conflict { current }),
        })
    }

    /// A page of a collection's documents in key order, those whose keys
    /// start with `prefix`, after `after` if given. Read, a value takes many
    /// times its text: it's left as that.
    pub async fn docs(
        &self,
        s: Scope<'_>,
        collection: &str,
        prefix: &str,
        after: Option<&str>,
        limit: u32,
    ) -> Result<Page<Doc<Box<RawValue>>>> {
        let rows = sqlx::query_as::<_, DocRow>(
            "SELECT key, value, version, updated_at FROM plugin_data
             WHERE plugin = ? AND owner = ? AND collection = ? AND key > COALESCE(?, '')
               AND substr(key, 1, length(?)) = ?
             ORDER BY key LIMIT ?",
        )
        .bind(s.plugin)
        .bind(s.owner)
        .bind(collection)
        .bind(after)
        .bind(prefix)
        .bind(prefix)
        .bind(i64::from(limit) + 1)
        .fetch(&self.read);
        let docs = rows.err_into().and_then(|r| ready(r.read(RawValue::from_string)));
        Page::of(docs, limit, Doc::long).await
    }

    /// The users `plugin` keeps something for in `collection`, in order.
    pub async fn doc_owners(&self, plugin: &str, collection: &str) -> Result<Vec<String>> {
        let rows: Vec<(String,)> = sqlx::query_as(
            "SELECT DISTINCT owner FROM plugin_data WHERE plugin = ? AND collection = ? AND owner <> '' ORDER BY owner",
        )
        .bind(plugin)
        .bind(collection)
        .fetch_all(&self.read)
        .await?;
        Ok(rows.into_iter().map(|(o,)| o).collect())
    }

    /// Whether `plugin` keeps anything for the user `owner`, in any collection.
    pub async fn keeps_for(&self, plugin: &str, owner: &str) -> Result<bool> {
        let row: Option<(i64,)> = sqlx::query_as(
            "SELECT 1 FROM plugin_data
                 WHERE plugin = ? AND owner = ? AND owner <> '' AND collection NOT LIKE '@%' LIMIT 1",
        )
        .bind(plugin)
        .bind(owner)
        .fetch_optional(&self.read)
        .await?;
        Ok(row.is_some())
    }

    /// A page of the documents `q` asks for, each projected, and how many
    /// match. `q` is one without [`DocQuery::problems`].
    pub async fn query_docs(
        &self,
        s: Scope<'_>,
        collection: &str,
        q: &DocQuery,
    ) -> Result<(Page<Doc<Box<RawValue>>>, u64)> {
        let mut binds = vec![];
        let filter = |f: &DocFilter, binds: &mut Vec<Value>| condition(f, binds);
        let mut wher = format!("plugin = {} AND collection = {} AND owner = ?", lit(s.plugin), lit(collection));
        binds.push(Value::String(s.owner.to_owned()));
        for f in &q.all {
            wher += &format!(" AND {}", filter(f, &mut binds));
        }
        if !q.any.is_empty() {
            let any: Vec<String> = q.any.iter().map(|f| filter(f, &mut binds)).collect();
            wher += &format!(" AND ({})", any.join(" OR "));
        }
        let total: (i64,) =
            bound(sqlx::query_as(audited(format!("SELECT count(*) FROM plugin_data WHERE {wher}"))), &binds)
                .fetch_one(&self.read)
                .await?;
        let limit = q.read_limit();
        if limit == 0 {
            return Ok((Page { rows: vec![], more: total.0 > 0 }, total.0 as u64));
        }
        let order: String = q
            .sort
            .iter()
            .map(|o| format!("{} COLLATE NOCASE {}, ", extract(&o.field), if o.desc { "DESC" } else { "ASC" }))
            .collect();
        let sql = format!(
            "SELECT key, value, version, updated_at FROM plugin_data WHERE {wher} ORDER BY {order}key LIMIT {} OFFSET {}",
            i64::from(limit) + 1,
            q.offset
        );
        let projected = |text: String| match q.fields.is_empty() {
            true => RawValue::from_string(text),
            false => serde_json::value::to_raw_value(&q.project(serde_json::from_str(&text)?)),
        };
        let rows = bound(sqlx::query_as::<_, DocRow>(audited(sql)), &binds).fetch(&self.read);
        let docs = rows.err_into().and_then(|r| ready(r.read(projected)));
        Ok((Page::of(docs, limit, Doc::long).await?, total.0 as u64))
    }

    /// Makes the indexes `plugin` asks for on its collections, if they
    /// aren't there: those that are, as at each heartbeat, wait on no
    /// writer. Each `StoreIndex` is one without problems.
    pub async fn index_docs(&self, plugin: &str, indexes: &[StoreIndex]) -> Result<()> {
        let made: Vec<(String,)> =
            sqlx::query_as("SELECT name FROM sqlite_master WHERE type = 'index' AND tbl_name = 'plugin_data'")
                .fetch_all(&self.read)
                .await?;
        for ix in indexes {
            let fields: Vec<String> = ix.fields.iter().map(|f| extract(f)).collect();
            let name = format!("plugin_data_{:016x}", fnv(&[plugin, &ix.collection, &ix.fields.join(",")]));
            if made.iter().any(|(m,)| *m == name) {
                continue;
            }
            let sql = format!(
                "CREATE INDEX IF NOT EXISTS {name} ON plugin_data (plugin, owner, collection, {}) WHERE plugin = {} AND collection = {}",
                fields.join(", "),
                lit(plugin),
                lit(&ix.collection)
            );
            sqlx::query(audited(sql)).execute(&self.write).await?;
        }
        Ok(())
    }
}

// Queries are written out, not bound, where an index must recognise them:
// the plugin and collection (an index is only on theirs) and each field
// (its path is the index's expression). Fields are checked names, and
// literals quoted.

/// SQL built here: its names checked, its literals quoted, its values bound.
fn audited(sql: String) -> sqlx::AssertSqlSafe<String> {
    sqlx::AssertSqlSafe(sql)
}

/// `text` as an SQL literal.
fn lit(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// The SQL reading `field` from a document.
fn extract(field: &str) -> String {
    let path = palantarr_sdk::store_query::json_path(field).unwrap_or_else(|| "$.\"\"".into());
    format!("json_extract(value, {})", lit(&path))
}

/// The SQL that holds where `f` does, its values added to `binds`.
fn condition(f: &DocFilter, binds: &mut Vec<Value>) -> String {
    let field = extract(&f.field);
    let mut bind = |v: &Value| {
        binds.push(v.clone());
        "?"
    };
    let elements = |test: &str| {
        let path = palantarr_sdk::store_query::json_path(&f.field).unwrap_or_default();
        format!(
            "EXISTS (SELECT 1 FROM json_each(plugin_data.value, {}) AS e WHERE e.type NOT IN ('array', 'object') AND {test})",
            lit(&path)
        )
    };
    match f.op {
        FilterOp::Eq => format!("{field} IS {}", bind(&f.value)),
        FilterOp::Ne => format!("{field} IS NOT {}", bind(&f.value)),
        FilterOp::Lt => format!("{field} < {}", bind(&f.value)),
        FilterOp::Lte => format!("{field} <= {}", bind(&f.value)),
        FilterOp::Gt => format!("{field} > {}", bind(&f.value)),
        FilterOp::Gte => format!("{field} >= {}", bind(&f.value)),
        FilterOp::In => {
            let values = f.value.as_array().map(Vec::as_slice).unwrap_or_default();
            if values.is_empty() {
                return "0".into();
            }
            let marks: Vec<&str> = values.iter().map(&mut bind).collect();
            format!("{field} IN ({})", marks.join(", "))
        }
        FilterOp::Has => elements(&format!("e.value = {}", bind(&f.value))),
        FilterOp::Contains => {
            elements(&format!("e.type = 'text' AND instr(lower(e.value), lower({})) > 0", bind(&f.value)))
        }
    }
}

/// `query` with `binds` bound in order, as the database compares them: a
/// boolean is 1 or 0.
fn bound<'q, O>(
    mut query: sqlx::query::QueryAs<'q, sqlx::Sqlite, O, sqlx::sqlite::SqliteArguments>,
    binds: &[Value],
) -> sqlx::query::QueryAs<'q, sqlx::Sqlite, O, sqlx::sqlite::SqliteArguments> {
    for v in binds {
        query = match v {
            Value::Null => query.bind(None::<i64>),
            Value::Bool(b) => query.bind(i64::from(*b)),
            Value::Number(n) => match n.as_i64() {
                Some(i) => query.bind(i),
                None => query.bind(n.as_f64()),
            },
            Value::String(t) => query.bind(t.clone()),
            other => query.bind(other.to_string()),
        };
    }
    query
}

/// A stable name for an index: FNV-1a over its parts.
fn fnv(parts: &[&str]) -> u64 {
    parts
        .iter()
        .flat_map(|p| p.bytes().chain([0]))
        .fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const MINE: Scope = Scope { plugin: "requests", owner: "" };
    const ADA: Scope = Scope { plugin: "requests", owner: "ada@example.com" };
    const OTHER: Scope = Scope { plugin: "calendar", owner: "" };

    #[tokio::test]
    async fn documents_are_kept_per_plugin_and_owner() {
        let s = Store::in_memory().await.unwrap();
        assert_eq!(s.put_doc(MINE, "config", "auto", &json!({"on": true}), None).await.unwrap(), Ok(1));
        assert_eq!(s.doc(MINE, "config", "auto").await.unwrap().unwrap().value, json!({"on": true}));
        assert!(s.doc(ADA, "config", "auto").await.unwrap().is_none());
        assert!(s.doc(OTHER, "config", "auto").await.unwrap().is_none());
        assert_eq!(s.put_doc(MINE, "config", "auto", &json!({"on": false}), None).await.unwrap(), Ok(2));
    }

    #[tokio::test]
    async fn a_write_can_require_the_version_it_read() {
        let s = Store::in_memory().await.unwrap();
        // Create only if absent.
        assert_eq!(s.put_doc(ADA, "r", "1", &json!(1), Some(0)).await.unwrap(), Ok(1));
        assert_eq!(s.put_doc(ADA, "r", "1", &json!(2), Some(0)).await.unwrap(), Err(Conflict { current: Some(1) }));
        // Update only from what was read.
        assert_eq!(s.put_doc(ADA, "r", "1", &json!(2), Some(1)).await.unwrap(), Ok(2));
        assert_eq!(s.put_doc(ADA, "r", "1", &json!(3), Some(1)).await.unwrap(), Err(Conflict { current: Some(2) }));
        assert_eq!(s.put_doc(ADA, "r", "gone", &json!(3), Some(4)).await.unwrap(), Err(Conflict { current: None }));
        // Delete likewise.
        assert_eq!(s.delete_doc(ADA, "r", "1", Some(1)).await.unwrap(), Err(Conflict { current: Some(2) }));
        assert_eq!(s.delete_doc(ADA, "r", "1", Some(2)).await.unwrap(), Ok(true));
        assert_eq!(s.delete_doc(ADA, "r", "1", None).await.unwrap(), Ok(false));
    }

    #[tokio::test]
    async fn the_owners_of_a_collection_are_the_users_it_keeps_it_for() {
        let s = Store::in_memory().await.unwrap();
        let bo = Scope { plugin: "requests", owner: "bo@example.com" };
        for scope in [bo, ADA, ADA, MINE] {
            s.put_doc(scope, "prefs", &scope.owner.len().to_string(), &json!(1), None).await.unwrap().unwrap();
        }
        s.put_doc(Scope { owner: "cy@example.com", ..bo }, "other", "k", &json!(1), None).await.unwrap().unwrap();
        s.put_doc(Scope { plugin: "calendar", ..bo }, "prefs", "k", &json!(1), None).await.unwrap().unwrap();
        assert_eq!(s.doc_owners("requests", "prefs").await.unwrap(), ["ada@example.com", "bo@example.com"]);
        assert!(s.doc_owners("requests", "nothing").await.unwrap().is_empty());
        assert!(s.keeps_for("requests", "bo@example.com").await.unwrap());
        assert!(s.keeps_for("requests", "cy@example.com").await.unwrap(), "in any collection");
        assert!(!s.keeps_for("calendar", "ada@example.com").await.unwrap(), "another plugin's");
        assert!(!s.keeps_for("requests", "").await.unwrap(), "its own is no user's");
        s.put_doc(Scope { owner: "di@example.com", ..MINE }, "@places", "k", &json!(1), None).await.unwrap().unwrap();
        assert!(!s.keeps_for(MINE.plugin, "di@example.com").await.unwrap(), "what the server keeps isn't the plugin's");
    }

    #[tokio::test]
    async fn a_collection_lists_in_key_order_a_page_at_a_time() {
        let s = Store::in_memory().await.unwrap();
        for k in ["c", "a", "b", "d"] {
            s.put_doc(MINE, "r", k, &json!(k), None).await.unwrap().unwrap();
        }
        s.put_doc(MINE, "other", "z", &json!(0), None).await.unwrap().unwrap();
        let keys = |docs: Page<Doc<Box<RawValue>>>| docs.into_iter().map(|d| d.key).collect::<Vec<_>>();
        assert_eq!(keys(s.docs(MINE, "r", "", None, 3).await.unwrap()), ["a", "b", "c"]);
        assert_eq!(keys(s.docs(MINE, "r", "", Some("c"), 3).await.unwrap()), ["d"]);
        assert_eq!(keys(s.docs(MINE, "r", "b", None, 3).await.unwrap()), ["b"]);
        assert!(s.docs(ADA, "r", "", None, 3).await.unwrap().is_empty());
    }

    /// Records like a manager's, with the awkward cases: missing fields,
    /// nulls, booleans, mixed types, case, arrays and objects.
    fn corpus() -> Vec<Value> {
        vec![
            json!({ "title": "alpha", "monitored": true, "status": "wanted", "year": 2001, "ids": { "filmref": "1" }, "tags": ["Drama", "War"] }),
            json!({ "title": "Beta", "monitored": false, "status": "owned", "year": 1999.5, "ids": { "filmref": "2", "titleref": "t2" } }),
            json!({ "title": "gamma", "monitored": true, "status": "cutoff_unmet", "year": "unknown", "tags": [] }),
            json!({ "title": "Delta", "status": null, "grabs": { "grabbed": ["Delta.2020.1080p", 7] } }),
            json!({ "monitored": 1, "status": "wanted", "year": 2010, "tags": ["drama", ["nested"]] }),
            json!({ "title": "it's", "monitored": true, "status": "owned", "year": 2001, "ids": {} }),
        ]
    }

    fn queries() -> Vec<DocQuery> {
        let q = DocQuery::default;
        vec![
            q(),
            q().and(DocFilter::eq("monitored", true)),
            q().and(DocFilter::eq("status", Value::Null)),
            q().and(DocFilter::new("status", FilterOp::Ne, "wanted")),
            q().and(DocFilter::eq("monitored", true)).and(DocFilter::one_of("status", ["wanted", "cutoff_unmet"])),
            q().or(DocFilter::eq("status", "wanted")).or(DocFilter::eq("status", "cutoff_unmet")),
            q().and(DocFilter::new("year", FilterOp::Gte, 2001)),
            q().and(DocFilter::new("year", FilterOp::Lt, 2001)),
            q().and(DocFilter::new("year", FilterOp::Gt, "a")),
            q().and(DocFilter::new("title", FilterOp::Lte, "beta")),
            q().and(DocFilter::eq("ids.filmref", "2")),
            q().and(DocFilter::has("ids", "t2")),
            q().and(DocFilter::has("grabs.grabbed", "Delta.2020.1080p")),
            q().and(DocFilter::has("grabs.grabbed", 7)),
            q().and(DocFilter::has("title", "alpha")),
            q().and(DocFilter::contains("tags", "DRAMA")),
            q().and(DocFilter::contains("title", "ET")),
            q().and(DocFilter::contains("title", "'")),
            q().or(DocFilter::contains("title", "a")).or(DocFilter::contains("tags", "war")),
            q().by("title"),
            q().by_desc("year").by("title"),
            q().by("status").by_desc("monitored"),
            q().by("title").limit(2),
            DocQuery { offset: 2, ..q().by("title").limit(3) },
            q().and(DocFilter::eq("monitored", true)).only(&["title", "ids.filmref"]),
        ]
    }

    #[tokio::test]
    async fn queries_answer_as_the_contract_says() {
        let s = Store::in_memory().await.unwrap();
        let docs = corpus();
        for (i, d) in docs.iter().enumerate() {
            s.put_doc(MINE, "r", &format!("k{i}"), d, None).await.unwrap().unwrap();
        }
        // Elsewhere: never in the answer.
        s.put_doc(ADA, "r", "k9", &docs[0], None).await.unwrap().unwrap();
        s.put_doc(MINE, "other", "k9", &docs[0], None).await.unwrap().unwrap();
        for q in queries() {
            assert!(q.problems().is_empty(), "{q:?}");
            let (got, total) = s.query_docs(MINE, "r", &q).await.unwrap();
            let mut want: Vec<(String, &Value)> =
                docs.iter().enumerate().map(|(i, d)| (format!("k{i}"), d)).filter(|(_, d)| q.matches(d)).collect();
            want.sort_by(|a, b| q.order(a.1, b.1).then_with(|| a.0.cmp(&b.0)));
            assert_eq!(total, want.len() as u64, "{q:?}");
            let want: Vec<(String, Value)> = want
                .into_iter()
                .skip(q.offset as usize)
                .take(q.read_limit() as usize)
                .map(|(k, d)| (k, q.project(d.clone())))
                .collect();
            let got: Vec<(String, Value)> =
                got.into_iter().map(|d| (d.key, serde_json::from_str(d.value.get()).unwrap())).collect();
            assert_eq!(got, want, "{q:?}");
        }
        // Counting reads nothing.
        let (none, total) = s.query_docs(MINE, "r", &DocQuery::default().limit(0)).await.unwrap();
        assert!(none.is_empty());
        assert_eq!(total, docs.len() as u64);
    }

    #[tokio::test]
    async fn a_query_on_an_indexed_field_reads_the_index() {
        let s = Store::in_memory().await.unwrap();
        let ix = StoreIndex::new("r", &["status"]);
        s.index_docs("requests", std::slice::from_ref(&ix)).await.unwrap();
        // Again: it's there already.
        s.index_docs("requests", &[ix]).await.unwrap();
        let plan = |sql: String| {
            let s = &s;
            async move {
                let rows: Vec<(i64, i64, i64, String)> =
                    sqlx::query_as(audited(format!("EXPLAIN QUERY PLAN {sql}"))).fetch_all(&s.read).await.unwrap();
                rows.into_iter().map(|r| r.3).collect::<Vec<_>>().join("; ")
            }
        };
        let mut binds = vec![];
        let cond = condition(&DocFilter::eq("status", "wanted"), &mut binds);
        let wher = |c: &str| {
            format!("SELECT key FROM plugin_data WHERE plugin = 'requests' AND collection = 'r' AND owner = '' AND {c}")
        };
        // The index's expression is searched, not each document read.
        let used = plan(wher(&cond)).await;
        assert!(used.contains("USING INDEX plugin_data_") && used.contains("<expr>=?"), "{used}");
        let cond = condition(&DocFilter::eq("year", 1), &mut binds);
        let unindexed = plan(wher(&cond)).await;
        assert!(!unindexed.contains("<expr>"), "{unindexed}");
    }

    #[tokio::test]
    async fn indexes_already_made_write_nothing() {
        use crate::test_support::{file_store, hold_the_write_lock, within_a_second};
        let (_tmp, s) = file_store().await;
        let ix = StoreIndex::new("r", &["status"]);
        s.index_docs("requests", std::slice::from_ref(&ix)).await.unwrap();
        let held = hold_the_write_lock(&s).await;
        let again = s.index_docs("requests", std::slice::from_ref(&ix));
        palantarr_sdk::testing::comes("nothing to make: no wait on the writer", again).await.unwrap();
        let both = [ix, StoreIndex::new("r", &["year"])];
        let new = s.index_docs("requests", &both);
        assert!(within_a_second(new).await.is_none(), "a new index waits its turn to write");
        held.close().await.unwrap();
    }
}
