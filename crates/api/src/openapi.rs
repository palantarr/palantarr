//! Generates the OpenAPI 3.1.0 document for the versioned public media API
//! (`/api/media/v1`) directly from the Rust response types' JSON Schemas.

use palantarr_sdk::{ErrorBody, LibrarySummary, MediaTypeView, MergedCalendar, MergedSearch, PluginEvent};
use schemars::generate::SchemaSettings;
use serde_json::{Map, Value, json};

use crate::{ItemAssetsView, LibraryPage, MergedProgress, PlaceReached, ProgressWriteResult};

/// Rewrites internal JSON Schema `#/$defs/...` pointers to OpenAPI 3.1
/// `#/components/schemas/...` pointers.
fn rewrite_refs(value: &mut Value) {
    match value {
        Value::Object(map) => {
            if let Some(Value::String(r)) = map.get_mut("$ref")
                && let Some(name) = r.strip_prefix("#/$defs/")
            {
                *r = format!("#/components/schemas/{name}");
            }
            for v in map.values_mut() {
                rewrite_refs(v);
            }
        }
        Value::Array(items) => {
            for item in items {
                rewrite_refs(item);
            }
        }
        _ => {}
    }
}

fn schema_ref(name: &str) -> Value {
    json!({ "$ref": format!("#/components/schemas/{name}") })
}

fn query_param(name: &str, description: &str, required: bool, schema: &Value) -> Value {
    json!({
        "name": name,
        "in": "query",
        "required": required,
        "description": description,
        "schema": schema,
    })
}

fn path_param(name: &str, description: &str) -> Value {
    json!({
        "name": name,
        "in": "path",
        "required": true,
        "description": description,
        "schema": { "type": "string" },
    })
}

fn json_ok(description: &str, schema: &Value) -> Value {
    json!({
        "description": description,
        "content": { "application/json": { "schema": schema } }
    })
}

fn common_errors() -> Map<String, Value> {
    let err = |desc: &str| {
        json!({
            "description": desc,
            "content": { "application/json": { "schema": schema_ref("ErrorBody") } }
        })
    };
    let mut m = Map::new();
    m.insert("401".into(), err("Authentication required"));
    m.insert("403".into(), err("Permission or policy denied"));
    m
}

fn get_op(summary: &str, operation_id: &str, parameters: Vec<Value>, ok: Value, extra: Vec<(&str, Value)>) -> Value {
    let mut responses = common_errors();
    responses.insert("200".into(), ok);
    for (code, resp) in extra {
        responses.insert(code.into(), resp);
    }
    let mut op = Map::new();
    op.insert("summary".into(), json!(summary));
    op.insert("operationId".into(), json!(operation_id));
    if !parameters.is_empty() {
        op.insert("parameters".into(), Value::Array(parameters));
    }
    op.insert("responses".into(), Value::Object(responses));
    json!({ "get": Value::Object(op) })
}

fn collect_schemas() -> Map<String, Value> {
    let mut g = SchemaSettings::draft2020_12().into_generator();
    macro_rules! roots { ($($t:ty),* $(,)?) => { $( g.subschema_for::<$t>(); )* }; }
    roots!(
        MediaTypeView,
        LibrarySummary,
        LibraryPage,
        MergedSearch,
        MergedCalendar,
        ItemAssetsView,
        MergedProgress,
        PlaceReached,
        ProgressWriteResult,
        PluginEvent,
        ErrorBody,
    );
    let defs = palantarr_sdk::reference::rename_generics(g.take_definitions(true));
    let mut schemas = Map::new();
    for (name, mut schema) in defs {
        rewrite_refs(&mut schema);
        schemas.insert(name, schema);
    }
    schemas
}

