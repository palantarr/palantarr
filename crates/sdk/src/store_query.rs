//! Queries on a plugin's storage: which documents of a collection, in what
//! order, how many, and which of their fields. The server answers them in
//! its database; [`DocQuery::matches`], [`DocQuery::order`] and
//! [`DocQuery::project`] say the same in Rust (the test server answers with
//! them, and the server's store is held to them).
//!
//! A field is a dotted path into a document (`status`, `grabs.grabbed`).
//! Values compare as the database does: numbers with numbers (a boolean is
//! 1 or 0), text with text, and every number before every text; a missing
//! field or `null` matches only `eq: null` (and `ne` anything else).

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::StoredDoc;

/// The most filters in `all` or `any`, sorts, fields and `in` values.
pub const QUERY_MAX_FILTERS: usize = 32;
pub const QUERY_MAX_SORTS: usize = 4;
pub const QUERY_MAX_FIELDS: usize = 32;
pub const QUERY_MAX_VALUES: usize = 100;
/// The most a query reads at once, and what it reads when not told.
pub const QUERY_LIMIT_MAX: u32 = 500;
pub const QUERY_LIMIT_DEFAULT: u32 = 100;

/// A query on a collection (`POST /api/v1/store/{scope}/{collection}`):
/// the documents every `all` filter holds for and, if `any` has filters, at
/// least one of those; sorted by `sort`, then key; `offset` skipped, at most
/// `limit` read (0: only counted); each with only `fields` (every field
/// when empty).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DocQuery {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub all: Vec<DocFilter>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub any: Vec<DocFilter>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sort: Vec<DocSort>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<String>,
    #[serde(default, skip_serializing_if = "crate::is_zero")]
    pub offset: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// One condition on a document's `field`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DocFilter {
    pub field: String,
    pub op: FilterOp,
    #[serde(default)]
    pub value: Value,
}

/// How a [`DocFilter`] compares its field with its value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum FilterOp {
    /// Equal (`null`: missing or null).
    Eq,
    /// Not equal (a missing field is not equal to any value).
    Ne,
    Lt,
    Lte,
    Gt,
    Gte,
    /// Equal to one of `value`, an array.
    In,
    /// An element equal to `value`: of an array, a value of an object, or
    /// the field itself.
    Has,
    /// A text element containing `value`, ignoring ASCII case: the field
    /// itself, or of an array or object.
    Contains,
}

/// Sorting by a field: numbers before text, text ignoring ASCII case,
/// missing first (last when `desc`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DocSort {
    pub field: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub desc: bool,
}

/// A query's answer: the documents read, and how many match in all.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct QueryPage<T = Value> {
    pub items: Vec<StoredDoc<T>>,
    pub total: u64,
}

/// An index a plugin asks for on one of its collections, over `fields`, so
/// queries filtering on them needn't read the collection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct StoreIndex {
    pub collection: String,
    pub fields: Vec<String>,
}

impl StoreIndex {
    pub fn new(collection: &str, fields: &[&str]) -> Self {
        StoreIndex { collection: collection.into(), fields: fields.iter().map(|f| (*f).into()).collect() }
    }

    /// What's wrong with it, if anything.
    pub fn problems(&self) -> Vec<String> {
        let mut p = vec![];
        if !collection_ok(&self.collection) {
            p.push(format!("store index on {:?}: {COLLECTION_RULE}", self.collection));
        }
        if self.fields.is_empty() || self.fields.len() > QUERY_MAX_SORTS {
            p.push(format!("store index on {:?}: 1 to {QUERY_MAX_SORTS} fields", self.collection));
        }
        for f in &self.fields {
            if json_path(f).is_none() {
                p.push(format!("store index on {:?}: field {f:?}: {FIELD_RULE}", self.collection));
            }
        }
        p
    }
}

/// How much a plugin keeps of its own in one collection: past it, what was
/// used longest ago is let go. For what it can make or fetch again (an
/// upstream's answers), never for anything only it has. What it keeps for a
/// user is never let go so.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct StoreBound {
    pub collection: String,
    /// The most its documents take together, in MiB.
    pub most_mb: u32,
}

