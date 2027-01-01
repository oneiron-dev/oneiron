// PORTED FROM crates/oneiron/src/gpu_job/step.rs @ fc850abbb26
//! Budget signals for rented attempts. Delivery and checkpoint receipts live in the body.

use core_pack_api::rows::scope::Moment;

const WARNING_PERCENT: u8 = 95;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Due {
    /// A checkpoint signal at this percent of the maximum (50, 80, 95).
    Checkpoint(u8),
    /// The warning before the stop.
    Warning,
    /// The maximum is reached: stop.
    Stop,
}

/// The whole percent of `maximum_ms` that passed between `started_at` and `now`, 100 at the most: what a checkpoint
/// signal asked for out of turn (a stop somebody asked for) says of the maximum.
pub fn percent_used(started_at: Moment, maximum_ms: u64, now: Moment) -> u8 {
    let used = u128::from(now.0.saturating_sub(started_at.0)) * 100;
    let percent = used.checked_div(u128::from(maximum_ms)).unwrap_or(100);
    percent.min(100) as u8
}

/// Emit only the highest checkpoint crossed by this step. A stop that
/// could not run yet (no checkpoint) stays due on every subsequent step.
pub fn due(started_at: Moment, maximum_ms: u64, last_step: Moment, now: Moment) -> Vec<Due> {
    let before = percent_used(started_at, maximum_ms, last_step);
    let after = percent_used(started_at, maximum_ms, now.max(last_step));
    let mut due = Vec::new();
    if let Some(percent) = [WARNING_PERCENT, 80, 50]
        .into_iter()
        .find(|&p| before < p && p <= after)
    {
        due.push(Due::Checkpoint(percent));
        if percent == WARNING_PERCENT {
            due.push(Due::Warning);
        }
    }
    if after == 100 {
        due.push(Due::Stop);
    }
    due
}
