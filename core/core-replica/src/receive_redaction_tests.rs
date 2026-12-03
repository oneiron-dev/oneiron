//! A redaction made on one machine seals, on every other machine, what THAT machine derived from
//! the redacted row (R5, ME-13), and takes the derived words out of that machine's index: a summary
//! record, and an edit of an entity's document, whose words sit in the entity's entry.

use crate::behind::units_for_peer;
use crate::tests::{Copy, PAGE, Vault, memo, memo_kind, mid, page_kind, world};
use core_memory::shapes::TABLE_DOCUMENT;
use core_memory::{DeleteCause, DocumentChange, Mark, PresenceState, delete, edit_document, index, mark_of, presence, put_entity, put_record, redact};
use core_rows::memory::{EntityBody, EntityId, NewRecord, Source, record_key};
use core_rows::scope::{Moment, Window};
use core_rows::store::{RowKey, View};
use core_scope::{ScopeValue, Sight};
use std::collections::BTreeMap;

/// What a reader who sees the whole of world w1 finds on `c` for `words`.
fn found(c: &Copy, words: &str) -> Vec<RowKey> {
    let scope = ScopeValue { reader: c.me.0, at: Moment(1_000), sights: vec![Sight { place: world("w1"), window: Window::ALWAYS, floor: 9 }] };
    let query = index::Query { words: Some(words.into()), limit: 20, ..index::Query::default() };
    index::search(&c.view(), &scope, &query).into_iter().map(|h| h.row).collect()
}

/// A and B hold the record S. B derives a summary from S and writes, from S, an edit of a page's
/// document. A redacts S; B takes A's units, in the order given or the other way round. With
/// `deleted_here`, B deleted S before the redaction came: a delete does not follow lineage, so the
/// summary and the edit are still shown on B when the redaction arrives.
fn a_redaction_arrives(reversed: bool, deleted_here: bool) {
    let v = Vault::of(&["a", "b"]);
    let mut a = Copy::new("a", true, true);
    let mut b = Copy::new("b", true, true);
    let (source, batch) = memo(&a, 10, "s1", "the memo of alder");
    a.write(10, batch);
    b.take_all(&v, mid("a"), &units_for_peer(&a.view(), &v.machines, &v.full(mid("b")), None));

    let summary = NewRecord {
        place: world("w1"),
        text: "a summary quoting alder".into(),
        fields: BTreeMap::new(),
        source: Source::Inferred,
        level: 0,
        written_from: vec![source.clone()],
        origin: b"d1".to_vec(),
    };
    let (rid, batch) = put_record(&b.view(), &memo_kind(), &b.cx(20), summary).expect("the summary");
    b.write(20, batch);
    let derived = record_key(rid);
    let page = EntityId::of(&[b"page one"]);
    let batch = put_entity(&b.view(), &page_kind(), &b.cx(21), page, world("w1"), &EntityBody::new(PAGE, "a page"), &[]).expect("the page");
    b.write(21, batch);
    let change = DocumentChange { offset: 0, remove: 0, insert: "birchwords from the memo".into(), source: Source::Inferred, written_from: vec![source.clone()] };
    let batch = edit_document(&b.view(), &page_kind(), &b.cx(22), page, change).expect("the edit");
    b.write(22, batch);
    let edit = RowKey::new(TABLE_DOCUMENT, b.view().scan(&TABLE_DOCUMENT, b"").remove(0).0);
    assert_eq!(found(&b, "quoting"), vec![derived.clone()], "the summary is found on B before the redaction");
    assert_eq!(found(&b, "birchwords"), vec![core_memory::entity_key(page)], "and the page by the words of its edit");

    if deleted_here {
        let batch = delete(&b.view(), &b.cx(25), &source, DeleteCause::Asked).expect("the delete on B");
        b.write(25, batch);
        assert_eq!(presence(&b.view(), &derived), Some(PresenceState::Shown), "a delete does not follow lineage");
    }
    let batch = redact(&a.view(), &memo_kind(), &a.cx(30), &source, "[redacted]".into()).expect("the redaction");
    a.write(30, batch);
    let mut units = units_for_peer(&a.view(), &v.machines, &v.full(mid("b")), None);
    if reversed {
        units.reverse();
    }
    b.take_all(&v, mid("a"), &units);

    let mark = mark_of(&b.view(), &source);
    assert!(if deleted_here { matches!(mark, Some(Mark::Deleted { .. })) } else { matches!(mark, Some(Mark::Redacted { .. })) }, "the stronger mark stands on B: {mark:?}");
    assert_eq!(presence(&b.view(), &derived), Some(PresenceState::Sealed), "the summary derived on B is sealed");
    assert_eq!(presence(&b.view(), &edit), Some(PresenceState::Sealed), "and the edit written on B from the redacted row");
    assert!(found(&b, "quoting").is_empty(), "the summary is found by no one on B");
    assert!(found(&b, "birchwords").is_empty(), "nor the page by the words of its sealed edit");
}

#[test]
fn a_redaction_that_arrives_seals_what_was_derived_here() {
    a_redaction_arrives(false, false);
    a_redaction_arrives(true, false);
}

/// The twin: where a stronger mark stands here, the redaction mark does not land, and what was
/// derived here is sealed all the same.
#[test]
fn a_redaction_that_arrives_where_the_row_was_deleted_seals_what_was_derived_here() {
    a_redaction_arrives(false, true);
    a_redaction_arrives(true, true);
}
