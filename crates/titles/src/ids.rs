//! Catalogue ids a name carries: `{tmdb-123}`, `[tvdb-456]`,
//! `(imdb-tt789)` (with `-`, `:` or `=`, and `tmdbid` and the like), and
//! bare `tmdbid-123` or `tt1234567` tokens.

use std::collections::BTreeMap;

use crate::scheme;

/// The ids in `input`, by scheme, and `input` without them (its spaces
/// collapsed).
pub fn extract(input: &str) -> (BTreeMap<String, String>, String) {
    let mut ids = BTreeMap::new();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        let close = match input.as_bytes()[i] {
            b'{' => Some('}'),
            b'[' => Some(']'),
            b'(' => Some(')'),
            _ => None,
        };
        if let Some(close) = close
            && let Some(len) = input[i + 1..].find(close)
            && let Some((key, value)) = tag(input[i + 1..i + 1 + len].trim())
        {
            ids.insert(key.to_owned(), value);
            out.push(' ');
            i += len + 2;
            continue;
        }
        let ch = input[i..].chars().next().unwrap_or_default();
        out.push(ch);
        i += ch.len_utf8().max(1);
    }
    let mut kept = Vec::new();
    for token in out.split_whitespace() {
        let bare = token.trim_matches(|c: char| matches!(c, '(' | ')' | '[' | ']' | '{' | '}' | ',' | ';'));
        if let Some((key, value)) =
            tag(bare).filter(|(key, _)| bare.to_ascii_lowercase().starts_with(&format!("{key}id")))
        {
            ids.insert(key.to_owned(), value);
        } else if !ids.contains_key(scheme::IMDB) && imdb(bare, false).is_some() {
            ids.insert(scheme::IMDB.to_owned(), bare.to_ascii_lowercase());
        } else {
            kept.push(token);
        }
    }
    (ids, kept.join(" "))
}

/// What a sidecar (`.nfo`) says of the title it sits beside.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Nfo {
    /// The titles it names (`<title>`, `<originaltitle>`, `<showtitle>`).
    pub titles: Vec<String>,
    /// Its ids, by scheme: none for a scheme it names two of.
    pub ids: BTreeMap<String, String>,
}

/// The containers Kodi writes a sidecar in.
const ROOTS: [&str; 4] = ["movie", "tvshow", "episodedetails", "musicvideo"];

