//! The user's input as the player program's commands.

use std::collections::HashMap;

use palantarr_sdk::FromPlayer;

/// How many gamepads steer a disc's menus.
pub const PADS: u8 = 4;

/// Each key by its place, and the command it is.
const KEYS: &[(&str, &str)] = &[
    ("ArrowUp", "up"),
    ("ArrowDown", "down"),
    ("ArrowLeft", "left"),
    ("ArrowRight", "right"),
    ("Enter", "ok"),
    ("NumpadEnter", "ok"),
    ("Backspace", "back"),
    ("BrowserBack", "back"),
    ("KeyM", "menu"),
    ("Home", "menu"),
    ("KeyP", "popup"),
    ("ContextMenu", "popup"),
    ("Space", "pause"),
    ("MediaPlayPause", "pause"),
    ("PageUp", "previous"),
    ("MediaTrackPrevious", "previous"),
    ("PageDown", "next"),
    ("MediaTrackNext", "next"),
    ("KeyJ", "rewind"),
    ("KeyL", "forward"),
];

/// Each button of a pad by its place in the browser's standard layout.
const BUTTONS: &[(usize, &str)] = &[
    (0, "ok"),
    (1, "back"),
    (2, "popup"),
    (3, "menu"),
    (4, "previous"),
    (5, "next"),
    (6, "rewind"),
    (7, "forward"),
    (9, "pause"),
    (12, "up"),
    (13, "down"),
    (14, "left"),
    (15, "right"),
];

/// How far a stick is pushed for a step, and let back before the next.
const PUSHED: f64 = 0.6;
const LET_GO: f64 = 0.4;

/// The pointer's button that opens the popup menu.
const RIGHT: u32 = 2;

/// What's held, so that each press is one command.
#[derive(Default)]
pub struct Held {
    pads: HashMap<u8, Vec<&'static str>>,
    pointer: u32,
}

impl Held {
    /// The commands `message` is.
    pub fn commands(&mut self, message: &FromPlayer) -> Vec<String> {
        match message {
            FromPlayer::Key { code, down: true, .. } => {
                KEYS.iter().filter(|(key, _)| key == code).map(|(_, does)| (*does).to_owned()).collect()
            }
            FromPlayer::Pointer { x, y, buttons } => self.pointer(*x, *y, *buttons),
            FromPlayer::Pad { index, buttons, axes } if *index < PADS => self.pad(*index, buttons, axes),
            FromPlayer::PadGone { index } => {
                self.pads.remove(index);
                vec![]
            }
            FromPlayer::Release => {
                *self = Held::default();
                vec![]
            }
            _ => vec![],
        }
    }

    fn pointer(&mut self, x: f64, y: f64, buttons: u32) -> Vec<String> {
        let pressed = buttons & !self.pointer;
        self.pointer = buttons;
        if pressed & RIGHT != 0 {
            return vec!["popup".into()];
        }
        let part = |v: f64| v.clamp(0.0, 1.0);
        vec![format!("pointer {:.5} {:.5} {}", part(x), part(y), buttons & 1)]
    }

    fn pad(&mut self, index: u8, buttons: &[f64], axes: &[f64]) -> Vec<String> {
        let had = self.pads.entry(index).or_default();
        let pressed = |(at, _): &&(usize, &str)| buttons.get(*at).is_some_and(|b| *b > 0.5);
        let mut held: Vec<&'static str> = BUTTONS.iter().filter(pressed).map(|(_, does)| *does).collect();
        for (axis, less, more) in [(0, "left", "right"), (1, "up", "down")] {
            let at = axes.get(axis).copied().unwrap_or(0.0);
            for (way, pushed) in [(less, -at), (more, at)] {
                let enough = if had.contains(&way) { LET_GO } else { PUSHED };
                if pushed > enough && !held.contains(&way) {
                    held.push(way);
                }
            }
        }
        let new = held.iter().filter(|does| !had.contains(does)).map(|does| (*does).to_owned()).collect();
        *had = held;
        new
    }
}
