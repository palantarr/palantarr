//! A large library's first scan and the catalogue: a scan asks it at most
//! a budget of calls, stops once it doesn't answer (its limit, an outage),
//! keeps what it found, says how many files wait, and leaves them for a
//! later scan without spending their tries.
#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

use chrono::{DateTime, Duration, Utc};
use palantarr_manager::{
    Asking, CALLS_PER_SCAN, Collection, Described, History, IDENTIFY_TRIES, Identifying, Named, Scan, Title as _,
};
use palantarr_sdk::{BrokerAnswer, BrokerResponse, Candidate, Failure, IdentifyItem, Why, testing::FakeServer};
use serde_json::json;

/// How a fake catalogue answers its `n`th search (from 0) for `query`.
type Answers = dyn Fn(usize, &str) -> Result<BrokerResponse, String> + Send + Sync;

/// A server whose catalogue answers searches as `answers` says, and whose
/// hints provider answers nothing it knows: the searches asked, and the
/// items each hints call asked about.
async fn server(answers: Arc<Answers>) -> (FakeServer, Arc<AtomicUsize>, Arc<Mutex<Vec<usize>>>) {
    let server = FakeServer::start().await;
    let (searched, hinted) = (Arc::new(AtomicUsize::new(0)), Arc::new(Mutex::new(vec![])));
    let (counted, seen) = (searched.clone(), hinted.clone());
    server.answer_broker(move |req| match req.capability.as_str() {
        "catalogue.search" => answers(counted.fetch_add(1, Ordering::SeqCst), req.payload["query"].as_str().unwrap()),
        "identify.hints" => {
            seen.lock().unwrap().push(req.payload["items"].as_array().unwrap().len());
            Ok(BrokerResponse {
                answers: vec![BrokerAnswer { plugin: "hints".into(), payload: json!({ "items": [] }) }],
                failures: vec![],
            })
        }
        _ => Ok(BrokerResponse::default()),
    });
    (server, searched, hinted)
}

/// The catalogue's one title called `query`, with ids.
fn found(query: &str) -> Result<BrokerResponse, String> {
    let title =
        json!({ "items": [{ "id": query, "media_type": "book", "title": query, "external_ids": { "isbn": query } }] });
    Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: "cat".into(), payload: title }], failures: vec![] })
}

/// The catalogue failing, as the server says it: `why`.
fn refused(why: &str) -> Result<BrokerResponse, String> {
    Ok(BrokerResponse { answers: vec![], failures: vec![Failure::new("cat", why)] })
}

/// The catalogue answering every search as the server says it: `why`, said
/// as `error`.
fn failing(error: &str, why: Why) -> Result<BrokerResponse, String> {
    Ok(BrokerResponse { answers: vec![], failures: vec![Failure::because("cat", error, why)] })
}

/// `count` new files, `t0.epub` on.
fn new_files(count: usize) -> Vec<Option<palantarr_manager::OnDisk>> {
    (0..count).map(|n| Some((format!("t{n}.epub").into(), Default::default()))).collect()
}

/// Names each file a book of its name, sure of it.
fn name(item: &IdentifyItem) -> Option<Candidate> {
    let title = item.name.trim_end_matches(".epub").to_owned();
    Some(Candidate { media_type: "book".into(), title, confidence: 90, ..Default::default() })
}

/// The catalogue's ids each scanned file came to (none: none).
fn ids(scanned: &[Scan]) -> Vec<Option<String>> {
    scanned
        .iter()
        .map(|s| match s {
            Scan::New(Some(c)) => c.external_ids.get("isbn").cloned(),
            other => panic!("every file is new and named: {other:?}"),
        })
        .collect()
}

