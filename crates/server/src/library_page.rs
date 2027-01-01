//! The merged library, a page at a time: filtered, sorted and grouped by the
//! fields the plugins declare, with counts per media type and per plugin.
//! The app asks for pages, so it never loads a whole library.
//!
//! Today the server asks each plugin for its whole library and does the rest
//! here; plugins answering sorted pages themselves (merged here) is the next
//! step, behind the same API.

use std::{
    borrow::Cow,
    cmp::Ordering,
    collections::{BTreeMap, HashMap},
};

use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use palantarr_sdk::{Failure, Field, FieldKind, FromPlugin, Item, LibraryFacets, LibraryPage, LibraryRow, service};
use serde_json::Value;

use crate::{
    api::{AppState, error},
    media::{OfTypes, Shared, Who, comma_list, held, media_types, merge_fields, with},
    shelves::{self, Places, Shelf},
    users::{Can, ToBrowse},
};

const PAGE_DEFAULT: usize = 100;
/// A text field with more values than this isn't offered as a filter.
const FACET_VALUES: usize = 40;
const PAGE_MAX: usize = 500;
/// The group of rows with no value for the field grouped by.
pub const NONE: &str = "";

/// What a page asks for, from the query string.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageQuery {
    /// Only these media types (none: all).
    pub of: OfTypes,
    /// Only from these plugins (none: all).
    pub plugins: Vec<String>,
    /// Only the item `<plugin>:<media_type>:<id>` (its media type the one
    /// asked, unless others are).
    pub key: Option<String>,
    /// Words and terms ([`Asked`]): each word in the title, subtitle, an
    /// alias, the overview or a declared text or tags field, ignoring case;
    /// each `<field>:<value>` term as [`Self::filters`].
    pub q: Option<String>,
    /// `true`: in the library; `false`: wanted.
    pub have: Option<bool>,
    /// Each `filter.<field>=<value>`: as the term `<field>:<value>`.
    pub filters: Vec<Term>,
    /// A field id, `title` (the default), `media_type`, `plugin` or
    /// `available`.
    pub sort: Option<String>,
    pub descending: bool,
    /// As for `sort`; a tagged item is in each of its tags' groups.
    pub group: Option<String>,
    /// Only what's on it, the latest first unless `sort` says otherwise.
    pub shelf: Option<Shelf>,
    pub limit: usize,
    pub offset: usize,
}

impl PageQuery {
    /// From the query string: `media_types` and `plugins` comma-separated,
    /// `filter.<field>=<value>`, `dir=desc`, `have=yes|no`, `key`.
    pub fn parse(q: &BTreeMap<String, String>) -> PageQuery {
        let list = |k: &str| q.get(k).map(|v| comma_list(v)).unwrap_or_default();
        let some = |k: &str| q.get(k).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
        let key = some("key");
        let mut types = list("media_types");
        if let (true, Some(t)) = (types.is_empty(), key.as_deref().and_then(|k| k.split(':').nth(1))) {
            types.push(t.to_owned());
        }
        PageQuery {
            of: OfTypes::listed(&types),
            plugins: list("plugins"),
            key,
            q: some("q"),
            have: some("have").and_then(|h| match h.as_str() {
                "yes" => Some(true),
                "no" => Some(false),
                _ => None,
            }),
            filters: q
                .iter()
                .filter_map(|(k, v)| {
                    Some(Term { field: k.strip_prefix("filter.")?.to_owned(), value: v.trim().into() })
                })
                .filter(|t| !t.value.is_empty())
                .collect(),
            sort: some("sort"),
            descending: q.get("dir").is_some_and(|d| d == "desc"),
            group: some("group"),
            shelf: some("shelf").and_then(|s| Shelf::named(&s)),
            limit: q.get("limit").and_then(|l| l.parse().ok()).unwrap_or(PAGE_DEFAULT).clamp(1, PAGE_MAX),
            offset: q.get("offset").and_then(|o| o.parse().ok()).unwrap_or(0),
        }
    }

    /// The field its rows are sorted by; None: a shelf's, in its own order.
    fn sorted_by(&self) -> Option<&str> {
        self.sort.as_deref().or_else(|| self.shelf.is_none().then_some("title"))
    }
}

