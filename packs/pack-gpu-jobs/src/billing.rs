// PORTED FROM crates/oneiron-server/src/gpu_execution_node/issuer/billing.rs @ fc850abbb26
//! What a rented attempt is billed: the least of the quote's maximum, the machine's own measure and the placing
//! side's bracket (from the moment the launch was sent to the moment its end was seen).
//!
//! Ported from the old `crates/oneiron-server/src/gpu_execution_node/issuer/billing.rs`: values in, values out.
//! Whether a try ran at all (a try that never started, or was refused or withdrawn, bills zero) is read from its
//! end by the body, before it asks this module.

use core_pack_api::rows::scope::Moment;

/// The longest the attempt can have occupied the machine, as the placing side saw it. Old: `Bracket`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bracket {
    pub at_most_ms: u64,
}

/// The bracket from the moment the launch was sent to the moment the end was seen; an end seen before the send
/// (a clock set back) brackets nothing. Old: `bracket`.
pub fn bracket(sent_at: Moment, end_seen_at: Moment) -> Bracket {
    Bracket { at_most_ms: end_seen_at.0.saturating_sub(sent_at.0) }
}

/// The billed time: the least of `maximum_ms`, the machine's `measured_ms` and the bracket. As the old rule
/// (lead ruling LE-2 = A), a try whose machine stated no measure, or whose send the placing side holds no moment
/// of, bills zero: its meter is unknown, and nothing unknown is billed. A measure above the bracket bills the
/// bracket (the old `Bracketed`). Old: `billing`.
pub fn billed_ms(maximum_ms: u64, measured_ms: Option<u64>, bracket: Option<Bracket>) -> u64 {
    let (Some(measured_ms), Some(bracket)) = (measured_ms, bracket) else {
        return 0;
    };
    measured_ms.min(bracket.at_most_ms).min(maximum_ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bracket_runs_from_the_send_to_the_end_seen() {
        assert_eq!(bracket(Moment(1_000), Moment(4_500)), Bracket { at_most_ms: 3_500 });
        assert_eq!(bracket(Moment(4_500), Moment(1_000)), Bracket { at_most_ms: 0 }, "a clock set back brackets nothing");
    }

    /// The old `billing`: the least of the three; a measure above the bracket bills the bracket.
    #[test]
    fn the_bill_is_the_least_of_the_maximum_the_measure_and_the_bracket() {
        let seen = Some(Bracket { at_most_ms: 5_000 });
        assert_eq!(billed_ms(10_000, Some(4_000), seen), 4_000, "agreed");
        assert_eq!(billed_ms(10_000, Some(7_000), seen), 5_000, "bracketed");
        assert_eq!(billed_ms(3_000, Some(4_000), seen), 3_000, "never above the maximum");
    }

    /// Lead ruling LE-2 = A: an unknown meter bills zero.
    #[test]
    fn a_try_with_no_measure_or_no_bracket_bills_zero() {
        assert_eq!(billed_ms(10_000, None, Some(Bracket { at_most_ms: 5_000 })), 0);
        assert_eq!(billed_ms(10_000, Some(4_000), None), 0);
    }
}
