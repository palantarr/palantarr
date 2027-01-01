//! What's unpacked from archives to be sent, held within a bound: an entry
//! is in memory whole from its unpacking to its last part's sending, and
//! any number may be asked for at once, by readers of any speed.

use std::sync::Arc;

use palantarr_sdk::{
    plugin::{AssetBytes, AssetStream},
    runtime::PluginError,
};
use tokio::sync::{Semaphore, mpsc};

use crate::files::off_runtime;

/// The most held together, in MiB: a quarter of what a manager's container
/// has (`limits.memory` in its `values.yaml`).
const HELD_MIB: usize = 64;
/// How many are unpacked at once: each takes its packed bytes, and its
/// format's own tables, besides.
const UNPACKED_AT_ONCE: usize = 2;
/// How much is handed on at a time.
const PART: usize = 64 << 10;

/// The room for what's unpacked.
pub(crate) struct Room {
    held: Arc<Semaphore>,
    unpacking: Semaphore,
    mib: usize,
}

/// The process's.
pub(crate) static ROOM: std::sync::LazyLock<Room> = std::sync::LazyLock::new(|| Room::of(HELD_MIB));

impl Room {
    fn of(mib: usize) -> Self {
        Room { held: Arc::new(Semaphore::new(mib)), unpacking: Semaphore::new(UNPACKED_AT_ONCE), mib }
    }

    /// What `unpack` gives, `size` bytes long, once there's room for it:
    /// its room is another's when it's all sent, or its reader is gone.
    pub(crate) async fn stream(
        &self,
        size: u64,
        unpack: impl FnOnce() -> Result<AssetBytes, PluginError> + Send + 'static,
    ) -> Result<AssetStream, PluginError> {
        // One that says it's larger than the room is refused as it's unpacked.
        let mib = usize::try_from(size >> 20).map_or(self.mib, |n| self.mib.min(n + 1));
        let room = self.held.clone().acquire_many_owned(mib as u32).await.expect("the room is never closed");
        let mut unpacked = {
            let _turn = self.unpacking.acquire().await.expect("the turns are never closed");
            off_runtime(unpack).await??
        };
        let bytes = std::mem::take(&mut unpacked.bytes);
        let (tx, chunks) = mpsc::channel(1);
        tokio::spawn(async move {
            let _room = room;
            for part in bytes.chunks(PART) {
                if tx.send(Ok(part.to_vec())).await.is_err() {
                    break;
                }
            }
        });
        Ok(AssetStream { chunks, ..AssetStream::whole(unpacked) })
    }
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::testing::comes;

    use super::*;

    const SIZE: usize = 3 << 20;

    async fn asked(room: &Room) -> AssetStream {
        room.stream(SIZE as u64, || Ok(AssetBytes::new("image/png", vec![7; SIZE]))).await.unwrap()
    }

    #[tokio::test]
    async fn as_many_are_held_as_theres_room_for_until_theyre_sent_or_not_wanted() {
        let room = Room::of(8);
        let (mut slow, gone) = (asked(&room).await, asked(&room).await);
        let mut third = Box::pin(asked(&room));
        assert!(futures::poll!(&mut third).is_pending(), "no room while two are held");
        drop(gone);
        let third = comes("the room of one whose reader is gone", third).await;
        assert_eq!(third.total_size, Some(SIZE as u64));

        let mut fourth = Box::pin(asked(&room));
        assert!(futures::poll!(&mut fourth).is_pending());
        let mut read = 0;
        while let Some(part) = slow.chunks.recv().await {
            read += part.unwrap().len();
        }
        assert_eq!(read, SIZE);
        comes("the room of one that's sent", fourth).await;

        let refused = || Err(PluginError::BadRequest("too large".into()));
        let huge = comes("its turn, however large", Room::of(8).stream(u64::MAX, refused)).await;
        assert!(huge.is_err());
    }
}
