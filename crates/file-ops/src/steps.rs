//! What to do about each file of a folder kept in step, as pure code: from
//! what's on the disk, what was last agreed and what's stored, by digest.
//! No clock is read, here or by whoever calls it.
//!
//! Three rules hold whatever is found:
//!
//! - a file changed on both sides is kept twice, the disk's left where it
//!   is until the user chooses;
//! - a deletion never travels by itself: a file gone from one side is
//!   asked about;
//! - a step that writes over or removes something names it (`over`,
//!   `gone`): those bytes go to the recycle folder first, and the step is
//!   for that file only. If something else is there by then, nothing is
//!   done and the folder is looked at again.

use std::collections::BTreeMap;

use palantarr_sdk::file_names::{NAME_MAX, windows_reserved};

/// One file's digest on each side; none, not there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sides {
    pub disk: Option<String>,
    /// What both sides last held.
    pub agreed: Option<String>,
    pub stored: Option<String>,
}

/// What to do about a file. After any of them but `Ask` and `KeepBoth`,
/// what's agreed is what both sides then hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Both sides are as agreed.
    Nothing,
    /// Both sides are the same, and it isn't what was agreed (the same
    /// change on both, or gone from both): only record it.
    Agree,
    /// Store the disk's file, in place of `over`.
    Store { over: Option<String> },
    /// Put the stored file on the disk, in place of `over`.
    Place { over: Option<String> },
    /// Changed on both: store the disk's bytes as a second copy, change
    /// neither file, and ask.
    KeepBoth,
    /// Change nothing until the user says.
    Ask(Why),
    /// Take the disk's file away. Only ever what the user chose.
    RemoveHere { gone: String },
    /// Take the stored file away. Only ever what the user chose.
    RemoveStored { gone: String },
}

/// Why a file waits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// It was on this disk, and isn't.
    GoneHere,
    /// It was stored, and isn't.
    GoneThere,
    /// The disk may hold only one of two names that differ by case: the
    /// other one.
    SameButForCase(String),
    /// Not a name every system can hold, a path out of the folder, or a
    /// file where a folder is.
    BadName,
}

/// Which side the user keeps, of a file that waits. A side it's gone from
/// may be kept too: the file is then removed from the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keep {
    Disk,
    Stored,
}

/// What `sides` ask for, the file's name aside.
pub fn step(sides: &Sides) -> Step {
    let Sides { disk, agreed, stored } = sides;
    if disk == stored {
        return if disk == agreed { Step::Nothing } else { Step::Agree };
    }
    match (disk, stored) {
        // Not stored: new here, changed here since it went, or only gone.
        (Some(_), None) if disk == agreed => Step::Ask(Why::GoneThere),
        (Some(_), None) => Step::Store { over: None },
        (None, Some(_)) if stored == agreed => Step::Ask(Why::GoneHere),
        (None, _) => Step::Place { over: None },
        (Some(_), Some(_)) if stored == agreed => Step::Store { over: stored.clone() },
        (Some(_), Some(_)) if disk == agreed => Step::Place { over: disk.clone() },
        (Some(_), Some(_)) => Step::KeepBoth,
    }
}

/// A folder's files by name, `/` between its folders, as each side lists
/// them: a disk that ignores case finds a file by a name it doesn't have.
#[derive(Clone, Debug, Default)]
pub struct Folder {
    pub files: BTreeMap<String, Sides>,
}

impl Folder {
    /// What to do about each file. A name the disk can't hold beside
    /// another, or at all, waits: judged alike on every system, so every
    /// device says the same.
    pub fn steps(&self) -> BTreeMap<&str, Step> {
        let mut taken = self.taken();
        let mut steps = BTreeMap::new();
        for (name, sides) in &self.files {
            let mut step = step(sides);
            if matches!(step, Step::Place { over: None }) {
                match refused(name, &taken) {
                    Some(why) => step = Step::Ask(why),
                    None => {
                        taken.insert(folded(name), name);
                    }
                }
            }
            steps.insert(name.as_str(), step);
        }
        steps
    }