/// A catalogue that stops answering partway through a first scan (rate
/// limited: a 429, saying when to ask again or not; or the server failing
/// to reach it) is asked no more that scan: the scan doesn't fail, keeps
/// the files it identified, keeps the rest by their names, and says how
/// many wait on what.
#[tokio::test]
async fn a_catalogue_limiting_a_first_scan_partway_is_asked_no_more_that_scan() {
    let limits = [
        ("a 429", refused("upstream: HTTP 429 Too Many Requests"), "cat: upstream: HTTP 429 Too Many Requests"),
        (
            "a 429 saying when",
            refused("upstream: rate limited: asked to wait until 2026-12-14T12:00:00Z"),
            "cat: upstream: rate limited: asked to wait until 2026-12-14T12:00:00Z",
        ),
        ("the server failing", Err("catalogue unreachable".into()), "server: HTTP 500: catalogue unreachable"),
    ];
    for (case, limit, why) in limits {
        let answers = move |n, query: &str| if n < 10 { found(query) } else { limit.clone() };
        let (server, searched, _) = server(Arc::new(answers)).await;
        let files = new_files(40);
        let history = History::default();
        let mut asking = Asking::scan(&history);
        let mut failures = vec![];
        let scanned = server
            .within(palantarr_manager::scan_files("books", "book", &files, &history, name, &mut asking, &mut failures))
            .await
            .unwrap();

        // Ten answered, one refused, and none after.
        assert_eq!(searched.load(Ordering::SeqCst), 11, "{case}");
        let ids = ids(&scanned);
        assert!(ids[..10].iter().all(Option::is_some), "{case}: what it found is kept: {ids:?}");
        assert!(ids[10..].iter().all(Option::is_none), "{case}: the rest kept by name: {ids:?}");
        assert!(failures.is_empty(), "{case}: a limit fails nothing: {failures:?}");
        let said = asking.identifying();
        assert_eq!(
            said,
            Identifying {
                asked: 40,
                identified: 10,
                waiting: 30,
                waiting_on: Some(format!("the catalogue ({why})")),
                ..Default::default()
            },
            "{case}"
        );
        assert_eq!(
            said.said().unwrap(),
            format!("Identified 10 of 40 file(s); 30 waiting on the catalogue ({why})."),
            "{case}"
        );
    }
}

/// A file kept by its name while the catalogue couldn't be asked about it
/// keeps its tries: a scan that couldn't ask hasn't tried. Each such scan
/// asks once, not once a file.
#[tokio::test]
async fn a_scan_that_couldnt_ask_the_catalogue_spends_no_tries() {
    let up = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let answering = up.clone();
    let (server, searched, _) = server(Arc::new(move |_, query| match answering.load(Ordering::SeqCst) {
        true => found(query),
        false => refused("upstream: HTTP 429 Too Many Requests"),
    }))
    .await;
    let named = |title: &str| Named { title: title.into(), ..Default::default() };
    let kept = [("a.epub".into(), named("a")), ("b.epub".into(), named("b")), ("c.epub".into(), named("c"))];
    server
        .within(async {
            for scan in 1..=IDENTIFY_TRIES + 1 {
                let mut asking = Asking::scan(&History::default());
                let again = palantarr_manager::identified_again("book", &kept, name, &mut asking).await.unwrap();
                assert_eq!(again, [None, None, None]);
                assert_eq!(searched.load(Ordering::SeqCst), scan as usize, "once a scan");
                assert_eq!((asking.identifying().identified, asking.identifying().waiting), (0, 3));
            }
            up.store(true, Ordering::SeqCst);
            let found =
                palantarr_manager::identified_again("book", &kept, name, &mut Asking::scan(&History::default()))
                    .await
                    .unwrap();
            let ids: Vec<_> =
                found.iter().map(|c| c.as_ref().and_then(|c| c.external_ids.get("isbn").cloned())).collect();
            assert_eq!(ids, [Some("a".into()), Some("b".into()), Some("c".into())], "every try still there");
        })
        .await;
}

/// A first scan of more files than a scan's catalogue calls makes those
/// calls and no more: the rest wait, kept by their names, not read or sent
/// for hints; a later scan identifies them, without spending their tries
/// for the scans they waited.
#[tokio::test]
async fn a_first_scan_bigger_than_a_scans_calls_spreads_over_scans() {
    let more = 30;
    let (server, searched, hinted) = server(Arc::new(|_, query| found(query))).await;
    let files = new_files(CALLS_PER_SCAN + more);
    server
        .within(async {
            let mut asking = Asking::scan(&History::default());
            let scanned = palantarr_manager::scan_files(
                "books",
                "book",
                &files,
                &History::default(),
                name,
                &mut asking,
                &mut vec![],
            )
            .await
            .unwrap();
            assert_eq!(searched.load(Ordering::SeqCst), CALLS_PER_SCAN);
            assert_eq!(hinted.lock().unwrap().iter().sum::<usize>(), CALLS_PER_SCAN, "only those asked about");
            let ids = ids(&scanned);
            assert_eq!(ids.iter().filter(|i| i.is_some()).count(), CALLS_PER_SCAN);
            assert!(ids[CALLS_PER_SCAN..].iter().all(Option::is_none), "the rest kept by name");
            let said = asking.identifying();
            assert_eq!(
                said.said().unwrap(),
                format!(
                    "Identified {CALLS_PER_SCAN} of {} file(s); {more} waiting on this scan's {CALLS_PER_SCAN} \
                     catalogue calls.",
                    CALLS_PER_SCAN + more
                )
            );

            // The next scan: those kept by name, identified.
            let kept: Vec<_> = (CALLS_PER_SCAN..CALLS_PER_SCAN + more)
                .map(|n| (format!("t{n}.epub").into(), Named { title: format!("t{n}"), ..Default::default() }))
                .collect();
            let mut asking = Asking::scan(&History::default());
            let again = palantarr_manager::identified_again("book", &kept, name, &mut asking).await.unwrap();
            assert!(again.iter().all(Option::is_some), "{again:?}");
            assert_eq!(asking.identifying(), Identifying { asked: more, identified: more, ..Default::default() });
            assert_eq!(asking.identifying().said(), None, "none waiting: nothing said");
        })
        .await;
}

