//! The compiled body of the documents pack. Every entry is called by the Gate after it judged the call; a body
//! answers output bytes and a batch, and judges no permission.
//!
//! - [`edit`]: `edit` and `write_whole` (PORT of the old `entity_doc/verbs.rs`): anchors resolved through the
//!   core's cursors, ONE operation of the core's per call.
//! - [`forks`]: `fork`, `rewrite`, `accept`, `undo_accept`, `reject`, `withdraw`, `reopen` (PORT of the old
//!   `entity_doc/forks.rs`): the fork's row and its life; a merge is the core's import.
//! - [`read`]: `read` and `anchor` (PORT of the old `entity_doc/pins.rs`).
//! - [`layout`]: the layout half of `edit` and `read`, for an entity whose kind declares one.
//! - [`preset`]: a text a pack ships, named by its pack and path, and its forks.
//!
//! No text is kept, spliced or merged here: every text is a read of the core's (`MemoryCalls::read_at`), every
//! change one call of `edit`, `fork_at` or `import`, and where the document has a layout too, one call of the core's
//! move for both bodies. A refusal of those calls passes through with the core's word.

mod bundle;
#[cfg(test)]
mod bundle_tests;
mod edit;
mod forks;
mod generation;
mod layout;
mod preset;
mod read;

#[cfg(test)]
pub(crate) use edit::{changed_runs, smallest_change};

use crate::declaration::{PACK_TEXT, declaration};
use crate::forms::{AcceptArgs, AcceptHow, ForkRow, ForkState, HeadMoveRow, ProposalRow};
use crate::receipt_admission::{ProcessClass, class_of_writer};
use crate::{kinds, verbs, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::document::{CharId, DocumentId, DocumentRead, OpId, TextCursor, Version};
use core_pack_api::layout::DocumentCut;
use core_pack_api::rows::memory::{EntityId, MemoryCalls, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, DocumentForm, Draft, Expected, KindDecl, Row, RowKey, Shape, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeSet;

/// The purpose of a proposal's id: made from the entity and the act that started it.
pub const PURPOSE_PROPOSAL: Purpose = Purpose::new("documents.proposal");
/// The purpose of a head move's id: made from the fork and the act that moved the head.
pub const PURPOSE_HEAD_MOVE: Purpose = Purpose::new("documents.head_move");

/// The compiled body; it holds its own declaration.
#[derive(Clone, Debug)]
pub struct DocumentsBody {
    declaration: Declaration,
    pin: Pin,
}

impl DocumentsBody {
    pub fn new() -> DocumentsBody {
        let declaration = declaration();
        let pin = declaration.pin();
        DocumentsBody { declaration, pin }
    }

    pub fn declaration(&self) -> &Declaration {
        &self.declaration
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration.kinds.iter().find(|k| &k.name == name).expect("the declaration holds the pack's three kinds")
    }

    /// The arguments of a verb, read strictly: a byte past the form refuses the call.
    fn args<T: DeserializeOwned>(&self, name: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let verb = self.declaration.verbs.iter().find(|v| &v.name == name).ok_or_else(|| no_such_entry(name))?;
        let frame = read_input(verb, &cx.place, input)?;
        strict_decode(&frame.args)
    }

    /// A Setting from the values in force; a key not handed in reads as its default.
    fn setting(&self, cx: &ActContext, key: &Name) -> core_pack_api::decls::setting::Value {
        let decl = self.declaration.keys.iter().find(|k| &k.name == key)
            .expect("the declaration holds the pack's keys");
        cx.settings.get(key).cloned().unwrap_or_else(|| decl.default.clone())
    }
}

impl Default for DocumentsBody {
    fn default() -> DocumentsBody {
        DocumentsBody::new()
    }
}

impl CompiledBody for DocumentsBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let act = Act { body: self, cx, view, memory: core.memory(), core };
        if name == &verbs::EDIT {
            edit::edit(&act, self.args(name, cx, input)?)
        } else if name == &verbs::WRITE_WHOLE {
            edit::write_whole(&act, self.args(name, cx, input)?)
        } else if name == &verbs::FORK {
            forks::fork(&act, self.args(name, cx, input)?)
        } else if name == &verbs::REWRITE {
            forks::rewrite(&act, self.args(name, cx, input)?)
        } else if name == &verbs::STAGE_BUNDLE {
            bundle::stage(&act, self.args(name, cx, input)?)
        } else if name == &verbs::ACCEPT {
            forks::accept(&act, self.args(name, cx, input)?)
        } else if name == &verbs::UNDO_ACCEPT {
            forks::undo_accept(&act, self.args(name, cx, input)?)
        } else if name == &verbs::REJECT {
            forks::archive(&act, self.args(name, cx, input)?, forks::Archive::Reject)
        } else if name == &verbs::WITHDRAW {
            forks::archive(&act, self.args(name, cx, input)?, forks::Archive::Withdraw)
        } else if name == &verbs::REOPEN {
            forks::reopen(&act, self.args(name, cx, input)?)
        } else if name == &verbs::READ {
            read::read(&act, self.args(name, cx, input)?)
        } else if name == &verbs::ANCHOR {
            read::anchor(&act, self.args(name, cx, input)?)
        } else {
            Err(no_such_entry(name))
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_such_entry(hook))
    }

    fn shipped_files(&self) -> Vec<(&'static str, &'static [u8])> {
        vec![("PACK.md", PACK_TEXT)]
    }

    /// A merge at the very version staged: it brings in what the new file changes and keeps what the vault wrote.
    fn settles_update(&self, line: DocumentId, at: &DocumentCut) -> Option<(Name, Vec<u8>)> {
        let accept = AcceptArgs::ForkAt { fork: line, how: AcceptHow::Merge, at: at.clone() };
        Some((verbs::ACCEPT, encode(&accept)))
    }
}

