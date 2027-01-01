use super::*;
use crate::overlay::Overlay;
use crate::test_vault::*;
use core_memory::entity_key;
use core_memory::holders::holders_key;
use core_memory::shapes::TABLE_DOCUMENT;
use core_memory::{Lineage, SealCause, index as ix, lineage_draft, narrowed};
use core_rows::conversation::{
    ConversationBody, ConversationId, SessionId, TABLE_CONVERSATION, TABLE_TURN, TurnBody, TurnId,
    Within, conversation_key, turn_key,
};
use core_rows::document::DocumentId;
use core_rows::memory::NewEntity;
use core_rows::memory::{
    ByClocks, Filter, MemoryCalls, NewClaim, NewRecord, Query, Source, SourcesSeen, Stake,
    TABLE_CLAIM, TABLE_ENTITY, TABLE_RECORD, Writer, WriterClass,
};
use core_rows::readers::Readers;
use core_rows::scope::Axis;
use core_rows::store::Op;
use core_rows::store::{Change, Stamp};
use core_scope::disclosure::{DisclosureSurface::ViewerRead, Presence, Tier};
use core_scope::{Actor, ActorKind, log::History, roles::RoomRoles, room::RoomRoster};
use core_scope::{
    KIND_RELEASE, KIND_ROOM_ROSTER, ScopeValueRules, TABLE_RELEASE, TABLE_ROOM,
    disclosure::DisclosureProfile, placement::ReleaseRecord,
};
use core_store::Store;

impl Vault {
    fn write_note(&mut self, caller: Reader, when: u64, new: NewRecord) -> RowKey {
        let kind = self.tables.kinds.get(&NOTE).unwrap();
        let who = caller.id();
        let mut cx = context(when);
        cx.writer.id = who;
        let (rid, batch) = core_memory::put_record(&view(self, caller), kind, &cx, new).unwrap();
        self.apply_as(who, batch, when);
        RowKey::by_id(TABLE_RECORD, rid.0)
    }

    fn record(&mut self, place: Place, level: u8, text: &str) -> RowKey {
        self.write_note(owner(), 50, self.note(place, level, text))
    }

    fn release(
        &mut self,
        place: Place,
        label: &str,
        band: u8,
        profile: DisclosureProfile,
    ) -> RowKey {
        let derivative_id = id(label);
        let key = RowKey::by_id(TABLE_RELEASE, derivative_id);
        let release = ReleaseRecord {
            derivative_id,
            content_hash: id("hash"),
            bound_digest: id("digest"),
            sink: place,
            target_band: band,
            sources: vec![],
            disclosure_profile: profile,
            presence_notice: false,
        };
        self.apply(
            Batch::new().put(Draft::of(key.clone(), KIND_RELEASE, place, &release)),
            30,
        );
        key
    }
}

fn search(view: &NarrowedView, words: &str) -> Vec<(RowKey, u32)> {
    narrowed::plain_search(view, &query(words))
        .into_iter()
        .map(|f| (f.hit.row, f.hit.score.to_bits()))
        .collect()
}

fn index_given(view: &NarrowedView) -> Vec<(Name, Vec<u8>, Vec<u8>)> {
    ix::INDEX_TABLES
        .iter()
        .flat_map(|t| {
            view.scan(t, b"")
                .into_iter()
                .map(move |(k, row)| (t.clone(), k, row.body))
        })
        .collect()
}

fn seen(place: Place) -> SourceMark {
    SourceMark::Seen {
        place,
        written: Moment(20),
        level: level::PUBLIC,
    }
}

fn lineage(sources: impl IntoIterator<Item = (RowKey, SourceMark)>) -> Lineage {
    let sources: BTreeMap<_, _> = sources.into_iter().collect();
    Lineage {
        written_from: sources.keys().cloned().collect(),
        sources,
        sealed: None,
        kept_levels: BTreeMap::new(),
    }
}

fn raw(key: &RowKey, kind: Name, place: Place) -> Draft {
    Draft::new(key.clone(), kind, place, b"payload".to_vec())
}

fn projects_with_b_excluded() -> (Place, Place, Place, Reader) {
    let w = world("a");
    let project = |name| Place {
        project: Axis::One(id(name)),
        ..w
    };
    let b = project("proj-b");
    let grant = NarrowedGrantSight::new(core_decls::grant::Reach::At(w), vec![b]).unwrap();
    let bob = NarrowedReader::into_reader(ScopeValue::nothing(id("bob"), Moment(100)), vec![grant]);
    (w, project("proj-a"), b, bob)
}

fn run_sight(reader: &Reader, place: Option<Place>) -> run_sight::RunSight {
    run_sight::RunSight {
        places: place.map(|p| BTreeSet::from([p])),
        frozen_readers: vec![run_sight::FrozenReader::from_reader(reader, vec![])],
        incarnation: id("run"),
        case_sources: None,
    }
}
impl Vault {
    fn core(&self, reader: Reader) -> NarrowedView {
        NarrowedView::new(&read(self), BodyOf::Core, reader, vec![])
    }

    fn shared(&self, reader: Reader) -> NarrowedView {
        NarrowedView::new(&read(self), BodyOf::Core, owner(), vec![reader])
            .core_rows_seen_by_every_reader()
    }

    fn run(&self, reader: &Reader, place: Option<Place>) -> NarrowedView {
        self.core(owner()).with_run_sight(run_sight(reader, place))
    }

    fn stage_page(
        &self,
        name: &str,
        place: Place,
        text: Option<&str>,
        level: u8,
        written_from: Vec<RowKey>,
    ) -> (EntityId, Batch) {
        core_memory::put_entity_with_document(
            &self.store.snapshot(),
            &|_: &RowKey| true,
            self.tables.kinds.get(&PAGE).unwrap(),
            &context(10),
            NewEntity {
                origin: name.as_bytes().to_vec(),
                place,
                label: "Field notes".into(),
                fields: BTreeMap::new(),
                level,
                document: text.map(str::to_owned),
                source: Source::UserStated,
                written_from,
            },
        )
        .unwrap()
    }

    fn page(&mut self, name: &str, place: Place, text: Option<&str>, when: u64) -> EntityId {
        let (entity, batch) = self.stage_page(name, place, text, level::PUBLIC, vec![]);
        self.apply(batch, when);
        entity
    }

    fn edit(
        &self,
        when: u64,
        entity: EntityId,
        offset: usize,
        insert: &str,
        written_from: Vec<RowKey>,
    ) -> Batch {
        core_memory::edit_document(
            &self.store.snapshot(),
            self.tables.kinds.get(&PAGE).unwrap(),
            &context(when),
            entity,
            core_memory::DocumentChange {
                offset,
                remove: 0,
                insert: insert.into(),
                source: Source::UserStated,
                written_from,
            },
        )
        .unwrap()
    }

    fn edit_at(
        &self,
        entity: EntityId,
        offset: usize,
        insert: &str,
        place: Place,
    ) -> (Batch, Draft) {
        let mut batch = self.edit(10, entity, offset, insert, vec![]);
        let edit = batch
            .wants
            .iter_mut()
            .find_map(|want| match want {
                Want::Put(draft) if draft.key.table == TABLE_DOCUMENT => Some(draft),
                _ => None,
            })
            .expect("document edit");
        edit.place = place;
        let changed = edit.clone();
        (batch, changed)
    }

    fn edits(&self, entity: EntityId) -> Vec<Op> {
        self.store
            .snapshot()
            .scan(&TABLE_DOCUMENT, &entity.0.to_stored())
            .into_iter()
            .map(|(k, row)| Op::Put {
                key: RowKey::new(TABLE_DOCUMENT, k),
                row,
            })
            .collect()
    }

    fn archive_page(&mut self, entity: EntityId, when: u64) -> (RowKey, Vec<Op>) {
        let key = entity_key(entity);
        let snap = self.store.snapshot();
        let mut carried = vec![Op::Put {
            key: key.clone(),
            row: snap.get(&key).unwrap(),
        }];
        carried.extend(self.edits(entity));
        self.apply(
            core_memory::archive(&snap, &context(10), &key).unwrap(),
            when,
        );
        (core_memory::archive_key_of(&key), carried)
    }
}

fn stage(view: &dyn View, batch: Batch) -> Overlay<'_> {
    let mut over = Overlay::new(view);
    over.take_in(batch);
    over
}

#[track_caller]
fn assert_doc(view: &dyn View, scope: &ScopeValue, entity: EntityId, text: Option<&str>) {
    assert_eq!(view.document_admitted(entity), text.is_some());
    assert_eq!(
        core_memory::read_document(view, scope, entity).as_deref(),
        text
    );
    let head = core_memory::read_document_at(view, scope, DocumentId::head(entity), None);
    assert_eq!(head.map(|doc| doc.text).as_deref(), text);
}

#[test]
fn withheld_edits_hide_the_document_but_a_truly_empty_page_reads_as_empty() {
    let mut v = vault();
    let (w, a, b, bob) = projects_with_b_excluded();
    let other = world("b");
    let source = v.record(b, level::PUBLIC, "secret b");
    let cited = v.page("cited", a, Some("alpha"), 10);
    v.apply(v.edit(10, cited, 5, " + bravo", vec![source]), 20);
    let remote = v.page("remote", a, Some("alpha"), 10);
    v.apply(v.edit_at(remote, 5, " + wb", other).0, 20);
    let empty = v.page("empty", a, None, 30);

    let scope = owner().value_over(&BTreeSet::from([w.world, other.world]));
    for (cv, hidden) in [
        (v.run(&bob, None), cited),
        (v.run(&owner(), Some(a)), cited),
        (v.shared(person("bob", &[w], level::RESTRICTED)), remote),
        (v.shared(bob), remote),
    ] {
        assert!(cv.get(&entity_key(hidden)).is_some());
        assert_doc(&cv, &scope, hidden, None);
        assert_doc(&cv, &scope, empty, Some(""));
    }
}

#[test]
fn staged_pages_and_edits_must_clear_the_existing_prefix_and_their_own_sources() {
    let mut v = vault();
    let (w, a, b, reader) = projects_with_b_excluded();
    let source = v.record(b, level::PUBLIC, "secret b");
    let live = v.page("existing", a, Some("base text"), 10);
    let withheld = v.page("withheld", a, Some("public"), 15);
    v.apply(
        v.edit(10, withheld, 6, " + secret", vec![source.clone()]),
        16,
    );
    let (new, open) = v.stage_page("staged", a, Some("staged alpha"), level::PUBLIC, vec![]);
    let (excluded, hidden) = v.stage_page("excluded", b, Some("secret"), level::PUBLIC, vec![]);
    let (mixed, citing) = v.stage_page(
        "mixed",
        a,
        Some("leaked bravo"),
        level::PUBLIC,
        vec![source.clone()],
    );

    let scope = reader.value_for_core_context(&w);
    let cv = v.core(reader);
    let run = v.run(&owner(), Some(a));
    let all = owner().value_over(&BTreeSet::from([w.world]));
    for (view, scope) in [(&cv, &scope), (&run, &all)] {
        assert!(!view.document_admitted(new));
        assert_doc(&stage(view, open.clone()), scope, new, Some("staged alpha"));
        assert_doc(&stage(view, hidden.clone()), scope, excluded, None);
    }
    for (entity, edit) in [
        (mixed, citing),
        (live, v.edit(10, live, 9, " + bravo", vec![source])),
        (withheld, v.edit(10, withheld, 0, "prefix ", vec![])),
    ] {
        assert_doc(&stage(&cv, edit), &scope, entity, None);
    }
}

