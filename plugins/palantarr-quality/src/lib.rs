//! palantarr-plugin-palantarr-quality: quality profiles, and releases judged
//! under them (`release.score`), for every manager that fetches releases.
//!
//! What a release's name says of its quality is `palantarr-titles`'; what a
//! profile makes of it is here, its rules a corpus (`tests/cases.json`).

pub mod terms;
mod unknown;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use palantarr_sdk::{
    CheckOutcome, Doc, Manifest, OfferedCapability, PluginCheck, ReleaseScore, ReleaseScoreRequest, ReleaseScores,
    ReleaseToScore, Setting, SettingKind, protocol,
    runtime::{self, Plugin, PluginError},
    service,
};
use palantarr_titles::{
    media_type,
    quality::{ParsedQuality, Resolution, labels, parse_quality},
    release::{group, known_languages},
};
use serde_json::Value;
pub use terms::{CustomFormat, Named, Term};
use terms::{formats_from, scored, terms, terms_of};
pub use unknown::unknown;

pub const ID: &str = "palantarr-quality";

/// A quality profile: what may be taken, and what's enough.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Profile {
    pub id: String,
    pub name: String,
    /// The media types it's the default for, the first listing one; a
    /// profile listing none is the default for the rest.
    pub media_types: Vec<String>,
    /// Qualities that may be taken (`WEB-DL 1080p`); none, any.
    pub allowed: Vec<String>,
    /// The quality at which upgrades stop; none, anything on hand is enough.
    pub cutoff: String,
    pub min_score: i32,
    /// Torrents with fewer seeders are refused.
    pub min_seeders: i64,
    pub preferred_codecs: Vec<String>,
    /// Terms in a name worth a little more (`IMAX`), the first the most.
    pub preferred_words: Vec<Term>,
    /// Its own release terms.
    pub terms: ReleaseTerms,
    /// The release terms every profile shares, judged beside its own.
    pub global_terms: ReleaseTerms,
    /// The languages wanted (`French`); a release tagging only others is
    /// refused. None, any.
    pub languages: Vec<String>,
    /// Minutes after a release is published before it may be taken: a
    /// better one may appear meanwhile. A protocol's own delay, if set,
    /// is its instead.
    pub delay_minutes: i64,
    pub usenet_delay_minutes: Option<i64>,
    pub torrent_delay_minutes: Option<i64>,
    /// The protocol worth a little more, so it wins at the same score.
    pub preferred_protocol: Option<Protocol>,
    /// A whole (a season pack) wins when several of its parts are wanted.
    pub prefer_whole: bool,
    /// The custom formats it scores, and each one's score: a release's
    /// format score is theirs that its name matches. The global scores
    /// add those it doesn't name.
    pub formats: Vec<(CustomFormat, i32)>,
    /// Releases of a lower format score are refused.
    pub min_format_score: Option<i32>,
    /// At the quality on hand, a release of a better format score is an
    /// upgrade while what's on hand scores below this; none, only a better
    /// quality is.
    pub upgrade_until: Option<i32>,
}

/// Terms that refuse a release: any of `reject`, or none of `required`
/// (when it lists any).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReleaseTerms {
    pub reject: Vec<Term>,
    pub required: Vec<Term>,
}

impl ReleaseTerms {
    fn from(reject: Option<&Value>, required: Option<&Value>) -> Self {
        ReleaseTerms { reject: terms(reject), required: terms(required) }
    }

    /// Why they refuse `n`, if they do; `whose` names them in it
    /// (`global `).
    fn refusal(&self, n: &Named, whose: &str) -> Option<String> {
        if let Some(w) = self.reject.iter().find(|w| w.matches(n)) {
            return Some(format!("rejected {whose}word {w}"));
        }
        (!self.required.is_empty() && !self.required.iter().any(|w| w.matches(n))).then(|| {
            let listed: Vec<String> = self.required.iter().map(Term::to_string).collect();
            format!("none of the {whose}required terms ({})", listed.join(", "))
        })
    }
}

