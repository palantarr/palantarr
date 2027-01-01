//! A release's quality as its name says it: resolution, source, codec,
//! and whether it's a proper, a repack or HDR; a file's resolution and
//! codec as its headers say them, over its name's; and its rank.

use serde::{Deserialize, Serialize};

/// Resolution tier extracted from a release or filename.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Resolution {
    Unknown,
    Sd,
    P720,
    P1080,
    P2160,
}

impl Resolution {
    pub fn label(self) -> &'static str {
        match self {
            Self::Unknown => "",
            Self::Sd => "480p",
            Self::P720 => "720p",
            Self::P1080 => "1080p",
            Self::P2160 => "2160p",
        }
    }
}

/// Video source extracted from a release or filename.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Unknown,
    Dvd,
    Hdtv,
    WebRip,
    WebDl,
    Bluray,
    Remux,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Self::Unknown => "",
            Self::Dvd => "DVD",
            Self::Hdtv => "HDTV",
            Self::WebRip => "WEBRip",
            Self::WebDl => "WEB-DL",
            Self::Bluray => "Bluray",
            Self::Remux => "Remux",
        }
    }
}

/// Quality as a release or file name says it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedQuality {
    pub resolution: Option<Resolution>,
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codec: Option<String>,
    #[serde(default)]
    pub proper: bool,
    #[serde(default)]
    pub repack: bool,
    #[serde(default)]
    pub hdr: bool,
}

impl ParsedQuality {
    /// Canonical display string such as `"WEB-DL 1080p"`, `"Bluray 2160p"`, `"Remux 1080p"`, or `"720p"`.
    pub fn label(&self) -> String {
        let src = self.source.map(Source::label).unwrap_or("");
        let res = self.resolution.map(Resolution::label).unwrap_or("");
        match (src.is_empty(), res.is_empty()) {
            (false, false) => format!("{src} {res}"),
            (false, true) => src.to_owned(),
            (true, false) => res.to_owned(),
            (true, true) => "Unknown".to_owned(),
        }
    }
}

impl ParsedQuality {
    /// Its label, if the name said anything of its quality.
    pub fn named(&self) -> Option<String> {
        (self.resolution.is_some() || self.source.is_some()).then(|| self.label())
    }

    /// The resolution's label, if the name gave one.
    pub fn resolution_label(&self) -> Option<String> {
        self.resolution.map(|r| r.label().to_owned()).filter(|l| !l.is_empty())
    }

    /// The source's label, if the name gave one.
    pub fn source_label(&self) -> Option<String> {
        self.source.map(|s| s.label().to_owned()).filter(|l| !l.is_empty())
    }

    /// This (a name's reading), with what the file's own video says over
    /// it, each where its headers say: its codec (`codec`, as its
    /// container names it, [`codec_of_container`]) and its resolution (by
    /// its picture `size`, [`resolution_of_size`]). The headers are the
    /// file's; a name may be anybody's.
    pub fn seen(self, codec: Option<&str>, size: Option<(u32, u32)>) -> Self {
        ParsedQuality {
            resolution: size.and_then(resolution_of_size).or(self.resolution),
            codec: codec.and_then(codec_of_container).map(str::to_owned).or(self.codec),
            ..self
        }
    }

    /// This, with what `recorded` (a label) says where this says nothing.
    pub fn or_recorded(self, recorded: Option<&str>) -> Self {
        let was = recorded.map(parse_quality).unwrap_or_default();
        ParsedQuality { resolution: self.resolution.or(was.resolution), source: self.source.or(was.source), ..self }
    }

    /// How good it is, to compare and to hold to a cutoff: resolution
    /// first, then source.
    pub fn rank(&self) -> u32 {
        let resolution = match self.resolution {
            Some(Resolution::P2160) => 400,
            Some(Resolution::P1080) => 300,
            Some(Resolution::P720) => 200,
            Some(Resolution::Sd) => 100,
            Some(Resolution::Unknown) | None => 50,
        };
        let source = match self.source {
            Some(Source::Remux) => 70,
            Some(Source::Bluray) => 55,
            Some(Source::WebDl) => 45,
            Some(Source::WebRip) => 35,
            Some(Source::Hdtv) => 20,
            Some(Source::Dvd) => 10,
            Some(Source::Unknown) | None => 0,
        };
        resolution + source
    }
}

