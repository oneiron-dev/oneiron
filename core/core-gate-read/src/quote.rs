#![allow(unexpected_cfgs)]

//! Quote-bound Check-in facts, checked integer tariff/room arithmetic, and the
//! Owner-facing [`QuoteAskSeen`] preview carried on `checkin.open_asks`.
//!
//! Pure types and arithmetic only: no store mutation, no float, no exchange guess,
//! no negative values, and no unchecked overflow.

use crate::types::CallId;
use core_base::fingerprint::{Id, Purpose};
use core_decls::grant::Holder;
use core_line::{LineId, Unit};
use core_rows::scope::{Moment, Place};
use serde::{Deserialize, Serialize};

/// Purpose for hashing the frozen input bytes of a quote-bound held act.
pub const PURPOSE_QUOTE_INPUTS: Purpose = Purpose::new("gate.quote_inputs");

/// Purpose for hashing the full quote-bound Check-in effect identity.
pub const PURPOSE_QUOTE_ASK_EFFECT: Purpose = Purpose::new("gate.quote_ask_effect");

/// Cryptographic digest of the frozen input bytes bound to a quoted act.
pub fn inputs_digest(input: &[u8]) -> Id {
    Id::of(PURPOSE_QUOTE_INPUTS, &[input])
}

/// Failure of checked integer tariff or room arithmetic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CeilingError {
    /// A required positive parameter (duration, quantum, rate, or unit divisor) was zero.
    ZeroInput,
    /// Intermediate or final integer arithmetic overflowed `u64`.
    Overflow,
}

/// Checked integer upper bound for a tariff quote:
/// 1. Round `duration_ms` up to whole `quantum_ms` tariff quanta.
/// 2. Multiply by `units_per_quantum` in checked arithmetic.
/// 3. Round up to whole Line units using `unit_divisor` (`>= 1`).
///
/// Never uses floating point, never allows negative values, and rejects zero inputs or overflow.
///
/// Proved for every input, as are `checked_room` and `fits_room`: `tools/price_proof`. Its job judges an edit made here.
pub fn checked_ceiling(
    duration_ms: u64,
    quantum_ms: u64,
    units_per_quantum: u64,
    unit_divisor: u64,
) -> Result<u64, CeilingError> {
    if duration_ms == 0 || quantum_ms == 0 || units_per_quantum == 0 || unit_divisor == 0 {
        return Err(CeilingError::ZeroInput);
    }
    let quanta = duration_ms.div_ceil(quantum_ms);
    let Some(sub_units) = (quanta as u128).checked_mul(units_per_quantum as u128) else {
        return Err(CeilingError::Overflow);
    };
    let ceiling = sub_units.div_ceil(unit_divisor as u128);
    if ceiling > u64::MAX as u128 {
        return Err(CeilingError::Overflow);
    }
    let ceiling = ceiling as u64;
    if ceiling == 0 {
        return Err(CeilingError::ZeroInput);
    }
    Ok(ceiling)
}

/// Checked remaining room inside a scope: `cap - settled - live_exposure` (clamped at 0 when
/// already over cap, rejecting overflow in `settled + live_exposure`).
pub fn checked_room(cap: u64, settled: u64, live_exposure: u64) -> Result<u64, CeilingError> {
    let Some(used) = settled.checked_add(live_exposure) else {
        return Err(CeilingError::Overflow);
    };
    Ok(cap.saturating_sub(used))
}

/// True iff `upper_bound <= room` (`settled + live_exposure + upper_bound <= cap`), using checked
/// integer arithmetic with no overflow or underflow.
pub fn fits_room(
    upper_bound: u64,
    cap: u64,
    settled: u64,
    live_exposure: u64,
) -> Result<bool, CeilingError> {
    let Some(used) = settled.checked_add(live_exposure) else {
        return Err(CeilingError::Overflow);
    };
    let Some(total) = used.checked_add(upper_bound) else {
        return Err(CeilingError::Overflow);
    };
    Ok(total <= cap)
}

