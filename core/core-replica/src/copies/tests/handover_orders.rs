use super::*;

#[test]
fn a_cancel_on_the_old_home_needs_the_sealed_record_it_holds() {
    let t = two_machines();
    let record = t.compare((&t.a, t.ma), (&t.b, t.mb), 5);
    let facts = HandOverOnCompare {
        kinds: &kinds_here(),
        local: &[],
        machines: &t.machines,
        me: t.ma,
        to: t.mb,
        compare: &record,
    };
    let handed =
        hand_over_on_compare(&t.a.snapshot(), &facts, &t.seal(), &t.ks, &t.ka, Moment(7)).unwrap();
    let (empty, _) = new_store("a");
    assert_eq!(
        cancel_handover(&empty.snapshot(), &handed.record)
            .unwrap_err()
            .word,
        words::HANDOVER_STATE,
        "no record held here"
    );
    let (a, mut awh) = new_store("a");
    apply(&mut awh, handed.batch.clone());
    cancel_handover(&a.snapshot(), &handed.record)
        .expect("the sealed record held here, and the offer never left");
}
