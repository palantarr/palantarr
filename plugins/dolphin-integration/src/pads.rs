//! The user's gamepads, keys and pointer as the lines Dolphin reads from a
//! named pipe, one a player ([`crate::config`] says what each is bound to).
//!
//! A pipe has twelve buttons, two triggers and two sticks. A GameCube pad is
//! just that. A Wii Remote with its Nunchuk has its own names for them.

use std::{collections::BTreeMap, fmt::Write as _};

use palantarr_sdk::FromPlayer;

use crate::game::Console;

/// A console has four ports.
pub const PADS: u8 = 4;

/// A pipe's buttons, by their names there.
pub const BUTTONS: [&str; 12] = ["A", "B", "X", "Y", "Z", "START", "L", "R", "D_UP", "D_DOWN", "D_LEFT", "D_RIGHT"];

/// How far a trigger goes before it's its button too, as a pad's clicks.
const CLICKS: f64 = 0.9;

/// The GameCube's pad: a browser's button by its place in the standard
/// layout, and the pipe's.
const GAMECUBE: &[(usize, &str)] = &[
    (0, "A"),
    (1, "X"),
    (2, "B"),
    (3, "Y"),
    (5, "Z"),
    (9, "START"),
    (12, "D_UP"),
    (13, "D_DOWN"),
    (14, "D_LEFT"),
    (15, "D_RIGHT"),
];

/// The Wii Remote and Nunchuk, by the names `config` binds.
const WII: &[(usize, &str)] = &[
    (0, "A"),
    (1, "B"),
    (2, "X"),
    (3, "Y"),
    (4, "L"),
    (5, "R"),
    (8, "Z"),
    (9, "START"),
    (12, "D_UP"),
    (13, "D_DOWN"),
    (14, "D_LEFT"),
    (15, "D_RIGHT"),
];

/// Each key by its place, as the first player's pad: a button's place, or a
/// stick's axis and which way.
const KEYS: &[(&str, Held)] = &[
    ("ArrowUp", Held::Axis(1, -1.0)),
    ("ArrowDown", Held::Axis(1, 1.0)),
    ("ArrowLeft", Held::Axis(0, -1.0)),
    ("ArrowRight", Held::Axis(0, 1.0)),
    ("KeyX", Held::Button(0)),
    ("KeyS", Held::Button(1)),
    ("KeyZ", Held::Button(2)),
    ("KeyA", Held::Button(3)),
    ("KeyC", Held::Button(4)),
    ("KeyD", Held::Button(5)),
    ("KeyQ", Held::Button(6)),
    ("KeyW", Held::Button(7)),
    ("Backspace", Held::Button(8)),
    ("Enter", Held::Button(9)),
    ("KeyT", Held::Button(12)),
    ("KeyG", Held::Button(13)),
    ("KeyF", Held::Button(14)),
    ("KeyH", Held::Button(15)),
    ("KeyI", Held::Axis(3, -1.0)),
    ("KeyK", Held::Axis(3, 1.0)),
    ("KeyJ", Held::Axis(2, -1.0)),
    ("KeyL", Held::Axis(2, 1.0)),
];

#[derive(Clone, Copy)]
enum Held {
    Button(usize),
    Axis(usize, f64),
}

/// A pad as the browser says it: its buttons 0 to 1, its axes -1 to 1.
#[derive(Clone, Debug, Default)]
struct Pad {
    buttons: [f64; 17],
    axes: [f64; 4],
}

/// Everything held, and what each pipe was last told.
pub struct Pads {
    console: Console,
    pads: [Pad; PADS as usize],
    keys: BTreeMap<&'static str, Held>,
    /// The pointer's place and buttons, on the Wii: the first Remote's.
    pointer: Option<(f64, f64, u32)>,
    told: [String; PADS as usize],
}

impl Pads {
    pub fn new(console: Console) -> Self {
        Pads { console, pads: Default::default(), keys: BTreeMap::new(), pointer: None, told: Default::default() }
    }

