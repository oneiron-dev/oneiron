use super::*;
use Verdict::{Counted, CountsForNothing, Proved};

const REACHED: Name = Name::new("test.reached");
const REFUSED: Name = Name::new("test.refused");
const NO_OWNER: Name = Name::new("test.no_owner_left");

fn copy(chain: &Chain, acts: &[SignedAct]) -> Machine {
    let mut m = Machine::rooted(chain);
    for act in acts {
        m.receive(act).unwrap();
    }
    m
}

#[test]
fn an_ends_own_branch_settles_its_verdict_and_replay_is_empty() {
    let (chain, acts) = a_log_with_ends();
    let end = acts[1].id();
    let refused = CountsForNothing(REFUSED);
    let lost = CountsForNothing(REACHED);
    for (stored, proof, expected) in [
        (Counted, Counted, Proved),
        (Counted, refused.clone(), refused.clone()),
        (lost.clone(), Counted, Proved),
        (lost, refused.clone(), refused),
    ] {
        let mut m = copy(&chain, &acts);
        m.apply(log::record_verdict(&m.view(), &end, stored.clone()).unwrap());
        assert_eq!(log::verdict(&m.view(), &end), Some(stored));
        let prove = |m: &Machine, is_end| log::record_end_proof(&m.view(), &end, is_end, proof.clone());
        assert_eq!(prove(&m, false).unwrap_err().word, words::NOT_AN_END);
        m.apply(prove(&m, true).unwrap());
        assert_eq!(log::verdict(&m.view(), &end), Some(expected));
        assert!(log::in_log(&m.view(), &end));
        assert!(prove(&m, true).unwrap().is_empty());
    }
}

fn prove(m: &mut Machine, end: ActId) {
    m.apply(log::record_end_proof(&m.view(), &end, true, Counted).unwrap());
    assert_eq!(log::verdict(&m.view(), &end), Some(Proved));
}

#[test]
fn a_proved_end_stands_whether_it_was_reached_before_or_after_its_proof() {
    let (chain, acts) = a_log_with_ends();
    let end = acts[1].id();
    for reached_first in [true, false] {
        let mut m = copy(&chain, &acts);
        if reached_first {
            m.apply(log::record_verdict(&m.view(), &end, Counted).unwrap());
            m.apply(log::record_reached(&m.view(), &end, REACHED).unwrap());
            assert_eq!(log::verdict(&m.view(), &end), Some(CountsForNothing(REACHED)));
        }
        prove(&mut m, end);
        let view = m.view();
        assert!(log::record_reached(&view, &end, REACHED).unwrap().is_empty());
        assert!(log::record_end_proof(&view, &end, true, Counted).unwrap().is_empty());
        assert!(log::record_verdict(&view, &end, Counted).unwrap().is_empty());
    }
}

#[test]
fn t2_record_no_owner_left_moves_proved_to_counts_for_nothing() {
    let exits: Vec<_> = ACT_LIFE.rows.iter()
        .filter(|r| r.from == ActState::Proved)
        .map(|r| (r.by, r.to))
        .collect();
    assert_eq!(exits, [(ActMove::NoOwnerLeft, ActState::CountsForNothing)]);
    let (chain, acts) = a_log_with_ends();
    let (winner, loser) = (acts[1].id(), acts[3].id());
    for loser_first in [true, false] {
        let mut m = copy(&chain, &acts);
        if loser_first {
            prove(&mut m, loser);
        }
        prove(&mut m, winner);
        m.apply(log::record_no_owner_left(&m.view(), &loser, NO_OWNER).unwrap());
        let view = m.view();
        let void = CountsForNothing(NO_OWNER);
        assert_eq!(log::verdict(&view, &loser), Some(void.clone()));
        assert_eq!(log::verdict(&view, &winner), Some(Proved));
        assert!(log::in_log(&view, &loser));
        assert!(log::record_no_owner_left(&view, &loser, NO_OWNER).unwrap().is_empty());
        assert!(log::record_end_proof(&view, &loser, true, void).unwrap().is_empty());
    }
}