#[test]
fn input_only_runs_can_read_their_new_pages_but_cannot_edit_around_a_missing_input() {
    let mut v = vault();
    let (w, a, b, bob) = projects_with_b_excluded();
    let input = v.page("input", a, Some("allowed existing"), 10);
    let old = v.page("old", a, Some("hidden existing"), 11);
    let text = "staged under inputs-only";
    let (new, open) = v.stage_page("new", a, Some(text), level::PUBLIC, vec![]);
    let (excluded, hidden) = v.stage_page("excluded", b, Some("secret"), level::PUBLIC, vec![]);
    let inputs = inputs::InputsOnly::default().given([entity_key(input)]);
    let scope = bob.value_for_core_context(&w);
    let restricted = v.core(bob).with_inputs_only(inputs.clone());
    let own = v.core(owner()).with_inputs_only(inputs);
    let all = owner().value_over(&BTreeSet::from([w.world]));
    for (cv, scope) in [(&own, &all), (&restricted, &scope)] {
        assert!(cv.document_admitted(input));
        assert!(!cv.document_admitted(old));
        assert!(!cv.document_admitted(new));
        assert_doc(&stage(cv, open.clone()), scope, new, Some(text));
        assert_eq!(
            core_memory::text_ops::read_written(cv, &open, new)
                .unwrap()
                .text,
            text
        );
        assert_doc(
            &stage(cv, v.edit(10, old, 0, "extra ", vec![])),
            scope,
            old,
            None,
        );
        assert_doc(
            &stage(cv, Batch::new().delete(entity_key(input))),
            scope,
            input,
            None,
        );
    }
    assert_doc(&stage(&restricted, hidden), &scope, excluded, None);
}

#[test]
fn restoring_an_archived_and_deleted_page_requires_both_tombstones() {
    let mut v = vault();
    let (w, a, ..) = projects_with_b_excluded();
    let text = "restored document body";
    let page = v.page("archived", a, Some(text), 10);
    let (archive, carried) = v.archive_page(page, 20);
    let deleted = delete_mark(&entity_key(page), PAGE, w, 21);
    let mark = deleted.key.clone();
    v.apply(Batch::new().put(deleted), 21);
    for key in [&archive, &mark] {
        assert!(v.store.snapshot().get(key).is_some());
    }
    let scope = owner().value_over(&BTreeSet::from([w.world]));
    let both = Batch::new().delete(archive.clone()).delete(mark.clone());
    for cv in [
        v.run(&owner(), Some(a)),
        v.shared(person("bob", &[w], level::RESTRICTED)),
    ] {
        assert_doc(&cv, &scope, page, None);
        assert!(stage(&cv, both.clone()).document_admitted(page));
        for (deletes, expected) in [
            (Batch::new().delete(archive.clone()), None),
            (Batch::new().delete(mark.clone()), None),
            (both.clone(), Some(text)),
        ] {
            let mut restored = Overlay::new(&cv);
            restored.lay(&carried);
            restored.take_in(deletes);
            assert_doc(&restored, &scope, page, expected);
        }
    }
}

#[test]
fn deleting_an_excluded_edit_or_its_lineage_restores_the_remaining_text() {
    let mut v = vault();
    let (w, a, b, reader) = projects_with_b_excluded();
    let source = v.record(b, level::PUBLIC, "secret b");
    let page = v.page("excluded edit", a, Some("alpha"), 10);
    let original = v.edits(page);
    let (edit, excluded) = v.edit_at(page, 5, " + secret", b);
    v.apply(edit, 20);
    let cited = v.page("excluded source", a, Some("clean"), 30);
    let edit = v.edit(10, cited, 5, " + cited", vec![source]);
    let mut drop_lineage = Batch::new();
    for want in &edit.wants {
        if let Want::Put(draft) = want
            && draft.key.table == core_memory::shapes::TABLE_LINEAGE
        {
            drop_lineage = drop_lineage.delete(draft.key.clone());
        }
    }
    assert!(!drop_lineage.is_empty());
    v.apply(edit, 40);
    let scope = reader.value_for_core_context(&w);
    let cv = v.core(reader);
    for (entity, carry, drop, text) in [
        (page, original, Batch::new().delete(excluded.key), "alpha"),
        (cited, v.edits(cited), drop_lineage, "clean + cited"),
    ] {
        assert_doc(&cv, &scope, entity, None);
        let removed = stage(&cv, drop.clone());
        assert!(removed.document_admitted(entity));
        assert!(core_memory::read_document(&removed, &scope, entity).is_some());
        let mut restored = Overlay::new(&cv);
        restored.lay(&carry);
        restored.take_in(drop);
        assert_doc(&restored, &scope, entity, Some(text));
    }
}

#[test]
fn nested_overlays_preserve_inner_restores_and_outer_puts_and_deletes_win() {
    let mut v = vault();
    let (w, a, b, reader) = projects_with_b_excluded();
    let live = v.page("live", a, Some("base text"), 10);
    let archived = v.page("archived", a, Some("archived text"), 11);
    let (archive, carried) = v.archive_page(archived, 12);
    let edited = v.page("edited", a, Some("clean"), 13);
    let (edit, excluded) = v.edit_at(edited, 5, " + secret", b);
    v.apply(edit, 14);
    let (staged, bad) = v.edit_at(live, 9, " + bad", b);
    let (new, put) = v.stage_page("new", a, Some("nested new body"), level::PUBLIC, vec![]);
    let scope = reader.value_for_core_context(&w);
    let cv = v.core(reader);
    let all = owner().value_over(&BTreeSet::from([w.world]));
    let run = v.run(&owner(), Some(a));

    let inner = stage(&cv, staged);
    assert_doc(&inner, &scope, live, None);
    let outer = stage(&inner, Batch::new().delete(bad.key));
    assert_doc(&outer, &scope, live, Some("base text"));

    let restore = Batch::new().delete(archive);
    let deleted = stage(&run, restore.clone());
    assert!(Overlay::new(&deleted).document_admitted(archived));
    let mut inner = Overlay::new(&run);
    inner.lay(&carried);
    inner.take_in(restore);
    assert!(inner.document_admitted(archived));
    assert_doc(&Overlay::new(&inner), &all, archived, Some("archived text"));

    for (base, scope) in [(&cv, &scope), (&v.core(owner()), &all)] {
        let inner = stage(base, put.clone());
        assert!(inner.document_admitted(new));
        let outer = stage(&inner, Batch::new().delete(entity_key(new)));
        assert_doc(&outer, scope, new, None);
    }
    let inner = stage(&cv, Batch::new().delete(excluded.key.clone()));
    assert!(inner.document_admitted(edited));
    assert_doc(
        &stage(&inner, Batch::new().put(excluded)),
        &scope,
        edited,
        None,
    );
}

impl Vault {
    fn draft(&self, key: &RowKey) -> Draft {
        let row = self.store.snapshot().get(key).unwrap();
        Draft::new(key.clone(), row.kind, row.place, row.body)
    }

    fn readers(&self, key: &RowKey, names: &[&str]) -> Draft {
        self.draft(key)
            .with_readers(Some(Readers::named(names.iter().map(|name| id(name)))))
    }
}

#[track_caller]
fn assert_caller_sight(view: &NarrowedView, key: &RowKey, allowed: bool) {
    let scope = view.callers_value(key).expect("known row has a scope");
    assert_eq!(!scope.sights.is_empty(), allowed, "{key:?}");
}

#[track_caller]
fn assert_probe(view: &dyn View, key: &RowKey, allowed: bool) {
    assert_eq!(
        view.row_admitted_for_all_holders(key),
        Some(allowed),
        "{key:?}"
    );
}

#[test]
fn nested_probes_apply_tombstones_restores_and_reader_changes_without_serving_a_row() {
    let mut v = vault();
    let w = world("a");
    let live = v.record(w, level::PUBLIC, "live");
    let archived = v.record(w, level::PUBLIC, "archived");
    let marked = v.record(w, level::PUBLIC, "marked");
    v.apply(
        core_memory::archive(&v.store.snapshot(), &context(10), &archived).unwrap(),
        20,
    );
    let deleted = delete_mark(&marked, NOTE, w, 21);
    let mark = deleted.key.clone();
    v.apply(Batch::new().put(deleted), 21);
    let restore = Batch::new()
        .delete(core_memory::archive_key_of(&archived))
        .delete(mark);
    let view = || {
        NarrowedView::new(
            &read(&v),
            BodyOf::Core,
            owner(),
            vec![person("bob", &[w], level::PUBLIC)],
        )
        .judging_writes_by(&[true, true])
    };
    let restrict = |key| Batch::new().put(v.readers(key, &["owner"]));
    for cv in [view(), view().core_rows_seen_by_every_reader()] {
        assert_probe(&cv, &live, true);
        let tomb = stage(&cv, Batch::new().delete(live.clone()));
        assert_probe(&tomb, &live, false);
        assert_probe(&Overlay::new(&tomb), &live, false);
        assert_probe(&stage(&tomb, Batch::new().put(v.draft(&live))), &live, true);
        let restored = stage(&cv, restore.clone());
        for key in [&archived, &marked] {
            assert_probe(&cv, key, false);
            assert_probe(&restored, key, true);
            assert_probe(&Overlay::new(&restored), key, true);
        }
        assert_probe(&stage(&restored, restrict(&archived)), &archived, false);
        let private = stage(&cv, restrict(&live));
        assert_probe(&private, &live, false);
        let widen = Batch::new().put(v.readers(&live, &["owner", "bob"]));
        assert_probe(&stage(&private, widen), &live, true);
        assert!(cv.served().is_empty() && cv.weighed().is_empty());
    }
    let cv = view().with_inputs_only(inputs::InputsOnly::default().given([archived]));
    assert_probe(&cv, &live, false);
    let mut draft = v.draft(&live);
    draft.key = RowKey::new(TABLE_RECORD, b"new".to_vec());
    let new = draft.key.clone();
    let over = stage(&cv, Batch::new().put(draft));
    assert_probe(&over, &new, true);
    assert_probe(&over, &live, false);
    assert!(cv.served().is_empty());
}

fn query(words: &str) -> Query {
    Query {
        words: Some(words.into()),
        tables: vec![TABLE_RECORD],
        limit: 10,
        ..Query::default()
    }
}

#[test]
fn word_search_and_index_probes_omit_reader_and_holder_lists_even_when_both_are_named() {
    let mut v = vault();
    let w = world("a");
    let plain = v.record(w, level::PUBLIC, "beryl plain control");
    let mut denied = Vec::new();
    let mut restrictions = Batch::new();
    for band in [level::PUBLIC, level::SEALED] {
        let readers = v.record(w, band, &format!("beryl readers {band}"));
        let holders = v.record(w, band, &format!("beryl holders {band}"));
        let both = ["owner", "bob"];
        restrictions = restrictions
            .put(v.readers(&readers, &both))
            .put(held(&holders, w, &both));
        denied.extend([readers, holders]);
    }
    v.apply(restrictions, 60);
    let bob = person("bob", &[w], level::PUBLIC);
    let mut timed = scope_for("bob", &[w], level::PUBLIC);
    timed.sights[0].window = Window {
        from: Some(Moment(1)),
        until: Some(Moment(200)),
    };
    let timed = Reader::Value(timed);
    let inputs =
        inputs::InputsOnly::default().given([plain.clone(), denied[0].clone(), denied[1].clone()]);
    let run = run_sight(&bob, None);
    let scope = owner().value_over(&BTreeSet::from([w.world]));
    let term = ix::term_id("beryl");
    for judges in [[true, true], [true, false]] {
        let shared = |bob| v.shared(bob).judging_writes_by(&judges);
        for cv in [
            shared(timed.clone()),
            shared(bob.clone()).with_run_sight(run.clone()),
            shared(bob.clone()).with_inputs_only(inputs.clone()),
            v.core(owner()).core_rows_seen_by_every_reader(),
        ] {
            for (table, prefix) in [
                (ix::TABLE_POSTING, term.to_stored().to_vec()),
                (ix::TABLE_ROW, vec![]),
            ] {
                let keys: BTreeSet<_> = cv
                    .probe_search_index_scan(&table, &prefix)
                    .into_iter()
                    .map(|(key, _)| key)
                    .collect();
                for row in denied.iter().chain([&plain]) {
                    let key = if table == ix::TABLE_ROW {
                        RowKey::new(table.clone(), ix::encode_row_key(row))
                    } else {
                        ix::posting_key(&term, &ix::encode_row_key(row))
                    };
                    let visible = row == &plain;
                    assert_eq!(keys.contains(&key.key), visible);
                    assert_eq!(cv.probe_search_index_get(&key).is_some(), visible);
                    if !visible {
                        assert_eq!(cv.get(&key), None);
                    }
                }
            }
            assert!(cv.served().is_empty());
            let mut hits = Vec::new();
            cv.find_words(&query("beryl"), Some(&scope), &mut |hit| {
                hits.push(hit.row);
                true
            })
            .unwrap();
            assert_eq!(hits, [plain.clone()]);
        }
    }
}