/// A catalogue not set up is no answer, not one to wait for: the files
/// are kept by their names, and their tries spent, as with one that
/// doesn't know them.
#[tokio::test]
async fn a_catalogue_not_set_up_is_not_waited_on() {
    let (server, searched, _) = server(Arc::new(|_, _| {
        Ok(BrokerResponse { answers: vec![], failures: vec![Failure::not_set_up("cat", "no key")] })
    }))
    .await;
    let files = new_files(3);
    let mut asking = Asking::scan(&History::default());
    let scanned = server
        .within(palantarr_manager::scan_files(
            "books",
            "book",
            &files,
            &History::default(),
            name,
            &mut asking,
            &mut vec![],
        ))
        .await
        .unwrap();
    assert_eq!(ids(&scanned), [None, None, None]);
    assert_eq!(searched.load(Ordering::SeqCst), 3);
    assert_eq!(asking.identifying(), Identifying { asked: 3, identified: 3, ..Default::default() });
}

/// Scans `files` once, as a manager with `history` does: what they came
/// to, and how the identifying went.
async fn scanned_once(
    server: &FakeServer,
    files: &[Option<palantarr_manager::OnDisk>],
    history: &History,
) -> (Vec<Scan>, Identifying) {
    let mut asking = Asking::scan(history);
    let scanned = server
        .within(palantarr_manager::scan_files("books", "book", files, history, name, &mut asking, &mut vec![]))
        .await
        .unwrap();
    (scanned, asking.identifying())
}

/// A catalogue limiting palantarr until a time it names isn't asked again
/// before then: the scans in between ask nothing and say until when; the
/// first scan after it asks again.
#[tokio::test]
async fn a_catalogue_limiting_until_a_time_isnt_asked_again_before_it() {
    // Limiting until when, while it limits.
    let limit: Arc<Mutex<Option<DateTime<Utc>>>> = Arc::new(Mutex::new(Some(Utc::now() + Duration::hours(1))));
    let limiting = limit.clone();
    let (server, searched, _) = server(Arc::new(move |_, query: &str| match *limiting.lock().unwrap() {
        Some(until) => failing("upstream: Shelf returned HTTP 429", Why::limited(Some(until))),
        None => found(query),
    }))
    .await;
    let files = new_files(3);
    let history = History::default();

    let (scanned, said) = scanned_once(&server, &files, &history).await;
    assert_eq!(ids(&scanned), [None, None, None], "kept by name");
    assert_eq!(searched.load(Ordering::SeqCst), 1);
    let at = limit.lock().unwrap().unwrap().format("%Y-%m-%d %H:%M:%S UTC");
    let waiting = format!("Identified 0 of 3 file(s); 3 waiting on the catalogue, limiting requests until {at}.");
    assert_eq!(said.said().unwrap(), waiting);

    // Before then: not asked, and said so.
    let (scanned, said) = scanned_once(&server, &files, &history).await;
    assert_eq!(ids(&scanned), [None, None, None]);
    assert_eq!(searched.load(Ordering::SeqCst), 1, "not asked before it said");
    assert_eq!(said.said().unwrap(), waiting);

    // Another manager heard nothing of it: its scan asks.
    scanned_once(&server, &files, &History::default()).await;
    assert_eq!(searched.load(Ordering::SeqCst), 2);

    // Limited until a time now past: the next scan asks.
    *limit.lock().unwrap() = Some(Utc::now());
    let history = History::default();
    let (_, said) = scanned_once(&server, &files, &history).await;
    assert_eq!((said.waiting, searched.load(Ordering::SeqCst)), (3, 3), "{said:?}");
    *limit.lock().unwrap() = None;
    let (scanned, said) = scanned_once(&server, &files, &history).await;
    assert_eq!((said.waiting, searched.load(Ordering::SeqCst)), (0, 6), "asked again: {said:?}");
    assert!(ids(&scanned).iter().all(Option::is_some), "{scanned:?}");
}