/// How a release is fetched, as a delay or a preference names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol {
    /// An `.nzb`.
    Usenet,
    /// A `.torrent` or a magnet.
    Torrent,
}

impl Protocol {
    fn named(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "usenet" => Some(Self::Usenet),
            "torrent" => Some(Self::Torrent),
            _ => None,
        }
    }

    fn of(r: &palantarr_sdk::Release) -> Option<Self> {
        match r.protocol_tag()? {
            protocol::NZB => Some(Self::Usenet),
            protocol::TORRENT | protocol::MAGNET => Some(Self::Torrent),
            _ => None,
        }
    }
}

impl std::fmt::Display for Protocol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Usenet => "usenet",
            Self::Torrent => "torrent",
        })
    }
}

impl Profile {
    /// The delay for a release fetched by `p`, and the protocol it's
    /// that protocol's own for.
    fn delay(&self, p: Option<Protocol>) -> (i64, Option<Protocol>) {
        let own = match p {
            Some(Protocol::Usenet) => self.usenet_delay_minutes,
            Some(Protocol::Torrent) => self.torrent_delay_minutes,
            None => None,
        };
        own.map_or((self.delay_minutes, None), |m| (m, p))
    }

    /// What `n`'s custom formats score under it, and which matched.
    fn format_score(&self, n: &Named) -> (i32, Vec<(&str, i32)>) {
        let matched: Vec<(&str, i32)> =
            self.formats.iter().filter(|(f, _)| f.matches(n)).map(|(f, s)| (f.name.as_str(), *s)).collect();
        (matched.iter().map(|(_, s)| s).sum(), matched)
    }

