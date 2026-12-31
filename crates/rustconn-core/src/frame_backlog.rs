//! How much of a remote desktop has been received and is not on the screen yet.
//!
//! A server on a fast network sends pictures faster than a page paints them, and what waits in
//! between can fill the memory of the computer. A client stops reading from its server while too
//! much is waiting, and the server then sends less.

use std::sync::{Mutex, MutexGuard, PoisonError};

use tokio::sync::Notify;

/// Four pictures of a full HD desktop.
const LIMIT: usize = 4 * 1920 * 1080 * 4;

/// The bytes of pixels between a client and the screen. Whoever takes the frames of a client has
/// to call [`FrameBacklog::shown`], or the desktop stops.
#[derive(Debug, Default)]
pub struct FrameBacklog {
    waiting: Mutex<usize>,
    less: Notify,
}

impl FrameBacklog {
    /// The pixels of a rectangle, in bytes.
    #[must_use]
    pub fn size_of(width: u16, height: u16) -> usize {
        usize::from(width) * usize::from(height) * 4
    }

    fn waiting(&self) -> MutexGuard<'_, usize> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A picture goes to the screen.
    pub fn sent(&self, bytes: usize) {
        let mut waiting = self.waiting();
        *waiting = waiting.saturating_add(bytes);
    }

    /// Pictures are on the screen, or are not going to be.
    pub fn shown(&self, bytes: usize) {
        {
            let mut waiting = self.waiting();
            *waiting = waiting.saturating_sub(bytes);
        }
        self.less.notify_waiters();
    }

    /// Whether no more pictures should be read for now.
    #[must_use]
    pub fn is_full(&self) -> bool {
        *self.waiting() >= LIMIT
    }

    /// Waits until there is room for more.
    pub async fn room(&self) {
        loop {
            // Before the check, so that nothing is missed between the two.
            let less = self.less.notified();
            if !self.is_full() {
                return;
            }
            less.await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{FrameBacklog, LIMIT};
    use std::sync::Arc;
    use std::time::Duration;

    #[tokio::test]
    async fn reading_goes_on_when_pictures_are_shown() {
        let backlog = Arc::new(FrameBacklog::default());
        backlog.room().await;
        backlog.sent(LIMIT);
        assert!(backlog.is_full());
        let reader = tokio::spawn({
            let backlog = Arc::clone(&backlog);
            async move { backlog.room().await }
        });
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(!reader.is_finished());
        backlog.shown(1);
        tokio::time::timeout(Duration::from_secs(5), reader)
            .await
            .expect("in time")
            .expect("reader");
        // More than there was, as after a new start of the page.
        backlog.shown(LIMIT * 2);
        assert!(!backlog.is_full());
    }
}
