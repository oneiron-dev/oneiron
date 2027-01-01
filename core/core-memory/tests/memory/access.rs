use super::fixture::{Vault, human, id, page, page_kind, register, whole};
use super::rosters::{broad, member, owner, room, roster};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_memory::holders::HOLDERS_BY_PERSON;
use core_memory::lineage::EDGE_BY_TO;
use core_memory::marks::ArchiveMark;
use core_memory::read::{
    read_document_ignoring_archive as document,
    read_document_ignoring_archive_acting_for_its_holder as job_document,
    read_document_ignoring_archive_for_its_caller as caller_document,
    read_row_ignoring_archive_acting_for_its_holder as job_row,
    read_row_ignoring_archive_for_its_caller as caller_row,
};
use core_memory::shapes::{KIND_ARCHIVE_MARK, KIND_DELETE_MARK, KIND_DOCUMENT_EDIT, KIND_LINEAGE};
use core_memory::shapes::{KIND_EDGE, KIND_REDACTION_MARK, TABLE_EDGE};
use core_memory::stored::draft;
use core_memory::*;
use core_rows::conversation::{ConversationId, TurnId, turn_key};
use core_rows::memory::{Holder, Holders, KIND_HOLDERS, TABLE_HOLDERS};
use core_rows::readers::Readers;
use core_rows::scope::{Moment, Place, level};
use core_rows::store::{Batch, Draft, ReaderRule, Row, RowIndex, RowKey, View, Want};
use core_scope::TABLE_ROOM;
use core_store::Snapshot;
use std::cell::RefCell;
use std::collections::BTreeMap;

const HELD: Name = Name::new("test.held");

const OPEN: Name = Name::new("test.open");
struct Counted {
    inner: Snapshot,
    gets: RefCell<BTreeMap<RowKey, usize>>,
    scans: RefCell<BTreeMap<Name, usize>>,
}
impl Counted {
    fn new(inner: Snapshot) -> Self {
        Self {
            inner,
            gets: RefCell::default(),
            scans: RefCell::default(),
        }
    }
    fn scans(&self, table: &Name) -> usize {
        self.scans.borrow().get(table).copied().unwrap_or(0)
    }
}
impl View for Counted {
    fn get(&self, key: &RowKey) -> Option<Row> {
        *self.gets.borrow_mut().entry(key.clone()).or_default() += 1;
        self.inner.get(key)
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        if prefix.is_empty() || *table == TABLE_ROOM {
            *self.scans.borrow_mut().entry(table.clone()).or_default() += 1
        }
        self.inner.scan(table, prefix)
    }
    fn indexed(&self, index: &RowIndex, key: &[u8]) -> Option<Vec<(Vec<u8>, Row)>> {
        self.inner.indexed(index, key)
    }
    fn seq(&self) -> u64 {
        self.inner.seq()
    }
    fn kind_of(&self, kind: &Name) -> Option<ReaderRule> {
        if *kind == HELD {
            Some(ReaderRule::Holders)
        } else if *kind == OPEN {
            Some(ReaderRule::AnyoneInThePlace)
        } else {
            self.inner.kind_of(kind)
        }
    }
}

pub(super) fn archived(key: &RowKey) -> Draft {
    draft(
        archive_key_of(key),
        KIND_ARCHIVE_MARK,
        whole(),
        &ArchiveMark { at: Moment(2) },
    )
}

fn damaged(key: &RowKey) -> Draft {
    Draft::new(lineage_key(key), KIND_LINEAGE, whole(), Vec::new())
}

fn redacted(entity: EntityId) -> Draft {
    let seal = Lineage {
        sealed: Some(SealCause::SourceRedacted),
        ..Lineage::default()
    };
    lineage_draft(&entity_key(entity), whole(), &seal)
}

fn cited(source: RowKey, place: Place) -> Lineage {
    let mark = SourceMark::Seen {
        place,
        written: Moment(2),
        level: level::PRIVATE,
    };
    Lineage {
        written_from: [source.clone()].into(),
        sources: [(source, mark)].into(),
        ..Lineage::default()
    }
}

