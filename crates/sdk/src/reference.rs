//! The generated reference pages (the plugin contract's, the server API's):
//! a set of types' JSON Schema written out as Markdown, one section a type.

use std::fmt::Write as _;

use serde_json::{Map, Value};

/// Gives generic `FromPlugin<T>` instantiations (`FromPlugin`, `FromPlugin2`,
/// …) descriptive names in the rendered reference.
pub fn rename_generics(defs: Map<String, Value>) -> Map<String, Value> {
    let mut renames: std::collections::BTreeMap<String, String> = Default::default();
    for (name, schema) in &defs {
        if !name.starts_with("FromPlugin") {
            continue;
        }
        let props = schema.get("properties").and_then(Value::as_object);
        let better = if props.is_some_and(|p| p.contains_key("at")) {
            "CalendarEntryFromPlugin"
        } else if props.is_some_and(|p| p.contains_key("in_library")) {
            "SearchResultFromPlugin"
        } else if props.is_some_and(|p| p.contains_key("section")) {
            "ViewFromPlugin"
        } else if props.is_some_and(|p| p.contains_key("slot")) {
            "FillFromPlugin"
        } else {
            "ItemFromPlugin"
        };
        renames.insert(name.clone(), better.to_owned());
    }
    if renames.is_empty() {
        return defs;
    }
    let mut out = Map::new();
    for (name, mut schema) in defs {
        rewrite_refs(&mut schema, &renames);
        let new_name = renames.get(&name).cloned().unwrap_or(name);
        out.insert(new_name, schema);
    }
    out
}

fn rewrite_refs(v: &mut Value, renames: &std::collections::BTreeMap<String, String>) {
    match v {
        Value::Object(map) => {
            if let Some(Value::String(r)) = map.get_mut("$ref")
                && let Some((prefix, target)) = r.rsplit_once('/')
                && let Some(better) = renames.get(target)
            {
                *r = format!("{prefix}/{better}");
            }
            for child in map.values_mut() {
                rewrite_refs(child, renames);
            }
        }
        Value::Array(items) => {
            for item in items {
                rewrite_refs(item, renames);
            }
        }
        _ => {}
    }
}

fn one_line(s: &str) -> String {
    crate::collapse_whitespace(s).replace('|', "\\|")
}

fn anchor(name: &str) -> String {
    name.to_lowercase()
}

/// Rustdoc's links (a type name in backticks and brackets): to the type's
/// section when it's on the page, otherwise plain code.
fn doc_links(text: &str, names: &[String]) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find("[`") {
        let Some(j) = rest[i..].find("`]") else { break };
        let name = &rest[i + 2..i + j];
        out.push_str(&rest[..i]);
        if rest[i + j + 2..].starts_with('(') || name.contains(' ') {
            out.push_str(&rest[i..i + j + 2]);
        } else if names.iter().any(|n| n == name) {
            let _ = write!(out, "[`{name}`](#{})", anchor(name));
        } else {
            let _ = write!(out, "`{name}`");
        }
        rest = &rest[i + j + 2..];
    }
    out.push_str(rest);
    out
}