/// What every entry is handed, in one value.
pub(crate) struct Act<'a> {
    pub body: &'a DocumentsBody,
    pub cx: &'a ActContext,
    pub view: &'a dyn View,
    pub memory: &'a dyn MemoryCalls,
    pub core: &'a dyn CoreCalls,
}

impl Act<'_> {
    /// The writer of this act: the proved writer as the Gate gives it to Memory (an agent invited as a person writes
    /// as an agent). A Memory made for no act (a stand-in of a test) gives none: the caller's kind then.
    pub fn writer(&self) -> WriteContext {
        let by_kind = || {
            let class = match self.cx.actor.kind {
                HolderKind::Person => WriterClass::Human,
                HolderKind::Machine => WriterClass::Machine,
                HolderKind::Pack => WriterClass::Agent,
            };
            Writer { id: self.cx.actor.id, class }
        };
        WriteContext { writer: self.memory.writer().unwrap_or_else(by_kind), at: self.cx.at }
    }

    /// Where a text this act writes comes from, by the proved writer's class (Memory's rule, the source follows the
    /// writer): a person's own statement, what a model made, or a machine's or an outside writer's tool output.
    pub fn source(&self) -> Source {
        let class = self.writer().writer.class;
        match (class_of_writer(class == WriterClass::Human), class) {
            (ProcessClass::Stated, _) => Source::UserStated,
            (ProcessClass::Concluded, WriterClass::Agent) => Source::Generated,
            // The core's upkeep writes no text: Memory refuses it under any label.
            (ProcessClass::Concluded, _) => Source::ToolOutput,
        }
    }

    /// The entity's row as this act's view gives it, with the kind the core's text layer is called with: the
    /// entity's OWN kind (another pack's), named by its row. The core judges whether that kind holds a text
    /// document and whether this act may write it; this body trusts neither.
    pub fn entity(&self, entity: EntityId) -> Result<(Place, KindDecl), Refusal> {
        let row = self.view.get(&entity_key(entity)).ok_or_else(|| Refusal::new(words::NOT_SHOWN, "no such entity is shown to this act"))?;
        let kind = KindDecl::new(row.kind.clone(), TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) });
        Ok((row.place, kind))
    }

    /// A read of the core's text layer; one answer where it gives nothing. A version named is read only on its own
    /// line ([`Act::version_is_of_line`]).
    pub fn text(&self, document: DocumentId, at: Option<&Version>) -> Result<DocumentRead, Refusal> {
        if let Some(at) = at {
            self.version_is_of_line(document, at)?;
        }
        self.memory.read_at(self.view, document, at).ok_or_else(|| Refusal::new(words::NOT_SHOWN, "the core's text layer gives this act no read of that document at that version"))
    }

    /// The core's read folds every head it is handed for the entity (need DOCED-VERSION-OF-LINE): a fork's version
    /// named as a version of the head would read the fork's text there, an archived fork's too, and a version of the
    /// head named on a fork would read the head's. So a version is read on a line only when it names no operation of
    /// another line that was not brought into this one (old `entity_doc/verbs.rs` lines 438 to 474: an origin the
    /// line does not know fails closed):
    /// - a version every head of which the line holds (its live read; for a fork also its opening and its base) names
    ///   none: no other line is read;
    /// - on a fork, a head that stands live on the head and is not of the fork's line was written on the head after
    ///   the fork opened: not shown;
    /// - else an operation of a fork that is not merged or switched (its opening, its heads and the operations of its
    ///   characters, less those of its base) is not shown. That last scan reads each such fork whole; it ends with the
    ///   core's line check.
    ///
    /// What the pack cannot see (an operation whose characters were all taken out on its line since) is the core's.
    pub fn version_is_of_line(&self, document: DocumentId, at: &Version) -> Result<(), Refusal> {
        let ops = |read: Option<DocumentRead>| -> BTreeSet<OpId> { read.map(|read| read.version.heads.into_iter().chain(read.places.into_iter().map(|place| place.op)).collect()).unwrap_or_default() };
        let head = DocumentId::head(document.entity);
        let mut line = ops(self.memory.read_at(self.view, document, None));
        if let Some(opened) = document.fork {
            let row = self.fork_row(document)?;
            line.insert(opened);
            line.extend(ops(self.memory.read_at(self.view, head, Some(&row.base))));
        }
        let unknown: Vec<&OpId> = at.heads.iter().filter(|op| !line.contains(op)).collect();
        if unknown.is_empty() {
            return Ok(());
        }
        if document.fork.is_some() {
            let live_on_head = ops(self.memory.read_at(self.view, head, None));
            if unknown.iter().any(|op| live_on_head.contains(op)) {
                return Err(Refusal::new(words::NOT_SHOWN, "the version is the head's, written after the fork opened: make the anchor on the fork with documents.anchor"));
            }
        }
        let mut foreign: BTreeSet<OpId> = BTreeSet::new();
        for row in self.forks_of(document.entity)? {
            if row.fork == document || matches!(row.state, ForkState::Merged | ForkState::Switched) {
                continue;
            }
            let base = ops(self.memory.read_at(self.view, head, Some(&row.base)));
            let of_fork = ops(self.memory.read_at(self.view, row.fork, None));
            foreign.extend(row.fork.fork.into_iter().chain(of_fork).filter(|op| !base.contains(op)));
        }
        if unknown.iter().any(|op| foreign.contains(op)) { Err(not_shown()) } else { Ok(()) }
    }

    /// The fork's row, for a line that is a fork and whose row this act is shown.
    pub fn fork_row(&self, fork: DocumentId) -> Result<ForkRow, Refusal> {
        let key = fork_key(fork).ok_or_else(|| Refusal::new(words::NOT_A_FORK, "the document named is the head, not a fork"))?;
        match self.view.get(&key) {
            Some(row) => stored(row),
            None => self.unsettled(fork)?.ok_or_else(not_shown),
        }
    }

    /// A line that is read and forked: the head, or a fork whose row this act is shown and that is not archived.
    /// The text of a rejected or a withdrawn fork is kept by the core and is read again after `documents.reopen`.
    pub fn line_is_read(&self, document: DocumentId) -> Result<Option<ForkRow>, Refusal> {
        self.may_read(document.entity)?;
        if document.fork.is_none() {
            return Ok(None);
        }
        let row = self.fork_row(document)?;
        if row.state.is_archived() {
            return Err(Refusal::new(words::FORK_NOT_OPEN, "the fork is archived: documents.reopen opens it again and its text is read again"));
        }
        Ok(Some(row))
    }

    /// Every row of one of the pack's tables under an entity that this act's view gives.
    pub fn rows_of<T: Serialize + DeserializeOwned>(&self, table: &Name, entity: EntityId) -> Vec<T> {
        self.view.scan(table, &under(entity, &[])).into_iter().filter_map(|(_, row)| row.read_in_form().ok()).collect()
    }

    /// The batch that puts one row of the pack's, written from its entity.
    pub fn put<T: Serialize>(&self, kind: &Name, key: RowKey, place: &Place, entity: EntityId, row: &T) -> Result<Batch, Refusal> {
        // The put holds only if the row is still as this act read it (there, with these bytes, or not there): two
        // acts that settle one fork from the same reading cannot both land.
        let expected = self.view.get(&key).map_or(Expected::Absent, |row| Expected::Version(row.version()));
        let draft = draft(kind, key.clone(), place, row)?;
        Ok(self.memory.put_table_row(self.view, self.body.kind(kind), &self.writer(), draft, &[entity_key(entity)])?.expect(key, expected))
    }

    pub fn put_fork(&self, place: &Place, row: &ForkRow) -> Result<Batch, Refusal> {
        let key = fork_key(row.fork).expect("a fork's row names a fork");
        self.put(&kinds::FORK, key, place, row.fork.entity, row)
    }

    pub fn put_proposal(&self, place: &Place, entity: EntityId, row: &ProposalRow) -> Result<Batch, Refusal> {
        self.put(&kinds::PROPOSAL, proposal_key(entity, row.proposal), place, entity, row)
    }

    pub fn put_head_move(&self, place: &Place, entity: EntityId, row: &HeadMoveRow) -> Result<Batch, Refusal> {
        self.put(&kinds::HEAD_MOVE, head_move_key(entity, row.head_move), place, entity, row)
    }
}

