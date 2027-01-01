//! The same data as tables any spreadsheet opens, and others another
//! program imports: a plain one of each media type someone has places or
//! tags in, those a plugin declares of it ([`palantarr_sdk::UserTable`]),
//! and one of each collection whose things have a title. They're for other
//! programs: nothing is brought back from one.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::{DateTime, Utc};
use palantarr_sdk::{CellFrom, Manifest, TableRows, UserItem, UserTable, external_id};
use serde_json::Value;

use super::{
    format::TitleLine,
    parts::{in_words, label},
    take::Taken,
};

/// The longest text a spreadsheet's cell holds.
const CELL_MAX: usize = 32_767;
/// The most columns a table has of what each row may name as it likes: ids
/// by their scheme, or the fields of a document. The rest are in one.
const COLUMNS_MAX: usize = 60;
/// The most of what plugins keep that tables are made of, in bytes.
const THINGS_MAX: usize = 16 << 20;
/// What names the item a thing is of: said by its title and ids.
const OF_ITEM: [&str; 4] = ["title", "plugin", "media_type", "item_id"];

/// A table: its file's name, without its ending, and its text.
pub type Named = (String, String);

/// The fields the declared tables have of each media type's titles.
pub fn wanted(manifests: &BTreeMap<String, Manifest>) -> HashMap<String, BTreeSet<String>> {
    let mut wanted: HashMap<String, BTreeSet<String>> = HashMap::new();
    for mt in manifests.values().flat_map(|m| &m.media_types) {
        for column in mt.tables.iter().flat_map(|t| &t.columns) {
            if let CellFrom::Field { field } = &column.from {
                wanted.entry(mt.id.clone()).or_default().insert(field.clone());
            }
        }
    }
    wanted
}

/// A title someone has a place in or a tag on, whichever plugins have it.
#[derive(Default)]
struct Row {
    title: String,
    external_ids: BTreeMap<String, String>,
    fields: BTreeMap<String, Value>,
    /// Whether there's a place in it, not a tag alone.
    started: bool,
    finished: bool,
    position: Option<f64>,
    finished_at: Option<DateTime<Utc>>,
    reached_at: Option<DateTime<Utc>>,
    tags: BTreeSet<String>,
}

/// The rows of one media type: titles sharing an id are one.
#[derive(Default)]
struct Rows {
    all: Vec<Row>,
    by_id: HashMap<(String, String), usize>,
}

impl Rows {
    fn of(&mut self, title: &TitleLine) -> &mut Row {
        let ids: Vec<_> = title.external_ids.iter().filter_map(|(s, v)| external_id(s, v)).collect();
        let at = ids.iter().find_map(|id| self.by_id.get(id).copied()).unwrap_or_else(|| {
            self.all.push(Row { title: title.title.clone(), ..Default::default() });
            self.all.len() - 1
        });
        self.by_id.extend(ids.into_iter().map(|id| (id, at)));
        let row = &mut self.all[at];
        for (scheme, id) in &title.external_ids {
            row.external_ids.entry(scheme.clone()).or_insert_with(|| id.clone());
        }
        for (field, value) in &title.fields {
            row.fields.entry(field.clone()).or_insert_with(|| value.clone());
        }
        row
    }
}

/// The tables of the titles in `t`.
pub fn of_titles(t: &Taken) -> Vec<Named> {
    let mut types: BTreeMap<&str, Rows> = BTreeMap::new();
    for p in &t.places {
        let named = TitleLine { title: p.title.clone(), external_ids: p.external_ids.clone(), ..Default::default() };
        let fields = t.titles.get(&p.item).map(|t| t.fields.clone()).unwrap_or_default();
        let row = types.entry(&p.item.media_type).or_default().of(&TitleLine { fields, ..named });
        if !row.started || p.reached_at > row.reached_at {
            (row.position, row.reached_at) = (p.position, p.reached_at);
        }
        row.started = true;
        if p.finished {
            row.finished = true;
            row.finished_at = row.finished_at.max(p.reached_at);
        }
    }
    for (tag, title) in &t.tagged {
        types.entry(&title.item.media_type).or_default().of(title).tags.insert(tag.clone());
    }
    let mut out = vec![];
    for (id, Rows { all: mut rows, .. }) in types {
        rows.sort_by_cached_key(|r| (r.title.to_lowercase(), r.external_ids.clone()));
        let declared: Vec<_> = t.manifests.values().flat_map(|m| &m.media_types).filter(|mt| mt.id == id).collect();
        let name = declared.first().map_or_else(|| in_words(id), |mt| mt.name.clone());
        out.push((name, plain(&rows)));
        let mut files = BTreeSet::new();
        for table in declared.iter().flat_map(|mt| &mt.tables).filter(|t| t.rows != TableRows::Unknown) {
            if files.insert(&table.file) {
                out.push((table.file.clone(), asked(table, &rows)));
            }
        }
    }
    out
}