/// A schema's type, as the reference writes it: links for named types.
fn type_of(s: &Value) -> String {
    if let Some(r) = s.get("$ref").and_then(Value::as_str) {
        let name = r.rsplit('/').next().unwrap_or(r);
        return format!("[{name}](#{})", anchor(name));
    }
    for key in ["anyOf", "oneOf"] {
        if let Some(options) = s.get(key).and_then(Value::as_array) {
            let named: Vec<String> =
                options.iter().filter(|o| o.get("type") != Some(&Value::from("null"))).map(type_of).collect();
            let nullable = options.len() > named.len();
            return format!("{}{}", named.join(" or "), if nullable { " (or null)" } else { "" });
        }
    }
    if let Some(v) = s.get("const") {
        return format!("`{v}`");
    }
    match s.get("type") {
        Some(Value::String(t)) if t == "array" => {
            format!("list of {}", s.get("items").map(type_of).unwrap_or("any".into()))
        }
        Some(Value::String(t)) if t == "object" => match s.get("additionalProperties") {
            Some(v @ Value::Object(_)) => format!("map of {}", type_of(v)),
            _ => "object".into(),
        },
        Some(Value::String(t)) => match s.get("format").and_then(Value::as_str) {
            Some(f) => format!("{t} ({f})"),
            None => t.clone(),
        },
        Some(Value::Array(ts)) => {
            let ts: Vec<&str> = ts.iter().filter_map(Value::as_str).collect();
            let nullable = ts.contains(&"null");
            let mut base = ts.iter().copied().find(|t| *t != "null").unwrap_or("null").to_string();
            if base == "array" {
                base = format!("list of {}", s.get("items").map(type_of).unwrap_or("any".into()));
            } else if base == "object" {
                if let Some(v @ Value::Object(_)) = s.get("additionalProperties") {
                    base = format!("map of {}", type_of(v));
                }
            } else if let Some(f) = s.get("format").and_then(Value::as_str) {
                base = format!("{base} ({f})");
            }
            format!("{base}{}", if nullable { " (or null)" } else { "" })
        }
        _ => "any".into(),
    }
}

/// An enum's values: plain strings, or tagged variants with their own
/// descriptions.
fn values(s: &Value) -> Option<Vec<(String, String)>> {
    if let Some(e) = s.get("enum").and_then(Value::as_array) {
        return Some(e.iter().map(|v| (format!("`{v}`"), String::new())).collect());
    }
    let options = s.get("oneOf").and_then(Value::as_array)?;
    Some(
        options
            .iter()
            .map(|o| {
                let desc = o.get("description").and_then(Value::as_str).map(one_line).unwrap_or_default();
                let name = if let Some(c) = o.get("const") {
                    format!("`{c}`")
                } else if let Some(e) = o.get("enum").and_then(Value::as_array) {
                    e.iter().map(|v| format!("`{v}`")).collect::<Vec<_>>().join(", ")
                } else {
                    fields_inline(o)
                };
                (name, desc)
            })
            .collect(),
    )
}

/// A tagged variant's shape, on one line.
fn fields_inline(o: &Value) -> String {
    match o.get("properties").and_then(Value::as_object) {
        Some(props) => {
            let parts: Vec<String> = props.iter().map(|(k, v)| format!("`{k}`: {}", type_of(v))).collect();
            format!("{{ {} }}", parts.join(", "))
        }
        None => type_of(o),
    }
}

/// A reference page: `header` (its title and introduction, in Markdown),
/// then an index and a section for each type in `defs`.
pub fn page(defs: &Map<String, Value>, header: &str) -> String {
    let mut out = String::from(header);
    let names: Vec<&String> = defs.keys().collect();
    out.push_str(&names.iter().map(|n| format!("[{n}](#{})", anchor(n))).collect::<Vec<_>>().join(" · "));
    out.push('\n');
    let names: Vec<String> = defs.keys().cloned().collect();
    for (name, s) in defs {
        let _ = write!(out, "\n## {name}\n\n");
        if let Some(d) = s.get("description").and_then(Value::as_str) {
            let _ = write!(out, "{}\n\n", doc_links(d.trim(), &names));
        }
        if let Some(props) = s.get("properties").and_then(Value::as_object) {
            let required: Vec<&str> = s
                .get("required")
                .and_then(Value::as_array)
                .map(|r| r.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            out.push_str("| Field | Type | Required | Description |\n|---|---|---|---|\n");
            for (field, f) in props {
                let req = if required.contains(&field.as_str()) { "required" } else { "" };
                let desc = f.get("description").and_then(Value::as_str).map(one_line).unwrap_or_default();
                let _ = writeln!(out, "| `{field}` | {} | {req} | {} |", type_of(f), doc_links(&desc, &names));
            }
        } else if let Some(vals) = values(s) {
            out.push_str("| Value | Description |\n|---|---|\n");
            for (v, d) in vals {
                let _ = writeln!(out, "| {v} | {} |", doc_links(&d, &names));
            }
        } else {
            let _ = writeln!(out, "{}", type_of(s));
        }
    }
    out
}
