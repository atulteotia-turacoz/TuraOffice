//! Failed sign-ins counted in memory, per email and per address, in a fixed window.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Keys tracked at most; past this, expired entries are dropped and new keys are not tracked until
/// there is room again, so a flood of addresses can't use up memory.
const MAX_KEYS: usize = 100_000;

/// Counts failures per key and refuses a key that reached `max` within `window`.
pub struct Limiter {
    max: u32,
    window: Duration,
    seen: Mutex<HashMap<String, (u32, Instant)>>,
}

impl Limiter {
    pub fn new(max: u32, window: Duration) -> Limiter {
        Limiter { max, window, seen: Mutex::new(HashMap::new()) }
    }

    /// Whether `key` has used up its failures in the current window.
    pub fn blocked(&self, key: &str, now: Instant) -> bool {
        let seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        seen.get(key).is_some_and(|(n, since)| *n >= self.max && now.saturating_duration_since(*since) < self.window)
    }

    /// Counts a failure for `key`.
    pub fn failed(&self, key: &str, now: Instant) {
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        if !seen.contains_key(key) && seen.len() >= MAX_KEYS {
            let window = self.window;
            seen.retain(|_, (_, since)| now.saturating_duration_since(*since) < window);
            if seen.len() >= MAX_KEYS {
                return;
            }
        }
        let entry = seen.entry(key.to_string()).or_insert((0, now));
        if now.saturating_duration_since(entry.1) >= self.window {
            *entry = (0, now);
        }
        entry.0 = entry.0.saturating_add(1);
    }

    /// Forgets `key`'s failures (after a sign-in that worked).
    pub fn clear(&self, key: &str) {
        self.seen.lock().unwrap_or_else(PoisonError::into_inner).remove(key);
    }

    /// Keys tracked now.
    pub fn len(&self) -> usize {
        self.seen.lock().unwrap_or_else(PoisonError::into_inner).len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_blocked_after_max_failures_until_the_window_ends() {
        let l = Limiter::new(3, Duration::from_secs(60));
        let t0 = Instant::now();
        for _ in 0..2 {
            l.failed("e:ada", t0);
        }
        assert!(!l.blocked("e:ada", t0));
        l.failed("e:ada", t0);
        assert!(l.blocked("e:ada", t0));
        // Another key is untouched.
        assert!(!l.blocked("e:bob", t0));
        // The window runs out.
        assert!(!l.blocked("e:ada", t0 + Duration::from_secs(61)));
        // A failure after the window starts a fresh count.
        l.failed("e:ada", t0 + Duration::from_secs(61));
        assert!(!l.blocked("e:ada", t0 + Duration::from_secs(61)));
    }

    #[test]
    fn clearing_forgets_the_failures() {
        let l = Limiter::new(1, Duration::from_secs(60));
        let t0 = Instant::now();
        l.failed("i:1.2.3.4", t0);
        assert!(l.blocked("i:1.2.3.4", t0));
        l.clear("i:1.2.3.4");
        assert!(!l.blocked("i:1.2.3.4", t0));
        assert!(l.is_empty());
    }
}
