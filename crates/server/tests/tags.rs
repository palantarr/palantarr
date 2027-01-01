//! Tags across media types, through a real server from fake plugins: a
//! field of kind `tags` is a tag, its id the prefix, and the library page
//! takes `<prefix>:<value>` terms in `q`. A user's own tags (`tag`) are
//! theirs alone, on an item by its `external_ids`.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use std::collections::BTreeMap;

use async_trait::async_trait;
use palantarr_sdk::{
    Field, Item, LibraryQuery, Manifest, MediaType, OfferedCapability,
    runtime::{Plugin, PluginError},
    service,
};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

fn item(id: &str, media_type: &str, title: &str, ids: &[(&str, &str)], fields: Value) -> Item {
    Item {
        id: id.into(),
        media_type: media_type.into(),
        title: title.into(),
        available: true,
        fields: serde_json::from_value::<BTreeMap<String, Value>>(fields).unwrap(),
        external_ids: ids.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect(),
        ..Default::default()
    }
}

/// A plugin of one media type, its declared fields and its library.
struct Shelf {
    id: &'static str,
    media_type: MediaType,
    items: Vec<Item>,
}

#[async_trait]
impl Plugin for Shelf {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: self.id.into(),
            name: self.id.into(),
            version: "0".into(),
            media_types: vec![self.media_type.clone()],
            offers: vec![OfferedCapability::new(service::LIBRARY)],
            ..Default::default()
        }
    }

    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        Ok(self.items.clone())
    }
}

/// Films (genre, director), books (genre, author) and games (neither).
async fn server() -> common::Server {
    let s = common::Server::start(None, true).await;
    let films = Shelf {
        id: "films",
        media_type: MediaType::new("film", "Films")
            .field(Field::genre())
            .field(Field::director())
            .field(Field::tag())
            .browsed_by("tag"),
        items: vec![
            item(
                "1",
                "film",
                "Night Fog",
                &[("filmref", "1")],
                json!({"genre": ["Horror", "Drama"], "director": ["Ana Bell"]}),
            ),
            item("2", "film", "Sunny Days", &[("filmref", "2")], json!({"genre": ["Comedy"]})),
        ],
    };
    let books = Shelf {
        id: "books",
        media_type: MediaType::new("book", "Books").field(Field::genre()).field(Field::author()),
        items: vec![
            item(
                "a",
                "book",
                "Dark Pages",
                &[("isbn", "111")],
                json!({"genre": ["Horror"], "author": ["Ana Bell", "Cy Doe"]}),
            ),
            item("b", "book", "Light Reading", &[("isbn", "222")], json!({"genre": ["Comedy"], "author": ["Bo Lee"]})),
        ],
    };
    let games = Shelf {
        id: "games",
        media_type: MediaType::new("game", "Games").field(Field::year()),
        items: vec![
            item("x", "game", "Level:Up", &[], json!({"year": 2020})),
            item("y", "game", "Horror Night", &[("gameref", "y")], json!({"year": 2021})),
        ],
    };
    for p in [films, books, games] {
        assert!(s.register(p, None).await.status().is_success());
    }
    s
}

fn http(method: Method, url: String, user: &str) -> reqwest::RequestBuilder {
    reqwest::Client::new().request(method, url).header("X-Auth-Request-Email", user)
}

/// The page `query` asks for, as `user`.
async fn page(s: &common::Server, user: &str, query: &[(&str, &str)]) -> Value {
    let r = http(Method::GET, format!("{}/api/v1/library/page", s.ui), user).query(query).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    r.json().await.unwrap()
}

fn titles(p: &Value) -> Vec<&str> {
    p["rows"].as_array().unwrap().iter().map(|r| r["title"].as_str().unwrap()).collect()
}

const ADA: &str = "ada@example.com";
const BO: &str = "bo@example.com";

#[tokio::test]
async fn a_tag_finds_its_items_of_every_type_declaring_its_prefix() {
    let s = server().await;
    let p = page(&s, ADA, &[("q", "genre:horror")]).await;
    // Not the game titled so: games declare no genre.
    assert_eq!(titles(&p), ["Dark Pages", "Night Fog"]);
    assert_eq!(p["facets"]["media_types"], json!({"book": 1, "film": 1}));
    // Within the types asked.
    assert_eq!(titles(&page(&s, ADA, &[("q", "genre:horror"), ("media_types", "book")]).await), ["Dark Pages"]);
    // Prefix and value ignoring case; the value whole.
    assert_eq!(titles(&page(&s, ADA, &[("q", "GENRE:HORROR")]).await), ["Dark Pages", "Night Fog"]);
    assert_eq!(page(&s, ADA, &[("q", "genre:horr")]).await["total"], 0);
}

#[tokio::test]
async fn a_quoted_value_has_spaces_and_a_prefix_is_its_own_field() {
    let s = server().await;
    // Ana Bell directed the film and wrote the book: only the book's author.
    assert_eq!(titles(&page(&s, ADA, &[("q", "author:\"ana bell\"")]).await), ["Dark Pages"]);
    assert_eq!(titles(&page(&s, ADA, &[("q", "director:\"Ana Bell\"")]).await), ["Night Fog"]);
}

#[tokio::test]
async fn terms_are_all_asked_and_plain_words_search_the_title() {
    let s = server().await;
    assert_eq!(titles(&page(&s, ADA, &[("q", "genre:horror author:\"cy doe\"")]).await), ["Dark Pages"]);
    // The same prefix twice: both its values.
    assert_eq!(titles(&page(&s, ADA, &[("q", "genre:horror genre:drama")]).await), ["Night Fog"]);
    assert_eq!(titles(&page(&s, ADA, &[("q", "genre:horror night")]).await), ["Night Fog"]);
    // A word with a colon that's no declared field's is a word.
    assert_eq!(titles(&page(&s, ADA, &[("q", "level:up")]).await), ["Level:Up"]);
    // A term and the filter by a field are one: both asked.
    assert_eq!(titles(&page(&s, ADA, &[("q", "genre:horror"), ("filter.genre", "drama")]).await), ["Night Fog"]);
}

