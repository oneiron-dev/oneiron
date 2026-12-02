//! A small test pack IN THE PLACE OF `code-history`, which is not built yet. It keeps what only that pack keeps, in
//! the forms its brief gives (section 2): a repository is an Entity of Memory's (`code.repository`), a pointer is a
//! row of the table `code.pointer`, and `code.pointer.advance` expects the old value or refuses
//! `code.pointer_moved`. A commit here is an id made from its parent and its
//! changes: no tree is folded, so nothing of this stand-in proves that two changes compose. The argument forms are
//! the ones `pack-merge-queue` reads from the brief's one line each (its `NAMES[code-history]` places), not
//! `code-history`'s published forms. `code.pointer.read` is this stand-in's own, for the tests' asserts.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::rows::memory::{EntityId, NewEntity, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, PlaceFrom, Undo, VerbDecl, Version, read_input};
use serde::{Deserialize, Serialize};

pub const PACK: Name = Name::new("code");
pub const REGISTER: Name = Name::new("code.repo.register");
pub const COMMIT_RECORD: Name = Name::new("code.commit.record");
pub const POINTER_ADVANCE: Name = Name::new("code.pointer.advance");
pub const POINTER_READ: Name = Name::new("code.pointer.read");
pub const POINTER: Name = Name::new("code.pointer");
const REPOSITORY: Name = Name::new("code.repository");
const COMMIT: Name = Name::new("code.commit");
const ROWS: Name = Name::new("code.rows");
/// The effect of a pointer's move, apart from the stand-in's other rows: a test writes the Owner's row "always ask"
/// about it, and the move is then the one nested act of the queue that is held for a person.
pub const POINTER_MOVES: Name = Name::new("code.pointer_moves");
const POINTER_MOVED: Name = Name::new("code.pointer_moved");
const COMMIT_ID: Purpose = Purpose::new("code.commit");
const VERSION_MISSING: Name = Name::new("code.version_missing");

/// The one change this stand-in refuses to commit, with the word its brief names for a version that is not there.
pub fn missing_change() -> Id {
    Id::of(COMMIT_ID, &[b"a change that is not there"])
}

/// Two changes this stand-in refuses to commit TOGETHER (each alone commits): they stand for two changes whose
/// edits of one file do not compose. The word is this stand-in's own; the queue reads no word of a refused commit.
pub fn overlapping_changes() -> [Id; 2] {
    [Id::of(COMMIT_ID, &[b"an overlapping change, one"]), Id::of(COMMIT_ID, &[b"an overlapping change, two"])]
}
const CHANGES_OVERLAP: Name = Name::new("code.changes_overlap");

#[derive(Serialize, Deserialize)]
pub struct RegisterArgs {
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitRecordArgs {
    pub repository: Id,
    pub parent: Id,
    pub changes: Vec<Id>,
    pub evidence: Vec<Id>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitRecorded {
    pub commit: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PointerAdvanceArgs {
    pub repository: Id,
    pub pointer: String,
    pub expected: Option<Id>,
    pub to: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PointerAdvanced {
    pub to: Id,
}

#[derive(Serialize, Deserialize)]
pub struct PointerReadArgs {
    pub repository: Id,
    pub pointer: String,
}

/// A pointer's row: the commit it names, and how many times it was moved (so that a test counts "once").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PointerRow {
    pub to: Id,
    pub moves: u32,
}

fn repository_kind() -> KindDecl {
    KindDecl::new(REPOSITORY, TABLE_ENTITY, Shape::Entity { document: None })
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 0, 1));
    d.body = BodyForm::Compiled;
    d.kinds = vec![repository_kind(), KindDecl::new(POINTER, POINTER, Shape::Table), KindDecl::new(COMMIT, COMMIT, Shape::Table)];
    d.effects = vec![EffectDecl { name: ROWS, guarded: false }, EffectDecl { name: POINTER_MOVES, guarded: false }];
    let form = |last: &str| Name::parse(&format!("code.form.{last}")).expect("a name");
    let write = |name: Name, undo: Undo| VerbDecl { place: PlaceFrom::Input, ..VerbDecl::write(name.clone(), form("args"), form("answer"), REVERSIBLE_WORK, undo, &[ROWS]) };
    d.verbs = vec![
        write(REGISTER, Undo::Unstated),
        write(COMMIT_RECORD, Undo::Unstated),
        // Its brief: undo ByVerb `code.pointer.advance`. The brief's power `code.head.advance` is not a name a
        // build declares: the power is the verb's own name.
        VerbDecl { place: PlaceFrom::Input, ..VerbDecl::write(POINTER_ADVANCE, form("args"), form("answer"), REVERSIBLE_WORK, Undo::ByVerb { verb: POINTER_ADVANCE }, &[ROWS, POINTER_MOVES]) },
        VerbDecl { place: PlaceFrom::Input, ..VerbDecl::read(POINTER_READ, form("args"), form("answer")) },
    ];
    d.words.error_words = vec![POINTER_MOVED, VERSION_MISSING, CHANGES_OVERLAP];
    d
}

/// The id of the commit of `changes` on `parent`: a test names a staged tree with it.
pub fn commit_id(repository: Id, parent: Id, changes: &[Id]) -> Id {
    let mut parts = vec![repository.to_stored().to_vec(), parent.to_stored().to_vec()];
    parts.extend(changes.iter().map(|change| change.to_stored().to_vec()));
    Id::of(COMMIT_ID, &parts.iter().map(Vec::as_slice).collect::<Vec<_>>())
}

pub fn pointer_key(repository: Id, pointer: &str) -> RowKey {
    RowKey::new(POINTER, [&repository.to_stored()[..], b"/".as_slice(), pointer.as_bytes()].concat())
}

pub struct CodeStandIn(Pin);

impl CodeStandIn {
    pub fn new() -> CodeStandIn {
        CodeStandIn(declaration().pin())
    }
}

fn answer<T: Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: postcard::to_allocvec(output).expect("plain data"), batch, ..Answer::default() })
}