/// A field's values on an item, as text: the item's own (`title`,
/// `media_type`, `plugin`, `available`) or what its plugin put in `fields`.
pub(crate) fn values<'a>(i: &'a Shared<'_>, field: &str) -> Vec<Cow<'a, str>> {
    match field {
        "title" => vec![i.title().into()],
        "media_type" => vec![i.media_type().into()],
        "plugin" => vec![i.plugin().into()],
        "available" => vec![if i.available() { "yes" } else { "no" }.into()],
        f => match i.field(f) {
            None | Some(Value::Null) => vec![],
            Some(Value::Array(a)) => a.iter().map(text).filter(|s| !s.is_empty()).collect(),
            Some(v) => Some(text(v)).filter(|s| !s.is_empty()).into_iter().collect(),
        },
    }
}

fn text(v: &Value) -> Cow<'_, str> {
    match v {
        Value::String(s) => s.into(),
        Value::Null => "".into(),
        v => v.to_string().into(),
    }
}

/// What rows are sorted by: a value, read once.
struct Key<'a> {
    text: Cow<'a, str>,
    number: Option<f64>,
}

impl<'a> Key<'a> {
    fn of(text: Cow<'a, str>) -> Self {
        let number = text.parse::<f64>().ok().filter(|n| n.is_finite());
        Key { text, number }
    }
}

/// Numbers as numbers, and first; the rest as text ignoring case; no value
/// last.
fn compare(a: Option<&Key<'_>>, b: Option<&Key<'_>>) -> Ordering {
    match (a, b) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(a), Some(b)) => match (a.number, b.number) {
            (Some(x), Some(y)) => x.total_cmp(&y),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => ignoring_case(&a.text, &b.text),
        },
    }
}

/// `a` and `b` in order, ignoring case.
fn ignoring_case(a: &str, b: &str) -> Ordering {
    a.chars().flat_map(char::to_lowercase).cmp(b.chars().flat_map(char::to_lowercase))
}

/// Whether `i` is the item `key` (`<plugin>:<media_type>:<id>`, the id
/// whatever follows the second colon) names.
fn is_key(i: &Shared<'_>, key: &str) -> bool {
    let mut parts = key.splitn(3, ':');
    parts.next() == Some(i.plugin()) && parts.next() == Some(i.media_type()) && parts.next() == Some(i.id())
}

/// One `<field>:<value>` asked for: an item one of whose values of the
/// field is the value, whole, ignoring case. The field's id and the value
/// are opaque text: a tag (`genre:horror`) is a term on a tags field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Term {
    pub field: String,
    pub value: String,
}

impl Term {
    fn holds(&self, i: &Shared<'_>) -> bool {
        values(i, &self.field).iter().any(|v| caseless(v, &self.value))
    }
}

/// Whether `a` and `b` are the same text, ignoring case.
fn caseless(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// One word of `q`, its quotes taken off: what came before its first colon
/// outside quotes (if any, and before any quote), and the rest.
#[derive(Debug, Default)]
struct Word {
    prefix: Option<String>,
    rest: String,
}

/// `q`'s words: split at whitespace outside double quotes.
fn words(q: &str) -> Vec<Word> {
    let mut out = vec![];
    let (mut word, mut quoted, mut started, mut seen_quote) = (Word::default(), false, false, false);
    for c in q.chars() {
        match c {
            '"' => (quoted, started, seen_quote) = (!quoted, true, true),
            c if c.is_whitespace() && !quoted => {
                if started {
                    out.push(std::mem::take(&mut word));
                }
                (started, seen_quote) = (false, false);
            }
            ':' if !quoted && !seen_quote && word.prefix.is_none() => {
                word.prefix = Some(std::mem::take(&mut word.rest));
                started = true;
            }
            c => {
                word.rest.push(c);
                started = true;
            }
        }
    }
    if started {
        out.push(word);
    }
    out
}

/// What a page asks of its items' text and fields, once the fields are
/// known: `q`'s words searched for, and its terms with the filters. A word
/// `<prefix>:<value>` is a term when the prefix is a declared filterable
/// field's id (ignoring case) and the value isn't empty; otherwise it's a
/// word like any (`Re:Zero`).
struct Asked<'a> {
    needle: Option<Needle<'a>>,
    terms: Vec<Term>,
}

