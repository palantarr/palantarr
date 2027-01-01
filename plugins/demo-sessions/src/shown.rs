//! Pictures on their way: as PNG, by their time, and how many the player
//! hasn't shown, so that a slow connection gets fewer rather than late ones.

use std::{collections::VecDeque, time::Instant};

use image::{
    ExtendedColorType, ImageEncoder as _, RgbImage,
    codecs::png::{CompressionType, FilterType, PngEncoder},
};

/// How many pictures may be on their way.
const MOST: usize = 3;

#[derive(Default)]
pub struct Unshown(VecDeque<u64>);

impl Unshown {
    /// Whether the next picture may be sent.
    pub fn room(&self) -> bool {
        self.0.len() < MOST
    }

    pub fn sent(&mut self, time: u64) {
        self.0.push_back(time);
    }

    /// The picture of `time` is on the screen, and so is all before it.
    pub fn shown(&mut self, time: u64) {
        self.0.retain(|t| *t > time);
    }

    /// None is on its way any more: the player asked for a fresh one.
    pub fn forget(&mut self) {
        self.0.clear();
    }
}

/// A frame's time: microseconds since the session `began`.
pub fn micros(began: Instant) -> u64 {
    u64::try_from(began.elapsed().as_micros()).unwrap_or(u64::MAX)
}

/// `picture` as a PNG, quickly rather than small.
pub fn png(picture: &RgbImage) -> Vec<u8> {
    let mut out = vec![];
    PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Sub)
        .write_image(picture, picture.width(), picture.height(), ExtendedColorType::Rgb8)
        .expect("a picture of its own size, into memory");
    out
}