fn turn_source() -> Lineage {
    cited(
        turn_key(ConversationId::of(&[b"chat"]), TurnId::of(&[b"turn"])),
        whole(),
    )
}

fn edit(entity: EntityId, offset: usize, text: &str) -> Draft {
    let writer = Writer {
        id: id("writer"),
        class: WriterClass::Human,
    };
    let number = if offset == 0 { 1 } else { 2 };
    let edit = DocumentEdit {
        entity,
        offset,
        remove: 0,
        insert: text.into(),
        writer,
        source: Source::UserStated,
        follows: (number == 2).then_some(1),
    };
    draft(
        document_key(entity, number, writer.id),
        KIND_DOCUMENT_EDIT,
        whole(),
        &edit,
    )
}

#[test]
fn a_read_uses_one_copy_of_each_lineage_and_one_roster_for_the_document() {
    let room = room(whole(), "writer");
    let writer = member(&room, "writer");
    let owner = owner();
    let kind = Name::new("test.note");
    let [normal, old, sealed, both, bad] =
        ["normal", "old", "sealed", "both", "bad"].map(|s| entity_id(&kind, s.as_bytes()));
    let held = entity_id(&HELD, b"held");
    let mut batch = Batch::new().put(roster(&room)).put(entity_draft(
        held,
        whole(),
        &EntityBody::new(HELD, "held"),
    ));
    for entity in [normal, old, sealed, both, bad] {
        batch = batch.put(entity_draft(
            entity,
            whole(),
            &EntityBody::new(kind.clone(), "note"),
        ));
    }
    let turn = turn_source();
    for part in [edit(normal, 0, "a"), edit(normal, 1, "b")] {
        batch = batch
            .put(lineage_draft(&part.key, whole(), &turn))
            .put(part);
    }
    batch = batch
        .put(archived(&entity_key(old)))
        .put(archived(&entity_key(both)))
        .put(redacted(sealed))
        .put(redacted(both))
        .put(damaged(&entity_key(bad)));
    let mut v = Vault::new();
    let mut cx = human(2);
    cx.writer.id = writer.reader;
    v.apply(&cx, batch);
    let view = Counted::new(v.view());
    let key = entity_key(normal);
    assert!(read_row(&view, &writer, &key).is_some());
    assert_eq!(view.gets.borrow()[&key], 1);
    assert_eq!(view.gets.borrow()[&lineage_key(&key)], 1);
    for (entity, reader, shown, restored) in [
        (held, &writer, false, false),
        (held, &owner, true, true),
        (sealed, &writer, false, false),
        (sealed, &owner, true, true),
        (old, &writer, false, true),
        (both, &owner, false, true),
        (both, &writer, false, false),
        (bad, &writer, false, false),
        (bad, &owner, false, false),
    ] {
        let key = entity_key(entity);
        assert_eq!(read_row(&view, reader, &key).is_some(), shown);
        assert_eq!(
            read_row_ignoring_archive(&view, reader, &key).is_some(),
            restored
        );
    }
    view.scans.borrow_mut().clear();
    assert_eq!(read_document(&view, &writer, normal).as_deref(), Some("ab"));
    for number in [1, 2] {
        let key = document_key(normal, number, writer.reader);
        assert_eq!(view.gets.borrow()[&lineage_key(&key)], 1);
    }
    assert_eq!(view.scans(&TABLE_ROOM), 1);
    let outside = core_scope::ScopeValue {
        reader: id("other"),
        ..writer
    };
    assert!(read_document(&view, &outside, normal).is_none());
}

