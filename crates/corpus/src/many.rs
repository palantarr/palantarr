//! An upstream with an answer to anything, each of titles never seen before:
//! for what a plugin keeps of many.

use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use palantarr_sdk::testing::{self, Asked};
use serde_json::{Value, json};

use crate::{Answer, recorded_answers, target_of};

/// The fields an upstream names a thing by.
const IDS: [&str; 5] = ["id", "uuid", "guid", "key", "identifier"];

/// As much of a list as an answer has: what's asked is how many titles are
/// kept, not how long one's cast is.
const LISTED: usize = 20;

const PICTURE_BYTES: usize = 100 * 1024;

/// How long a file is: sixteen times all a plugin has (`limits.memory` of
/// `deploy/helm/palantarr-plugin`).
const FILE_BYTES: u64 = 1 << 30;

/// Answers every request as the recording in `<dir>/answers` nearest to it,
/// each thing in it another one than any answered before; a sign-in (OAuth's,
/// by its `grant_type`) with a token, a picture's name with a picture, and
/// what's asked for by a `Range`, as only a file is, with a file. A file it
/// links to elsewhere is here instead.
pub async fn many(dir: impl AsRef<Path>) -> testing::Upstream {
    let answers: Vec<(Answer, usize)> = recorded_answers(&dir.as_ref().join("answers"))
        .into_values()
        .filter(|a| (200..300).contains(&a.status))
        .map(sized)
        .collect();
    let (answers, count) = (Arc::new(answers), AtomicU64::new(0));
    testing::Upstream::start(move |asked| {
        if asked.query.contains("grant_type=") || asked.text().contains("grant_type=") {
            return testing::Answer::json(json!({ "access_token": "t", "token_type": "bearer", "expires_in": 86_400 }));
        }
        if let Some(kind) = palantarr_sdk::content_type_of(&asked.path).filter(|t| t.starts_with("image/")) {
            return testing::Answer::text(kind, vec![1; PICTURE_BYTES]);
        }
        if let Some(asked) = asked.header("range") {
            return file(asked);
        }
        let Some(nearest) = nearest(&answers, asked) else { return testing::Answer::status(404) };
        let mut answer = nearest.clone();
        another(&mut answer.answer, count.fetch_add(1, Ordering::Relaxed) + 1);
        let mut sent = answer.sent();
        sent.body = files_here(&String::from_utf8_lossy(&sent.body), asked.header("host").unwrap_or_default()).into();
        sent
    })
    .await
}

/// `text` with each address of a file, but a picture's, on `host`.
fn files_here(text: &str, host: &str) -> String {
    let mut parts = text.split("://");
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let end = part.find(['"', '\'', '<', '>', ' ', ']', '\\']).unwrap_or(part.len());
        let (named, path) = part[..end].split_once('/').unwrap_or((&part[..end], ""));
        let is_file = palantarr_sdk::content_type_of(path).is_some_and(|t| !t.starts_with("image/"));
        if is_file && let Some(scheme) = ["https", "http"].into_iter().find(|s| out.ends_with(s)) {
            out.truncate(out.len() - scheme.len());
            out.push_str(&format!("http://{host}{}", &part[named.len()..]));
        } else {
            out.push_str(&format!("://{part}"));
        }
    }
    out
}

/// The part `asked` of a file of [`FILE_BYTES`].
fn file(asked: &str) -> testing::Answer {
    match palantarr_sdk::http::byte_range(Some(asked), FILE_BYTES) {
        Err(()) => testing::Answer::status(416),
        Ok(None) => testing::Answer::file("application/octet-stream", FILE_BYTES),
        Ok(Some((from, to))) => testing::Answer::file("application/octet-stream", to - from + 1)
            .with_status(206)
            .with_header("content-range", &format!("bytes {from}-{to}/{FILE_BYTES}")),
    }
}

/// A recording with how long its answer is: counted once, not at each request.
fn sized(a: Answer) -> (Answer, usize) {
    let long = a.answer.to_string().len();
    (a, long)
}

