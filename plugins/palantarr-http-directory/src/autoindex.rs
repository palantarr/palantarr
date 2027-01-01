//! An HTML autoindex page read: what it lists, each entry's size, date and
//! the image beside it, and only links under it on its own server.

use std::collections::HashSet;

use palantarr_sdk::{http, outbound::http_scheme};
use serde::{Deserialize, Serialize};

use crate::content_type_for_name;

/// One parsed entry from an HTML autoindex page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoindexEntry {
    pub name: String,
    pub href: String,
    pub url: String,
    pub is_dir: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified: Option<String>,
    /// The address of its cover, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
}

impl AutoindexEntry {
    /// The file's version, off what the listing says of it: none unless it
    /// says when it was last changed.
    pub(crate) fn version(&self) -> Option<String> {
        let modified = self.modified.as_deref()?;
        Some(format!("{modified} {}", self.size_bytes.unwrap_or_default()))
    }
}

/// Extracts `(scheme, authority, path)` from an `http://` or `https://` URL.
pub(crate) fn split_url(url: &str) -> Option<(&str, &str, &str)> {
    let (scheme, rest) = http_scheme(url)?;
    let rest_no_frag = rest.split('#').next().unwrap_or(rest);
    let rest_no_query = rest_no_frag.split('?').next().unwrap_or(rest_no_frag);
    match rest_no_query.find('/') {
        Some(idx) => Some((scheme, &rest_no_query[..idx], &rest_no_query[idx..])),
        None => Some((scheme, rest_no_query, "/")),
    }
}

/// Resolves a candidate `href` against `base_url`, refusing parent traversal,
/// query-sort links, fragments, non-HTTP schemes, and external host escapes.
fn resolve_same_origin_url(base_url: &str, raw_href: &str) -> Option<String> {
    let href = palantarr_xml::unescape(raw_href.trim());
    if !names_an_entry(&href) {
        return None;
    }
    let (scheme, authority, base_path) = split_url(base_url)?;
    // The listing's folder: the page's own, for a page (`index.html`).
    let base_dir = &base_path[..=base_path.rfind('/')?];
    let path = if http_scheme(&href).is_some() {
        // Absolute: only on the listing's own scheme and server.
        let (h_scheme, h_authority, h_path) = split_url(&href)?;
        if !h_scheme.eq_ignore_ascii_case(scheme) || !h_authority.eq_ignore_ascii_case(authority) {
            return None;
        }
        h_path.to_owned()
    } else if href.starts_with("//") {
        // Protocol-relative: as absolute, on the listing's scheme.
        return resolve_same_origin_url(base_url, &format!("{scheme}:{href}"));
    } else {
        // Relative, its query and fragment dropped.
        let clean = href.split(['?', '#']).next().unwrap_or(&href);
        if clean.starts_with('/') { clean.to_owned() } else { format!("{base_dir}{clean}") }
    };
    let path = normalize_path(&path)?;
    // Strictly under the listing: never it, above it or beside it.
    (path != base_dir && path.starts_with(base_dir)).then(|| format!("{scheme}://{authority}{path}"))
}

/// Not navigation (the page itself, its parent, a sort or an anchor) and
/// not another scheme.
fn names_an_entry(href: &str) -> bool {
    let navigation = matches!(href, "" | "." | "./" | ".." | "../") || href.starts_with(['#', '?']);
    let other_scheme = ["javascript:", "mailto:", "data:"]
        .iter()
        .any(|s| href.get(..s.len()).is_some_and(|p| p.eq_ignore_ascii_case(s)));
    !navigation && !other_scheme
}

pub(crate) fn normalize_path(raw: &str) -> Option<String> {
    let trailing_slash = raw.ends_with('/');
    let mut stack: Vec<&str> = Vec::new();
    for seg in raw.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                stack.pop()?;
            }
            other => stack.push(other),
        }
    }
    let mut out = String::from("/");
    out.push_str(&stack.join("/"));
    if trailing_slash && !out.ends_with('/') {
        out.push('/');
    }
    Some(out)
}

