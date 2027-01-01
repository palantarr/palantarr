//! Identifying a file whose media type isn't known: each manager's
//! `identify` offer is tagged with the file kinds it reads, and a caller
//! asks only the identifiers of a file's kind. Which kinds a media type has
//! is each manager's to say; nothing here names one.

use palantarr_sdk::{Candidate, Download, OfferedCapability, service};

/// The `identify` a manager of `media_type` offers, tagged with the file
/// `extensions` it reads (any case, with or without the dot).
pub fn identify_offer(media_type: &str, extensions: &[&str]) -> OfferedCapability {
    extensions
        .iter()
        .filter_map(|e| kind_of(e))
        .fold(OfferedCapability::new(service::IDENTIFY).media_type(media_type), OfferedCapability::tag)
}

fn kind_of(ext: &str) -> Option<String> {
    let ext = ext.trim().trim_start_matches('.').to_ascii_lowercase();
    (!ext.is_empty()).then_some(ext)
}

/// What `d` was identified as, for an importer of `media_type`: its
/// caller's candidate, when that's of this type.
pub fn identified_as<'a>(d: &'a Download, media_type: &str) -> Option<&'a Candidate> {
    d.identified.as_ref().filter(|c| c.media_type == media_type && !c.title.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_offer_is_tagged_with_each_kind_it_reads() {
        let offer = identify_offer("movie", &["mkv", ".MP4", ""]);
        assert_eq!(
            (offer.capability.as_str(), offer.media_types.as_slice()),
            (service::IDENTIFY, ["movie".to_owned()].as_slice())
        );
        assert_eq!(offer.tags, ["mkv", "mp4"]);
    }

    #[test]
    fn an_importer_takes_only_a_candidate_of_its_own_type() {
        let picked = |media_type: &str, title: &str| Download {
            identified: Some(Candidate { media_type: media_type.into(), title: title.into(), ..Default::default() }),
            ..Default::default()
        };
        assert_eq!(identified_as(&picked("movie", "Heat"), "movie").map(|c| c.title.as_str()), Some("Heat"));
        assert!(identified_as(&picked("series", "Heat"), "movie").is_none());
        assert!(identified_as(&picked("movie", " "), "movie").is_none());
        assert!(identified_as(&Download::default(), "movie").is_none());
    }
}
