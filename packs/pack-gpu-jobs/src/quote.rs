// PORTED FROM crates/oneiron/src/gpu_job/offer.rs @ fc850abbb26
//! The quote of a rented attempt: the rate times the maximum, plus startup, teardown and rounding.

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
/// provider is asked again before a box is rented on them.
pub fn is_stale(terms: &RentTerms, now: Moment, valid_ms: u64) -> bool {
    now.0 > terms.quoted_at.0.saturating_add(valid_ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::tests::terms;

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

    #[test]
    fn a_zero_maximum_or_a_sum_out_of_range_is_refused() {
        use proptest::prelude::*;

        for (limit, now) in [(0, 0), (u64::MAX - 1_000, 0), (1_000, u64::MAX)] {
            assert_eq!(quote(&terms(), limit, 0, Moment(now)), None);
        }
        let long = RentTerms { startup_ms: u64::MAX, ..terms() };
        let dear = RentTerms { rate: u64::MAX, ..terms() };
        assert_eq!(quote(&long, 1, 0, Moment(0)), None);
        assert_eq!(quote(&dear, 1_000, 0, Moment(0)), None);

        // Price occupied and retained seconds separately at the last representable start.
        let rates = prop_oneof![1..1_000_000u64, any::<u64>()];
        proptest!(|(run in 1..=u64::from(u32::MAX), keep in 0..=u64::from(u32::MAX),
                    rate in rates.clone(), disk in rates)| {
            let tariff = RentTerms { rate, kept_disk_rate: Some(disk), ..terms() };
            let span = 91_000 + run + keep;
            let latest = u64::MAX - span;
            let retained = keep.div_ceil(1_000);
            let active = span.div_ceil(1_000) - retained;
            let charge = u128::from(active) * u128::from(rate)
                + u128::from(retained) * u128::from(rate.max(disk));
            let expected = u64::try_from(charge).ok().map(|amount| Quote {
                amount, span_ms: span, ends_at: Moment(u64::MAX),
            });
            prop_assert_eq!(quote(&tariff, run, keep, Moment(latest)), expected);
            prop_assert_eq!(quote(&tariff, run, keep, Moment(latest + 1)), None);
        });
    }
}