    /// What `message` changes: the players whose pad is another now, and
    /// the whole of it, a line for each button and stick.
    pub fn changed(&mut self, message: &FromPlayer) -> Vec<(u8, String)> {
        match message {
            FromPlayer::Pad { index, buttons, axes } => {
                let Some(pad) = self.pads.get_mut(usize::from(*index)) else { return vec![] };
                *pad = Pad::default();
                pad.buttons.iter_mut().zip(buttons).for_each(|(to, b)| *to = clean(*b, 0.0));
                pad.axes.iter_mut().zip(axes).for_each(|(to, a)| *to = clean(*a, -1.0));
            }
            FromPlayer::PadGone { index } => {
                let Some(pad) = self.pads.get_mut(usize::from(*index)) else { return vec![] };
                *pad = Pad::default();
            }
            FromPlayer::Key { code, down, .. } => {
                let Some((key, held)) = KEYS.iter().find(|(key, _)| key == code) else { return vec![] };
                if *down {
                    self.keys.insert(key, *held);
                } else {
                    self.keys.remove(key);
                }
            }
            FromPlayer::Pointer { x, y, buttons } if self.console == Console::Wii => {
                self.pointer = Some((clean(*x, 0.0), clean(*y, 0.0), *buttons));
            }
            FromPlayer::Release => {
                self.pads = Default::default();
                self.keys.clear();
                self.pointer = self.pointer.map(|(x, y, _)| (x, y, 0));
            }
            _ => return vec![],
        }
        (0..PADS).filter_map(|player| self.said(player)).collect()
    }

    /// `player`'s pad, if it isn't what was last told.
    fn said(&mut self, player: u8) -> Option<(u8, String)> {
        let lines = self.lines(player);
        let told = &mut self.told[usize::from(player)];
        (*told != lines).then(|| {
            told.clone_from(&lines);
            (player, lines)
        })
    }

    fn lines(&self, player: u8) -> String {
        let first = player == 0;
        let mut pad = self.pads[usize::from(player)].clone();
        for held in self.keys.values().filter(|_| first) {
            match *held {
                Held::Button(at) => pad.buttons[at] = 1.0,
                Held::Axis(at, way) => pad.axes[at] = (pad.axes[at] + way).clamp(-1.0, 1.0),
            }
        }
        let pointer = self.pointer.filter(|_| first);
        let bound = match self.console {
            Console::GameCube => GAMECUBE,
            Console::Wii => WII,
        };
        let mut down: Vec<&str> = bound.iter().filter(|(at, _)| pad.buttons[*at] > 0.5).map(|(_, b)| *b).collect();
        let mut out = String::new();
        let mut sticks = [("MAIN", pad.axes[0], pad.axes[1]), ("C", pad.axes[2], pad.axes[3])];
        match self.console {
            Console::GameCube => {
                for (at, button) in [(6, "L"), (7, "R")] {
                    if pad.buttons[at] > CLICKS {
                        down.push(button);
                    }
                }
            }
            Console::Wii => {
                if let Some((x, y, buttons)) = pointer {
                    // A stick pushed points in place of the pointer.
                    if sticks[1].1.hypot(sticks[1].2) < 0.2 {
                        sticks[1] = ("C", x * 2.0 - 1.0, y * 2.0 - 1.0);
                    }
                    down.extend([(1, "A"), (2, "B")].iter().filter(|(bit, _)| buttons & bit != 0).map(|(_, b)| *b));
                }
            }
        }
        for button in BUTTONS {
            let is = if down.contains(&button) { "PRESS" } else { "RELEASE" };
            _ = writeln!(out, "{is} {button}");
        }
        for (at, trigger) in [(6, "L"), (7, "R")] {
            _ = writeln!(out, "SET {trigger} {:.3}", pad.buttons[at]);
        }
        for (stick, x, y) in sticks {
            // 0 to 1, up the greater.
            _ = writeln!(out, "SET {stick} {:.3} {:.3}", x.midpoint(1.0), (-y).midpoint(1.0));
        }
        out
    }
}

