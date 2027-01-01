//! Two compiled packs on one in-memory store. Build normal batches with Memory
//! so lineage, marks, reader lists and index entries change together.
use crate::{
    folded::Folded,
    types::{ReadState, Times},
    verbs::VerbTable,
    view::{BodyOf, NarrowedView, Reader},
};
use core_base::{
    fingerprint::{Id, Purpose},
    register::Name,
};
use core_pack::{Tables, put_together};
use core_pack_api::{BodyForm, Declaration, Version};
use core_project::{InForce, ProjectId, ProjectState, Seats, Slice};
use core_rows::memory::{
    EntityBody, EntityId, Holder, Holders, KIND_HOLDERS, NewRecord, Source, TABLE_CLAIM,
    TABLE_ENTITY, TABLE_RECORD, WriteContext, Writer, WriterClass,
};
use core_rows::readers::Readers;
use core_rows::replica::CopyState;
use core_rows::scope::{Moment, Place, ScopeValue, Sight, Window};
use core_rows::store::{
    Batch, Change, DocumentForm, Draft, KindDecl, ReaderRule, RowKey, Shape, Stamp, View, Want,
};
use core_scope::{KIND_RELEASE, KIND_ROOM_ROSTER, TABLE_RELEASE, TABLE_ROOM};
use core_store::{Store, WriteHandle};
use std::sync::Arc;

pub(crate) const NOTES: Name = Name::new("notes");
pub(crate) const NOTE: Name = Name::new("notes.note");
pub(crate) const SECOND_NOTE: Name = Name::new("notes.other");
pub(crate) const PAGE: Name = Name::new("notes.page");
pub(crate) const HELD_PAGE: Name = Name::new("notes.private");
pub(crate) const SIMPLE_PAGE: Name = Name::new("notes.entry");
pub(crate) const CLAIM_KIND: Name = Name::new("notes.claim");
pub(crate) const PLAIN_TABLE: Name = Name::new("notes.plain");
pub(crate) const PLAIN_UNDECL: Name = Name::new("notes.plain_undecl");
pub(crate) const PLAIN_SRC: Name = Name::new("notes.plain_src");
pub(crate) const OTHER_PACK: Name = Name::new("other");
pub(crate) const OTHER_NOTE: Name = Name::new("other.note");
pub(crate) const OTHER_PAGE: Name = Name::new("other.page");
pub(crate) const OTHER_HELD: Name = Name::new("other.private");
pub(crate) const FOREIGN_TABLE: Name = Name::new("other.table");
pub(crate) const FILE_VERSION: Name = Name::new("other.version");

pub(crate) fn id(s: &str) -> Id {
    Id::of(Purpose::new("test.gate.view"), &[s.as_bytes()])
}
pub(crate) fn world(s: &str) -> Place {
    Place::whole_world(id(s))
}

fn tables() -> Arc<Tables> {
    let mut core = core_pack::declaration_part();
    core.kinds.extend(core_memory::kinds());
    core.kinds.extend(core_project::kinds());
    core.kinds.extend([
        KindDecl::new(KIND_RELEASE, TABLE_RELEASE, Shape::Table),
        KindDecl::new(KIND_ROOM_ROSTER, TABLE_ROOM, Shape::Table),
    ]);
    let indexed = |name| {
        let mut kind = KindDecl::new(name, TABLE_RECORD, Shape::Record);
        kind.indexed.words = true;
        kind
    };
    let page = |kind| {
        KindDecl::new(
            kind,
            TABLE_ENTITY,
            Shape::Entity {
                document: Some(DocumentForm::Text),
            },
        )
    };
    let pack = |name, note, open, held| {
        let mut decl = Declaration::new(name, Version::new(1, 0, 0));
        decl.body = BodyForm::Compiled;
        decl.kinds = vec![
            indexed(note),
            page(open),
            page(held).read_by(ReaderRule::Holders),
        ];
        decl
    };
    let mut notes = pack(NOTES, NOTE, PAGE, HELD_PAGE);
    notes.kinds.extend([
        indexed(SECOND_NOTE),
        KindDecl::new(SIMPLE_PAGE, TABLE_ENTITY, Shape::Entity { document: None }),
        KindDecl::new(CLAIM_KIND, TABLE_CLAIM, Shape::Claim),
        KindDecl::new(PLAIN_UNDECL, PLAIN_TABLE, Shape::Table),
        KindDecl::new(PLAIN_SRC, PLAIN_TABLE, Shape::Table).read_by(ReaderRule::ReadersOfSources),
    ]);
    notes.hears.push(FILE_VERSION);
    let mut other = pack(OTHER_PACK, OTHER_NOTE, OTHER_PAGE, OTHER_HELD);
    other
        .kinds
        .push(KindDecl::new(FOREIGN_TABLE, FOREIGN_TABLE, Shape::Table));
    other
        .kinds
        .push(KindDecl::new(FILE_VERSION, FILE_VERSION, Shape::Table));
    Arc::new(put_together(&core, &[notes, other]).unwrap())
}

