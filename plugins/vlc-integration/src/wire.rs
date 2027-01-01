//! What the player program says of its own (`player/player.c`).

use palantarr_sdk::ChoiceGroup;

use crate::{choices, place::At};

/// What's said while a disc is looked at, before the player runs and in it.
pub const READING: &str = "Reading the disc";

/// A message of the player's, beside what every program says.
#[derive(Clone, Debug, PartialEq)]
pub enum Word {
    /// What it's doing, before there's a picture.
    Step(&'static str),
    /// Where the disc is.
    At(At),
    /// What may be chosen now, all of it.
    Choices(Vec<ChoiceGroup>),
    /// It wants `count` bytes of the disc from `from` on.
    Read { from: u64, count: u64 },
}

/// What `line` says; none for words not known here.
pub fn word(line: &str) -> Option<Word> {
    let (what, rest) = line.split_once([' ', '\n']).unwrap_or((line, ""));
    let mut parts = rest.split(' ');
    let mut number = || parts.next()?.parse::<u32>().ok();
    Some(match what {
        "confining" => Word::Step("Closing the player off from the network"),
        "reading" => Word::Step(READING),
        "starting" => Word::Step("Starting the player"),
        "loading" => Word::Step("Loading the disc's menu"),
        "resuming" => Word::Step("Going to where you left off"),
        "choices" => Word::Choices(choices::of(rest)),
        "at" => {
            let (title, length, time) = (number()?, number()?, number()?);
            Word::At(At { title, length: length.into(), time: time.into() })
        }
        "read" => {
            let (from, count) = rest.split_once(' ')?;
            Word::Read { from: from.parse().ok()?, count: count.parse().ok()? }
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_players_words_are_steps_a_place_choices_and_reads() {
        for doing in ["confining", "reading", "starting", "loading", "resuming"] {
            assert!(matches!(word(doing), Some(Word::Step(step)) if !step.is_empty()), "{doing}");
        }
        assert_eq!(word("at 3 5400 61"), Some(Word::At(At { title: 3, length: 5400, time: 61 })));
        assert_eq!(word("read 4096 512"), Some(Word::Read { from: 4096, count: 512 }));
        assert!(
            matches!(word("choices\naudio 1 1 One\naudio 2 0 Two"), Some(Word::Choices(groups)) if groups.len() == 2)
        );
        for odd in ["", "news", "at", "at 3 5400", "at 3 long 61", "read", "read 4096", "read all 512", "read 0 -1"] {
            assert_eq!(word(odd), None, "{odd}");
        }
    }
}