impl StoreBound {
    pub fn new(collection: &str, most_mb: u32) -> Self {
        StoreBound { collection: collection.into(), most_mb }
    }

    /// The most, in bytes.
    pub fn most_bytes(&self) -> u64 {
        u64::from(self.most_mb) << 20
    }

    /// What's wrong with it, if anything.
    pub fn problems(&self) -> Vec<String> {
        let mut p = vec![];
        if !collection_ok(&self.collection) {
            p.push(format!("store bound on {:?}: {COLLECTION_RULE}", self.collection));
        }
        if self.most_mb == 0 {
            p.push(format!("store bound on {:?}: at least 1 MiB", self.collection));
        }
        p
    }
}

pub const COLLECTION_RULE: &str =
    "collection: lower-case letters, digits and hyphens, starting with a letter, at most 64";
pub const FIELD_RULE: &str = "field: dotted names of letters, digits, '_' and '-', at most 8 deep and 128 long";

/// Whether `c` names a collection: like an id, at most 64.
pub fn collection_ok(c: &str) -> bool {
    c.len() <= 64
        && c.starts_with(|ch: char| ch.is_ascii_lowercase())
        && c.chars().all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
}

/// `field` as a JSON path (`$."a"."b"`), if it's a field.
pub fn json_path(field: &str) -> Option<String> {
    let segs: Vec<&str> = field.split('.').collect();
    let ok = field.len() <= 128
        && segs.len() <= 8
        && segs.iter().all(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')));
    ok.then(|| segs.iter().fold("$".to_owned(), |path, s| format!("{path}.\"{s}\"")))
}

impl DocFilter {
    pub fn new(field: &str, op: FilterOp, value: impl Into<Value>) -> Self {
        DocFilter { field: field.into(), op, value: value.into() }
    }
    pub fn eq(field: &str, value: impl Into<Value>) -> Self {
        Self::new(field, FilterOp::Eq, value)
    }
    pub fn has(field: &str, value: impl Into<Value>) -> Self {
        Self::new(field, FilterOp::Has, value)
    }
    pub fn contains(field: &str, text: &str) -> Self {
        Self::new(field, FilterOp::Contains, text)
    }
    pub fn one_of<V: Into<Value>>(field: &str, values: impl IntoIterator<Item = V>) -> Self {
        Self::new(field, FilterOp::In, Value::Array(values.into_iter().map(Into::into).collect()))
    }

    fn problem(&self) -> Option<String> {
        let what = format!("filter on {:?}", self.field);
        if json_path(&self.field).is_none() {
            return Some(format!("{what}: {FIELD_RULE}"));
        }
        let scalar = |v: &Value| !v.is_array() && !v.is_object();
        let ok = match self.op {
            FilterOp::Eq | FilterOp::Ne => scalar(&self.value),
            FilterOp::Lt | FilterOp::Lte | FilterOp::Gt | FilterOp::Gte | FilterOp::Has => {
                scalar(&self.value) && !self.value.is_null()
            }
            FilterOp::In => self
                .value
                .as_array()
                .is_some_and(|vs| vs.len() <= QUERY_MAX_VALUES && vs.iter().all(|v| scalar(v) && !v.is_null())),
            FilterOp::Contains => self.value.is_string(),
        };
        (!ok).then(|| match self.op {
            FilterOp::In => format!("{what}: `in` takes an array of at most {QUERY_MAX_VALUES} non-null values"),
            FilterOp::Contains => format!("{what}: `contains` takes text"),
            FilterOp::Eq | FilterOp::Ne => format!("{what}: a value, not an array or object"),
            _ => format!("{what}: a value, not null, an array or an object"),
        })
    }

    /// Whether `doc` holds for it.
    pub fn holds(&self, doc: &Value) -> bool {
        let field = at(doc, &self.field);
        let mine = Scalar::of(field);
        let v = Scalar::of(Some(&self.value));
        match self.op {
            FilterOp::Eq => mine.is(&v),
            FilterOp::Ne => !mine.is(&v),
            FilterOp::Lt => mine.cmp_sql(&v) == Some(Ordering::Less),
            FilterOp::Lte => matches!(mine.cmp_sql(&v), Some(Ordering::Less | Ordering::Equal)),
            FilterOp::Gt => mine.cmp_sql(&v) == Some(Ordering::Greater),
            FilterOp::Gte => matches!(mine.cmp_sql(&v), Some(Ordering::Greater | Ordering::Equal)),
            FilterOp::In => self
                .value
                .as_array()
                .is_some_and(|vs| vs.iter().any(|x| mine.cmp_sql(&Scalar::of(Some(x))) == Some(Ordering::Equal))),
            FilterOp::Has => elements(field).any(|e| e.cmp_sql(&v) == Some(Ordering::Equal)),
            FilterOp::Contains => {
                let needle = self.value.as_str().unwrap_or_default().to_ascii_lowercase();
                elements(field).any(|e| matches!(e, Scalar::Text(t) if t.to_ascii_lowercase().contains(&needle)))
            }
        }
    }
}

impl DocQuery {
    /// Only documents `f` holds for.
    pub fn and(mut self, f: DocFilter) -> Self {
        self.all.push(f);
        self
    }
    /// Documents `f` or another `or` filter holds for.
    pub fn or(mut self, f: DocFilter) -> Self {
        self.any.push(f);
        self
    }
    /// Sorted by `field`, after any sorts before.
    pub fn by(mut self, field: &str) -> Self {
        self.sort.push(DocSort { field: field.into(), desc: false });
        self
    }
    /// Sorted by `field`, highest first.
    pub fn by_desc(mut self, field: &str) -> Self {
        self.sort.push(DocSort { field: field.into(), desc: true });
        self
    }
    /// Each with only `fields`.
    pub fn only(mut self, fields: &[&str]) -> Self {
        self.fields = fields.iter().map(|f| (*f).into()).collect();
        self
    }
    /// At most `n`.
    pub fn limit(mut self, n: u32) -> Self {
        self.limit = Some(n);
        self
    }

    /// What's wrong with it, if anything: the server refuses it (400).
    pub fn problems(&self) -> Vec<String> {
        let mut p: Vec<String> = self.all.iter().chain(&self.any).filter_map(DocFilter::problem).collect();
        if self.all.len() > QUERY_MAX_FILTERS || self.any.len() > QUERY_MAX_FILTERS {
            p.push(format!("at most {QUERY_MAX_FILTERS} filters in `all` and in `any`"));
        }
        if self.sort.len() > QUERY_MAX_SORTS {
            p.push(format!("at most {QUERY_MAX_SORTS} sorts"));
        }
        if self.fields.len() > QUERY_MAX_FIELDS {
            p.push(format!("at most {QUERY_MAX_FIELDS} fields"));
        }
        for f in self.sort.iter().map(|s| &s.field).chain(&self.fields) {
            if json_path(f).is_none() {
                p.push(format!("{f:?}: {FIELD_RULE}"));
            }
        }
        p
    }

    /// How many it reads: its limit, at most [`QUERY_LIMIT_MAX`].
    pub fn read_limit(&self) -> u32 {
        self.limit.unwrap_or(QUERY_LIMIT_DEFAULT).min(QUERY_LIMIT_MAX)
    }

    /// Whether `doc` is one it asks for.
    pub fn matches(&self, doc: &Value) -> bool {
        self.all.iter().all(|f| f.holds(doc)) && (self.any.is_empty() || self.any.iter().any(|f| f.holds(doc)))
    }

    /// Two documents in its order, before their keys break a tie.
    pub fn order(&self, a: &Value, b: &Value) -> Ordering {
        self.sort
            .iter()
            .map(|s| {
                let o = Scalar::of(at(a, &s.field)).sort_cmp(&Scalar::of(at(b, &s.field)));
                if s.desc { o.reverse() } else { o }
            })
            .find(|o| o.is_ne())
            .unwrap_or(Ordering::Equal)
    }

    /// `doc` with only its fields (all of it, when it names none): each
    /// where it was, those it doesn't have left out.
    pub fn project(&self, doc: Value) -> Value {
        if self.fields.is_empty() {
            return doc;
        }
        let mut out = Value::Object(Map::new());
        for f in &self.fields {
            if let Some(v) = at(&doc, f) {
                let mut segs = f.split('.').peekable();
                let mut into = &mut out;
                while let Some(seg) = segs.next() {
                    let Value::Object(m) = into else { break };
                    if segs.peek().is_none() {
                        m.insert(seg.into(), v.clone());
                        break;
                    }
                    into = m.entry(seg).or_insert_with(|| Value::Object(Map::new()));
                }
            }
        }
        out
    }
}

/// The value at a dotted `field`.
fn at<'a>(doc: &'a Value, field: &str) -> Option<&'a Value> {
    field.split('.').try_fold(doc, |v, seg| v.as_object()?.get(seg))
}