/// Parses Apache (`<pre>` & `<table>`), nginx, Caddy, and generic HTML
/// autoindex pages into normalized entries.
pub fn parse_autoindex(base_url: &str, html: &str) -> Vec<AutoindexEntry> {
    let mut entries = Vec::new();
    let mut seen_urls = HashSet::new();
    let bytes = html.as_bytes();
    let lower = html.to_ascii_lowercase();
    let mut pos = 0;

    while pos < bytes.len() {
        let Some(rel_a) = lower[pos..].find("<a ") else {
            break;
        };
        let a_start = pos + rel_a;
        let Some(rel_gt) = html[a_start..].find('>') else {
            break;
        };
        let tag_end = a_start + rel_gt;
        let open_tag = &html[a_start..=tag_end];
        let Some(rel_close) = lower[tag_end + 1..].find("</a>") else {
            pos = tag_end + 1;
            continue;
        };
        let close_start = tag_end + 1 + rel_close;
        let close_end = close_start + 4;
        pos = close_end;

        let Some(raw_href) = extract_href_attr(open_tag) else {
            continue;
        };
        let trimmed_text = palantarr_xml::html_text(&html[tag_end + 1..close_start]).trim().to_owned();

        // Skip standard navigation labels.
        let text_lower = trimmed_text.to_ascii_lowercase();
        if text_lower.is_empty()
            || text_lower == "parent directory"
            || text_lower == "../"
            || text_lower == ".."
            || text_lower == "name"
            || text_lower == "last modified"
            || text_lower == "size"
            || text_lower == "description"
        {
            continue;
        }

        let Some(resolved_url) = resolve_same_origin_url(base_url, &raw_href) else {
            continue;
        };
        if !seen_urls.insert(resolved_url.clone()) {
            continue;
        }

        let is_dir = resolved_url.ends_with('/');
        let name = derive_display_name(&resolved_url, &trimmed_text, is_dir);
        if name.is_empty() {
            continue;
        }

        // Inspect trailing context on the same line or table row for modified timestamp & size.
        let trailing = extract_trailing_row_context(html, close_end);
        let (modified, size_bytes) = parse_metadata_from_context(&trailing, is_dir);

        entries.push(AutoindexEntry {
            name,
            href: raw_href,
            url: resolved_url,
            is_dir,
            size_bytes,
            modified,
            cover: None,
        });
    }

    entries
}

/// What an image beside a file is named when it's its folder's cover.
const FOLDER_COVERS: [&str; 4] = ["cover", "folder", "poster", "front"];

/// The address of the image `listed` on a file's page that's its cover:
/// the one of the file's own name, else its folder's ([`FOLDER_COVERS`]),
/// case aside.
pub(crate) fn beside(listed: &[AutoindexEntry], file: &str) -> Option<String> {
    let stem = |name: &str| name.rsplit_once('.').map_or(name, |(stem, _)| stem).to_lowercase();
    let image = |e: &&AutoindexEntry| !e.is_dir && content_type_for_name(&e.name).starts_with("image/");
    let named = |wanted: &str| listed.iter().filter(image).find(|e| stem(&e.name) == wanted);
    let own = stem(file);
    let found = named(&own).or_else(|| FOLDER_COVERS.iter().find_map(|name| named(name)))?;
    Some(found.url.clone())
}

fn extract_href_attr(open_tag: &str) -> Option<String> {
    let lower = open_tag.to_ascii_lowercase();
    let idx = lower.find("href=")?;
    let after = open_tag[idx + 5..].trim_start();
    if let Some(rest) = after.strip_prefix('"') {
        let end = rest.find('"')?;
        Some(rest[..end].to_owned())
    } else if let Some(rest) = after.strip_prefix('\'') {
        let end = rest.find('\'')?;
        Some(rest[..end].to_owned())
    } else {
        let end = after.find(|c: char| c.is_whitespace() || c == '>').unwrap_or(after.len());
        Some(after[..end].to_owned())
    }
}

fn derive_display_name(url: &str, link_text: &str, is_dir: bool) -> String {
    // Prefer decoded URL segment when link text is truncated with `..>` (Apache/nginx).
    let raw = if link_text.ends_with("..>") || link_text.ends_with("...") || link_text.is_empty() {
        url.trim_end_matches('/').rsplit('/').next().map(http::decode_component).unwrap_or_default()
    } else {
        link_text.to_owned()
    };
    let clean = raw.trim().trim_end_matches('/').trim();
    if is_dir && clean.is_empty() { String::new() } else { clean.to_owned() }
}