#[test]
fn ignoring_archive_preserves_the_pack_band_caller_roster_holders_and_edit_visibility() {
    let room = room(whole(), "writer");
    let writer = member(&room, "writer");
    let other = core_scope::ScopeValue {
        reader: id("other"),
        ..writer.clone()
    };
    let owner = owner();
    let mut pack = broad("pack");
    pack.sights[0].floor = level::PRIVATE;
    let mut far = pack.clone();
    far.sights[0].place = Place::whole_world(id("elsewhere"));
    let labels = ["private", "outside", "room", "deleted", "sealed", "damaged"];
    let entities = labels.map(|s| entity_id(&HELD, s.as_bytes()));
    let [clean, hidden, rostered, deleted, sealed, broken] = entities;
    let mut batch = Batch::new().put(roster(&room));
    for (entity, label) in entities.into_iter().zip(labels) {
        let key = entity_key(entity);
        let mut body = EntityBody::new(HELD, label);
        body.level = level::PRIVATE;
        let readers = Some(Readers::named([writer.reader]));
        let holders = Holders::of_writer(writer.reader);
        batch = batch
            .put(entity_draft(entity, whole(), &body).with_readers(readers.clone()))
            .put(draft(holders_key(&key), KIND_HOLDERS, whole(), &holders).with_readers(readers))
            .put(archived(&key))
            .put(edit(entity, 0, label));
    }
    let secret = edit(hidden, 7, "secret");
    let outside = cited(entity_key(entity_id(&HELD, b"far")), far.sights[0].place);
    let delete = Mark::Deleted {
        at: Moment(2),
        by_retention: false,
        parts: Vec::new(),
        kind: Some(HELD),
    };
    batch = batch
        .put(lineage_draft(&secret.key, whole(), &outside))
        .put(secret)
        .put(lineage_draft(
            &document_key(rostered, 1, writer.reader),
            whole(),
            &turn_source(),
        ))
        .put(draft(
            mark_key_of(&entity_key(deleted)),
            KIND_DELETE_MARK,
            whole(),
            &delete,
        ))
        .put(redacted(sealed))
        .put(damaged(&document_key(broken, 1, writer.reader)));
    let mut v = Vault::new();
    let mut cx = human(2);
    cx.writer.id = writer.reader;
    v.apply(&cx, batch);
    let view = Counted::new(v.view());
    assert!(read_row(&view, &writer, &entity_key(clean)).is_none());
    assert!(read_document(&view, &writer, clean).is_none());

    for (entity, reader, expected) in [
        (clean, &writer, Some("private")),
        (clean, &owner, Some("private")),
        (clean, &other, None),
        (clean, &pack, None),
        (deleted, &owner, None),
        (sealed, &owner, Some("sealed")),
    ] {
        let visible = read_row_ignoring_archive(&view, reader, &entity_key(entity));
        assert_eq!(visible.is_some(), expected.is_some());
        assert_eq!(document(&view, reader, entity).as_deref(), expected);
    }
    for (entity, own, who, row, text) in [
        (clean, &pack, &writer, true, Some("private")),
        (clean, &pack, &owner, true, Some("private")),
        (clean, &pack, &other, false, None),
        (clean, &far, &writer, false, None),
        (hidden, &pack, &writer, true, None),
        (broken, &pack, &writer, true, None),
        (rostered, &pack, &writer, true, Some("room")),
        (rostered, &pack, &other, false, None),
        (deleted, &pack, &writer, false, None),
        (sealed, &pack, &writer, false, None),
        (sealed, &pack, &owner, false, None),
    ] {
        let shown = caller_row(&view, own, who, &entity_key(entity));
        assert_eq!(shown.is_some(), row);
        assert_eq!(caller_document(&view, own, who, entity).as_deref(), text);
    }
    for (entity, own, row, text) in [
        (clean, &pack, true, Some("private")),
        (clean, &far, false, None),
        (hidden, &pack, true, None),
        (broken, &pack, true, None),
        (rostered, &pack, true, None),
        (deleted, &pack, false, None),
        (sealed, &pack, false, None),
    ] {
        assert_eq!(job_row(&view, own, &entity_key(entity)).is_some(), row);
        assert_eq!(job_document(&view, own, entity).as_deref(), text);
    }
}

