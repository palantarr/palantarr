//! Which identifier's candidate a file is: every candidate ranked by its
//! confidence, whoever gave it, and whether the best settles it or a
//! person is asked. Only blind identification compares confidences across
//! identifiers, so this is where their scales are held to one another
//! (the corpus, `tests/blind_corpus.json`).

use palantarr_sdk::{BrokerAnswer, Candidate, Identified};
use serde::{Deserialize, Serialize};

/// Below this the best candidate isn't sure enough to stand alone: the
/// managers' own threshold for asking the assistant, past which a person
/// is next.
pub const SURE: u8 = palantarr_manager::assist::ASK_BELOW;

/// A candidate of another media type this close to the best is a rival:
/// the file reads as either, and a person says which.
pub const RIVAL_WITHIN: u8 = 15;

/// One identifier's candidate for a file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offered {
    /// The plugin that named it, which imports it.
    pub plugin: String,
    #[serde(flatten)]
    pub candidate: Candidate,
}

/// Every candidate `answers` give for the item `key`, best first (ties in
/// the order answered).
pub fn ranked(answers: &[BrokerAnswer], key: &str) -> Vec<Offered> {
    let mut all: Vec<Offered> = answers
        .iter()
        .filter_map(|a| Some((a, serde_json::from_value::<Identified>(a.payload.clone()).ok()?)))
        .flat_map(|(a, identified)| {
            identified
                .items
                .into_iter()
                .filter(|i| i.key == key)
                .flat_map(|i| i.candidates)
                .map(|candidate| Offered { plugin: a.plugin.clone(), candidate })
        })
        .collect();
    all.sort_by_key(|o| std::cmp::Reverse(o.candidate.confidence));
    all
}

/// Why a person is asked about a file `ranked` as it is; none when its
/// best candidate settles it.
pub fn asks(ranked: &[Offered]) -> Option<String> {
    let Some(best) = ranked.first().map(|o| &o.candidate) else {
        return Some("nothing here recognises it".into());
    };
    if best.confidence < SURE {
        return Some(format!("not sure: {} at {}", said(best), best.confidence));
    }
    let rival = ranked
        .iter()
        .map(|o| &o.candidate)
        .find(|c| c.media_type != best.media_type && c.confidence + RIVAL_WITHIN > best.confidence)?;
    Some(format!("it reads as {} or {}", said(best), said(rival)))
}

/// A candidate in words: its type, title and year.
fn said(c: &Candidate) -> String {
    let year = c.year.map(|y| format!(" ({y})")).unwrap_or_default();
    format!("{} {}{year}", c.media_type, c.title)
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::IdentifiedItem;
    use serde_json::json;

    use super::*;

    fn named(media_type: &str, title: &str, confidence: u8) -> Candidate {
        Candidate { media_type: media_type.into(), title: title.into(), confidence, ..Default::default() }
    }

    fn answer(plugin: &str, key: &str, candidates: Vec<Candidate>) -> BrokerAnswer {
        let identified = Identified { items: vec![IdentifiedItem { key: key.into(), candidates }] };
        BrokerAnswer { plugin: plugin.into(), payload: json!(identified) }
    }

    #[test]
    fn every_identifiers_candidates_are_ranked_together_by_confidence() {
        let answers = [
            answer("films", "1", vec![named("movie", "Heat", 55)]),
            answer("shows", "1", vec![named("series", "Heat", 70), named("series", "Heat Wave", 20)]),
            answer("shows", "2", vec![named("series", "Other", 99)]),
            BrokerAnswer { plugin: "odd".into(), payload: json!("not an answer") },
        ];
        let got: Vec<_> = ranked(&answers, "1").into_iter().map(|o| (o.plugin, o.candidate.confidence)).collect();
        assert_eq!(got, [("shows".into(), 70), ("films".into(), 55), ("shows".into(), 20)]);
        assert!(ranked(&answers, "3").is_empty());
    }

    #[test]
    fn the_best_settles_it_when_sure_and_unrivalled_by_another_type() {
        let offered = |c: Candidate| Offered { plugin: "p".into(), candidate: c };
        assert_eq!(asks(&[]).as_deref(), Some("nothing here recognises it"));
        assert_eq!(asks(&[offered(named("movie", "Heat", SURE - 1))]).as_deref(), Some("not sure: movie Heat at 59"));
        assert_eq!(asks(&[offered(named("movie", "Heat", 80)), offered(named("movie", "Heat Wave", 75))]), None);
        assert_eq!(asks(&[offered(named("movie", "Heat", 80)), offered(named("series", "Heat", 65))]), None);
        let rivalled = [
            offered(Candidate { year: Some(1995), ..named("movie", "Heat", 80) }),
            offered(named("series", "Heat", 66)),
        ];
        assert_eq!(asks(&rivalled).as_deref(), Some("it reads as movie Heat (1995) or series Heat"));
    }
}
