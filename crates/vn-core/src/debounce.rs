//! A quiet period after a burst of events.
//!
//! A file watcher reports a save as a create, three modifies and a close, all within
//! forty milliseconds. Acting on each one would run the same work five times. A debounce
//! turns the burst into one event, once the burst has stopped — and it is pure, so the
//! behaviour is a test rather than a sleep in the window.

/// The state of one quiet period.
///
/// Time is milliseconds supplied by the caller ([`Debounce::hit`] and
/// [`Debounce::poll`]), never read from a clock here, so a test can replay a burst
/// exactly.
#[derive(Debug, Clone)]
pub struct Debounce {
    window_ms: u64,
    last_ms: Option<u64>,
    fired: bool,
}

impl Debounce {
    /// A debounce that waits `window_ms` of quiet before firing.
    #[must_use]
    pub fn new(window_ms: u64) -> Self {
        Self {
            window_ms,
            last_ms: None,
            fired: false,
        }
    }

    /// Record an event at `now_ms`, postponing the quiet period.
    pub fn hit(&mut self, now_ms: u64) {
        self.last_ms = Some(now_ms);
        self.fired = false;
    }

    /// Whether the quiet period has elapsed since the last event.
    ///
    /// Returns `true` at most once per burst: after it fires, a second call without a
    /// new event is `false`, so a caller that polls every frame does not act twice.
    pub fn poll(&mut self, now_ms: u64) -> bool {
        if self.fired {
            return false;
        }
        let Some(last) = self.last_ms else {
            return false;
        };
        if now_ms.saturating_sub(last) >= self.window_ms {
            self.fired = true;
            return true;
        }
        false
    }

    /// Forget every event, as if the burst had never happened.
    pub fn clear(&mut self) {
        self.last_ms = None;
        self.fired = false;
    }

    /// Whether an event is waiting for its quiet period.
    #[must_use]
    pub fn pending(&self) -> bool {
        self.last_ms.is_some() && !self.fired
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_burst_fires_once_after_the_window() {
        let mut debounce = Debounce::new(500);
        for at in [0, 40, 80, 120] {
            debounce.hit(at);
        }
        assert!(!debounce.poll(400), "still inside the burst");
        assert!(debounce.poll(620), "500 ms after the last event");
        assert!(!debounce.poll(900), "and only once");
    }

    #[test]
    fn a_new_event_rearms_it() {
        let mut debounce = Debounce::new(500);
        debounce.hit(0);
        assert!(debounce.poll(500));
        debounce.hit(700);
        assert!(debounce.poll(1_200));
    }

    #[test]
    fn nothing_happens_without_an_event() {
        let mut debounce = Debounce::new(10);
        assert!(!debounce.poll(u64::MAX));
        assert!(!debounce.pending());
    }
}
