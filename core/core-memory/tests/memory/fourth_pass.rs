use super::fixture::{Vault, agent, human, record_at as record, sees, whole};
use super::asked_key::arriving;
use core_memory::*;
use core_rows::scope::Moment;

#[test]
fn a_redaction_that_arrives_seals_what_was_derived_here() {
    use std::collections::BTreeSet;
    let mut v = Vault::new();
    let r = record(&mut v, &human(10), whole(), "the memo of alder", vec![], "act-10/1");
    let d = record(&mut v, &agent(11), whole(), "a summary quoting alder", vec![r.clone()], "act-11/1");
    let d2 = record(&mut v, &agent(12), whole(), "a digest quoting alder again", vec![d.clone()], "act-12/1");
    let (mk, mrow) = arriving(&r, Mark::Redacted { at: Moment(20) });
    let a = redaction_arrived(&v.view(), &mk, &mrow, MarkLanding::InBatch).unwrap();
    assert_eq!(a.sealed.iter().collect::<BTreeSet<_>>(), BTreeSet::from([&d, &d2]), "derived here is sealed by the arrival, at any depth");
    v.apply(&human(21), a.batch);
    let view = v.view();
    for k in [&d, &d2] {
        assert_eq!(presence(&view, k), Some(PresenceState::Sealed), "sealed in the commit that lands the redaction");
        assert!(read_row(&view, &sees(&[whole()]), k).is_none(), "reader opened {k:?}");
    }
}

// Guards against an erased or deleted row returning when a weaker mark replaces its mark.
#[test]
fn an_arriving_redaction_never_weakens_a_delete_or_erase_mark() {
    for erase in [false, true] {
        let mut v = Vault::new();
        let row = record(&mut v, &human(10), whole(), "the memo", vec![], "act-10/1");
        let batch = if erase {
            erase_taken(&v.view(), &human(12), &row).unwrap().1
        } else {
            delete(&v.view(), &human(12), &row, DeleteCause::Asked).unwrap()
        };
        v.apply(&human(12), batch);
        let before = mark_of(&v.view(), &row).unwrap();
        assert!(matches!(
            (&before, erase),
            (Mark::Deleted { .. }, false) | (Mark::Erased { .. }, true)
        ));
        let (key, redaction) = arriving(&row, Mark::Redacted { at: Moment(20) });
        let arrived = redaction_arrived(&v.view(), &key, &redaction, MarkLanding::InBatch).unwrap();
        v.apply(&human(21), arrived.batch);
        assert_eq!(mark_of(&v.view(), &row), Some(before));
    }
}