/// What `has` and `contains` look at: an array's elements, an object's
/// values, or the field itself; never a nested array or object.
fn elements(field: Option<&Value>) -> impl Iterator<Item = Scalar<'_>> {
    let all: Vec<&Value> = match field {
        None => vec![],
        Some(Value::Array(vs)) => vs.iter().collect(),
        Some(Value::Object(m)) => m.values().collect(),
        Some(v) => vec![v],
    };
    all.into_iter().filter(|v| !v.is_array() && !v.is_object()).map(|v| Scalar::of(Some(v)))
}

/// A value as the database compares it.
enum Scalar<'a> {
    Null,
    Num(f64),
    Text(std::borrow::Cow<'a, str>),
}

impl<'a> Scalar<'a> {
    fn of(v: Option<&'a Value>) -> Self {
        match v {
            None | Some(Value::Null) => Scalar::Null,
            Some(Value::Bool(b)) => Scalar::Num(f64::from(u8::from(*b))),
            Some(Value::Number(n)) => Scalar::Num(n.as_f64().unwrap_or_default()),
            Some(Value::String(s)) => Scalar::Text(s.as_str().into()),
            // An array or object reads as its JSON.
            Some(v) => Scalar::Text(v.to_string().into()),
        }
    }

    fn rank(&self) -> u8 {
        match self {
            Scalar::Null => 0,
            Scalar::Num(_) => 1,
            Scalar::Text(_) => 2,
        }
    }