    /// What the release on hand, `have_release`, scores; none if it isn't
    /// known or there's no upgrading by format.
    fn on_hand_score(&self, have_release: Option<&str>) -> Option<i32> {
        self.upgrade_until?;
        let name = have_release.map(str::trim).filter(|s| !s.is_empty())?;
        Some(self.format_score(&Named::of(name)).0)
    }
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn rejecting(reject: Vec<Term>) -> ReleaseTerms {
    ReleaseTerms { reject, ..Default::default() }
}

/// The profiles when none are configured.
pub fn default_profiles() -> Vec<Profile> {
    let video = strings(&[media_type::MOVIE, media_type::SERIES]);
    let rejected = terms_of(&["cam", "ts", "hdcam", "sample"]);
    vec![
        Profile {
            id: "hd-1080p".into(),
            name: "HD 1080p".into(),
            media_types: video.clone(),
            allowed: strings(&[
                "HDTV 720p",
                "WEBRip 720p",
                "WEB-DL 720p",
                "Bluray 720p",
                "HDTV 1080p",
                "WEBRip 1080p",
                "WEB-DL 1080p",
                "Bluray 1080p",
                "Remux 1080p",
            ]),
            cutoff: "WEB-DL 1080p".into(),
            min_seeders: 1,
            preferred_codecs: strings(&["HEVC"]),
            terms: rejecting(rejected.clone()),
            prefer_whole: true,
            ..Default::default()
        },
        Profile {
            id: "uhd-2160p".into(),
            name: "Ultra HD 2160p".into(),
            media_types: video,
            allowed: strings(&[
                "WEB-DL 1080p",
                "Bluray 1080p",
                "Remux 1080p",
                "WEBRip 2160p",
                "WEB-DL 2160p",
                "Bluray 2160p",
                "Remux 2160p",
            ]),
            cutoff: "WEB-DL 2160p".into(),
            min_seeders: 1,
            preferred_codecs: strings(&["HEVC", "AV1"]),
            preferred_words: terms_of(&["IMAX", "Director's Cut"]),
            terms: rejecting(rejected),
            prefer_whole: true,
            ..Default::default()
        },
        Profile {
            id: "games".into(),
            name: "Games".into(),
            media_types: strings(&[media_type::GAME]),
            preferred_words: terms_of(&["USA", "World", "Europe"]),
            terms: rejecting(terms_of(&["beta", "demo", "proto", "sample"])),
            ..Default::default()
        },
        Profile {
            id: "any".into(),
            name: "Any".into(),
            terms: rejecting(terms_of(&["sample"])),
            prefer_whole: true,
            ..Default::default()
        },
    ]
}

/// The profiles the settings (each by its name) say: the `profiles`
/// setting's entries (those without an id or a name left out), scoring the
/// `customFormats` setting's; none, the defaults. Each judges the global
/// `rejectWords` and `requiredWords` too, and scores the global
/// `formatScores` it doesn't score itself.
pub fn profiles_from<'a>(setting: impl Fn(&str) -> Option<&'a Value>) -> Vec<Profile> {
    let formats = formats_from(setting("customFormats"));
    let global_terms = ReleaseTerms::from(setting("rejectWords"), setting("requiredWords"));
    let global_scores = scored(setting("formatScores"), &formats);
    let entries = setting("profiles").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let mut out: Vec<Profile> = entries
        .iter()
        .filter_map(|e| {
            let text = |k: &str| e.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
            let list = |k: &str| -> Vec<String> {
                let items: Vec<&str> = match e.get(k) {
                    Some(Value::String(s)) => s.split([',', ';']).collect(),
                    Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).collect(),
                    _ => vec![],
                };
                items.into_iter().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect()
            };
            let set = |k: &str| e.get(k).and_then(Value::as_i64);
            let number = |k: &str| set(k).unwrap_or(0);
            Some(Profile {
                id: text("id")?.to_ascii_lowercase(),
                name: text("name")?.to_owned(),
                media_types: list("mediaTypes"),
                allowed: list("allowed"),
                cutoff: text("cutoff").unwrap_or_default().to_owned(),
                min_score: number("minScore") as i32,
                min_seeders: number("minSeeders").max(0),
                preferred_codecs: list("preferredCodecs"),
                preferred_words: terms(e.get("preferredWords")),
                terms: ReleaseTerms::from(e.get("rejectWords"), e.get("requiredWords")),
                global_terms: ReleaseTerms::default(),
                languages: list("languages"),
                delay_minutes: number("delayMinutes").max(0),
                usenet_delay_minutes: set("usenetDelayMinutes").map(|n| n.max(0)),
                torrent_delay_minutes: set("torrentDelayMinutes").map(|n| n.max(0)),
                preferred_protocol: text("preferredProtocol").and_then(Protocol::named),
                prefer_whole: e.get("preferWhole").and_then(Value::as_bool).unwrap_or(true),
                formats: scored(e.get("formatScores"), &formats),
                min_format_score: set("minFormatScore").map(|n| n as i32),
                upgrade_until: set("upgradeUntilFormatScore").map(|n| n as i32),
            })
        })
        .collect();
    if out.is_empty() {
        out = default_profiles();
    }
    for p in &mut out {
        p.global_terms = global_terms.clone();
        let unscored: Vec<_> =
            global_scores.iter().filter(|(g, _)| !p.formats.iter().any(|(f, _)| f.name == g.name)).cloned().collect();
        p.formats.extend(unscored);
    }
    out
}

/// The profile `named` (its id or name; another manager's name, the one
/// its resolution suggests), else `fallback` likewise, else the media
/// type's default.
pub fn profile_for<'a>(
    profiles: &'a [Profile],
    media_type: &str,
    named: Option<&str>,
    fallback: Option<&str>,
) -> &'a Profile {
    let found = |name: Option<&str>| {
        let n = name.map(str::trim).filter(|s| !s.is_empty())?;
        profiles
            .iter()
            .find(|p| p.id.eq_ignore_ascii_case(n) || p.name.eq_ignore_ascii_case(n))
            .or_else(|| suggested(profiles, n))
    };
    found(named)
        .or_else(|| found(fallback))
        .or_else(|| profiles.iter().find(|p| p.media_types.iter().any(|m| m == media_type)))
        .or_else(|| profiles.iter().find(|p| p.media_types.is_empty()))
        .unwrap_or(&profiles[0])
}

