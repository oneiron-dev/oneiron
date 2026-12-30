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
