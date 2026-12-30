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


#[test]
fn resolve_waiting_handles_multi_source_late_arrival_in_both_key_orders_and_updates_search_index() {
    use crate::lineage::{LINEAGE_BY_SOURCE, Lineage, lineage_draft};
    use crate::{RecordBody, SourceMark, index_arrived, lineage_of, plain_search, record_id};
    use core_base::register::{Name, RegisterBuilder};
    use core_rows::memory::Query;
    use core_rows::scope::Axis;
    use std::collections::{BTreeMap, BTreeSet};

    let record_kind = kinds()
        .into_iter()
        .find(|k| k.name == KIND_RECORD)
        .expect("memory.record kind");
    let mut reg_builder = RegisterBuilder::new("kind");
    reg_builder
        .declare(&Name::new("memory"), record_kind.name.clone(), record_kind.clone())
        .expect("declare memory.record");
    let kind_reg = reg_builder.close();

    let world = id("world-multi");
    let place_a = Place {
        world,
        facet: Axis::One(id("facet-a")),
        relationship: Axis::Whole,
        project: Axis::Whole,
    };
    let place_b = Place {
        world,
        facet: Axis::One(id("facet-b")),
        relationship: Axis::Whole,
        project: Axis::Whole,
    };
    let place_d = Place::whole_world(world);

    let put_at = |store: &Store,
                  handle: &mut WriteHandle,
                  at: u64,
                  place: Place,
                  level: u8,
                  text: &str,
                  from: Vec<RowKey>,
                  origin: &str| {
        let new = NewRecord {
            place,
            text: text.into(),
            fields: Default::default(),
            source: Source::Observed,
            level,
            written_from: from,
            origin: origin.as_bytes().to_vec(),
            occurred: None,
        };
        let (_, batch) =
            put_record(&store.snapshot(), &record_kind, &cx(at, WriterClass::Human), new)
                .expect("put_record");
        apply(handle, at, batch);
        record_key(record_id(&KIND_RECORD, origin.as_bytes()))
    };

    let search_hits = |view: &dyn View, scope: &ScopeValue, word: &str, target: &RowKey| {
        let q = Query {
            words: Some(word.into()),
            limit: 20,
            ..Query::default()
        };
        let idx_hit = crate::index::search(view, scope, &q)
            .iter()
            .any(|h| &h.row == target);
        let plain_hit = plain_search(view, scope, &q)
            .iter()
            .any(|f| &f.hit.row == target);
        assert_eq!(
            idx_hit, plain_hit,
            "index::search and plain_search must agree for {word}"
        );
        idx_hit
    };

    let authorized = ScopeValue {
        reader: id("reader-auth"),
        at: Moment(1000),
        sights: vec![Sight {
            place: place_d,
            window: Window::ALWAYS,
            floor: 9,
        }],
    };
    let no_a_scope = ScopeValue {
        reader: id("reader-no-a"),
        at: Moment(1000),
        sights: vec![Sight {
            place: place_b,
            window: Window::ALWAYS,
            floor: 9,
        }],
    };
    let low_floor_scope = ScopeValue {
        reader: id("reader-low-floor"),
        at: Moment(1000),
        sights: vec![Sight {
            place: place_d,
            window: Window::ALWAYS,
            floor: 0,
        }],
    };
    let early_window_scope = ScopeValue {
        reader: id("reader-early"),
        at: Moment(1000),
        sights: vec![Sight {
            place: place_d,
            window: Window {
                from: None,
                until: Some(Moment(15)),
            },
            floor: 9,
        }],
    };

    // Sort two deterministic origins so we explicitly exercise BOTH A < B and B < A.
    let (o1, o2) = ("multi-src-1", "multi-src-2");
    let k1 = record_key(record_id(&KIND_RECORD, o1.as_bytes()));
    let k2 = record_key(record_id(&KIND_RECORD, o2.as_bytes()));
    let (lo_origin, hi_origin) = if k1 < k2 { (o1, o2) } else { (o2, o1) };

    for (want_a_lt_b, a_origin, b_origin) in [
        (true, lo_origin, hi_origin),
        (false, hi_origin, lo_origin),
    ] {
        let (store, mut handle) = Store::open_in_memory();
        handle.keep_index(LINEAGE_BY_SOURCE);

        let a_key = record_key(record_id(&KIND_RECORD, a_origin.as_bytes()));
        let b_key = record_key(record_id(&KIND_RECORD, b_origin.as_bytes()));
        if want_a_lt_b {
            assert!(a_key < b_key, "first pass must test A < B");
        } else {
            assert!(b_key < a_key, "second pass must test B < A");
        }

        // D is written while BOTH A and B are missing.
        let d_key = put_at(
            &store,
            &mut handle,
            1,
            place_d,
            0,
            "quartzite summary",
            vec![a_key.clone(), b_key.clone()],
            "multi-derived-d",
        );
        let v0 = store.snapshot();
        assert!(read_row(&v0, &authorized, &d_key).is_none());
        assert!(!search_hits(&v0, &authorized, "quartzite", &d_key));

        // A arrives first; B is still missing so D must remain hidden in both read and search.
        assert_eq!(
            put_at(&store, &mut handle, 10, place_a, 1, "source alpha", vec![], a_origin),
            a_key
        );
        let v1 = store.snapshot();
        assert!(read_row(&v1, &authorized, &d_key).is_none());
        assert!(!search_hits(&v1, &authorized, "quartzite", &d_key));

        // B arrives derived from A (B's lineage holds A as Seen).
        assert_eq!(
            put_at(
                &store,
                &mut handle,
                20,
                place_b,
                2,
                "source beta",
                vec![a_key.clone()],
                b_origin
            ),
            b_key
        );
        let v2 = store.snapshot();
        let lin = lineage_of(&v2, &d_key).expect("D has lineage");
        assert_eq!(
            lin.sources.get(&a_key),
            Some(&SourceMark::Seen {
                place: place_a,
                written: Moment(10),
                level: 1,
            })
        );
        assert_eq!(
            lin.sources.get(&b_key),
            Some(&SourceMark::Seen {
                place: place_b,
                written: Moment(20),
                level: 2,
            })
        );
        assert!(
            read_row(&v2, &authorized, &d_key).is_some(),
            "D must be readable once A and B arrive (A < B = {want_a_lt_b})"
        );
        assert!(
            search_hits(&v2, &authorized, "quartzite", &d_key),
            "index::search must find D immediately after late sources arrive (A < B = {want_a_lt_b})"
        );

        // Unauthorized readers still see nothing in read_row OR index::search.
        for unauthorized in [&no_a_scope, &low_floor_scope, &early_window_scope] {
            assert!(read_row(&v2, unauthorized, &d_key).is_none());
            assert!(!search_hits(&v2, unauthorized, "quartzite", &d_key));
        }

        // Genuine (place, written) state disagreement must fail closed as Unknown in BOTH key orders.
        let (store_dis, mut handle_dis) = Store::open_in_memory();
        handle_dis.keep_index(LINEAGE_BY_SOURCE);
        let d_dis = put_at(
            &store_dis,
            &mut handle_dis,
            1,
            place_d,
            0,
            "obsidian conflict",
            vec![a_key.clone(), b_key.clone()],
            "disagree-d",
        );
        // Land B with a lineage recording A at Moment(10), then land A at Moment(99).
        let b_body = RecordBody {
            text: "beta stale".into(),
            fields: Default::default(),
            writer: cx(20, WriterClass::Human).writer,
            source: Source::Observed,
            level: 1,
            occurred: None,
        };
        let b_lin = Lineage {
            written_from: BTreeSet::from([a_key.clone()]),
            sources: BTreeMap::from([(
                a_key.clone(),
                SourceMark::Seen {
                    place: place_a,
                    written: Moment(10),
                    level: 1,
                },
            )]),
            sealed: None,
            kept_levels: BTreeMap::new(),
        };
        apply(
            &mut handle_dis,
            20,
            Batch::new()
                .put(crate::stored::draft(b_key.clone(), KIND_RECORD, place_b, &b_body))
                .put(lineage_draft(&b_key, place_b, &b_lin)),
        );
        apply(
            &mut handle_dis,
            20,
            index_arrived(&store_dis.snapshot(), &b_key, &kind_reg),
        );
        // A arrives at Moment(99) != Moment(10): genuine state disagreement!
        put_at(
            &store_dis,
            &mut handle_dis,
            99,
            place_a,
            1,
            "alpha newer",
            vec![],
            a_origin,
        );
        let vd = store_dis.snapshot();
        assert_eq!(
            lineage_of(&vd, &d_dis).unwrap().sources.get(&a_key),
            Some(&SourceMark::Unknown),
            "genuine (place, written) disagreement must fail closed as Unknown (A < B = {want_a_lt_b})"
        );
        assert!(read_row(&vd, &authorized, &d_dis).is_none());
        assert!(!search_hits(&vd, &authorized, "obsidian", &d_dis));
    }

    // Pre-existing stored kept_levels on D must fail closed even after A and B arrive consistently.
    {
        let (store, mut handle) = Store::open_in_memory();
        handle.keep_index(LINEAGE_BY_SOURCE);
        let a_key = record_key(record_id(&KIND_RECORD, lo_origin.as_bytes()));
        let b_key = record_key(record_id(&KIND_RECORD, hi_origin.as_bytes()));
        let d_key = put_at(
            &store,
            &mut handle,
            1,
            place_d,
            0,
            "jasper kept",
            vec![a_key.clone(), b_key.clone()],
            "kept-d",
        );
        let kept_lin = Lineage {
            written_from: BTreeSet::from([a_key.clone(), b_key.clone()]),
            sources: BTreeMap::from([
                (a_key.clone(), SourceMark::Unknown),
                (b_key.clone(), SourceMark::Unknown),
            ]),
            sealed: None,
            kept_levels: BTreeMap::from([(a_key.clone(), 2)]),
        };
        apply(&mut handle, 2, Batch::new().put(lineage_draft(&d_key, place_d, &kept_lin)));
        put_at(&store, &mut handle, 10, place_a, 1, "alpha", vec![], lo_origin);
        put_at(
            &store,
            &mut handle,
            20,
            place_b,
            1,
            "beta",
            vec![a_key.clone()],
            hi_origin,
        );
        let v = store.snapshot();
        assert_eq!(
            lineage_of(&v, &d_key).unwrap().sources.get(&a_key),
            Some(&SourceMark::Unknown),
            "pre-existing stored kept_levels must fail closed as Unknown"
        );
        assert!(read_row(&v, &authorized, &d_key).is_none());
        assert!(!search_hits(&v, &authorized, "jasper", &d_key));
    }

    // Chained waiting rows S -> M -> D all refresh transitively when S arrives via index_arrived.
    {
        let (store, mut handle) = Store::open_in_memory();
        handle.keep_index(LINEAGE_BY_SOURCE);
        let s_key = record_key(record_id(&KIND_RECORD, b"chain-s"));
        let m_key = record_key(record_id(&KIND_RECORD, b"chain-m"));
        let d_key = put_at(
            &store,
            &mut handle,
            1,
            place_d,
            0,
            "alabaster chain",
            vec![m_key.clone()],
            "chain-d",
        );
        assert_eq!(
            put_at(
                &store,
                &mut handle,
                2,
                place_b,
                1,
                "middle chain",
                vec![s_key.clone()],
                "chain-m"
            ),
            m_key
        );
        let before = store.snapshot();
        assert!(read_row(&before, &authorized, &d_key).is_none());
        assert!(!search_hits(&before, &authorized, "alabaster", &d_key));

        // Simulate Replica arrival of S followed by index_arrived.
        let s_body = RecordBody {
            text: "root source".into(),
            fields: Default::default(),
            writer: cx(10, WriterClass::Human).writer,
            source: Source::Observed,
            level: 1,
            occurred: None,
        };
        apply(
            &mut handle,
            10,
            Batch::new().put(crate::stored::draft(s_key.clone(), KIND_RECORD, place_a, &s_body)),
        );
        apply(
            &mut handle,
            10,
            index_arrived(&store.snapshot(), &s_key, &kind_reg),
        );
        let after = store.snapshot();
        assert!(read_row(&after, &authorized, &d_key).is_some());
        assert!(search_hits(&after, &authorized, "alabaster", &d_key));
        assert!(!search_hits(&after, &no_a_scope, "alabaster", &d_key));
    }

    // Cycles among late sources still fail closed as Unknown.
    {
        let (store, mut handle) = Store::open_in_memory();
        handle.keep_index(LINEAGE_BY_SOURCE);
        let a_key = record_key(record_id(&KIND_RECORD, b"cyc-a"));
        let b_key = record_key(record_id(&KIND_RECORD, b"cyc-b"));
        let d_key = put_at(
            &store,
            &mut handle,
            1,
            place_d,
            0,
            "cyclic marble",
            vec![a_key.clone()],
            "cyc-d",
        );
        put_at(&store, &mut handle, 10, place_a, 0, "a", vec![b_key.clone()], "cyc-a");
        put_at(&store, &mut handle, 20, place_b, 0, "b", vec![a_key.clone()], "cyc-b");
        let v = store.snapshot();
        assert!(
            lineage_of(&v, &d_key)
                .unwrap()
                .sources
                .values()
                .any(|m| *m == SourceMark::Unknown),
            "cycle A <-> B must fail closed as Unknown"
        );
        assert!(read_row(&v, &authorized, &d_key).is_none());
        assert!(!search_hits(&v, &authorized, "cyclic", &d_key));
    }
}