/// The profile a name's resolution suggests (`Ultra-HD` the one whose id
/// says 2160 or 4k), nearest first.
fn suggested<'a>(profiles: &'a [Profile], name: &str) -> Option<&'a Profile> {
    let lower = name.to_ascii_lowercase();
    // (what the name says, what a profile's id says to match it).
    let tiers: [(&[&str], &[&str]); 3] = [
        (&["2160", "4k", "uhd", "ultra"], &["2160", "4k", "uhd"]),
        (&["1080", "hd", "bluray"], &["1080", "hd"]),
        (&["any"], &["any"]),
    ];
    let (_, ids) = tiers.iter().find(|(says, _)| says.iter().any(|s| lower.contains(s)))?;
    ids.iter().find_map(|hint| profiles.iter().find(|p| p.id.contains(hint)))
}

/// Whether `release` is the quality `allowed` names; one whose source
/// isn't known, by its resolution alone.
fn allows(allowed: &ParsedQuality, release: &ParsedQuality) -> bool {
    allowed.resolution == release.resolution && (release.source.is_none() || allowed.source == release.source)
}

/// The resolution a picture `height` pixels high is labelled by: a
/// widescreen crop (1920x800) is still its width's.
fn resolution_of(height: i64) -> Option<Resolution> {
    match height {
        ..=0 => None,
        1600.. => Some(Resolution::P2160),
        800.. => Some(Resolution::P1080),
        536.. => Some(Resolution::P720),
        _ => Some(Resolution::Sd),
    }
}

/// A release's quality as its name says it, its file's own (as read) over
/// that where it's here; its resolution, if neither gives one, by its
/// picture's height.
fn quality_of(asked: &ReleaseToScore) -> ParsedQuality {
    let r = &asked.release;
    let mut q = parse_quality(&r.title);
    if let Some(read) = asked.file_quality.as_deref().map(parse_quality) {
        q = ParsedQuality { resolution: read.resolution, source: read.source, ..q };
    }
    if q.resolution.is_none() {
        q.resolution = r.video_height.and_then(resolution_of);
    }
    q
}

fn rank_of(label: &str) -> u32 {
    parse_quality(label).rank()
}

/// Whether the quality `have` (as a name says it) meets `profile`'s
/// cutoff, and the release on hand (`have_release`, if known) its
/// upgrade-until format score. A quality not known (none, or a name that
/// says none) isn't known to be below it: met, so what's on hand isn't
/// fetched again on its own.
pub fn cutoff_met(profile: &Profile, have: Option<&str>, have_release: Option<&str>) -> bool {
    let Some(have) = have.filter(|h| parse_quality(h).named().is_some()) else { return true };
    let quality = profile.cutoff.trim().is_empty() || rank_of(have) >= rank_of(&profile.cutoff);
    let formats = profile.on_hand_score(have_release).zip(profile.upgrade_until).is_none_or(|(on, until)| on >= until);
    quality && formats
}

/// Why `name`'s languages aren't wanted by `profile`, if they aren't: it
/// tags some, none of them wanted. One tagging none is taken as in the
/// language wanted, and several unnamed (`Multi`) as including it.
fn unwanted_language(profile: &Profile, name: &Named) -> Option<String> {
    let wanted = &profile.languages;
    let tagged = name.languages();
    let fits = |l: &&str| *l == "Multi" || wanted.iter().any(|w| w.eq_ignore_ascii_case(l));
    (!wanted.is_empty() && !tagged.is_empty() && !tagged.iter().any(fits))
        .then(|| format!("{} not wanted by {}", tagged.join(", "), profile.name))
}