    /// What the user's choice for `name` asks for; `Nothing` when it isn't
    /// waiting for one.
    pub fn settle(&self, name: &str, keep: Keep) -> Step {
        let Some(sides) = self.files.get(name) else { return Step::Nothing };
        if !matches!(step(sides), Step::KeepBoth | Step::Ask(_)) {
            return Step::Nothing;
        }
        match (keep, sides.disk.clone(), sides.stored.clone()) {
            (Keep::Disk, Some(_), over) => Step::Store { over },
            (Keep::Disk, None, Some(gone)) => Step::RemoveStored { gone },
            (Keep::Stored, Some(gone), None) => Step::RemoveHere { gone },
            (Keep::Stored, None, Some(_)) => match refused(name, &self.taken()) {
                Some(why) => Step::Ask(why),
                None => Step::Place { over: None },
            },
            (Keep::Stored, over, Some(_)) => Step::Place { over },
            (_, None, None) => Step::Nothing,
        }
    }

    /// The names on the disk, folded, each as it is.
    fn taken(&self) -> BTreeMap<String, &str> {
        self.files.iter().filter(|(_, s)| s.disk.is_some()).map(|(n, _)| (folded(n), n.as_str())).collect()
    }
}

/// `name` as a disk that ignores case compares it.
fn folded(name: &str) -> String {
    name.to_lowercase()
}

/// Why no new file is made as `name` beside those `taken`.
fn refused(name: &str, taken: &BTreeMap<String, &str>) -> Option<Why> {
    if !name_is_sound(name) {
        return Some(Why::BadName);
    }
    let name = folded(name);
    if let Some(other) = taken.get(&name) {
        return Some(Why::SameButForCase((*other).to_owned()));
    }
    // A folder where the other is a file, or the other way about.
    let under = |a: &str, b: &str| a.strip_prefix(b).is_some_and(|rest| rest.starts_with('/'));
    taken.iter().find(|(t, _)| under(t, &name) || under(&name, t)).map(|_| Why::BadName)
}

