use std::collections::HashMap;

use chrono::{DateTime, Duration, Utc};
use parking_lot::Mutex;

use crate::protocol::Acknowledgment;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PendingError {
    #[error("Wait for your phone to apply the previous changes.")]
    Full,
    #[error("Wait for your phone to apply the previous change.")]
    Busy,
}

const MAX_PENDING: usize = 16;
const LIFETIME_SECS: i64 = 10;

/// Only an outstanding, unexpired request of the same generation may change the applied configuration.
#[derive(Default)]
pub struct PendingCommands {
    pending: Mutex<HashMap<String, (i64, DateTime<Utc>)>>,
}

impl PendingCommands {
    pub fn add(&self, id: &str, generation: i64, now: DateTime<Utc>) -> Result<(), PendingError> {
        let mut pending = self.pending.lock();
        Self::add_locked(&mut pending, id, generation, now)
    }

    fn add_locked(pending: &mut HashMap<String, (i64, DateTime<Utc>)>, id: &str, generation: i64, now: DateTime<Utc>) -> Result<(), PendingError> {
        pending.retain(|_, (_, expires)| *expires > now);
        if pending.len() >= MAX_PENDING {
            return Err(PendingError::Full);
        }
        pending.insert(id.to_owned(), (generation, now + Duration::seconds(LIFETIME_SECS)));
        Ok(())
    }

    /// One change at a time across both the phone and the PC interfaces.
    pub fn add_exclusive(&self, id: &str, generation: i64, now: DateTime<Utc>) -> Result<(), PendingError> {
        let mut pending = self.pending.lock();
        if pending.values().any(|(_, expires)| *expires > now) {
            return Err(PendingError::Busy);
        }
        Self::add_locked(&mut pending, id, generation, now)
    }

    pub fn consume(&self, ack: &Acknowledgment, now: DateTime<Utc>) -> bool {
        match self.pending.lock().remove(&ack.id) {
            Some((generation, expires)) => generation == ack.generation && now < expires,
            None => false,
        }
    }

    pub fn is_pending(&self, now: DateTime<Utc>) -> bool {
        self.pending.lock().values().any(|(_, expires)| *expires > now)
    }

    pub fn clear(&self) {
        self.pending.lock().clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn epoch() -> DateTime<Utc> {
        DateTime::<Utc>::UNIX_EPOCH
    }

    #[test]
    fn unsolicited_acknowledgment_cannot_change_configuration() {
        let p = PendingCommands::default();
        assert!(!p.consume(&Acknowledgment::new("unknown", true, 1, None), epoch()));
    }

    #[test]
    fn acknowledgments_are_generation_bound_and_single_use() {
        let p = PendingCommands::default();
        p.add("a", 3, epoch()).unwrap();
        assert!(p.consume(&Acknowledgment::new("a", true, 3, None), epoch()));
        assert!(!p.consume(&Acknowledgment::new("a", true, 3, None), epoch()));
        p.add("b", 3, epoch()).unwrap();
        assert!(!p.consume(&Acknowledgment::new("b", true, 4, None), epoch()));
    }

    #[test]
    fn configuration_requests_expire() {
        let p = PendingCommands::default();
        p.add("a", 1, epoch()).unwrap();
        assert!(!p.consume(&Acknowledgment::new("a", true, 1, None), epoch() + Duration::seconds(10)));
    }

    #[test]
    fn configuration_requests_are_bounded() {
        let p = PendingCommands::default();
        for i in 0..16 {
            p.add(&i.to_string(), 1, epoch()).unwrap();
        }
        assert_eq!(p.add("overflow", 1, epoch()), Err(PendingError::Full));
    }

    #[test]
    fn settings_serialize_rather_than_overlap_across_both_interfaces() {
        let p = PendingCommands::default();
        let at = epoch();
        p.add_exclusive("first", 1, at).unwrap();
        assert_eq!(p.add_exclusive("second", 1, at), Err(PendingError::Busy));
        assert!(p.consume(&Acknowledgment::new("first", true, 1, None), at));
        p.add_exclusive("second", 1, at).unwrap();
        assert!(p.is_pending(at));
        assert!(!p.is_pending(at + Duration::seconds(11)));
    }
}