/// A catalogue refusing palantarr's key isn't waited on as an outage: the
/// scan stops asking, spends no file's tries, and says an admin must act.
#[tokio::test]
async fn a_catalogue_refusing_the_key_spends_no_tries_and_says_an_admin_acts() {
    let refusing = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let still = refusing.clone();
    let (server, searched, _) = server(Arc::new(move |_, query| match still.load(Ordering::SeqCst) {
        true => failing("upstream: Shelf returned HTTP 401", Why::refused()),
        false => found(query),
    }))
    .await;
    let named = |title: &str| Named { title: title.into(), ..Default::default() };
    let kept = [("a.epub".into(), named("a")), ("b.epub".into(), named("b"))];
    let history = History::default();
    server
        .within(async {
            for scan in 1..=IDENTIFY_TRIES + 1 {
                let mut asking = Asking::scan(&history);
                let again = palantarr_manager::identified_again("book", &kept, name, &mut asking).await.unwrap();
                assert_eq!(again, [None, None]);
                assert_eq!(searched.load(Ordering::SeqCst), scan as usize, "once a scan");
                let said = asking.identifying();
                assert_eq!((said.identified, said.waiting, said.waiting_on.as_deref()), (0, 2, None), "{said:?}");
                assert_eq!(
                    said.said().unwrap(),
                    "Identified 0 of 2 file(s); 2 not identified: the catalogue refused palantarr's key \
                     (cat: upstream: Shelf returned HTTP 401): an admin sets a working one in its settings."
                );
            }
            // Its key set right: every try still there.
            refusing.store(false, Ordering::SeqCst);
            let found = palantarr_manager::identified_again("book", &kept, name, &mut Asking::scan(&history)).await;
            assert!(found.unwrap().iter().all(Option::is_some));
        })
        .await;
}

// --- Details: a scanned title's lookup ---

/// A book a scan keeps, as a manager's record is.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
struct Tome {
    id: String,
    #[serde(flatten)]
    about: Described,
    #[serde(default)]
    asked_as: Vec<String>,
    #[serde(default)]
    monitored: bool,
    #[serde(default)]
    updated_at: String,
}

palantarr_manager::requestable_record!(Tome as "tomes");

impl palantarr_manager::Title for Tome {
    fn to_item(&self) -> palantarr_sdk::Item {
        self.about.item(&self.id, "book")
    }
    fn external_ids(&self) -> &std::collections::BTreeMap<String, String> {
        &self.about.external_ids
    }
    fn in_library(&self) -> bool {
        true
    }
    const WORDS: &'static [&'static str] = &["title"];
}

/// A book kept with the catalogue's id `isbn`, scanned and identified,
/// with no details yet.
fn tome(isbn: &str) -> Tome {
    let external_ids = [("isbn".to_owned(), isbn.to_owned())].into();
    Tome {
        id: isbn.into(),
        about: Described { title: format!("t{isbn}"), external_ids, ..Default::default() },
        ..Default::default()
    }
}

/// How a fake catalogue answers its `n`th lookup (from 0) for the ids it's
/// asked by.
type Lookups = dyn Fn(usize, &serde_json::Value) -> Result<BrokerResponse, String> + Send + Sync;

/// A server whose catalogue finds every search's one title
/// ([`found`]) and answers lookups as `lookups` says: the calls made to it,
/// and the lookups among them.
async fn looking_up(lookups: Arc<Lookups>) -> (FakeServer, Arc<AtomicUsize>, Arc<AtomicUsize>) {
    let server = FakeServer::start().await;
    let (calls, looked) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let (called, counted) = (calls.clone(), looked.clone());
    server.answer_broker(move |req| match req.capability.as_str() {
        "catalogue.search" => {
            called.fetch_add(1, Ordering::SeqCst);
            found(req.payload["query"].as_str().unwrap())
        }
        "catalogue.lookup" => {
            called.fetch_add(1, Ordering::SeqCst);
            lookups(counted.fetch_add(1, Ordering::SeqCst), &req.payload["external_ids"])
        }
        _ => Ok(BrokerResponse::default()),
    });
    (server, calls, looked)
}