#[test]
fn redact_document_op_hides_words_from_read_and_search_preserves_later_edits_and_seals_derived() {
    use crate::lineage::LINEAGE_BY_SOURCE;
    use crate::text_ops::{KIND_DOCUMENT_OP, OpRow, op_key, op_rows, read_at};
    use crate::{
        Body, DocumentChange, Mark, NewEntity, SealCause, TABLE_ENTITY, edit_document, edit_text,
        entity_key, lineage_of, mark_of, plain_search, put_entity_with_document, read_document,
        read_document_at, redact,
    };
    use core_base::register::Name;
    use core_rows::document::{DocumentId, TextChange};
    use core_rows::memory::Query;
    use core_rows::store::{DocumentForm, KindDecl, Shape};

    let (store, mut handle) = Store::open_in_memory();
    handle.keep_index(LINEAGE_BY_SOURCE);

    let mut page = KindDecl::new(
        Name::new("test.docop_page"),
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    );
    page.indexed.words = true;
    page.indexed.vector = true;
    let op_kind = kinds()
        .into_iter()
        .find(|k| k.name == KIND_DOCUMENT_OP)
        .expect("memory.document_op kind");

    let place = Place::whole_world(id("world"));
    let reader = ScopeValue {
        reader: id("reader-docop"),
        at: Moment(1000),
        sights: vec![Sight {
            place,
            window: Window::ALWAYS,
            floor: 9,
        }],
    };
    let search_hits = |view: &dyn View, word: &str, target: &RowKey| {
        let q = Query {
            words: Some(word.into()),
            limit: 20,
            ..Query::default()
        };
        let idx_hit = crate::index::search(view, &reader, &q)
            .iter()
            .any(|h| &h.row == target);
        let plain_hit = plain_search(view, &reader, &q)
            .iter()
            .any(|f| &f.hit.row == target);
        assert_eq!(idx_hit, plain_hit);
        idx_hit
    };

    // 1. Birth standing document entity.
    let (entity, birth_batch) = put_entity_with_document(
        &store.snapshot(),
        &|_| true,
        &page,
        &cx(1, WriterClass::Human),
        NewEntity {
            origin: b"docop-entity/1".to_vec(),
            place,
            label: "journal".into(),
            fields: Default::default(),
            level: 0,
            document: Some("opening ".into()),
            source: Source::UserStated,
            written_from: vec![],
        },
    )
    .expect("birth entity with document");
    apply(&mut handle, 1, birth_batch);
    let ekey = entity_key(entity);
    let head = DocumentId::head(entity);

    // 2. Post-birth edit via edit_text (creates a KIND_DOCUMENT_OP row).
    let r0 = read_at(&store.snapshot(), head, None).expect("read head after birth");
    let end0 = r0.cursor(r0.text.chars().count());
    let (v1, op1_batch) = edit_text(
        &store.snapshot(),
        &page,
        &cx(2, WriterClass::Human),
        head,
        &r0.version,
        vec![TextChange {
            from: end0,
            to: end0,
            insert: "orchid ".into(),
        }],
        Source::UserStated,
        &[],
    )
    .expect("edit_text op1");
    apply(&mut handle, 2, op1_batch);
    assert_eq!(v1.heads.len(), 1);
    let op1_id = v1.heads[0];
    let op1_key = op_key(entity, op1_id);
    assert_eq!(
        store.snapshot().get(&op1_key).expect("op1 stored").kind,
        KIND_DOCUMENT_OP
    );

    // 3. Later non-redacted edit anchored after op1 (via edit_document, also KIND_DOCUMENT_OP).
    let op2_batch = edit_document(
        &store.snapshot(),
        &page,
        &cx(3, WriterClass::Human),
        entity,
        DocumentChange {
            offset: "opening orchid ".chars().count(),
            remove: 0,
            insert: "cedar".into(),
            source: Source::UserStated,
            written_from: vec![],
        },
    )
    .expect("edit_document op2");
    apply(&mut handle, 3, op2_batch);
    let v2 = read_at(&store.snapshot(), head, None).expect("read head after op2");
    assert_eq!(v2.text, "opening orchid cedar");
    let op2_id = v2.version.heads[0];
    let op2_key = op_key(entity, op2_id);

    // 4. Derived row built directly from the KIND_DOCUMENT_OP key.
    let derived = put(
        &store,
        &mut handle,
        4,
        "excerpt of orchid",
        vec![op1_key.clone()],
        "docop-derived/1",
    );
    let before = store.snapshot();
    assert_eq!(
        read_document(&before, &reader, entity).as_deref(),
        Some("opening orchid cedar")
    );
    assert!(search_hits(&before, "orchid", &ekey));
    assert!(search_hits(&before, "cedar", &ekey));
    assert!(search_hits(&before, "excerpt", &derived));

    // 5. Redact the KIND_DOCUMENT_OP with replacement longer than original text.
    let redact_batch = redact(
        &store.snapshot(),
        &op_kind,
        &cx(5, WriterClass::Human),
        &op1_key,
        "[redacted-longer] ".into(),
    )
    .expect("redact KIND_DOCUMENT_OP must succeed");
    apply(&mut handle, 5, redact_batch);

    let after = store.snapshot();
    assert_eq!(
        mark_of(&after, &op1_key),
        Some(Mark::Redacted { at: Moment(5) })
    );
    let text_after = read_document(&after, &reader, entity).expect("document still readable");
    assert_eq!(text_after, "opening [redacted-longer] cedar");
    assert!(!text_after.contains("orchid"));
    let hist =
        read_document_at(&after, &reader, head, Some(&v1)).expect("historical version readable");
    assert!(!hist.text.contains("orchid"));
    assert!(hist.text.contains("[redacted-longer]"));

    assert!(
        !search_hits(&after, "orchid", &ekey),
        "redacted KIND_DOCUMENT_OP words must vanish from search"
    );
    assert!(
        search_hits(&after, "cedar", &ekey),
        "later edit words must remain searchable"
    );
    assert!(
        search_hits(&after, "opening", &ekey),
        "earlier words must remain searchable"
    );
    assert!(
        search_hits(&after, "redacted", &ekey),
        "replacement words must be searchable"
    );

    // Derived row built from the redacted KIND_DOCUMENT_OP must be sealed and hidden from search.
    assert_eq!(presence(&after, &derived), Some(PresenceState::Sealed));
    assert_eq!(
        lineage_of(&after, &derived).unwrap().sealed,
        Some(SealCause::SourceRedacted)
    );
    assert!(read_row(&after, &reader, &derived).is_none());
    assert!(!search_hits(&after, "excerpt", &derived));

    // A further edit after redaction must keep working cleanly.
    let op3_batch = edit_document(
        &store.snapshot(),
        &page,
        &cx(6, WriterClass::Human),
        entity,
        DocumentChange {
            offset: text_after.chars().count(),
            remove: 0,
            insert: " willow".into(),
            source: Source::UserStated,
            written_from: vec![],
        },
    )
    .expect("edit after redaction");
    apply(&mut handle, 6, op3_batch);
    assert_eq!(
        read_document(&store.snapshot(), &reader, entity).as_deref(),
        Some("opening [redacted-longer] cedar willow")
    );

    // 6. Forged unredacted KIND_DOCUMENT_OP (no Mark::Redacted) must still be rejected by op_rows.
    let legit_row = store.snapshot().get(&op2_key).expect("op2 exists");
    let mut forged_plain: OpRow = legit_row.body().expect("op2 decodes");
    forged_plain.op.insert = "forged-injection".into();
    let mut forged_emptied = forged_plain.clone();
    forged_emptied.op.emptied = 5;

    for forged in [forged_plain, forged_emptied] {
        let (forged_store, mut forged_handle) = Store::open_in_memory();
        let draft = crate::stored::draft(op2_key.clone(), KIND_DOCUMENT_OP, place, &forged);
        apply(&mut forged_handle, 7, Batch::new().put(draft));
        let fv = forged_store.snapshot();
        assert!(
            !op_rows(&fv, entity).contains_key(&op2_id),
            "unredacted KIND_DOCUMENT_OP with forged body must be rejected by op_rows"
        );
        assert!(
            redact(
                &fv,
                &op_kind,
                &cx(8, WriterClass::Human),
                &op2_key,
                "blocked".into()
            )
            .is_err(),
            "redact must reject an unredacted forged KIND_DOCUMENT_OP"
        );
    }
}