fn download_paths(not_found: &Value, str_schema: &Value) -> Map<String, Value> {
    let dl_params = || {
        vec![
            path_param("plugin", "Plugin id owning the item."),
            path_param("media_type", "Media type id of the item."),
            path_param("item_id", "Plugin-local item id."),
        ]
    };
    let mut file_params = dl_params();
    file_params.push(path_param("asset_id", "Asset id returned by listItemAssets."));
    let mut bundle_params = dl_params();
    bundle_params.push(query_param("roles", "Comma-separated asset roles to include.", false, str_schema));

    let mut paths = Map::new();
    paths.insert(
        "/api/media/v1/downloads/{plugin}/{media_type}/{item_id}/assets".into(),
        get_op(
            "List downloadable assets for an item",
            "listItemAssets",
            dl_params(),
            json_ok("Downloadable assets for the item", &schema_ref("ItemAssetsView")),
            vec![("404", not_found.clone())],
        ),
    );
    paths.insert(
        "/api/media/v1/downloads/{plugin}/{media_type}/{item_id}/file/{asset_id}".into(),
        get_op(
            "Stream a single media asset (supports HTTP Range)",
            "downloadAssetFile",
            file_params,
            json!({
                "description": "Raw asset byte stream",
                "content": { "application/octet-stream": { "schema": { "type": "string", "format": "binary" } } }
            }),
            vec![
                ("206", json!({ "description": "Partial content for HTTP Range request" })),
                ("404", not_found.clone()),
            ],
        ),
    );
    paths.insert(
        "/api/media/v1/downloads/{plugin}/{media_type}/{item_id}/bundle".into(),
        get_op(
            "Stream a ZIP bundle of an item's assets",
            "downloadAssetBundle",
            bundle_params,
            json!({
                "description": "Streaming STORE-mode ZIP archive",
                "content": { "application/zip": { "schema": { "type": "string", "format": "binary" } } }
            }),
            vec![("404", not_found.clone())],
        ),
    );
    paths
}

fn library_page_params(str_schema: &Value) -> Vec<Value> {
    vec![
        query_param("media_types", "Comma-separated media type ids (omit for all).", false, str_schema),
        query_param("plugins", "Comma-separated plugin ids.", false, str_schema),
        query_param(
            "key",
            "One item, `<plugin>:<media_type>:<id>` (its media type the one asked, unless `media_types` says).",
            false,
            str_schema,
        ),
        query_param(
            "q",
            "Words and terms. A term is `<field>:<value>` (quote a value with spaces: `author:\"Ana Bell\"`) on a \
             filterable field the media types declare: an item one of whose values of it is the value, whole, \
             ignoring case; every term must hold. A tag is a term on a `tags` field (`genre:horror`); `tag` is the \
             user's own. The other words: a case-insensitive substring match against the title, subtitle, \
             aliases, overview, and the values of fields declared as `text` or `tags`.",
            false,
            str_schema,
        ),
        query_param(
            "have",
            "Filter by availability (`yes` or `no`).",
            false,
            &json!({ "type": "string", "enum": ["yes", "no"] }),
        ),
        query_param(
            "shelf",
            "Only what the user started and hasn't finished (`in_progress`) or has finished (`finished`), each row \
             with where they got to (`progress`), or what says when it came in (`added`): the latest first, unless \
             `sort` says otherwise.",
            false,
            &json!({ "type": "string", "enum": ["in_progress", "finished", "added"] }),
        ),
        query_param("sort", "Field id, `title`, `media_type`, `plugin`, or `available`.", false, str_schema),
        query_param(
            "dir",
            "Sort direction (`asc` or `desc`).",
            false,
            &json!({ "type": "string", "enum": ["asc", "desc"] }),
        ),
        query_param("group", "Field id or built-in key to group rows by.", false, str_schema),
        query_param(
            "limit",
            "Page size (1-500, default 100).",
            false,
            &json!({ "type": "integer", "minimum": 1, "maximum": 500 }),
        ),
        query_param("offset", "Zero-based row offset.", false, &json!({ "type": "integer", "minimum": 0 })),
    ]
}

