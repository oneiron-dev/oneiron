//! Card T2's moves of an end in the act's life: the four cases of a stored verdict (`Counted`, or
//! `CountsForNothing`) met by a proof (`log::record_end_proof` / `log::record_proof`), plus the
//! owner's ruling's one move out of `Proved` (`log::record_no_owner_left`), one test each.

use super::*;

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

/// Case 2 of 4, stored `Counted`, proof counts for nothing: counted at the tip, the end's own
/// branch does not prove its signer's standing (card T2: the proof holds whichever branch wins).
/// The life's row `counted | prove | counts for nothing`; the row takes the proof's word and a
/// repeat writes nothing.
#[test]
fn t2_case_counted_met_by_counts_for_nothing_becomes_counts_for_nothing() {
    let w = Name::new("test.no_standing_on_its_branch");
    let (mut m, e) = an_end_stored_as(Verdict::Counted);
    let batch =
        log::record_end_proof(&m.view(), &e, true, Verdict::CountsForNothing(w.clone())).unwrap();
    m.apply(batch);
    assert_eq!(
        log::verdict(&m.view(), &e),
        Some(Verdict::CountsForNothing(w.clone()))
    );
    assert!(
        log::in_log(&m.view(), &e),
        "it stays in the log as a proposal"
    );
    assert!(
        log::record_end_proof(&m.view(), &e, true, Verdict::CountsForNothing(w))
            .unwrap()
            .is_empty()
    );
}

/// Case 3 of 4, stored `CountsForNothing`, proof proved: the end counted for nothing at the tip,
/// or a proved end that had not seen it reached it, before its own proof was made. In the other
/// arrival order it is proved first and stays proved (a proved end is not reached), so the stored
/// row follows the proof (`counts for nothing | prove | proved`), and both machines end `Proved`.
#[test]
fn t2_case_counts_for_nothing_met_by_a_proof_is_proved() {
    let reached = Name::new("test.reached_by_a_proved_end");
    let (mut m, mut n, acts) = two_machines();
    let e = acts[1].id();
    m.apply(log::record_verdict(&m.view(), &e, Verdict::Counted).unwrap());
    m.apply(log::record_reached(&m.view(), &e, reached.clone()).unwrap());
    assert_eq!(
        log::verdict(&m.view(), &e),
        Some(Verdict::CountsForNothing(reached.clone()))
    );
    m.apply(log::record_end_proof(&m.view(), &e, true, Verdict::Counted).unwrap());
    n.apply(log::record_end_proof(&n.view(), &e, true, Verdict::Counted).unwrap());
    assert!(
        log::record_reached(&n.view(), &e, reached)
            .unwrap()
            .is_empty()
    );
    for v in [m.view(), n.view()] {
        assert_eq!(log::verdict(&v, &e), Some(Verdict::Proved));
        assert!(
            log::record_end_proof(&v, &e, true, Verdict::Counted)
                .unwrap()
                .is_empty()
        );
    }
}

/// Case 4 of 4, stored `CountsForNothing` with one word, proof counts for nothing with another:
/// the state stays, so the life makes no move; the row takes the latest fold's word, and the same
/// word again writes nothing.
#[test]
fn t2_case_counts_for_nothing_met_by_another_word_takes_latest_word() {
    let a = Name::new("test.no_standing_at_the_tip");
    let b = Name::new("test.no_standing_on_its_branch");
    let (mut m, e) = an_end_stored_as(Verdict::CountsForNothing(a));
    let batch =
        log::record_end_proof(&m.view(), &e, true, Verdict::CountsForNothing(b.clone())).unwrap();
    m.apply(batch);
    assert_eq!(
        log::verdict(&m.view(), &e),
        Some(Verdict::CountsForNothing(b.clone()))
    );
    assert!(
        log::record_end_proof(&m.view(), &e, true, Verdict::CountsForNothing(b))
            .unwrap()
            .is_empty()
    );
}

/// The owner's ruling (two Owners never leave a vault without an Owner):
/// `log::record_no_owner_left` is the one move out of `Proved`, moving a proved end to
/// `CountsForNothing` in both arrival orders while leaving the other proved end intact and writing
/// nothing on refold.
#[test]
fn t2_record_no_owner_left_moves_proved_to_counts_for_nothing() {
    const NO_OWNER_LEFT: Name = Name::new("test.no_owner_left");
    let out_of_proved: Vec<_> = ACT_LIFE
        .rows
        .iter()
        .filter(|r| r.from == ActState::Proved)
        .collect();
    assert_eq!(out_of_proved.len(), 1);
    assert_eq!(out_of_proved[0].by, ActMove::NoOwnerLeft);
    assert_eq!(out_of_proved[0].to, ActState::CountsForNothing);

    // Arrived first: proved at the tip, then voided by the fold that meets the other end.
    let (mut m, mut n, acts) = two_machines();
    let (e1, e3) = (acts[1].id(), acts[3].id());
    m.apply(log::record_end_proof(&m.view(), &e3, true, Verdict::Counted).unwrap());
    assert_eq!(log::verdict(&m.view(), &e3), Some(Verdict::Proved));
    m.apply(log::record_end_proof(&m.view(), &e1, true, Verdict::Counted).unwrap());
    m.apply(log::record_no_owner_left(&m.view(), &e3, NO_OWNER_LEFT).unwrap());

    // Arrived second: the fold voids it at once, before any proof was stored.
    n.apply(log::record_end_proof(&n.view(), &e1, true, Verdict::Counted).unwrap());
    n.apply(log::record_no_owner_left(&n.view(), &e3, NO_OWNER_LEFT).unwrap());

    for v in [m.view(), n.view()] {
        assert_eq!(
            log::verdict(&v, &e3),
            Some(Verdict::CountsForNothing(NO_OWNER_LEFT))
        );
        assert_eq!(
            log::verdict(&v, &e1),
            Some(Verdict::Proved),
            "the other end holds"
        );
        assert!(
            log::in_log(&v, &e3),
            "the voided end stays in the log as a proposal"
        );
        assert!(
            log::record_no_owner_left(&v, &e3, NO_OWNER_LEFT)
                .unwrap()
                .is_empty(),
            "a refold writes nothing more"
        );
        assert!(
            log::record_end_proof(&v, &e3, true, Verdict::CountsForNothing(NO_OWNER_LEFT))
                .unwrap()
                .is_empty()
        );
    }
}