#[test]
fn re_redact_document_op_preserves_anchor_order_prevents_resurrection_and_allows_max_len() {
    use crate::layout_ops::LayoutOpRow;
    use crate::lineage::LINEAGE_BY_SOURCE;
    use crate::stored::{bytes, read_whole};
    use crate::text_ops::{
        KIND_DOCUMENT_OP, MAX_REDACTIONS_PER_OP, MOST_CHARS_OF_ONE_OP, OpRow, cursor_offset,
        op_key, read_at,
    };
    use crate::{
        NewEntity, TABLE_ENTITY, edit_text, entity_key, plain_search, put_entity_with_document,
        read_document, redact, words,
    };
    use core_base::register::Name;
    use core_rows::document::{CharId, DocumentId, DocumentOp, TextChange, TextCursor, Version};
    use core_rows::layout::{DocumentLayout, LayoutChange, LayoutOp, LayoutStep};
    use core_rows::memory::Query;
    use core_rows::store::{DocumentForm, KindDecl, Shape};

    let mut page = KindDecl::new(
        Name::new("test.reredact_page"),
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    );
    page.indexed.words = true;
    page.indexed.vector = true;
    let op_kind = kinds()
        .into_iter()
        .find(|k| k.name == KIND_DOCUMENT_OP)
        .expect("memory.document_op kind");
    let place = Place::whole_world(id("world-reredact"));
    let reader = ScopeValue {
        reader: id("reader-reredact"),
        at: Moment(1000),
        sights: vec![Sight {
            place,
            window: Window::ALWAYS,
            floor: 9,
        }],
    };
    let search_hits = |view: &dyn View, word: &str, target: &RowKey| {
        let q = Query {
            words: Some(word.into()),
            limit: 20,
            ..Query::default()
        };
        let idx_hit = crate::index::search(view, &reader, &q)
            .iter()
            .any(|h| &h.row == target);
        let plain_hit = plain_search(view, &reader, &q)
            .iter()
            .any(|f| &f.hit.row == target);
        assert_eq!(idx_hit, plain_hit);
        idx_hit
    };

    // Helper: birth entity with empty text, insert "secret" (op1), " tail" anchored at (op1, 5),
    // 1st redact "[redacted]" (6..16), " note" anchored at (op1, 15) -> "[redacted] note tail".
    let setup_redacted_once = |origin: &str| {
        let (store, mut handle) = Store::open_in_memory();
        handle.keep_index(LINEAGE_BY_SOURCE);
        let (entity, birth_batch) = put_entity_with_document(
            &store.snapshot(),
            &|_| true,
            &page,
            &cx(1, WriterClass::Human),
            NewEntity {
                origin: origin.as_bytes().to_vec(),
                place,
                label: "ledger".into(),
                fields: Default::default(),
                level: 0,
                document: Some(String::new()),
                source: Source::UserStated,
                written_from: vec![],
            },
        )
        .expect("birth entity");
        apply(&mut handle, 1, birth_batch);
        let head = DocumentId::head(entity);

        let r0 = read_at(&store.snapshot(), head, None).expect("read empty");
        let (v1, op1_batch) = edit_text(
            &store.snapshot(),
            &page,
            &cx(2, WriterClass::Human),
            head,
            &r0.version,
            vec![TextChange {
                from: r0.cursor(0),
                to: r0.cursor(0),
                insert: "secret".into(),
            }],
            Source::UserStated,
            &[],
        )
        .expect("op1");
        apply(&mut handle, 2, op1_batch);
        let op1_id = v1.heads[0];
        let op1_key = op_key(entity, op1_id);

        let r1 = read_at(&store.snapshot(), head, None).expect("read op1");
        let (_, op2_batch) = edit_text(
            &store.snapshot(),
            &page,
            &cx(3, WriterClass::Human),
            head,
            &r1.version,
            vec![TextChange {
                from: r1.cursor(6),
                to: r1.cursor(6),
                insert: " tail".into(),
            }],
            Source::UserStated,
            &[],
        )
        .expect("op2");
        apply(&mut handle, 3, op2_batch);
        assert_eq!(
            read_document(&store.snapshot(), &reader, entity).as_deref(),
            Some("secret tail")
        );

        let red1 = redact(
            &store.snapshot(),
            &op_kind,
            &cx(4, WriterClass::Human),
            &op1_key,
            "[redacted]".into(),
        )
        .expect("1st redact");
        apply(&mut handle, 4, red1);
        assert_eq!(
            read_document(&store.snapshot(), &reader, entity).as_deref(),
            Some("[redacted] tail")
        );

        let r2 = read_at(&store.snapshot(), head, None).expect("read after 1st redact");
        let (_, op3_batch) = edit_text(
            &store.snapshot(),
            &page,
            &cx(5, WriterClass::Human),
            head,
            &r2.version,
            vec![TextChange {
                from: r2.cursor("[redacted]".chars().count()),
                to: r2.cursor("[redacted]".chars().count()),
                insert: " note".into(),
            }],
            Source::UserStated,
            &[],
        )
        .expect("op3");
        apply(&mut handle, 5, op3_batch);
        assert_eq!(
            read_document(&store.snapshot(), &reader, entity).as_deref(),
            Some("[redacted] note tail")
        );

        (store, handle, entity, head, op1_id, op1_key)
    };

    // A1. Non-empty 2nd redaction "[gone]" keeps " note" before " tail", and a 3rd redaction ""
    // with an edit anchored on "[gone]" keeps all three generations in exact newest-first order.
    {
        let (store, mut handle, entity, head, op1_id, op1_key) =
            setup_redacted_once("reredact-nonempty/1");
        let ekey = entity_key(entity);
        let red2 = redact(
            &store.snapshot(),
            &op_kind,
            &cx(6, WriterClass::Human),
            &op1_key,
            "[gone]".into(),
        )
        .expect("2nd redact non-empty");
        apply(&mut handle, 6, red2);
        let v = store.snapshot();
        assert_eq!(
            read_document(&v, &reader, entity).as_deref(),
            Some("[gone] note tail"),
            "2nd non-empty redaction must preserve newest-first anchor order"
        );
        assert!(search_hits(&v, "gone", &ekey));
        assert!(search_hits(&v, "note", &ekey));
        assert!(search_hits(&v, "tail", &ekey));
        assert!(!search_hits(&v, "redacted", &ekey));
        assert!(!search_hits(&v, "secret", &ekey));

        let r3 = read_at(&v, head, None).expect("read after 2nd redact");
        let (_, op4_batch) = edit_text(
            &v,
            &page,
            &cx(7, WriterClass::Human),
            head,
            &r3.version,
            vec![TextChange {
                from: r3.cursor("[gone]".chars().count()),
                to: r3.cursor("[gone]".chars().count()),
                insert: " mid".into(),
            }],
            Source::UserStated,
            &[],
        )
        .expect("op4 on 2nd replacement");
        apply(&mut handle, 7, op4_batch);
        assert_eq!(
            read_document(&store.snapshot(), &reader, entity).as_deref(),
            Some("[gone] mid note tail")
        );

        let red3 = redact(
            &store.snapshot(),
            &op_kind,
            &cx(8, WriterClass::Human),
            &op1_key,
            String::new(),
        )
        .expect("3rd redact empty");
        apply(&mut handle, 8, red3);
        let v3 = store.snapshot();
        assert_eq!(
            read_document(&v3, &reader, entity).as_deref(),
            Some(" mid note tail"),
            "3rd empty redaction must preserve all prior generation anchor orders"
        );
        assert_eq!(
            cursor_offset(
                &v3,
                head,
                None,
                &TextCursor {
                    after: Some(CharId { op: op1_id, index: 21 }),
                }
            ),
            Some(0)
        );
        assert_eq!(
            cursor_offset(
                &v3,
                head,
                None,
                &TextCursor {
                    after: Some(CharId { op: op1_id, index: 15 }),
                }
            ),
            Some(" mid".len())
        );
        assert_eq!(
            cursor_offset(
                &v3,
                head,
                None,
                &TextCursor {
                    after: Some(CharId { op: op1_id, index: 5 }),
                }
            ),
            Some(" mid note".len())
        );
    }

    // A2. Empty 2nd redaction "" directly after 1st redaction keeps " note" before " tail".
    {
        let (store, mut handle, entity, head, op1_id, op1_key) =
            setup_redacted_once("reredact-empty/1");
        let ekey = entity_key(entity);
        let red2 = redact(
            &store.snapshot(),
            &op_kind,
            &cx(6, WriterClass::Human),
            &op1_key,
            String::new(),
        )
        .expect("2nd redact empty");
        apply(&mut handle, 6, red2);
        let v = store.snapshot();
        assert_eq!(
            read_document(&v, &reader, entity).as_deref(),
            Some(" note tail"),
            "2nd empty redaction must keep ' note' ahead of ' tail'"
        );
        assert_eq!(
            cursor_offset(
                &v,
                head,
                None,
                &TextCursor {
                    after: Some(CharId { op: op1_id, index: 15 }),
                }
            ),
            Some(0)
        );
        assert_eq!(
            cursor_offset(
                &v,
                head,
                None,
                &TextCursor {
                    after: Some(CharId { op: op1_id, index: 5 }),
                }
            ),
            Some(" note".len())
        );
        assert!(!search_hits(&v, "redacted", &ekey));
        assert!(!search_hits(&v, "secret", &ekey));
        assert!(search_hits(&v, "note", &ekey));
        assert!(search_hits(&v, "tail", &ekey));
    }

    // B1. Zero resurrection: original [0..6) deleted before 1st redact stays blank on 1st AND 2nd redact.
    {
        let (store, mut handle) = Store::open_in_memory();
        handle.keep_index(LINEAGE_BY_SOURCE);
        let (entity, birth_batch) = put_entity_with_document(
            &store.snapshot(),
            &|_| true,
            &page,
            &cx(1, WriterClass::Human),
            NewEntity {
                origin: b"reredact-resurrect-orig/1".to_vec(),
                place,
                label: "ledger".into(),
                fields: Default::default(),
                level: 0,
                document: Some(String::new()),
                source: Source::UserStated,
                written_from: vec![],
            },
        )
        .expect("birth");
        apply(&mut handle, 1, birth_batch);
        let ekey = entity_key(entity);
        let head = DocumentId::head(entity);

        let r0 = read_at(&store.snapshot(), head, None).expect("r0");
        let (v1, b1) = edit_text(
            &store.snapshot(),
            &page,
            &cx(2, WriterClass::Human),
            head,
            &r0.version,
            vec![TextChange {
                from: r0.cursor(0),
                to: r0.cursor(0),
                insert: "secret".into(),
            }],
            Source::UserStated,
            &[],
        )
        .expect("op1");
        apply(&mut handle, 2, b1);
        let op1_key = op_key(entity, v1.heads[0]);

        let r1 = read_at(&store.snapshot(), head, None).expect("r1");
        let (_, b2) = edit_text(
            &store.snapshot(),
            &page,
            &cx(3, WriterClass::Human),
            head,
            &r1.version,
            vec![TextChange {
                from: r1.cursor(6),
                to: r1.cursor(6),
                insert: " tail".into(),
            }],
            Source::UserStated,
            &[],
        )
        .expect("op2");
        apply(&mut handle, 3, b2);

        let r2 = read_at(&store.snapshot(), head, None).expect("r2");
        let (_, del_orig) = edit_text(
            &store.snapshot(),
            &page,
            &cx(4, WriterClass::Human),
            head,
            &r2.version,
            vec![TextChange {
                from: r2.cursor(0),
                to: r2.cursor(6),
                insert: String::new(),
            }],
            Source::UserStated,
            &[],
        )
        .expect("delete orig");
        apply(&mut handle, 4, del_orig);
        assert_eq!(
            read_document(&store.snapshot(), &reader, entity).as_deref(),
            Some(" tail")
        );

        let red1 = redact(
            &store.snapshot(),
            &op_kind,
            &cx(5, WriterClass::Human),
            &op1_key,
            "[redacted]".into(),
        )
        .expect("1st redact after delete");
        apply(&mut handle, 5, red1);
        assert_eq!(
            read_document(&store.snapshot(), &reader, entity).as_deref(),
            Some(" tail")
        );

        let red2 = redact(
            &store.snapshot(),
            &op_kind,
            &cx(6, WriterClass::Human),
            &op1_key,
            "[gone]".into(),
        )
        .expect("2nd redact after delete");
        apply(&mut handle, 6, red2);
        let v = store.snapshot();
        assert_eq!(
            read_document(&v, &reader, entity).as_deref(),
            Some(" tail"),
            "2nd redaction must not resurrect text whose original span was deleted"
        );
        assert!(!search_hits(&v, "gone", &ekey));
        assert!(!search_hits(&v, "redacted", &ekey));
        assert!(!search_hits(&v, "secret", &ekey));
    }

    // B2. Zero resurrection: 1st replacement [6..16) deleted before 2nd redact stays blank AND keeps order.
    {
        let (store, mut handle, entity, head, _, op1_key) =
            setup_redacted_once("reredact-resurrect-gen1/1");
        let ekey = entity_key(entity);
        let r = read_at(&store.snapshot(), head, None).expect("read");
        let (_, del_rep1) = edit_text(
            &store.snapshot(),
            &page,
            &cx(6, WriterClass::Human),
            head,
            &r.version,
            vec![TextChange {
                from: r.cursor(0),
                to: r.cursor("[redacted]".chars().count()),
                insert: String::new(),
            }],
            Source::UserStated,
            &[],
        )
        .expect("delete 1st replacement");
        apply(&mut handle, 6, del_rep1);
        assert_eq!(
            read_document(&store.snapshot(), &reader, entity).as_deref(),
            Some(" note tail")
        );

        let red2 = redact(
            &store.snapshot(),
            &op_kind,
            &cx(7, WriterClass::Human),
            &op1_key,
            "[gone]".into(),
        )
        .expect("2nd redact after deleting 1st replacement");
        apply(&mut handle, 7, red2);
        let v = store.snapshot();
        assert_eq!(
            read_document(&v, &reader, entity).as_deref(),
            Some(" note tail"),
            "2nd redaction must not resurrect text when 1st replacement was deleted"
        );
        assert!(!search_hits(&v, "gone", &ekey));
        assert!(!search_hits(&v, "redacted", &ekey));
    }

    // C. Re-redaction succeeds on an op whose original insert had MOST_CHARS_OF_ONE_OP chars,
    // and enforces MAX_REDACTIONS_PER_OP splits.
    {
        let (store, mut handle) = Store::open_in_memory();
        handle.keep_index(LINEAGE_BY_SOURCE);
        let (entity, birth_batch) = put_entity_with_document(
            &store.snapshot(),
            &|_| true,
            &page,
            &cx(1, WriterClass::Human),
            NewEntity {
                origin: b"reredact-maxlen/1".to_vec(),
                place,
                label: "maxlen".into(),
                fields: Default::default(),
                level: 0,
                document: Some(String::new()),
                source: Source::UserStated,
                written_from: vec![],
            },
        )
        .expect("birth");
        apply(&mut handle, 1, birth_batch);
        let head = DocumentId::head(entity);
        let r0 = read_at(&store.snapshot(), head, None).expect("r0");
        let (v1, b1) = edit_text(
            &store.snapshot(),
            &page,
            &cx(2, WriterClass::Human),
            head,
            &r0.version,
            vec![TextChange {
                from: r0.cursor(0),
                to: r0.cursor(0),
                insert: "x".repeat(MOST_CHARS_OF_ONE_OP as usize),
            }],
            Source::UserStated,
            &[],
        )
        .expect("insert max-len op");
        apply(&mut handle, 2, b1);
        assert_eq!(v1.heads.len(), 1);
        let op1_key = op_key(entity, v1.heads[0]);

        for step in 1..=(MAX_REDACTIONS_PER_OP + 1) {
            let label = format!("[r{step}]");
            let batch = redact(
                &store.snapshot(),
                &op_kind,
                &cx(2 + step as u64, WriterClass::Human),
                &op1_key,
                label.clone(),
            )
            .expect("redaction within MAX_REDACTIONS_PER_OP must succeed on max-len op");
            apply(&mut handle, 2 + step as u64, batch);
            assert_eq!(
                read_document(&store.snapshot(), &reader, entity).as_deref(),
                Some(label.as_str())
            );
        }
        let err = redact(
            &store.snapshot(),
            &op_kind,
            &cx(100, WriterClass::Human),
            &op1_key,
            "[too-many]".into(),
        )
        .expect_err("redaction past MAX_REDACTIONS_PER_OP must fail");
        assert_eq!(err.word, words::NOT_REDACTABLE);
    }

    // D. Positional postcard round-trip via read_whole for OpRow and LayoutOpRow across 4-, 5-, and
    // 6-field shapes (both whole: None and whole: Some), plus rejection of malformed/non-canonical bytes.
    {
        let doc = DocumentId::head(crate::EntityId(id("wire-entity")));
        let base_op = DocumentOp {
            document: doc,
            cause: Version::default(),
            after: None,
            insert: "hello".into(),
            delete: Vec::new(),
            emptied: 0,
            opens_fork: false,
        };
        let writer = cx(10, WriterClass::Human).writer;
        let source = Source::UserStated;
        let at = Moment(10);

        let row_4 = OpRow {
            op: base_op.clone(),
            writer,
            source,
            at,
            whole: None,
            redaction_splits: Vec::new(),
        };
        let row_5 = OpRow {
            whole: Some(3),
            ..row_4.clone()
        };
        let mut op_reredacted = base_op.clone();
        op_reredacted.emptied = 16;
        op_reredacted.insert = "[gone]".into();
        let row_6_none = OpRow {
            op: op_reredacted.clone(),
            writer,
            source,
            at,
            whole: None,
            redaction_splits: vec![6],
        };
        let row_6_some = OpRow {
            op: op_reredacted,
            writer,
            source,
            at,
            whole: Some(3),
            redaction_splits: vec![6],
        };

        let bytes_4 = bytes(&row_4);
        let bytes_5 = bytes(&row_5);
        let bytes_6_none = bytes(&row_6_none);
        let bytes_6_some = bytes(&row_6_some);

        // Byte-for-byte identical to legacy 4-field and 5-field positional encodings.
        assert_eq!(
            bytes_4,
            postcard::to_allocvec(&(&row_4.op, &row_4.writer, &row_4.source, &row_4.at)).unwrap()
        );
        assert_eq!(
            bytes_5,
            postcard::to_allocvec(&(
                &row_5.op,
                &row_5.writer,
                &row_5.source,
                &row_5.at,
                &Some(3u64)
            ))
            .unwrap()
        );

        assert_eq!(read_whole::<OpRow>(&bytes_4), Some(row_4));
        assert_eq!(read_whole::<OpRow>(&bytes_5), Some(row_5));
        assert_eq!(read_whole::<OpRow>(&bytes_6_none), Some(row_6_none));
        assert_eq!(read_whole::<OpRow>(&bytes_6_some), Some(row_6_some));

        // LayoutOpRow round-trip across all wire shapes.
        let layout_op = LayoutOp {
            document: doc,
            layout: DocumentLayout::Map,
            cause: Version::default(),
            change: LayoutChange::Step(LayoutStep::Joins),
        };
        for (whole, splits) in [
            (None, vec![]),
            (Some(2), vec![]),
            (None, vec![4]),
            (Some(2), vec![4]),
        ] {
            let lrow = LayoutOpRow {
                op: layout_op.clone(),
                writer,
                source,
                at,
                whole,
                redaction_splits: splits,
            };
            let encoded = bytes(&lrow);
            assert_eq!(read_whole::<LayoutOpRow>(&encoded), Some(lrow));
        }

        // Non-canonical and malformed encodings must be rejected by read_whole.
        let mut explicit_none = bytes_4.clone();
        explicit_none.push(0x00);
        assert!(read_whole::<OpRow>(&explicit_none).is_none());

        let mut explicit_none_empty_splits = bytes_4.clone();
        explicit_none_empty_splits.extend_from_slice(&[0x00, 0x00]);
        assert!(read_whole::<OpRow>(&explicit_none_empty_splits).is_none());

        let mut whole_with_empty_splits = bytes_5.clone();
        whole_with_empty_splits.push(0x00);
        assert!(read_whole::<OpRow>(&whole_with_empty_splits).is_none());

        let mut bad_option_tag = bytes_4.clone();
        bad_option_tag.push(0x02);
        assert!(postcard::from_bytes::<OpRow>(&bad_option_tag).is_err());
        assert!(read_whole::<OpRow>(&bad_option_tag).is_none());

        let mut truncated_some = bytes_4.clone();
        truncated_some.push(0x01);
        assert!(postcard::from_bytes::<OpRow>(&truncated_some).is_err());
        assert!(read_whole::<OpRow>(&truncated_some).is_none());

        let mut truncated_splits = bytes_4.clone();
        truncated_splits.extend_from_slice(&[0x00, 0x02, 0x06]);
        assert!(postcard::from_bytes::<OpRow>(&truncated_splits).is_err());
        assert!(read_whole::<OpRow>(&truncated_splits).is_none());

        let mut trailing_garbage = bytes_6_none.clone();
        trailing_garbage.push(0x99);
        assert!(read_whole::<OpRow>(&trailing_garbage).is_none());
    }
}

