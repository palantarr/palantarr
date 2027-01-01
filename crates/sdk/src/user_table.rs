//! How a user's own titles of a media type are written as a table another
//! program imports ([`MediaType::tables`]): a watch log, a reading log. In
//! every archive of theirs as `tables/<file>.csv`, beside a plain table of
//! each media type, which needs no declaring. The plugin knows the headings
//! and words the other program reads; the server fills them in.

use serde::{Deserialize, Serialize};

#[cfg(doc)]
use crate::{Item, MediaType};

/// A table of the titles of a media type its user started or finished, a
/// row each. Of several plugins' of the same `file`, the first's (by id).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct UserTable {
    /// What it's called, without its ending: `Movies (watch log)`.
    pub file: String,
    #[serde(default, skip_serializing_if = "TableRows::is_default")]
    pub rows: TableRows,
    pub columns: Vec<TableColumn>,
}

/// Which titles a table has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum TableRows {
    /// Those started, finished or not.
    #[default]
    Started,
    /// Those finished: for a program that takes each row for one.
    Finished,
    /// One a newer SDK names: the table isn't written.
    #[serde(other)]
    Unknown,
}

impl TableRows {
    fn is_default(&self) -> bool {
        *self == TableRows::default()
    }
}

/// A column, by the heading the other program reads.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TableColumn {
    pub heading: String,
    pub from: CellFrom,
}

/// What's in a column: empty, for a title that has none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CellFrom {
    Title,
    /// Its id of a scheme ([`Item::external_ids`]).
    Id {
        scheme: String,
        /// Only one of so many characters, where a scheme has two forms.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        length: Option<u32>,
    },
    /// A field of its ([`Item::fields`]), a list's values with a comma
    /// between.
    Field {
        field: String,
    },
    /// The day it was finished: `2026-03-01`.
    FinishedAt {
        /// As `2026/03/01`.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        slashes: bool,
    },
    /// One word for a title finished, another for one only started.
    State {
        finished: String,
        started: String,
    },
    /// The user's tags on it, a comma between.
    Tags,
    /// One a newer SDK names: left empty.
    #[serde(other)]
    Unknown,
}

impl UserTable {
    pub fn new(file: impl Into<String>) -> Self {
        UserTable { file: file.into(), ..Default::default() }
    }

    /// Of titles finished alone.
    pub fn finished(self) -> Self {
        UserTable { rows: TableRows::Finished, ..self }
    }

    pub fn column(mut self, heading: impl Into<String>, from: CellFrom) -> Self {
        self.columns.push(TableColumn { heading: heading.into(), from });
        self
    }

    /// What's wrong with it, if anything.
    pub fn problems(&self) -> Vec<String> {
        let mut p = vec![];
        let file = &self.file;
        if file.trim().is_empty() || file.contains(['/', '\\']) {
            p.push(format!("table {file:?}: its file is a name, with no path"));
        }
        if self.columns.is_empty() {
            p.push(format!("table {file:?} has no columns"));
        }
        let mut seen = std::collections::HashSet::new();
        for TableColumn { heading, .. } in &self.columns {
            if heading.trim().is_empty() {
                p.push(format!("table {file:?} has a column with no heading"));
            } else if !seen.insert(heading.as_str()) {
                p.push(format!("table {file:?} has two columns {heading:?}"));
            }
        }
        p
    }
}

impl CellFrom {
    /// The id of `scheme`.
    pub fn id(scheme: impl Into<String>) -> Self {
        CellFrom::Id { scheme: scheme.into(), length: None }
    }

    /// The field `field`.
    pub fn field(field: impl Into<String>) -> Self {
        CellFrom::Field { field: field.into() }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{Manifest, MediaType};

    #[test]
    fn a_table_reads_as_its_author_writes_it() {
        let wire = json!({
            "file": "Songs (log)",
            "rows": "finished",
            "columns": [
                { "heading": "Name", "from": { "kind": "title" } },
                { "heading": "Code", "from": { "kind": "id", "scheme": "songref", "length": 4 } },
                { "heading": "On", "from": { "kind": "finished_at", "slashes": true } },
                { "heading": "New", "from": { "kind": "colour", "of": "x" } }
            ]
        });
        let table: UserTable = serde_json::from_value(wire).unwrap();
        assert_eq!(table.rows, TableRows::Finished);
        assert_eq!(table.columns[1].from, CellFrom::Id { scheme: "songref".into(), length: Some(4) });
        assert_eq!(table.columns[3].from, CellFrom::Unknown, "what a newer SDK names is left empty");
        assert_eq!(table.problems(), Vec::<String>::new());
        let plain = serde_json::to_value(UserTable::new("Songs").column("Name", CellFrom::Title)).unwrap();
        assert_eq!(plain, json!({ "file": "Songs", "columns": [{ "heading": "Name", "from": { "kind": "title" } }] }));
    }

    #[test]
    fn a_manifest_says_whats_wrong_with_a_table() {
        let bad = UserTable::new("../songs").column("Name", CellFrom::Title).column("Name", CellFrom::Tags);
        let empty = UserTable::new("Songs");
        let of = MediaType::new("song", "Songs").table(bad).table(empty);
        let p = Manifest { media_types: vec![of], ..Manifest::new("p", "P", "1") }.problems().join("; ");
        for said in ["no path", "two columns \"Name\"", "\"Songs\" has no columns"] {
            assert!(p.contains(said), "{said}: {p}");
        }
    }
}
