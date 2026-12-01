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

/// Card T2, "an end that counts is proved" (the second reader's HIGH on `life.rs`, Counted has no move to Proved):
/// an end stored as `Counted` and proved after an arrival or a refold moves to `Proved`; proved first, a refold's
/// `Counted` leaves it `Proved`. No row goes from `Proved` to `Counted`, and a kind that ends no standing is not proved.
#[test]
fn t2_an_end_first_counted_is_proved_in_either_arrival_order_and_never_goes_back_to_counted() {
    let ends = true;
    // Counted first (at the tip, on one branch), then proved after an arrival.
    let (mut m, mut n, acts) = two_machines();
    let e1 = acts[1].id();
    assert!(log::in_log(&m.view(), &e1) && log::in_log(&n.view(), &e1));
    m.apply(log::record_verdict(&m.view(), &e1, Verdict::Counted).unwrap());
    m.apply(log::record_end_proof(&m.view(), &e1, ends, Verdict::Counted).unwrap());
    assert_eq!(log::verdict(&m.view(), &e1), Some(Verdict::Proved), "a counted end is proved");
    assert!(log::record_end_proof(&m.view(), &e1, ends, Verdict::Counted).unwrap().is_empty(), "a retry writes nothing");
    // Proved first, then a refold or a concurrent append counts it.
    n.apply(log::record_end_proof(&n.view(), &e1, ends, Verdict::Counted).unwrap());
    assert!(log::record_verdict(&n.view(), &e1, Verdict::Counted).unwrap().is_empty());
    assert_eq!(log::verdict(&n.view(), &e1), Some(Verdict::Proved), "the same verdict in both arrival orders");
    // Never back to Counted, by any move: no row of the table goes there.
    assert!(!ACT_LIFE.rows.iter().any(|r| r.from == ActState::Proved && r.to == ActState::Counted));
    // The guard: an act whose kind ends no standing is not proved, and its verdict stays.
    let u = acts[0].id();
    m.apply(log::record_verdict(&m.view(), &u, Verdict::Counted).unwrap());
    let refused = log::record_end_proof(&m.view(), &u, false, Verdict::Counted).unwrap_err();
    assert_eq!(refused.word, words::NOT_AN_END);
    assert_eq!(log::verdict(&m.view(), &u), Some(Verdict::Counted));
}

/// The owner's ruling (two Owners never leave a vault without an Owner) and the Gate's fold of it: the later of two
/// proved ends that would leave no Owner counts for nothing even when it arrived first and was stored `Proved`. The
/// stored row then says what the fold says, in both arrival orders.
#[test]
fn the_later_of_two_proved_ends_that_would_leave_no_owner_counts_for_nothing_in_both_arrival_orders() {
    let ends = true;
    // Arrived first: proved at the tip, then voided by the fold that meets the other end.
    let (mut m, mut n, acts) = two_machines();
    let (e1, e3) = (acts[1].id(), acts[3].id());
    m.apply(log::record_end_proof(&m.view(), &e3, ends, Verdict::Counted).unwrap());
    m.apply(log::record_end_proof(&m.view(), &e1, ends, Verdict::Counted).unwrap());
    m.apply(log::record_no_owner_left(&m.view(), &e3, NO_OWNER_LEFT).unwrap());
    // Arrived second: the fold voids it at once, before any proof was stored.
    n.apply(log::record_end_proof(&n.view(), &e1, ends, Verdict::Counted).unwrap());
    n.apply(log::record_no_owner_left(&n.view(), &e3, NO_OWNER_LEFT).unwrap());
    for v in [m.view(), n.view()] {
        assert_eq!(log::verdict(&v, &e3), Some(Verdict::CountsForNothing(NO_OWNER_LEFT)));
        assert_eq!(log::verdict(&v, &e1), Some(Verdict::Proved), "the other end holds");
        assert!(log::in_log(&v, &e3), "the voided end stays in the log as a proposal");
        assert!(log::record_no_owner_left(&v, &e3, NO_OWNER_LEFT).unwrap().is_empty(), "a refold writes nothing more");
        assert!(log::record_end_proof(&v, &e3, ends, Verdict::CountsForNothing(NO_OWNER_LEFT)).unwrap().is_empty());
    }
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

/// Case 2 of 4, stored `Counted`, proof counts for nothing: counted at the tip, the end's own branch does not prove its
/// signer's standing (card T2: the proof holds whichever branch wins). The life's row `counted | prove | counts for
/// nothing`; the row takes the proof's word, and the fold no longer meets "no move".
#[test]
fn t2_case_counted_met_by_a_proof_that_counts_for_nothing_counts_for_nothing() {
    let w = Name::new("test.no_standing_on_its_branch");
    let (mut m, e) = an_end_stored_as(Verdict::Counted);
    m.apply(log::record_end_proof(&m.view(), &e, true, Verdict::CountsForNothing(w.clone())).unwrap());
    assert_eq!(log::verdict(&m.view(), &e), Some(Verdict::CountsForNothing(w.clone())));
    assert!(log::in_log(&m.view(), &e), "it stays in the log as a proposal");
    assert!(log::record_end_proof(&m.view(), &e, true, Verdict::CountsForNothing(w)).unwrap().is_empty());
}

/// Case 3 of 4, stored counting for nothing, proof proved: the end counted for nothing at the tip, or a proved end that
/// had not seen it reached it, before its own proof was made. In the other arrival order it is proved first and stays
/// proved (a proved end is not reached), so the stored row follows the proof: the life's row `counts for nothing |
/// prove | proved`. Both machines end `Proved`.
#[test]
fn t2_case_counting_for_nothing_met_by_a_proof_is_proved_in_both_arrival_orders() {
    let reached = Name::new("test.reached_by_a_proved_end");
    let (mut m, mut n, acts) = two_machines();
    let e = acts[1].id();
    m.apply(log::record_verdict(&m.view(), &e, Verdict::Counted).unwrap());
    m.apply(log::record_reached(&m.view(), &e, reached.clone()).unwrap());
    assert_eq!(log::verdict(&m.view(), &e), Some(Verdict::CountsForNothing(reached.clone())));
    m.apply(log::record_end_proof(&m.view(), &e, true, Verdict::Counted).unwrap());
    n.apply(log::record_end_proof(&n.view(), &e, true, Verdict::Counted).unwrap());
    assert!(log::record_reached(&n.view(), &e, reached).unwrap().is_empty());
    for v in [m.view(), n.view()] {
        assert_eq!(log::verdict(&v, &e), Some(Verdict::Proved));
    }
}

/// Case 4 of 4, stored counting for nothing with one word, proof counts for nothing with another: the state stays, so
/// the life makes no move (as `record_verdict` skips one); the row takes the latest fold's word, which the fold of the
/// whole log answers the same on every machine. The same word again writes nothing.
#[test]
fn t2_case_counting_for_nothing_met_by_a_proof_that_counts_for_nothing_takes_the_proofs_word() {
    let (a, b) = (Name::new("test.no_standing_at_the_tip"), Name::new("test.no_standing_on_its_branch"));
    let (mut m, e) = an_end_stored_as(Verdict::CountsForNothing(a));
    m.apply(log::record_end_proof(&m.view(), &e, true, Verdict::CountsForNothing(b.clone())).unwrap());
    assert_eq!(log::verdict(&m.view(), &e), Some(Verdict::CountsForNothing(b.clone())));
    assert!(log::record_end_proof(&m.view(), &e, true, Verdict::CountsForNothing(b)).unwrap().is_empty());
}