/// What's on hand: its quality as a name says it, and the release it came
/// from, if that's known.
#[derive(Clone, Copy, Debug, Default)]
pub struct OnHand<'a> {
    pub quality: Option<&'a str>,
    pub release: Option<&'a str>,
}

/// Why `r` is held at `now` under `profile`'s delay for its protocol, if
/// it is: published less than its minutes ago. One of no known date isn't.
fn held(profile: &Profile, r: &palantarr_sdk::Release, now: DateTime<Utc>) -> Option<String> {
    let (delay, own) = profile.delay(Protocol::of(r));
    if delay <= 0 {
        return None;
    }
    let published = DateTime::parse_from_rfc3339(r.publish_date.as_deref()?.trim()).ok()?;
    let age = (now - published.with_timezone(&Utc)).num_minutes().max(0);
    let whose = own.map(|p| format!("{p} ")).unwrap_or_default();
    (age < delay).then(|| format!("held: published {age} minutes ago, {whose}delay {delay} minutes"))
}

/// Whether `r` (its quality `q`) revises the release on hand, `have`, of
/// the same quality: a PROPER (by any group) or a REPACK (by the group on
/// hand, where both are named) of one that's neither. Not when what's on
/// hand isn't known: it may be the revision.
fn revises(have: Option<&str>, r: &palantarr_sdk::Release, q: &ParsedQuality) -> bool {
    let Some(have) = have.map(str::trim).filter(|s| !s.is_empty()) else { return false };
    let on_hand = parse_quality(have);
    if on_hand.proper || on_hand.repack {
        return false;
    }
    let same_group = || match (group(have), group(&r.title)) {
        (Some(a), Some(b)) => a.eq_ignore_ascii_case(&b),
        _ => true,
    };
    q.proper || (q.repack && same_group())
}

/// One release judged under `profile` at `now`, given what's on hand.
pub fn judge(profile: &Profile, have: OnHand<'_>, asked: &ReleaseToScore, now: DateTime<Utc>) -> ReleaseScore {
    let r = &asked.release;
    let q = quality_of(asked);
    let quality = q.label();
    let refused =
        |why: String| ReleaseScore { accepted: false, score: 0, quality: quality.clone(), reasons: vec![why] };
    let name = Named::new(&r.title, q.clone());
    let (format_score, formats) = profile.format_score(&name);

    let why_not = refusal(profile, &name, asked, &q)
        .or_else(|| not_better(profile, have, r, &q, format_score))
        .or_else(|| held(profile, r, now));
    if let Some(why) = why_not {
        return refused(why);
    }

    let rank = q.rank();
    let mut score = rank as i32;
    let mut reasons = vec![format!("{quality} ({rank})")];
    let mut add = |points: i32, why: String| {
        score += points;
        reasons.push(format!("{why} ({points:+})"));
    };
    if !profile.cutoff.trim().is_empty() && rank >= rank_of(&profile.cutoff) {
        add(80, "meets the cutoff".into());
    }
    if let Some(p) = &asked.parts {
        if p.whole && profile.prefer_whole && p.wanted >= 2 {
            add(200 + p.covered.min(24) as i32 * 15, format!("whole, {} wanted", p.covered));
        } else if p.whole && p.wanted == 1 {
            add(-40, "whole, for one part".into());
        } else if !p.whole && p.covered > 1 {
            add(p.covered as i32 * 20, format!("{} parts", p.covered));
        }
    }
    if q.proper || q.repack {
        add(25, "proper or repack".into());
    }
    if let Some(codec) = &q.codec
        && profile.preferred_codecs.iter().any(|c| c.eq_ignore_ascii_case(codec))
    {
        add(30, format!("codec {codec}"));
    }
    let n = profile.preferred_words.len();
    for (i, w) in profile.preferred_words.iter().enumerate().filter(|(_, w)| w.matches(&name)) {
        add(15 + 5 * (n - 1 - i) as i32, format!("preferred {w}"));
    }
    if let Some(p) = profile.preferred_protocol.filter(|p| Protocol::of(r) == Some(*p)) {
        add(25, format!("preferred protocol {p}"));
    }
    for (format, points) in formats {
        add(points, format!("format {format}"));
    }
    if let Some(s) = r.seeders.filter(|s| *s > 0) {
        add((s.min(100) / 5) as i32, format!("{s} seeders"));
    }

    let below = |why: String| ReleaseScore { accepted: false, score, quality: quality.clone(), reasons: vec![why] };
    if let Some(min) = profile.min_format_score
        && format_score < min
    {
        return below(format!("format score {format_score}, below the minimum {min}"));
    }
    if score < profile.min_score {
        return below(format!("scored {score}, below the minimum {}", profile.min_score));
    }
    ReleaseScore { accepted: true, score, quality, reasons }
}

