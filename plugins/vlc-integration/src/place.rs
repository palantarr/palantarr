//! Where a user got to in a disc: which title, and how far in.

use palantarr_sdk::SessionPlace;

/// The shortest title a place is kept in, in milliseconds: a menu's
/// background, a warning and a studio's name are less.
const FILM_MIN: u64 = 120_000;
/// How far it plays on before it's said again.
const EVERY: u64 = 2_000;

/// Where the disc is: its title as the player numbers it, how long that is
/// and how far in, in milliseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct At {
    pub title: u32,
    pub length: u64,
    pub time: u64,
}

impl At {
    /// Whether it's worth saying after `said`: somewhere in a film, and
    /// far enough from there.
    pub fn moved_from(self, said: Option<At>) -> bool {
        let near = said
            .is_some_and(|s| (s.title, s.length) == (self.title, self.length) && self.time.abs_diff(s.time) < EVERY);
        self.length >= FILM_MIN && !near
    }

    /// As the player keeps it. The last twentieth is the end: its credits.
    pub fn place(self) -> SessionPlace {
        let time = self.time.min(self.length);
        SessionPlace {
            position: Some(time as f64 / self.length.max(1) as f64),
            cursor: Some(format!("disc:{}:{}:{time}", self.title, self.length)),
            finished: self.length - time <= self.length / 20,
        }
    }
}

/// `place` as the player program takes it (`player/disc.h`'s `struct
/// place`): a title and the time in it, or, for a cursor another viewer
/// kept, how far through the longest. None to start at the beginning.
pub fn from(place: &SessionPlace) -> Option<[String; 4]> {
    let cursor = place.cursor.as_deref().and_then(read);
    let said = |at: At, position: f64| {
        [at.title.to_string(), at.length.to_string(), at.time.to_string(), format!("{position:.6}")]
    };
    match (place.finished, cursor, place.position) {
        (true, ..) => None,
        (_, Some(at), _) => Some(said(at, 0.0)),
        (_, None, Some(position)) if position > 0.0 => Some(said(At::default(), position)),
        _ => None,
    }
}

/// A cursor of [`At::place`]'s; none for one that isn't.
fn read(cursor: &str) -> Option<At> {
    let mut numbers = cursor.strip_prefix("disc:")?.split(':').map(|n| n.parse::<u32>().ok());
    let mut next = || numbers.next().flatten();
    let at = At { title: next()?, length: next()?.into(), time: next()?.into() };
    numbers.next().is_none().then_some(at)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILM: At = At { title: 3, length: 600_000, time: 61_000 };

    fn args(place: &SessionPlace) -> Option<String> {
        from(place).map(|a| a.join(" "))
    }

    #[test]
    fn a_place_kept_is_gone_back_to() {
        assert_eq!(args(&FILM.place()).as_deref(), Some("3 600000 61000 0.000000"));
        let end = At { time: 590_000, ..FILM }.place();
        assert!(end.finished && args(&end).is_none(), "one finished starts again");
        let others = SessionPlace { position: Some(0.25), cursor: Some("page:3".into()), finished: false };
        assert_eq!(args(&others).as_deref(), Some("0 0 0 0.250000"));
        for odd in ["disc:3:600000", "disc:3:600000:1:2", "disc:-1:2:3", "disc:x"] {
            assert_eq!(args(&SessionPlace { cursor: Some(odd.into()), ..Default::default() }), None, "{odd}");
        }
    }

    #[test]
    fn only_a_film_has_a_place_said_as_it_plays_on() {
        assert!(FILM.moved_from(None));
        assert!(!At { time: 62_000, ..FILM }.moved_from(Some(FILM)));
        assert!(At { time: 63_000, ..FILM }.moved_from(Some(FILM)));
        assert!(At { time: 1_000, ..FILM }.moved_from(Some(FILM)), "back too");
        assert!(!At { length: 30_000, ..FILM }.moved_from(None), "a menu");
    }
}