/// Quote-bound Check-in details shown to the Owner in `checkin.open_asks` and cryptographically
/// bound to the held act and its `checkin.answer` effect digest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuoteAskSeen {
    pub purpose: String,
    pub job: String,
    pub payer: Id,
    pub line: LineId,
    pub provider: String,
    pub account: String,
    pub offer: String,
    pub ceiling: u64,
    pub unit: Unit,
    pub expiry: Moment,
    /// Remaining room across the shared Line and all applicable restrictions (`None` only when uncapped).
    pub room: Option<u64>,
    pub act: CallId,
    pub requester: Holder,
    pub grants: Vec<Id>,
    pub place: Place,
    pub inputs: Id,
    pub price_revision: Id,
    pub absolute_end: Moment,
    pub quote_effect: Id,
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::register::Name;
    use core_line::UnitClass;

    #[test]
    fn checked_ceiling_rounds_up_quanta_then_unit() {
        assert_eq!(checked_ceiling(61_000, 60_000, 350, 100), Ok(7));
        assert_eq!(checked_ceiling(61_000, 60_000, 351, 100), Ok(8));
        assert_eq!(checked_ceiling(60_000, 60_000, 350, 100), Ok(4));
        assert_eq!(checked_ceiling(1, 1_000, 1, 1), Ok(1));
        assert_eq!(checked_ceiling(2_001, 1_000, 3, 1), Ok(9));
        assert_eq!(
            checked_ceiling(0, 1_000, 1, 1),
            Err(CeilingError::ZeroInput)
        );
        assert_eq!(
            checked_ceiling(1_000, 0, 1, 1),
            Err(CeilingError::ZeroInput)
        );
        assert_eq!(
            checked_ceiling(1_000, 1_000, 0, 1),
            Err(CeilingError::ZeroInput)
        );
        assert_eq!(
            checked_ceiling(1_000, 1_000, 1, 0),
            Err(CeilingError::ZeroInput)
        );
        assert_eq!(
            checked_ceiling(u64::MAX, 1, 2, 1),
            Err(CeilingError::Overflow)
        );
    }

    #[test]
    fn fits_room_rejects_overflow_and_shortfall() {
        assert_eq!(fits_room(40, 100, 20, 40), Ok(true));
        assert_eq!(fits_room(41, 100, 20, 40), Ok(false));
        assert_eq!(checked_room(100, 20, 40), Ok(40));
        assert_eq!(checked_room(100, 80, 50), Ok(0));
        assert_eq!(
            fits_room(1, u64::MAX, u64::MAX, 0),
            Err(CeilingError::Overflow)
        );
        assert_eq!(checked_room(100, u64::MAX, 1), Err(CeilingError::Overflow));
    }

    #[test]
    fn quote_ask_seen_postcard_round_trip() {
        let id = |s: &str| Id::of(Purpose::new("test.quote"), &[s.as_bytes()]);
        let seen = QuoteAskSeen {
            purpose: "train model".into(),
            job: "job-1".into(),
            payer: id("payer"),
            line: LineId(id("line")),
            provider: "acme".into(),
            account: "prod".into(),
            offer: "h100-spot".into(),
            ceiling: 42,
            unit: Unit::new(UnitClass::Cash, Name::new("usd.cent")),
            expiry: Moment(5_000),
            room: Some(100),
            act: CallId(id("act")),
            requester: Holder::person(id("bob")),
            grants: vec![id("grant-1")],
            place: Place::whole_world(id("home")),
            inputs: inputs_digest(b"payload"),
            price_revision: id("rev-1"),
            absolute_end: Moment(10_000),
            quote_effect: id("effect-1"),
        };
        let bytes = postcard::to_allocvec(&seen).unwrap();
        let back: QuoteAskSeen = postcard::from_bytes(&bytes).unwrap();
        assert_eq!(back, seen);
    }
}

#[cfg(kani)]
mod kani_proofs {
    use super::*;

    #[kani::proof]
    fn prove_checked_ceiling_exact_upper_bound() {
        let duration_ms: u64 = kani::any();
        let quantum_ms: u64 = kani::any();
        let units_per_quantum: u64 = kani::any();
        let unit_divisor: u64 = kani::any();

        match checked_ceiling(duration_ms, quantum_ms, units_per_quantum, unit_divisor) {
            Err(CeilingError::ZeroInput) => {
                assert!(
                    duration_ms == 0
                        || quantum_ms == 0
                        || units_per_quantum == 0
                        || unit_divisor == 0
                );
            }
            Err(CeilingError::Overflow) => {
                assert!(
                    duration_ms > 0 && quantum_ms > 0 && units_per_quantum > 0 && unit_divisor > 0
                );
                let quanta = u128::from(duration_ms.div_ceil(quantum_ms));
                let sub = quanta * u128::from(units_per_quantum);
                let ceil = sub.div_ceil(u128::from(unit_divisor));
                assert!(ceil > u128::from(u64::MAX));
            }
            Ok(ceiling) => {
                assert!(ceiling > 0);
                let quanta = u128::from(duration_ms.div_ceil(quantum_ms));
                let sub = quanta * u128::from(units_per_quantum);
                let div = u128::from(unit_divisor);
                // Ceiling rounds up at tariff quanta, then up to the Line unit.
                assert!(u128::from(ceiling) * div >= sub);
                assert!(u128::from(ceiling - 1) * div < sub);
            }
        }
    }

    #[kani::proof]
    fn prove_fits_room_matches_checked_room() {
        let upper_bound: u64 = kani::any();
        let cap: u64 = kani::any();
        let settled: u64 = kani::any();
        let live_exposure: u64 = kani::any();

        let fit = fits_room(upper_bound, cap, settled, live_exposure);
        let room = checked_room(cap, settled, live_exposure);
        match (fit, room) {
            (Ok(admitted), Ok(r)) => {
                let sum = u128::from(settled) + u128::from(live_exposure) + u128::from(upper_bound);
                assert_eq!(admitted, sum <= u128::from(cap));
                if u128::from(settled) + u128::from(live_exposure) <= u128::from(cap) {
                    assert_eq!(admitted, upper_bound <= r);
                } else {
                    assert!(!admitted);
                }
            }
            (Err(CeilingError::Overflow), _) => {
                let sum = u128::from(settled) + u128::from(live_exposure) + u128::from(upper_bound);
                assert!(sum > u128::from(u64::MAX));
            }
            _ => unreachable!(),
        }
    }
}