/// Why `profile` refuses the release `asked` about (`name`, of quality `q`) whatever's on hand:
/// a refused term or language, nothing to fetch, too few seeders, or a
/// quality it doesn't allow.
fn refusal(profile: &Profile, name: &Named, asked: &ReleaseToScore, q: &ParsedQuality) -> Option<String> {
    let r = &asked.release;
    if let Some(why) = profile.global_terms.refusal(name, "global ").or_else(|| profile.terms.refusal(name, "")) {
        return Some(why);
    }
    if let Some(why) = unwanted_language(profile, name) {
        return Some(why);
    }
    if r.source().is_none() && asked.file_quality.is_none() {
        return Some("nothing to fetch".into());
    }
    if matches!(r.protocol_tag(), Some(protocol::TORRENT | protocol::MAGNET))
        && profile.min_seeders > 0
        && let Some(s) = r.seeders
        && s < profile.min_seeders
    {
        return Some(format!("{s} seeders, fewer than {}", profile.min_seeders));
    }
    let allowed = |a: &String| allows(&parse_quality(a), q);
    (!profile.allowed.is_empty() && !profile.allowed.iter().any(allowed))
        .then(|| format!("{} not allowed by {}", q.label(), profile.name))
}

/// Why `r` (of quality `q`, its formats scoring `format_score`) isn't an
/// upgrade over what's on hand, if it isn't: a lower quality, or the same
/// with no better formats and no revision of it.
fn not_better(
    profile: &Profile,
    have: OnHand<'_>,
    r: &palantarr_sdk::Release,
    q: &ParsedQuality,
    format_score: i32,
) -> Option<String> {
    let have_quality = have.quality.map(str::trim).filter(|s| !s.is_empty())?;
    let (rank, have_rank) = (q.rank(), rank_of(have_quality));
    let better_formats = profile
        .on_hand_score(have.release)
        .zip(profile.upgrade_until)
        .is_some_and(|(on, until)| on < until && format_score > on);
    let revision = rank == have_rank && revises(have.release, r, q);
    (rank < have_rank || (rank == have_rank && !better_formats && !revision))
        .then(|| format!("{} not better than {have_quality}", q.label()))
}

/// `release.score` under `profiles`, at `now`.
pub fn score(
    profiles: &[Profile],
    req: &ReleaseScoreRequest,
    now: DateTime<Utc>,
) -> Result<ReleaseScores, PluginError> {
    let profile = profile_for(profiles, &req.media_type, req.profile.as_deref(), req.fallback.as_deref());
    let have = OnHand { quality: req.have.as_deref(), release: req.have_release.as_deref() };
    Ok(ReleaseScores {
        profile: profile.id.clone(),
        cutoff_met: cutoff_met(profile, have.quality, have.release),
        scores: req.releases.iter().map(|r| judge(profile, have, r, now)).collect(),
    })
}

/// Quality profiles, and releases judged under them.
#[derive(Clone, Default)]
pub struct Quality;

