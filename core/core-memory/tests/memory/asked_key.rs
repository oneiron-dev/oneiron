use super::erased_with::declared;
use super::fixture::{Vault, everyone, human, id, new_record, record, register, whole, word};
use core_base::register::Register;
use core_memory::shapes::{KIND_DELETE_MARK, KIND_ERASE_MARK, KIND_REDACTION_MARK};
use core_memory::words as w;
use core_memory::*;
use core_rows::scope::{Moment, level};
use core_rows::store::{Draft, KindDecl, Row, RowKey, Stamp, View};

pub(super) fn refuses_removal(view: &dyn View, kinds: &Register<KindDecl>, key: &RowKey) {
    let cx = human(30);
    for refusal in [
        word(delete(view, &cx, key, DeleteCause::Asked)),
        word(delete_with(view, kinds, &cx, key, DeleteCause::Asked)),
        word(erase_taken(view, &cx, key)),
        word(erase_taken_with(view, kinds, &cx, key)),
        word(erase_begin(view, &cx, key)),
    ] {
        assert_eq!(refusal, w::NO_SUCH_ROW, "{key:?}");
    }
}

#[test]
fn a_delete_of_an_erase_mark_is_refused_and_the_erased_row_stays_out() {
    let mut v = Vault::new();
    let kinds = register(declared());
    let r = record(&mut v, 10, "words that were erased", "act-1/r");
    let (_, erase) = erase_taken_with(&v.view(), &kinds, &human(20), &r).unwrap();
    v.apply(&human(20), erase);
    let mark = mark_key_of(&r);
    let before = v.view().get(&mark).unwrap();
    refuses_removal(&v.view(), &kinds, &mark);
    assert_eq!(v.view().get(&mark), Some(before));
    assert_eq!(
        word(admit_way_in(&v.view(), &r, WayIn::Arrival)),
        w::ROW_ERASED
    );
}

pub(super) fn arriving(row: &RowKey, mark: Mark) -> (RowKey, Row) {
    let (kind, when) = match &mark {
        Mark::Deleted { at, .. } => (KIND_DELETE_MARK, *at),
        Mark::Erased { at, .. } => (KIND_ERASE_MARK, *at),
        Mark::Redacted { at } => (KIND_REDACTION_MARK, *at),
    };
    let sender = Stamp {
        who: id("a"),
        when,
        basis: id("a-act"),
        machine: id("a"),
    };
    Draft::of(mark_key_of(row), kind, whole(), &mark).stamped(&sender)
}

pub(super) fn arriving_erase(side: &RowKey, at: Moment) -> (RowKey, Row) {
    let detail = EraseCase {
        reach: vec![side.clone()],
        ..Default::default()
    };
    arriving(
        side,
        Mark::Erased {
            at,
            case: side.clone(),
            stage: PresenceState::ErasedSweepOwed,
            detail: Some(detail),
            kind: None,
        },
    )
}

#[test]
fn a_mark_that_arrives_for_a_lineage_row_is_refused_and_the_derived_row_keeps_its_sources() {
    let mut v = Vault::new();
    let kinds = register(declared());
    let stated = |text: &str, from, origin: &str, level| NewRecord {
        source: Source::UserStated,
        level,
        ..new_record(whole(), text, from, origin)
    };
    let first = stated("restricted source", vec![], "act-1/s", level::RESTRICTED);
    let source = v.put(&human(10), first);
    let summary = stated("summary", vec![source.clone()], "act-2/d", level::PUBLIC);
    let row = v.put(&human(20), summary);
    let mut reader = everyone();
    reader.sights[0].floor = level::PRIVATE;
    let check = || {
        let view = v.view();
        assert!(read_row(&view, &reader, &row).is_none());
        let sources = lineage_of(&view, &row).unwrap().written_from;
        assert_eq!(sources, [source.clone()].into());
        assert!(erase_statement(&view, &source).keys().contains(&row));
    };
    check();
    let view = v.view();
    refuses_removal(&view, &kinds, &lineage_key(&row));
    check();
    let at = Moment(30);
    for side in [lineage_key(&row), mark_key_of(&source)] {
        let (key, deleted) = arriving(
            &side,
            Mark::Deleted {
                at,
                by_retention: false,
                parts: vec![],
                kind: None,
            },
        );
        let (_, erased) = arriving_erase(&side, at);
        let (_, redacted) = arriving(&side, Mark::Redacted { at });
        for landing in [MarkLanding::InBatch, MarkLanding::ByCaller] {
            for refusal in [
                word(delete_arrived_with(&view, &kinds, &key, &deleted, landing)),
                word(delete_arrived(&view, &key, &deleted, landing)),
                word(erase_arrived_with(&view, &kinds, &key, &erased, landing)),
                word(erase_arrived(&view, &key, &erased, landing)),
                word(redaction_arrived(&view, &key, &redacted, landing)),
            ] {
                assert_eq!(refusal, w::NOT_A_MARK, "{side:?}");
            }
            check();
        }
    }
}