impl<'a> Asked<'a> {
    fn new(q: &PageQuery, fields: &'a [Field]) -> Asked<'a> {
        let mut terms = q.filters.clone();
        let mut text: Vec<String> = vec![];
        for w in words(q.q.as_deref().unwrap_or_default()) {
            let field =
                w.prefix.as_deref().and_then(|p| fields.iter().find(|f| f.filter && f.id.eq_ignore_ascii_case(p)));
            match (field, w.prefix) {
                (Some(f), _) if !w.rest.trim().is_empty() => {
                    terms.push(Term { field: f.id.clone(), value: w.rest.trim().into() });
                }
                (_, Some(prefix)) => text.push(format!("{prefix}:{}", w.rest)),
                (_, None) => text.push(w.rest),
            }
        }
        text.retain(|w| !w.is_empty());
        let needle = (!text.is_empty()).then(|| Needle::new(&text.join(" "), fields));
        Asked { needle, terms }
    }

    /// Whether `i` has every term but those on `except`.
    fn holds(&self, i: &Shared<'_>, except: Option<&str>) -> bool {
        self.terms.iter().filter(|t| Some(t.field.as_str()) != except).all(|t| t.holds(i))
    }
}

/// What `q`'s words search for, lowercased, and in which declared fields:
/// those whose kind holds free text.
pub(crate) struct Needle<'a> {
    text: String,
    fields: Vec<&'a str>,
}

impl<'a> Needle<'a> {
    pub(crate) fn new(text: &str, fields: &'a [Field]) -> Needle<'a> {
        let fields = fields
            .iter()
            .filter(|f| matches!(f.kind, FieldKind::Text | FieldKind::Tags))
            .map(|f| f.id.as_str())
            .collect();
        Needle { text: text.to_lowercase(), fields }
    }

    /// Whether `i`'s title, subtitle, an alias, overview or a searched
    /// field's value has the text.
    pub(crate) fn finds(&self, i: &Shared<'_>) -> bool {
        let has = |s: &str| s.to_lowercase().contains(&self.text);
        has(i.title())
            || i.subtitle().is_some_and(has)
            || i.aliases().any(has)
            || i.overview().is_some_and(has)
            || self.fields.iter().any(|f| values(i, f).iter().any(|v| has(v)))
    }
}

/// Whether `q` asks for `i` by its key, its text (`needle`) and whether
/// it's had: before fields, types and plugins.
fn asked_for(i: &Shared, q: &PageQuery, needle: Option<&Needle>) -> bool {
    q.key.as_deref().is_none_or(|k| is_key(i, k))
        && needle.is_none_or(|n| n.finds(i))
        && q.have.is_none_or(|h| i.available() == h)
}

/// A row before it's in the page: its item as it's kept, for sorting.
struct Ranked<'a> {
    group: Option<Key<'a>>,
    /// Its value of what the rows are sorted by.
    by: Option<Key<'a>>,
    item: &'a Shared<'a>,
}

/// What `q` narrows a library to, its terms read once.
struct Narrowed<'q> {
    q: &'q PageQuery,
    terms: Asked<'q>,
}

impl Narrowed<'_> {
    fn asked(&self, i: &Shared) -> bool {
        asked_for(i, self.q, self.terms.needle.as_ref())
    }

    fn of_plugins(&self, i: &Shared) -> bool {
        self.q.plugins.is_empty() || i.plugins().iter().any(|p| self.q.plugins.iter().any(|qp| qp == p))
    }

    /// Whether `i`, one [`Self::asked`], passes every filter, but those on
    /// the field `except`.
    fn holds(&self, i: &Shared, except: Option<&str>) -> bool {
        self.terms.holds(i, except) && self.q.of.has(i.media_type()) && self.of_plugins(i)
    }

    /// How many of `items`, those [`Self::asked`], each choice would show.
    fn facets(&self, items: &[&Shared], fields: &[Field]) -> LibraryFacets {
        let mut facets = LibraryFacets::default();
        // Types and plugins: over the filters that aren't the type's or plugin's.
        for i in items.iter().filter(|i| self.terms.holds(i, None)) {
            if self.of_plugins(i) {
                *facets.media_types.entry(i.media_type().to_owned()).or_default() += 1;
            }
            if self.q.of.has(i.media_type()) {
                for p in i.plugins() {
                    *facets.plugins.entry(p.to_owned()).or_default() += 1;
                }
            }
        }
        let counted = |f: &&Field| f.filter && matches!(f.kind, FieldKind::Enum | FieldKind::Tags | FieldKind::Text);
        for f in fields.iter().filter(counted) {
            if let Some(counts) = self.values_of(items, f).filter(|c| c.len() > 1) {
                facets.fields.insert(f.id.clone(), counts);
            }
        }
        facets
    }

    /// `f`'s values and how many of `items` have each: over every filter but
    /// its own, so a field's choice doesn't hide its other values. None for
    /// text of more than [`FACET_VALUES`].
    fn values_of(&self, items: &[&Shared], f: &Field) -> Option<BTreeMap<String, usize>> {
        let mut counts: HashMap<Cow<'_, str>, usize> = HashMap::new();
        for v in items.iter().filter(|i| self.holds(i, Some(&f.id))).flat_map(|i| values(i, &f.id)) {
            *counts.entry(v).or_default() += 1;
            if f.kind == FieldKind::Text && counts.len() > FACET_VALUES {
                return None;
            }
        }
        Some(counts.into_iter().map(|(v, n)| (v.into_owned(), n)).collect())
    }
}