#[test]
fn redact_document_op_concurrent_delete_of_original_preserves_anchor_order() {
    use crate::indexing::index_arrived;
    use crate::lineage::LINEAGE_BY_SOURCE;
    use crate::text_ops::{KIND_DOCUMENT_OP, cursor_offset, op_key, read_at};
    use crate::{
        NewEntity, TABLE_ENTITY, edit_text, entity_key, plain_search, put_entity_with_document,
        read_document, redact,
    };
    use core_base::register::{Name, RegisterBuilder};
    use core_rows::document::{CharId, DocumentId, TextChange, TextCursor};
    use core_rows::memory::Query;
    use core_rows::store::{DocumentForm, Draft, KindDecl, Shape};

    let mut page = KindDecl::new(
        Name::new("test.concurrent_del_page"),
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    );
    page.indexed.words = true;
    page.indexed.vector = true;
    let op_kind = kinds()
        .into_iter()
        .find(|k| k.name == KIND_DOCUMENT_OP)
        .expect("memory.document_op kind");
    let mut reg_builder = RegisterBuilder::new("kind");
    reg_builder
        .declare(&Name::new("test"), page.name.clone(), page.clone())
        .expect("declare page");
    let kind_reg = reg_builder.close();

    let place = Place::whole_world(id("world-conc-del"));
    let reader = ScopeValue {
        reader: id("reader-conc-del"),
        at: Moment(1000),
        sights: vec![Sight {
            place,
            window: Window::ALWAYS,
            floor: 9,
        }],
    };
    let search_hits = |view: &dyn View, word: &str, target: &RowKey| {
        let q = Query {
            words: Some(word.into()),
            limit: 20,
            ..Query::default()
        };
        let idx_hit = crate::index::search(view, &reader, &q)
            .iter()
            .any(|h| &h.row == target);
        let plain_hit = plain_search(view, &reader, &q)
            .iter()
            .any(|f| &f.hit.row == target);
        assert_eq!(idx_hit, plain_hit);
        idx_hit
    };

    // Two replicas start from identical birth + op1 ("secret").
    let (store_a, mut handle_a) = Store::open_in_memory();
    let (store_b, mut handle_b) = Store::open_in_memory();
    handle_a.keep_index(LINEAGE_BY_SOURCE);
    handle_b.keep_index(LINEAGE_BY_SOURCE);

    let (entity, birth_batch) = put_entity_with_document(
        &store_a.snapshot(),
        &|_| true,
        &page,
        &cx(1, WriterClass::Human),
        NewEntity {
            origin: b"conc-del/1".to_vec(),
            place,
            label: "journal".into(),
            fields: Default::default(),
            level: 0,
            document: Some(String::new()),
            source: Source::UserStated,
            written_from: vec![],
        },
    )
    .expect("birth");
    apply(&mut handle_a, 1, birth_batch.clone());
    apply(&mut handle_b, 1, birth_batch);
    let ekey = entity_key(entity);
    let head = DocumentId::head(entity);

    let r0 = read_at(&store_a.snapshot(), head, None).expect("r0");
    let (v1, op1_batch) = edit_text(
        &store_a.snapshot(),
        &page,
        &cx(2, WriterClass::Human),
        head,
        &r0.version,
        vec![TextChange {
            from: r0.cursor(0),
            to: r0.cursor(0),
            insert: "secret".into(),
        }],
        Source::UserStated,
        &[],
    )
    .expect("op1");
    apply(&mut handle_a, 2, op1_batch.clone());
    apply(&mut handle_b, 2, op1_batch);
    let op1_id = v1.heads[0];
    let op1_key = op_key(entity, op1_id);

    // Replica A: op2 (" tail") on original [0..6), single redaction "[redacted]" [6..16),
    // then op3 (" note") on 1st replacement [6..16) -> "[redacted] note tail".
    let r1_a = read_at(&store_a.snapshot(), head, None).expect("r1_a");
    let (_, op2_batch) = edit_text(
        &store_a.snapshot(),
        &page,
        &cx(3, WriterClass::Human),
        head,
        &r1_a.version,
        vec![TextChange {
            from: r1_a.cursor(6),
            to: r1_a.cursor(6),
            insert: " tail".into(),
        }],
        Source::UserStated,
        &[],
    )
    .expect("op2");
    apply(&mut handle_a, 3, op2_batch);

    let red1 = redact(
        &store_a.snapshot(),
        &op_kind,
        &cx(4, WriterClass::Human),
        &op1_key,
        "[redacted]".into(),
    )
    .expect("single redact");
    apply(&mut handle_a, 4, red1);

    let r2_a = read_at(&store_a.snapshot(), head, None).expect("r2_a");
    let (_, op3_batch) = edit_text(
        &store_a.snapshot(),
        &page,
        &cx(5, WriterClass::Human),
        head,
        &r2_a.version,
        vec![TextChange {
            from: r2_a.cursor("[redacted]".chars().count()),
            to: r2_a.cursor("[redacted]".chars().count()),
            insert: " note".into(),
        }],
        Source::UserStated,
        &[],
    )
    .expect("op3");
    apply(&mut handle_a, 5, op3_batch);
    assert_eq!(
        read_document(&store_a.snapshot(), &reader, entity).as_deref(),
        Some("[redacted] note tail")
    );

    // Replica B (concurrently, without seeing redaction): deletes original [0..6).
    let r1_b = read_at(&store_b.snapshot(), head, None).expect("r1_b");
    let (v_del, del_batch) = edit_text(
        &store_b.snapshot(),
        &page,
        &cx(6, WriterClass::Human),
        head,
        &r1_b.version,
        vec![TextChange {
            from: r1_b.cursor(0),
            to: r1_b.cursor(6),
            insert: String::new(),
        }],
        Source::UserStated,
        &[],
    )
    .expect("concurrent delete of original");
    apply(&mut handle_b, 6, del_batch);
    let del_key = op_key(entity, v_del.heads[0]);
    let del_row = store_b
        .snapshot()
        .get(&del_key)
        .expect("concurrent delete op row");

    // Merge the concurrent delete into Replica A.
    apply(
        &mut handle_a,
        7,
        Batch::new().put(Draft::new(
            del_key.clone(),
            del_row.kind.clone(),
            del_row.place,
            del_row.body.clone(),
        )),
    );
    apply(
        &mut handle_a,
        7,
        index_arrived(&store_a.snapshot(), &del_key, &kind_reg),
    );

    let merged = store_a.snapshot();
    assert_eq!(
        read_document(&merged, &reader, entity).as_deref(),
        Some(" note tail"),
        "emptied_blank from concurrent delete must preserve generation split order (' note tail', never ' tail note')"
    );
    assert_eq!(
        read_at(&merged, head, None).expect("read_at merged").text,
        " note tail"
    );
    assert_eq!(
        cursor_offset(
            &merged,
            head,
            None,
            &TextCursor {
                after: Some(CharId { op: op1_id, index: 15 }),
            }
        ),
        Some(0)
    );
    assert_eq!(
        cursor_offset(
            &merged,
            head,
            None,
            &TextCursor {
                after: Some(CharId { op: op1_id, index: 5 }),
            }
        ),
        Some(" note".len())
    );
    assert!(!search_hits(&merged, "redacted", &ekey));
    assert!(!search_hits(&merged, "secret", &ekey));
    assert!(search_hits(&merged, "note", &ekey));
    assert!(search_hits(&merged, "tail", &ekey));
}

