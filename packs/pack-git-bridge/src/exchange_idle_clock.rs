// PORTED FROM crates/oneiron/src/origin/smart_http/exchange_idle.rs @ fc850abbb26
//! An exchange's idle limit as a value: the moment it last moved a byte in either direction, and whether its own
//! work holds the clock still. An exchange that stalls on bytes is ended and a slow one is not. The moments are
//! the caller's (milliseconds on any one clock); the watching, the wait and the kill are the organ's host's.

/// The clock of one exchange.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExchangeIdleClock {
    last_ms: u64,
    still: bool,
}

/// What the watch does next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdleWatchStep {
    /// The exchange moved no byte for the whole limit: end the backend.
    EndIdle,
    /// Look again after this many milliseconds, unless the exchange ends first.
    WaitMs(u64),
}

impl ExchangeIdleClock {
    /// A clock started at `now_ms`.
    #[must_use]
    pub fn started_at(now_ms: u64) -> Self {
        Self { last_ms: now_ms, still: false }
    }

    /// A byte moved (the request body yielded one, or the answer took one).
    pub fn touch(&mut self, now_ms: u64) {
        self.last_ms = now_ms;
    }

    /// The server's own work runs between two bytes (it bounds its own waits): the client is not idle then.
    pub fn hold_still(&mut self) {
        self.still = true;
    }

    /// The server's own work ended: the clock winds from `now_ms` and runs again.
    pub fn release(&mut self, now_ms: u64) {
        self.touch(now_ms);
        self.still = false;
    }

    /// How long the exchange has moved nothing; zero while held still.
    #[must_use]
    pub fn quiet_for_ms(&self, now_ms: u64) -> u64 {
        if self.still { 0 } else { now_ms.saturating_sub(self.last_ms) }
    }

    /// One look of the watch with the limit `idle_ms` (the host's time-out).
    #[must_use]
    pub fn watch_step(&self, now_ms: u64, idle_ms: u64) -> IdleWatchStep {
        let quiet = self.quiet_for_ms(now_ms);
        if quiet >= idle_ms { IdleWatchStep::EndIdle } else { IdleWatchStep::WaitMs(idle_ms - quiet) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stall_is_ended_and_a_slow_exchange_is_not() {
        let mut clock = ExchangeIdleClock::started_at(0);
        assert_eq!(clock.watch_step(100, 300), IdleWatchStep::WaitMs(200));
        clock.touch(250);
        assert_eq!(clock.watch_step(500, 300), IdleWatchStep::WaitMs(50), "a byte now and then keeps it alive");
        assert_eq!(clock.watch_step(550, 300), IdleWatchStep::EndIdle);
    }

    #[test]
    fn the_servers_own_work_is_not_idle_and_the_clock_winds_from_its_end() {
        let mut clock = ExchangeIdleClock::started_at(0);
        clock.hold_still();
        assert_eq!(clock.watch_step(10_000, 300), IdleWatchStep::WaitMs(300));
        clock.release(10_000);
        assert_eq!(clock.watch_step(10_100, 300), IdleWatchStep::WaitMs(200));
    }
}
