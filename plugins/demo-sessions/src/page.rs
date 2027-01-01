//! The page of small text: drawn at the size of the player's screen, and
//! again as the input it says back changes. One line is marked: that's the
//! place it keeps, and what it gives to copy.

use std::collections::BTreeMap;

use font8x8::UnicodeFonts as _;
use image::{Rgb, RgbImage};
use palantarr_sdk::{
    Choice, ChoiceGroup, FromPlayer, SessionFrame, SessionPlace, SessionSize, ToPlayer,
    runtime::{SessionPlayer, blocking},
    sync::Locked as _,
};

use crate::{
    Session, file,
    shown::{Unshown, micros, png},
};

/// How many gamepads it says back.
pub const PADS: u8 = 4;

const PAPER: Rgb<u8> = Rgb([250, 250, 246]);
const INK: Rgb<u8> = Rgb([24, 24, 28]);
const POINTER: Rgb<u8> = Rgb([200, 30, 30]);
const LETTER: u32 = 8;
const LINE: u32 = 12;
const MARGIN: u32 = 16;

/// How the page was left: the line marked, and its paper.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Left {
    line: usize,
    dark: bool,
}

impl Left {
    /// At `place`: a cursor this didn't write, or a place finished, is the
    /// first line.
    pub fn at(place: Option<&SessionPlace>) -> Self {
        let kept = place.filter(|p| !p.finished).and_then(|p| p.cursor.as_deref());
        Left { line: kept.and_then(|c| c.strip_prefix("line:")?.parse().ok()).unwrap_or(0), dark: false }
    }

    /// The place, on a page of `lines`.
    fn place(self, lines: usize) -> SessionPlace {
        let last = lines.saturating_sub(1).max(1);
        SessionPlace {
            position: Some(self.line.min(last) as f64 / last as f64),
            cursor: Some(format!("line:{}", self.line)),
            finished: self.line >= last,
        }
    }

    /// What may be chosen now.
    fn choices(self) -> ToPlayer {
        let paper = ChoiceGroup {
            label: "Paper (demo)".into(),
            options: vec![Choice::new("light", "Light"), Choice::new("dark", "Dark")],
            current: Some(if self.dark { "dark" } else { "light" }.into()),
            actions: vec![],
        };
        let mark = ChoiceGroup {
            label: "Mark (demo)".into(),
            actions: vec![Choice::new("first", "To the first line"), Choice::new("last", "To the last line")],
            ..Default::default()
        };
        ToPlayer::Choices { groups: vec![paper, mark] }
    }

    /// As `message` leaves it, on a page of `lines`.
    fn after(self, message: &FromPlayer, lines: usize) -> Self {
        let last = lines.saturating_sub(1);
        match message {
            FromPlayer::Key { code, down: true, .. } if code == "ArrowDown" => {
                Left { line: (self.line + 1).min(last), ..self }
            }
            FromPlayer::Key { code, down: true, .. } if code == "ArrowUp" => {
                Left { line: self.line.saturating_sub(1), ..self }
            }
            FromPlayer::Choose { id } => match id.as_str() {
                "light" => Left { dark: false, ..self },
                "dark" => Left { dark: true, ..self },
                "first" => Left { line: 0, ..self },
                "last" => Left { line: last, ..self },
                _ => self,
            },
            _ => self,
        }
    }
}

/// What the player last sent, as the page says it.
#[derive(Default)]
struct Heard {
    key: String,
    held: Vec<String>,
    pointer: Option<(f64, f64, u32)>,
    wheel: (f64, f64),
    text: String,
    pads: BTreeMap<u8, String>,
}

/// How the session goes on after a message.
#[derive(Debug, PartialEq)]
enum Then {
    Same,
    Draw,
    End { failed: bool },
}

impl Heard {
    fn hear(&mut self, message: FromPlayer) -> Then {
        match message {
            FromPlayer::Key { code, down: true, .. } if code == "KeyE" => return Then::End { failed: false },
            FromPlayer::Key { code, down: true, .. } if code == "KeyF" => return Then::End { failed: true },
            FromPlayer::Key { code, key, down } => {
                self.key = format!("{code} ({key}) {}", if down { "down" } else { "up" });
                self.held.retain(|c| *c != code);
                if down {
                    self.held.push(code);
                }
            }
            FromPlayer::Pointer { x, y, buttons } => self.pointer = Some((x, y, buttons)),
            FromPlayer::Wheel { x, y } => self.wheel = (self.wheel.0 + x, self.wheel.1 + y),
            FromPlayer::Pad { index, buttons, axes } => {
                let held: Vec<usize> = buttons.iter().enumerate().filter(|(_, b)| **b > 0.5).map(|(i, _)| i).collect();
                self.pads.insert(index, format!("buttons {held:?} axes {axes:?}"));
            }
            FromPlayer::PadGone { index } => {
                self.pads.remove(&index);
            }
            FromPlayer::Text { text } => self.text = format!("typed {text}"),
            FromPlayer::Paste { text } => self.text = format!("pasted {text}"),
            FromPlayer::Release => {
                self.held.clear();
                self.pointer = self.pointer.map(|(x, y, _)| (x, y, 0));
            }
            _ => return Then::Same,
        }
        Then::Draw
    }

