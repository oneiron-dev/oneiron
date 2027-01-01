pub(super) struct Stop {
    pub margin_ms: u64,
    pub timeout_ms: u64,
}

/// Leave three manager latencies inside the grace. systemd interprets
/// TimeoutStopSec=0 as no limit.
pub(super) fn stop(grace_ms: u64) -> Stop {
    let margin_ms = (grace_ms / 8).min(50);
    Stop {
        margin_ms,
        timeout_ms: grace_ms.saturating_sub(3 * margin_ms).max(1),
    }
}
