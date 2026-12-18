// PORTED FROM crates/oneiron/src/gpu_job/offer.rs @ fc850abbb26
//! The quote of a rented attempt: the rate times the maximum, plus startup, teardown and rounding.
//!
//! Ported from the old `crates/oneiron/src/gpu_job/offer.rs`: values in, values out.

use crate::forms::RentTerms;
use core_pack_api::rows::scope::Moment;

pub mod credit;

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
/// asked at `now`. `None` when a sum or a product leaves the range of the numbers (the old code refuses there),
/// and for a maximum of 0 (the old `ZeroMaximum`). As the old quote, the rounding step is added whole to the
/// overhead, so the amount covers any rounding of the provider's; the seconds billed are rounded up.
/// Old: `GpuOffer::quote` with its `PriceShape` and rounding.
pub fn quote(terms: &RentTerms, cutoff_ms: u64, keep_output_ms: u64, now: Moment) -> Option<Quote> {
    if cutoff_ms == 0 {
        return None;
    }
    let overhead_ms = terms.startup_ms.checked_add(terms.teardown_ms)?.checked_add(terms.rounding_ms)?;
    let span_ms = cutoff_ms.checked_add(keep_output_ms)?.checked_add(overhead_ms)?;
    // A disk a stop keeps costs at the provider until the vault lets the box go. The kept time is held at the box's
    // rate, which covers the disk's; a disk that costs more per second than the box is held at its own rate.
    let disk_above = terms.kept_disk_rate.map_or(0, |disk| disk.saturating_sub(terms.rate));
    let amount = span_ms.div_ceil(1_000).checked_mul(terms.rate)?.checked_add(keep_output_ms.div_ceil(1_000).checked_mul(disk_above)?)?;
    let ends_at = Moment(now.0.checked_add(span_ms)?);
    Some(Quote { amount, span_ms, ends_at })
}

/// True when `terms` were read longer ago than `valid_ms` (`gpu.quote.valid_ms`, old `GPU_QUOTE_VALID_MS`): the
/// provider is asked again before a box is rented on them. Old: `GpuJobQuote::check`'s `QuoteExpired`.
pub fn is_stale(terms: &RentTerms, now: Moment, valid_ms: u64) -> bool {
    now.0 > terms.quoted_at.0.saturating_add(valid_ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn terms() -> RentTerms {
        RentTerms { class: "a-class".into(), region: "a-region".into(), rate: 3, startup_ms: 60_000, teardown_ms: 30_000, rounding_ms: 1_000, provider_ends_box: true, quoted_at: Moment(1_000), kept_disk_rate: None }
    }

    /// The old quote: the rate times the maximum plus startup, teardown and rounding; the end is that span away.
    #[test]
    fn the_quote_is_the_rate_times_the_whole_span() {
        let quoted = quote(&terms(), 600_000, 0, Moment(5)).expect("quoted");
        assert_eq!(quoted, Quote { amount: 3 * 691, span_ms: 691_000, ends_at: Moment(691_005) });
        let kept = quote(&terms(), 600_000, 9_000, Moment(5)).expect("quoted");
        assert_eq!((kept.span_ms, kept.amount), (700_000, 3 * 700));
        let cheap_disk = quote(&RentTerms { kept_disk_rate: Some(1), ..terms() }, 600_000, 9_000, Moment(5)).expect("quoted");
        assert_eq!(cheap_disk, kept, "the kept time is held at the box's rate, which covers the disk's");
        let dear_disk = quote(&RentTerms { kept_disk_rate: Some(5), ..terms() }, 600_000, 9_000, Moment(5)).expect("quoted");
        assert_eq!(dear_disk.amount, 3 * 700 + 9 * 2, "a disk dearer than the box is held at its own rate for the kept time");
        let part = quote(&RentTerms { rounding_ms: 0, ..terms() }, 1, 0, Moment(0)).expect("quoted");
        assert_eq!(part.amount, 3 * 91, "a part of a second is billed whole");
    }

    /// The old `ZeroMaximum` and `QuoteOverflow`: refused, never wrapped.
    #[test]
    fn a_zero_maximum_or_a_sum_out_of_range_is_refused() {
        assert_eq!(quote(&terms(), 0, 0, Moment(0)), None);
        assert_eq!(quote(&RentTerms { startup_ms: u64::MAX, ..terms() }, 1, 0, Moment(0)), None);
        assert_eq!(quote(&terms(), u64::MAX - 1_000, 0, Moment(0)), None);
        assert_eq!(quote(&RentTerms { rate: u64::MAX, ..terms() }, 1_000, 0, Moment(0)), None);
        assert_eq!(quote(&terms(), 1_000, 0, Moment(u64::MAX)), None, "an end past the clock's range");
    }

    /// The old `valid_until_ms`: valid up to and at the bound, stale after it; the sum saturates.
    #[test]
    fn terms_go_stale_after_their_validity() {
        assert!(!is_stale(&terms(), Moment(601_000), 600_000));
        assert!(is_stale(&terms(), Moment(601_001), 600_000));
        assert!(!is_stale(&terms(), Moment(u64::MAX), u64::MAX));
    }
}