/// `items` as rows: grouped by the field `group`, one in each of its
/// groups, each with its value of `sort`.
fn ranked<'a>(items: impl Iterator<Item = &'a Shared<'a>>, group: Option<&str>, sort: Option<&str>) -> Vec<Ranked<'a>> {
    let by = |item| sort.and_then(|s| values(item, s).into_iter().next()).map(Key::of);
    let Some(group) = group else {
        return items.map(|item| Ranked { group: None, by: by(item), item }).collect();
    };
    let mut rows = vec![];
    for item in items {
        let mut groups = values(item, group);
        if groups.is_empty() {
            groups.push(NONE.into());
        }
        rows.extend(groups.into_iter().map(|g| Ranked { group: Some(Key::of(g)), by: by(item), item }));
    }
    rows
}

/// Groups in their own order (no value last), whichever way the rows run.
fn by_group(a: &Ranked, b: &Ranked) -> Ordering {
    let named = |g: &'_ Option<Key<'_>>| g.as_ref().is_none_or(|g| g.text != NONE);
    match (&a.group, &b.group) {
        (Some(x), Some(y)) if named(&a.group) && named(&b.group) => compare(Some(x), Some(y)),
        _ => named(&b.group).cmp(&named(&a.group)),
    }
}

/// `rows` in `q`'s order, group by group.
fn sort(rows: &mut [Ranked], q: &PageQuery) {
    if q.sorted_by().is_none() {
        rows.sort_by(by_group);
        return;
    }
    rows.sort_by(|a, b| {
        let within = compare(a.by.as_ref(), b.by.as_ref());
        by_group(a, b)
            .then(if q.descending { within.reverse() } else { within })
            .then_with(|| ignoring_case(a.item.title(), b.item.title()))
            .then_with(|| (a.item.plugin(), a.item.id()).cmp(&(b.item.plugin(), b.item.id())))
    });
}