/// The catalogue's lookup of the book its ids name: its tags (an author,
/// and a count that isn't a list of names), its genres and an overview,
/// under another title than the one kept.
fn described(ids: &serde_json::Value) -> Result<BrokerResponse, String> {
    let isbn = ids["isbn"].as_str().unwrap();
    let item = json!({ "id": isbn, "media_type": "book", "title": format!("The {isbn}"), "external_ids": { "isbn": isbn, "shelf": format!("s{isbn}") },
        "overview": "A tale.", "genres": ["Mystery"], "fields": { "author": ["Ana Bell"], "pages": 300 } });
    Ok(BrokerResponse {
        answers: vec![BrokerAnswer { plugin: "cat".into(), payload: json!({ "item": item }) }],
        failures: vec![],
    })
}

/// Looks up the details of the books kept, as one scan with `history` does
/// after identifying: how it went.
async fn detailed_once(server: &FakeServer, history: &History) -> Identifying {
    let mut asking = Asking::scan(history);
    server.within(Collection::<Tome>::default().look_up_details("book", &mut asking)).await.unwrap();
    asking.identifying()
}

/// The books kept, by id.
async fn tomes(server: &FakeServer) -> Vec<Tome> {
    let mut kept = server.within(Collection::<Tome>::default().list()).await.unwrap();
    kept.sort_by(|a, b| a.id.cmp(&b.id));
    kept
}

/// A title a scan identified, with the catalogue's ids and no details, is
/// looked up by them as a request's is, and keeps its tags (the lists of
/// names) and what it lacked (an overview, genres, other ids); its title
/// stays its own. It isn't asked again by later scans.
#[tokio::test]
async fn a_scanned_identified_title_gains_its_lookups_tags_once() {
    let (server, calls, _) = looking_up(Arc::new(|_, ids| described(ids))).await;
    server.within(Collection::<Tome>::default().put(&tome("1"))).await.unwrap();
    let history = History::default();

    let said = detailed_once(&server, &history).await;
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(said, Identifying { looked_up: 1, ..Default::default() });
    assert_eq!(said.said(), None, "none waiting: nothing said");
    let kept = &tomes(&server).await[0];
    assert_eq!(kept.about.catalogue_tags, [("author".to_owned(), vec!["Ana Bell".to_owned()])].into());
    assert_eq!((kept.about.title.as_str(), kept.about.overview.as_deref()), ("t1", Some("A tale.")));
    assert_eq!(kept.about.genres, ["Mystery"]);
    assert_eq!(kept.about.external_ids.get("shelf").map(String::as_str), Some("s1"));
    let item = kept.to_item();
    assert_eq!(item.fields["author"], json!(["Ana Bell"]), "the library shows it");

    let said = detailed_once(&server, &history).await;
    assert_eq!(calls.load(Ordering::SeqCst), 1, "its tags fetched: not asked again");
    assert_eq!(said, Identifying::default());
}

/// A catalogue answering a lookup without the title has been asked: not
/// again. One not set up hasn't: the scan asks no more, and once it's set
/// up a later scan looks the title up.
#[tokio::test]
async fn a_lookup_the_catalogue_answered_isnt_asked_again_and_one_not_set_up_waits() {
    let answering = Arc::new(std::sync::atomic::AtomicU8::new(0));
    let now = answering.clone();
    let (server, calls, _) = looking_up(Arc::new(move |_, ids| match now.load(Ordering::SeqCst) {
        0 => Ok(BrokerResponse { answers: vec![], failures: vec![Failure::not_set_up("cat", "no key")] }),
        1 => Ok(BrokerResponse::default()),
        2 => described(ids),
        _ => Ok(BrokerResponse {
            answers: vec![BrokerAnswer { plugin: "cat".into(), payload: json!({}) }],
            failures: vec![],
        }),
    }))
    .await;
    for isbn in ["1", "2"] {
        server.within(Collection::<Tome>::default().put(&tome(isbn))).await.unwrap();
    }
    let history = History::default();

    assert_eq!(detailed_once(&server, &history).await, Identifying::default(), "not set up: nothing to wait on");
    assert_eq!(calls.load(Ordering::SeqCst), 1, "not set up: asked once, not once a title");
    answering.store(1, Ordering::SeqCst);
    assert_eq!(detailed_once(&server, &history).await, Identifying::default(), "none offering it: the same");
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert!(tomes(&server).await.iter().all(|t| t.about.catalogue_tags.is_empty()));

    answering.store(2, Ordering::SeqCst);
    assert_eq!(detailed_once(&server, &history).await.looked_up, 2);
    assert_eq!(calls.load(Ordering::SeqCst), 4);
    assert!(tomes(&server).await.iter().all(|t| !t.about.catalogue_tags.is_empty()));

    // Answered without it: asked, and not again.
    server.within(Collection::<Tome>::default().put(&tome("3"))).await.unwrap();
    answering.store(3, Ordering::SeqCst);
    assert_eq!(detailed_once(&server, &history).await.looked_up, 1);
    assert_eq!(calls.load(Ordering::SeqCst), 5);
    assert_eq!(detailed_once(&server, &history).await, Identifying::default(), "answered: not asked again");
    assert_eq!(calls.load(Ordering::SeqCst), 5);
}

