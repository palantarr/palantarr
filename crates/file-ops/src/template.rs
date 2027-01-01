//! Template-based relative path and filename formatting with cross-platform
//! sanitization (Linux, macOS, Windows).
//!
//! Example templates:
//! - `"{title} ({year})/{title} ({year}).{ext}"`
//! - `"{series}/Season {season:02}/{series} - S{season:02}E{episode:02} - {episode_title}.{ext}"`

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use palantarr_sdk::file_names::windows_reserved;

use crate::error::{FileOpsError, Result};

/// Maximum UTF-8 byte length of a single sanitized path segment (safely below
/// the 255-byte limit of ext4, APFS, and NTFS).
const MAX_SEGMENT_BYTES: usize = 240;

/// Key-value variables bound into a path template.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TemplateContext {
    values: BTreeMap<String, String>,
}

impl TemplateContext {
    /// Creates an empty template context.
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts or replaces a variable (builder style).
    pub fn with(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.values.insert(key.into(), value.into());
        self
    }

    /// Inserts or replaces a variable in place.
    pub fn set(&mut self, key: impl Into<String>, value: impl Into<String>) -> &mut Self {
        self.values.insert(key.into(), value.into());
        self
    }

    /// Inserts a variable a title may lack: empty when `value` is `None`.
    pub fn with_opt(self, key: impl Into<String>, value: Option<impl Into<String>>) -> Self {
        self.with(key, value.map(Into::into).unwrap_or_default())
    }

    /// The names a template may use, sorted.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.values.keys().map(String::as_str)
    }

    /// Looks up a variable value by name.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(String::as_str)
    }
}

/// Renders a relative path from `template` and `ctx`, sanitizing every path
/// segment for Windows, macOS, and Linux filesystems.
///
/// - Rejects absolute templates (leading `/` or `\`, or Windows drive prefix)
///   and literal `..` segments with [`FileOpsError::PathTraversal`].
/// - Variable values are sanitized *within* their segment so values containing
///   `/` or `..` can never inject extra directories or traverse upward.
/// - Refuses a placeholder `ctx` doesn't have
///   ([`FileOpsError::UnknownPlaceholder`]); one it has empty is left out.
/// - Supports optional zero-padding on integer values via `{name:02}` syntax.
/// - Collapses empty wrapper pairs like `()` or `[]` left behind when an
///   optional placeholder resolves to empty.
pub fn render_template(template: &str, ctx: &TemplateContext) -> Result<PathBuf> {
    let trimmed = template.trim();
    if trimmed.is_empty() {
        return Err(FileOpsError::EmptyPath);
    }
    if trimmed.starts_with('/') || trimmed.starts_with('\\') || has_windows_drive_prefix(trimmed) {
        return Err(FileOpsError::PathTraversal { path: PathBuf::from(template) });
    }

    let raw_segments: Vec<&str> = trimmed.split(['/', '\\']).collect();
    let mut rendered_segments: Vec<String> = Vec::with_capacity(raw_segments.len());

    for raw in raw_segments {
        if raw == ".." {
            return Err(FileOpsError::PathTraversal { path: PathBuf::from(template) });
        }
        if raw.is_empty() || raw == "." {
            continue;
        }
        let expanded = expand_segment(raw, ctx)?;
        let sanitized = sanitize_segment(&expanded);
        if !sanitized.is_empty() {
            rendered_segments.push(sanitized);
        }
    }

    if rendered_segments.is_empty() {
        return Err(FileOpsError::EmptyPath);
    }

    let mut out = PathBuf::new();
    for seg in rendered_segments {
        out.push(seg);
    }
    debug_assert!(!out.is_absolute());
    Ok(out)
}

/// Whether `template` can name a file by `names` alone, whatever they're
/// filled in with: no other placeholder in it, and nothing malformed.
pub fn check_template(template: &str, names: &[&str]) -> Result<()> {
    // A number, so each takes `:02`.
    let ctx = names.iter().fold(TemplateContext::new(), |ctx, name| ctx.with(*name, "1"));
    render_template(template, &ctx).map(drop)
}

