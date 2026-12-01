//! The quote of a paid attempt and the cost read back: values in, values out, in `model.unit.micro_usd`.
//!
//! PORT of old `crates/oneiron-server/src/models/launch_price.rs`. Kept: the quote is the largest the request can
//! cost at the offer's frozen prices; cached tokens are counted at their own price; after a paid call the count is
//! the reported usage at those prices, or the quote when none is reported. Replaced: the metering door.

use crate::forms::{Prices, Usage};

/// What a request can use at most.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AtMost {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub images: u64,
    pub audio_in_secs: u64,
    pub audio_out_secs: u64,
}

/// The largest a request can cost at these prices, rounded up; it saturates (old `max_rate`, `quote`).
pub fn largest_cost(prices: &Prices, at_most: &AtMost) -> u64 {
    let _ = (prices, at_most);
    todo!("port of old models/launch_price.rs: quote, max_rate, per_unit")
}

/// The cost of reported usage at these prices, cached tokens at their own price, rounded up.
pub fn cost_of(prices: &Prices, usage: &Usage) -> u64 {
    let _ = (prices, usage);
    todo!("port of old models/launch_price.rs: per_unit; the old metering's count of reported usage")
}

/// What a paid call is counted as: the reported usage at the frozen prices, never more than the quote that was held,
/// or the quote when no usage was reported.
pub fn settled_cost(prices: &Prices, usage: Option<&Usage>, quote: u64) -> u64 {
    let _ = (prices, usage, quote);
    todo!("the invariant of the old models/receipts.rs: reported usage at the frozen prices, or the quote")
}