#[tokio::test]
async fn a_tags_values_are_counted_across_the_types_over_the_other_terms() {
    let s = server().await;
    let p = page(&s, ADA, &[("q", "genre:horror")]).await;
    // Every type's genres, its own term aside; the authors of what's shown.
    assert_eq!(p["facets"]["fields"]["genre"], json!({"Comedy": 2, "Drama": 1, "Horror": 2}));
    assert_eq!(p["facets"]["fields"]["author"], json!({"Ana Bell": 1, "Cy Doe": 1}));
}

/// `user` tags (or untags) the item of `media_type` with `ids` as `tag`.
async fn tagging(
    s: &common::Server,
    method: Method,
    user: &str,
    tag: &str,
    media_type: &str,
    ids: Value,
) -> StatusCode {
    let body = json!({"media_type": media_type, "external_ids": ids});
    let url = format!("{}/api/v1/tags/{}", s.ui, palantarr_sdk::http::encode_component(tag));
    http(method, url, user).json(&body).send().await.unwrap().status()
}

async fn tags_of(s: &common::Server, user: &str) -> Value {
    http(Method::GET, format!("{}/api/v1/tags", s.ui), user).send().await.unwrap().json().await.unwrap()
}

#[tokio::test]
async fn a_users_own_tags_are_theirs_and_filter_like_any() {
    let s = server().await;
    let put = tagging(&s, Method::PUT, ADA, "watch with kids", "film", json!({"filmref": "2"})).await;
    assert_eq!(put, StatusCode::NO_CONTENT);
    // Put again, ignoring case: still one.
    assert_eq!(tagging(&s, Method::PUT, ADA, "Watch With Kids", "film", json!({"filmref": "2"})).await.as_u16(), 204);
    assert_eq!(tagging(&s, Method::PUT, ADA, "cosy", "book", json!({"isbn": "222", "other": "9"})).await.as_u16(), 204);
    assert_eq!(tags_of(&s, ADA).await, json!({"tags": ["cosy", "watch with kids"]}));
    assert_eq!(tags_of(&s, BO).await, json!({"tags": []}));

    let p = page(&s, ADA, &[("q", "tag:\"watch with kids\"")]).await;
    assert_eq!(titles(&p), ["Sunny Days"]);
    assert_eq!(p["rows"][0]["fields"]["tag"], json!(["watch with kids"]));
    // Declared for every type by the server, so it's a term and a facet.
    assert!(p["fields"].as_array().unwrap().iter().any(|f| f["id"] == "tag" && f["kind"] == "tags"));
    let all = page(&s, ADA, &[]).await;
    assert_eq!(all["facets"]["fields"]["tag"], json!({"cosy": 1, "watch with kids": 1}));
    assert_eq!(titles(&page(&s, ADA, &[("q", "tag:cosy genre:comedy")]).await), ["Light Reading"]);

    // Another user sees none of them.
    let theirs = page(&s, BO, &[("q", "tag:\"watch with kids\"")]).await;
    assert_eq!(theirs["total"], 0);
    let rows = page(&s, BO, &[]).await;
    assert!(rows["rows"].as_array().unwrap().iter().all(|r| r["fields"].get("tag").is_none()));

    // Untagged by any of its ids.
    assert_eq!(
        tagging(&s, Method::DELETE, ADA, "watch with kids", "film", json!({"filmref": "2"})).await.as_u16(),
        204
    );
    assert_eq!(page(&s, ADA, &[("q", "tag:\"watch with kids\"")]).await["total"], 0);
    assert_eq!(tags_of(&s, ADA).await, json!({"tags": ["cosy"]}));
}

#[tokio::test]
async fn a_library_browsed_by_tags_has_each_users_own() {
    let s = server().await;
    for (tag, id) in [("cosy", "2"), ("loud", "1")] {
        assert_eq!(tagging(&s, Method::PUT, ADA, tag, "film", json!({ "filmref": id })).await.as_u16(), 204);
    }
    let browsed = async |user: &str| -> Value {
        let r = http(Method::GET, format!("{}/api/v1/library/summary", s.ui), user).send().await.unwrap();
        let summary: Value = r.json().await.unwrap();
        summary["counts"].as_array().unwrap().iter().find(|c| c["media_type"] == "film").unwrap()["browse"].clone()
    };
    let values = json!([{ "value": "cosy", "total": 1 }, { "value": "loud", "total": 1 }]);
    assert_eq!(browsed(ADA).await, json!({ "field": "tag", "values": values, "more": 0 }));
    assert_eq!(browsed(BO).await, Value::Null);
}

#[tokio::test]
async fn a_tag_is_on_the_item_its_ids_name_of_its_type() {
    let s = server().await;
    // The same id of another type is another item.
    assert_eq!(tagging(&s, Method::PUT, ADA, "mine", "book", json!({"filmref": "1"})).await.as_u16(), 204);
    assert_eq!(page(&s, ADA, &[("q", "tag:mine")]).await["total"], 0);
    // An item without ids can't be told apart: nothing to tag it by.
    assert_eq!(tagging(&s, Method::PUT, ADA, "mine", "game", json!({})).await, StatusCode::BAD_REQUEST);
    assert_eq!(tagging(&s, Method::PUT, ADA, " ", "film", json!({"filmref": "1"})).await, StatusCode::BAD_REQUEST);
}
