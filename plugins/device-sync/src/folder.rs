//! Where in one of the user's folders a kept title's file goes, and how
//! what's put there is written.

use std::{
    fs,
    io::{self, Seek as _, SeekFrom, Write as _},
    path::Path,
    time::Duration,
};

use palantarr_file_ops::{TemplateContext, folder::RECYCLED, render_template, sanitize_segment, steps::name_is_sound};
use palantarr_sdk::{MediaAsset, OfflineItem};
use serde_json::Value;

use crate::programs;

/// Says in a folder which palantarr keeps it.
pub const MARKER: &str = ".palantarr-by-device-sync";

/// Writes `bytes` at an offset of a file, which then ends there: a test's
/// own can fail as a full disk does.
pub type WriteAt = fn(&Path, u64, &[u8]) -> io::Result<()>;

/// [`WriteAt`] on the disk, whole and synced.
pub fn write_at(path: &Path, at: u64, bytes: &[u8]) -> io::Result<()> {
    let mut file = fs::OpenOptions::new().write(true).create(true).truncate(false).open(path)?;
    file.set_len(at)?;
    file.seek(SeekFrom::Start(at))?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// Whether the user's `folder` answers; or, in words, that it doesn't.
pub async fn answers(folder: &str) -> Result<(), String> {
    const ANSWERED_IN: Duration = Duration::from_secs(2);
    let answered = palantarr_sdk::answering::answers(&palantarr_sdk::local_path(folder), ANSWERED_IN).await;
    answered.map_err(|silent| format!("{silent}: it's left as it is, and goes on once it's back"))
}

/// What the copies replaced in a folder of the user's hold.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Recycled {
    pub bytes: u64,
    /// Whether some of it couldn't be read: it's that much at least.
    pub unread: bool,
}

impl Recycled {
    /// In the user's `folder`.
    pub fn of(folder: &str) -> Self {
        let mut held = Self::default();
        held.add(&palantarr_sdk::local_path(folder).join(RECYCLED));
        held
    }

    fn add(&mut self, dir: &Path) {
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(e) => {
                self.unread |= e.kind() != io::ErrorKind::NotFound;
                return;
            }
        };
        for entry in entries {
            match entry.and_then(|e| Ok((e.path(), e.metadata()?))) {
                Ok((path, is)) if is.is_dir() => self.add(&path),
                Ok((_, is)) => self.bytes += is.len(),
                Err(e) => self.unread |= e.kind() != io::ErrorKind::NotFound,
            }
        }
    }
}

/// A field's value as a folder is named by it: a list's together.
fn said(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Array(all) => all.iter().map(said).collect::<Vec<_>>().join(", "),
        Value::Null | Value::Object(_) => String::new(),
        Value::Bool(_) | Value::Number(_) => value.to_string(),
    }
}

/// Whether a folder for `only` such titles (`platform=ps1`; none: all) is
/// for `item`, whatever the case; or why that can't be told.
pub fn takes(only: Option<&str>, item: &OfflineItem) -> Result<bool, String> {
    let Some(only) = only else { return Ok(true) };
    let (field, wants) =
        only.split_once('=').ok_or_else(|| format!("\"{only}\" isn't a field and its value: platform=ps1, say"))?;
    let is = |v: &Value| said(v).trim().to_lowercase() == wants.trim().to_lowercase();
    Ok(item.fields.get(field.trim()).is_some_and(|v| is(v) || v.as_array().is_some_and(|all| all.iter().any(is))))
}