fn discovery_paths(str_schema: &Value, bad_req: &Value) -> Map<String, Value> {
    let media_types_param =
        || query_param("media_types", "Comma-separated media type ids (omit for all).", false, str_schema);
    let date_schema = json!({ "type": "string", "format": "date" });
    let mut paths = Map::new();
    paths.insert(
        "/api/media/v1/search".into(),
        get_op(
            "Search across search-capable plugins",
            "searchMedia",
            vec![query_param("q", "Search query string.", true, str_schema), media_types_param()],
            json_ok("Merged, policy-filtered search results", &schema_ref("MergedSearch")),
            vec![("400", bad_req.clone())],
        ),
    );
    paths.insert(
        "/api/media/v1/calendar".into(),
        get_op(
            "List upcoming and recent calendar entries",
            "getCalendar",
            vec![
                query_param("start", "Start date (YYYY-MM-DD, inclusive).", false, &date_schema),
                query_param("end", "End date (YYYY-MM-DD, inclusive).", false, &date_schema),
                media_types_param(),
            ],
            json_ok("Merged, policy-filtered calendar entries", &schema_ref("MergedCalendar")),
            vec![("400", bad_req.clone())],
        ),
    );
    paths.insert(
        "/api/media/v1/events".into(),
        get_op(
            "Subscribe to live policy-filtered media events (SSE)",
            "streamEvents",
            vec![],
            json!({
                "description": "Server-Sent Events stream of `PluginEvent` JSON payloads",
                "content": { "text/event-stream": { "schema": schema_ref("PluginEvent") } }
            }),
            vec![],
        ),
    );
    let progress_params = vec![
        path_param("plugin", "Plugin id owning the item."),
        path_param("media_type", "Media type id of the item."),
        path_param("item_id", "Plugin-local item id."),
    ];
    let mut put_responses = common_errors();
    put_responses
        .insert("200".into(), json_ok("Progress update broadcast results", &schema_ref("ProgressWriteResult")));
    let mut progress_item = get_op(
        "Read merged playback or reading progress for an item",
        "getItemProgress",
        progress_params.clone(),
        json_ok("Merged progress across all offering plugins", &schema_ref("MergedProgress")),
        vec![],
    );
    if let Some(obj) = progress_item.as_object_mut() {
        obj.insert(
            "put".into(),
            json!({
                "summary": "Record playback or reading progress to all offering plugins",
                "operationId": "putItemProgress",
                "parameters": progress_params,
                "requestBody": {
                    "required": true,
                    "content": { "application/json": { "schema": schema_ref("PlaceReached") } }
                },
                "responses": Value::Object(put_responses)
            }),
        );
    }
    paths.insert("/api/media/v1/progress/{plugin}/{media_type}/{item_id}".into(), progress_item);
    paths
}

fn media_paths() -> Value {
    let str_schema = json!({ "type": "string" });
    let bad_req = json!({
        "description": "Invalid query parameter",
        "content": { "application/json": { "schema": schema_ref("ErrorBody") } }
    });
    let not_found = json!({
        "description": "Plugin, item, or asset not found",
        "content": { "application/json": { "schema": schema_ref("ErrorBody") } }
    });

    let mut paths = Map::new();
    paths.insert(
        "/api/media/v1/openapi.json".into(),
        json!({
            "get": {
                "summary": "OpenAPI 3.1.0 specification for the public media API",
                "operationId": "getOpenApi",
                "security": [],
                "responses": {
                    "200": {
                        "description": "OpenAPI 3.1.0 JSON document",
                        "content": { "application/openapi+json": { "schema": { "type": "object" } } }
                    }
                }
            }
        }),
    );
    paths.insert(
        "/api/media/v1/media-types".into(),
        get_op(
            "List declared media types and merged fields",
            "listMediaTypes",
            vec![],
            json_ok(
                "Merged media types across live plugins",
                &json!({ "type": "array", "items": schema_ref("MediaTypeView") }),
            ),
            vec![],
        ),
    );
    paths.insert(
        "/api/media/v1/library/summary".into(),
        get_op(
            "Counts of items per media type",
            "getLibrarySummary",
            vec![],
            json_ok("Policy-filtered item counts per media type", &schema_ref("LibrarySummary")),
            vec![],
        ),
    );
    paths.insert(
        "/api/media/v1/library/page".into(),
        get_op(
            "Fetch a filtered, sorted, grouped page of the merged library",
            "getLibraryPage",
            library_page_params(&str_schema),
            json_ok("Paged, policy-filtered library response", &schema_ref("LibraryPage")),
            vec![],
        ),
    );
    paths.extend(discovery_paths(&str_schema, &bad_req));
    paths.extend(download_paths(&not_found, &str_schema));
    Value::Object(paths)
}

/// Builds the complete OpenAPI 3.1.0 JSON document for the public media API.
pub fn document() -> Value {
    let schemas = collect_schemas();
    json!({
        "openapi": "3.1.0",
        "info": {
            "title": "Palantarr Public Media API",
            "version": "1.0.0",
            "description": "Versioned, additive media API for external scripts and apps. Exposes merged library, search, calendar, downloadable assets, and live events while keeping admin and plugin-management endpoints internal."
        },
        "security": [{ "bearerAuth": [] }],
        "paths": media_paths(),
        "components": {
            "securitySchemes": {
                "bearerAuth": {
                    "type": "http",
                    "scheme": "bearer",
                    "bearerFormat": "JWT",
                    "description": "OIDC ID/JWT bearer token validated by the deployment's login proxy (oauth2-proxy with --skip-jwt-bearer-tokens)."
                }
            },
            "schemas": schemas
        }
    })
}