/// All there is of `rows`, for people and any program.
fn plain(rows: &[Row]) -> String {
    let schemes = Columns::of(rows.iter().map(|r| r.external_ids.keys()));
    let mut csv = Csv::default();
    let headings = ["Title", "State", "How far", "Last at (UTC)", "Tags"].map(text);
    csv.row(headings.into_iter().chain(schemes.headings(|s| s.to_owned())));
    for r in rows {
        let state = match (r.finished, r.started) {
            (true, _) => "Finished",
            (false, true) => "Started",
            (false, false) => "",
        };
        let far = r.position.filter(|_| !r.finished).map(|p| format!("{:.0}%", p * 100.0)).unwrap_or_default();
        let at = r.reached_at.map(|at| at.format("%Y-%m-%d %H:%M:%S").to_string()).unwrap_or_default();
        let own = [text(&r.title), state.into(), far, at, text(listed(&r.tags))];
        csv.row(own.into_iter().chain(schemes.cells(&r.external_ids, |id| text(id))));
    }
    csv.0
}

/// `rows` as a plugin says another program reads them.
fn asked(table: &UserTable, rows: &[Row]) -> String {
    let mut csv = Csv::default();
    csv.row(table.columns.iter().map(|c| text(&c.heading)));
    let is_in = |r: &&Row| if table.rows == TableRows::Finished { r.finished } else { r.started };
    for r in rows.iter().filter(is_in) {
        csv.row(table.columns.iter().map(|c| cell(r, &c.from)));
    }
    csv.0
}

fn cell(r: &Row, from: &CellFrom) -> String {
    match from {
        CellFrom::Title => text(&r.title),
        CellFrom::Id { scheme, length } => {
            let id = r.external_ids.get(scheme);
            let fits = |id: &&String| length.is_none_or(|n| id.chars().count() == n as usize);
            id.filter(fits).map(text).unwrap_or_default()
        }
        CellFrom::Field { field } => r.fields.get(field).and_then(scalar).unwrap_or_default(),
        CellFrom::FinishedAt { slashes } => {
            let day = if *slashes { "%Y/%m/%d" } else { "%Y-%m-%d" };
            r.finished_at.map(|at| at.format(day).to_string()).unwrap_or_default()
        }
        CellFrom::State { finished, started } => text(if r.finished { finished } else { started }),
        CellFrom::Tags => text(listed(&r.tags)),
        CellFrom::Unknown => String::new(),
    }
}

fn listed<'a>(all: impl IntoIterator<Item = &'a String>) -> String {
    all.into_iter().map(String::as_str).collect::<Vec<_>>().join(", ")
}

/// The columns of what rows name as they like: those most of them have.
struct Columns {
    /// In order.
    own: BTreeSet<String>,
    /// Whether there are others, in a column together.
    others: bool,
}

impl Columns {
    fn of<'a>(rows: impl Iterator<Item = impl Iterator<Item = &'a String>>) -> Columns {
        let mut had: HashMap<&String, usize> = HashMap::new();
        rows.flatten().for_each(|name| *had.entry(name).or_default() += 1);
        let mut names: Vec<(&String, usize)> = had.into_iter().collect();
        names.sort_by(|(a, m), (b, n)| n.cmp(m).then(a.cmp(b)));
        let others = names.len() > COLUMNS_MAX;
        Columns { own: names.into_iter().take(COLUMNS_MAX).map(|(name, _)| name.clone()).collect(), others }
    }

    fn headings(&self, called: impl Fn(&str) -> String) -> impl Iterator<Item = String> {
        self.own.iter().map(move |name| text(called(name))).chain(self.others.then(|| "Others".to_owned()))
    }

    fn cells(&self, row: &BTreeMap<String, String>, cell: impl Fn(&String) -> String) -> impl Iterator<Item = String> {
        let own = self.own.iter().map(move |name| row.get(name).map(&cell).unwrap_or_default());
        let others = self.others.then(|| {
            let others = row.iter().filter(|(name, _)| !self.own.contains(*name));
            text(others.map(|(name, value)| format!("{name}: {value}")).collect::<Vec<_>>().join(", "))
        });
        own.chain(others)
    }
}

// --- Collections ---

/// A thing a plugin keeps, or holds, of a title.
struct Thing {
    title: String,
    item: Option<UserItem>,
    /// As it's kept, but for what only a program reads.
    cells: BTreeMap<String, String>,
}