pub(crate) struct Vault {
    pub(crate) store: Store,
    pub(crate) write: WriteHandle,
    pub(crate) tables: Arc<Tables>,
}

pub(crate) fn vault() -> Vault {
    let tables = tables();
    let (store, mut write) = Store::open_in_memory();
    write.set_kinds(&tables.kinds).unwrap();
    Vault {
        store,
        write,
        tables,
    }
}

pub(crate) fn read(v: &Vault) -> ReadState {
    ReadState {
        snapshot: v.store.snapshot(),
        folded: Arc::new(Folded::empty()),
        tables: v.tables.clone(),
        verbs: Arc::new(VerbTable::default()),
        copy: CopyState {
            storage: id("copy"),
            joined: true,
        },
        machine: id("this machine"),
        times: Times {
            recording: Moment(100),
            authority: Moment(100),
        },
    }
}

pub(crate) fn owner() -> Reader {
    Reader::Everything {
        reader: id("owner"),
        at: Moment(100),
    }
}
pub(crate) fn person(name: &str, places: &[Place], floor: u8) -> Reader {
    Reader::Value(scope_for(name, places, floor))
}

pub(crate) fn scope_for(name: &str, places: &[Place], floor: u8) -> ScopeValue {
    ScopeValue {
        reader: id(name),
        at: Moment(100),
        sights: places
            .iter()
            .map(|&place| Sight {
                place,
                window: Window::ALWAYS,
                floor,
            })
            .collect(),
    }
}

pub(crate) fn view(v: &Vault, caller: Reader) -> NarrowedView {
    NarrowedView::new(&read(v), BodyOf::Pack(NOTES), caller, vec![])
}

pub(crate) fn context(when: u64) -> WriteContext {
    human_write(id("owner"), when)
}

pub(crate) fn human_write(id: Id, when: u64) -> WriteContext {
    WriteContext {
        writer: Writer {
            id,
            class: WriterClass::Human,
        },
        at: Moment(when),
    }
}

pub(crate) fn private_page(
    view: &dyn View,
    kind: &KindDecl,
    cx: &WriteContext,
    place: Place,
    label: &str,
    from: &[RowKey],
) -> (EntityId, Batch) {
    let entity = core_memory::entity_id(&kind.name, &cx.at.0.to_be_bytes());
    let mut body = EntityBody::new(kind.name.clone(), label);
    body.level = core_rows::scope::level::PRIVATE;
    let mut batch = core_memory::put_entity(view, kind, cx, entity, place, &body, from).unwrap();
    if kind.readers == ReaderRule::Holders {
        for want in &mut batch.wants {
            if let Want::Put(draft) = want {
                draft.readers = Some(Readers::named([cx.writer.id]));
            }
        }
    }
    (entity, batch)
}

pub(crate) fn first_edit(
    view: &dyn View,
    kind: &KindDecl,
    cx: &WriteContext,
    entity: EntityId,
    text: &str,
) -> Batch {
    let edit = core_memory::DocumentChange {
        offset: 0,
        remove: 0,
        insert: text.into(),
        source: Source::UserStated,
        written_from: vec![],
    };
    core_memory::edit_document(view, kind, cx, entity, edit).unwrap()
}