/// The offsets of the cursors one call names, found in ONE walk of the read's places (`DocumentRead::offset` walks
/// them for each cursor): its size is the number of cursors named, never the text's. It answers as that offset does.
pub(crate) struct OffsetsOfARead(std::collections::BTreeMap<CharId, usize>);

impl OffsetsOfARead {
    pub fn of<'c>(read: &DocumentRead, cursors: impl IntoIterator<Item = &'c TextCursor>) -> OffsetsOfARead {
        let mut wanted: std::collections::BTreeMap<CharId, Option<usize>> = cursors.into_iter().filter_map(|cursor| cursor.after).map(|at| (at, None)).collect();
        let mut left = wanted.len();
        for (at, place) in read.places.iter().enumerate() {
            if left == 0 {
                break;
            }
            // The first place that is the cursor's character holds, as `DocumentRead::offset` finds it.
            if let Some(slot @ None) = wanted.get_mut(place) {
                *slot = Some(at + 1);
                left -= 1;
            }
        }
        OffsetsOfARead(wanted.into_iter().filter_map(|(place, offset)| Some((place, offset?))).collect())
    }

    /// The offset of `cursor`, one of those named; `None` when its character is not one of the read's.
    pub fn of_cursor(&self, cursor: &TextCursor) -> Option<usize> {
        match cursor.after {
            None => Some(0),
            Some(at) => self.0.get(&at).copied(),
        }
    }
}

