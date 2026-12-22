//! Card T12, "How the answer comes back", and card T21's "keep what was sent", through the real Gate: what an
//! intent and the act's kept answer hold once the outcome's mark has ended, and what an erase of the outgoing row
//! leaves of a send. The pack, the far side and the host are the G1 cases' own.

use super::*;
use crate::effect::{IntentKey, IntentRow};

pub(crate) fn holds(bytes: &[u8], value: &[u8]) -> bool {
    bytes.windows(value.len()).any(|w| w == value)
}

fn intent(gate: &Gate, key: &IntentKey) -> IntentRow {
    crate::effect::rows::read_intent(&gate.store.snapshot(), key).expect("the intent reads").expect("the intent is stored")
}

fn ticks(gate: &mut Gate, from: u64, count: u64) {
    for n in 0..count {
        let _ = gate.tick(at(from + n * 100), TickBudget::default());
    }
}
