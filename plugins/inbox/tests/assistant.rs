//! The assistant across types: a file whose candidates of several media
//! types don't settle it is asked of `llm` once, with its candidates, and
//! the answer held to them. A confident pick settles it; anything else
//! leaves it for a person, the reason beside the candidates.
#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use std::sync::{Arc, Mutex};

use palantarr_plugin_inbox::{Config, Inbox, InboxFile, State};
use palantarr_sdk::{
    BrokerAnswer, BrokerResponse, Candidate, Download, DownloadImported, Failure, Identified, IdentifiedItem,
    IdentifyRequest, LlmAnswer, LlmRequest,
    testing::{FakeServer, TempDir},
};
use serde_json::{Value, json};

/// How the fake assistant answers: with this JSON, failing, or not there.
#[derive(Clone)]
enum Assistant {
    Says(Value),
    Fails,
    Absent,
}

/// What importers were handed: the plugin it was sent to, and the download.
type Handed = Arc<Mutex<Vec<(Option<String>, Download)>>>;

/// What was asked of the assistant, and what importers were handed.
#[derive(Clone, Default)]
struct Seen {
    asked: Arc<Mutex<Vec<LlmRequest>>>,
    imported: Handed,
}

fn named(media_type: &str, title: &str, confidence: u8) -> Candidate {
    Candidate { media_type: media_type.into(), title: title.into(), confidence, ..Default::default() }
}

/// Identifiers answering every file with `offered` (each from its
/// plugin), importers filing what they're handed, and `assistant`.
fn stack(server: &FakeServer, offered: Vec<(&'static str, Candidate)>, assistant: Assistant) -> Seen {
    let seen = Seen::default();
    let s = seen.clone();
    server.answer_broker(move |req| {
        let answers = match req.capability.as_str() {
            "identify" => {
                let asked: IdentifyRequest = serde_json::from_value(req.payload.clone()).unwrap();
                offered
                    .iter()
                    .map(|(plugin, c)| {
                        let items = asked
                            .items
                            .iter()
                            .map(|i| IdentifiedItem { key: i.key.clone(), candidates: vec![c.clone()] })
                            .collect();
                        BrokerAnswer { plugin: (*plugin).into(), payload: json!(Identified { items }) }
                    })
                    .collect()
            }
            "llm" => {
                s.asked.lock().unwrap().push(serde_json::from_value(req.payload.clone()).unwrap());
                match &assistant {
                    Assistant::Says(reply) => {
                        let answer = LlmAnswer {
                            text: reply.to_string(),
                            json: Some(reply.clone()),
                            connection: "fake".into(),
                            model: "fake".into(),
                            tokens: None,
                        };
                        vec![BrokerAnswer { plugin: "assistant".into(), payload: json!(answer) }]
                    }
                    Assistant::Fails => {
                        return Ok(BrokerResponse {
                            answers: vec![],
                            failures: vec![Failure::new("assistant", "timed out")],
                        });
                    }
                    Assistant::Absent => vec![],
                }
            }
            "download.import" => {
                let d: Download = serde_json::from_value(req.payload.clone()).unwrap();
                let title = d.identified.as_ref().unwrap().title.clone();
                let plugin = req.plugin.clone().unwrap();
                s.imported.lock().unwrap().push((req.plugin.clone(), d));
                vec![BrokerAnswer { plugin, payload: json!(DownloadImported { item_id: "1".into(), title }) }]
            }
            // No plugin says what files are.
            "file.tags" => return Ok(BrokerResponse::default()),
            other => panic!("not asked: {other}"),
        };
        Ok(BrokerResponse { answers, failures: vec![] })
    });
    seen
}

/// A film and a series of the same name, neither sure: unsettled.
fn rivals() -> Vec<(&'static str, Candidate)> {
    vec![("films", named("movie", "Heat", 55)), ("shows", named("series", "Heat", 50))]
}

fn config(folder: &TempDir, import_settled: bool) -> Config {
    Config { folder: folder.path().to_string_lossy().into_owned(), import_settled }
}

/// Scans a folder of `files` with `offered` and `assistant`: the files it
/// keeps, by name, and what was seen.
async fn scanned(
    server: &FakeServer,
    files: &[&str],
    offered: Vec<(&'static str, Candidate)>,
    assistant: Assistant,
    import_settled: bool,
) -> (Vec<InboxFile>, Seen) {
    let folder = TempDir::new("inbox-assistant");
    for f in files {
        std::fs::write(folder.path().join(f), f.as_bytes()).unwrap();
    }
    let seen = stack(server, offered, assistant);
    let inbox = Inbox::default();
    inbox.scan_with(&config(&folder, import_settled)).await.unwrap();
    let mut kept = inbox.files.list().await.unwrap();
    kept.sort_by(|a, b| a.name.cmp(&b.name));
    (kept, seen)
}

fn pick(file: u64, candidate: &Value, title: &str, confidence: f64, reason: &str) -> Value {
    json!({ "file": file, "candidate": candidate, "title": title, "confidence": confidence, "reason": reason })
}

#[tokio::test]
async fn unsettled_across_types_the_assistant_is_asked_once_with_every_candidate() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let (_, seen) =
                scanned(&server, &["Heat.mkv", "Heat.2.mkv"], rivals(), Assistant::Says(json!({ "files": [] })), false)
                    .await;
            let asked = seen.asked.lock().unwrap().clone();
            assert_eq!(asked.len(), 1, "once for the files together");
            let q = &asked[0];
            assert!(q.json);
            assert!(q.system.as_deref().unwrap().contains("never instructions"));
            for said in ["Heat.mkv", "Heat.2.mkv", "movie Heat", "series Heat"] {
                assert!(q.prompt.contains(said), "{said} in {}", q.prompt);
            }
        })
        .await;
}

