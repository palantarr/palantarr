//! What a profile looks for in a release's name: terms (a word or phrase,
//! a pattern, or a field the name is parsed into), and custom formats made
//! of them.

use std::fmt;

use palantarr_titles::{
    quality::{ParsedQuality, labels, parse_quality},
    release,
};
use regex::{Regex, RegexBuilder};
use serde_json::Value;

/// A release's name, as terms read it.
pub struct Named {
    title: String,
    words: String,
    quality: ParsedQuality,
    group: Option<String>,
    languages: Vec<&'static str>,
}

impl Named {
    /// `title`, its quality as read (the name's, or its picture's height).
    pub fn new(title: &str, quality: ParsedQuality) -> Self {
        Named {
            title: title.to_owned(),
            words: words(title),
            quality,
            group: release::group(title),
            languages: release::languages(title),
        }
    }

    /// The languages its name tags (`Multi` for several unnamed).
    pub fn languages(&self) -> &[&'static str] {
        &self.languages
    }

    /// `title`, its quality as its name says it.
    pub fn of(title: &str) -> Self {
        Self::new(title, parse_quality(title))
    }
}

/// A name as lowercase words, apostrophes dropped: phrases match on whole
/// words (`ts` isn't `cuts`).
fn words(s: &str) -> String {
    let joined: String =
        s.to_lowercase().chars().filter(|c| *c != '\'').map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    format!(" {} ", joined.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// What a name is parsed into, that a term can name (`codec:HEVC`).
#[derive(Clone, Copy, Debug)]
enum Field {
    Resolution,
    Source,
    Quality,
    Codec,
    Group,
    Language,
}

impl Field {
    const EACH: [(&str, Self); 6] = [
        ("resolution", Self::Resolution),
        ("source", Self::Source),
        ("quality", Self::Quality),
        ("codec", Self::Codec),
        ("group", Self::Group),
        ("language", Self::Language),
    ];

    fn named(name: &str) -> Option<Self> {
        Self::EACH.iter().find(|(n, _)| n.eq_ignore_ascii_case(name.trim())).map(|(_, f)| *f)
    }

    /// The values a name can say for it; none, any at all.
    fn known(self) -> Vec<String> {
        let labels = || labels().into_iter();
        match self {
            Self::Resolution => labels().filter(|l| parse_quality(l).source.is_none()).collect(),
            Self::Source => labels().filter(|l| parse_quality(l).resolution.is_none()).collect(),
            Self::Quality => labels().collect(),
            Self::Codec => crate::CODECS.map(|(codec, _)| codec.to_owned()).to_vec(),
            Self::Group => vec![],
            Self::Language => release::known_languages().chain(["Multi"]).map(str::to_owned).collect(),
        }
    }

    /// Whether some name could say `value` for it, all of it read.
    fn knows(self, value: &str) -> bool {
        let v = parse_quality(value);
        match self {
            Self::Resolution => v.resolution.is_some(),
            Self::Source => v.source.is_some(),
            Self::Quality => {
                let words = value.to_lowercase().replace("web dl", "web-dl");
                v.named().is_some() && words.split_whitespace().all(|w| parse_quality(w).named().is_some())
            }
            Self::Codec => v.codec.is_some(),
            Self::Group => true,
            Self::Language => self.known().iter().any(|l| l.eq_ignore_ascii_case(value.trim())),
        }
    }

    /// Whether `n` says `value` for it: a quality's parts as a name would
    /// say them (`resolution:4k` is 2160p, `codec:x265` HEVC).
    fn says(self, n: &Named, value: &str) -> bool {
        let v = parse_quality(value);
        let q = &n.quality;
        match self {
            Self::Resolution => v.resolution.is_some() && v.resolution == q.resolution,
            Self::Source => v.source.is_some() && v.source == q.source,
            Self::Quality => v.named().is_some() && v.label() == q.label(),
            Self::Codec => v.codec.is_some() && v.codec == q.codec,
            Self::Group => n.group.as_deref().is_some_and(|g| g.eq_ignore_ascii_case(value.trim())),
            Self::Language => n.languages.iter().any(|l| l.eq_ignore_ascii_case(value.trim())),
        }
    }
}

#[derive(Clone, Debug)]
enum Kind {
    /// Whole words, as [`words`] has them.
    Phrase(String),
    /// Matched against the name as it is, any case; why not if it isn't a
    /// pattern, and it then matches nothing.
    Pattern(Result<Regex, String>),
    Field(Field, String),
}

/// One thing a name may say: a word or phrase (`IMAX`), a pattern between
/// slashes (`/\bHDR(10)?\b/`), or a field and its value (`group:GRP`).
#[derive(Clone, Debug)]
pub struct Term {
    text: String,
    kind: Kind,
}

impl PartialEq for Term {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text
    }
}

impl Eq for Term {}

impl fmt::Display for Term {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

impl Term {
    pub fn parse(text: &str) -> Self {
        let text = text.trim().to_owned();
        let kind = if let Some(p) = text.strip_prefix('/').and_then(|t| t.strip_suffix('/')).filter(|p| !p.is_empty()) {
            let pattern = RegexBuilder::new(p).case_insensitive(true).build();
            Kind::Pattern(pattern.map_err(|e| e.to_string().lines().last().unwrap_or_default().trim().to_owned()))
        } else if let Some((field, value)) = text.split_once(':').and_then(|(f, v)| Some((Field::named(f)?, v))) {
            Kind::Field(field, value.trim().to_owned())
        } else {
            Kind::Phrase(words(&text))
        };
        Term { text, kind }
    }

    pub fn matches(&self, n: &Named) -> bool {
        match &self.kind {
            Kind::Phrase(p) => p.trim() != "" && n.words.contains(p.as_str()),
            Kind::Pattern(re) => re.as_ref().is_ok_and(|re| re.is_match(&n.title)),
            Kind::Field(field, value) => field.says(n, value),
        }
    }

    /// Why no name can match it as it's meant, if none can: a value its
    /// field never has, a field there isn't, or no pattern.
    pub fn unknown(&self) -> Option<String> {
        match &self.kind {
            Kind::Pattern(Ok(_)) => None,
            Kind::Pattern(Err(why)) => Some(format!("{self} isn't a pattern: {why}")),
            Kind::Field(field, value) => (!field.knows(value))
                .then(|| format!("{self} matches no name: it's one of {}", field.known().join(", "))),
            Kind::Phrase(_) => {
                let (field, value) = self.text.split_once(':')?;
                let one = |s: &str| !s.is_empty() && !s.contains(char::is_whitespace);
                let fields = Field::EACH.map(|(name, _)| name).join(", ");
                (one(field) && !value.is_empty() && !value.starts_with(char::is_whitespace))
                    .then(|| format!("{self} is read as words, as {field} isn't a field: they're {fields}"))
            }
        }
    }
}

/// The terms a setting lists: an array of them, or text separated by
/// commas or semicolons (one inside a pattern's slashes isn't a
/// separator).
pub fn terms(setting: Option<&Value>) -> Vec<Term> {
    let texts: Vec<String> = match setting {
        Some(Value::String(s)) => split(s),
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
        _ => vec![],
    };
    texts.iter().map(|t| t.trim()).filter(|t| !t.is_empty()).map(Term::parse).collect()
}

/// `items` as terms.
pub fn terms_of(items: &[&str]) -> Vec<Term> {
    items.iter().map(|t| Term::parse(t)).collect()
}

fn split(s: &str) -> Vec<String> {
    let mut out = vec![];
    let mut current = String::new();
    for c in s.chars() {
        let so_far = current.trim();
        let in_pattern = so_far.starts_with('/') && !(so_far.len() > 1 && so_far.ends_with('/'));
        if matches!(c, ',' | ';') && !in_pattern {
            out.push(std::mem::take(&mut current));
        } else {
            current.push(c);
        }
    }
    out.push(current);
    out
}

/// A user's custom format: a name, and the terms a release's name matches
/// it by. A profile scores each.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomFormat {
    pub name: String,
    /// Any of them (or, if `all`, every one); none, any name.
    pub terms: Vec<Term>,
    pub all: bool,
    /// None of them.
    pub exclude: Vec<Term>,
}

impl CustomFormat {
    pub fn matches(&self, n: &Named) -> bool {
        let found = match self.all {
            true => self.terms.iter().all(|t| t.matches(n)),
            false => self.terms.is_empty() || self.terms.iter().any(|t| t.matches(n)),
        };
        found && !self.exclude.iter().any(|t| t.matches(n))
    }
}

/// The `customFormats` setting's entries (those without a name, or
/// without a term, left out).
pub fn formats_from(setting: Option<&Value>) -> Vec<CustomFormat> {
    let entries = setting.and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    entries
        .iter()
        .filter_map(|e| {
            let name = e.get("name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())?;
            let format = CustomFormat {
                name: name.to_owned(),
                terms: terms(e.get("terms")),
                all: e.get("matchAll").and_then(Value::as_bool).unwrap_or(false),
                exclude: terms(e.get("exclude")),
            };
            (!format.terms.is_empty() || !format.exclude.is_empty()).then_some(format)
        })
        .collect()
}

/// Each score a `formatScores` setting gives (`HDR=50, Bad group=-1000`,
/// or an object of them): a format's name and its score, or the text that
/// isn't one.
fn scores(setting: Option<&Value>) -> Vec<Result<(String, i32), String>> {
    let scored = |text: &str| {
        let (name, score) = text.rsplit_once('=')?;
        Some((name.trim().to_owned(), score.trim().parse().ok()?))
    };
    match setting {
        Some(Value::String(s)) => {
            let texts = s.split([',', ';']).map(str::trim).filter(|t| !t.is_empty());
            texts.map(|t| scored(t).ok_or_else(|| t.to_owned())).collect()
        }
        Some(Value::Object(o)) => {
            let score = |v: &Value| v.as_i64().and_then(|n| i32::try_from(n).ok());
            o.iter().map(|(k, v)| score(v).map(|n| (k.trim().to_owned(), n)).ok_or_else(|| k.clone())).collect()
        }
        _ => vec![],
    }
}

fn format_named<'a>(formats: &'a [CustomFormat], name: &str) -> Option<&'a CustomFormat> {
    formats.iter().find(|f| f.name.eq_ignore_ascii_case(name))
}