/// The things of each collection that have a title, as they're come by.
#[derive(Default)]
pub struct Things {
    all: BTreeMap<(String, String), Vec<Thing>>,
    bytes: usize,
    /// Whether there were more than [`THINGS_MAX`].
    pub cut: bool,
}

impl Things {
    /// Adds one, if it's told what it's of.
    pub fn add(
        &mut self,
        (plugin, collection): (&str, &str),
        title: Option<&str>,
        item: Option<&UserItem>,
        value: &Value,
    ) {
        let title = title.unwrap_or_default().trim();
        if title.is_empty() && item.is_none() {
            return;
        }
        let cells: BTreeMap<String, String> = match value {
            Value::Object(fields) => {
                let own = fields.iter().filter(|(field, _)| !OF_ITEM.contains(&field.as_str()));
                own.filter_map(|(field, v)| Some((field.clone(), scalar(v)?))).collect()
            }
            other => scalar(other).map(|v| ("text".to_owned(), v)).into_iter().collect(),
        };
        let bytes = 200 + title.len() + cells.iter().map(|(field, v)| 100 + field.len() + v.len()).sum::<usize>();
        if self.bytes + bytes > THINGS_MAX {
            self.cut = true;
            return;
        }
        self.bytes += bytes;
        let thing = Thing { title: title.to_owned(), item: item.cloned(), cells };
        self.all.entry((plugin.to_owned(), collection.to_owned())).or_default().push(thing);
    }

    /// A table of each, by the titles of their items.
    pub fn tables(self, manifests: &BTreeMap<String, Manifest>, titles: &BTreeMap<UserItem, TitleLine>) -> Vec<Named> {
        let table = |((plugin, collection), mut things): ((String, String), Vec<Thing>)| {
            let manifest = manifests.get(&plugin);
            let by = manifest.map_or(plugin.as_str(), |m| m.name.as_str());
            let of = |t: &Thing| t.item.as_ref().and_then(|item| titles.get(item));
            for t in things.iter_mut().filter(|t| t.title.is_empty()) {
                t.title = of(t).map(|found| found.title.clone()).unwrap_or_default();
            }
            things.sort_by_cached_key(|t| (t.title.to_lowercase(), t.item.clone(), t.cells.clone()));
            let none = BTreeMap::new();
            let ids = |t: &Thing| of(t).map_or(&none, |found| &found.external_ids);
            let fields = Columns::of(things.iter().map(|t| t.cells.keys()));
            let schemes = Columns::of(things.iter().map(|t| ids(t).keys()));
            let mut csv = Csv::default();
            let headings = fields.headings(in_words).chain(schemes.headings(|s| s.to_owned()));
            csv.row(["Title".to_owned()].into_iter().chain(headings));
            for t in &things {
                let own = fields.cells(&t.cells, String::clone);
                let ids = schemes.cells(ids(t), |id| text(id));
                csv.row([text(&t.title)].into_iter().chain(own).chain(ids));
            }
            (format!("{by} - {}", label(manifest, &collection)), csv.0)
        };
        self.all.into_iter().map(table).collect()
    }
}

// --- CSV ---

/// A value as a cell says it: none, for what's of parts of its own.
fn scalar(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if s.chars().count() > CELL_MAX => Some("(too long for a table: it's in documents/)".into()),
        Value::String(s) => Some(text(s)),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(if *b { "yes" } else { "no" }.into()),
        Value::Array(all) if !all.is_empty() => {
            let each: Option<Vec<String>> = all.iter().map(one).collect();
            each.map(|each| text(each.join(", ")))
        }
        Value::Null | Value::Array(_) | Value::Object(_) => None,
    }
}

