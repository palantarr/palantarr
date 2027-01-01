//! What someone does to a manager in a long run, or what happens to it:
//! drawn from a seed.

use palantarr_sdk::testing::Gen;

use super::{GRADES, TITLES};

/// Which file of a title: its part, its grade, and the copy (two copies of
/// one are two files).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Which {
    pub title: usize,
    pub part: usize,
    pub grade: usize,
    pub copy: usize,
}

/// What someone does, or what happens to them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Scan,
    /// The indexers' latest, looked through for upgrades.
    Feed,
    Request(usize),
    /// A download finishes, its client naming its title or not, as a file
    /// or a folder with a sample.
    Finish {
        file: Which,
        named: bool,
        folder: bool,
    },
    /// A pack of every part finishes.
    Pack {
        file: Which,
    },
    /// Its client says again that the nth download finished.
    Again(usize),
    /// A file appears in the downloads folder, no client saying.
    Appear(Which),
    /// The nth download is removed from the downloads folder.
    Clear(usize),
    /// A person imports a file, saying which title it is.
    Pick(Which),
    /// A person imports a file, saying it's this title, its own or not.
    Mispick(Which, usize),
    /// A person puts a file in the library.
    Put(Which),
    /// A person renames the nth file of the library: to another name, in
    /// its case alone, into a folder of its own, or into another file's.
    Rename(usize, usize),
    /// A person deletes the nth file of the library.
    Delete(usize),
    /// The nth title kept is removed, its files too or not.
    Remove(usize, bool),
    /// The nth title kept is monitored no longer, or again.
    Monitor(usize, bool),
    /// The manager stops, and starts again.
    Restart,
    /// It stops this many milliseconds into a scan, a file waiting, and
    /// starts again. How far the scan gets isn't the seed's to say.
    Interrupted(Which, usize),
    /// The next step finds the disk failing.
    Failing(Fault),
}

/// What of the disk fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The recycle folder can't be written to.
    Recycle,
    /// The library can't be written to: its folders read-only, or, on
    /// Windows, its files held open by another program.
    Library,
}

fn which(g: &mut Gen, parts: usize) -> Which {
    // Mostly the first title, so its files meet.
    let title = g.pick(&[0, 0, 0, 1, 2, 3]);
    Which { title, part: g.below(parts), grade: g.below(GRADES), copy: g.below(2) }
}

/// The steps of the run `seed` says, of titles of `parts`.
pub fn steps(seed: u64, parts: usize) -> Vec<Step> {
    let g = &mut Gen(seed);
    let longer = if g.below(4) == 0 { 40 } else { 0 };
    (0..6 + g.below(20) + longer)
        .map(|_| {
            let file = which(g, parts);
            let (nth, yes) = (g.below(8), g.below(2) == 0);
            match g.below(27) {
                0..=5 => Step::Scan,
                6 => Step::Feed,
                7..=8 => Step::Request(file.title),
                9..=11 => Step::Finish { file, named: yes, folder: nth < 3 },
                12 => Step::Pack { file },
                13 => Step::Again(nth),
                14..=15 => Step::Appear(file),
                16 => Step::Clear(nth),
                17 if yes => Step::Pick(file),
                17 => Step::Mispick(file, g.below(TITLES.len())),
                18 => Step::Put(file),
                19 => Step::Rename(nth, g.below(6)),
                26 => Step::Rename(nth, 1),
                20 => Step::Delete(nth),
                21 => Step::Remove(nth, yes),
                22 => Step::Monitor(nth, yes),
                23 if yes => Step::Restart,
                23 => Step::Interrupted(file, g.below(40)),
                _ => Step::Failing(if yes { Fault::Recycle } else { Fault::Library }),
            }
        })
        .collect()
}
