//! A local delete outranks a remote redaction, but the redaction still seals derivatives (R5, ME-13).

use crate::behind::units_for_peer;
use crate::tests::{Copy, PAGE, Vault, exchange, memo_kind, page_kind, world};
use core_memory::shapes::TABLE_DOCUMENT;
use core_memory::{DeleteCause, DocumentChange, Mark, PresenceState, delete, edit_document, index, mark_of, presence, put_entity, redact};
use core_rows::memory::{EntityBody, EntityId, Source};
use core_rows::scope::{Moment, Window};
use core_rows::store::{RowKey, View};
use core_scope::{ScopeValue, Sight};

fn found(c: &Copy, words: &str) -> Vec<RowKey> {
    let scope = ScopeValue { reader: c.me.0, at: Moment(1_000), sights: vec![Sight { place: world("w1"), window: Window::ALWAYS, floor: 9 }] };
    let query = index::Query { words: Some(words.into()), limit: 20, ..index::Query::default() };
    index::search(&c.view(), &scope, &query).into_iter().map(|h| h.row).collect()
}

fn a_redaction_arrives(reversed: bool) {
    let (v, mut a, mut b) = Vault::indexed_pair();
    let source = a.write_memo(10, "s1", "the memo of alder");
    exchange(&v, &a, &mut b);

    let derived = b.write_derived(20, &memo_kind(), "d1", "a summary quoting alder", &source);
    let page = EntityId::of(&[b"page one"]);
    let batch = put_entity(&b.view(), &page_kind(), &b.cx(21), page, world("w1"), &EntityBody::new(PAGE, "a page"), &[]).expect("the page");
    b.write(21, batch);
    let change = DocumentChange { offset: 0, remove: 0, insert: "birchwords from the memo".into(), source: Source::Inferred, written_from: vec![source.clone()] };
    let batch = edit_document(&b.view(), &page_kind(), &b.cx(22), page, change).expect("the edit");
    b.write(22, batch);
    let edit = RowKey::new(TABLE_DOCUMENT, b.view().scan(&TABLE_DOCUMENT, b"").remove(0).0);
    assert_eq!(found(&b, "quoting"), vec![derived.clone()], "the summary is found on B before the redaction");
    assert_eq!(found(&b, "birchwords"), vec![core_memory::entity_key(page)], "and the page by the words of its edit");

    let batch = delete(&b.view(), &b.cx(25), &source, DeleteCause::Asked).expect("the delete on B");
    b.write(25, batch);
    assert_eq!(presence(&b.view(), &derived), Some(PresenceState::Shown), "a delete does not follow lineage");
    let batch = redact(&a.view(), &memo_kind(), &a.cx(30), &source, "[redacted]".into()).expect("the redaction");
    a.write(30, batch);
    let mut units = units_for_peer(&a.view(), &v.machines, &v.full(b.me), None);
    if reversed {
        units.reverse();
    }
    b.take_all(&v, a.me, &units);

    let mark = mark_of(&b.view(), &source);
    assert!(matches!(mark, Some(Mark::Deleted { .. })), "the stronger mark stands on B: {mark:?}");
    assert_eq!(presence(&b.view(), &derived), Some(PresenceState::Sealed), "the summary derived on B is sealed");
    assert_eq!(presence(&b.view(), &edit), Some(PresenceState::Sealed), "and the edit written on B from the redacted row");
    assert!(found(&b, "quoting").is_empty(), "the summary is found by no one on B");
    assert!(found(&b, "birchwords").is_empty(), "nor the page by the words of its sealed edit");
}

#[test]
fn a_redaction_that_arrives_where_the_row_was_deleted_seals_what_was_derived_here() {
    a_redaction_arrives(false);
    a_redaction_arrives(true);
}