/// Every quality a name can say, as its label: a source alone, then each
/// resolution, alone and with each source, the lowest first. A DVD's
/// picture is never above 480p.
pub fn labels() -> Vec<String> {
    let sources = [Source::Dvd, Source::Hdtv, Source::WebRip, Source::WebDl, Source::Bluray, Source::Remux];
    let resolutions = [Resolution::Sd, Resolution::P720, Resolution::P1080, Resolution::P2160];
    let mut labels = vec![];
    for resolution in std::iter::once(None).chain(resolutions.map(Some)) {
        for source in std::iter::once(None).chain(sources.map(Some)) {
            let made = source != Some(Source::Dvd) || resolution <= Some(Resolution::Sd);
            let quality = ParsedQuality { resolution, source, ..Default::default() };
            labels.extend(quality.named().filter(|_| made));
        }
    }
    labels
}

/// The quality a file or release `name` says, as a label (`1080p WEB-DL`).
pub fn label_of(name: &str) -> String {
    parse_quality(name).label()
}

/// Parses quality tags (`resolution`, `source`, `codec`, `proper`, `repack`, `hdr`) from any release name.
pub fn parse_quality(input: &str) -> ParsedQuality {
    let lower = input.to_ascii_lowercase();
    let tokens: Vec<&str> =
        lower.split(|c: char| !c.is_ascii_alphanumeric() && c != '-').filter(|t| !t.is_empty()).collect();
    let has = |want: &[&str]| has_token(&tokens, want);
    ParsedQuality {
        resolution: resolution_of(&tokens),
        source: source_of(&tokens, &lower),
        codec: codec_of(&tokens, &lower),
        proper: has(&["proper"]),
        repack: has(&["repack", "rerip"]) || tokens.iter().any(|t| is_revision(t)),
        hdr: has(&["hdr", "hdr10", "hdr10plus", "dv", "dovi"]) || lower.contains("dolby vision"),
    }
}

/// Whether one of `tokens` is one of `want`; a hyphenated token also by
/// its parts: in `H265-NTb` the codec is the part before the release group.
fn has_token(tokens: &[&str], want: &[&str]) -> bool {
    tokens.iter().any(|t| want.contains(t) || (t.contains('-') && t.split('-').any(|p| want.contains(&p))))
}

/// The resolution `tokens` name, the highest, by a token or a hyphenated
/// token's parts (`BluRay-1080p`); SD only when none higher.
fn resolution_of(tokens: &[&str]) -> Option<Resolution> {
    let mut found = None;
    for tok in tokens.iter().flat_map(|t| std::iter::once(*t).chain(t.split('-'))) {
        let named = match tok {
            "2160p" | "4k" | "uhd" => Resolution::P2160,
            "1080p" | "1080i" => Resolution::P1080,
            "720p" => Resolution::P720,
            "576p" | "480p" | "sd" | "sdtv" => Resolution::Sd,
            _ => continue,
        };
        if named == Resolution::P2160 || found.is_none() || (named != Resolution::Sd && found < Some(named)) {
            found = Some(named);
        }
    }
    found
}

/// The source `tokens` (of `lower`, the name lowercased) name; hyphenated
/// forms (web-dl) and their parts too.
fn source_of(tokens: &[&str], lower: &str) -> Option<Source> {
    let has = |want: &[&str]| has_token(tokens, want);
    if has(&["remux"]) {
        Some(Source::Remux)
    } else if has(&["bluray", "blu-ray", "bdrip", "brrip", "bdremux"]) {
        Some(if lower.contains("remux") { Source::Remux } else { Source::Bluray })
    } else if has(&["webrip", "web-rip"]) {
        Some(Source::WebRip)
    } else if has(&["web-dl", "webdl"]) || contains_web_dl(lower) {
        Some(Source::WebDl)
    } else if has(&["hdtv", "pdtv", "dsr", "hdtvrip"]) {
        Some(Source::Hdtv)
    } else if has(&["dvd", "dvdrip", "dvd-rip", "dvdr", "dvd5", "dvd9", "mdvdr"]) {
        Some(Source::Dvd)
    } else if has(&["web", "webhd"]) {
        // A scene `WEB` is the stream as served, untouched: a WEB-DL (its
        // encode is a `WEBRip`). Last, as it's a title's word too
        // (`Charlottes.Web.2006.DVDRip`).
        Some(Source::WebDl)
    } else {
        None
    }
}