/// Where `file` of `item` goes by `layout`, `/` between its parts; or why
/// it's not placed.
pub fn path_for(layout: &str, item: &OfflineItem, file: &MediaAsset) -> Result<String, String> {
    if programs::named(&file.filename) {
        return Err("it's a program: programs aren't placed".into());
    }
    let name = sanitize_segment(&file.filename);
    if name.is_empty() {
        return Err(format!("{:?} isn't a file's name", file.filename));
    }
    let mut context = TemplateContext::new();
    for (field, value) in &item.fields {
        context.set(field.as_str(), said(value));
    }
    let context = context.with("title", item.title.as_str()).with("file", name).with("id", item.item_id.as_str());
    // Left out, its folder would be too, and the file put where others are.
    let named = layout.split('{').skip(1).filter_map(|t| t.split(['}', ':']).next()).map(str::trim);
    if let Some(none) = named.filter(|n| !n.is_empty()).find(|n| context.get(n).is_none_or(|v| v.trim().is_empty())) {
        return Err(format!("it has no {none}, which the folder's layout names"));
    }
    let path = render_template(layout, &context).map_err(|e| format!("the folder's layout: {e}"))?;
    let parts: Option<Vec<&str>> = path.iter().map(|p| p.to_str()).collect();
    let path = parts.map(|p| p.join("/")).filter(|p| name_is_sound(p));
    let path = path.ok_or_else(|| "its name isn't one every system can hold".to_owned())?;
    if programs::named(&path) {
        return Err("it would be named as a program: programs aren't placed".into());
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::AssetRole;

    use super::*;

    fn path(layout: &str, title: &str, file: &str) -> Result<String, String> {
        let item = OfflineItem { title: title.into(), item_id: "7".into(), ..Default::default() };
        path_for(layout, &item, &MediaAsset::new("a", AssetRole::Primary, file, "application/octet-stream"))
    }

    #[test]
    fn a_layout_takes_any_field_the_title_has() {
        let fields =
            serde_json::json!({ "system": "ps1", "year": 1998, "by": ["Ada", "Bo"], "studio": "N/A..", "none": "" });
        let item = OfflineItem {
            title: "Orbit".into(),
            fields: serde_json::from_value(fields).unwrap(),
            ..Default::default()
        };
        let file = MediaAsset::new("a", AssetRole::Primary, "a.bin", "application/octet-stream");
        let by = |layout| path_for(layout, &item, &file);
        assert_eq!(by("{system}/{file}").unwrap(), "ps1/a.bin");
        assert_eq!(by("{by}/{year} {title}/{file}").unwrap(), "Ada, Bo/1998 Orbit/a.bin");
        assert_eq!(by("{studio}/{file}").unwrap().split('/').count(), 2, "a value makes one folder, never two");
        for (layout, lacks) in [("{sytem}/{file}", "no sytem"), ("{none}/{file}", "no none")] {
            assert!(by(layout).unwrap_err().contains(lacks), "{layout}: said, not placed beside the folders");
        }
        for (only, taken) in
            [(None, true), (Some("system=PS1"), true), (Some("by = bo"), true), (Some("system=gb"), false)]
        {
            assert_eq!(takes(only, &item), Ok(taken), "{only:?}");
        }
        assert!(takes(Some("ps1"), &item).is_err());
    }

    #[test]
    fn a_file_goes_where_its_layout_says_and_never_out() {
        let by = |title, file| path("{title}/{file}", title, file);
        assert_eq!(by("Orbit", "orbit.mkv").unwrap(), "Orbit/orbit.mkv");
        assert_eq!(by("../../etc", "../passwd").unwrap(), "etc/passwd");
        assert_eq!(by("C:\\Windows", "a:b.mkv").unwrap(), "C Windows/a b.mkv");
        assert_eq!(by("nul", "con.mkv").unwrap(), "nul_/con_.mkv");
        assert_eq!(path("x/{id}/{title} - {file}", "Orbit", "a.mkv").unwrap(), "x/7/Orbit - a.mkv");
        for (layout, file) in [("../{file}", "a.mkv"), ("/{file}", "a.mkv"), ("{title}/{file}", "..")] {
            assert!(path(layout, "Orbit", file).is_err(), "{layout} {file}");
        }
        for (layout, file) in [("{file}", "a.exe"), ("{file}.bat", "a.mkv"), ("{file}", "a.exe. ")] {
            assert!(path(layout, "Orbit", file).unwrap_err().contains("program"), "{layout} {file}");
        }
    }
}