fn has_windows_drive_prefix(s: &str) -> bool {
    let bytes = s.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

fn expand_segment(segment: &str, ctx: &TemplateContext) -> Result<String> {
    let mut out = String::with_capacity(segment.len());
    let mut chars = segment.chars().peekable();
    let mut had_empty_placeholder = false;

    while let Some(ch) = chars.next() {
        match ch {
            '{' => {
                if chars.peek() == Some(&'{') {
                    chars.next();
                    out.push('{');
                    continue;
                }
                let mut token = String::new();
                let mut closed = false;
                for c in chars.by_ref() {
                    if c == '}' {
                        closed = true;
                        break;
                    }
                    if c == '{' {
                        return Err(FileOpsError::InvalidTemplate(format!("nested '{{' in segment {segment:?}")));
                    }
                    token.push(c);
                }
                if !closed {
                    return Err(FileOpsError::InvalidTemplate(format!("unclosed '{{' in segment {segment:?}")));
                }
                let (name, spec) = match token.split_once(':') {
                    Some((n, s)) => (n.trim(), Some(s.trim())),
                    None => (token.trim(), None),
                };
                if name.is_empty() {
                    return Err(FileOpsError::InvalidTemplate(format!("empty placeholder in segment {segment:?}")));
                }
                let raw_val = ctx.get(name).ok_or_else(|| unknown(name, ctx))?.trim();
                let value = if raw_val.is_empty() {
                    had_empty_placeholder = true;
                    String::new()
                } else if name == "ext" {
                    raw_val.trim_start_matches('.').to_owned()
                } else if let Some(spec) = spec {
                    format_with_spec(raw_val, spec)?
                } else {
                    raw_val.to_owned()
                };
                // Strip a dangling `.` immediately before an empty `{ext}`.
                if value.is_empty() && name == "ext" && out.ends_with('.') {
                    out.pop();
                } else {
                    out.push_str(&value);
                }
            }
            '}' => {
                if chars.peek() == Some(&'}') {
                    chars.next();
                    out.push('}');
                } else {
                    return Err(FileOpsError::InvalidTemplate(format!("unmatched '}}' in segment {segment:?}")));
                }
            }
            other => out.push(other),
        }
    }

    if had_empty_placeholder {
        out = out.replace("()", "").replace("[]", "");
    }
    Ok(out)
}

fn unknown(name: &str, ctx: &TemplateContext) -> FileOpsError {
    let known = ctx.names().map(|n| format!("{{{n}}}")).collect::<Vec<_>>().join(", ");
    FileOpsError::UnknownPlaceholder { name: name.to_owned(), known }
}

fn format_with_spec(value: &str, spec: &str) -> Result<String> {
    if let Some(width_str) = spec.strip_prefix('0') {
        let width: usize = width_str
            .parse()
            .map_err(|_| FileOpsError::InvalidTemplate(format!("unsupported format spec {spec:?}")))?;
        if let Ok(num) = value.parse::<u64>() {
            return Ok(format!("{num:0width$}"));
        }
    }
    Err(FileOpsError::InvalidTemplate(format!("unsupported format spec {spec:?} for value {value:?}")))
}

/// Sanitizes a single path segment (directory or filename) so it is valid and
/// safe across Windows, macOS, and Linux:
/// - Strips ASCII control characters (`0x00..=0x1F`, `0x7F`).
/// - Replaces cross-platform illegal characters (`< > : " / \ | ? *`) with spaces
///   and collapses consecutive whitespace.
/// - Neutralizes `.` and `..` traversal names.
/// - Trims leading/trailing spaces and trailing dots (disallowed on Windows).
/// - Appends `_` to Windows reserved device names (`CON`, `NUL`, `COM1`,
///   `LPT1`, …), preserving any extension (`CON.mkv` → `CON_.mkv`).
/// - Truncates cleanly to 240 UTF-8 bytes while preserving the extension.
pub fn sanitize_segment(raw: &str) -> String {
    let mut cleaned = String::with_capacity(raw.len());
    let mut prev_space = false;

    for ch in raw.chars() {
        if ch.is_control() && !ch.is_whitespace() {
            continue;
        }
        let illegal = matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*');
        if illegal || ch.is_whitespace() {
            if !prev_space {
                cleaned.push(' ');
                prev_space = true;
            }
        } else {
            cleaned.push(ch);
            prev_space = false;
        }
    }

    // Trim leading/trailing whitespace and dots (prevents Windows trailing-dot
    // errors and accidental hidden dotfiles), plus spaces before extension dots.
    let mut s = cleaned.trim().trim_matches(['.', ' ']).to_owned();
    while s.contains(" .") {
        s = s.replace(" .", ".");
    }
    s = s.trim_matches(['.', ' ']).to_owned();

    // Neutralize pure dot segments (`.` / `..` / `...`).
    if s.is_empty() || s.chars().all(|c| c == '.') {
        return String::new();
    }

    // Escape Windows reserved device names (bare or before the first dot).
    if windows_reserved(&s) {
        let at = s.find('.').unwrap_or(s.len());
        s.insert(at, '_');
    }

    truncate_preserving_ext(s, MAX_SEGMENT_BYTES)
}

fn truncate_preserving_ext(s: String, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s;
    }
    let path = Path::new(&s);
    if let Some(ext) = path.extension().and_then(|e| e.to_str())
        && ext.len() + 2 < max_bytes
        && let Some(stem) = path.file_stem().and_then(|st| st.to_str())
    {
        let budget = max_bytes - ext.len() - 1;
        let cut = floor_char_boundary(stem, budget);
        let head = stem[..cut].trim_end_matches(['.', ' ']);
        return format!("{head}.{ext}");
    }
    let cut = floor_char_boundary(&s, max_bytes);
    s[..cut].trim_end_matches(['.', ' ']).to_owned()
}

