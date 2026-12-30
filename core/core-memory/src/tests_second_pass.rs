//! Tests of the second pass that need what is private to the crate: the reading of ME-7 that is
//! not built (TRIAL[memory-9]), reached through the one switch's parameter.

use crate::lineage::{DerivedOnErase, Reach, erase_statement_by};
use crate::moves::erase_begin_by;
use crate::shapes::{KIND_RECORD, Source, WriteContext, Writer, WriterClass, record_key};
use crate::{NewRecord, kinds, presence, purge, put_record, read_row};
use crate::life::PresenceState;
use core_base::fingerprint::{Id, Purpose};
use core_rows::scope::{Moment, Place, Window};
use core_scope::{ScopeValue, Sight};
use core_rows::store::{Batch, Change, RowKey, Stamp, View};
use core_store::{Store, WriteHandle};

const P: Purpose = Purpose::new("test.memory.inside");

fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}
fn cx(at: u64, class: WriterClass) -> WriteContext {
    WriteContext { writer: Writer { id: id("w"), class }, at: Moment(at) }
}
fn apply(handle: &mut WriteHandle, at: u64, batch: Batch) {
    let stamp = Stamp { who: id("w"), when: Moment(at), basis: id("act"), machine: id("m") };
    handle.apply(Change::from_batch(batch, &stamp)).expect("the batch applies");
}
fn put(store: &Store, handle: &mut WriteHandle, at: u64, text: &str, from: Vec<RowKey>, origin: &str) -> RowKey {
    let kind = kinds().into_iter().find(|k| k.name == KIND_RECORD).expect("Memory's record kind");
    let new = NewRecord {
        place: Place::whole_world(id("world")),
        text: text.into(),
        fields: Default::default(),
        source: Source::Observed,
        level: 0,
        written_from: from,
        origin: origin.as_bytes().to_vec(),
        occurred: None,
    };
    let class = if at == 10 { WriterClass::Human } else { WriterClass::Agent };
    let (rid, batch) = put_record(&store.snapshot(), &kind, &cx(at, class), new).expect("the record is put");
    apply(handle, at, batch);
    record_key(rid)
}

#[test]
fn memory_9_the_other_reading_a_row_derived_before_the_erase_keeps_what_it_had() {
    let (store, mut handle) = Store::open_in_memory();
    let r = put(&store, &mut handle, 10, "the source", vec![], "act-10/1");
    let d = put(&store, &mut handle, 11, "a summary of it", vec![r.clone()], "act-11/1");
    let statement = erase_statement_by(&store.snapshot(), &r, DerivedOnErase::KeepsWhatItHad);
    assert!(statement.reach.iter().all(|x| x.why == Reach::Asked || x.key != d), "the derived row is not in the reach");
    let (_, begin) = erase_begin_by(&store.snapshot(), &cx(20, WriterClass::Human), &r, DerivedOnErase::KeepsWhatItHad).unwrap();
    apply(&mut handle, 20, begin);
    let purged = purge(&store.snapshot(), &cx(21, WriterClass::Human), &r).unwrap();
    apply(&mut handle, 21, purged);
    let view = store.snapshot();
    assert!(view.get(&r).is_none(), "the source is gone");
    assert_eq!(presence(&view, &d), Some(PresenceState::Shown), "the derived row stays");
    let reader = ScopeValue {
        reader: id("reader"),
        at: Moment(1000),
        sights: vec![Sight { place: Place::whole_world(id("world")), window: Window::ALWAYS, floor: 9 }],
    };
    assert!(read_row(&view, &reader, &d).is_some(), "read by the source's marks it copied at its write");
    // A row born after the erase is sealed under either reading (ME-7, first half).
    let late = put(&store, &mut handle, 30, "born after", vec![r.clone()], "act-30/1");
    assert_eq!(presence(&store.snapshot(), &late), Some(PresenceState::Sealed));
}