/// Lookups share a scan's catalogue calls with identifying, which spends
/// them first: what's left of [`CALLS_PER_SCAN`] looks titles up, the rest
/// wait for later scans, and the scan says how many.
#[tokio::test]
async fn lookups_share_the_scans_calls_with_identifying_and_spread_over_scans() {
    let (left, more) = (10, 30);
    let (server, calls, looked) = looking_up(Arc::new(|_, ids| described(ids))).await;
    for n in 0..more {
        server.within(Collection::<Tome>::default().put(&tome(&format!("k{n:02}")))).await.unwrap();
    }
    let files = new_files(CALLS_PER_SCAN - left);
    let history = History::default();
    let mut asking = Asking::scan(&history);
    server
        .within(async {
            palantarr_manager::scan_files("books", "book", &files, &history, name, &mut asking, &mut vec![])
                .await
                .unwrap();
            Collection::<Tome>::default().look_up_details("book", &mut asking).await.unwrap();
        })
        .await;
    assert_eq!(calls.load(Ordering::SeqCst), CALLS_PER_SCAN, "no more than a scan's calls");
    assert_eq!(looked.load(Ordering::SeqCst), left, "identifying first; lookups with what's left");
    let said = asking.identifying();
    assert_eq!((said.looked_up, said.lookups_waiting), (left, more - left));
    assert_eq!(
        said.said().unwrap(),
        format!(
            "Looked up the details of {left} of {more} title(s); {} waiting on this scan's {CALLS_PER_SCAN} \
             catalogue calls.",
            more - left
        )
    );

    // The next scan: the rest; the one after, none.
    assert_eq!(detailed_once(&server, &history).await, Identifying { looked_up: more - left, ..Default::default() });
    assert_eq!(looked.load(Ordering::SeqCst), more);
    assert_eq!(detailed_once(&server, &history).await, Identifying::default());
    assert_eq!(looked.load(Ordering::SeqCst), more);
    assert!(tomes(&server).await.iter().all(|t| !t.about.catalogue_tags.is_empty()));
}

/// A catalogue limiting palantarr partway through the lookups, or refusing
/// its key, is asked no more that scan, as identifying's asking stops: the
/// rest wait, said with why; what was found is kept.
#[tokio::test]
async fn a_limited_catalogue_stops_the_scans_lookups() {
    let cases = [
        (
            "limited",
            failing("upstream: Shelf returned HTTP 429", Why::limited(None)),
            "Looked up the details of 2 of 5 title(s); 3 waiting on the catalogue (cat: upstream: Shelf returned \
             HTTP 429).",
        ),
        (
            "refused",
            failing("upstream: Shelf returned HTTP 401", Why::refused()),
            "Looked up the details of 2 of 5 title(s); 3 not looked up: the catalogue refused palantarr's key \
             (cat: upstream: Shelf returned HTTP 401): an admin sets a working one in its settings.",
        ),
    ];
    for (case, failure, message) in cases {
        let (server, _, looked) =
            looking_up(Arc::new(move |n, ids| if n < 2 { described(ids) } else { failure.clone() })).await;
        for n in 0..5 {
            server.within(Collection::<Tome>::default().put(&tome(&n.to_string()))).await.unwrap();
        }
        let said = detailed_once(&server, &History::default()).await;
        assert_eq!(looked.load(Ordering::SeqCst), 3, "{case}: none after the one it didn't answer");
        assert_eq!((said.looked_up, said.lookups_waiting), (2, 3), "{case}");
        assert_eq!(said.said().unwrap(), message, "{case}");
        let tagged = tomes(&server).await.iter().filter(|t| !t.about.catalogue_tags.is_empty()).count();
        assert_eq!(tagged, 2, "{case}: what it found is kept");
    }
}
