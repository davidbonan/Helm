//! A room's byte budget (specs/relay.md §6.2): refilled at a steady rate, one
//! second of it banked at most. A frame is read whole, so the budget may run
//! into debt; while it is not positive, the room's senders are not read.

use std::time::Instant;

#[derive(Debug, Clone)]
pub struct TokenBucket {
    bytes_per_sec: f64,
    tokens: f64,
    refilled: Instant,
}

impl TokenBucket {
    /// Full: a second's worth of bytes.
    pub fn new(bytes_per_sec: u64, now: Instant) -> Self {
        let bytes_per_sec = bytes_per_sec as f64;
        Self {
            bytes_per_sec,
            tokens: bytes_per_sec,
            refilled: now,
        }
    }

    pub fn has_tokens(&mut self, now: Instant) -> bool {
        self.refill(now);
        self.tokens > 0.0
    }

    pub fn spend(&mut self, bytes: usize, now: Instant) {
        self.refill(now);
        self.tokens -= bytes as f64;
    }

    fn refill(&mut self, now: Instant) {
        let elapsed = now.saturating_duration_since(self.refilled).as_secs_f64();
        self.tokens = (self.tokens + elapsed * self.bytes_per_sec).min(self.bytes_per_sec);
        self.refilled = now;
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_spent_second_of_budget_comes_back_at_the_rate() {
        let start = Instant::now();
        let mut bucket = TokenBucket::new(1000, start);

        bucket.spend(1500, start);

        assert!(!bucket.has_tokens(start));
        assert!(!bucket.has_tokens(start + Duration::from_millis(500)));
        assert!(bucket.has_tokens(start + Duration::from_millis(510)));
    }

    #[test]
    fn idle_time_banks_one_second_at_most() {
        let start = Instant::now();
        let mut bucket = TokenBucket::new(1000, start);
        let later = start + Duration::from_secs(10);

        bucket.spend(1000, later);

        assert!(!bucket.has_tokens(later));
    }
}