#[test]
fn frozen_readers_follow_staged_changes_to_both_reader_and_holder_lists() {
    let mut v = vault();
    let w = world("a");
    let open = v.record(w, level::PUBLIC, "garnet open");
    let readers = v.record(w, level::PUBLIC, "garnet readers");
    let holders = v.record(w, level::PUBLIC, "garnet holders");
    let only = ["owner"];
    let both = ["owner", "carol"];
    v.apply(
        Batch::new()
            .put(v.readers(&readers, &only))
            .put(held(&holders, w, &only)),
        60,
    );
    let cv = v.run(&person("carol", &[w], level::PUBLIC), None);
    for (row, public, change) in [
        (&open, true, Batch::new().put(v.readers(&open, &only))),
        (&open, true, Batch::new().put(held(&open, w, &only))),
        (
            &readers,
            false,
            Batch::new().put(v.readers(&readers, &both)),
        ),
        (&readers, false, Batch::new().put(v.draft(&readers))),
        (&holders, false, Batch::new().delete(holders_key(&holders))),
        (&holders, false, Batch::new().put(held(&holders, w, &both))),
    ] {
        assert_probe(&cv, row, public);
        assert_probe(&stage(&cv, change), row, !public);
    }
    assert!(cv.served().is_empty());
}

fn ann() -> Reader {
    person("ann", &[world("a")], level::PRIVATE)
}

fn late_reader() -> Reader {
    let mut scope = scope_for("late", &[world("a")], level::PRIVATE);
    scope.sights[0].window.from = Some(Moment(51));
    Reader::Value(scope)
}

fn served(view: &NarrowedView) -> BTreeSet<RowKey> {
    view.served().into_iter().map(|s| s.key).collect()
}

fn harbours() -> (Vault, Vault, RowKey, RowKey) {
    let (mut with, mut without) = (vault(), vault());
    for v in [&mut with, &mut without] {
        for text in [
            "the harbour lights",
            "harbour cranes and harbour gulls",
            "a quiet street",
        ] {
            v.record(world("a"), level::PRIVATE, text);
        }
    }
    let other = with.record(world("b"), level::PRIVATE, "harbour of another world");
    let above = with.record(world("a"), level::RESTRICTED, "harbour above her floor");
    (with, without, other, above)
}

#[test]
fn a_row_the_caller_may_not_see_adds_nothing_to_a_hit_a_count_or_a_score() {
    let (mut with, without, other, _) = harbours();
    with.record(
        world("a"),
        level::RESTRICTED,
        "a second harbour above her floor",
    );
    let (a, b) = (view(&with, ann()), view(&without, ann()));
    for words in ["harbour", "harbour street"] {
        assert_eq!(search(&a, words), search(&b, words));
    }
    assert_eq!(index_given(&a), index_given(&b));
    assert!(with.store.snapshot().scan(&ix::TABLE_COUNT, b"").is_empty());
    let all = search(&view(&with, owner()), "harbour");
    assert_eq!(all.len(), 5);
    assert!(all.iter().any(|(key, _)| *key == other));
}

#[test]
fn core_view_bound_to_every_reader_search_words_excludes_hidden_facets_from_hits_and_scores() {
    let (with, without, other, above) = harbours();
    let worlds = BTreeSet::from([world("a").world, world("b").world]);
    let scope = owner().value_over(&worlds);
    let q = query("harbour");
    let hits = |v: &NarrowedView| {
        ix::search(v, &scope, &q)
            .into_iter()
            .map(|h| (h.row, h.score.to_bits()))
            .collect::<Vec<_>>()
    };
    let (a, b) = (with.shared(ann()), without.shared(ann()));
    assert!(with.store.snapshot().word_index().is_some());
    assert!(without.store.snapshot().word_index().is_some());
    let visible = hits(&a);
    assert_eq!(visible.len(), 2);
    assert_eq!(visible, hits(&b));
    a.find_words(&q, Some(&scope), &mut |_| true).unwrap();
    assert_eq!(served(&a), served(&b));
    let hidden = [shown_id(&other), shown_id(&above)];
    assert!(
        a.served()
            .iter()
            .all(|s| s.place == world("a") && s.key != other && s.key != above)
    );
    assert!(
        a.shown().iter().all(|s| s.place == world("a")
            && s.level <= level::PRIVATE
            && !hidden.contains(&s.row))
    );

    let late = with.shared(late_reader());
    assert!(hits(&late).is_empty());
    assert!(late.served().is_empty());
    let all = hits(&NarrowedView::new(
        &read(&with),
        BodyOf::Core,
        owner(),
        vec![ann()],
    ));
    assert_eq!(all.len(), 4);
    for hidden in [other, above] {
        assert!(all.iter().any(|(k, _)| *k == hidden));
    }
}

#[test]
fn a_kept_corpus_is_not_given_to_another_reader() {
    let (mut kept, mut fresh) = (vault(), vault());
    for v in [&mut kept, &mut fresh] {
        v.record(world("a"), level::PRIVATE, "the harbour lights");
        v.record(
            world("a"),
            level::PRIVATE,
            "harbour cranes and harbour gulls over a quiet street",
        );
        v.record(world("b"), level::PRIVATE, "harbour of another world");
    }
    let first = search(&view(&kept, ann()), "harbour");
    assert_eq!(first.len(), 2);
    assert_eq!(search(&view(&kept, ann()), "harbour"), first);
    assert_eq!(
        search(&view(&kept, owner()), "harbour"),
        search(&view(&fresh, owner()), "harbour")
    );
}

#[test]
fn kept_sum_key_separates_core_every_reader_and_packs_on_the_way() {
    let mut v = vault();
    let a = v.record(world("a"), level::PRIVATE, "world a");
    let b = v.record(world("b"), level::PRIVATE, "world b");
    let members = ["owner", "ann"];
    v.apply(
        Batch::new()
            .put(v.readers(&a, &members))
            .put(v.readers(&b, &members)),
        50,
    );
    let state = read(&v);
    let core = || NarrowedView::new(&state, BodyOf::Core, owner(), vec![ann()]);
    let pack = |on_way| {
        NarrowedView::new(&state, BodyOf::Pack(NOTES), owner(), vec![ann()])
            .with_packs_on_the_way(&[false, on_way])
    };
    let cases = || {
        [
            core(),
            core().core_rows_seen_by_every_reader(),
            pack(false),
            pack(true),
        ]
    };
    let mut expected = vec![];
    for (i, view) in cases().into_iter().enumerate() {
        assert_eq!(view.kept(b"sum"), None);
        assert!(view.served().is_empty());
        let rows = view.scan(&TABLE_RECORD, b"");
        if i < 2 {
            let keys = if i == 0 {
                BTreeSet::from([a.clone(), b.clone()])
            } else {
                BTreeSet::from([a.clone()])
            };
            assert_eq!(rows.len(), keys.len());
            assert_eq!(served(&view), keys);
        }
        expected.push(served(&view));
        view.keep(b"sum", &[i as u8]);
    }
    for (i, view) in cases().into_iter().enumerate() {
        assert_eq!(view.kept(b"sum"), Some(vec![i as u8]));
        assert_eq!(served(&view), expected[i]);
    }
}

/// An id is shown by its first six bytes: two projects that share them are still two.
#[test]
fn a_kept_sum_is_not_given_to_a_sight_whose_ids_only_look_the_same() {
    let p = id("project");
    let mut stored = p.to_stored();
    stored[7] ^= 1;
    let q = Id::from_stored(&stored).unwrap();
    assert_eq!(format!("{p:?}"), format!("{q:?}"));
    let [in_p, in_q] = [p, q].map(|project| Place { project: Axis::One(project), ..world("a") });
    let mut v = vault();
    let note = v.record(in_q, level::PRIVATE, "a heron");
    let held = v.readers(&note, &["ann"]);
    v.apply(Batch::new().put(held), 50);
    let seen_in = |place: Place| view(&v, person("ann", &[place], level::PRIVATE));
    // Each way round: what is kept for one is asked for by the other.
    for (what, first, second) in [(b"one", in_p, in_q), (b"two", in_q, in_p)] {
        let view = seen_in(first);
        assert_eq!(view.kept(what), None);
        let found = view.scan(&TABLE_RECORD, b"").len();
        assert_eq!(found, usize::from(first == in_q));
        view.keep(what, &[found as u8]);
        assert_eq!(seen_in(first).kept(what), Some(vec![found as u8]));
        let other = seen_in(second);
        assert_eq!(other.kept(what), None);
        assert!(other.served().is_empty());
    }
}

/// A read that cannot be given answers as if nothing were there, and says so beside the answer. A sum of such reads
/// is not kept for the moments after, in which the same rows stand and read.
#[test]
fn a_sum_of_a_scan_that_failed_is_not_kept() {
    let folder = tempfile::tempdir().unwrap();
    let mut v = vault();
    let key = Arc::new(core_secret::FileKey::generate());
    (v.store, v.write) = Store::open(folder.path(), key, "test").unwrap();
    v.write.set_kinds(&v.tables.kinds).unwrap();
    let note = v.record(world("home"), level::PRIVATE, "a heron");
    let sum = |view: &NarrowedView, break_off: &mut dyn FnMut()| {
        assert_eq!(view.kept(b"sum"), None);
        break_off();
        let found = view.scan(&TABLE_RECORD, b"").len();
        view.keep(b"sum", &[found as u8]);
        found
    };
    // A moment taken before an erase gives nothing after it.
    let failed = view(&v, owner());
    let found = sum(&failed, &mut || {
        v.write.compact_erasing(0).unwrap();
    });
    assert_eq!(found, 0);
    assert!(failed.fault().is_some());

    let healthy = view(&v, owner());
    assert_eq!(sum(&healthy, &mut || ()), 1);
    assert!(healthy.fault().is_none() && healthy.get(&note).is_some());
    assert_eq!(view(&v, owner()).kept(b"sum"), Some(vec![1]));
}

fn clock_rows(v: &mut Vault, origin: Vec<u8>, when: u64) -> (RowKey, RowKey) {
    let home = world("home");
    let entity = core_memory::entity_id(&PAGE, &origin);
    let key = v.write_note(
        owner(),
        when,
        NewRecord {
            origin,
            ..v.note(home, level::PRIVATE, "a heron")
        },
    );
    let page = EntityBody::new(PAGE, "a page");
    (key, v.put_entity(entity, page, home, when))
}

fn clock_filter() -> Filter {
    Filter {
        inside: Some(world("home")),
        written: Window {
            from: Some(Moment(20)),
            until: None,
        },
        ..Filter::default()
    }
}

