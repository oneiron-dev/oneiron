// PORTED FROM crates/oneiron/src/federation/delivery_record.rs @ fc850abbb26
// with crates/oneiron/src/federation/courtesy_scope.rs @ fc850abbb26.
//! What was delivered (`fed.delivered`): a ledger by pact, epoch and record that states facts of a
//! delivery and gives no standing (not today's Grant, not today's bytes). An ask to delete covers
//! what a pact delivered at an epoch at or before its cutoff, in the places it names as they land
//! here, or in any place the pact delivered when it names none; a place's registration alone proves
//! no record. The rows and the digest are the core's.

use std::collections::BTreeSet;

/// One delivery, as its row in `fed.delivered` keeps it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Delivery<P, R, G> {
    pub record: R,
    pub pact: [u8; 32],
    /// The pact's epoch the delivery was made under.
    pub epoch: u64,
    /// The Grant it was delivered under.
    pub grant: G,
    pub source_vault: [u8; 32],
    /// The digest of the row as it landed.
    pub digest: [u8; 32],
    /// The place here it landed in.
    pub place: P,
}

impl<P: Ord, R, G> Delivery<P, R, G> {
    /// Whether an ask to delete under `pact`, up to `epoch_cutoff`, naming `places` here (`None`:
    /// every place the pact delivered) covers this delivery.
    #[must_use]
    pub fn covered_by_ask(&self, pact: &[u8; 32], epoch_cutoff: u64, places: Option<&BTreeSet<P>>) -> bool {
        self.pact == *pact && self.epoch <= epoch_cutoff && places.is_none_or(|named| named.contains(&self.place))
    }
}

/// Every record an ask covers, each once, in record order. A covered record this vault no longer
/// holds is still named; the caller reads that.
#[must_use]
pub fn covered_records<P: Ord, R: Ord + Clone, G>(
    ledger: &[Delivery<P, R, G>],
    pact: &[u8; 32],
    epoch_cutoff: u64,
    places: Option<&BTreeSet<P>>,
) -> BTreeSet<R> {
    ledger.iter().filter(|d| d.covered_by_ask(pact, epoch_cutoff, places)).map(|d| d.record.clone()).collect()
}

/// `records` split into the ones in `covered` and the rest, each in `records`' order (FIX 2927: a
/// hold under an answer is placed on the covered copies only, the rest are named as left out).
#[must_use]
pub fn split_covered<R: Ord + Clone>(records: &[R], covered: &BTreeSet<R>) -> (Vec<R>, Vec<R>) {
    records.iter().cloned().partition(|r| covered.contains(r))
}

/// Whether a delete that arrives from the vault `sender` under the Grant `grant` is admitted for `record` (old
/// rule FED-I9, `crates/oneiron/src/federation/delete_authority.rs`): with `only_own_delivery` on (the RISKY
/// Setting `fed.peer_delete.only_own_delivery`), only for a record that same vault delivered under that same
/// Grant. With it off the ledger refuses nothing; the core's delete or erase still judges the act.
///
/// # Errors
/// The refusal, naming the Setting that would let the delete through.
pub fn peer_delete_admitted<P, R: PartialEq, G: PartialEq>(ledger: &[Delivery<P, R, G>], sender: &[u8; 32], grant: &G, record: &R, only_own_delivery: bool) -> Result<(), &'static str> {
    if !only_own_delivery || ledger.iter().any(|d| d.record == *record && d.source_vault == *sender && d.grant == *grant) {
        return Ok(());
    }
    Err("that vault did not deliver this row under this Grant; the Setting fed.peer_delete.only_own_delivery, off, admits it")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn delivery(record: u32, pact: u8, epoch: u64, place: u8) -> Delivery<u8, u32, u8> {
        Delivery { record, pact: [pact; 32], epoch, grant: 1, source_vault: [9; 32], digest: [0; 32], place }
    }

    #[test]
    fn an_ask_covers_its_pact_up_to_its_epoch_in_the_places_it_names() {
        let ledger = [delivery(1, 1, 1, 10), delivery(2, 1, 3, 10), delivery(3, 1, 2, 11), delivery(4, 2, 1, 10)];
        assert_eq!(covered_records(&ledger, &[1; 32], 2, None), [1, 3].into());
        assert_eq!(covered_records(&ledger, &[1; 32], 3, Some(&[10].into())), [1, 2].into());
        assert!(covered_records(&ledger, &[1; 32], 3, Some(&BTreeSet::new())).is_empty(), "a place that maps to nothing matches nothing");
    }

    #[test]
    fn fix_2927_only_covered_copies_are_held_and_the_rest_are_named() {
        let covered: BTreeSet<u32> = [3, 1].into();
        assert_eq!(split_covered(&[5, 3, 4, 1], &covered), (vec![3, 1], vec![5, 4]));
    }
}
