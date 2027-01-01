//! While a plugin answers for an image, any answer it holds whole is read to
//! [`IMAGE_MAX_BYTES`] and refused past it, whatever asked for it: an
//! upstream's picture of any size would else be held whole.

use std::{cell::Cell, future::Future};

use crate::{
    IMAGE_MAX_BYTES,
    plugin::{ImageResponse, PluginError},
};

thread_local! {
    static READING: Cell<bool> = const { Cell::new(false) };
}

/// Sets what was there back, however it's left.
struct Reading(bool);

impl Drop for Reading {
    fn drop(&mut self) {
        READING.set(self.0);
    }
}

/// The most an answer that says no cap of its own is read to: an image's,
/// within [`within_limit`].
pub(crate) fn cap() -> Option<u64> {
    READING.get().then_some(IMAGE_MAX_BYTES as u64)
}

/// Why an image is refused.
pub(crate) fn refusal() -> String {
    format!("the image is over {} MiB, more than is read of one", IMAGE_MAX_BYTES >> 20)
}

/// `image`, what it asks for read to [`IMAGE_MAX_BYTES`], and so what it
/// made itself.
pub(crate) async fn within_limit(
    image: impl Future<Output = Result<Option<ImageResponse>, PluginError>>,
) -> Result<Option<ImageResponse>, PluginError> {
    let mut image = std::pin::pin!(image);
    // Set for each poll alone: the thread answers others between them.
    let made = std::future::poll_fn(|cx| {
        let _reading = Reading(READING.replace(true));
        image.as_mut().poll(cx)
    })
    .await?;
    match made {
        Some(i) if i.body.len() > IMAGE_MAX_BYTES => Err(PluginError::Upstream(refusal())),
        made => Ok(made),
    }
}