pub(crate) fn stamp(when: u64) -> Stamp {
    Stamp {
        who: id("owner"),
        when: Moment(when),
        basis: id("receipt"),
        machine: id("this machine"),
    }
}

pub(crate) fn project_draft(project: ProjectId, place: Place, parents: Vec<ProjectId>) -> Draft {
    let state = InForce {
        project,
        state: ProjectState::Started,
        head: None,
        seats: Seats {
            parents,
            ..Seats::default()
        },
        goal: None,
        home_room: id("room"),
        place,
        slice: Slice::whole(),
        fork: None,
        folded: core_project::revision::folded_digest(&Default::default()),
        quarantined: vec![],
        held_aside: vec![],
    };
    Draft::of(
        core_project::read::in_force_key(project),
        core_project::KIND_IN_FORCE,
        place,
        &state,
    )
}

pub(crate) fn delete_mark(row: &RowKey, kind: Name, place: Place, at: u64) -> Draft {
    let mark = core_memory::Mark::Deleted {
        at: Moment(at),
        by_retention: false,
        parts: vec![],
        kind: Some(kind),
    };
    Draft::of(
        core_memory::mark_key_of(row),
        core_memory::shapes::KIND_DELETE_MARK,
        place,
        &mark,
    )
}

pub(crate) fn held(key: &RowKey, place: Place, names: &[&str]) -> Draft {
    let mut named: Vec<_> = names.iter().map(|name| Holder::Person(id(name))).collect();
    named.sort();
    Draft::of(
        core_memory::holders_key(key),
        KIND_HOLDERS,
        place,
        &Holders { named },
    )
}

impl Vault {
    pub(crate) fn put_word(&mut self, kind: Name, at: u64, record: NewRecord) -> RowKey {
        let mut cx = context(at);
        cx.writer.id = id("author");
        let decl = self.tables.kinds.get(&kind).unwrap();
        let (rid, batch) =
            core_memory::put_record(&self.store.snapshot(), decl, &cx, record).unwrap();
        self.apply_as(cx.writer.id, batch, at);
        RowKey::by_id(TABLE_RECORD, rid.0)
    }

    pub(crate) fn notes_view(&self, caller: Option<&str>, floor: u8) -> NarrowedView {
        let reader = |name| person(name, &[world("a")], floor);
        let pack = reader("notes-pack");
        match caller {
            None => view(self, pack).with_packs_on_the_way(&[true]),
            Some(who) => {
                NarrowedView::new(&read(self), BodyOf::Pack(NOTES), reader(who), vec![pack])
                    .with_packs_on_the_way(&[false, true])
            }
        }
    }

    pub(crate) fn put_entity(
        &mut self,
        entity: EntityId,
        body: EntityBody,
        place: Place,
        when: u64,
    ) -> RowKey {
        let view = self.store.snapshot();
        let kind = self.tables.kinds.get(&body.kind).unwrap();
        let cx = context(when);
        let batch = core_memory::put_entity(&view, kind, &cx, entity, place, &body, &[]).unwrap();
        self.apply(batch, when);
        core_memory::entity_key(entity)
    }

    pub(crate) fn note(&self, place: Place, level: u8, text: &str) -> NewRecord {
        NewRecord {
            place,
            level,
            text: text.into(),
            fields: Default::default(),
            source: Source::UserStated,
            written_from: vec![],
            origin: self.store.snapshot().seq().to_be_bytes().to_vec(),
            occurred: None,
        }
    }

    pub(crate) fn apply_as(&mut self, who: Id, batch: Batch, when: u64) {
        self.write
            .apply(Change::from_batch(batch, &Stamp { who, ..stamp(when) }))
            .unwrap();
    }

    pub(crate) fn apply(&mut self, batch: Batch, when: u64) {
        self.apply_as(id("owner"), batch, when);
    }
}