impl Quality {
    pub fn handle_capability_with(
        &self,
        profiles: &[Profile],
        capability: &str,
        payload: Value,
    ) -> Result<Value, PluginError> {
        self.handle_capability_at(profiles, Utc::now(), capability, payload)
    }

    /// As [`Self::handle_capability_with`], judged at `now`.
    pub fn handle_capability_at(
        &self,
        profiles: &[Profile],
        now: DateTime<Utc>,
        capability: &str,
        payload: Value,
    ) -> Result<Value, PluginError> {
        match capability {
            service::RELEASE_SCORE => {
                let req: ReleaseScoreRequest = serde_json::from_value(payload)
                    .map_err(|e| PluginError::BadRequest(format!("invalid {} body: {e}", service::RELEASE_SCORE)))?;
                serde_json::to_value(score(profiles, &req, now)?).map_err(PluginError::upstream)
            }
            _ => Err(PluginError::Unsupported),
        }
    }
}

/// The codecs a release's name is read as ([`parse_quality`]), each with
/// the name it's picked by.
const CODECS: [(&str, &str); 4] =
    [("AV1", "AV1"), ("HEVC", "HEVC / H.265"), ("H264", "H.264 / AVC"), ("XviD", "XviD / DivX")];

/// Each of `values`, picked by itself.
fn as_named<V: Into<String>>(values: impl IntoIterator<Item = V>) -> impl Iterator<Item = (String, String)> {
    values.into_iter().map(|v| v.into()).map(|v| (v.clone(), v))
}

fn profile_fields() -> Vec<Setting> {
    vec![
        Setting::new("id", "Profile ID", SettingKind::Text).required().describe("Its slug, such as hd-1080p."),
        Setting::new("name", "Name", SettingKind::Text).required(),
        Setting::new("mediaTypes", "Default for", SettingKind::Text)
            .describe("Comma-separated media types it's the default for; none, every other."),
        Setting::new("allowed", "Allowed qualities", SettingKind::Text)
            .options(as_named(labels()))
            .several()
            .describe("What may be fetched; none, any. A resolution alone is a release whose source isn't known."),
        Setting::new("cutoff", "Cutoff", SettingKind::Text)
            .options(as_named(labels()))
            .describe("The quality at which upgrades stop; none, whatever's on hand is enough."),
        Setting::new("minScore", "Minimum score", SettingKind::Number)
            .default_value(0)
            .describe("Releases scoring less, all told, are refused."),
        Setting::new("minSeeders", "Minimum seeders", SettingKind::Number)
            .default_value(1)
            .describe("Torrents with fewer people sharing them are refused."),
        Setting::new("preferredCodecs", "Preferred codecs", SettingKind::Text)
            .options(CODECS)
            .several()
            .describe("Worth a little more; none, no codec is."),
        Setting::new("preferredWords", "Preferred words", SettingKind::Text)
            .describe("Comma-separated terms worth a little more, the first the most, such as IMAX."),
        Setting::new("rejectWords", "Rejected words", SettingKind::Text)
            .describe("Comma-separated terms that refuse a release, such as CAM, SAMPLE."),
        Setting::new("requiredWords", "Required words", SettingKind::Text)
            .describe("Comma-separated terms a release must have one of; none, any."),
        Setting::new("preferWhole", "Prefer whole packs", SettingKind::Bool)
            .default_value(true)
            .describe("A season pack wins when several of its episodes are wanted."),
        Setting::new("languages", "Languages", SettingKind::Text)
            .options(as_named(known_languages()))
            .several()
            .describe("Those wanted; a release tagging only others is refused. None, any."),
        Setting::new("delayMinutes", "Delay (minutes)", SettingKind::Number)
            .default_value(0)
            .describe("How long after a release is published before it's taken, for a better one to appear."),
        Setting::new("usenetDelayMinutes", "Usenet delay (minutes)", SettingKind::Number)
            .describe("The delay for a Usenet release instead; unset, the delay above."),
        Setting::new("torrentDelayMinutes", "Torrent delay (minutes)", SettingKind::Number)
            .describe("The delay for a torrent instead; unset, the delay above."),
        Setting::new("preferredProtocol", "Preferred protocol", SettingKind::Text)
            .options([("usenet", "Usenet"), ("torrent", "Torrent")])
            .describe("Worth a little more, so it wins at the same score."),
        Setting::new("formatScores", "Custom format scores", SettingKind::Text)
            .describe("Comma-separated format=score, such as HDR=50, Bad group=-1000."),
        Setting::new("minFormatScore", "Minimum format score", SettingKind::Number)
            .describe("Releases whose custom formats score less are refused."),
        Setting::new("upgradeUntilFormatScore", "Upgrade until format score", SettingKind::Number)
            .describe("At the same quality, a better-scoring release is taken until what's on hand scores this."),
    ]
}

