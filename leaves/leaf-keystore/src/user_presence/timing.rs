//! Wall time counts sleep. Monotonic time resists wall-clock adjustments.

/// One confirmation lasts fifteen minutes.
pub const PRESENCE_WINDOW_SECS: u64 = 15 * 60;

/// Time before accepting another PIN after too many failed attempts.
pub const DEVICE_PIN_WAIT_SECS: u64 = 15 * 60;

/// One reading of this device's two clocks, both in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PresenceInstant {
    /// The wall clock, since the Unix epoch. It counts the time the device
    /// slept, and the user or the network may set it.
    pub wall_ms: u64,
    /// The monotonic clock, since an origin the clock fixed when it was
    /// made. It never goes back, and on most platforms it stands still
    /// while the device sleeps.
    pub monotonic_ms: u64,
}

/// A clock rollback invalidates a confirmation immediately.
pub(super) fn within_window(at: PresenceInstant, now: PresenceInstant) -> bool {
    const LIMIT_MS: u64 = PRESENCE_WINDOW_SECS * 1_000;
    at.wall_ms <= now.wall_ms
        && at.monotonic_ms <= now.monotonic_ms
        && now.wall_ms - at.wall_ms < LIMIT_MS
        && now.monotonic_ms - at.monotonic_ms < LIMIT_MS
}

/// A clock rollback contributes zero elapsed time to a PIN wait. Setting
/// the wall clock forward can end the wait, as can restarting the process.
pub(super) fn wait_left_ms(since: PresenceInstant, now: PresenceInstant) -> u64 {
    let wall = now.wall_ms.saturating_sub(since.wall_ms);
    let monotonic = now.monotonic_ms.saturating_sub(since.monotonic_ms);
    (DEVICE_PIN_WAIT_SECS * 1_000).saturating_sub(wall.max(monotonic))
}