/// What a sidecar names: its own elements (`<uniqueid type="tmdb">`,
/// `<imdbid>`, `<title>`), in its root or none, never those nested in
/// another (an actor's, a collection's); and, in its text outside any
/// element, catalogue links and tagged or bare ids.
pub fn from_nfo(text: &str) -> Nfo {
    let mut titles = Vec::new();
    let mut found: Vec<(&'static str, String)> = Vec::new();
    let mut loose = String::new();
    let mut open: Vec<String> = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        if open.is_empty() {
            loose.push_str(&rest[..at]);
            loose.push('\n');
        }
        rest = &rest[at..];
        let skip = [("<!--", "-->"), ("<![CDATA[", "]]>"), ("<?", "?>"), ("<!", ">")]
            .iter()
            .find(|(start, _)| rest.starts_with(start))
            .map(|(_, end)| rest.find(end).map_or(rest.len(), |i| i + end.len()));
        if let Some(skip) = skip {
            rest = &rest[skip..];
            continue;
        }
        let Some(close) = rest.find('>') else {
            rest = "";
            break;
        };
        let tag = &rest[1..close];
        rest = &rest[close + 1..];
        if let Some(name) = tag.strip_prefix('/') {
            let name = name.trim().to_ascii_lowercase();
            if let Some(i) = open.iter().rposition(|n| *n == name) {
                open.truncate(i);
            }
            continue;
        }
        let empty = tag.ends_with('/');
        let tag = tag.trim_end_matches('/');
        let name = tag.split(|c: char| c.is_whitespace()).next().unwrap_or("").to_ascii_lowercase();
        let own = match open.as_slice() {
            [] => true,
            [root] => ROOTS.contains(&root.as_str()),
            _ => false,
        };
        if own && !empty {
            let value = palantarr_xml::unescape(rest.split('<').next().unwrap_or("").trim());
            match name.as_str() {
                "title" | "originaltitle" | "showtitle" if !value.is_empty() => {
                    if !titles.contains(&value) {
                        titles.push(value);
                    }
                }
                "uniqueid" => {
                    let attrs = tag.to_ascii_lowercase();
                    let kind = attrs
                        .split("type=")
                        .nth(1)
                        .and_then(|t| t.trim_start_matches(['"', '\'']).split(['"', '\'']).next());
                    found.extend(kind.and_then(|kind| self::tag(&format!("{kind}-{value}"))));
                }
                "tmdbid" | "tvdbid" | "imdbid" | "imdb_id" => {
                    found.extend(self::tag(&format!("{}-{value}", name.trim_end_matches("_id"))));
                }
                _ => {}
            }
        }
        if !empty {
            open.push(name);
        }
    }
    if open.is_empty() {
        loose.push_str(rest);
    }
    found.extend(linked(&loose));
    found.extend(extract(&loose).0.into_iter().filter_map(|(scheme, id)| {
        [scheme::TMDB, scheme::TVDB, scheme::IMDB].into_iter().find(|s| *s == scheme).map(|s| (s, id))
    }));
    let mut ids = BTreeMap::new();
    let mut twice = std::collections::BTreeSet::new();
    for (scheme, id) in found {
        match ids.get(scheme) {
            Some(seen) if *seen != id => {
                twice.insert(scheme);
            }
            _ => {
                ids.insert(scheme.to_owned(), id);
            }
        }
    }
    ids.retain(|scheme, _| !twice.contains(scheme.as_str()));
    Nfo { titles, ids }
}

/// The ids `text`'s catalogue links name.
fn linked(text: &str) -> Vec<(&'static str, String)> {
    let lower = text.to_ascii_lowercase();
    let digits = |s: &str| {
        let d: String = s.chars().take_while(char::is_ascii_digit).collect();
        (!d.is_empty()).then_some(d)
    };
    let mut found = Vec::new();
    for (at, m) in lower.match_indices("imdb.com/title/") {
        let rest = &lower[at + m.len()..];
        found.extend(
            imdb(rest.split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or(""), false)
                .map(|v| (scheme::IMDB, v)),
        );
    }
    for path in ["themoviedb.org/movie/", "themoviedb.org/tv/"] {
        for (at, m) in lower.match_indices(path) {
            found.extend(digits(&lower[at + m.len()..]).map(|v| (scheme::TMDB, v)));
        }
    }
    for (at, _) in lower.match_indices("thetvdb.com") {
        let link = lower[at..].split(char::is_whitespace).next().unwrap_or("");
        let id = ["series/", "id="].iter().find_map(|k| link.find(k).and_then(|i| digits(&link[i + k.len()..])));
        found.extend(id.map(|v| (scheme::TVDB, v)));
    }
    found
}

/// Whether `a` and `b` name the same title by the catalogues they share
/// (any one differing says not); none when they share none.
pub fn agree(a: &BTreeMap<String, String>, b: &BTreeMap<String, String>) -> Option<bool> {
    let mut shared =
        a.iter().filter_map(|(scheme, id)| b.get(scheme).map(|other| id.eq_ignore_ascii_case(other))).peekable();
    shared.peek()?;
    Some(shared.all(|same| same))
}

/// Whether `s` is a UUID's shape (8-4-4-4-12 hex digits, either case), as
/// MusicBrainz's and MangaDex's ids are.
pub fn is_uuid(s: &str) -> bool {
    s.len() == 36
        && s.char_indices().all(|(i, ch)| if [8, 13, 18, 23].contains(&i) { ch == '-' } else { ch.is_ascii_hexdigit() })
}

