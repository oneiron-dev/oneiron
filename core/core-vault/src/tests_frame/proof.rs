//! Card T2's moves of an end in the act's life: `Counted -> Proved` for an end in both arrival orders, and the owner's
//! ruling's one move out of `Proved`; and the four cases of a stored verdict (counted, or counting for nothing) met by a
//! proof (proved, or counting for nothing), one test each (`log::record_proof`).

use super::*;

/// A word of the test's own for the owner's ruling (the Gate's fold passes Grant's word; any word is taken).
const NO_OWNER_LEFT: Name = Name::new("test.no_owner_left");

/// Two machines that hold the same log of ends (one fixture, so the same ids).
fn two_machines() -> (Machine, Machine, [SignedAct; 4]) {
    let (chain, acts, _) = a_log_with_ends();
    let one = || {
        let mut m = Machine::new();
        m.apply(chain.rooting_batch(&m.view()).unwrap());
        for a in &acts {
            m.receive(a).unwrap();
        }
        m
    };
    (one(), one(), acts)
}

/// One end of the fixture, framed on machine `m` and stored with the verdict `stored` by the fold.
fn an_end_stored_as(stored: Verdict) -> (Machine, ActId) {
    let (mut m, _, acts) = two_machines();
    let e = acts[1].id();
    m.apply(log::record_verdict(&m.view(), &e, stored.clone()).unwrap());
    assert_eq!(log::verdict(&m.view(), &e), Some(stored));
    (m, e)
}

/// Case 1 of 4, stored `Counted`, proof proved: card T2, "an end that counts is proved". The life's row
/// `counted | prove | proved`; a second proof writes nothing.
#[test]
fn t2_case_counted_met_by_a_proof_is_proved() {
    let (mut m, e) = an_end_stored_as(Verdict::Counted);
    m.apply(log::record_end_proof(&m.view(), &e, true, Verdict::Counted).unwrap());
    assert_eq!(log::verdict(&m.view(), &e), Some(Verdict::Proved));
    assert!(log::record_end_proof(&m.view(), &e, true, Verdict::Counted).unwrap().is_empty());
}