/// The codec `tokens` (of `lower`, the name lowercased) name.
fn codec_of(tokens: &[&str], lower: &str) -> Option<String> {
    let has = |want: &[&str]| has_token(tokens, want);
    let codec = if has(&["av1"]) {
        "AV1"
    } else if has(&["x265", "h265", "h-265", "hevc"]) || lower.contains("h.265") {
        "HEVC"
    } else if has(&["x264", "h264", "h-264", "avc"]) || lower.contains("h.264") {
        "H264"
    } else if has(&["xvid", "divx"]) {
        "XviD"
    } else {
        return None;
    };
    Some(codec.into())
}

/// The resolution a picture `width` by `height` is, by either side: a
/// film cropped to scope (1920x800) is still 1080p, an anamorphic one
/// (1440x1080) too. None for no picture.
pub fn resolution_of_size((width, height): (u32, u32)) -> Option<Resolution> {
    Some(match (width, height) {
        (0, _) | (_, 0) => return None,
        (w, h) if w >= 3200 || h >= 1800 => Resolution::P2160,
        (w, h) if w >= 1600 || h >= 1000 => Resolution::P1080,
        (w, h) if w >= 1100 || h >= 700 => Resolution::P720,
        _ => Resolution::Sd,
    })
}

/// The codec, as a name says it (`HEVC`), that a file's container names
/// `codec`: Matroska's codec id (`V_MPEGH/ISO/HEVC`), an MP4's sample
/// entry (`hvc1`), an AVI's FourCC (`XVID`), a transport stream's type
/// (`h264`). None for one not known here.
pub fn codec_of_container(codec: &str) -> Option<&'static str> {
    Some(match codec.trim().to_ascii_lowercase().as_str() {
        "v_mpegh/iso/hevc" | "hvc1" | "hev1" | "hevc" | "h265" | "x265" => "HEVC",
        "v_mpeg4/iso/avc" | "avc1" | "avc3" | "h264" | "x264" | "avc" => "H264",
        "v_av1" | "av01" | "av1" => "AV1",
        "v_vp9" | "vp09" | "vp9" => "VP9",
        "xvid" | "divx" | "dx50" | "div3" | "fmp4" | "mp4v" | "mpeg4" | "v_mpeg4/iso/asp" | "v_mpeg4/iso/sp" => "XviD",
        "v_mpeg2" | "mpeg2video" | "mpg2" | "mp2v" => "MPEG2",
        "wvc1" | "vc1" | "vc-1" => "VC1",
        _ => return None,
    })
}

/// Whether `token` (lowercase) is an episode's second or later version
/// (`13v2`, `s01e05v2`, `e05v3`): its group's repack.
fn is_revision(token: &str) -> bool {
    let Some((number, version)) = token.rsplit_once('v') else { return false };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let episode = match number.strip_prefix('s').and_then(|rest| rest.split_once('e')) {
        Some((season, episode)) => digits(season) && digits(episode),
        None => digits(number.strip_prefix('e').unwrap_or(number)),
    };
    episode && matches!(version.as_bytes(), [b'2'..=b'9'])
}

fn contains_web_dl(lower: &str) -> bool {
    lower.contains("web.dl") || lower.contains("web_dl") || lower.contains("web dl") || lower.contains("web-dl")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_reads_back_as_itself() {
        for label in ["WEB-DL 1080p", "Bluray 2160p", "Remux 1080p", "HDTV 720p", "BluRay-1080p", "WEBRip-720p"] {
            let q = parse_quality(label);
            assert!(q.resolution.is_some() && q.source.is_some(), "{label}: {q:?}");
            assert_eq!(parse_quality(&q.label()), q, "{label}");
        }
    }

    #[test]
    fn every_label_reads_back_as_itself_once() {
        let mut labels = labels();
        for label in &labels {
            assert_eq!(&label_of(label), label);
        }
        let all = labels.len();
        labels.sort();
        labels.dedup();
        assert_eq!(labels.len(), all);
        assert!(labels.iter().any(|l| l == "WEB-DL 1080p") && !labels.iter().any(|l| l == "DVD 1080p"), "{labels:?}");
    }

    #[test]
    fn rank_is_resolution_then_source() {
        let rank = |s: &str| parse_quality(s).rank();
        assert!(rank("Remux 2160p") > rank("WEB-DL 2160p"));
        assert!(rank("WEBRip 2160p") > rank("Remux 1080p"));
        assert!(rank("HDTV 720p") > rank("DVD 480p"));
    }
}