    fn lines(&self, size: SessionSize) -> Vec<String> {
        let mut out = vec![
            "Page of small text (demo). E ends the session, F makes it fail.".to_owned(),
            format!("Screen: {}x{}", size.width, size.height),
            format!("Key: {}", self.key),
            format!("Held: {}", self.held.join(" ")),
            match self.pointer {
                Some((x, y, buttons)) => format!("Pointer: {x:.3}, {y:.3}, buttons {buttons}"),
                None => "Pointer:".to_owned(),
            },
            format!("Wheel: {:.0}, {:.0}", self.wheel.0, self.wheel.1),
            format!("Text: {}", self.text),
        ];
        out.extend(self.pads.iter().map(|(i, pad)| format!("Gamepad {}: {pad}", i + 1)));
        out
    }
}

/// Shows it to `player` until the stream closes or a key ends it.
pub async fn show(mut player: SessionPlayer, session: &Session) {
    let Some(FromPlayer::Hello { size, .. }) = player.from_player.recv().await else { return };
    let reading = ToPlayer::Progress { step: "Reading the page's file…".into(), done: None, total: None };
    let takes = ToPlayer::Takes { text: true, paste: true, copy: true };
    let left = || *session.page.locked();
    if !(player.say(reading).await && player.say(takes).await && player.say(left().choices()).await) {
        return;
    }
    let read = file::read(session).await;
    let lines = read.lines.len();
    let mut page = Drawn { read, heard: Heard::default(), size: fitting(size), said: None };
    let (mut unshown, mut stale) = (Unshown::default(), true);
    loop {
        if stale && unshown.room() {
            let time = micros(session.began);
            if !page.send(&player, left(), time).await {
                return;
            }
            unshown.sent(time);
            stale = false;
        }
        let Some(message) = player.from_player.recv().await else { return };
        let (before, after) = (left(), left().after(&message, lines));
        if before != after {
            *session.page.locked() = after;
            stale = true;
            let moved = before.line == after.line || player.say(ToPlayer::Place { place: after.place(lines) }).await;
            if !(moved && player.say(after.choices()).await) {
                return;
            }
        }
        match message {
            FromPlayer::Shown { time } => unshown.shown(time),
            FromPlayer::Size { size: now } => {
                page.size = fitting(now);
                stale |= page.said != Some(page.size);
            }
            FromPlayer::Refresh => {
                unshown.forget();
                stale = true;
            }
            FromPlayer::Copy => {
                let text = page.read.lines.get(after.line).cloned().unwrap_or_default();
                if !player.say(ToPlayer::Copied { text }).await {
                    return;
                }
            }
            input => match page.heard.hear(input) {
                Then::Same => {}
                Then::Draw => stale = true,
                Then::End { failed } => {
                    let why = if failed { "F was pressed" } else { "E was pressed: the page is closed" };
                    player.say(ToPlayer::Ended { message: Some(why.into()), failed, retry: true }).await;
                    return;
                }
            },
        }
    }
}

/// The page as it's drawn: its text, what was heard, and its size, `said`
/// once the player knows it.
struct Drawn {
    read: file::Read,
    heard: Heard,
    size: SessionSize,
    said: Option<SessionSize>,
}

impl Drawn {
    /// Sends the page, `left` so, as the picture of `time`; `false` once the
    /// stream has closed.
    async fn send(&mut self, player: &SessionPlayer, left: Left, time: u64) -> bool {
        let size = self.size;
        if self.said != Some(size) {
            if !player.say(ToPlayer::Picture { codec: "png".into(), size }).await {
                return false;
            }
            self.said = Some(size);
        }
        let (lines, pointer) = (self.lines(left), self.heard.pointer);
        let Ok(page) = blocking(move || png(&draw(size, &lines, pointer, left.dark))).await else { return false };
        player.frame(SessionFrame::picture(time, true, page)).await
    }

    fn lines(&self, left: Left) -> Vec<String> {
        let mut out = self.heard.lines(self.size);
        out.push(format!("File: {}", self.read.how));
        out.push(format!("Line {} of {}", left.line + 1, self.read.lines.len()));
        out.push(String::new());
        let marked = |(i, line): (usize, &String)| format!("{} {line}", if i == left.line { '>' } else { ' ' });
        out.extend(self.read.lines.iter().enumerate().map(marked));
        out
    }
}

