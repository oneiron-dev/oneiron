//! Card T2's moves of an end in the act's life: `Counted -> Proved` for an end in both arrival orders, and the owner's
//! ruling's one move out of `Proved`.

use super::*;

const LAST_OWNER: Name = Name::new("grant.last_owner");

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
    let ends = Some(&KIND_KEY_REMOVED);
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
    // Never back to Counted, by any move.
    for by in [ActMove::Fold, ActMove::Refold, ActMove::Prove, ActMove::ProvedEndArrives, ActMove::NoOwnerLeft] {
        assert!(ACT_LIFE.go(ActState::Proved, by, ActState::Counted).is_err(), "{by:?}");
    }
    // The guard: an act whose kind ends no standing is not proved, and its verdict stays.
    let u = acts[0].id();
    m.apply(log::record_verdict(&m.view(), &u, Verdict::Counted).unwrap());
    let refused = log::record_end_proof(&m.view(), &u, None, Verdict::Counted).unwrap_err();
    assert_eq!(refused.word, words::NOT_AN_END);
    assert_eq!(log::verdict(&m.view(), &u), Some(Verdict::Counted));
}

/// The owner's ruling (two Owners never leave a vault without an Owner) and the Gate's fold of it: the later of two
/// proved ends that would leave no Owner counts for nothing even when it arrived first and was stored `Proved`. The
/// stored row then says what the fold says, in both arrival orders.
#[test]
fn the_later_of_two_proved_ends_that_would_leave_no_owner_counts_for_nothing_in_both_arrival_orders() {
    let ends = Some(&KIND_KEY_REMOVED);
    // Arrived first: proved at the tip, then voided by the fold that meets the other end.
    let (mut m, mut n, acts) = two_machines();
    let (e1, e3) = (acts[1].id(), acts[3].id());
    m.apply(log::record_end_proof(&m.view(), &e3, ends, Verdict::Counted).unwrap());
    m.apply(log::record_end_proof(&m.view(), &e1, ends, Verdict::Counted).unwrap());
    m.apply(log::record_no_owner_left(&m.view(), &e3, LAST_OWNER).unwrap());
    // Arrived second: the fold voids it at once, before any proof was stored.
    n.apply(log::record_end_proof(&n.view(), &e1, ends, Verdict::Counted).unwrap());
    n.apply(log::record_no_owner_left(&n.view(), &e3, LAST_OWNER).unwrap());
    for v in [m.view(), n.view()] {
        assert_eq!(log::verdict(&v, &e3), Some(Verdict::CountsForNothing(LAST_OWNER)));
        assert_eq!(log::verdict(&v, &e1), Some(Verdict::Proved), "the other end holds");
        assert!(log::in_log(&v, &e3), "the voided end stays in the log as a proposal");
        assert!(log::record_no_owner_left(&v, &e3, LAST_OWNER).unwrap().is_empty(), "a refold writes nothing more");
        assert!(log::record_end_proof(&v, &e3, ends, Verdict::CountsForNothing(LAST_OWNER)).unwrap().is_empty());
    }
}