    /// `=` and `<`: nothing compares with null.
    fn cmp_sql(&self, o: &Scalar) -> Option<Ordering> {
        match (self, o) {
            (Scalar::Null, _) | (_, Scalar::Null) => None,
            (Scalar::Num(a), Scalar::Num(b)) => a.partial_cmp(b),
            (Scalar::Text(a), Scalar::Text(b)) => Some(a.as_bytes().cmp(b.as_bytes())),
            (a, b) => Some(a.rank().cmp(&b.rank())),
        }
    }

    /// `IS`: null is null.
    fn is(&self, o: &Scalar) -> bool {
        match (self, o) {
            (Scalar::Null, Scalar::Null) => true,
            _ => self.cmp_sql(o) == Some(Ordering::Equal),
        }
    }

    /// Sorting: null first, text ignoring ASCII case.
    fn sort_cmp(&self, o: &Scalar) -> Ordering {
        match (self, o) {
            (Scalar::Text(a), Scalar::Text(b)) => {
                a.bytes().map(|c| c.to_ascii_lowercase()).cmp(b.bytes().map(|c| c.to_ascii_lowercase()))
            }
            (Scalar::Null, Scalar::Null) => Ordering::Equal,
            _ => self.cmp_sql(o).unwrap_or_else(|| self.rank().cmp(&o.rank())),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_query_reads_as_sent_and_leaves_out_what_it_was_not_given() {
        let q = DocQuery::default().and(DocFilter::eq("monitored", true)).by("title").limit(10);
        let sent = serde_json::to_value(&q).unwrap();
        assert_eq!(
            sent,
            json!({ "all": [{ "field": "monitored", "op": "eq", "value": true }], "sort": [{ "field": "title" }], "limit": 10 })
        );
        assert_eq!(serde_json::from_value::<DocQuery>(sent).unwrap(), q);
        assert_eq!(serde_json::from_value::<DocQuery>(json!({})).unwrap(), DocQuery::default());
    }

    #[test]
    fn fields_are_dotted_names() {
        assert_eq!(json_path("grabs.grabbed").as_deref(), Some("$.\"grabs\".\"grabbed\""));
        for bad in ["", "a..b", "a'b", "a b", "$.a", &"a.".repeat(9)] {
            assert_eq!(json_path(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn problems_name_what_the_server_refuses() {
        let q = DocQuery::default()
            .and(DocFilter::new("a", FilterOp::In, "x"))
            .and(DocFilter::contains("b", "x"))
            .and(DocFilter::new("c", FilterOp::Gt, Value::Null))
            .by("d'e");
        let p = q.problems();
        assert_eq!(p.len(), 3, "{p:?}");
        assert!(p[0].contains("`in`") && p[1].contains("\"c\"") && p[2].contains("d'e"), "{p:?}");
        assert!(DocQuery::default().and(DocFilter::eq("a", Value::Null)).problems().is_empty());
    }

    #[test]
    fn values_compare_as_the_database_compares_them() {
        let doc = json!({ "n": 2, "t": "Abc", "b": true, "tags": ["x", "Yz", 3], "ids": { "k": "7" }, "nul": null });
        let holds = |f: DocFilter| f.holds(&doc);
        assert!(holds(DocFilter::eq("n", 2.0)) && holds(DocFilter::eq("b", 1)) && holds(DocFilter::eq("b", true)));
        assert!(!holds(DocFilter::eq("n", "2")), "text is never a number");
        assert!(holds(DocFilter::eq("missing", Value::Null)) && holds(DocFilter::eq("nul", Value::Null)));
        assert!(
            holds(DocFilter::new("missing", FilterOp::Ne, "a")) && !holds(DocFilter::new("t", FilterOp::Ne, "Abc"))
        );
        assert!(holds(DocFilter::new("t", FilterOp::Gt, 99)), "numbers before text");
        assert!(
            !holds(DocFilter::new("missing", FilterOp::Lt, 1)) && !holds(DocFilter::new("missing", FilterOp::Gt, 1))
        );
        assert!(holds(DocFilter::new("t", FilterOp::Lt, "a")), "comparing is case-sensitive");
        assert!(holds(DocFilter::one_of("n", [1, 2])) && !holds(DocFilter::one_of("n", [1, 3])));
        assert!(
            holds(DocFilter::has("tags", 3)) && holds(DocFilter::has("ids", "7")) && holds(DocFilter::has("t", "Abc"))
        );
        assert!(!holds(DocFilter::has("tags", "yz")), "has is exact");
        assert!(holds(DocFilter::contains("tags", "yZ")) && holds(DocFilter::contains("t", "bc")));
        assert!(!holds(DocFilter::contains("tags", "3")), "contains looks at text only");
    }

    #[test]
    fn documents_sort_numbers_first_text_ignoring_case_and_missing_first() {
        let q = DocQuery::default().by("v");
        let mut docs = [json!({ "v": "b" }), json!({ "v": "A" }), json!({}), json!({ "v": 10 }), json!({ "v": 9 })];
        docs.sort_by(|a, b| q.order(a, b));
        assert_eq!(docs, [json!({}), json!({ "v": 9 }), json!({ "v": 10 }), json!({ "v": "A" }), json!({ "v": "b" })]);
    }

    #[test]
    fn projecting_keeps_each_field_where_it_was() {
        let q = DocQuery::default().only(&["id", "grabs.grabbed", "absent"]);
        let doc = json!({ "id": "a", "title": "T", "grabs": { "grabbed": ["r"], "blocklist": [] } });
        assert_eq!(q.project(doc.clone()), json!({ "id": "a", "grabs": { "grabbed": ["r"] } }));
        assert_eq!(DocQuery::default().project(doc.clone()), doc);
    }
}