fn extract_trailing_row_context(html: &str, after_a: usize) -> String {
    let tail = &html[after_a..];
    let lower = tail.to_ascii_lowercase();
    // Stop at end of its table row `</tr>` (another link on its line, such
    // as an archive's contents, included), else the next anchor `<a ` or
    // newline.
    let end = if let Some(tr_end) = lower.find("</tr>") {
        let next_row = lower.find("<tr").unwrap_or(usize::MAX);
        let next_a = lower.find("<a ").unwrap_or(usize::MAX);
        let nl = tail.find('\n').unwrap_or(usize::MAX);
        let own_row = tr_end < next_row && tr_end < 600 && (tr_end < next_a || next_a < nl);
        if own_row { tr_end } else { tail.find('\n').unwrap_or(tail.len().min(200)) }
    } else {
        let nl = tail.find('\n').unwrap_or(tail.len());
        let next_a = lower.find("<a ").unwrap_or(tail.len());
        nl.min(next_a).min(240)
    };
    // The cut-offs are byte counts: back to the nearest character boundary,
    // or a name in a multi-byte script would split a character.
    let end = (0..=end.min(tail.len())).rev().find(|&i| tail.is_char_boundary(i)).unwrap_or(0);
    let snippet = &tail[..end];
    // Preserve cell boundaries as double-spaces when stripping HTML tags.
    let spaced = snippet.replace("</td>", "  ").replace("</TD>", "  ");
    palantarr_xml::html_text(&spaced)
}

fn parse_metadata_from_context(context: &str, is_dir: bool) -> (Option<String>, Option<u64>) {
    let tokens: Vec<&str> = context.split_whitespace().collect();
    if tokens.is_empty() {
        return (None, None);
    }

    // Look for a human-readable size token from the end (unless this is a directory).
    let mut size_bytes = None;
    if !is_dir {
        // Check 2-token sizes like "1.4 MiB" or "512 KB" first, then single-token sizes like "12M" or "1048576".
        let mut i = tokens.len();
        while i > 0 {
            i -= 1;
            if i > 0
                && let Some(sz) = parse_human_size(&format!("{} {}", tokens[i - 1], tokens[i]))
            {
                size_bytes = Some(sz);
                break;
            }
            if let Some(sz) = parse_human_size(tokens[i]) {
                size_bytes = Some(sz);
                break;
            }
        }
    }

    // Look for common date patterns (YYYY-MM-DD HH:MM or DD-Mon-YYYY HH:MM).
    let mut modified = None;
    for w in tokens.windows(2) {
        if looks_like_date(w[0]) && looks_like_time(w[1]) {
            modified = Some(format!("{} {}", w[0], w[1]));
            break;
        }
    }
    if modified.is_none() {
        for t in &tokens {
            if looks_like_date(t) {
                modified = Some((*t).to_owned());
                break;
            }
        }
    }
    (modified, size_bytes)
}

fn looks_like_date(s: &str) -> bool {
    let b = s.as_bytes();
    // YYYY-MM-DD
    if b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b[0..4].iter().all(u8::is_ascii_digit)
        && b[5..7].iter().all(u8::is_ascii_digit)
        && b[8..10].iter().all(u8::is_ascii_digit)
    {
        return true;
    }
    // DD-Mon-YYYY (nginx / Apache)
    if b.len() == 11
        && b[2] == b'-'
        && b[6] == b'-'
        && b[0..2].iter().all(u8::is_ascii_digit)
        && b[3..6].iter().all(u8::is_ascii_alphabetic)
        && b[7..11].iter().all(u8::is_ascii_digit)
    {
        return true;
    }
    false
}

/// A listing's date (`2026-11-01 10:00`, `01-Nov-2026 10:00`, a date
/// alone) as RFC 3339, read as UTC.
pub(crate) fn listed_date(listed: &str) -> Option<String> {
    const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let mut parts = listed.split_whitespace();
    let date = parts.next().filter(|d| looks_like_date(d))?;
    let time = parts.next().unwrap_or("00:00");
    if !looks_like_time(time) {
        return None;
    }
    let ymd = match date.split('-').collect::<Vec<_>>()[..] {
        [y, m, d] if y.len() == 4 => format!("{y}-{m}-{d}"),
        [d, mon, y] => {
            let m = MONTHS.iter().position(|m| m.eq_ignore_ascii_case(mon))? + 1;
            format!("{y}-{m:02}-{d}")
        }
        _ => return None,
    };
    let seconds = if time.len() == 5 { ":00" } else { "" };
    Some(format!("{ymd}T{time}{seconds}Z"))
}