/// One row of the pack's in its stored form.
fn draft<T: Serialize>(kind: &Name, key: RowKey, place: &Place, row: &T) -> Result<Draft, Refusal> {
    Draft::in_form(key, kind.clone(), place.clone(), row).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the row does not encode in its stored form"))
}

/// The key of an entity's row in Memory's table.
pub fn entity_key(entity: EntityId) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, entity.id())
}

/// `<entity id>/<rest>`: every row of the pack's sits under its entity.
fn under(entity: EntityId, rest: &[u8]) -> Vec<u8> {
    let mut key = entity.id().to_stored().to_vec();
    key.push(b'/');
    key.extend_from_slice(rest);
    key
}

/// The key of a fork's row; `None` for the head.
pub fn fork_key(fork: DocumentId) -> Option<RowKey> {
    Some(RowKey::new(kinds::FORK, under(fork.entity, &fork.fork?.id().to_stored())))
}

pub fn proposal_key(entity: EntityId, proposal: Id) -> RowKey {
    RowKey::new(kinds::PROPOSAL, under(entity, &proposal.to_stored()))
}

pub fn head_move_key(entity: EntityId, head_move: Id) -> RowKey {
    RowKey::new(kinds::HEAD_MOVE, under(entity, &head_move.to_stored()))
}

/// A stored row of the pack's, read by name; a row that does not read is one that is not there.
pub(crate) fn stored<T: Serialize + DeserializeOwned>(row: Row) -> Result<T, Refusal> {
    row.read_in_form().map_err(|_| not_shown())
}

/// Decodes a form and refuses any byte past it.
pub(crate) fn strict_decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, Refusal> {
    match postcard::take_from_bytes::<T>(bytes) {
        Ok((value, [])) => Ok(value),
        Ok((_, rest)) => Err(Refusal::new(words::INPUT_UNREADABLE, format!("{} bytes past the form; a caller hands in no size", rest.len()))),
        Err(_) => Err(Refusal::new(words::INPUT_UNREADABLE, "the arguments do not decode as the verb's form")),
    }
}

pub(crate) fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("the pack's forms are plain data")
}

/// A write's answer: output, batch and the word it ends in.
pub(crate) fn done<T: Serialize>(value: &T, batch: Batch, ends_in: Option<Name>) -> Result<Answer, Refusal> {
    Ok(Answer { output: encode(value), batch, ends_in, ..Answer::default() })
}

pub(crate) fn over_bound(what: &str) -> Refusal {
    Refusal::new(words::OVER_BOUND, format!("{what} is over the ceiling of the form"))
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("the documents pack has no entry {name}"))
}

/// The one word for what is not there or not shown: the entity, a version, a fork's row.
pub(crate) fn not_shown() -> Refusal {
    Refusal::new(words::NOT_SHOWN, "no such document, version or fork is shown to this act")
}
