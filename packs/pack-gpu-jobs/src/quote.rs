//! The quote of a rented attempt: the rate times the maximum, plus startup, teardown and rounding.
//!
//! Ported from the old `crates/oneiron/src/gpu_job/offer.rs`: values in, values out.
#![allow(unused_variables)]

use crate::forms::RentTerms;
use core_pack_api::rows::scope::Moment;

/// What a box for one attempt costs at most, and when it must be gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quote {
    /// In the unit of the payer's line: what is held before the provider is asked.
    pub amount: u64,
    /// The whole span billed at most: startup, the attempt's maximum, teardown, the kept time, rounded up.
    pub span_ms: u64,
    /// The end the provider must enforce by itself.
    pub ends_at: Moment,
}

/// The quote for an attempt of at most `cutoff_ms` under `terms`, with the disk kept `keep_output_ms` inside it,
/// asked at `now`. `None` when a sum or a product leaves the range of the numbers (the old code refuses there).
/// Old: `GpuOffer::quote` with its `PriceShape` and rounding.
pub fn quote(terms: &RentTerms, cutoff_ms: u64, keep_output_ms: u64, now: Moment) -> Option<Quote> {
    todo!("port gpu_job/offer.rs: GpuOffer::quote")
}

/// True when `terms` were read longer ago than `valid_ms` (`gpu.quote.valid_ms`, old `GPU_QUOTE_VALID_MS`): the
/// provider is asked again before a box is rented on them.
pub fn is_stale(terms: &RentTerms, now: Moment, valid_ms: u64) -> bool {
    todo!("port gpu_job/offer.rs: the quote's validity")
}
