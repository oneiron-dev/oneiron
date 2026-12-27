//! Card T26, the cancel of a hand-over: over every order of the offer leaving, its arrival, the
//! adopt, the cancel on either machine and the arrival of the next home's answer, no moment has two
//! machines that do home work. The next home decides between "adopted" and "cancel taken"; the old
//! home serves again only on the next home's signed word, or while its offer never left.

use super::*;

/// One hand-over, frozen on A and not yet landed: every walk starts from it on two fresh copies.
struct Stage {
    t: Two,
    kinds: Vec<KindDecl>,
    handed: HandedOver,
}

fn stage() -> Stage {
    let t = two_machines();
    let kinds = kinds_here();
    let record = t.compare((&t.a, t.ma), (&t.b, t.mb), 5);
    let facts = HandOverOnCompare { kinds: &kinds, local: &[], machines: &t.machines, me: t.ma, to: t.mb, compare: &record };
    let handed = hand_over_on_compare(&t.a.snapshot(), &facts, &t.seal(), &t.ks, &t.ka, Moment(7)).expect("hand over");
    Stage { t, kinds, handed }
}

/// The second reader on card T26: a cancel by the old home's own write stands on the sealed record
/// that machine holds, never on the caller's copy of it.
#[test]
fn a_cancel_on_the_old_home_needs_the_sealed_record_it_holds() {
    let s = stage();
    let (empty, _) = new_store("a");
    assert_eq!(cancel_handover(&empty.snapshot(), &s.handed.record).unwrap_err().word, words::HANDOVER_STATE, "no record held here");
    let (a, mut awh) = new_store("a");
    apply(&mut awh, s.handed.batch.clone());
    cancel_handover(&a.snapshot(), &s.handed.record).expect("the sealed record held here, and the offer never left");
}