#[test]
fn a_read_by_the_clocks_serves_no_row_from_before_its_window_nor_past_its_cut() {
    let mut v = vault();
    let (notes, pages): (Vec<_>, Vec<_>) = [10_u64, 20, 30, 40]
        .into_iter()
        .map(|t| clock_rows(&mut v, t.to_be_bytes().to_vec(), t))
        .unzip();
    let filter = clock_filter();
    let by = ByClocks {
        holds: None,
        last_written_first: true,
    };
    for (table, keys) in [(TABLE_RECORD, notes), (TABLE_ENTITY, pages)] {
        let last_first: Vec<RowKey> = keys.into_iter().skip(1).rev().collect();
        for limit in [0, 2] {
            let view = view(&v, owner());
            let given = view
                .memory()
                .read_by_clocks(&view, &table, &filter, &by, limit);
            let mut given: Vec<RowKey> = given.into_iter().map(|seen| seen.key).collect();
            let kept = if limit == 0 { 3 } else { limit };
            assert_eq!(given, last_first[..kept], "{table}, at most {limit}");
            given.sort();
            let served: Vec<RowKey> = view.served().into_iter().map(|row| row.key).collect();
            assert_eq!(
                served, given,
                "{table}: what was handed over, and nothing else"
            );
        }
    }
}

