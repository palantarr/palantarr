//! Reading a plugin's library as it comes, a title at a time: neither the
//! answer nor the titles as they were sent are ever held whole.

use std::{
    hash::{Hash, Hasher},
    sync::{Arc, Mutex},
};

use palantarr_sdk::{Item, sync::Locked as _};

use super::held::{Digest, HeldItem, Pool, Room};
use crate::accounts::Withheld;

/// The longest one title may be, as JSON.
const TITLE_MAX: usize = 4 << 20;

/// A JSON list as it comes, cut into its elements. Each is only found the
/// end of here, and read by whoever is handed it.
#[derive(Default)]
struct Elements {
    /// What came of the element not ended yet.
    begun: Vec<u8>,
    at: At,
    /// Lists and objects open within the element.
    depth: usize,
    text: Text,
}

#[derive(Default, PartialEq)]
enum At {
    #[default]
    Start,
    /// Past the `[`: an element, or the end.
    First,
    /// Past a `,`: an element.
    Next,
    Element,
    End,
}

/// Whether what comes is within a string.
#[derive(Default, PartialEq)]
enum Text {
    #[default]
    Out,
    In,
    /// Past its `\`.
    Escaped,
}

impl Elements {
    /// Takes `chunk`, handing each element it ends to `each`.
    fn take(&mut self, chunk: &[u8], mut each: impl FnMut(&[u8]) -> Result<(), String>) -> Result<(), String> {
        let mut from = 0;
        for (i, &b) in chunk.iter().enumerate() {
            if self.at != At::Element {
                if b.is_ascii_whitespace() {
                    continue;
                }
                self.at = match (&self.at, b) {
                    (At::Start, b'[') => At::First,
                    (At::First, b']') => At::End,
                    (At::First | At::Next, b) if !b",]}:".contains(&b) => {
                        from = i;
                        At::Element
                    }
                    _ => return Err("it isn't a list".into()),
                };
                if self.at != At::Element {
                    continue;
                }
            }
            if self.within(b) {
                continue;
            }
            // Its `,`, or the list's `]`.
            if self.begun.is_empty() {
                each(&chunk[from..i])?;
            } else {
                self.begun.extend_from_slice(&chunk[from..i]);
                each(&std::mem::take(&mut self.begun))?;
            }
            self.at = if b == b',' { At::Next } else { At::End };
        }
        if self.at == At::Element {
            self.begun.extend_from_slice(&chunk[from..]);
            if self.begun.len() > TITLE_MAX {
                return Err(format!("one title is over {} MiB", TITLE_MAX >> 20));
            }
        }
        Ok(())
    }

    /// Whether `b` is still the element's.
    fn within(&mut self, b: u8) -> bool {
        self.text = match (&self.text, b) {
            (Text::In, b'\\') => Text::Escaped,
            (Text::In, b'"') => Text::Out,
            (Text::In | Text::Escaped, _) => Text::In,
            (Text::Out, b'"') => Text::In,
            (Text::Out, _) => {
                match b {
                    b'[' | b'{' => self.depth += 1,
                    b']' | b'}' if self.depth > 0 => self.depth -= 1,
                    b',' | b']' if self.depth == 0 => return false,
                    _ => {}
                }
                Text::Out
            }
        };
        true
    }

    fn end(&self) -> Result<(), String> {
        if self.at == At::End { Ok(()) } else { Err("it ended before its list did".into()) }
    }
}

/// A library being read into its plugin's `pool`, without what's `withheld`:
/// a title the pool has already, as it's sent now, isn't read again.
pub(super) struct Reading {
    elements: Elements,
    pool: Arc<Mutex<Pool>>,
    room: Arc<Room>,
    withheld: Withheld,
    pub titles: Vec<Arc<HeldItem>>,
}

impl Reading {
    pub fn new(pool: Arc<Mutex<Pool>>, room: Arc<Room>, withheld: Withheld) -> Self {
        Reading { elements: Elements::default(), pool, room, withheld, titles: vec![] }
    }

    pub fn take(&mut self, chunk: &[u8]) -> Result<(), String> {
        let mut pool = self.pool.locked();
        self.elements.take(chunk, |title| {
            let digest = digest(title, &self.withheld);
            let kept = match pool.kept(digest) {
                Some(kept) => kept,
                None => {
                    let mut item: Item = serde_json::from_slice(title).map_err(|e| e.to_string())?;
                    self.withheld.strip(&mut item);
                    pool.keep(digest, item, &self.room)
                }
            };
            self.titles.push(kept);
            Ok(())
        })
    }

    /// The titles read, once the answer ended.
    pub fn ended(self) -> Result<Vec<Arc<HeldItem>>, String> {
        self.elements.end()?;
        Ok(self.titles)
    }
}

/// What `title` is, as it was sent, less what's `withheld` of it.
fn digest(title: &[u8], withheld: &Withheld) -> Digest {
    let half = |salt: u8| {
        let mut hash = std::hash::DefaultHasher::new();
        (salt, withheld, title).hash(&mut hash);
        hash.finish()
    };
    (half(0), half(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The elements of `json` sent `at_once` bytes at a time.
    fn cut(json: &str, at_once: usize) -> Result<Vec<String>, String> {
        let (mut elements, mut out) = (Elements::default(), vec![]);
        for chunk in json.as_bytes().chunks(at_once) {
            elements.take(chunk, |e| {
                out.push(String::from_utf8(e.to_vec()).unwrap().trim().to_owned());
                Ok(())
            })?;
        }
        elements.end().map(|()| out)
    }

    #[test]
    fn a_list_is_cut_into_its_elements_however_it_comes() {
        let list = r#" [ {"a": "x,]}\"[", "b": [1, {"c": []}]} ,"\\", 3,[],{"é":"[" } ] "#;
        let want = [r#"{"a": "x,]}\"[", "b": [1, {"c": []}]}"#, r#""\\""#, "3", "[]", r#"{"é":"[" }"#];
        for at_once in 1..=list.len() {
            assert_eq!(cut(list, at_once).unwrap(), want, "{at_once} at a time");
        }
        assert_eq!(cut("[]", 1).unwrap(), Vec::<String>::new());
    }

    #[test]
    fn what_isnt_a_whole_list_is_refused() {
        for bad in ["", "{}", "[1", "[1,]", "[,1]", "[]]", "[1] 2", "null", r#"["a"#, "[{]"] {
            assert!(cut(bad, 1).is_err() && cut(bad, 64).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_title_sent_again_is_the_one_kept_but_not_to_someone_shown_less() {
        let (pool, room) = (Arc::<Mutex<Pool>>::default(), Arc::new(Room::new(1 << 20)));
        let read = |withheld: &Withheld| {
            let mut r = Reading::new(pool.clone(), room.clone(), withheld.clone());
            r.take(br#"[{"id":"1","media_type":"gizmo","title":"One","fields":{"mine":1}}]"#).unwrap();
            r.ended().unwrap().remove(0)
        };
        let first = read(&Withheld::default());
        assert!(Arc::ptr_eq(&first, &read(&Withheld::default())));
        let less = read(&Withheld::of(&[("gizmo", "mine")]));
        assert!(first.field("mine").is_some() && less.field("mine").is_none());
    }
}
