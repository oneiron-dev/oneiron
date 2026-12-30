//! What an act paid a far side (needs WEB-N2 and G21), from its body's answer to its receipt, its hold and what a
//! repeat of its call is given. The paid read itself, and that it leaves once, are `effect::paid`'s.

use core_base::register::{Name, Refusal};
use core_gate_read::judge::Money;
use core_line::HoldId;
use core_rows::act::Cost;

/// What the run of a pack's body paid for.
#[derive(Clone, Debug, Default)]
pub(super) struct Paid {
    /// The body was handed the answer of the act's paid read: sent in this run, or its first answer handed again.
    pub(super) read: bool,
    /// What its answer says the act paid (`core_pack_api::Answer::cost`).
    pub(super) cost: Option<Cost>,
}

impl Paid {
    /// The door of a stated cost: only an act that made a paid read, or that holds money on a line, paid anything.
    /// A cost any other act states would put on a receipt a payment nobody made, so the act is refused.
    pub(super) fn checked(&self, verb: &Name, hold: Option<HoldId>) -> Result<(), Refusal> {
        if self.cost.is_none() || self.read || hold.is_some() {
            return Ok(());
        }
        Err(Refusal::new(
            crate::words::COST_NOT_PAID,
            format!(
                "{verb} answered with a cost, and its act made no paid read and holds no money on a line"
            ),
        ))
    }

    /// What the act's hold is settled at: the provider-billed actual cost when it is in the unit the hold was quoted
    /// in, else `None`, which pays the whole hold, never zero (LN-3), and never records an estimate as a provider-
    /// reported actual charge on `HoldRow::reported`.
    pub(super) fn charge(&self, money: &Money) -> Option<u64> {
        let Money::Hold { unit, .. } = money else {
            return None;
        };
        self.cost
            .as_ref()
            .filter(|cost| cost.unit == *unit && !cost.estimated)
            .map(|cost| cost.amount)
    }

    /// For an act that made a paid read, redacts any span matching a secret pattern other than
    /// `allowed` in place (preserving exact byte length so binary encodings such as `postcard`
    /// stay decodable), ensuring the first call and unchanged authorized repeats return the exact
    /// same safe bytes while never storing raw matched secret bytes.
    pub(super) fn scrub_for_storage(&self, output: &mut [u8], allowed: Option<&Name>) {
        if self.read {
            let _ = core_secret::scan::scrub_stored_in_place(output, allowed);
        }
    }

    /// Whether the act keeps its answer for a repeat of its call, as far as its verb and what it paid for say. The
    /// answer of an act that made a paid read is kept also when the verb's answers are not (`answer_not_kept`): a
    /// repeat is handed it and pays nothing again. An answer that still holds a value of a pattern of Secret's scan
    /// other than `allowed` is never stored.
    pub(super) fn keeps(
        &self,
        verb: &core_pack_api::VerbDecl,
        output: &[u8],
        allowed: Option<&Name>,
        gate: &crate::Gate,
    ) -> bool {
        match self.read {
            true => {
                core_secret::scan::first_pattern_in_stored(output, allowed).is_none()
                    && gate
                        .renewed
                        .released(&gate.keystore, None, output)
                        .is_ok_and(|clean| clean == output)
            }
            false => !verb.answer_not_kept,
        }
    }
}
