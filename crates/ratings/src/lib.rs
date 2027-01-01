//! Age ratings for palantarr plugins: the youngest age a film's or TV
//! show's certification, or a comic's rating, suits, the same whichever
//! plugin reads it.

/// The youngest age, in whole years, a certification code suits.
///
/// Covers US film (MPAA), US TV Parental Guidelines, UK (BBFC), Australian,
/// and numeric systems (`FSK 12`, `MA15+`, `16`, `18+`), and the words of
/// ComicInfo's `AgeRating` (`Teen`, `Mature 17+`). Unrated codes
/// (`NR`, `UNRATED`, `NOT RATED`, empty) and unknown codes are `None`.
pub fn min_age(certification: &str) -> Option<u32> {
    let code = certification.trim().to_uppercase();
    let known = match code.as_str() {
        "TV-Y" | "TV-G" | "G" | "U" | "E" | "0" => Some(0),
        "EVERYONE" | "EARLY CHILDHOOD" | "KIDS TO ADULTS" => Some(0),
        "TV-Y7" | "TV-Y7-FV" => Some(7),
        "TV-PG" | "PG" => Some(8),
        "12A" | "12" => Some(12),
        "PG-13" | "TEEN" => Some(13),
        "TV-14" => Some(14),
        "M" => Some(15),
        "TV-MA" | "R" => Some(17),
        "NC-17" | "R18" | "X18+" | "X" => Some(18),
        "NR" | "UNRATED" | "NOT RATED" | "" => return None,
        _ => None,
    };
    known.or_else(|| {
        let digits: String = code.trim_end_matches('+').chars().rev().take_while(char::is_ascii_digit).collect();
        digits.chars().rev().collect::<String>().parse().ok().filter(|a: &u32| *a <= 21)
    })
}
