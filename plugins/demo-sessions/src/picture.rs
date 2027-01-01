//! The test picture: a clip compressed beforehand, over and over, with a
//! tone. A player without its codec gets stills drawn here instead.

use std::{
    f64::consts::TAU,
    sync::LazyLock,
    time::{Duration, Instant},
};

use image::{Rgb, RgbImage};
use palantarr_sdk::{FromPlayer, SessionFrame, SessionSize, ToPlayer, runtime::SessionPlayer};
use tokio::time::MissedTickBehavior;

use crate::shown::{Unshown, micros, png};

/// VP9 in IVF: ffmpeg's `testsrc2`, four seconds, its first picture alone.
static CLIP: LazyLock<Vec<&'static [u8]>> = LazyLock::new(|| ivf(include_bytes!("../data/test-picture.ivf")));
const CODEC: &str = "vp09.00.21.08";
const SIZE: SessionSize = SessionSize { width: 640, height: 360 };

const PER_SEC: u32 = 30;
const RATE: u32 = 48_000;
/// The tone: quiet, and a whole number of waves in a second.
const TONE_HZ: f64 = 440.0;
const LOUDNESS: f64 = 1500.0;

const BARS: [Rgb<u8>; 8] = [
    Rgb([235, 235, 235]),
    Rgb([235, 235, 16]),
    Rgb([16, 235, 235]),
    Rgb([16, 235, 16]),
    Rgb([235, 16, 235]),
    Rgb([235, 16, 16]),
    Rgb([16, 16, 235]),
    Rgb([16, 16, 16]),
];

/// The pictures of an IVF file: after its header, each its length, its time
/// and its bytes.
fn ivf(file: &'static [u8]) -> Vec<&'static [u8]> {
    let mut rest = file.get(32..).unwrap_or_default();
    let mut out = vec![];
    while let Some((length, after)) = rest.split_first_chunk::<4>() {
        let length = u32::from_le_bytes(*length) as usize;
        let Some(picture) = after.get(8..8 + length) else { break };
        out.push(picture);
        rest = &after[8 + length..];
    }
    out
}

/// Shows it to `player` until the stream closes.
pub async fn show(mut player: SessionPlayer, began: Instant) {
    let Some(FromPlayer::Hello { pictures, .. }) = player.from_player.recv().await else { return };
    let moving = pictures.iter().any(|p| p == "vp9");
    let codec = if moving { CODEC } else { "png" };
    let ready =
        player.say(ToPlayer::Progress { step: "Drawing the test picture…".into(), done: None, total: None }).await
            && player.say(ToPlayer::Picture { codec: codec.into(), size: SIZE }).await
            && player.say(ToPlayer::Sound { codec: "pcm".into(), rate: RATE, channels: 1 }).await;
    if !ready {
        return;
    }
    let mut unshown = Unshown::default();
    let mut ticks = tokio::time::interval(Duration::from_secs(1) / PER_SEC);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let (mut next, mut ticked) = (0, 0);
    loop {
        tokio::select! {
            heard = player.from_player.recv() => match heard {
                Some(FromPlayer::Shown { time }) => unshown.shown(time),
                Some(FromPlayer::Refresh) => { unshown.forget(); next = 0; }
                Some(_) => {}
                None => return,
            },
            _ = ticks.tick() => {
                let time = micros(began);
                if !player.frame(SessionFrame::sound(time, tone(ticked))).await { return; }
                ticked = (ticked + 1) % PER_SEC;
                if !unshown.room() { continue; }
                let picture = if moving {
                    SessionFrame::picture(time, next == 0, CLIP[next])
                } else {
                    SessionFrame::picture(time, true, png(&still(next)))
                };
                if !player.frame(picture).await { return; }
                unshown.sent(time);
                next = (next + 1) % CLIP.len();
            }
        }
    }
}

/// The tone for the `tick`th part of a second.
fn tone(tick: u32) -> Vec<u8> {
    let each = RATE / PER_SEC;
    let sample = |i: u32| (TAU * TONE_HZ * f64::from(i) / f64::from(RATE)).sin() * LOUDNESS;
    (tick * each..(tick + 1) * each).flat_map(|i| (sample(i) as i16).to_le_bytes()).collect()
}

/// Colour bars, a square crossing them.
fn still(at: usize) -> RgbImage {
    let left = (at as u32 * 5) % (SIZE.width - 40);
    RgbImage::from_fn(SIZE.width, SIZE.height, |x, y| {
        if (left..left + 40).contains(&x) && (160..200).contains(&y) {
            return Rgb([255, 128, 0]);
        }
        BARS[(x * 8 / SIZE.width) as usize]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clip_is_four_seconds_and_its_sound_a_thirtieth_each() {
        assert_eq!(CLIP.len(), 120);
        assert!(CLIP.iter().all(|p| !p.is_empty()));
        assert_eq!(tone(0).len(), 3200);
        assert_eq!(tone(0)[..2], [0, 0]);
    }
}
