use std::sync::atomic::{AtomicU64, Ordering};

use parking_lot::Mutex;

/// A bounded mailbox for decoded frames: publishing replaces whatever was waiting.
/// Never use it for compressed frames, which depend on each other.
pub struct LatestFrame<T> {
    slot: Mutex<Option<T>>,
    overwritten: AtomicU64,
}

impl<T> Default for LatestFrame<T> {
    fn default() -> Self {
        Self { slot: Mutex::new(None), overwritten: AtomicU64::new(0) }
    }
}

impl<T> LatestFrame<T> {
    pub fn publish(&self, next: T) {
        if self.slot.lock().replace(next).is_some() {
            self.overwritten.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub fn take(&self) -> Option<T> {
        self.slot.lock().take()
    }

    pub fn clear(&self) {
        self.take();
    }

    pub fn overwritten(&self) -> u64 {
        self.overwritten.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoded_mailbox_keeps_only_newest_frame() {
        let mailbox = LatestFrame::default();
        mailbox.publish(1);
        mailbox.publish(2);
        assert_eq!(mailbox.overwritten(), 1);
        assert_eq!(mailbox.take(), Some(2));
        assert_eq!(mailbox.take(), None);
    }
}