/// Whether `name`, a path inside a folder with `/` between its parts, is
/// one every system can hold: relative, with no part that climbs, is
/// reserved, ends in a dot or a space, or holds a character Windows
/// refuses.
pub fn name_is_sound(name: &str) -> bool {
    let illegal = |c: char| c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '\\' | '|' | '?' | '*');
    let sound = |part: &str| {
        !part.is_empty()
            && part.len() <= NAME_MAX
            && !part.ends_with(['.', ' '])
            && !part.contains(illegal)
            && !windows_reserved(part)
    };
    name.split('/').all(sound)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some(d: &str) -> Option<String> {
        (d != "-").then(|| d.to_owned())
    }

    /// `disk agreed stored`, `-` for not there.
    fn sides(s: &str) -> Sides {
        let mut parts = s.split(' ');
        let mut next = || some(parts.next().unwrap());
        Sides { disk: next(), agreed: next(), stored: next() }
    }

    fn folder(files: &[(&str, &str)]) -> Folder {
        Folder { files: files.iter().map(|(n, s)| ((*n).to_owned(), sides(s))).collect() }
    }

    /// Every way three digests can be there, the same or different.
    #[test]
    fn every_combination_has_its_step() {
        let store = |over: &str| Step::Store { over: some(over) };
        let place = |over: &str| Step::Place { over: some(over) };
        let table = [
            ("- - -", Step::Nothing),
            ("a a a", Step::Nothing),
            ("- a -", Step::Agree),
            ("a - a", Step::Agree),
            ("b a b", Step::Agree),
            ("a - -", store("-")),
            ("b a a", store("a")),
            ("b a -", store("-")),
            ("- - a", place("-")),
            ("a a b", place("a")),
            ("- a b", place("-")),
            ("a - b", Step::KeepBoth),
            ("b a c", Step::KeepBoth),
            ("- a a", Step::Ask(Why::GoneHere)),
            ("a a -", Step::Ask(Why::GoneThere)),
        ];
        for (is, want) in table {
            assert_eq!(step(&sides(is)), want, "disk, agreed, stored: {is}");
        }
    }

    #[test]
    fn the_same_change_on_both_is_no_conflict() {
        assert_eq!(step(&sides("b a b")), Step::Agree);
        assert_eq!(step(&sides("a - a")), Step::Agree, "new on both, the same");
    }

    #[test]
    fn a_deleted_file_is_not_deleted_elsewhere() {
        for is in ["- a a", "a a -", "- a b", "b a -"] {
            let step = step(&sides(is));
            assert!(!matches!(step, Step::RemoveHere { .. } | Step::RemoveStored { .. }), "{is}: {step:?}");
        }
    }

    #[test]
    fn what_waits_is_settled_as_the_user_says_and_nothing_else_is() {
        let f = folder(&[("both", "b a c"), ("here", "- a a"), ("there", "a a -"), ("fine", "b a a")]);
        assert_eq!(f.settle("both", Keep::Disk), Step::Store { over: some("c") });
        assert_eq!(f.settle("both", Keep::Stored), Step::Place { over: some("b") });
        assert_eq!(f.settle("here", Keep::Disk), Step::RemoveStored { gone: "a".into() });
        assert_eq!(f.settle("here", Keep::Stored), Step::Place { over: None });
        assert_eq!(f.settle("there", Keep::Disk), Step::Store { over: None });
        assert_eq!(f.settle("there", Keep::Stored), Step::RemoveHere { gone: "a".into() });
        assert_eq!(f.settle("fine", Keep::Stored), Step::Nothing, "not waiting");
        assert_eq!(f.settle("none", Keep::Stored), Step::Nothing);
    }

    #[test]
    fn names_that_differ_only_by_case_are_both_kept() {
        // One on the disk, the other stored elsewhere.
        let f = folder(&[("Slot.sav", "- - a"), ("slot.sav", "b b b")]);
        let steps = f.steps();
        assert_eq!(steps["Slot.sav"], Step::Ask(Why::SameButForCase("slot.sav".into())));
        assert_eq!(steps["slot.sav"], Step::Nothing);
        // Both new: one is placed, the other waits.
        let steps_of = folder(&[("Slot.sav", "- - a"), ("slot.sav", "- - b")]);
        let steps = steps_of.steps();
        assert_eq!(steps["Slot.sav"], Step::Place { over: None });
        assert_eq!(steps["slot.sav"], Step::Ask(Why::SameButForCase("Slot.sav".into())));
        // Settling one doesn't get round it.
        let f = folder(&[("Slot.sav", "- a a"), ("slot.sav", "b b b")]);
        assert_eq!(f.settle("Slot.sav", Keep::Stored), Step::Ask(Why::SameButForCase("slot.sav".into())));
        // A disk that tells them apart holds both: both are stored.
        let f = folder(&[("Slot.sav", "a - -"), ("slot.sav", "b - -")]);
        assert!(f.steps().values().all(|s| *s == Step::Store { over: None }));
    }

    #[test]
    fn a_name_some_system_cant_hold_is_never_made() {
        let long = "x".repeat(NAME_MAX + 1);
        for bad in [
            "",
            "/",
            "/a",
            "a/",
            "a//b",
            ".",
            "..",
            "../a",
            "a/../b",
            "a\\b",
            "C:/a",
            "a:b",
            "nul",
            "saves/CON.sav",
            "a.",
            "a ",
            "a?",
            "a\u{7}",
            &long,
        ] {
            assert!(!name_is_sound(bad), "{bad:?}");
            assert_eq!(folder(&[(bad, "- - a")]).steps()[bad], Step::Ask(Why::BadName), "{bad:?}");
        }
        for good in ["a", "a/b.sav", ".hidden", "Ümlaut 1.sav", "console"] {
            assert!(name_is_sound(good), "{good:?}");
        }
        // One the disk has already is stored all the same.
        assert_eq!(folder(&[("a:b", "a - -")]).steps()["a:b"], Step::Store { over: None });
    }

    #[test]
    fn a_file_is_never_made_where_a_folder_is() {
        let f = folder(&[("Slot", "a a a"), ("slot/one", "- - b")]);
        assert_eq!(f.steps()["slot/one"], Step::Ask(Why::BadName));
        let f = folder(&[("Slot", "- - a"), ("slot/one", "b b b")]);
        assert_eq!(f.steps()["Slot"], Step::Ask(Why::BadName));
    }
}