#[test]
fn a_held_pages_edit_carries_its_source_into_the_opening_check() {
    let mut v = Vault::new();
    let mut kind = page_kind().read_by(ReaderRule::Holders);
    kind.name = HELD;
    let mut create = |label, text, source| {
        let new = NewEntity {
            level: level::PRIVATE,
            source,
            ..page(label, Some(text), vec![])
        };
        let (entity, batch) =
            put_entity_with_document(&v.view(), &|_| true, &kind, &human(10), new).unwrap();
        v.apply(&human(10), batch);
        entity
    };
    let source = entity_key(create("first", "secret source", Source::UserStated));
    let target = create("second", "draft", Source::Imported);
    let row = entity_key(target);
    assert!(!has_other_held_dependency(&Counted::new(v.view()), &row));
    let change = DocumentChange {
        offset: 5,
        remove: 0,
        insert: " copied".into(),
        source: Source::UserStated,
        written_from: vec![source.clone()],
    };
    let edited = edit_document(&v.view(), &kind, &human(20), target, change).unwrap();
    v.apply(&human(20), edited);
    let view = Counted::new(v.view());
    assert!(has_other_held_dependency(&view, &row));
    let (op, _) = document_rows(&view, target)
        .into_iter()
        .find(|(key, _)| lineage_of(&view, key).is_some())
        .unwrap();
    assert!(!has_other_held_dependency_outside(
        &view,
        &op,
        &[source, row].into()
    ));
}

#[test]
fn opening_checks_the_list_and_seal_and_permits_an_already_open_plain_row() {
    let mut v = Vault::new();
    let [held, open, sealed, redacted] = ["held", "open", "sealed", "redacted"]
        .map(|name| RowKey::by_id(Name::new("mypack.items"), id(name)));
    let writer = broad("writer");
    let mut batch = Batch::new().put(Draft::of(open.clone(), OPEN, whole(), &"open"));
    for key in [&held, &sealed, &redacted] {
        let readers = Some(Readers::named([writer.reader]));
        let holders = Holders::of_writer(writer.reader);
        batch = batch
            .put(Draft::of(key.clone(), HELD, whole(), &"private").with_readers(readers.clone()))
            .put(draft(holders_key(key), KIND_HOLDERS, whole(), &holders).with_readers(readers));
    }
    let seal = Lineage {
        sealed: Some(SealCause::SourceRedacted),
        ..Lineage::default()
    };
    let mark = Mark::Redacted { at: Moment(11) };
    batch = batch.put(lineage_draft(&sealed, whole(), &seal)).put(draft(
        mark_key_of(&redacted),
        KIND_REDACTION_MARK,
        whole(),
        &mark,
    ));
    let mut cx = human(10);
    cx.writer.id = writer.reader;
    v.apply(&cx, batch);
    let view = Counted::new(v.view());
    for reader in [&writer, &owner()] {
        for (row, ok) in [
            (&held, true),
            (&open, true),
            (&sealed, false),
            (&redacted, false),
        ] {
            assert_eq!(may_open_held(&view, reader, row), ok);
        }
    }
    assert!(!may_open_held(&view, &broad("other"), &held));
}

fn snapshots(batch: Batch, index: RowIndex) -> (Counted, Counted) {
    let mut v = Vault::new();
    v.apply(&human(1), batch);
    let plain = Counted::new(v.view());
    v.handle.keep_index(index);
    (plain, Counted::new(v.view()))
}
fn unrelated() -> impl Iterator<Item = Id> {
    (0..64).map(|n| id(&n.to_string()))
}

