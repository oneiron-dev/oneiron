//! The standing of an address, worked out from its signals.
//!
//! The cases are those of the old `crates/oneiron-store/src/write_envelope/identity_reputation.rs` (`status`: a
//! rate at or over a mark) and of `crates/oneiron/src/channel_identity_provider/stalwart/reputation.rs` (the
//! warm-up by deliveries and replies). The marks and the counts are the values of two Settings; the four daily
//! caps the old file held are pace rows of another pack and are not here. The standing refuses nothing.

use serde::{Deserialize, Serialize};

/// How an address stands with the services it sends to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Standing {
    New,
    Warming,
    Good,
    Constrained,
    Degraded,
}

/// The signals of one address, counted by sort.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SignalCounts {
    pub deliveries: u64,
    pub bounces: u64,
    pub complaints: u64,
    pub replies: u64,
}

/// `identity.standing.marks`: per mille of the sends of an address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Marks {
    pub complaints_constrained: u64,
    pub bounces_constrained: u64,
    pub complaints_degraded: u64,
    pub bounces_degraded: u64,
}

impl Marks {
    /// Today's numbers: other mail services block an address that bounces or is complained about this often.
    pub const DEFAULT: Marks = Marks { complaints_constrained: 2, bounces_constrained: 20, complaints_degraded: 5, bounces_degraded: 50 };
}

/// `identity.standing.warmup`: counts of an address's signals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Warmup {
    pub warming_deliveries: u64,
    pub warming_replies: u64,
    pub good_deliveries: u64,
    pub good_replies: u64,
}

impl Warmup {
    pub const DEFAULT: Warmup = Warmup { warming_deliveries: 10, warming_replies: 1, good_deliveries: 100, good_replies: 5 };
}

/// Whether `count` of `sends` is at or over `per_mille`. No send, no rate.
const fn at_or_over(count: u64, sends: u64, per_mille: u64) -> bool {
    sends > 0 && (count as u128) * 1000 >= (per_mille as u128) * (sends as u128)
}

/// The standing these signals give. A send is a delivery or a bounce. The worse mark wins; with no mark
/// reached, the warm-up says how far the address has come.
#[must_use]
pub const fn standing_of(counts: SignalCounts, marks: Marks, warmup: Warmup) -> Standing {
    let sends = counts.deliveries.saturating_add(counts.bounces);
    if at_or_over(counts.complaints, sends, marks.complaints_degraded) || at_or_over(counts.bounces, sends, marks.bounces_degraded) {
        Standing::Degraded
    } else if at_or_over(counts.complaints, sends, marks.complaints_constrained) || at_or_over(counts.bounces, sends, marks.bounces_constrained) {
        Standing::Constrained
    } else if counts.deliveries >= warmup.good_deliveries && counts.replies >= warmup.good_replies {
        Standing::Good
    } else if counts.deliveries >= warmup.warming_deliveries && counts.replies >= warmup.warming_replies {
        Standing::Warming
    } else {
        Standing::New
    }
}