/// `items` filtered, counted, sorted and grouped, and the page `q` asks for:
/// only the page's rows are made whole.
pub fn page(items: &[Shared<'_>], fields: Vec<Field>, failures: Vec<Failure>, q: &PageQuery) -> LibraryPage {
    let narrowed = Narrowed { q, terms: Asked::new(q, &fields) };
    let asked: Vec<&Shared<'_>> = items.iter().filter(|i| narrowed.asked(i)).collect();
    let facets = narrowed.facets(&asked, &fields);
    let held = asked.into_iter().filter(|i| narrowed.holds(i, None));
    let mut rows = ranked(held, q.group.as_deref(), q.sorted_by());
    drop(narrowed);
    sort(&mut rows, q);
    let total = rows.len();
    let rows = rows
        .into_iter()
        .skip(q.offset)
        .take(q.limit)
        .map(|r| LibraryRow { group: r.group.map(|g| g.text.into_owned()), progress: None, item: r.item.whole() })
        .collect();
    LibraryPage { fields, rows, total, offset: q.offset, limit: q.limit, facets, failures, available_here: false }
}

/// `GET /api/v1/library/page`: a shelf there's none of is refused.
pub async fn handler(
    Can(user, _): Can<ToBrowse>,
    State(s): State<AppState>,
    Query(raw): Query<BTreeMap<String, String>>,
) -> Response {
    let mut q = PageQuery::parse(&raw);
    if let (None, Some(asked)) = (q.shelf, raw.get("shelf").filter(|s| !s.trim().is_empty())) {
        return error(StatusCode::BAD_REQUEST, format!("no shelf {asked}: {}", Shelf::NAMES.join(", ")));
    }
    q.of = q.of.shown_to(&user);
    let deadline = s.deadline();
    // Only the libraries of the types asked: one of another isn't asked.
    let plugins = with(&s, service::LIBRARY, &q.of.media_types, &user).await;
    let who = Who { http: s.registry.http(), user: &user, grants: &s.grants };
    let (answers, mut failures) = crate::media::libraries(&s, who, &plugins, deadline).await;
    let mut fields = vec![];
    for (id, view) in media_types(&s, &user).await {
        if q.of.has(&id) {
            merge_fields(&mut fields, &view.media_type.fields);
        }
    }
    // The user's own tags, on every type.
    merge_fields(&mut fields, &[Field::tag()]);
    let mut items = crate::media::visible_merged(&s, &user, deadline, &answers, &mut failures).await;
    // A device's copy of the server it follows: its listing as last seen,
    // available when kept here (see `offline`).
    let listed = crate::offline::listed(&s, &q.of);
    let available_here = listed.is_some();
    let listed = listed.map_or_else(Vec::new, |listed| {
        merge_fields(&mut fields, &listed.fields);
        held(listed.items)
    });
    items.extend(listed.iter().map(Shared::from));
    crate::tags::fill(&s, &user, &mut items, &mut failures).await;
    let shelved = match q.shelf {
        Some(shelf) => Some(shelves::places(&s, &user, shelf, &q.of, &mut failures).await),
        None => None,
    };
    let places = Places::new(shelved.as_deref().unwrap_or_default());
    if let Some(shelf) = q.shelf {
        items = shelf.of(items, &places);
    }
    let mut paged = page(&items, fields, failures, &q);
    for row in &mut paged.rows {
        row.progress = places.shown(&row.item);
    }
    paged.available_here = available_here;
    // Enrich only the visible page's rows so artwork resolution stays fast on large libraries.
    let mut visible: Vec<FromPlugin<Item>> = paged.rows.iter().map(|r| r.item.clone()).collect();
    let art_failures = crate::artwork::enrich_items(&s, &user, deadline, &mut visible).await;
    paged.failures.extend(art_failures);
    for (row, enriched) in paged.rows.iter_mut().zip(visible) {
        row.item.item.image = enriched.item.image;
        row.item.item.artwork = enriched.item.artwork;
        row.item.item.parts = enriched.item.parts;
    }
    Json(paged).into_response()
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::testing::item;
    use serde_json::json;

    use super::*;

    fn page(items: Vec<FromPlugin<Item>>, fields: Vec<Field>, q: &PageQuery) -> LibraryPage {
        let items = held(items);
        super::page(&items.iter().map(Shared::from).collect::<Vec<_>>(), fields, vec![], q)
    }

    fn library() -> Vec<FromPlugin<Item>> {
        vec![
            item("b", "book", "Cinder", true, json!({"genre": ["Fantasy", "Nordic"], "year": 2019})),
            item("b", "book", "anchor", true, json!({"genre": ["Fantasy"], "year": 2024})),
            item("b", "book", "Borrowed", false, json!({"year": 2026})),
            item("m", "movie", "Driftmoor", true, json!({"year": 2021})),
        ]
    }

    fn query(pairs: &[(&str, &str)]) -> PageQuery {
        PageQuery::parse(&pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect())
    }

    fn titles(p: &LibraryPage) -> Vec<(Option<&str>, &str)> {
        p.rows.iter().map(|r| (r.group.as_deref(), r.item.item.title.as_str())).collect()
    }

    #[test]
    fn titles_sort_ignoring_case_and_pages_are_cut() {
        let p = page(library(), vec![], &query(&[("limit", "2")]));
        assert_eq!(titles(&p), [(None, "anchor"), (None, "Borrowed")]);
        assert_eq!((p.total, p.offset, p.limit), (4, 0, 2));
        let p = page(library(), vec![], &query(&[("limit", "2"), ("offset", "2")]));
        assert_eq!(titles(&p), [(None, "Cinder"), (None, "Driftmoor")]);
    }

    #[test]
    fn filters_numbers_and_descending_order() {
        let p = page(library(), vec![], &query(&[("sort", "year"), ("dir", "desc"), ("have", "yes")]));
        assert_eq!(titles(&p), [(None, "anchor"), (None, "Driftmoor"), (None, "Cinder")]);
        let p = page(library(), vec![], &query(&[("filter.genre", "fantasy"), ("q", "CIN")]));
        assert_eq!(titles(&p), [(None, "Cinder")]);
    }

    #[test]
    fn a_tagged_item_is_in_each_group_and_no_value_comes_last() {
        let p = page(library(), vec![], &query(&[("media_types", "book"), ("group", "genre")]));
        assert_eq!(
            titles(&p),
            [
                (Some("Fantasy"), "anchor"),
                (Some("Fantasy"), "Cinder"),
                (Some("Nordic"), "Cinder"),
                (Some(""), "Borrowed")
            ]
        );
        assert_eq!(p.total, 4);
    }

    #[test]
    fn a_fields_values_are_counted_without_its_own_filter() {
        let genres = Field::genre();
        let year = Field::year();
        let p = page(library(), vec![genres, year], &query(&[("media_types", "book"), ("filter.genre", "Nordic")]));
        assert_eq!(titles(&p), [(None, "Cinder")]);
        // Nordic chosen, Fantasy still offered; numbers aren't facets.
        assert_eq!(p.facets.fields["genre"], BTreeMap::from([("Fantasy".into(), 2), ("Nordic".into(), 1)]));
        assert!(!p.facets.fields.contains_key("year"));
    }

    #[test]
    fn facets_count_what_the_other_filters_let_through() {
        let p = page(library(), vec![], &query(&[("media_types", "movie"), ("have", "yes")]));
        assert_eq!(titles(&p), [(None, "Driftmoor")]);
        // Every given type's count, whichever are chosen; the plugins' within them.
        assert_eq!(p.facets.media_types, BTreeMap::from([("book".into(), 2), ("movie".into(), 1)]));
        assert_eq!(p.facets.plugins, BTreeMap::from([("m".into(), 1)]));
    }

    #[test]
    fn a_key_is_one_item_its_id_whatever_follows_the_second_colon() {
        let mut items = library();
        items[3].item.id = "urn:film:7".into();
        let p = page(items, vec![], &query(&[("key", "m:movie:urn:film:7")]));
        assert_eq!(titles(&p), [(None, "Driftmoor")]);
        assert_eq!(query(&[("key", "m:movie:urn:film:7")]).of, OfTypes::listed(&["movie".to_owned()]));
        let p = page(library(), vec![], &query(&[("key", "m:movie")]));
        assert_eq!(p.total, 0, "a key without an id is no item's");
    }

    #[test]
    fn numbers_come_before_text_so_a_mix_has_one_order() {
        let titled = |t: &str| item("p", "zine", t, true, json!({}));
        let items = ["9", "5a", "1000", "Infinity", "zed", "40"].map(titled).to_vec();
        let p = page(items, vec![], &query(&[]));
        assert_eq!(titles(&p).iter().map(|t| t.1).collect::<Vec<_>>(), ["9", "40", "1000", "5a", "Infinity", "zed"]);
    }

    #[test]
    fn words_split_at_spaces_outside_quotes_and_a_prefix_before_any_quote() {
        let said =
            |q: &str| -> Vec<(Option<String>, String)> { words(q).into_iter().map(|w| (w.prefix, w.rest)).collect() };
        let w = |p: Option<&str>, r: &str| (p.map(str::to_owned), r.to_owned());
        assert_eq!(
            said(r#" author:"a b"  night "x:y" a:b:c "#),
            [w(Some("author"), "a b"), w(None, "night"), w(None, "x:y"), w(Some("a"), "b:c")]
        );
        assert_eq!(said(r#"genre:"open quote"#), [w(Some("genre"), "open quote")]);
        assert_eq!(said(r#""" re:"#), [w(None, ""), w(Some("re"), "")]);
    }

    #[test]
    fn field_options_and_icons_pass_through_library_page_intact() {
        use palantarr_sdk::FieldOption;

        let icon = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg'/%3E";
        let platform = Field::new("platform", "Platform", FieldKind::Enum).with_options(vec![
            FieldOption::new("nes").label("NES").icon(icon),
            FieldOption::new("snes").label("SNES"),
        ]);
        let items = vec![
            item("games", "game", "Pipe Plumbers", true, json!({"platform": "nes"})),
            item("games", "game", "Clockwork Hours", true, json!({"platform": "snes"})),
        ];
        let p = page(items, vec![platform], &query(&[("media_types", "game")]));
        assert_eq!(p.fields.len(), 1);
        assert_eq!(p.fields[0].options.len(), 2);
        assert_eq!(p.fields[0].options[0].value, "nes");
        assert_eq!(p.fields[0].options[0].label.as_deref(), Some("NES"));
        assert_eq!(p.fields[0].options[0].icon.as_deref(), Some(icon));
        assert_eq!(p.fields[0].options[1].value, "snes");
        assert_eq!(p.fields[0].options[1].icon, None);
    }
}