fn format_fields() -> Vec<Setting> {
    vec![
        Setting::new("name", "Name", SettingKind::Text).required(),
        Setting::new("terms", "Terms", SettingKind::Text).describe(
            "Comma-separated: a word or phrase, a /pattern/, or resolution:, source:, quality:, codec:, group: or language: and its value.",
        ),
        Setting::new("matchAll", "Match all terms", SettingKind::Bool)
            .default_value(false)
            .describe("Every term, not any one."),
        Setting::new("exclude", "Excluded terms", SettingKind::Text).describe("Comma-separated; a name with any isn't it."),
    ]
}

#[async_trait]
impl Plugin for Quality {
    fn manifest(&self) -> Manifest {
        Manifest {
            uses: vec![palantarr_sdk::uses::Use::Tools],
            id: ID.into(),
            name: "Palantarr Quality".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            offers: vec![OfferedCapability::new(service::RELEASE_SCORE)],
            settings: vec![
                Setting::new("profiles", "Quality profiles", SettingKind::List)
                    .fields(profile_fields())
                    .describe("What may be fetched and what's enough; none, the built-in HD, Ultra HD, Games and Any.")
                    .testable(),
                Setting::new("customFormats", "Custom formats", SettingKind::List)
                    .fields(format_fields())
                    .describe("Named sets of terms a release's name is matched against; each profile scores them.")
                    .testable(),
                Setting::new("rejectWords", "Rejected words, every profile", SettingKind::Text)
                    .describe("Comma-separated terms that refuse a release under any profile."),
                Setting::new("requiredWords", "Required words, every profile", SettingKind::Text)
                    .describe("Comma-separated terms a release must have one of under any profile, beside its own."),
                Setting::new("formatScores", "Custom format scores, every profile", SettingKind::Text)
                    .describe("Comma-separated format=score, for each profile that doesn't score that format itself."),
            ],
            checks: vec![PluginCheck::settings()],
            docs: vec![
                Doc::operating("Quality", "Which releases are fetched, and when an upgrade stops."),
                Doc::administering("Quality", "Quality profiles shared by every manager."),
            ],
            ..Default::default()
        }
    }

    async fn handle_capability(&self, capability: &str, payload: Value) -> Result<Value, PluginError> {
        let settings = runtime::settings();
        let profiles = profiles_from(|k| settings.values.get(k));
        self.handle_capability_with(&profiles, capability, payload)
    }

    async fn check(&self, id: &str) -> Result<CheckOutcome, PluginError> {
        if id != PluginCheck::SETTINGS {
            return Err(PluginError::BadRequest(format!("no check {id}")));
        }
        let settings = runtime::settings();
        Ok(CheckOutcome::known(&unknown(|k| settings.values.get(k))))
    }

    async fn test_setting(&self, id: &str, entry: Value) -> Result<CheckOutcome, PluginError> {
        unknown::tested(id, &entry, runtime::settings().values.get("customFormats"))
    }

    palantarr_sdk::guides!();
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(Quality, Quality);
