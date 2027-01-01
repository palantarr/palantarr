//! Every field and value a manifest can have is named: either a feature a
//! plugin can't do without (`features::FEATURES`), or one an older server
//! may drop (`features-droppable.txt`). A new one fails here until someone
//! says which: dropped, does it show, send or run anything it shouldn't, or
//! leave the plugin useless? Then it's a feature.
#![cfg(feature = "schema")]
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;

use palantarr_sdk::{Manifest, features::FEATURES};
use schemars::generate::SchemaSettings;
use serde_json::{Map, Value};

const DROPPABLE: &str = include_str!("features-droppable.txt");

/// `Type.field` and `Type:value` for each there is in `definitions`: all a
/// manifest can hold, as its schema defines only what it refers to.
fn declarable(definitions: &Map<String, Value>) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for (name, schema) in definitions {
        of_type(name, schema, &mut found);
    }
    found
}

fn of_type(name: &str, schema: &Value, found: &mut BTreeSet<String>) {
    let values = schema["enum"].as_array().into_iter().flatten().chain(schema.get("const"));
    found.extend(values.filter_map(Value::as_str).map(|v| format!("{name}:{v}")));
    let fields = schema["properties"].as_object();
    let tag = fields.into_iter().flatten().find_map(|(_, f)| f["const"].as_str());
    let of = tag.map_or(name.to_owned(), |tag| format!("{name}:{tag}"));
    found.extend(tag.map(|_| of.clone()));
    for (field, _) in fields.into_iter().flatten().filter(|(_, f)| f.get("const").is_none()) {
        found.insert(format!("{of}.{field}"));
    }
    for variant in ["oneOf", "anyOf"].iter().filter_map(|k| schema[k].as_array()).flatten() {
        of_type(name, variant, found);
    }
}

#[test]
fn a_new_field_or_value_of_a_manifest_is_a_feature_or_may_be_dropped() {
    let mut generator = SchemaSettings::draft2020_12().into_generator();
    generator.subschema_for::<Manifest>();
    let there = declarable(&generator.take_definitions(true));
    let droppable: BTreeSet<&str> = DROPPABLE.lines().filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
    let required: BTreeSet<&str> = FEATURES.iter().flat_map(|f| f.declared_by).copied().collect();

    let unnamed: Vec<&String> =
        there.iter().filter(|t| !droppable.contains(t.as_str()) && !required.contains(t.as_str())).collect();
    assert!(
        unnamed.is_empty(),
        "an older server drops these of a manifest without a word: name each in features::FEATURES, \
         or, if nothing is shown, sent or run for want of it, in tests/features-droppable.txt:\n{unnamed:#?}"
    );
    let gone: Vec<&&str> = droppable.union(&required).filter(|t| !there.contains(**t)).collect();
    assert!(gone.is_empty(), "named, and no longer in a manifest: {gone:#?}");
    let both: Vec<&&str> = droppable.intersection(&required).collect();
    assert!(both.is_empty(), "a feature, and said to be droppable: {both:#?}");
}

#[test]
fn a_features_name_is_its_own() {
    let names: BTreeSet<&str> = FEATURES.iter().map(|f| f.name).collect();
    assert_eq!(names.len(), FEATURES.len());
}