fn looks_like_time(s: &str) -> bool {
    let parts: Vec<&str> = s.split(':').collect();
    (parts.len() == 2 || parts.len() == 3)
        && parts.iter().all(|p| p.len() == 2 && p.bytes().all(|b| b.is_ascii_digit()))
}

/// Parses human-readable file sizes such as `1048576`, `12K`, `4.2M`, `1.5 GiB`, `512 KB`.
pub fn parse_human_size(raw: &str) -> Option<u64> {
    let s = raw.trim();
    if s.is_empty() || s == "-" {
        return None;
    }
    // Split numeric prefix from optional unit suffix.
    let num_end = s.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(s.len());
    if num_end == 0 {
        return None;
    }
    let num_str = &s[..num_end];
    let unit = s[num_end..].trim().to_ascii_lowercase();
    // Reject dates or times like 2026-01-01 or 12:34.
    if unit.starts_with('-') || unit.starts_with(':') {
        return None;
    }
    let val: f64 = num_str.parse().ok()?;
    if !val.is_finite() || val < 0.0 {
        return None;
    }
    let mult: f64 = match unit.as_str() {
        "" | "b" | "bytes" => 1.0,
        "k" | "kb" | "kib" => 1024.0,
        "m" | "mb" | "mib" => 1024.0 * 1024.0,
        "g" | "gb" | "gib" => 1024.0 * 1024.0 * 1024.0,
        "t" | "tb" | "tib" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some((val * mult).round() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    struct CorpusCase {
        name: String,
        base_url: String,
        html: String,
        expected: Vec<ExpectedEntry>,
    }

    #[derive(Deserialize)]
    struct ExpectedEntry {
        name: String,
        url: String,
        is_dir: bool,
        size_bytes: Option<u64>,
    }

    #[test]
    fn a_link_resolves_only_to_what_is_under_the_listing_on_its_own_server() {
        const BASE: &str = "https://mirror.example/pub/linux/";
        for (base, href, resolved) in [
            // Relative, root-relative and absolute links under the listing.
            (BASE, "alpine/", Some("https://mirror.example/pub/linux/alpine/")),
            (BASE, " ./debian.iso ", Some("https://mirror.example/pub/linux/debian.iso")),
            (BASE, "a%20b&amp;c.iso", Some("https://mirror.example/pub/linux/a%20b&c.iso")),
            (BASE, "/pub/linux/arch/", Some("https://mirror.example/pub/linux/arch/")),
            (BASE, "alpine/../fedora/x.iso", Some("https://mirror.example/pub/linux/fedora/x.iso")),
            (BASE, "x.iso?download=1#top", Some("https://mirror.example/pub/linux/x.iso")),
            (BASE, "https://MIRROR.example/pub/linux/x.iso", Some("https://mirror.example/pub/linux/x.iso")),
            (BASE, "https://mirror.example/pub/linux/x.iso?mirror=2", Some("https://mirror.example/pub/linux/x.iso")),
            (BASE, "//mirror.example/pub/linux/y.iso", Some("https://mirror.example/pub/linux/y.iso")),
            // A listing's own page: its folder is the base.
            ("http://mirror.example/pub/index.html", "z.iso", Some("http://mirror.example/pub/z.iso")),
            ("http://mirror.example", "z.iso", Some("http://mirror.example/z.iso")),
            // A scheme in any case is the same scheme.
            (BASE, "HTTPS://mirror.example/pub/linux/x.iso", Some("https://mirror.example/pub/linux/x.iso")),
            (BASE, "Https://mirror.example/pub/linux/x.iso", Some("https://mirror.example/pub/linux/x.iso")),
            ("HTTP://mirror.example/pub/", "z.iso", Some("http://mirror.example/pub/z.iso")),
            ("Http://mirror.example/pub/", "HTTP://mirror.example/pub/z.iso", Some("http://mirror.example/pub/z.iso")),
            (BASE, "HTTP://mirror.example/pub/linux/x.iso", None),
            (BASE, "HTTPS://evil.example/pub/linux/x.iso", None),
            (BASE, "JavaScript:alert(1)", None),
            (BASE, "MAILTO:root@mirror.example", None),
            (BASE, "Data:text/plain,x", None),
            // Navigation, sorting and other schemes.
            (BASE, "", None),
            (BASE, "#top", None),
            (BASE, "?C=N;O=D", None),
            (BASE, ".", None),
            (BASE, "./", None),
            (BASE, "..", None),
            (BASE, "../", None),
            (BASE, "javascript:alert(1)", None),
            (BASE, "mailto:root@mirror.example", None),
            (BASE, "data:text/plain,x", None),
            // The listing itself, above it, beside it, or elsewhere.
            (BASE, "/pub/linux/", None),
            (BASE, "/pub/", None),
            (BASE, "../bsd/", None),
            (BASE, "alpine/../../bsd/", None),
            (BASE, "../../../../etc/passwd", None),
            (BASE, "/pub/linux-old/x.iso", None),
            (BASE, "https://mirror.example/pub/", None),
            (BASE, "https://mirror.example/pub/linux/", None),
            (BASE, "http://mirror.example/pub/linux/x.iso", None),
            (BASE, "https://evil.example/pub/linux/x.iso", None),
            (BASE, "//evil.example/pub/linux/x.iso", None),
            (BASE, "https://mirror.example:8443/pub/linux/x.iso", None),
            ("ftp://mirror.example/pub/", "x.iso", None),
        ] {
            assert_eq!(resolve_same_origin_url(base, href).as_deref(), resolved, "{base} {href:?}");
        }
    }

    #[test]
    fn parses_real_world_autoindex_corpus() {
        let raw = include_str!("../tests/autoindex_corpus.json");
        let cases: Vec<CorpusCase> = serde_json::from_str(raw).expect("valid autoindex corpus JSON");
        assert!(cases.len() >= 4);

        for case in cases {
            let parsed = parse_autoindex(&case.base_url, &case.html);
            assert_eq!(parsed.len(), case.expected.len(), "case `{}` entry count mismatch: got {parsed:?}", case.name);
            for (got, want) in parsed.iter().zip(&case.expected) {
                assert_eq!(got.name, want.name, "case `{}` name mismatch", case.name);
                assert_eq!(got.url, want.url, "case `{}` url mismatch", case.name);
                assert_eq!(got.is_dir, want.is_dir, "case `{}` is_dir mismatch", case.name);
                assert_eq!(got.size_bytes, want.size_bytes, "case `{}` size_bytes mismatch", case.name);
            }
        }
    }

    #[test]
    fn rejects_external_hosts_and_parent_escapes() {
        let html = r#"
            <a href="../">Parent Directory</a>
            <a href="?C=N;O=D">Name</a>
            <a href="https://evil.example/malware.iso">Evil</a>
            <a href="//evil.example/other.iso">ProtoRelEvil</a>
            <a href="/outside/secret.txt">OutsideRoot</a>
            <a href="javascript:alert(1)">XSS</a>
            <a href="debian-netinst.iso">debian-netinst.iso</a>  2026-05-01 10:00  640M
        "#;
        let parsed = parse_autoindex("https://mirrors.example.org/isos/", html);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].name, "debian-netinst.iso");
        assert_eq!(parsed[0].url, "https://mirrors.example.org/isos/debian-netinst.iso");
        assert_eq!(parsed[0].size_bytes, Some(640 * 1024 * 1024));
    }

    #[test]
    fn reads_listing_dates_as_rfc3339() {
        for (listed, rfc) in [
            ("2026-11-01 10:00", Some("2026-11-01T10:00:00Z")),
            ("2026-11-01 10:00:07", Some("2026-11-01T10:00:07Z")),
            ("12-Oct-2026 09:15", Some("2026-10-12T09:15:00Z")),
            ("2026-11-01", Some("2026-11-01T00:00:00Z")),
            ("yesterday", None),
        ] {
            assert_eq!(listed_date(listed).as_deref(), rfc, "{listed}");
        }
    }
}
