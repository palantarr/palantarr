//! `file.tags`: what kind of file each one is, whatever it's of, as tags a
//! caller goes by. Which title it is, is `identify`'s to say.

use serde::{Deserialize, Serialize};

/// How a file's tags are written, and gone by.
pub mod file_tag {
    /// The prefix of a file's format: the extension its content goes by, lower
    /// case (`format:epub`), whatever its name says.
    pub const FORMAT: &str = "format";

    /// How sure a tag must be to be gone by ([`TaggedFile::sure`](super::TaggedFile::sure)).
    pub const SURE: u8 = 50;

    /// How sure a tag is, at least, that the file's own bytes say; one said by
    /// its name or where it's kept is less.
    pub const READ: u8 = 90;

    /// `tag`'s prefix and value; none for one that isn't both.
    pub fn parts(tag: &str) -> Option<(&str, &str)> {
        tag.split_once(':').filter(|(prefix, value)| !prefix.is_empty() && !value.is_empty())
    }
}

/// `file.tags`: what kind of file each of these is. Many files per call.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FileTagsRequest {
    pub files: Vec<UntaggedFile>,
}

/// One file to tag. Only its name is needed; the rest is evidence.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct UntaggedFile {
    /// The caller's, to match the answer to.
    pub key: String,
    pub name: String,
    /// Where it is, if it's somewhere the answering plugin may read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Tags its caller goes by from where it keeps the file (a folder set
    /// aside for them): evidence, under what the file itself says.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub known: Vec<String>,
}

/// The answer to `file.tags`: one for each file asked about.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FileTags {
    pub files: Vec<TaggedFile>,
}

/// What one file may be, the surest first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TaggedFile {
    pub key: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<FileTag>,
    /// Why its bytes weren't read, if they weren't: its tags are by its name
    /// and folder alone, and it's worth asking about again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unread: Option<String>,
}

/// One tag a file may have: a prefix and a value (`format:epub`), as an
/// item's tags are, opaque to all but those who go by it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FileTag {
    pub tag: String,
    /// 0 to 100: from 90 (`file_tag::READ`), its own bytes say so.
    pub confidence: u8,
    /// What said so, for a person to read.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub why: String,
}

impl FileTag {
    pub fn new(prefix: &str, value: &str, confidence: u8, why: impl Into<String>) -> Self {
        FileTag { tag: format!("{prefix}:{value}"), confidence, why: why.into() }
    }

    /// Its prefix and value; none for one that isn't both.
    pub fn parts(&self) -> Option<(&str, &str)> {
        file_tag::parts(&self.tag)
    }
}

impl TaggedFile {
    /// The value it's gone by for `prefix`: its surest, if that's [`SURE`](file_tag::SURE)
    /// and no other is as sure.
    pub fn sure(&self, prefix: &str) -> Option<&str> {
        let mut said: Vec<(u8, &str)> = self
            .tags
            .iter()
            .filter_map(|t| t.parts().filter(|(p, _)| *p == prefix).map(|(_, value)| (t.confidence, value)))
            .collect();
        said.sort_by_key(|(confidence, _)| std::cmp::Reverse(*confidence));
        match said.as_slice() {
            [(best, value), rest @ ..]
                if *best >= file_tag::SURE && rest.first().is_none_or(|(next, _)| next < best) =>
            {
                Some(value)
            }
            _ => None,
        }
    }

    /// Each tag it's gone by ([`Self::sure`]), one a prefix.
    pub fn sure_tags(&self) -> Vec<&str> {
        self.tags
            .iter()
            .filter(|t| t.parts().is_some_and(|(prefix, value)| self.sure(prefix) == Some(value)))
            .map(|t| t.tag.as_str())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tagged(tags: &[(&str, u8)]) -> TaggedFile {
        let tags = tags.iter().map(|(t, c)| FileTag { tag: (*t).into(), confidence: *c, why: String::new() });
        TaggedFile { tags: tags.collect(), ..Default::default() }
    }

    #[test]
    fn a_file_goes_by_its_surest_tag_of_a_prefix_and_by_none_of_two_as_sure() {
        let f = tagged(&[("format:iso", 95), ("shape:round", 60), ("shape:square", 95), ("size:big", 49)]);
        assert_eq!((f.sure("format"), f.sure("shape"), f.sure("size")), (Some("iso"), Some("square"), None));
        assert_eq!(f.sure_tags(), ["format:iso", "shape:square"]);
        assert_eq!(tagged(&[("shape:round", 60), ("shape:square", 60)]).sure("shape"), None);
        assert_eq!(tagged(&[("untitled", 99), ("shape:", 99)]).sure_tags(), Vec::<&str>::new());
    }

    #[test]
    fn a_request_needs_only_names_and_an_answer_only_keys() {
        let asked: FileTagsRequest = serde_json::from_str(r#"{"files":[{"key":"1","name":"a.iso"}]}"#).unwrap();
        assert_eq!(asked.files[0], UntaggedFile { key: "1".into(), name: "a.iso".into(), ..Default::default() });
        let answer: FileTags = serde_json::from_str(r#"{"files":[{"key":"1"}]}"#).unwrap();
        assert_eq!(serde_json::to_string(&answer).unwrap(), r#"{"files":[{"key":"1"}]}"#);
    }
}
