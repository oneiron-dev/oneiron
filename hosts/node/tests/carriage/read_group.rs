//! A turn that carries units out writes the commits of the plain reads that wait first (row
//! read-receipts-reach-disk-as-one-group): nothing leaves the machine after a commit a crash could take back. The
//! first machine's folder, copied right after one turn handed the second machine units, opens with every receipt a
//! read was answered with.

use super::{Two, turns};
use crate::read_group_stop::{NO_AGE_IN_A_TEST, copy_folder, receipts_missing_from};
use core_gate::types::ReceiptId;
use host_node::{Carriage, Opening};
use proofs_host::owner_call;

#[test]
fn a_carry_out_makes_waiting_read_receipts_durable_before_a_unit_leaves() {
    let mut two = Two::paired(|opening| Opening {
        read_wait: NO_AGE_IN_A_TEST,
        ..opening
    });
    let b = two.b_id();
    // The first machine alone: the work its start owed is done and the vault is handed over once; nothing comes in.
    turns(&mut two.owners, 3);
    // Past the longest wait for the second machine's word on that hand-over: the next turn hands it what changed.
    two.a.later(Carriage::default().longest_pause_ms + 1);
    let ids: Vec<ReceiptId> = (0..3)
        .map(|n| {
            owner_call(
                &mut two.owners,
                &format!("who is in {n}"),
                "people.read",
                &(),
            )
            .1
            .id
        })
        .collect();
    let gate = two.owners.gate();
    assert!(
        gate.durable_seq() + 3 <= gate.seq(),
        "the three reads' commits wait for the disk: {} of {}",
        gate.durable_seq(),
        gate.seq()
    );

    let turn = turns(&mut two.owners, 1).pop().expect("one turn");
    let taken: usize = turn.received.iter().map(|(_, report)| report.taken).sum();
    assert!(
        taken == 0 && turn.tick.receipts.is_empty(),
        "the turn's carry-in and tick commit nothing: {taken} taken, {:?}",
        turn.tick.receipts
    );
    let handed = turn
        .sent
        .iter()
        .find(|(to, _)| *to == b)
        .map(|(_, sent)| sent.clone());
    assert!(
        matches!(handed, Some(Ok(units)) if units > 0),
        "the turn handed the second machine units: {handed:?}"
    );

    // The first machine's folder right after the turn, before anything else writes.
    let copy = two.a.folder().join("as the turn left it");
    copy_folder(&two.a.data(), &copy);
    let Two {
        a, owners, joining, ..
    } = two;
    owners.close();
    joining.close();
    let missing = receipts_missing_from(&a, &copy, &ids);
    assert!(
        missing.is_empty(),
        "every receipt a read was answered with is on the disk once a unit left: {} of {} missing",
        missing.len(),
        ids.len()
    );
}