impl CompiledBody for CodeStandIn {
    fn pin(&self) -> Pin {
        self.0.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let decl = declaration();
        let verb = decl.verbs.iter().find(|v| &v.name == name).expect("a verb of the stand-in");
        let args = read_input(verb, &cx.place, input)?.args;
        if name == &REGISTER {
            let register: RegisterArgs = postcard::from_bytes(&args).expect("register args");
            let writer = WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Human }, at: cx.at };
            // A test asks for a repository that only the Owner is shown by its name.
            let level = if register.name.starts_with("a sealed") { level::SEALED } else { level::PRIVATE };
            let new = NewEntity { origin: cx.act.to_stored().to_vec(), place: cx.place, label: register.name, fields: Default::default(), level, document: None, source: Source::UserStated, written_from: Vec::new() };
            let (EntityId(id), batch) = core.memory().put_entity(view, &repository_kind(), &writer, new)?;
            answer(&id, batch)
        } else if name == &COMMIT_RECORD {
            let record: CommitRecordArgs = postcard::from_bytes(&args).expect("commit args");
            // A change this stand-in was told nothing of applies; the one a test names as missing does not.
            if record.changes.contains(&missing_change()) {
                return Err(Refusal::new(VERSION_MISSING, "a change of the commit is not there"));
            }
            if overlapping_changes().iter().all(|change| record.changes.contains(change)) {
                return Err(Refusal::new(CHANGES_OVERLAP, "two changes of the commit do not compose"));
            }
            let commit = commit_id(record.repository, record.parent, &record.changes);
            answer(&CommitRecorded { commit }, Batch::new().put(Draft::of(RowKey::by_id(COMMIT, commit), COMMIT, cx.place, &record)))
        } else if name == &POINTER_ADVANCE {
            let advance: PointerAdvanceArgs = postcard::from_bytes(&args).expect("advance args");
            let key = pointer_key(advance.repository, &advance.pointer);
            let stands = view.get(&key).filter(|row| row.place.is_inside(&cx.place));
            let now: Option<PointerRow> = stands.as_ref().and_then(|row| row.read());
            // A test names a commit no pointer may reach (the pointer `refused` names it): a move to it is refused,
            // and not as a pointer that moved.
            let refused: Option<PointerRow> = view.get(&pointer_key(advance.repository, "refused")).and_then(|row| row.read());
            if advance.pointer != "refused" && refused.map(|row| row.to) == Some(advance.to) {
                return Err(Refusal::new(VERSION_MISSING, "a test told the stand-in to refuse this commit"));
            }
            if now.map(|row| row.to) != advance.expected {
                return Err(Refusal::new(POINTER_MOVED, format!("the pointer {} does not name the expected commit", advance.pointer)));
            }
            let expected = stands.map_or(Expected::Absent, |row| Expected::Version(row.version()));
            let row = PointerRow { to: advance.to, moves: now.map_or(0, |row| row.moves) + 1 };
            answer(&PointerAdvanced { to: advance.to }, Batch::new().expect(key.clone(), expected).put(Draft::of(key, POINTER, cx.place, &row)))
        } else {
            let read: PointerReadArgs = postcard::from_bytes(&args).expect("read args");
            let row: Option<PointerRow> = view.get(&pointer_key(read.repository, &read.pointer)).filter(|row| row.place.is_inside(&cx.place)).and_then(|row| row.read());
            answer(&row, Batch::new())
        }
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