fn floor_char_boundary(s: &str, max_bytes: usize) -> usize {
    let mut idx = max_bytes.min(s.len());
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_standard_movie_and_series_templates() {
        let movie = TemplateContext::new().with("title", "Dune: Part Two").with("year", "2024").with("ext", ".mkv");
        let rendered = render_template("{title} ({year})/{title} ({year}).{ext}", &movie).unwrap();
        assert_eq!(rendered, PathBuf::from("Dune Part Two (2024)").join("Dune Part Two (2024).mkv"));

        let ep = TemplateContext::new()
            .with("series", "Avatar: The Last Airbender")
            .with("season", "1")
            .with("episode", "4")
            .with("episode_title", "The Warriors of Kyoshi?")
            .with("ext", "mkv");
        let rendered = render_template(
            "{series}/Season {season:02}/{series} - S{season:02}E{episode:02} - {episode_title}.{ext}",
            &ep,
        )
        .unwrap();
        assert_eq!(
            rendered,
            PathBuf::from("Avatar The Last Airbender")
                .join("Season 01")
                .join("Avatar The Last Airbender - S01E04 - The Warriors of Kyoshi.mkv")
        );
    }

    #[test]
    fn cleans_missing_optional_placeholders_and_empty_ext() {
        let ctx = TemplateContext::new().with("title", "Nosferatu").with_opt("year", None::<&str>).with("ext", "");
        let rendered = render_template("{title} ({year})/{title}.{ext}", &ctx).unwrap();
        assert_eq!(rendered, PathBuf::from("Nosferatu").join("Nosferatu"));
    }

    #[test]
    fn sanitizes_illegal_chars_control_chars_windows_reserved_names_and_long_utf8() {
        assert_eq!(sanitize_segment("A<b>C:D\"E/F\\G|H?I*J"), "A b C D E F G H I J");
        assert_eq!(sanitize_segment("hello\0\x07\nworld...  "), "hello world");
        assert_eq!(sanitize_segment("..hidden"), "hidden");
        assert_eq!(sanitize_segment("CON"), "CON_");
        assert_eq!(sanitize_segment("nul.txt"), "nul_.txt");
        assert_eq!(sanitize_segment("Com1.mkv"), "Com1_.mkv");
        assert_eq!(sanitize_segment("lpt9.part1.zip"), "lpt9_.part1.zip");
        for device in ["COM0", "LPT0", "COM¹", "com²", "COM³", "LPT¹", "lpt²", "LPT³", "CONIN$", "conout$"] {
            assert_eq!(sanitize_segment(&format!("{device}.txt")), format!("{device}_.txt"));
        }
        assert_eq!(sanitize_segment(".."), "");
        assert_eq!(sanitize_segment("."), "");

        // Long multi-byte UTF-8 filename preserves extension without splitting codepoints.
        let long_title = "日".repeat(120);
        let seg = sanitize_segment(&format!("{long_title}.cbz"));
        assert!(seg.len() <= MAX_SEGMENT_BYTES, "len={}", seg.len());
        assert!(seg.ends_with(".cbz"));
    }

    #[test]
    fn rejects_path_traversal_in_templates_and_neutralizes_it_in_values() {
        assert!(matches!(
            render_template("../escape/{title}.mkv", &TemplateContext::new().with("title", "x")),
            Err(FileOpsError::PathTraversal { .. })
        ));
        assert!(matches!(
            render_template("/etc/{title}", &TemplateContext::new().with("title", "passwd")),
            Err(FileOpsError::PathTraversal { .. })
        ));
        assert!(matches!(
            render_template(r"C:\Windows\{title}", &TemplateContext::new().with("title", "x")),
            Err(FileOpsError::PathTraversal { .. })
        ));

        // Malicious variable value cannot escape or inject directory traversal.
        let evil = TemplateContext::new().with("title", "../../etc/passwd").with("ext", "mkv");
        let rendered = render_template("{title}/{title}.{ext}", &evil).unwrap();
        assert!(!rendered.is_absolute());
        assert!(rendered.components().all(|c| matches!(c, std::path::Component::Normal(_))));
        assert_eq!(rendered.components().count(), 2);
    }

    #[test]
    fn refuses_a_placeholder_there_isnt_naming_those_there_are() {
        let ctx = TemplateContext::new().with("title", "Test").with_opt("year", None::<&str>);
        let why = render_template("{titel}/{title}", &ctx).unwrap_err().to_string();
        assert_eq!(why, "{titel} isn't one of its placeholders: {title}, {year}");
        assert!(render_template("{Title}", &ctx).is_err(), "names are as they're written");
        assert_eq!(check_template("{titel}", &["title", "year"]).unwrap_err().to_string(), why);
        assert!(check_template("{title", &["title"]).is_err());
        assert!(check_template("{title} {year:02}", &["title", "year"]).is_ok());
    }

    #[test]
    fn rejects_malformed_templates() {
        let ctx = TemplateContext::new().with("title", "Test");
        assert!(matches!(render_template("{title", &ctx), Err(FileOpsError::InvalidTemplate(_))));
        assert!(matches!(render_template("title}", &ctx), Err(FileOpsError::InvalidTemplate(_))));
        assert!(matches!(render_template("{}", &ctx), Err(FileOpsError::InvalidTemplate(_))));
        assert!(matches!(render_template("", &ctx), Err(FileOpsError::EmptyPath)));
        assert!(matches!(
            render_template("{season:02}", &TemplateContext::new().with("season", "not-a-num")),
            Err(FileOpsError::InvalidTemplate(_))
        ));
    }

    #[test]
    fn supports_escaped_braces_and_drops_empty_segments() {
        let ctx = TemplateContext::new().with("title", "Dune").with("subtitle", "   ").with("ext", "epub");
        let rendered = render_template("{{raw}}/{subtitle}/{title}.{ext}", &ctx).unwrap();
        assert_eq!(rendered, PathBuf::from("{raw}").join("Dune.epub"));
    }
}