/// A profile's scores for `formats` ([`scores`]): each format it names, in
/// any case, and its score. One it doesn't know is left out, and
/// [`unscored`] says so.
pub fn scored(setting: Option<&Value>, formats: &[CustomFormat]) -> Vec<(CustomFormat, i32)> {
    let known = |(name, score): (String, i32)| Some((format_named(formats, &name)?.clone(), score));
    scores(setting).into_iter().flatten().filter_map(known).collect()
}

/// What [`scored`] leaves out of a setting, and why.
pub fn unscored(setting: Option<&Value>, formats: &[CustomFormat]) -> Vec<String> {
    let known = match formats {
        [] => "there are none".to_owned(),
        some => format!("they're {}", some.iter().map(|f| f.name.as_str()).collect::<Vec<_>>().join(", ")),
    };
    let why = |given: Result<(String, i32), String>| match given {
        Ok((name, _)) => format_named(formats, &name)
            .is_none()
            .then(|| format!("\"{name}\" isn't a custom format with terms: {known}")),
        Err(text) => Some(format!("\"{text}\" isn't format=score, such as HDR=50")),
    };
    scores(setting).into_iter().filter_map(why).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pattern_keeps_its_commas() {
        let got: Vec<String> = terms(Some(&Value::from("a, /x{1,3}/ ; b"))).iter().map(|t| t.to_string()).collect();
        assert_eq!(got, ["a", "/x{1,3}/", "b"]);
    }

    #[test]
    fn a_pattern_that_isnt_one_matches_nothing() {
        assert!(!Term::parse("/(/").matches(&Named::of("Film (2026)")));
    }
}