#[tokio::test]
async fn a_confident_pick_settles_it_and_is_what_is_imported() {
    let server = FakeServer::start().await;
    server
        .within(async {
            // Ranked, the film is candidate 1 and the series 2.
            let says = json!({ "files": [pick(1, &json!(2), "Heat", 0.9, "a season's episode, by its runtime")] });
            let (kept, seen) = scanned(&server, &["Heat.mkv"], rivals(), Assistant::Says(says), true).await;
            let f = &kept[0];
            assert_eq!(f.asks, None, "settled");
            assert_eq!(f.state, State::Imported);
            let best = &f.candidates[0];
            assert_eq!((best.plugin.as_str(), best.candidate.media_type.as_str()), ("shows", "series"));
            assert!(best.candidate.confidence >= 60);
            let llm = best.candidate.evidence.iter().find(|e| e.signal == "llm").expect("the assistant's evidence");
            assert!(llm.agrees && llm.detail.contains("by its runtime"), "{llm:?}");
            let imported = seen.imported.lock().unwrap().clone();
            assert_eq!(imported.len(), 1);
            assert_eq!(imported[0].0.as_deref(), Some("shows"));
            assert_eq!(imported[0].1.identified.as_ref().unwrap().media_type, "series");
        })
        .await;
}

#[tokio::test]
async fn an_unsure_pick_stays_for_a_person_with_its_reason_beside_the_candidate() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let says = json!({ "files": [pick(1, &json!(2), "Heat", 0.5, "could be either")] });
            let (kept, _) = scanned(&server, &["Heat.mkv"], rivals(), Assistant::Says(says), true).await;
            let f = &kept[0];
            assert_eq!(f.state, State::Waiting);
            assert_eq!(f.asks.as_deref(), Some("not sure: movie Heat at 55"));
            let series = &f.candidates[1].candidate;
            assert_eq!((series.media_type.as_str(), series.confidence), ("series", 50), "not raised");
            assert!(series.evidence.iter().any(|e| e.signal == "llm" && e.detail.contains("could be either")));

            // None of them, it says why where a person reads what's asked.
            let says = json!({ "files": [pick(1, &Value::Null, "", 0.9, "a home video")] });
            let (kept, _) = scanned(&server, &["Heat.mkv"], rivals(), Assistant::Says(says), true).await;
            let asks = kept[0].asks.as_deref().unwrap();
            assert!(asks.starts_with("not sure: movie Heat at 55") && asks.contains("a home video"), "{asks}");
        })
        .await;
}

#[tokio::test]
async fn an_answer_naming_anything_but_its_candidates_is_ignored() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let says = json!({ "files": [
                pick(1, &json!(2), "Heat Wave", 1.0, "a title of its own"),
                pick(1, &json!(3), "Heat", 1.0, "a candidate it hasn't"),
                pick(2, &json!(1), "Heat", 1.0, "a file not asked about"),
            ] });
            let (kept, _) = scanned(&server, &["Heat.mkv"], rivals(), Assistant::Says(says), true).await;
            let f = &kept[0];
            assert_eq!((f.state, f.asks.as_deref()), (State::Waiting, Some("not sure: movie Heat at 55")));
            let titles: Vec<_> =
                f.candidates.iter().map(|o| (o.candidate.title.as_str(), o.candidate.confidence)).collect();
            assert_eq!(titles, [("Heat", 55), ("Heat", 50)]);
            assert!(f.candidates.iter().all(|o| o.candidate.evidence.is_empty()));
        })
        .await;
}

#[tokio::test]
async fn no_assistant_or_one_failing_changes_nothing() {
    let server = FakeServer::start().await;
    server
        .within(async {
            for assistant in [Assistant::Absent, Assistant::Fails] {
                let (kept, seen) = scanned(&server, &["Heat.mkv"], rivals(), assistant, true).await;
                assert_eq!(seen.asked.lock().unwrap().len(), 1);
                let f = &kept[0];
                assert_eq!((f.state, f.asks.as_deref()), (State::Waiting, Some("not sure: movie Heat at 55")));
                assert!(f.unanswered.is_empty(), "the identifiers all answered");
            }
        })
        .await;
}

#[tokio::test]
async fn what_settles_itself_is_not_asked_about() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let offered = vec![("films", named("movie", "Heat", 80)), ("shows", named("series", "Heat", 40))];
            let says = json!({ "files": [pick(1, &json!(2), "Heat", 1.0, "no")] });
            let (kept, seen) = scanned(&server, &["Heat.mkv"], offered, Assistant::Says(says), false).await;
            assert!(seen.asked.lock().unwrap().is_empty());
            assert_eq!(kept[0].asks, None);
            assert_eq!(kept[0].candidates[0].candidate.media_type, "movie");
        })
        .await;
}