/// The recording with the most of `asked`'s request, from its start; of
/// those alike, the longest.
fn nearest<'a>(answers: &'a [(Answer, usize)], asked: &Asked) -> Option<&'a Answer> {
    let request = format!("{} {} {}", asked.method, target_of(asked), String::from_utf8_lossy(&asked.body));
    let segments = |r: &str| r.split([' ', '?']).nth(1).map_or(0, |path| path.split('/').count());
    let alike = |(a, long): &&(Answer, usize)| {
        let shared = a.request.bytes().zip(request.bytes()).take_while(|(x, y)| x == y).count();
        (segments(&a.request) == segments(&request), shared, *long)
    };
    let method = format!("{} ", asked.method);
    answers.iter().filter(|(a, _)| a.request.starts_with(&method)).max_by_key(alike).map(|(a, _)| a)
}

/// Makes each thing named in `v` the `n`th of its kind, its lists cut to
/// [`LISTED`].
fn another(v: &mut Value, n: u64) {
    match v {
        Value::Array(a) => {
            a.truncate(LISTED);
            a.iter_mut().for_each(|x| another(x, n));
        }
        Value::Object(o) => o.iter_mut().for_each(|(k, x)| match x {
            Value::Number(id) if IDS.contains(&k.as_str()) => {
                if let Some(id) = id.as_u64() {
                    *x = json!(id + n * 100_000);
                }
            }
            Value::String(id) if IDS.contains(&k.as_str()) => *id = another_id(id, n),
            _ => another(x, n),
        }),
        _ => {}
    }
}

/// `id` with its last number another one: a UUID's last part, `OL12W`'s 12.
fn another_id(id: &str, n: u64) -> String {
    let uuid = id.len() == 36 && id.split('-').count() == 5;
    if uuid {
        return format!("{}{n:012}", &id[..24]);
    }
    let end = id.rfind(|c: char| c.is_ascii_digit()).map_or(id.len(), |at| at + 1);
    format!("{}{n:06}{}", &id[..end], &id[end..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_thing_is_another_one_and_its_names_stand() {
        let mut v = json!({ "items": [{ "id": 7, "name": "A 1", "key": "/works/OL12W" }] });
        another(&mut v, 3);
        assert_eq!(v, json!({ "items": [{ "id": 300_007, "name": "A 1", "key": "/works/OL12000003W" }] }));
        let id = "00000000-0000-4000-8000-0000000000ab";
        assert_eq!(another_id(id, 3), "00000000-0000-4000-8000-000000000003");
        assert_eq!(another_id("made-up", 3), "made-up000003");
    }

    #[test]
    fn a_file_linked_to_is_here_and_nothing_else_is() {
        let text = r#"<a href="https://far.example/x"/><enclosure url="https://far.example/d/1.mp3" /> http://b.example/c.jpg"#;
        let here = text.replace("https://far.example/d", "http://127.0.0.1:9/d");
        assert_eq!(files_here(text, "127.0.0.1:9"), here);
    }

    #[test]
    fn a_request_is_answered_as_the_recording_nearest_to_it() {
        let of = |request: &str| sized(Answer::of(request, 200, json!([request])));
        let answers = [of("GET /title/1"), of("GET /title/1/parts"), of("GET /search?q=x"), of("POST /title/1")];
        let asked = |path: &str, query: &str| Asked {
            method: "GET".into(),
            path: path.into(),
            query: query.into(),
            headers: vec![].into_iter().collect(),
            body: vec![],
        };
        let near = |path, query| nearest(&answers, &asked(path, query)).map(|a| a.request.clone()).unwrap();
        assert_eq!(near("/title/99", ""), "GET /title/1");
        assert_eq!(near("/title/99/parts", ""), "GET /title/1/parts");
        assert_eq!(near("/search", "q=other"), "GET /search?q=x");
    }
}
