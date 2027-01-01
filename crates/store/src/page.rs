//! What there may be much of, read a page at a time: held to a number of
//! rows and to their bytes while they're read, not after.

use std::ops::Deref;

use futures::{Stream, TryStreamExt as _};

use crate::Result;

/// The bytes of documents a page holds, past its first.
pub const PAGE_BYTES: usize = 8 << 20;
/// Rows a reading holds that nobody has taken yet: each may be a document
/// as large as they come.
pub(crate) const READ_AHEAD: usize = 4;

/// Some of the rows there are, in order.
#[derive(Clone, Debug, PartialEq)]
pub struct Page<T> {
    pub rows: Vec<T>,
    /// Whether there are others after them.
    pub more: bool,
}

impl<T> Page<T> {
    /// The first of `rows`: no more than `limit`, nor than [`PAGE_BYTES`]
    /// as each is `long`, but always one.
    pub(crate) async fn of(
        mut rows: impl Stream<Item = Result<T>> + Unpin,
        limit: u32,
        long: impl Fn(&T) -> usize,
    ) -> Result<Page<T>> {
        let (mut page, mut bytes) = (Page { rows: vec![], more: false }, 0);
        while let Some(row) = rows.try_next().await? {
            bytes += long(&row);
            if page.rows.len() >= limit as usize || (!page.rows.is_empty() && bytes > PAGE_BYTES) {
                page.more = true;
                break;
            }
            page.rows.push(row);
        }
        Ok(page)
    }
}

impl<T> Deref for Page<T> {
    type Target = [T];

    fn deref(&self) -> &[T] {
        &self.rows
    }
}

impl<T> IntoIterator for Page<T> {
    type Item = T;
    type IntoIter = std::vec::IntoIter<T>;

    fn into_iter(self) -> Self::IntoIter {
        self.rows.into_iter()
    }
}