#[test]
fn a_read_is_cut_at_any_look_at_the_clock_and_what_it_gave_is_recorded_as_served() {
    use std::sync::atomic::{AtomicU64, Ordering};
    const ROWS: usize = ROWS_A_LOOK + 12;
    let mut v = vault();

    let rows = (0..ROWS).map(|n| clock_rows(&mut v, format!("origin {n}").into_bytes(), 50));
    let (note, _) = rows.last().unwrap();
    let filter = clock_filter();
    let list = |view: &NarrowedView, table: Name, last_written_first| -> Vec<RowKey> {
        let by = ByClocks {
            holds: None,
            last_written_first,
        };
        let given = view.memory().read_by_clocks(view, &table, &filter, &by, 0);
        given.into_iter().map(|seen| seen.key).collect()
    };
    let query = Query {
        words: Some("heron".into()),
        ..Query::default()
    };
    type Reads<'a> = &'a dyn Fn(&NarrowedView) -> Vec<RowKey>;
    let reads: [(&str, Reads<'_>); 5] = [
        ("records in key order", &|view| {
            list(view, TABLE_RECORD, false)
        }),
        ("records, the last first", &|view| {
            list(view, TABLE_RECORD, true)
        }),
        ("entities, by the order Memory keeps", &|view| {
            list(view, TABLE_ENTITY, true)
        }),
        ("a search over the index rows", &|view| {
            let found = narrowed::plain_search(view, &query);
            found.into_iter().map(|found| found.hit.row).collect()
        }),
        ("a search over the packed index", &|view| {
            let found = view.memory().plain_search(view, &query);
            found.into_iter().map(|found| found.hit.row).collect()
        }),
    ];
    for (name, read) in reads {
        let mut cut: Vec<Vec<RowKey>> = Vec::new();
        let whole = loop {
            let (view, looks) = (view(&v, owner()), AtomicU64::new(0));
            let clock = Arc::new(move || looks.fetch_add(1, Ordering::Relaxed));
            view.end_reads_at(clock, cut.len() as u64);
            let given = read(&view);
            if !view.reads_were_cut() {
                break given;
            }
            view.get(&note).expect("one row is read whatever the time");

            let served = served(&view);
            assert!(served.contains(&note), "{name}: read after the cut");
            assert!(given.iter().all(|key| served.contains(key)), "{name}");
            cut.push(given);
        };
        assert_eq!(whole.len(), ROWS, "{name}");
        assert_eq!(whole, read(&view(&v, owner())), "{name}: no deadline");
        let known: BTreeSet<&RowKey> = whole.iter().collect();
        let only_known = |given: &Vec<RowKey>| given.iter().all(|key| known.contains(key));
        assert!(cut.iter().all(only_known), "{name}: rows of the whole");
        let a_part = |given: &Vec<RowKey>| !given.is_empty() && given.len() < ROWS;
        assert!(cut.iter().any(a_part), "{name}: some look finds a part");
    }
}

#[test]
fn a_timed_index_probe_can_stop_between_pages_of_only_staged_rows() {
    use std::sync::atomic::{AtomicU64, Ordering};
    let v = vault();
    let table = ix::TABLE_VECTOR_NODE;
    let node = ix::NodeEntry { neighbours: vec![] };
    let batch = (0..=ROWS_A_LOOK).fold(Batch::new(), |batch, n| {
        let key = RowKey::new(table.clone(), n.to_be_bytes());
        batch.put(Draft::of(key, table.clone(), world("a"), &node))
    });
    for (end, count, complete) in [(2, ROWS_A_LOOK, false), (3, ROWS_A_LOOK + 1, true)] {
        let base = v.core(owner());
        let ticks = AtomicU64::new(0);
        base.end_reads_at(Arc::new(move || ticks.fetch_add(1, Ordering::Relaxed)), end);
        let view = stage(&base, batch.clone());
        let mut seen = 0;
        let done = view.probe_search_index_scan_in_time(&table, b"", &mut |_| seen += 1);
        assert_eq!((done, seen, base.reads_were_cut()), (complete, count, !complete));
        assert!(served(&base).is_empty());
    }
}

#[test]
fn a_scan_for_a_body_under_a_passed_deadline_hands_the_same_rows_as_with_none() {
    const ROWS: usize = 100;
    let mut v = vault();
    for _ in 0..ROWS {
        v.record(world("home"), level::PRIVATE, "a heron");
    }
    let (with_none, passed) = (view(&v, owner()), view(&v, owner()));
    passed.end_reads_at(Arc::new(|| 1), 0);
    for table in [TABLE_RECORD, ix::TABLE_DOCUMENT] {
        let whole = with_none.scan(&table, b"");
        assert_eq!(whole.len(), ROWS, "{table}");
        assert_eq!(passed.scan(&table, b""), whole, "{table}: a scan");
        let range = passed.scan_range(&table, b"", None, ROWS);
        assert_eq!(range, whole, "{table}: a range");
    }
    assert!(!passed.reads_were_cut());
}

#[test]
fn archiving_a_restricted_row_removes_its_index_list_without_serving_it() {
    let mut v = vault();
    let here = world("a");
    let key = v.record(here, level::PRIVATE, "harbour");
    let list = RowKey::new(ix::TABLE_ROW, ix::encode_row_key(&key));

    v.apply(Batch::new().put(v.readers(&key, &["owner"])), 50);
    assert!(v.store.snapshot().get(&list).is_some());

    let cx = context(100);
    let other = view(&v, person("other", &[here], level::PRIVATE));
    let act = view(&v, owner());
    assert!(other.memory().archive(&act, &cx, &key).is_err());
    assert!(act.get(&list).is_none());
    let batch = act.memory().archive(&other, &cx, &key).unwrap();
    assert!(!act.served().iter().any(|served| served.key == list));

    v.apply(batch, 50);
    assert!(v.store.snapshot().get(&list).is_none());
}

#[test]
fn a_reverse_lineage_walk_records_the_scan_but_only_a_direct_read_uses_the_side_row() {
    let mut v = vault();
    let here = world("a");
    let source = v.record(here, level::PRIVATE, "report");
    let note = v.record(here, level::PRIVATE, "summary");
    let base = v.store.snapshot();
    let lineage = core_memory::lineage_for(&base, std::slice::from_ref(&source)).unwrap();
    let side = lineage_draft(&note, here, &lineage);
    let key = side.key.clone();

    v.apply(Batch::new().put(side), 50);
    let act = v.core(owner());
    assert!(!act.weighs(true));
    assert!(act.weighs(true));
    assert!(act.weighs(false));
    act.get(&source).unwrap();
    assert!(act.weighed().contains(&source));
    assert!(act.weighs(false));
    assert!(!act.weighs(false));
    act.get(&source).unwrap();
    assert!(act.weighed().is_empty());

    let walk = || core_memory::lineage::written_from(&act, &note);
    assert!(walk().is_empty());
    assert!(act.served().iter().any(|row| row.key == key));
    assert!(act.weighed().contains(&key));
    act.get(&key).unwrap();
    assert!(walk().is_empty());
    assert!(!act.weighed().contains(&key));
}

#[test]
fn a_core_view_bound_to_every_reader_gives_and_serves_only_rows_each_reader_may_be_shown() {
    let mut v = vault();

    let seen = v.record(world("a"), level::PRIVATE, "the harbour lights");
    let elsewhere = v.record(world("b"), level::PRIVATE, "another world");
    let above = v.record(world("a"), level::RESTRICTED, "above her floor");
    let core = || NarrowedView::new(&read(&v), BodyOf::Core, owner(), vec![ann()]);
    let keys = |view: &NarrowedView| -> BTreeSet<Vec<u8>> {
        view.scan(&TABLE_RECORD, b"")
            .into_iter()
            .map(|(k, _)| k)
            .collect()
    };

    let plain = core();
    assert_eq!(keys(&plain).len(), 3, "a core body reads what it judges by");
    assert!(plain.get(&elsewhere).is_some());

    let bound = core().core_rows_seen_by_every_reader();
    assert_eq!(keys(&bound), BTreeSet::from([seen.key.clone()]));
    assert!(bound.get(&seen).is_some());
    assert!(bound.get(&elsewhere).is_none());
    assert!(bound.get(&above).is_none());

    assert_eq!(served(&bound), BTreeSet::from([seen.clone()]));
    assert!(bound.shown().iter().all(|s| s.row == shown_id(&seen)));
    let display = core();
    assert!(display.get_for_display(&elsewhere).is_none());
    assert!(display.get_for_display(&above).is_none());
    assert!(display.served().is_empty());
    assert!(display.get_for_display(&seen).is_some());
    assert_eq!(display.served().len(), 1);

    let recent = NarrowedView::new(&read(&v), BodyOf::Core, owner(), vec![late_reader()]);
    assert!(recent.get_for_display(&seen).is_none());
    let recent = recent.core_rows_seen_by_every_reader();
    assert!(keys(&recent).is_empty());
    assert!(recent.served().is_empty());
}

#[test]
fn a_stored_vector_is_given_by_the_acts_own_view_whatever_view_a_body_hands_in() {
    let mut v = vault();
    let text = "a heron by the weir";
    let kept = (vec![0.6_f32, 0.8], id("a space"));
    // The first alone is hers to read: the second is above her floor, the third of another world.
    let rows = [
        (world("a"), level::PRIVATE),
        (world("a"), level::RESTRICTED),
        (world("b"), level::PRIVATE),
    ]
    .map(|(place, level)| {
        let row = v.record(place, level, text);
        let at = Moment(50);
        let of = ix::IndexedRow {
            row: row.clone(),
            place,
            written: at,
            level,
            sources: Vec::new(),
        };
        let entry = ix::VectorEntry {
            of,
            vector: kept.0.clone(),
            text: ix::text_fingerprint(text),
            space: kept.1,
        };
        let key = ix::vector_key(&ix::encode_row_key(&row));
        let entry = core_memory::stored::draft(key, ix::TABLE_VECTOR, place, &entry);

        v.apply(Batch::new().put(entry), 50);
        row
    });
    let ann = person("ann", &[world("a")], level::PRIVATE);
    let (owners, anns) = (view(&v, owner()), view(&v, ann));
    for (act, handed, given) in [
        (&owners, &owners, 3),
        (&owners, &anns, 1),
        (&anns, &owners, 1),
        (&anns, &anns, 1),
    ] {
        let vectors = rows
            .iter()
            .map(|row| act.memory().stored_vector(handed, row));
        let vectors: Vec<Option<(Vec<f32>, Id)>> = vectors.collect();
        let mut expected = vec![None; rows.len()];
        expected[..given].fill(Some(kept.clone()));
        assert_eq!(vectors, expected);
    }
}

#[test]
fn a_second_search_after_a_cut_still_records_later_unheld_gets_as_served() {
    let mut v = vault();
    let note = v.record(world("home"), level::PRIVATE, "a heron");

    let view = view(&v, owner());
    view.end_reads_at(Arc::new(|| 0), 0);

    let query = Query {
        words: Some("heron".into()),
        vector: Some(vec![1.0]),
        ..Query::default()
    };

    let first = view.memory().plain_search(&view, &query);
    assert!(first.is_empty());
    assert!(view.reads_were_cut());

    let second = narrowed::plain_search(&view, &query);
    assert!(second.is_empty());
    assert!(view.reads_were_cut());

    let got = view.get(&note).expect("one row is read whatever the time");
    assert!(got.readers.is_none(), "row has no readers field");

    assert!(served(&view).contains(&note));
    assert!(view.shown().iter().any(|s| s.row == shown_id(&note)));
    let Sources::Proved(sources) = view.sources() else {
        panic!("unproved served row")
    };
    assert!(sources.iter().any(|s| s.shown.row == shown_id(&note)));
}

#[test]
fn a_purged_document_rows_mark_that_does_not_read_is_handed_with_an_empty_body() {
    let mut v = vault();

    let (entity, batch) = v.stage_page("purged", world("home"), None, level::PUBLIC, vec![]);
    let purged = core_memory::shapes::document_key(entity, 1, id("owner"));
    let mark = Draft {
        key: core_memory::mark_key_of(&purged),
        kind: core_memory::shapes::KIND_ERASE_MARK,
        place: world("home"),
        body: b"not a mark".to_vec(),
        readers: None,
    };

    v.apply(batch.put(mark.clone()), 50);
    assert!(view(&v, owner()).get(&mark.key).unwrap().body.is_empty());
}
#[test]
fn row_judgements_cache_clears_on_inner_commit_and_preserves_served_accounting() {
    let mut v = vault();
    let here = world("a");
    let key = v.record(here, level::PRIVATE, "plans");
    let source = v.record(here, level::PRIVATE, "survey");
    let base = v.store.snapshot();

    let readers = Readers::named([id("ann")]);

    let held = v.readers(&key, &["ann"]);
    let line = core_memory::lineage_for(&base, std::slice::from_ref(&source)).unwrap();
    let side = lineage_draft(&key, here, &line);
    v.apply(Batch::new().put(held).put(side), 50);
    let act = view(&v, ann());
    let _ = act.weighs(true);
    act.counted(b"plans", &mut || {
        let first = act.get(&key).unwrap();

        assert_eq!(act.get(&key), Some(first));
        Ok(vec![1])
    })
    .unwrap();
    let _ = act.weighs(false);
    let served = act.served();
    let shown = act.shown();
    assert_eq!(served.len(), 1);
    assert_eq!(act.weighed(), BTreeSet::from([key.clone()]));
    assert_eq!(act.served_floor(), Some(readers.clone()));
    assert!(shown.iter().any(|s| s.row == shown_id(&source)));
    assert_eq!(act.sources(), Sources::unaddressed(shown.clone()));

    let replay = view(&v, ann());
    let _ = replay.weighs(true);
    replay
        .counted(b"plans", &mut || panic!("the same count is kept"))
        .unwrap();
    let _ = replay.weighs(false);
    assert_eq!(replay.served(), served);
    assert_eq!(replay.weighed(), act.weighed());
    assert_eq!(replay.sources(), act.sources());
    assert_eq!(replay.served_floor(), Some(readers.clone()));

    act.get(&key).unwrap();
    assert!(act.weighed().is_empty());

    assert_eq!(act.served(), served);

    let archive = core_memory::archive(&v.store.snapshot(), &context(75), &key).unwrap();
    v.apply(archive, 75);
    act.see_own_inner_commit(v.store.snapshot());

    assert!(act.get(&key).is_none());

    assert_eq!(act.served(), served);
    assert_eq!(act.shown(), shown);
    assert_eq!(act.sources(), replay.sources());
    assert_eq!(act.served_floor(), Some(readers));
}

#[test]
fn range_limits_cut_only_after_withheld_rows_and_serve_each_result_once() {
    let mut v = vault();
    let here = world("a");
    let mut visible = Vec::new();
    for i in 0..16 {
        let place = if i < 2 { here } else { world("b") };

        let key = v.record(place, level::PRIVATE, "note");
        if place == here {
            visible.push(key);
        }
    }
    visible.sort();
    for limit in [0, 1, usize::MAX] {
        let act = view(&v, person("ann", &[here], level::PRIVATE));
        let rows = act.scan_range(&TABLE_RECORD, b"", None, limit);
        let keys: Vec<_> = act.served().into_iter().map(|s| s.key).collect();
        assert_eq!(keys, visible[..limit.min(visible.len())]);
        assert!(rows.iter().map(|(k, _)| k).eq(keys.iter().map(|k| &k.key)));
    }
}

fn inner_change(from: u8, to: u8, next_place: Place) -> (NarrowedView, RowKey) {
    let mut v = vault();
    let key = v.record(world("a"), from, "the harbour plans");
    let view = view(&v, owner());
    let mut body = view.get(&key).unwrap().read::<RecordBody>().unwrap();
    body.level = to;
    let draft = Draft::of(key.clone(), NOTE, next_place, &body);
    v.write
        .apply(Change::from_batch(
            Batch::new().put(draft),
            &Stamp {
                basis: id("inner act"),
                ..stamp(60)
            },
        ))
        .unwrap();
    view.see_own_inner_commit(v.store.snapshot());
    (view, key)
}

#[test]
fn a_row_lowered_after_it_was_read_is_judged_at_the_band_it_was_served() {
    let (view, _) = inner_change(level::RESTRICTED, level::PUBLIC, world("a"));
    let shown = view.shown();
    assert_eq!(shown.len(), 1);
    assert_eq!(
        (shown[0].level, shown[0].written),
        (level::RESTRICTED, Moment(50))
    );
}
#[test]
fn a_row_read_again_at_a_new_version_is_judged_in_shown_at_the_new_band_place_and_moment() {
    let (view, key) = inner_change(level::PUBLIC, level::RESTRICTED, world("b"));
    view.get(&key).expect("the body reads the note again");
    let shown = view.shown();
    assert!(
        shown
            .iter()
            .any(|s| s.level == level::PUBLIC && s.place == world("a") && s.written == Moment(50)),
        "judged as it was read first: {shown:?}"
    );
    assert!(
        shown.iter().any(|s| s.level == level::RESTRICTED
            && s.place == world("b")
            && s.written == Moment(60)),
        "judged as it was read again, at the higher band, new place and later moment: {shown:?}"
    );
}

#[test]
fn a_document_with_a_withheld_newest_edit_is_not_given_partly() {
    use core_rows::document::TextChange;
    let mut v = vault();
    let entity = v.page("field notes", world("a"), Some("the heron stands"), 10);
    let source = v.record(world("a"), level::RESTRICTED, "seen at dusk");
    v.apply(v.edit(10, entity, 16, " at dusk", vec![source]), 30);
    let kind = v.tables.kinds.get(&PAGE).unwrap();
    let cx = context(10);

    let snapshot = v.store.snapshot();
    let whole_view = view(&v, person("reader", &[world("a")], level::RESTRICTED));
    let whole = whole_view.memory();
    assert_eq!(
        whole.read_document(&snapshot, entity).as_deref(),
        Some("the heron stands at dusk"),
        "a reader shown every edit reads the whole text"
    );
    let reader_view = view(&v, person("reader", &[world("a")], level::SENSITIVE));
    assert!(
        reader_view.get(&entity_key(entity)).is_some(),
        "the entity itself is still shown"
    );
    let door = reader_view.memory();
    assert_eq!(
        door.read_document(&snapshot, entity),
        None,
        "one withheld edit withholds the document whole"
    );
    let owner_view = view(&v, owner());
    let read = owner_view
        .memory()
        .read_at(&snapshot, DocumentId::head(entity), None)
        .expect("the Owner reads the document whole");

    let refusal = door
        .edit(
            &snapshot,
            kind,
            &cx,
            DocumentId::head(entity),
            &read.version,
            vec![TextChange {
                from: read.cursor(0),
                to: read.cursor(0),
                insert: "x".into(),
            }],
            Source::UserStated,
            &[],
        )
        .expect_err("no edit of a document not given whole");

    assert_eq!(refusal.word, core_memory::words::NOT_SHOWN);
}
#[test]
fn head_disclosure_matches_the_whole_prefix_even_for_non_plain_or_corrupt_edits() {
    use core_memory::text_ops::{OpRow, head_edited_scanned};

    let mut v = vault();
    let place = world("a");
    let entity = v.page("pond", place, Some("a"), 10);
    for at in [20, 30] {
        let edit = v.edit(at, entity, 1, "b", vec![]);
        v.apply(edit, at);
    }
    let reader = person("reader", &[place], level::PUBLIC);
    let check = |v: &Vault, caller: Reader, plain: bool| {
        let snap = v.store.snapshot();
        let key = ix::doc_head_key(entity);
        let head = snap
            .get(&key)
            .unwrap()
            .read::<ix::DocumentHeadSummary>()
            .unwrap();
        assert_eq!(head.uniform_plain, plain);
        let raw = view(v, caller.clone());
        let prefix = entity.0.to_stored();
        let rows = raw.scan(&TABLE_DOCUMENT, &prefix);
        let expected = if rows.len() == snap.scan(&TABLE_DOCUMENT, &prefix).len() {
            head_edited_scanned(&raw, entity, Some(rows))
        } else {
            (None, None)
        };
        let narrowed = view(v, caller);
        assert!(narrowed.get(&key).is_none());
        let answer = narrowed.memory().head_edited(&snap, entity);
        assert_eq!(answer, expected);
        assert!(
            narrowed
                .served()
                .iter()
                .any(|r| r.key == entity_key(entity))
        );
        answer
    };
    assert!(check(&v, reader.clone(), true).0.is_some());
    let mut cut = scope_for("reader", &[place], level::PUBLIC);
    cut.sights[0].window.until = Some(Moment(20));
    assert_eq!(check(&v, Reader::Value(cut.clone()), true), (None, None));
    // Both ends visible, the edit in between still withheld.
    cut.sights.push(Sight {
        place,
        floor: level::PUBLIC,
        window: Window {
            from: Some(Moment(30)),
            until: None,
        },
    });
    assert_eq!(check(&v, Reader::Value(cut), true), (None, None));
    let snap = v.store.snapshot();
    let (edit, row) = core_memory::document_rows(&snap, entity)
        .into_iter()
        .find(|(_, row)| row.stamp.when == Moment(30))
        .unwrap();
    let original = Draft::new(edit.clone(), row.kind.clone(), place, row.body.clone());
    let mut elsewhere = original.clone();
    elsewhere.place = world("b");
    let mut corrupt = row.read::<OpRow>().unwrap();
    corrupt.op.insert.push('!');
    let corrupt = Draft::of(edit.clone(), row.kind.clone(), place, &corrupt);
    let seal = Lineage {
        sealed: Some(SealCause::SourceErased),
        ..Lineage::default()
    };

    let holders = held(&edit, place, &["owner"]);
    let source = v.record(place, level::RESTRICTED, "secret");
    let restricted = core_memory::lineage::lineage_for(&v.store.snapshot(), &[source]).unwrap();
    for draft in [
        original.clone().with_readers(Some(Readers::named([]))),
        elsewhere,
        corrupt,
        holders,
        lineage_draft(&edit, place, &restricted),
        lineage_draft(&edit, place, &seal),
    ] {
        let key = draft.key.clone();

        v.apply(Batch::new().put(draft), 30);
        let refresh = core_memory::index_arrived(&v.store.snapshot(), &key, &v.tables.kinds);

        v.apply(refresh, 31);
        check(&v, reader.clone(), false);
        let undo = if key == edit {
            Batch::new().put(original.clone())
        } else {
            Batch::new().delete(key)
        };

        v.apply(undo, 30);
    }
}
#[test]
fn an_act_no_human_made_never_writes_as_human_through_the_memory_door() {
    let mut v = vault();
    let agent = Writer {
        id: id("agent"),
        class: WriterClass::Agent,
    };
    let view = view(&v, owner()).written_by(agent);
    let mut cx = context(50);
    cx.writer.id = id("ann");
    let new = NewRecord {
        source: Source::ToolOutput,
        ..v.note(world("a"), level::PRIVATE, "words an agent brought in")
    };
    let kind = v.tables.kinds.get(&NOTE).unwrap();
    let (rid, batch) = view.memory().put_record(&view, kind, &cx, new).unwrap();
    v.apply_as(agent.id, batch, 50);
    let row = v
        .store
        .snapshot()
        .get(&RowKey::by_id(TABLE_RECORD, rid.0))
        .unwrap();
    assert_eq!(row.read::<RecordBody>().unwrap().writer, agent);
}

fn posting(word: &str, row: &RowKey) -> RowKey {
    ix::posting_key(&ix::term_id(word), &ix::encode_row_key(row))
}

#[track_caller]
fn assert_only_posting(v: &Vault, word: &str, kept: &RowKey, hidden: &[(&str, &RowKey)]) {
    let after = view(v, owner());
    for (reason, row) in hidden {
        assert_eq!(after.get(&posting(word, row)), None, "{reason}");
    }
    assert!(after.get(&posting(word, kept)).is_some());
    let hits = search(&after, word);
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!(&hits[0].0, kept);
}

#[test]
fn no_index_entry_is_given_for_a_row_whose_lineage_no_longer_reads_or_that_is_held() {
    let mut v = vault();
    let w = world("a");
    let stale = v.record(w, level::PRIVATE, "harbour with a lineage that broke");
    let restricted = v.record(w, level::PRIVATE, "harbour held by its writer");
    let kept = v.record(w, level::PRIVATE, "harbour that still reads");
    let hidden = [("broken lineage", &stale), ("holder list", &restricted)];
    let before = view(&v, owner());
    for (reason, row) in hidden {
        let key = posting("harbour", row);
        assert!(before.get(&key).is_some(), "before {reason}");
    }
    let unreadable = Draft::new(
        core_memory::lineage_key(&stale),
        core_rows::memory::KIND_LINEAGE,
        w,
        vec![0xff; 3],
    );
    let holders = held(&restricted, w, &["owner"]);
    v.apply(Batch::new().put(unreadable).put(holders), 60);
    assert_only_posting(&v, "harbour", &kept, &hidden);
}

#[test]
fn get_as_pack_if_denies_another_packs_own_job_on_held_rows() {
    let mut v = vault();
    let here = world("a");
    let key = v.record(here, level::PRIVATE, "secret");

    v.apply(Batch::new().put(v.readers(&key, &["ada"])), 50);
    let readers = Readers::named([id("ada")]);
    let other = |name| {
        let reader = person(name, &[here], level::PRIVATE);
        NarrowedView::new(&read(&v), BodyOf::Pack(OTHER_PACK), reader, vec![])
    };
    let other_job = other("other-pack").with_packs_on_the_way(&[true]);
    assert!(other_job.get_as_pack_if(&NOTES, &key, |_| true).is_none());
    assert!(other_job.served().is_empty());
    assert!(!other_job.held_from_helper());

    let ada = other("ada");
    assert!(ada.get_as_pack_if(&NOTES, &key, |_| true).is_some());
    assert_eq!(ada.served_floor(), Some(readers));
    assert!(ada.held_from_helper());
}

#[test]
fn reader_lists_on_index_entries_follow_the_target_pack_and_its_caller() {
    let mut v = vault();
    let w = world("a");
    let own = v.record(w, level::PUBLIC, "notes row");
    let other = v.put_word(OTHER_NOTE, 20, v.note(w, level::PUBLIC, "other row"));
    let index = |row| RowKey::new(ix::TABLE_ROW, ix::encode_row_key(row));
    let ours = index(&own);
    let theirs = index(&other);
    v.apply(
        Batch::new()
            .put(v.readers(&ours, &["author"]))
            .put(v.readers(&theirs, &["author"])),
        30,
    );

    let bob = || person("bob", &[w], level::RESTRICTED);
    for (caller, key, allowed) in [
        (None, &ours, true),
        (None, &theirs, false),
        (Some("author"), &ours, true),
        (Some("bob"), &ours, false),
    ] {
        let act = v.notes_view(caller, level::RESTRICTED);
        assert_eq!(act.get(key).is_some(), allowed, "{caller:?} {key:?}");
    }
    assert!(view(&v, bob()).get(&ours).is_none());

    v.apply(Batch::new().put(v.readers(&own, &["author"])), 40);
    for cv in [
        v.notes_view(None, level::RESTRICTED),
        v.notes_view(Some("author"), level::RESTRICTED),
        view(&v, owner()),
        view(&v, bob()),
    ] {
        assert!(cv.get(&ours).is_none());
    }
}

#[test]
fn plain_rows_postings_and_inventory_entries_require_every_source() {
    let mut v = vault();
    let (w, a, b, bob) = projects_with_b_excluded();
    let elsewhere = world("b");
    let source = |v: &mut Vault, p, text| (v.record(p, level::PUBLIC, text), seen(p));
    let local = source(&mut v, a, "local");
    let excluded = source(&mut v, b, "excluded");
    let remote = source(&mut v, elsewhere, "remote");
    let missing = (
        RowKey::by_id(TABLE_RECORD, id("missing")),
        SourceMark::Unknown,
    );
    for (name, place, sources, allowed) in [
        ("shown", w, vec![&local], true),
        ("withheld", w, vec![&excluded], false),
        ("outside", b, vec![&remote], false),
        ("mixed", a, vec![&excluded, &remote], false),
        ("unknown", a, vec![&excluded, &missing], false),
        ("missing", a, vec![&missing], false),
        ("excluded", b, vec![&missing], false),
        ("open", a, vec![&local], true),
    ] {
        let line = lineage(sources.into_iter().cloned());
        let row = RowKey::by_id(TABLE_RECORD, id(name));
        let index = RowKey::new(ix::TABLE_ROW, ix::encode_row_key(&row));
        let posting = RowKey::by_id(ix::TABLE_POSTING, id(name));
        let plain = RowKey::by_id(PLAIN_TABLE, id(name));
        let of = ix::IndexedRow {
            row,
            place,
            written: Moment(20),
            level: level::PUBLIC,
            sources: line.sources.values().copied().collect(),
        };
        let entries = ix::RowEntries {
            of: of.clone(),
            terms: vec![],
            length: Some(1),
            edges: vec![],
            text: false,
            counted: None,
        };
        let post = ix::Posting {
            of,
            frequency: Default::default(),
            length: Default::default(),
        };
        let held_key = RowKey::by_id(PLAIN_TABLE, id(&format!("held-{name}")));
        let batch = Batch::new()
            .put(raw(&plain, PLAIN_SRC, place))
            .put(lineage_draft(&plain, place, &line))
            .put(raw(&held_key, PLAIN_UNDECL, place))
            .put(held(&held_key, place, &["bob"]))
            .put(lineage_draft(&held_key, place, &line))
            .put(Draft::of(index.clone(), ix::TABLE_ROW, place, &entries))
            .put(Draft::of(posting.clone(), ix::TABLE_POSTING, place, &post));
        v.apply(batch, 50);
        let cv = v.core(bob.clone());
        assert_caller_sight(&cv, &held_key, allowed);
        for key in [plain, index, posting, held_key] {
            assert_eq!(cv.get(&key).is_some(), allowed, "{name} {key:?}");
        }
    }
}

#[test]
fn a_narrowed_core_view_keeps_the_entity_but_withholds_the_whole_document() {
    let mut v = vault();
    let (w, a, b, bob) = projects_with_b_excluded();
    let hidden = v.record(b, level::PUBLIC, "bravo");
    let sealed = v.record(a, level::SEALED, "sealed");
    let cited = v.page("cited", a, Some("public intro"), 10);
    let parent = v.page("parent", w, Some("public intro"), 10);
    let private = v.page("private", a, Some("public intro"), 10);
    let open = v.page("open", a, Some("visible text"), 10);
    for (entity, source) in [(cited, &hidden), (parent, &hidden), (private, &sealed)] {
        v.apply(
            v.edit(10, entity, 12, " + secret", vec![source.clone()]),
            20,
        );
    }

    let scope = bob.value_for_core_context(&w);
    let cv = v.core(bob.clone());
    for entity in [cited, private] {
        let key = entity_key(entity);
        assert!(cv.get(&key).is_some());
        assert!(core_memory::read_row(&cv, &scope, &key).is_some());
        assert_eq!(core_memory::read_document(&cv, &scope, entity), None);
        assert_eq!(
            core_memory::read_document_at(&cv, &scope, DocumentId::head(entity), None),
            None
        );
    }
    assert!(!cv.document_admitted(cited));
    assert!(!Overlay::new(&cv).document_admitted(cited));
    assert!(cv.scan(&TABLE_DOCUMENT, &cited.0.to_stored()).is_empty());
    assert_doc(&cv, &scope, open, Some("visible text"));
    assert_caller_sight(&cv, &hidden, false);
    assert_caller_sight(&cv, &entity_key(open), true);

    let snap = v.store.snapshot();
    let text = |entity, readers: &[Reader]| {
        let key = entity_key(entity);
        version_text(
            &snap,
            &v.tables,
            readers,
            &key,
            &key,
            &snap.get(&key).unwrap(),
        )
    };
    // The entity still names the original version. The live head includes the later edit.
    assert_doc(
        &v.core(owner()),
        &owner().value_for_core_context(&w),
        parent,
        Some("public intro + secret"),
    );
    assert_eq!(text(parent, &[owner()]).as_deref(), Some("public intro"));
    assert_eq!(text(parent, &[owner(), bob.clone()]), None);
    assert_eq!(text(parent, std::slice::from_ref(&bob)), None);
    assert_eq!(text(open, &[bob]).as_deref(), Some("visible text"));
}

#[test]
fn narrowing_applies_to_core_writes_releases_and_source_counts_without_hiding_shared_indexes() {
    let mut v = vault();
    let (w, a, b, bob) = projects_with_b_excluded();
    let source = v.record(a, level::PUBLIC, "alpha");
    let hidden = v.record(b, level::PUBLIC, "bravo");
    let sealed = v.record(a, level::SEALED, "sealed");
    let remote = v.record(world("b"), level::PUBLIC, "remote");
    let mut derived = v.note(a, level::PUBLIC, "derived");
    derived.written_from = vec![source, hidden.clone()];
    let key = v.write_note(owner(), 50, derived);
    let shown = v.release(a, "shown", level::PUBLIC, DisclosureProfile::MeetAllReaders);
    let withheld = v.release(
        b,
        "withheld",
        level::PUBLIC,
        DisclosureProfile::MeetAllReaders,
    );
    let count = RowKey::new(ix::TABLE_COUNT, b"count".to_vec());
    let node = RowKey::new(ix::TABLE_VECTOR_NODE, b"node".to_vec());
    let counts = ix::WordCount {
        table: TABLE_ENTITY,
        place: w,
        level: level::PUBLIC,
        sources: vec![],
        documents: 1,
        length: 5,
    };
    let neighbors = ix::NodeEntry { neighbours: vec![] };
    v.apply(
        Batch::new()
            .put(Draft::of(count.clone(), ix::TABLE_COUNT, w, &counts))
            .put(Draft::of(
                node.clone(),
                ix::TABLE_VECTOR_NODE,
                w,
                &neighbors,
            )),
        30,
    );

    let pack = view(&v, bob.clone());
    assert!(pack.get(&key).is_none());
    assert_eq!(
        pack.memory().sources_seen(&v.store.snapshot(), &key),
        Some(SourcesSeen {
            shown: 1,
            withheld: 1,
            gone: 0
        })
    );
    assert!(v.core(owner()).get(&withheld).is_some());
    let write = v.core(bob.clone());
    let bound = v.core(bob).core_rows_seen_by_every_reader();
    for cv in [&write, &bound] {
        for key in [&count, &node] {
            assert!(cv.get(key).is_some(), "{key:?}");
        }
        assert!(cv.get(&hidden).is_none());
    }
    assert!(write.get(&shown).is_some());
    assert!(write.get(&withheld).is_none());
    for key in [&sealed, &remote] {
        assert!(write.get(key).is_some());
        assert!(bound.get(key).is_none());
    }
}

#[test]
fn a_claim_requires_its_subject_even_when_the_claim_and_its_sources_are_public() {
    let mut v = vault();
    let (w, a, b, bob) = projects_with_b_excluded();
    let c = Place {
        project: Axis::One(id("proj-c")),
        ..w
    };
    let local = v.record(a, level::PUBLIC, "local");
    let remote = v.record(world("b"), level::PUBLIC, "remote");
    let mut redacted = lineage([(remote.clone(), seen(a))]);
    redacted.sealed = Some(SealCause::SourceRedacted);
    let unknown = lineage([(
        RowKey::by_id(TABLE_RECORD, id("missing")),
        SourceMark::Unknown,
    )]);
    let cases = [
        ("excluded", b, level::PUBLIC, None),
        ("remote", b, level::PUBLIC, None),
        ("sealed", b, level::SEALED, None),
        ("redacted", b, level::PUBLIC, Some(redacted)),
        ("unknown", b, level::PUBLIC, Some(unknown.clone())),
        ("open-unknown", a, level::PUBLIC, Some(unknown)),
        ("open", a, level::PUBLIC, None),
        ("sibling", a, level::PUBLIC, None),
    ];
    let kind = v.tables.kinds.get(&CLAIM_KIND).unwrap().clone();
    let scope = bob.value_for_core_context(&w);
    let mut visible = BTreeSet::new();
    for (name, place, band, changed) in cases {
        let origins = if name == "remote" {
            vec![remote.clone()]
        } else {
            vec![]
        };
        let (subject, batch) = v.stage_page(name, place, None, band, origins);
        v.apply(batch, 20);
        let (cid, batch) = core_memory::state_claim(
            &v.store.snapshot(),
            &kind,
            &context(30),
            NewClaim {
                subject,
                predicate: Name::new("notes.status"),
                value: "active".into(),
                holds: Window::ALWAYS,
                place: if name == "sibling" { c } else { w },
                source: Source::UserStated,
                stake: Stake::Ordinary,
                level: level::PUBLIC,
                written_from: if name == "excluded" {
                    vec![local.clone()]
                } else {
                    vec![]
                },
                origin: name.as_bytes().to_vec(),
            },
        )
        .unwrap();
        v.apply(batch, 30);
        if let Some(line) = changed {
            v.apply(
                Batch::new().put(lineage_draft(&entity_key(subject), place, &line)),
                36,
            );
        }
        let key = core_memory::claim_key(subject, cid);
        let pack = view(&v, bob.clone());
        let cv = v.core(bob.clone());
        let allowed = matches!(name, "open" | "sibling");
        assert_eq!(pack.get(&key).is_some(), allowed, "{name}");
        assert_eq!(cv.get(&key).is_some(), allowed, "{name}");
        assert_eq!(
            core_memory::read_row(&cv, &scope, &key).is_some(),
            allowed,
            "{name}"
        );
        assert_eq!(
            core_memory::read_claim(&cv, &scope, subject, cid).is_some(),
            allowed,
            "{name}"
        );
        assert_eq!(
            core_memory::claims_about(&cv, &scope, subject).len(),
            usize::from(allowed),
            "{name}"
        );
        if name == "excluded" {
            assert_caller_sight(&cv, &key, false);
            assert_eq!(pack.memory().sources_seen(&v.store.snapshot(), &key), None);
        }
        if allowed {
            visible.insert(key);
            let rows = core_memory::read_by_kind(&cv, &scope, &kind, 100);
            assert_eq!(
                rows.into_iter().map(|r| r.key).collect::<BTreeSet<_>>(),
                visible
            );
            if name == "open" {
                let rows = core_memory::read_by_place(&cv, &scope, &TABLE_CLAIM, w, 100);
                assert_eq!(
                    rows.into_iter().map(|r| r.key).collect::<BTreeSet<_>>(),
                    visible
                );
            }
        }
    }
}

#[test]
fn a_second_grant_restores_its_own_project_without_removing_the_first_grant() {
    let mut v = vault();
    let (w, a, b, bob) = projects_with_b_excluded();
    let keys = [w, a, b].map(|place| v.record(place, level::PUBLIC, &format!("{place:?}")));
    let grant = NarrowedGrantSight::new(core_decls::grant::Reach::At(w), vec![b]).unwrap();
    let base = person("bob", &[b], level::RESTRICTED).value_for_core_context(&b);
    let dual = NarrowedReader::into_reader(base, vec![grant]);
    let scope = dual.value_for_core_context(&b);
    let cv = v.core(dual);
    for key in keys {
        assert!(core_memory::read_row(&cv, &scope, &key).is_some());
    }

    let plain_a = RowKey::by_id(PLAIN_TABLE, id("a"));
    let plain_b = RowKey::by_id(PLAIN_TABLE, id("b"));
    let room = RowKey::by_id(TABLE_ROOM, id("room"));
    v.apply(
        Batch::new()
            .put(raw(&plain_a, PLAIN_UNDECL, a))
            .put(raw(&plain_b, PLAIN_UNDECL, b))
            .put(raw(&room, KIND_ROOM_ROSTER, b)),
        30,
    );
    let cv = v.core(bob);
    assert!(cv.get(&plain_a).is_some());
    assert!(cv.get(&plain_b).is_none());
    assert!(cv.get(&room).is_some());
}

#[test]
fn only_an_own_sealed_row_outside_the_exclusion_gets_the_writers_sight() {
    let mut v = vault();
    let (_, a, b, bob) = projects_with_b_excluded();
    for (who, place, allowed) in [("bob", a, true), ("owner", a, false), ("bob", b, false)] {
        let writer = Reader::Everything {
            reader: id(who),
            at: Moment(100),
        };
        let key = v.write_note(writer, 15, v.note(place, level::SEALED, "sealed"));
        let snap = v.store.snapshot();
        let own = bob.value_for_own_row_in(&snap, &key, &snap.get(&key).unwrap());
        assert_eq!(own.sights.is_empty(), !allowed);
        assert_eq!(
            ScopeValueRules::admits(&own, &place, Moment(15), level::PUBLIC),
            allowed
        );
    }
}

#[test]
fn frozen_readers_follow_live_ancestry_for_content_and_erase_words() {
    use core_project::ProjectId;
    let mut v = vault();
    let (w, a, b, bob) = projects_with_b_excluded();
    let parent = ProjectId(id("proj-b"));
    let child = ProjectId(id("child"));
    let place = Place {
        project: Axis::One(child.0),
        ..w
    };
    v.apply(
        Batch::new()
            .put(project_draft(parent, b, vec![]))
            .put(project_draft(child, place, vec![])),
        20,
    );
    let sight = run_sight(&bob, None);
    let check = |v: &Vault, allowed| {
        let snap = v.store.snapshot();
        assert_eq!(
            !bob.scope_for_place_any_time(Some(&snap), &place)
                .sights
                .is_empty(),
            allowed
        );
        assert!(
            !bob.scope_for_place_any_time(Some(&snap), &a)
                .sights
                .is_empty()
        );
        assert_eq!(
            sight.admits_reading(&snap, &place, Moment(30), level::PUBLIC),
            allowed
        );
        let cv = view(v, owner()).with_run_sight(sight.clone());
        // A narrowed grant stops at Restricted. An erase notice requires Sealed.
        assert!(!cv.erase_word_seen(&NOTES, Some(&NOTE), &place));
        assert!(
            v.run(&owner(), None)
                .erase_word_seen(&NOTES, Some(&NOTE), &place)
        );
    };
    check(&v, true);
    v.apply(
        Batch::new().put(project_draft(child, place, vec![parent])),
        30,
    );
    check(&v, false);
}

fn turn(author: Id, at: Moment, level: u8) -> TurnBody {
    TurnBody {
        conversation: ConversationId::of(&[b"conversation"]),
        session: SessionId::of(&[b"session"]),
        author,
        at,
        follows: None,
        thread: None,
        text: "the harbour plans".into(),
        level,
        kept: vec![],
    }
}

#[test]
fn a_turn_is_shown_at_the_band_its_keeper_stamped_and_given_to_no_reader_below_it() {
    let mut v = vault();
    let w = world("a");
    let body = turn(id("owner"), Moment(50), level::SEALED);
    let key = turn_key(body.conversation, TurnId::of(&[b"sealed"]));
    v.apply(
        Batch::new().put(Draft::in_form(key.clone(), TABLE_TURN, w, &body).unwrap()),
        50,
    );
    let owners = view(&v, owner());
    owners.get(&key).unwrap();
    assert_eq!(
        owners.shown().iter().map(|s| s.level).collect::<Vec<_>>(),
        [level::SEALED]
    );
    let below = view(&v, person("bea", &[w], level::RESTRICTED));
    assert!(below.get(&key).is_none());
    assert!(below.scan(&TABLE_TURN, b"").is_empty());
}

fn room(w: Place) -> Place {
    Place {
        relationship: Axis::One(id("room")),
        ..w
    }
}

fn kept_turn(v: &mut Vault, w: Place) -> RowKey {
    let place = room(w);
    let room_id = id("kept-room");
    let alice = Actor {
        who: id("alice"),
        kind: ActorKind::Human,
    };
    let roster = RoomRoster::make(room_id, place, RoomRoles::shipped(), &alice, Moment(10))
        .unwrap()
        .roster
        .add(&alice, id("carol"), History::Full, None, Moment(12))
        .unwrap()
        .roster;
    let body = turn(alice.who, Moment(30), level::PRIVATE);
    let conversation = ConversationBody {
        person: alice.who,
        at: Moment(20),
        level: body.level,
        within: Some(Within::Room(room_id)),
        kept: vec![],
    };
    let key = turn_key(body.conversation, TurnId::of(&[b"kept"]));
    let batch = Batch::new()
        .put(Draft::new(
            RowKey::by_id(TABLE_ROOM, room_id),
            KIND_ROOM_ROSTER,
            place,
            roster.to_bytes(),
        ))
        .put(
            Draft::in_form(
                conversation_key(body.conversation),
                TABLE_CONVERSATION,
                place,
                &conversation,
            )
            .unwrap(),
        )
        .put(Draft::in_form(key.clone(), TABLE_TURN, place, &body).unwrap());
    v.apply_as(alice.who, batch, 30);
    key
}

fn redacted() -> Lineage {
    Lineage {
        sealed: Some(SealCause::SourceRedacted),
        ..Lineage::default()
    }
}

#[test]
fn every_judging_holder_must_see_the_row_regardless_of_reader_order() {
    let mut v = vault();
    let w = world("a");
    let turn = kept_turn(&mut v, w);
    let alice = person("alice", &[w], level::PRIVATE);
    let bob = person("bob", &[w], level::PRIVATE);
    let carol = person("carol", &[w], level::PRIVATE);
    let mut write = |text, band| v.write_note(alice.clone(), 50, v.note(w, band, text));
    let readers = write("readers", level::PRIVATE);
    let holders = write("holders", level::PRIVATE);
    let sealed = write("sealed", level::SEALED);
    let derived = v.record(w, level::PRIVATE, "sealed lineage");
    let both = ["alice", "carol"];
    let batch = Batch::new()
        .put(v.readers(&readers, &both))
        .put(held(&holders, w, &both));
    v.apply_as(alice.id(), batch, 51);
    v.apply(
        Batch::new().put(lineage_draft(&derived, w, &redacted())),
        53,
    );
    let judges = |primary, others: Vec<Reader>| {
        let flags = vec![true; others.len() + 1];
        NarrowedView::new(&read(&v), BodyOf::Core, primary, others).judging_writes_by(&flags)
    };
    for (others, allowed) in [
        (vec![], true),
        (vec![carol.clone()], true),
        (vec![bob.clone()], false),
        (vec![bob.clone(), carol.clone()], false),
        (vec![carol, bob.clone()], false),
    ] {
        let view = judges(alice.clone(), others);
        for key in [&readers, &holders, &turn] {
            assert_caller_sight(&view, key, allowed);
        }
    }
    let alice_bob = judges(alice.clone(), vec![bob.clone()]);
    let alice_owner = judges(alice.clone(), vec![owner()]);
    assert_caller_sight(&alice_bob, &derived, false);
    assert_caller_sight(&alice_bob, &sealed, false);
    assert_caller_sight(&judges(owner(), vec![bob]), &derived, false);
    assert_caller_sight(&judges(owner(), vec![]), &derived, true);
    assert_caller_sight(&alice_owner, &holders, true);
    assert_caller_sight(&alice_owner, &sealed, true);
    let cut = judges(alice, vec![]).with_run_sight(run_sight::RunSight {
        places: Some(BTreeSet::from([world("b")])),
        frozen_readers: vec![],
        incarnation: id("cut"),
        case_sources: None,
    });
    assert_caller_sight(&cut, &readers, false);
}

#[test]
fn plain_rows_and_their_versions_reject_missing_proof_and_obey_the_stamped_band() {
    use core_memory::shapes::KIND_REDACTION_MARK;
    let mut v = vault();
    let w = world("a");
    let turn = kept_turn(&mut v, w);
    let keys = [
        "clean",
        "redacted",
        "bad mark",
        "bad lineage",
        "sealed",
        "held",
        "kept",
    ]
    .map(|name| RowKey::by_id(PLAIN_TABLE, id(name)));
    let [clean, marked, bad_mark, bad_line, sealed, restricted, kept] = &keys;
    let rows = keys.iter().fold(Batch::new(), |batch, key| {
        let place = if key == kept { room(w) } else { w };
        batch.put(raw(key, PLAIN_UNDECL, place))
    });
    v.apply_as(id("alice"), rows, 60);
    let kept_from = lineage([(
        turn,
        SourceMark::Seen {
            place: room(w),
            written: Moment(30),
            level: level::PRIVATE,
        },
    )]);
    v.apply(
        Batch::new()
            .put(Draft::of(
                core_memory::mark_key_of(marked),
                KIND_REDACTION_MARK,
                w,
                &core_memory::Mark::Redacted { at: Moment(61) },
            ))
            .put(Draft::new(
                core_memory::mark_key_of(bad_mark),
                KIND_REDACTION_MARK,
                w,
                vec![0xff; 5],
            ))
            .put(Draft::new(
                core_memory::lineage_key(bad_line),
                core_rows::memory::KIND_LINEAGE,
                w,
                vec![0xff; 3],
            ))
            .put(lineage_draft(sealed, w, &redacted()))
            .put(held(restricted, w, &["alice"]))
            .put(lineage_draft(kept, room(w), &kept_from)),
        62,
    );
    let alice = person("alice", &[w], level::PRIVATE);
    let bob = person("bob", &[w], level::PRIVATE);
    let carol = person("carol", &[w], level::SENSITIVE);
    let public = person("public", &[w], level::PUBLIC);
    let own = owner();
    let pack = view(&v, alice.clone());
    let owners = view(&v, own.clone());
    assert!(pack.get(clean).is_some());
    for key in [marked, bad_mark, bad_line] {
        assert!(pack.get(key).is_none());
        assert!(owners.get(key).is_none());
    }
    assert!(pack.get(sealed).is_none());
    assert!(owners.get(sealed).is_some());
    assert!(pack.get(restricted).is_none());
    assert!(view(&v, bob.clone()).get(kept).is_none());
    assert!(view(&v, carol.clone()).get(kept).is_some());

    let [private, locked] = [level::PRIVATE, level::SEALED].map(|band| {
        let key = RowKey::by_id(PLAIN_TABLE, id(&format!("band-{band}")));
        let mut batch = Batch::new().put(raw(&key, PLAIN_UNDECL, w));
        core_memory::seal_word_band(&v.store.snapshot(), &mut batch, &key, &stamp(63), band)
            .unwrap();
        v.apply(batch, 63);
        key
    });
    let snap = v.store.snapshot();
    let admits = |readers: &[Reader], key: &RowKey, judged| {
        version_readable_by(
            &snap,
            &v.tables,
            readers,
            key,
            key,
            &snap.get(key).unwrap(),
            judged,
        )
    };
    for (key, judged, weak, strong) in [
        (clean, None, &public, &carol),
        (&private, None, &public, &alice),
        (&locked, Some(w), &alice, &own),
    ] {
        assert!(admits(std::slice::from_ref(strong), key, judged));
        assert!(!admits(std::slice::from_ref(weak), key, judged));
        for pair in [
            [weak.clone(), strong.clone()],
            [strong.clone(), weak.clone()],
        ] {
            assert!(!admits(&pair, key, judged));
        }
    }
    for key in [marked, bad_mark, bad_line, sealed, restricted] {
        assert!(!admits(std::slice::from_ref(&own), key, Some(w)));
    }
    assert!(!admits(&[bob], kept, Some(room(w))));
}

fn audience(guest: Reader) -> ViewerDisclosure {
    ViewerDisclosure {
        profile: DisclosureProfile::OwnerPresentTierB,
        holders: vec![owner()],
        proved_audience: vec![owner(), guest],
        narrowing_audience: vec![],
        at: Moment(100),
        scope_of: id("owner"),
    }
}

fn viewer(v: &Vault, vd: ViewerDisclosure) -> NarrowedView {
    let guests = vd.all_audience_readers().cloned().collect();
    NarrowedView::new(&read(v), BodyOf::Pack(NOTES), owner(), guests).with_viewer_disclosure(vd)
}

#[test]
fn p10_viewer_disclosure_narrowing_audience_owner_never_widens_clamp() {
    let mut v = vault();
    let w = world("a");
    let family = Place {
        facet: Axis::One(id("family")),
        ..w
    };
    let visible = v.record(room(w), level::PRIVATE, "in room");
    let private = v.record(family, level::PRIVATE, "family");
    let limited = v.record(family, level::RESTRICTED, "limited");
    let guest = person("guest", &[room(w)], level::PRIVATE);
    let vd = audience(guest.clone());
    let untrusted = ViewerDisclosure {
        proved_audience: vec![guest.clone()],
        narrowing_audience: vec![owner()],
        ..vd.clone()
    };
    let meet = ViewerDisclosure {
        profile: DisclosureProfile::MeetAllReaders,
        ..vd.clone()
    };
    for (vd, presence, relaxed) in [
        (untrusted, Presence::NoOwner, false),
        (meet, Presence::OwnerWithOthers, false),
        (vd, Presence::OwnerWithOthers, true),
    ] {
        let present = presence == Presence::OwnerWithOthers;
        assert_eq!(vd.has_proved_owner(), present);
        assert_eq!(vd.is_proved_owner_id(owner().id()), present);
        assert!(!vd.is_proved_owner_id(guest.id()));
        let clamp = vd.clamp_over(&BTreeSet::from([w.world]));
        assert_eq!(clamp.presence, presence);
        assert_eq!(clamp.presence_notice(), relaxed);
        let family_b = clamp.admits_row(ViewerRead, Tier::B, &family, Moment(50), level::PRIVATE);
        assert_eq!(
            (family_b.admitted, family_b.presence_notice),
            (relaxed, relaxed)
        );
        let room_b = clamp.admits_row(ViewerRead, Tier::B, &room(w), Moment(50), level::PRIVATE);
        assert!(room_b.admitted);
        if !present {
            assert!(!room_b.presence_notice);
        }
        for (tier, band) in [
            (Tier::A, level::PRIVATE),
            (Tier::B, level::RESTRICTED),
            (Tier::B, level::SEALED),
        ] {
            let verdict = clamp.admits_row(ViewerRead, tier, &family, Moment(50), band);
            assert!(!verdict.admitted && !verdict.presence_notice);
        }
        let pack = viewer(&v, vd);
        assert_eq!(pack.get(&private).is_some(), relaxed);
        assert!(pack.get(&limited).is_none());
        assert!(pack.get(&visible).is_some());
    }
}

#[test]
fn a_proved_owner_can_relax_only_the_tier_b_part_of_a_mixed_target() {
    let (w, a, b, bob) = projects_with_b_excluded();
    let worlds = BTreeSet::from([w.world]);
    let at = Moment(10);
    let with = audience(bob.clone());
    let without = ViewerDisclosure {
        proved_audience: vec![bob],
        ..with.clone()
    };
    let permitted = (a, at, level::RESTRICTED);
    let public = (b, at, level::PUBLIC);
    let restricted = (b, at, level::RESTRICTED);
    let mixed = with.clamp_for_target(None, &worlds, &[permitted, public]);
    let limited = with.clamp_for_target(None, &worlds, &[restricted]);
    let absent = without.clamp_for_target(None, &worlds, &[(w, at, level::RESTRICTED), public]);
    for (clamp, tier, (place, when, band), allowed) in [
        (&mixed, Tier::A, permitted, true),
        (&mixed, Tier::B, public, true),
        (&limited, Tier::A, restricted, false),
        (&absent, Tier::B, public, false),
    ] {
        let verdict = clamp.admits_row(ViewerRead, tier, &place, when, band);
        assert_eq!(verdict.admitted, allowed, "{tier:?} {place:?}");
    }
}

#[test]
fn tier_b_requires_every_release_and_edit_and_disallows_named_rows() {
    let mut v = vault();
    let w = world("a");
    let family = Place {
        facet: Axis::One(id("family")),
        ..w
    };
    let control = v.record(family, level::PRIVATE, "open");
    let named = v.record(family, level::PRIVATE, "named");
    let (entity, batch) = v.stage_page(
        "document",
        family,
        Some("initial text"),
        level::PRIVATE,
        vec![],
    );
    v.apply(batch, 72);
    let edit = v
        .store
        .snapshot()
        .scan(&TABLE_DOCUMENT, &entity.0.to_stored())
        .remove(0);
    let names = ["owner", "guest"];
    v.apply(
        Batch::new()
            .put(v.readers(&named, &names))
            .put(v.readers(&RowKey::new(TABLE_DOCUMENT, edit.0), &names)),
        73,
    );
    let vd = audience(person("guest", &[room(w)], level::PRIVATE));
    let pack = viewer(&v, vd.clone());
    assert!(pack.get(&control).is_some());
    assert!(pack.get(&named).is_none());
    assert!(pack.get(&entity_key(entity)).is_none());

    for (name, band, allowed) in [
        ("private", level::PRIVATE, true),
        ("restricted", level::RESTRICTED, false),
        ("sealed", level::SEALED, false),
        ("broken", level::PRIVATE, false),
    ] {
        let source = v.release(family, name, band, vd.profile);
        if name == "broken" {
            v.apply(
                Batch::new().put(Draft::new(
                    source.clone(),
                    KIND_RELEASE,
                    family,
                    vec![0xff; 3],
                )),
                74,
            );
        }
        let row = v.record(family, level::PRIVATE, name);
        let declared = SourceMark::Seen {
            place: family,
            written: Moment(30),
            level: level::PRIVATE,
        };
        let line = lineage([(source, declared)]);
        v.apply(Batch::new().put(lineage_draft(&row, family, &line)), 75);
        assert_eq!(
            viewer(&v, vd.clone()).get(&row).is_some(),
            allowed,
            "{name}"
        );
    }
}

#[test]
fn adding_a_reader_list_withdraws_the_existing_shared_posting_even_for_an_owner() {
    let mut v = vault();
    let w = world("a");
    let protected = v.record(w, level::PRIVATE, "quartz restricted");
    let plain = v.record(w, level::PRIVATE, "quartz public");
    let before = view(&v, owner());
    assert!(before.get(&posting("quartz", &protected)).is_some());
    v.apply(
        Batch::new().put(v.readers(&protected, &["owner", "alice"])),
        70,
    );
    assert_only_posting(&v, "quartz", &plain, &[("reader list", &protected)]);
}
