//! Figures and text as people read them.

/// Bytes in a mebibyte.
pub const MIB: f64 = 1_048_576.0;
/// Bytes in a gibibyte.
pub const GIB: f64 = 1_073_741_824.0;

/// `v` to `places` decimal places: a figure for people (a rating, a size).
pub fn rounded(v: f64, places: i32) -> f64 {
    let scale = 10f64.powi(places);
    (v * scale).round() / scale
}

/// `s` with each run of whitespace one space, and none at either end.
pub fn collapse_whitespace(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A comma-separated list's entries (`Ann One, Bo Two`), each trimmed,
/// blanks left out.
pub fn listed(s: &str) -> Vec<&str> {
    s.split(',').map(str::trim).filter(|e| !e.is_empty()).collect()
}

/// `names`, each trimmed and once, in the order first named, blanks left
/// out: a tag's values (`Ann One` read two sections, one value).
pub fn distinct<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<&'a str> {
    let mut kept: Vec<&str> = Vec::new();
    for name in names.into_iter().map(str::trim) {
        if !name.is_empty() && !kept.contains(&name) {
            kept.push(name);
        }
    }
    kept
}

/// A date's year: its four leading digits (`2001-05-03`, `2001`), none
/// when they aren't four digits or are all zero.
pub fn year_of(date: &str) -> Option<i32> {
    let digits = date.trim().get(..4).filter(|y| y.bytes().all(|b| b.is_ascii_digit()))?;
    digits.parse().ok().filter(|y| *y > 0)
}

/// A size for people: `512 B`, `12 KiB`, `50.0 MiB`, `2.0 GiB`.
pub fn byte_size(bytes: u64) -> String {
    const UNITS: [(&str, f64); 3] = [("GiB", GIB), ("MiB", MIB), ("KiB", 1024.0)];
    let b = bytes as f64;
    match UNITS.iter().find(|(_, size)| b >= *size) {
        Some(("KiB", size)) => format!("{:.0} KiB", b / size),
        Some((unit, size)) => format!("{:.1} {unit}", b / size),
        None => format!("{bytes} B"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinct_names_are_trimmed_kept_once_in_order() {
        assert_eq!(distinct([" Ann One", "Bo Two", "", "Ann One ", "Cy Three"]), ["Ann One", "Bo Two", "Cy Three"]);
        assert!(distinct([" "]).is_empty());
    }

    #[test]
    fn a_list_is_its_entries_trimmed() {
        assert_eq!(listed(" Ann One,Bo Two , ,"), ["Ann One", "Bo Two"]);
        assert!(listed("").is_empty());
    }

    #[test]
    fn a_dates_year_is_its_four_leading_digits() {
        for (date, year) in [("2001-05-03", Some(2001)), (" 1999", Some(1999)), ("1987-01-01T00:00:00Z", Some(1987))] {
            assert_eq!(year_of(date), year, "{date}");
        }
        for date in ["", "200", "0000-00-00", "20x1-01-01", "-200-01-01", "+2001"] {
            assert_eq!(year_of(date), None, "{date}");
        }
    }

    #[test]
    fn whitespace_collapses_to_single_spaces_between_words() {
        assert_eq!(collapse_whitespace("  Hollow \t of\u{a0}the\n\nWaking  Tide "), "Hollow of the Waking Tide");
        assert_eq!(collapse_whitespace(" \t "), "");
    }

    #[test]
    fn a_figure_is_rounded_to_its_places() {
        assert_eq!(rounded(7.25, 1), 7.3);
        assert_eq!(rounded(4.56789, 2), 4.57);
        assert_eq!(rounded(1.5 * GIB / GIB, 0), 2.0);
        assert_eq!(rounded(5.0 * MIB / MIB, 1), 5.0);
    }

    #[test]
    fn a_size_reads_in_its_largest_whole_unit() {
        assert_eq!(byte_size(512), "512 B");
        assert_eq!(byte_size(12 * 1024), "12 KiB");
        assert_eq!(byte_size(50 * 1024 * 1024), "50.0 MiB");
        assert_eq!(byte_size(2 * 1024 * 1024 * 1024), "2.0 GiB");
    }
}