#[test]
fn entity_arriving_after_document_row_reindexes_waiting_dependents_for_search() {
    use crate::indexing::{index_arrived, index_arrived_many};
    use crate::lineage::{LINEAGE_BY_SOURCE, SourceMark};
    use crate::shapes::record_id;
    use crate::text_ops::{op_key, read_at};
    use crate::{
        EntityBody, NewEntity, TABLE_ENTITY, edit_text, entity_key, lineage_of, plain_search,
        put_entity, put_entity_with_document,
    };
    use core_base::register::{Name, RegisterBuilder};
    use core_rows::document::{DocumentId, TextChange};
    use core_rows::memory::Query;
    use core_rows::store::{DocumentForm, Draft, KindDecl, Shape};

    let record_kind = kinds()
        .into_iter()
        .find(|k| k.name == KIND_RECORD)
        .expect("memory.record kind");
    let mut page = KindDecl::new(
        Name::new("test.late_entity_page"),
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    );
    page.indexed.words = true;
    page.indexed.vector = true;

    let mut reg_builder = RegisterBuilder::new("kind");
    reg_builder
        .declare(
            &Name::new("memory"),
            record_kind.name.clone(),
            record_kind.clone(),
        )
        .expect("declare memory.record");
    reg_builder
        .declare(&Name::new("test"), page.name.clone(), page.clone())
        .expect("declare page");
    let kind_reg = reg_builder.close();

    let place = Place::whole_world(id("world-late-entity"));
    let authorized = ScopeValue {
        reader: id("reader-late-auth"),
        at: Moment(1000),
        sights: vec![Sight {
            place,
            window: Window::ALWAYS,
            floor: 9,
        }],
    };
    let low_floor = ScopeValue {
        reader: id("reader-late-low"),
        at: Moment(1000),
        sights: vec![Sight {
            place,
            window: Window::ALWAYS,
            floor: 0,
        }],
    };

    let search_hits = |view: &dyn View, scope: &ScopeValue, word: &str, target: &RowKey| {
        let q = Query {
            words: Some(word.into()),
            limit: 20,
            ..Query::default()
        };
        let idx_hit = crate::index::search(view, scope, &q)
            .iter()
            .any(|h| &h.row == target);
        let plain_hit = plain_search(view, scope, &q)
            .iter()
            .any(|f| &f.hit.row == target);
        assert_eq!(
            idx_hit, plain_hit,
            "index::search and plain_search must agree for {word}"
        );
        idx_hit
    };

    // Produce a real TABLE_ENTITY row E (level 1) and a real TABLE_DOCUMENT row op1 on a source store.
    let (src_store, mut src_handle) = Store::open_in_memory();
    let (entity, birth_batch) = put_entity_with_document(
        &src_store.snapshot(),
        &|_| true,
        &page,
        &cx(1, WriterClass::Human),
        NewEntity {
            origin: b"late-entity-origin/1".to_vec(),
            place,
            label: "dossier".into(),
            fields: Default::default(),
            level: 1,
            document: Some("base ".into()),
            source: Source::UserStated,
            written_from: vec![],
        },
    )
    .expect("birth source entity");
    apply(&mut src_handle, 1, birth_batch);
    let e_key = entity_key(entity);
    let head = DocumentId::head(entity);

    let r0 = read_at(&src_store.snapshot(), head, None).expect("read source");
    let (v1, op1_batch) = edit_text(
        &src_store.snapshot(),
        &page,
        &cx(2, WriterClass::Human),
        head,
        &r0.version,
        vec![TextChange {
            from: r0.cursor(r0.text.chars().count()),
            to: r0.cursor(r0.text.chars().count()),
            insert: "evidence".into(),
        }],
        Source::UserStated,
        &[],
    )
    .expect("source op1");
    apply(&mut src_handle, 2, op1_batch);
    let op1_key = op_key(entity, v1.heads[0]);
    let src_view = src_store.snapshot();
    let e_row = src_view.get(&e_key).expect("source E row");
    let e_body: EntityBody = crate::Body::body(&e_row).expect("decode E body");
    let op1_row = src_view.get(&op1_key).expect("source op1 row");

    enum ArrivalPath {
        IndexArrived,
        IndexArrivedMany,
        PutEntityRead,
    }

    for (path, label) in [
        (ArrivalPath::IndexArrived, "index_arrived"),
        (ArrivalPath::IndexArrivedMany, "index_arrived_many"),
        (ArrivalPath::PutEntityRead, "put_entity_read"),
    ] {
        let (store, mut handle) = Store::open_in_memory();
        handle.keep_index(LINEAGE_BY_SOURCE);

        // 1. Derived row D waits on missing TABLE_DOCUMENT row op1.
        let d_origin = format!("late-entity-derived/{label}");
        let new_d = NewRecord {
            place,
            text: "vermilion beacon".into(),
            fields: Default::default(),
            source: Source::Observed,
            level: 0,
            written_from: vec![op1_key.clone()],
            origin: d_origin.as_bytes().to_vec(),
            occurred: None,
        };
        let (_, d_batch) =
            put_record(&store.snapshot(), &record_kind, &cx(5, WriterClass::Human), new_d)
                .expect("put derived D");
        apply(&mut handle, 5, d_batch);
        let d_key = record_key(record_id(&KIND_RECORD, d_origin.as_bytes()));

        let before = store.snapshot();
        assert!(read_row(&before, &authorized, &d_key).is_none());
        assert!(!search_hits(&before, &authorized, "vermilion", &d_key));

        // 2. TABLE_DOCUMENT row op1 arrives BEFORE its owning TABLE_ENTITY row E.
        apply(
            &mut handle,
            10,
            Batch::new().put(Draft::new(
                op1_key.clone(),
                op1_row.kind.clone(),
                op1_row.place,
                op1_row.body.clone(),
            )),
        );
        apply(
            &mut handle,
            10,
            index_arrived(&store.snapshot(), &op1_key, &kind_reg),
        );

        let mid = store.snapshot();
        assert_eq!(
            lineage_of(&mid, &d_key).unwrap().sources.get(&op1_key),
            Some(&SourceMark::Unknown),
            "{label}: without owning E, op1 must remain unresolved (Unknown)"
        );
        assert!(read_row(&mid, &authorized, &d_key).is_none());
        assert!(!search_hits(&mid, &authorized, "vermilion", &d_key));

        // 3. Owning TABLE_ENTITY E lands in a later commit.
        match path {
            ArrivalPath::IndexArrived => {
                apply(
                    &mut handle,
                    20,
                    Batch::new().put(Draft::new(
                        e_key.clone(),
                        e_row.kind.clone(),
                        e_row.place,
                        e_row.body.clone(),
                    )),
                );
                apply(
                    &mut handle,
                    20,
                    index_arrived(&store.snapshot(), &e_key, &kind_reg),
                );
            }
            ArrivalPath::IndexArrivedMany => {
                apply(
                    &mut handle,
                    20,
                    Batch::new().put(Draft::new(
                        e_key.clone(),
                        e_row.kind.clone(),
                        e_row.place,
                        e_row.body.clone(),
                    )),
                );
                apply(
                    &mut handle,
                    20,
                    index_arrived_many(&store.snapshot(), std::slice::from_ref(&e_key), &kind_reg),
                );
            }
            ArrivalPath::PutEntityRead => {
                let put_batch = put_entity(
                    &store.snapshot(),
                    &page,
                    &cx(20, WriterClass::Human),
                    entity,
                    place,
                    &e_body,
                    &[],
                )
                .expect("put_entity E");
                apply(&mut handle, 20, put_batch);
            }
        }

        let after = store.snapshot();
        assert!(
            matches!(
                lineage_of(&after, &d_key).unwrap().sources.get(&op1_key),
                Some(SourceMark::Seen { level: 1, .. })
            ),
            "{label}: after E lands, op1 must resolve with E's level"
        );
        assert!(
            read_row(&after, &authorized, &d_key).is_some(),
            "{label}: authorized reader must read D after E lands"
        );
        assert!(
            read_row(&after, &low_floor, &d_key).is_none(),
            "{label}: low-floor reader below E's level must still be denied D"
        );
        assert!(
            search_hits(&after, &authorized, "vermilion", &d_key),
            "{label}: index::search must immediately return D after E lands"
        );
        assert!(
            !search_hits(&after, &low_floor, "vermilion", &d_key),
            "{label}: index::search must still hide D from low-floor reader"
        );
    }
}