/// A tag's scheme and id: `tmdb-123`, `tvdbid:456`, `imdb=tt789`.
fn tag(inner: &str) -> Option<(&'static str, String)> {
    let (key, value) = inner.split_once(['-', ':', '='])?;
    let value = value.trim();
    let digits = || (!value.is_empty() && value.bytes().all(|b| b.is_ascii_digit())).then(|| value.to_owned());
    match key.trim().to_ascii_lowercase().as_str() {
        "tmdb" | "tmdbid" => digits().map(|v| (scheme::TMDB, v)),
        "tvdb" | "tvdbid" => digits().map(|v| (scheme::TVDB, v)),
        "imdb" | "imdbid" => imdb(value, true).map(|v| (scheme::IMDB, v)),
        _ => None,
    }
}

/// An IMDb id: `tt` and digits (7 to 9 of them, unless it's tagged as one,
/// when its digits alone will do).
fn imdb(value: &str, tagged: bool) -> Option<String> {
    let lower = value.to_ascii_lowercase();
    let digits = match lower.strip_prefix("tt") {
        Some(rest) => rest,
        None if tagged => lower.as_str(),
        None => return None,
    };
    let enough = if tagged { !digits.is_empty() } else { (7..=9).contains(&digits.len()) };
    (enough && digits.bytes().all(|b| b.is_ascii_digit())).then(|| format!("tt{digits}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(input: &str) -> (Vec<(String, String)>, String) {
        let (ids, rest) = extract(input);
        (ids.into_iter().collect(), rest)
    }

    #[test]
    fn only_a_uuids_shape_is_a_uuid() {
        assert!(is_uuid("056e4f3e-d505-4dad-8ec1-d04f521cbb56"));
        assert!(is_uuid("056E4F3E-D505-4DAD-8EC1-D04F521CBB56"));
        for not in [
            "",
            "mb-1",
            "4050-18166",
            "056e4f3e-d505-4dad-8ec1-d04f521cbb5",
            "056e4f3e_d505-4dad-8ec1-d04f521cbb56",
            "056e4f3e-d505-4dad-8ec1-d04f521cbb5g",
            "../../etc/passwd",
        ] {
            assert!(!is_uuid(not), "{not}");
        }
    }

    #[test]
    fn a_tag_in_any_bracket_with_any_separator_is_an_id() {
        let (found, rest) = ids("The Expanse (2015) {tvdb-280619} [tmdb:63639] (imdb=tt3230854)");
        assert_eq!(
            found,
            [("imdb".into(), "tt3230854".into()), ("tmdb".into(), "63639".into()), ("tvdb".into(), "280619".into())]
        );
        assert_eq!(rest, "The Expanse (2015)");
    }

    #[test]
    fn bare_ids_are_ids_too() {
        let (found, rest) = ids("Dune tmdbid-438631 tt1160419 1080p");
        assert_eq!(found, [("imdb".into(), "tt1160419".into()), ("tmdb".into(), "438631".into())]);
        assert_eq!(rest, "Dune 1080p");
        // A tagged IMDb id may leave out its `tt`; a bare one may not.
        assert_eq!(ids("{imdb-0133093}").0, [("imdb".into(), "tt0133093".into())]);
        assert!(ids("Film 0133093").0.is_empty());
    }

    #[test]
    fn a_sidecars_elements_name_its_ids() {
        let nfo = r#"<?xml version="1.0"?>
<movie>
  <title>Arrival</title>
  <uniqueid type="tmdb" default="true">329865</uniqueid>
  <uniqueid type="imdb">tt2543164</uniqueid>
  <tvdbid>12</tvdbid>
</movie>"#;
        let found: Vec<_> = from_nfo(nfo).ids.into_iter().collect();
        assert_eq!(
            found,
            [("imdb".into(), "tt2543164".into()), ("tmdb".into(), "329865".into()), ("tvdb".into(), "12".into())]
        );
    }

    #[test]
    fn a_sidecars_links_and_bare_ids_name_its_ids() {
        let nfo = "Heat (1995)
https://www.imdb.com/title/tt0113277/
https://www.themoviedb.org/movie/949-heat
";
        let found: Vec<_> = from_nfo(nfo).ids.into_iter().collect();
        assert_eq!(found, [("imdb".into(), "tt0113277".into()), ("tmdb".into(), "949".into())]);
        let found: Vec<_> = from_nfo("https://thetvdb.com/?tab=series&id=81189").ids.into_iter().collect();
        assert_eq!(found, [("tvdb".into(), "81189".into())]);
        let found: Vec<_> = from_nfo("see https://www.themoviedb.org/tv/1396").ids.into_iter().collect();
        assert_eq!(found, [("tmdb".into(), "1396".into())]);
        let found: Vec<_> = from_nfo("Release notes. IMDb: tt0133093").ids.into_iter().collect();
        assert_eq!(found, [("imdb".into(), "tt0133093".into())]);
    }

    #[test]
    fn a_sidecar_names_its_title() {
        let nfo = from_nfo("<movie><title>Fast &amp; Furious</title><originaltitle>Fast</originaltitle></movie>");
        assert_eq!(nfo.titles, ["Fast & Furious", "Fast"]);
        assert!(from_nfo("Heat (1995)\nhttps://www.imdb.com/title/tt0113277/").titles.is_empty());
    }

    #[test]
    fn only_the_documents_own_elements_name_its_ids() {
        // An actor's, a collection's and a plot's ids are theirs, not the film's.
        let nfo = r#"<movie>
  <title>Arrival</title>
  <plot>Unlike tt0000001, see https://www.themoviedb.org/movie/5</plot>
  <set><name>A</name><tmdbid>7</tmdbid></set>
  <actor><name>B</name><imdbid>tt0000002</imdbid></actor>
  <!-- <tmdbid>8</tmdbid> -->
  <uniqueid type="tmdb">329865</uniqueid>
</movie>"#;
        let found: Vec<_> = from_nfo(nfo).ids.into_iter().collect();
        assert_eq!(found, [("tmdb".into(), "329865".into())]);
    }

    #[test]
    fn a_sidecar_naming_two_ids_in_a_catalogue_names_neither() {
        let nfo = "Our releases: https://www.imdb.com/title/tt0113277/ and https://www.imdb.com/title/tt0133093/
https://www.themoviedb.org/movie/949";
        let found: Vec<_> = from_nfo(nfo).ids.into_iter().collect();
        assert_eq!(found, [("tmdb".into(), "949".into())]);
    }

    #[test]
    fn a_sidecar_without_ids_names_none() {
        for nfo in ["", "<movie><title>A</title><uniqueid type=\"tmdb\">abc</uniqueid></movie>", "tt12 and 949"] {
            assert!(from_nfo(nfo).ids.is_empty(), "{nfo}");
        }
    }

    #[test]
    fn ids_agree_by_the_catalogues_they_share() {
        let of = |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect();
        assert_eq!(agree(&of(&[("tmdb", "1"), ("imdb", "tt01")]), &of(&[("imdb", "TT01")])), Some(true));
        assert_eq!(
            agree(&of(&[("tmdb", "1"), ("imdb", "tt01")]), &of(&[("tmdb", "1"), ("imdb", "tt02")])),
            Some(false)
        );
        assert_eq!(agree(&of(&[("tmdb", "1")]), &of(&[("tvdb", "1")])), None);
        assert_eq!(agree(&of(&[]), &of(&[])), None);
    }

    #[test]
    fn what_isnt_an_id_is_kept() {
        for name in ["Film (2019)", "Show [Extended]", "Title {tmdb-abc}", "tvdb-123", "tt12"] {
            let (found, _) = ids(name);
            assert!(found.is_empty(), "{name}: {found:?}");
        }
    }
}