/// A number from the browser, held to `least` and 1; nothing for none.
fn clean(v: f64, least: f64) -> f64 {
    if v.is_finite() { v.clamp(least, 1.0) } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pad(index: u8, down: &[(usize, f64)], axes: [f64; 4]) -> FromPlayer {
        let mut buttons = vec![0.0; 17];
        down.iter().for_each(|(at, by)| buttons[*at] = *by);
        FromPlayer::Pad { index, buttons, axes: axes.to_vec() }
    }

    fn key(code: &str, down: bool) -> FromPlayer {
        FromPlayer::Key { code: code.into(), key: String::new(), down }
    }

    fn one(pads: &mut Pads, message: &FromPlayer) -> (u8, String) {
        let changed = pads.changed(message);
        let ours = changed.iter().find(|(_, lines)| lines.contains("PRESS A") || lines.contains("SET")).cloned();
        ours.unwrap()
    }

    const STILL: [f64; 4] = [0.0; 4];

    #[test]
    fn a_gamecube_pads_buttons_triggers_and_sticks_are_the_browsers_by_their_place() {
        let mut pads = Pads::new(Console::GameCube);
        let (player, said) = one(&mut pads, &pad(1, &[(0, 1.0), (2, 1.0), (6, 0.5), (7, 1.0)], [-1.0, -1.0, 0.0, 1.0]));
        assert_eq!(player, 0, "every port is told its rest once");
        assert!(!said.contains("\nPRESS"));
        let (player, said) = one(&mut pads, &pad(1, &[(0, 1.0), (2, 1.0), (6, 0.5), (7, 1.0)], [-1.0, 0.0, 0.0, 1.0]));
        assert_eq!(player, 1);
        let pressed: Vec<&str> = said.lines().filter_map(|l| l.strip_prefix("PRESS ")).collect();
        assert_eq!(pressed, ["A", "B", "R"], "a trigger clicks at its end only");
        assert!(said.contains("SET L 0.500\nSET R 1.000\nSET MAIN 0.000 0.500\nSET C 0.500 0.000\n"), "{said}");
    }

    #[test]
    fn what_changes_nothing_is_not_said_again() {
        let mut pads = Pads::new(Console::GameCube);
        assert_eq!(pads.changed(&pad(0, &[], STILL)).len(), usize::from(PADS));
        assert!(pads.changed(&pad(0, &[], STILL)).is_empty());
        assert!(pads.changed(&key("KeyP", true)).is_empty(), "a key that's nothing");
        assert!(pads.changed(&pad(PADS, &[(0, 1.0)], STILL)).is_empty(), "a fifth pad");
        assert!(pads.changed(&FromPlayer::Pointer { x: 0.1, y: 0.1, buttons: 1 }).is_empty(), "no pointer there");
    }

    #[test]
    fn keys_are_the_first_players_beside_their_pad_until_let_go() {
        let mut pads = Pads::new(Console::GameCube);
        pads.changed(&pad(0, &[], STILL));
        assert!(one(&mut pads, &key("ArrowUp", true)).1.contains("SET MAIN 0.500 1.000"));
        let (player, both) = one(&mut pads, &pad(0, &[(0, 1.0)], STILL));
        assert!(player == 0 && both.contains("PRESS A\n") && both.contains("SET MAIN 0.500 1.000"));
        assert!(one(&mut pads, &key("ArrowDown", true)).1.contains("SET MAIN 0.500 0.500"), "both ways is neither");
        let released = one(&mut pads, &FromPlayer::Release).1;
        assert!(!released.contains("\nPRESS") && released.starts_with("RELEASE A"));
    }

    #[test]
    fn a_remotes_pointer_is_the_users_or_the_right_stick() {
        let mut pads = Pads::new(Console::Wii);
        pads.changed(&pad(0, &[], STILL));
        let at = FromPlayer::Pointer { x: 0.25, y: 0.25, buttons: 3 };
        let said = one(&mut pads, &at).1;
        assert!(said.contains("SET C 0.250 0.750") && said.contains("PRESS A\nPRESS B\n"), "{said}");
        assert!(one(&mut pads, &pad(0, &[], [0.0, 0.0, 1.0, 0.0])).1.contains("SET C 1.000 0.500"));
    }

    #[test]
    fn a_number_that_is_none_is_rest() {
        let mut pads = Pads::new(Console::GameCube);
        let said = one(&mut pads, &pad(0, &[(6, f64::NAN), (7, 9.0)], [f64::INFINITY, -7.0, 0.0, 0.0])).1;
        assert!(said.contains("SET L 0.000\nSET R 1.000\nSET MAIN 0.500 1.000"), "{said}");
    }
}