#[test]
fn inward_edges_include_archived_and_unreadable_rows_with_or_without_the_index() {
    let target = EntityId(id("target"));
    let other = EntityId(id("other"));
    let edge = |from, to, relation| {
        let relation = Name::new(relation);
        let key = edge_key(from, to, &relation);
        let body = EdgeBody {
            from,
            to,
            relation,
            weight: 1.0,
            level: 0,
            writer: human(1).writer,
        };
        draft(key, KIND_EDGE, whole(), &body)
    };
    let mut batch = Batch::new();
    let mut expected = Vec::new();
    for row in [edge(target, other, "out"), edge(target, target, "self")] {
        expected.push(row.key.clone());
        batch = batch.put(row);
    }
    expected.sort();
    let hidden = |to| {
        Draft::new(
            edge_key(other, to, &Name::new("b")),
            KIND_EDGE,
            whole(),
            vec![0xff],
        )
    };
    let old = edge(other, target, "c");
    batch = batch.put(archived(&old.key)).put(hidden(other));
    for row in [edge(other, target, "a"), hidden(target), old] {
        expected.push(row.key.clone());
        batch = batch.put(row);
    }
    for from in unrelated() {
        batch = batch.put(edge(EntityId(from), other, "unrelated"))
    }
    let (plain, indexed) = snapshots(batch, EDGE_BY_TO);
    assert!(plain.indexed(&EDGE_BY_TO, &target.0.to_stored()).is_none());
    assert_eq!(parts_of(&plain, &entity_key(target)), expected);
    assert_eq!(plain.scans(&TABLE_EDGE), 1);
    for id in [target.0, other.0].into_iter().chain(unrelated()) {
        let key = entity_key(EntityId(id));
        assert_eq!(parts_of(&indexed, &key), parts_of(&plain, &key));
    }
    assert_eq!(indexed.scans(&TABLE_EDGE), 0);
}

#[test]
fn removing_a_person_rewrites_only_their_lists_and_keeps_their_readers() {
    use Holder::{Person, Power};
    let (person, other) = (id("person"), id("other"));
    let list = |who, mut named: Vec<Holder>| {
        named.sort();
        let key = holders_key(&entity_key(EntityId(who)));
        draft(key, KIND_HOLDERS, whole(), &Holders { named })
            .with_readers(Some(Readers::named([who])))
    };
    let mut batch = Batch::new()
        .put(list(id("alone"), vec![Person(person)]))
        .put(list(other, vec![Person(other), Person(person)]))
        .put(list(
            id("mixed"),
            vec![Person(person), Power(Name::new("test.read"))],
        ));
    for who in unrelated() {
        batch = batch.put(list(who, vec![Person(who)]))
    }
    let (plain, indexed) = snapshots(batch, HOLDERS_BY_PERSON);
    let changes = holders_without(&indexed, person);
    assert_eq!(changes.wants.len(), 3);
    for want in changes.wants {
        let Want::Put(draft) = want else {
            panic!("a list must be rewritten")
        };
        let old = plain.get(&draft.key).unwrap();
        assert_eq!(draft.readers, old.readers);
        let mut list = old.body::<Holders>().unwrap();
        list.named.retain(|h| *h != Person(person));
        assert_eq!(draft.body, stored::bytes(&list));
    }
    for who in [person, other].into_iter().chain(unrelated()) {
        assert_eq!(holders_without(&indexed, who), holders_without(&plain, who));
    }
    assert!(plain.scans(&TABLE_HOLDERS) > 0);
    assert_eq!(indexed.scans(&TABLE_HOLDERS), 0);
}

#[test]
fn a_plain_delete_requires_the_same_visibility_as_a_put() {
    use core_rows::store::{KindDecl, Shape};
    let mut v = Vault::new();
    let table = Name::new("voice.print");
    let note = Name::new("notes.row");
    let restricted = KindDecl::new(table.clone(), table.clone(), Shape::Table)
        .read_by(ReaderRule::ReadersOfSources);
    let kinds = register(vec![
        restricted,
        KindDecl::new(note.clone(), note.clone(), Shape::Table),
    ]);
    let key = |table, name, suffix: &[u8]| {
        RowKey::new(table, [id(name).to_stored().as_slice(), suffix].concat())
    };
    let print = key(table.clone(), "a", b"/print");
    let free = key(note, "a", b"/note");
    let draft = |k: &RowKey| Draft::new(k.clone(), k.table.clone(), whole(), b"bytes".to_vec());
    v.apply(
        &human(10),
        Batch::new().put(draft(&print)).put(draft(&free)),
    );
    let view = v.view();
    let delete = |shown, key: &RowKey| {
        delete_of_table_row(SideRows(&view), &|_: &RowKey| shown, &kinds, key)
    };
    assert_eq!(delete(false, &print).unwrap_err().word, words::NOT_SHOWN);
    assert!(delete(true, &print).is_ok());
    assert!(delete(false, &free).is_ok());
    assert!(delete(false, &key(table, "b", b"/print")).is_ok());
}