fn one(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// `t` as text: a spreadsheet would work out one that begins as a formula,
/// and titles are written by anyone.
fn text(t: impl AsRef<str>) -> String {
    let t = t.as_ref();
    if t.starts_with(['=', '+', '-', '@', '\t', '\r']) { format!("'{t}") } else { t.to_owned() }
}

/// Rows of cells, as RFC 4180 has them.
#[derive(Default)]
struct Csv(String);

impl Csv {
    fn row(&mut self, cells: impl Iterator<Item = String>) {
        for (n, cell) in cells.enumerate() {
            if n > 0 {
                self.0.push(',');
            }
            if cell.contains([',', '"', '\n', '\r']) {
                self.0.extend(["\"", &cell.replace('"', "\"\""), "\""]);
            } else {
                self.0.push_str(&cell);
            }
        }
        self.0.push_str("\r\n");
    }
}

/// The fields of `wanted` an item has, by `field`.
pub fn fields_of<'a>(
    wanted: Option<&BTreeSet<String>>,
    field: impl Fn(&str) -> Option<&'a Value>,
) -> BTreeMap<String, Value> {
    wanted.into_iter().flatten().filter_map(|id| Some((id.clone(), field(id)?.clone()))).collect()
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::MediaType;
    use serde_json::json;

    use super::*;
    use crate::my_data::format::PlaceLine;

    fn place(plugin: &str, title: &str, ids: &[(&str, &str)], finished: bool, day: u32) -> PlaceLine {
        PlaceLine {
            item: UserItem { plugin: plugin.into(), media_type: "zine".into(), item_id: title.into() },
            title: title.into(),
            finished,
            reached_at: Some(format!("2026-03-{day:02}T10:00:00Z").parse().unwrap()),
            external_ids: ids.iter().map(|(s, v)| ((*s).into(), (*v).into())).collect(),
            ..Default::default()
        }
    }

    fn named<'a>(tables: &'a [Named], name: &str) -> &'a str {
        tables.iter().find(|(n, _)| n == name).map(|(_, csv)| csv.as_str()).unwrap()
    }

    #[test]
    fn a_title_two_plugins_have_is_one_row_finished_when_it_was() {
        let log = UserTable::new("Zine log")
            .finished()
            .column("Name", CellFrom::Title)
            .column("On", CellFrom::FinishedAt { slashes: true })
            .column("Ref", CellFrom::Id { scheme: "ref".into(), length: Some(2) });
        let manifest = |id: &str, log| Manifest {
            media_types: vec![MediaType::new("zine", "Zines").table(log)],
            ..Manifest::new(id, id, "1")
        };
        let other = UserTable::new("Zine log").column("Other", CellFrom::Title);
        let t = Taken {
            manifests: BTreeMap::from([("a".into(), manifest("a", log)), ("b".into(), manifest("b", other))]),
            places: vec![
                place("a", "Cinder", &[("ref", "77")], true, 1),
                place("b", "Cinder!", &[("ref", "77"), ("other", "x")], false, 5),
                place("a", "=Ash", &[], false, 2),
            ],
            ..Default::default()
        };
        let tables = of_titles(&t);
        assert_eq!(tables.len(), 2, "the second of a name isn't written");
        assert_eq!(named(&tables, "Zine log"), "Name,On,Ref\r\nCinder,2026/03/01,77\r\n");
        assert_eq!(
            named(&tables, "Zines"),
            "Title,State,How far,Last at (UTC),Tags,other,ref\r\n\
             '=Ash,Started,,2026-03-02 10:00:00,,,\r\n\
             Cinder,Finished,,2026-03-05 10:00:00,,x,77\r\n"
        );
    }

    #[test]
    fn a_things_cells_are_what_a_person_reads_and_quoted() {
        let mut things = Things::default();
        let value =
            json!({ "title": "x", "note": "a \"b\",\nc", "on": true, "of": { "n": 1 }, "list": ["p", 2], "n": -3 });
        things.add(("desk", "wish_list"), Some("Orbit Line"), None, &value);
        things.add(("desk", "prefs"), None, None, &json!({ "volume": 3 }));
        let tables = things.tables(&BTreeMap::new(), &BTreeMap::new());
        let want = "Title,List,N,Note,On\r\nOrbit Line,\"p, 2\",-3,\"a \"\"b\"\",\nc\",yes\r\n";
        assert_eq!(tables, [("desk - Wish list".to_owned(), want.to_owned())]);
    }

    #[test]
    fn what_each_row_names_as_it_likes_makes_no_more_columns_than_there_may_be() {
        let id = |n: usize| (format!("ref{n:03}"), n.to_string());
        let mut places: Vec<PlaceLine> = (0..100)
            .map(|n| PlaceLine { external_ids: [id(n)].into(), ..place("a", &format!("{n:03}"), &[], true, 1) })
            .collect();
        places.push(PlaceLine { external_ids: [id(99)].into(), ..place("a", "100", &[], true, 1) });
        places.push(place("a", "100", &[("ref099", "another")], true, 1));
        let tables = of_titles(&Taken { places, ..Default::default() });
        let rows: Vec<&str> = tables[0].1.lines().collect();
        assert!(rows.iter().all(|r| r.matches(',').count() == 5 + COLUMNS_MAX), "{rows:#?}");
        assert!(rows[0].ends_with(",Others") && rows[0].contains(",ref099,"), "one two have: {}", rows[0]);
        assert!(rows[90].ends_with(",ref089: 89"), "in the last, by its name: {}", rows[90]);
    }

    #[test]
    fn more_than_tables_are_made_of_is_said() {
        let mut things = Things::default();
        for _ in 0..THINGS_MAX / CELL_MAX + 1 {
            things.add(("a", "b"), Some("One"), None, &json!({ "text": "x".repeat(CELL_MAX) }));
        }
        assert!(things.cut && things.bytes <= THINGS_MAX);
    }
}