/// `size`, no smaller than the page can be read at and no larger than it's
/// worth drawing.
fn fitting(size: SessionSize) -> SessionSize {
    SessionSize { width: size.width.clamp(320, 2560), height: size.height.clamp(200, 1600) }
}

/// The page: its `lines`, `dark` or light, and a cross at the pointer.
fn draw(size: SessionSize, lines: &[String], pointer: Option<(f64, f64, u32)>, dark: bool) -> RgbImage {
    let (paper, ink) = if dark { (INK, PAPER) } else { (PAPER, INK) };
    let mut page = RgbImage::from_pixel(size.width, size.height, paper);
    let rows = (size.height - 2 * MARGIN) / LINE;
    for (row, line) in (0..rows).zip(lines) {
        write(&mut page, MARGIN + row * LINE, line, ink);
    }
    if let Some((x, y, _)) = pointer {
        let at = |part: f64, of: u32| (part * f64::from(of - 1)) as u32;
        let (x, y) = (at(x, size.width), at(y, size.height));
        for i in 0..17 {
            for (px, py) in [((x + i).checked_sub(8), Some(y)), (Some(x), (y + i).checked_sub(8))] {
                if let Some(pixel) = px.zip(py).and_then(|(px, py)| page.get_pixel_mut_checked(px, py)) {
                    *pixel = POINTER;
                }
            }
        }
    }
    page
}

/// `line` with its top at `y`; what's past the right edge isn't drawn.
fn write(page: &mut RgbImage, y: u32, line: &str, ink: Rgb<u8>) {
    let fits = (page.width() - 2 * MARGIN) / LETTER;
    for (column, letter) in (0..fits).zip(line.chars()) {
        let rows = font8x8::BASIC_FONTS.get(letter).unwrap_or_default();
        for (dy, row) in (0..).zip(rows) {
            for dx in (0..LETTER).filter(|dx| row >> dx & 1 == 1) {
                page.put_pixel(MARGIN + column * LETTER + dx, y + dy, ink);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: &str, down: bool) -> FromPlayer {
        FromPlayer::Key { code: code.into(), key: "x".into(), down }
    }

    #[test]
    fn it_says_back_what_it_hears() {
        let mut heard = Heard::default();
        assert_eq!(heard.hear(key("KeyA", true)), Then::Draw);
        heard.hear(key("KeyB", true));
        heard.hear(key("KeyA", false));
        heard.hear(FromPlayer::Pointer { x: 0.5, y: 0.25, buttons: 1 });
        heard.hear(FromPlayer::Pad { index: 0, buttons: vec![0.0, 1.0], axes: vec![-1.0] });
        let says = |h: &Heard| h.lines(SessionSize { width: 9, height: 9 }).join("\n");
        for line in
            ["Key: KeyA (x) up", "Held: KeyB", "Pointer: 0.500, 0.250, buttons 1", "Gamepad 1: buttons [1] axes [-1.0]"]
        {
            assert!(says(&heard).contains(line), "{line} in {}", says(&heard));
        }
        heard.hear(FromPlayer::Release);
        heard.hear(FromPlayer::PadGone { index: 0 });
        assert!(
            says(&heard).contains("Held: \n")
                && says(&heard).contains("buttons 0")
                && !says(&heard).contains("Gamepad")
        );
        assert_eq!(heard.hear(FromPlayer::Unknown), Then::Same);
        assert_eq!(heard.hear(key("KeyF", true)), Then::End { failed: true });
    }

    #[test]
    fn it_draws_at_any_size_and_pointer() {
        for size in [SessionSize { width: 1, height: 1 }, SessionSize { width: 9000, height: 9000 }] {
            let size = fitting(size);
            for at in [0.0, 1.0] {
                let page = draw(size, &["Ω odd".into()], Some((at, at, 0)), at > 0.5);
                assert_eq!((page.width(), page.height()), (size.width, size.height));
                assert!(page.pixels().any(|p| *p == INK) && page.pixels().any(|p| *p == POINTER));
            }
        }
    }

    #[test]
    fn it_opens_at_the_line_kept_and_keeps_the_one_marked() {
        let at = |cursor: &str, finished| {
            Left::at(Some(&SessionPlace { position: Some(0.4), cursor: Some(cursor.into()), finished })).line
        };
        assert_eq!((at("line:2", false), at("line:2", true), at("page 2", false)), (2, 0, 0));
        let two = Left::at(None).after(&key("ArrowDown", true), 3).after(&key("ArrowDown", false), 3);
        let place = SessionPlace { position: Some(0.5), cursor: Some("line:1".into()), finished: false };
        assert_eq!(two.place(3), place);
        let last = two.after(&FromPlayer::Choose { id: "last".into() }, 3);
        assert!(last.place(3).finished && last.after(&key("ArrowDown", true), 3) == last);
        assert_eq!(last.after(&FromPlayer::Choose { id: "of a newer page".into() }, 3), last);
    }
}