#[test]
fn redact_entity_fields_and_doc_edit_updates_index_and_seals_derived() {
    use crate::shapes::KIND_DOCUMENT_EDIT;
    use crate::{
        Body, DocumentEdit, EntityBody, Mark, NewEntity, SealCause, TABLE_ENTITY, document_rows,
        document_text, entity_key, lineage_of, mark_of, plain_search, put_entity_with_document,
        redact,
    };
    use core_base::register::Name;
    use core_rows::memory::Query;
    use core_rows::store::{DocumentForm, KindDecl, Shape};

    let (store, mut handle) = Store::open_in_memory();
    let mut page = KindDecl::new(
        Name::new("test.page"),
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    );
    page.indexed.words = true;
    page.indexed.vector = true;
    let place = Place::whole_world(id("world"));
    let note = NewEntity {
        origin: b"act-1/1".to_vec(),
        place,
        label: "heron".into(),
        fields: [("habitat".into(), "marsh".into())].into(),
        level: 0,
        document: Some("nesting".into()),
        source: Source::UserStated,
        written_from: vec![],
    };
    let (entity, batch) = put_entity_with_document(
        &store.snapshot(),
        &|_| true,
        &page,
        &cx(1, WriterClass::Human),
        note,
    )
    .unwrap();
    apply(&mut handle, 1, batch);
    let key = entity_key(entity);
    let (edit, _) = document_rows(&store.snapshot(), entity).pop().unwrap();
    let edit_kind = kinds()
        .into_iter()
        .find(|k| k.name == KIND_DOCUMENT_EDIT)
        .unwrap();
    let summary = put(
        &store,
        &mut handle,
        2,
        "summary",
        vec![key.clone()],
        "act-2",
    );
    let quote = put(&store, &mut handle, 3, "quote", vec![edit.clone()], "act-3");
    let reader = ScopeValue {
        reader: id("reader"),
        at: Moment(100),
        sights: vec![Sight {
            place,
            window: Window::ALWAYS,
            floor: 0,
        }],
    };
    let found = |word: &str| {
        let query = Query {
            words: Some(word.into()),
            limit: 10,
            ..Query::default()
        };
        plain_search(&store.snapshot(), &reader, &query)
            .iter()
            .any(|f| f.hit.row == key)
    };
    assert!(found("heron") && found("marsh") && found("nesting"));
    for (at, kind, source, replacement, derived) in [
        (4, &page, &key, "bird", &summary),
        (5, &edit_kind, &edit, "flying", &quote),
    ] {
        let batch = redact(
            &store.snapshot(),
            kind,
            &cx(at, WriterClass::Human),
            source,
            replacement.into(),
        )
        .unwrap();
        apply(&mut handle, at, batch);
        let view = store.snapshot();
        assert_eq!(
            mark_of(&view, source),
            Some(Mark::Redacted { at: Moment(at) })
        );
        assert_eq!(presence(&view, derived), Some(PresenceState::Sealed));
        assert_eq!(
            lineage_of(&view, derived).unwrap().sealed,
            Some(SealCause::SourceRedacted)
        );
        assert!(found(replacement));
        if source == &key {
            let body = view.get(&key).unwrap().body::<EntityBody>().unwrap();
            assert_eq!(body.label, replacement);
            assert_eq!(body.fields["habitat"], replacement);
            assert!(!found("heron") && !found("marsh") && found("nesting"));
            assert_eq!(presence(&view, &quote), Some(PresenceState::Shown));
        } else {
            assert_eq!(
                view.get(&edit)
                    .unwrap()
                    .body::<DocumentEdit>()
                    .unwrap()
                    .insert,
                replacement
            );
            assert_eq!(document_text(&view, entity), replacement);
            assert!(!found("nesting") && found("bird"));
        }
    }
}

#[test]
fn lineage_reverse_index_and_out_of_order_source_resolution() {
    use crate::lineage::LINEAGE_BY_SOURCE;
    use crate::{SourceMark, derived_from, lineage_of, record_id};
    use std::collections::BTreeSet;

    let (store, mut handle) = Store::open_in_memory();
    let source = record_key(record_id(&KIND_RECORD, b"act-10"));
    let first = put(&store, &mut handle, 1, "one", vec![source.clone()], "act-1");
    let before = store.snapshot();
    let sources = BTreeSet::from([source.clone()]);
    assert_eq!(derived_from(&before, &sources), [first.clone()]);
    let place = Place::whole_world(id("world"));
    let mut reader = ScopeValue {
        reader: id("reader"),
        at: Moment(100),
        sights: vec![Sight {
            place,
            window: Window::ALWAYS,
            floor: 0,
        }],
    };
    assert_eq!(
        lineage_of(&before, &first).unwrap().sources[&source],
        SourceMark::Unknown
    );
    assert!(read_row(&before, &reader, &first).is_none());

    // Both an existing edge and a subsequent commit must be filed, but not an unrelated one.
    handle.keep_index(LINEAGE_BY_SOURCE);
    let second = put(&store, &mut handle, 2, "two", vec![source.clone()], "act-2");
    let other = put(&store, &mut handle, 3, "other", vec![], "act-3");
    let sibling = put(
        &store,
        &mut handle,
        4,
        "different",
        vec![other.clone()],
        "act-4",
    );
    let indexed = store.snapshot();
    let hits = indexed
        .indexed(&LINEAGE_BY_SOURCE, &crate::shapes::key_bytes(&source))
        .unwrap();
    assert_eq!(hits.len(), 2);
    let expected = BTreeSet::from([first, second]);
    assert_eq!(
        derived_from(&indexed, &sources)
            .into_iter()
            .collect::<BTreeSet<_>>(),
        expected
    );
    assert_eq!(
        put(
            &store,
            &mut handle,
            10,
            "arrived",
            vec![other.clone()],
            "act-10"
        ),
        source
    );
    let after = store.snapshot();
    // The waiting rows couldn't have copied the late source's own lineage.
    let descendants = derived_from(&after, &BTreeSet::from([other.clone()]));
    assert_eq!(
        descendants.into_iter().collect::<BTreeSet<_>>(),
        expected
            .iter()
            .cloned()
            .chain([source.clone(), sibling])
            .collect()
    );
    for key in &expected {
        assert!(
            lineage_of(&after, key)
                .unwrap()
                .sources
                .contains_key(&other)
        );
        assert_eq!(
            lineage_of(&after, key).unwrap().sources[&source],
            SourceMark::Seen {
                place,
                written: Moment(10),
                level: 0,
            }
        );
        assert!(read_row(&after, &reader, key).is_some());
    }
    reader.sights[0].window.until = Some(Moment(9));
    for key in expected {
        assert!(
            read_row(&after, &reader, &key).is_none(),
            "the late source's window still applies"
        );
    }
}
