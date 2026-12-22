//! G3: the narrowed view a body reads through, and the list of rows it served (DESIGN.md 4.3
//! item 4; step 2, 5.2 R4 and R5, seams 6 and 7).
//!
//! A body is handed `&dyn core_rows::store::View`. The Gate hands it a [`NarrowedView`]: over the
//! Store's `shown()` moment (a row of a kind this machine does not know is never given, ST-7),
//! it gives a pack's body only
//! - a row of one of Memory's tables where every reader may be shown it, by Memory's own read
//!   rule (`core_memory::read_row`, `core_memory::read_document`) with the reader's scope value;
//!   the caller is a reader, and when the act shows something to others, so is each of them;
//! - an index row of Memory's where every reader passes `core_memory::index::entry_admitted`
//!   (J7-C: Memory's rule for a body's view; a count only to a reader who sees its partition whole);
//! - a row of the pack's own plain tables: every row of a kind that declares no reader rule, and of a kind
//!   that declares one (need G95) the rows every reader may read by it (`core_memory::plain_row_shown_to`);
//! - nothing of another pack's tables or of the core's own tables.
//!
//! A core verb's body gets the whole shown view. Every `get`, `scan` and `scan_range` narrows
//! BEFORE it returns or cuts (R4: "the core narrows before any cut, count or score"), and every
//! row it gives out is recorded (R4: "the core records what the view served").
//!
//! For the builders of `call`, `tick` and `effect` (next wave):
//! - [`NarrowedView::new`] with a [`BodyOf`], the caller's [`Reader`] (from
//!   `judge::scope_of`) and the audience's readers (`judge::Audience::readers`);
//! - [`NarrowedView::served`] after the body ran: the fixed [`ServedRow`]s, for the receipt, the
//!   run's record and the readers of a derived row;
//! - [`NarrowedView::shown`] after the body ran: the same rows and every source of their words,
//!   as Scope's `Shown`, for `judge::Audience::bind` (the audience rule) and the route check.

use crate::types::{ReadState, ServedRow};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_memory::index::{INDEX_PREFIX, INDEX_TABLES};
use core_memory::{ClaimBody, EdgeBody, SourceMark};
use core_pack::Tables;
use core_rows::memory::{EntityBody, EntityId, RecordBody};
use core_rows::scope::level;
use core_rows::scope::{Moment, Place, Window};
use core_rows::store::{Batch, Draft, Expectation, ReaderRule, Row, RowIndex, RowKey, View, Want};
use core_scope::audience::Shown;
use core_scope::reader::{Proved, Sources, reader_scope};
use core_scope::{ScopeValue, Sight};
use core_store::Snapshot;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub mod run_sight;
mod word_sources;

pub use word_sources::WordSources;

/// The prefix of the tables Memory keeps: a row under it is given by Memory's read rule, reader by reader.
pub use core_rows::memory::MEMORY;
/// A table of Memory's content whose rows Memory's read judges one by one: every content table but the documents,
/// which are judged through their entity (the four tables of a conversation among them, need G50).
fn content(table: &Name) -> bool {
    *table != core_memory::shapes::TABLE_DOCUMENT && core_memory::shapes::is_content_table(table)
}

/// The purpose of the id a served row carries in Scope's `Shown` (its table and key).
pub const PURPOSE_SHOWN_ROW: Purpose = Purpose::new("gate.shown_row");

/// Whose body reads through the view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BodyOf {
    /// One of the core's own verbs: the whole shown view.
    // TRIAL[gate-g3-25]: a core verb's body gets the whole shown view, and `CoreFacts` carries no scope value of the caller, so a core verb that reads Memory for a caller cannot narrow it.
    Core,
    /// A pack's body, by the pack's name.
    Pack(Name),
}

/// Against whom one reader of a pack's body is asked the terms of a row that name people
/// ([`NarrowedView::held_for`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HeldFor {
    /// The reader itself.
    Itself,
    /// The act's caller, its first reader: a pack's own Grant on the way of a person's act keeps the caller's name.
    Caller,
    /// Nobody: a pack's own act with nobody on its way, over a row of its own pack's kind (its own job).
    OwnJob,
}

/// One reader the view is narrowed to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reader {
    /// An Owner. ILDF2 pin P1: the Owner adds no term, so it sees every world at every band. A
    /// `Place` names one world and no notion lists the worlds of a vault, so no one `ScopeValue`
    /// can say "everything"; the view makes one for each row from the worlds the row and its
    /// sources sit in (Scope's `Proved::Owner`: every band, the sealed one included), and then still
    /// asks Memory's rule (an archived or deleted row, and a derived row whose source is gone, stays
    /// withheld from the Owner too).
    // TRIAL[gate-g3-1]: "the Owner sees everything" does not fit ScopeValue (one world per Sight, no list of the vault's worlds); built as a reader whose value is made per row from the row's and its sources' worlds.
    Everything { reader: Id, at: Moment },
    /// A holder who is no Owner with the read power over the whole vault: every world, made per row
    /// as the Owner's is, and below the sealed band ("a sealed row is sealed from everyone else").
    EveryWorld { reader: Id, at: Moment },
    /// Everyone else: the value `judge::scope_of` made at one moment.
    Value(ScopeValue),
}

impl Reader {
    pub fn id(&self) -> Id {
        match self {
            Reader::Everything { reader, .. } | Reader::EveryWorld { reader, .. } => *reader,
            Reader::Value(v) => v.reader,
        }
    }

    /// The scope value of this reader for rows in `worlds`. For a [`Reader::Value`] it is the value
    /// itself; `worlds` is read only for a reader over every world. Scope's `reader_scope` makes the
    /// value: the Owner's reaches the sealed band, nobody else's does.
    pub fn value_over(&self, worlds: &BTreeSet<Id>) -> ScopeValue {
        match self {
            Reader::Value(v) => v.clone(),
            Reader::Everything { reader, at } => {
                let worlds: Vec<Id> = worlds.iter().copied().collect();
                reader_scope(*reader, *at, Proved::Owner { worlds: &worlds })
            }
            Reader::EveryWorld { reader, at } => {
                let sights: Vec<Sight> = worlds
                    .iter()
                    .map(|w| Sight {
                        place: Place::whole_world(*w),
                        window: Window::ALWAYS,
                        floor: level::RESTRICTED,
                    })
                    .collect();
                reader_scope(*reader, *at, Proved::Sights(&sights))
            }
        }
    }

    /// True for a reader whose value is made per row from the worlds the row sits in.
    fn over_every_world(&self) -> bool {
        !matches!(self, Reader::Value(_))
    }
}

/// The view a body reads through. It records every row it gives out; interior mutability, since
/// `View` reads through `&self`. It is made for one body run and dropped after it.
/// [`NarrowedView::erase_word_seen`] for the readers an act was judged with: the commit check asks it too.
pub fn erase_word_seen(
    readers: &[Reader],
    pack: &Name,
    kind: Option<&Name>,
    place: &Place,
) -> bool {
    let worlds = [place.world].into_iter().collect();
    !readers.is_empty()
        && readers.iter().all(|reader| {
            core_memory::could_see_erased(&reader.value_over(&worlds), pack, kind, place)
        })
}

pub struct NarrowedView {
    /// The store as this act reads it: as it stood at the act's start, and after each inner act of this act committed
    /// ([`NarrowedView::see_own_inner_commit`]).
    base: RefCell<Snapshot>,
    /// The stores this view read before each inner commit of this act replaced `base`, oldest first: a row served
    /// from one of them is judged as it was served ([`NarrowedView::sources`]).
    earlier: RefCell<Vec<Snapshot>>,
    tables: Arc<Tables>,
    body: BodyOf,
    /// The caller first, then each of the audience. Never empty.
    readers: Vec<Reader>,
    served: RefCell<BTreeMap<RowKey, ServedRow>>,
    /// A row served again at another version than its first (its own inner act changed it): each such reading,
    /// judged beside the first ([`NarrowedView::sources`]).
    served_again: RefCell<Vec<ServedRow>>,
    /// Exact snapshot indices in `earlier` (or `earlier.len()` for `base`) where each `(key, version)` was served.
    served_at: RefCell<BTreeMap<(RowKey, Id), Vec<usize>>>,
    made: RefCell<MadeByMemory>,
    /// The proved writer of the act this view was made for ([`NarrowedView::written_by`]).
    writer: Option<core_rows::memory::Writer>,
    /// Need G50 (TALK-N8): the act's place, for a pack's body: its scan of the four kept kinds serves only rows whose
    /// place holds it ([`NarrowedView::kept_rows_from`]). `None`: no bound.
    kept_from: Option<Place>,
    /// For each of `readers`, true when it judges a write of a core verb ([`View::callers_value`]): a PERSON or a
    /// machine on the act's way (the actor, the one it acts for), never a pack's own Grant nor the audience. The
    /// caller alone until [`NarrowedView::judging_writes_by`] says more.
    judges_writes: Vec<bool>,
    /// For each of `readers`, true when it is a PACK's own Grant on the act's way ([`NarrowedView::with_packs_on_the_way`]).
    packs: Vec<bool>,
    /// `Some` while a sum is computed that this view will keep ([`View::kept`]): the held rows read for it so far.
    summing: RefCell<Option<Vec<ServedRow>>>,
    /// Row hook-start-flat-with-notes: for each row an index entry of this act named, what its judgement asks of the
    /// row as it stands, whoever reads ([`IndexRowNow`]): read once per row and act, not once per entry and reader. It
    /// goes when the act sees its own inner commit (`base` changes).
    index_rows_now: RefCell<BTreeMap<RowKey, IndexRowNow>>,
    /// What [`NarrowedView::shown_and_proof`] last answered, until a row is served anew or the act sees its own inner
    /// commit: the call door asks it more than once of one act (`shown`, `sources`), each a read of every row served.
    shown_kept: RefCell<Option<(Vec<Shown>, bool)>>,
    /// For each entity whose document this act asked of Memory's door, whether the view gives it whole
    /// (`memory_door::ActMemory::document_given`): a find reads a note's version and its newest edit, each asking it.
    documents_given: RefCell<BTreeMap<EntityId, bool>>,
    /// Optional restrictive negative filter carried into this view under an active run cut.
    run_sight: Option<run_sight::RunSight>,
}

/// What the judgement of an index entry asks of the row it names as that row stands now, the same for every reader:
/// whether its lineage reads and no holders term holds it (`reads_now`), and whether it is a kept row or one written
/// from one (`names_kept`: only then is the reader's roster asked, `core_memory::kept_readers::roster_admits_row`).
#[derive(Clone, Copy)]
struct IndexRowNow {
    reads_now: bool,
    names_kept: bool,
}

/// A sum a view keeps beside the store (`core_store::Snapshot::keep`), under a name that says who reads: the
/// tables it was made with (the same ones, not ones like them), the sum, and the held rows that were read for it.
struct KeptSum {
    tables: Arc<Tables>,
    sum: Vec<u8>,
    held: Vec<ServedRow>,
}

/// What Memory's moves made for the body of one act, kept by the act's own view as its door answers
/// (`memory_door::ActMemory`): every expectation of the batches the moves answered with, and, whole, the batch of
/// every move that drafted a row into Memory's claim or edge table. The commit check holds a pack's batch to it:
/// an expectation the body wrote by hand asks only about the pack's own rows, and a claim or an edge enters only
/// as a move of Memory's made it, with everything that move answered beside it.
/// A body can NOT add to it: only the door writes it, with what Memory itself answered.
#[derive(Clone, Debug, Default)]
pub struct MadeByMemory {
    pub expects: Vec<Expectation>,
    pub moves: Vec<Batch>,
    /// Every batch a body handed a move that reads its sources from it (`put_table_row_in_batch`), kept when the
    /// move answered: the commit takes the act's batch only where it holds each of them as the move read it
    /// ([`MadeByMemory::handed_whole`]).
    pub handed: Vec<Batch>,
    /// Need DOCED-KIND: the batch of every move of Memory's that wrote a row of ANOTHER pack's kind which the door
    /// admitted for this act (`KindDecl::writer_admission`: an edit, a fork or an import of its document, a record put),
    /// and of every `put_entity` of the pack's OWN kind, at the key Memory made from that kind and an origin: no row of
    /// another kind rightly stands at such a key, so the pack's own move there replaces an entity put there by hand
    /// (the third run's squat). The commit takes a step that names a row of another
    /// pack's kind only as a step of one of these, held whole ([`MadeByMemory::admitted_step`]).
    pub admitted: Vec<Batch>,
}

impl MadeByMemory {
    /// True when `draft` is a row a move of Memory's drafted in this act, byte for byte, and `batch` holds
    /// everything that move answered beside it: each row it wants written (the lineage row, the index entries) and
    /// each expectation. A move's draft taken out of its batch is no move of Memory's.
    pub fn made_whole(&self, draft: &Draft, batch: &Batch) -> bool {
        let drafted = |made: &Batch| {
            made.wants
                .iter()
                .any(|want| matches!(want, Want::Put(d) if d == draft))
        };
        self.moves
            .iter()
            .any(|made| drafted(made) && Self::holds_whole(made, batch))
    }

    /// True when `batch` holds every step and every expectation of the move's batch `made` (in any order).
    pub fn holds_whole(made: &Batch, batch: &Batch) -> bool {
        made.wants.iter().all(|want| batch.wants.contains(want))
            && made.expects.iter().all(|e| batch.expects.contains(e))
    }

    /// Need DOCED-KIND: true when `step` is a step of a move kept in [`MadeByMemory::admitted`] and `batch` holds that
    /// move whole and in its order: each step and each expectation, and at each key the move writes, the batch's last
    /// step there is the move's last step there (the Store applies steps in order; a move's own delete moved after its
    /// put at one key would take out what it wrote). An archive mark, a seal, a level change or a delete of another
    /// pack's row is no such move's step.
    pub fn admitted_step(&self, step: &Want, batch: &Batch) -> bool {
        let in_order = |made: &Batch| {
            made.wants.iter().all(|want| {
                key_of(want).is_none_or(|key| last_at(batch, key) == last_at(made, key))
            })
        };
        self.admitted.iter().any(|made| {
            made.wants.contains(step) && Self::holds_whole(made, batch) && in_order(made)
        })
    }

    /// True when `batch` holds every batch handed to a move that read its sources from it, as that move read it:
    /// each of its steps and expectations, and at each key it puts, its put as the LAST step there (the move reads
    /// the last put of a key). A body that handed one draft of a source and answers with another, or with none,
    /// lands no row read from the draft it did not answer with.
    pub fn handed_whole(&self, batch: &Batch) -> bool {
        self.handed.iter().all(|handed| {
            let steps = handed.wants.iter().all(|want| match want {
                Want::Put(draft) => last_at(batch, &draft.key).as_ref() == Some(want),
                other => batch.wants.contains(other),
            });
            steps && handed.expects.iter().all(|e| batch.expects.contains(e))
        })
    }

    /// The first step of `batch` at a key that a move it takes wrote, which is not that move's own step: a row
    /// drafted by hand in place of the move's lineage row or index entry, a delete of one, or another move's
    /// different row at the same key. The Store applies a change's steps in order and a later step stands, so a
    /// batch that holds a move whole and adds to it at the move's keys would land something no move made. A move
    /// is taken when the batch holds the claim or the edge it drafted. Two moves that write the SAME row at one
    /// key are no fault: each step there is the other's too. One move's own steps at one key (Memory's withdraw of a
    /// claim indexed by words deletes and puts each posting again: need CASE-INDEX-STRIKE) are no fault either: a step
    /// is beside a move only where some taken move wrote its key and does not hold that very step.
    pub fn touched_beside<'b>(&self, batch: &'b Batch) -> Option<&'b Want> {
        let taken: Vec<&Batch> = self.taken(batch).collect();
        batch.wants.iter().find(|step| {
            key_of(step).is_some_and(|key| {
                taken.iter().any(|made| {
                    made.wants.iter().any(|want| key_of(want) == Some(key))
                        && !made.wants.contains(step)
                })
            })
        })
    }

    /// The moves `batch` takes: those whose claim or edge, as drafted, it holds.
    fn taken<'a>(&'a self, batch: &'a Batch) -> impl Iterator<Item = &'a Batch> {
        self.moves.iter().filter(move |made| {
            made.wants.iter().any(|want| {
                (matches!(want, Want::Put(d) if Self::only_by_a_move(&d.key))
                    || Self::deletes(made))
                    && batch.wants.contains(want)
            })
        })
    }

    /// True when `step` is, as it stands, a step of a move `batch` takes. A side row of a claim or an edge (its
    /// lineage row, an index entry that names it) enters only so: a move that reads such a row and writes none
    /// there (`accept_claim`, `withdraw_claim`) leaves no key for [`Self::touched_beside`] to guard.
    pub fn made_step(&self, step: &Want, batch: &Batch) -> bool {
        self.taken(batch).any(|made| made.wants.contains(step))
    }

    /// True when `step` is a step of a move of Memory's that deleted a row of the pack's kind in this act
    /// (`MemoryCalls::delete_own_kind`) and `batch` holds everything that move answered: the move judged the row and
    /// what goes with it against the act's own view, so the commit takes its delete, marks and index upkeep as made.
    pub fn deleted_step(&self, step: &Want, batch: &Batch) -> bool {
        self.moves.iter().any(|made| {
            Self::deletes(made) && made.wants.contains(step) && Self::holds_whole(made, batch)
        })
    }

    /// True for a batch that deletes a row of Memory's content tables, or that puts a delete mark (a row of the pack's
    /// own plain table, need FOLD-OWN-ROW-DELETE): only Memory's delete answers either to a body.
    fn deletes(batch: &Batch) -> bool {
        let content = [
            core_rows::memory::TABLE_RECORD,
            core_rows::memory::TABLE_ENTITY,
            core_rows::memory::TABLE_CLAIM,
            core_rows::memory::TABLE_EDGE,
        ];
        batch.wants.iter().any(|want| {
            matches!(want, Want::Delete(key) if content.contains(&key.table))
                || matches!(want, Want::Put(d) if d.kind == core_memory::shapes::KIND_DELETE_MARK)
        })
    }

    /// True for a key whose row enters only by a move of Memory's: a claim and an edge carry their approval,
    /// their belief and their writer's class, which the move sets and a draft by hand would choose; an erase-only
    /// bind (need TASK-ABOUT-READ) is judged by the move against the act's view, which a draft by hand passes by; a
    /// text operation (need G37) and a layout operation (need G48), at an operation's key whatever kind the draft
    /// names, are bound to their content and their cause, which a draft by hand would forge, and are judged by the move
    /// against the document the view gives.
    pub fn only_by_a_move(key: &RowKey) -> bool {
        [
            core_rows::memory::TABLE_CLAIM,
            core_rows::memory::TABLE_EDGE,
            core_memory::TABLE_GOES_WITH,
        ]
        .contains(&key.table)
            || core_memory::text_ops::op_of_key(key).is_some()
            || core_memory::layout_ops::layout_op_of_key(key).is_some()
    }
}

/// The key a step writes at: a put's or a delete's; owed work writes no row.
fn key_of(want: &Want) -> Option<&RowKey> {
    match want {
        Want::Put(draft) => Some(&draft.key),
        Want::Delete(key) => Some(key),
        Want::Owe { .. } => None,
    }
}

/// The last step `batch` takes at `key` (the Store applies steps in order: the last one stands).
fn last_at(batch: &Batch, key: &RowKey) -> Option<Want> {
    batch
        .wants
        .iter()
        .rev()
        .find(|want| key_of(want) == Some(key))
        .cloned()
}

impl NarrowedView {
    /// Row hole-list-index: `f` over the store this view narrows, for Memory's order of rows by time alone: its
    /// entries are read there and each row an entry names is read back through this view, so a body is given no
    /// row and no entry this view does not give.
    pub(crate) fn over_base<T>(&self, f: impl FnOnce(&dyn View) -> T) -> T {
        f(&*self.base.borrow())
    }
}

impl NarrowedView {
    /// The view over `read`'s snapshot, shown (rows of unknown kinds hidden), for `body`, narrowed
    /// to `caller` and to every reader of `audience`.
    pub fn new(
        read: &ReadState,
        body: BodyOf,
        caller: Reader,
        audience: Vec<Reader>,
    ) -> NarrowedView {
        let mut readers = vec![caller];
        readers.extend(audience);
        let judges_writes = readers.iter().enumerate().map(|(at, _)| at == 0).collect();
        NarrowedView {
            base: RefCell::new(read.snapshot.clone().shown()),
            earlier: RefCell::new(Vec::new()),
            served_again: RefCell::new(Vec::new()),
            served_at: RefCell::new(BTreeMap::new()),
            tables: read.tables.clone(),
            body,
            readers,
            served: RefCell::new(BTreeMap::new()),
            made: RefCell::default(),
            writer: None,
            kept_from: None,
            judges_writes,
            packs: Vec::new(),
            summing: RefCell::new(None),
            index_rows_now: RefCell::new(BTreeMap::new()),
            shown_kept: RefCell::new(None),
            documents_given: RefCell::new(BTreeMap::new()),
            run_sight: None,
        }
    }

    /// The name a sum is kept under: what was asked, whose body reads, each reader (the moment its value was
    /// made left out: no rule that gives a row reads it) and the bound of the kept kinds.
    fn kept_name(&self, what: &[u8]) -> Vec<u8> {
        let readers: Vec<(u8, Id, &[Sight])> = self
            .readers
            .iter()
            .map(|reader| match reader {
                Reader::Everything { reader, .. } => (0, *reader, &[][..]),
                Reader::EveryWorld { reader, .. } => (1, *reader, &[][..]),
                Reader::Value(value) => (2, value.reader, &value.sights[..]),
            })
            .collect();
        let mut name = what.to_vec();
        name.push(0);
        name.extend_from_slice(
            format!("{:?} {:?} {:?}", self.body, readers, self.kept_from).as_bytes(),
        );
        name
    }

    /// The view whose core writes are judged by every reader `judges` marks (in the order of the readers, the caller
    /// first; a reader past its end judges none): the Gate marks each PERSON or machine holder on the act's way and
    /// leaves out a pack's own Grant (the reading of Sun 6 Dec 2026, MED 1: an agent acting for B writes only what
    /// the agent AND B are shown). The caller always judges. It can NOT widen what any reader is shown.
    /// The view that knows which of its readers are a pack's own Grant on the act's way (in the order of the readers,
    /// the caller first; a reader past its end is none). A holders list names people, never a pack: such a reader on
    /// the way of an act its caller (the first reader, no pack) started keeps that caller's name, and the holders
    /// lists and the readers field's terms that name people are judged against the caller; where it reads a row of
    /// its own pack's kind in an act with nobody else on its way (its own job), those terms are not asked. Every
    /// reader must still admit a row, so it can NOT give a held row to an act whose caller is not its holder or the
    /// Owner.
    pub fn with_packs_on_the_way(mut self, packs: &[bool]) -> NarrowedView {
        self.packs = (0..self.readers.len())
            .map(|at| packs.get(at).copied().unwrap_or(false))
            .collect();
        self
    }

    fn is_pack(&self, at: usize) -> bool {
        self.packs.get(at).copied().unwrap_or(false)
    }

    pub fn judging_writes_by(mut self, judges: &[bool]) -> NarrowedView {
        self.judges_writes = (0..self.readers.len())
            .map(|at| at == 0 || judges.get(at).copied().unwrap_or(false))
            .collect();
        self
    }

    /// The view with the PROVED writer of its act (persona's need W1): the act's door to Memory puts it into every
    /// move's context in place of the writer a body wrote, and answers it as `MemoryCalls::writer`. The Gate makes
    /// it from the act's proved actor (`judge::Judged::view`); no input of the act and no word of a body reaches it.
    pub fn written_by(mut self, writer: core_rows::memory::Writer) -> NarrowedView {
        self.writer = Some(writer);
        self
    }

    /// Need G50 (TALK-N8): the view of a pack's act at `place`, whose SCAN of the four kept kinds (`View::scan`,
    /// `View::scan_range` of `core_rows::conversation::KEPT_TABLES`) serves only rows whose place holds `place`: a post
    /// on a room's trunk is served the room's turns and none of a private thread inside it, a post in the thread its
    /// turns and the trunk's. A row it does not serve is not counted either. The one wider read is by the row's KEY
    /// (`View::get`), and the commit then judges the put by what it read (`gate.kept_row_outside_its_reading`).
    /// It can NOT widen what any reader is shown.
    pub fn kept_rows_from(mut self, place: Place) -> NarrowedView {
        self.kept_from = Some(place);
        self
    }

    /// Attaches a restrictive run-cut negative filter at view creation before any row is served.
    /// Can only narrow what this view serves; never widens any reader or rule.
    pub fn with_run_sight(mut self, sight: run_sight::RunSight) -> NarrowedView {
        self.run_sight = Some(sight);
        self
    }

    /// True when no run-sight filter is active or the active filter admits `place`.
    pub fn run_sight_admits_place(&self, place: &Place) -> bool {
        self.run_sight
            .as_ref()
            .is_none_or(|sight| sight.admits_place(place))
    }

    /// True when no run-sight filter is active or the active filter admits `(key, row)`.
    pub(crate) fn run_sight_admits_row(&self, key: &RowKey, row: &Row) -> bool {
        self.run_sight.as_ref().is_none_or(|sight| {
            sight.admits_row(&self.base.borrow(), &self.tables, &self.body, key, row)
        })
    }

    /// True when no run-sight filter is active or the active filter admits the archived row.
    pub(crate) fn run_sight_admits_archived(&self, key: &RowKey, row: &Row) -> bool {
        self.run_sight
            .as_ref()
            .is_none_or(|sight| sight.admits_archived(&self.base.borrow(), &self.tables, key, row))
    }

    /// True when no run-sight filter is active or the active filter admits the archived document.
    pub(crate) fn run_sight_admits_archived_document(&self, entity: EntityId) -> bool {
        self.run_sight.as_ref().is_none_or(|sight| {
            sight.admits_archived_document(&self.base.borrow(), &self.tables, entity)
        })
    }

    /// True when the bound of [`NarrowedView::kept_rows_from`] lets a scan serve this row.
    fn in_kept_bound(&self, table: &Name, row: &Row) -> bool {
        self.kept_from.is_none_or(|place| {
            !core_rows::conversation::KEPT_TABLES.contains(table) || place.is_inside(&row.place)
        })
    }

    /// The proved writer of this view's act, when the view was made for one.
    pub(crate) fn writer(&self) -> Option<core_rows::memory::Writer> {
        self.writer
    }

    /// What Memory's moves made for this act so far ([`MadeByMemory`]).
    pub fn made_by_memory(&self) -> MadeByMemory {
        self.made.borrow().clone()
    }

    /// Keeps what one move of Memory's answered with. Only the act's door to Memory calls it.
    /// Keeps a batch a body handed a move that read its sources from it ([`MadeByMemory::handed`]).
    pub(crate) fn keep_handed(&self, batch: &Batch) {
        self.made.borrow_mut().handed.push(batch.clone());
    }

    /// Keeps the batch of a move of Memory's that wrote a row of another pack's kind, or that put an entity of the
    /// pack's own kind at the key made from that kind and an origin ([`MadeByMemory::admitted`]). Only the act's door
    /// to Memory calls it: for a kind it admitted by `KindDecl::writer_admission`, and for its own `put_entity`.
    pub(crate) fn keep_admitted(&self, batch: &Batch) {
        self.made.borrow_mut().admitted.push(batch.clone());
    }

    pub(crate) fn keep_made(&self, batch: &Batch) {
        let mut made = self.made.borrow_mut();
        made.expects.extend(batch.expects.iter().cloned());
        // A move that drafts a claim or an edge, and a restore (it takes an archive mark back, which no body does by hand).
        let restores = batch.wants.iter().any(|want| matches!(want, Want::Delete(key) if key.table == core_memory::shapes::TABLE_ARCHIVED));
        if restores
            || MadeByMemory::deletes(batch)
            || batch.wants.iter().any(
                |want| matches!(want, Want::Put(draft) if MadeByMemory::only_by_a_move(&draft.key)),
            )
        {
            made.moves.push(batch.clone());
        }
    }

    /// The act's whole shown view, before any narrowing: for the Gate's own judgement (Memory's side rows of a
    /// plain row), never handed to a body. A copy of the store as this act reads it now (its maps are shared).
    pub fn whole(&self) -> Snapshot {
        self.base.borrow().clone()
    }

    /// Needs BOOK-N2 and EXP-N1: an inner act of THIS act (a verb it called, a port it filled) committed, and the
    /// store as that commit left it is `now`; from here the view reads it, so the body is shown the rows its own inner
    /// act just wrote, through the same narrowing (the readers, the body's kinds, every reader rule). Only the Gate
    /// calls it, right after that commit, while the act holds the Gate: no other commit lands in between.
    /// It can NOT show a row the act's readers may not read, nor a row of a commit that is not this act's own.
    /// The store it read before is kept: a row served from it is judged as it was served, so a row the inner act
    /// changed or deleted since still counts, band and lineage, for what the act already read of it.
    pub fn see_own_inner_commit(&self, now: Snapshot) {
        let before = std::mem::replace(&mut *self.base.borrow_mut(), now.shown());
        self.earlier.borrow_mut().push(before);
        self.index_rows_now.borrow_mut().clear();
        self.shown_kept.borrow_mut().take();
        self.documents_given.borrow_mut().clear();
    }

    /// Whose body this view was made for.
    pub fn body(&self) -> &BodyOf {
        &self.body
    }

    /// The tables the view was made with.
    pub fn tables(&self) -> &Tables {
        &self.tables
    }

    /// Every row the view gave out, once each, in key order (R4).
    pub fn served(&self) -> Vec<ServedRow> {
        self.served.borrow().values().cloned().collect()
    }

    /// The served floor of this view (decision D4): the meet of the readers fields of every row it gave out, at every
    /// version it gave it (`served_again` too), as recorded at the serve. Absent when nothing it served was held.
    pub fn served_floor(&self) -> Option<core_rows::readers::Readers> {
        crate::types::served_floor(
            self.served
                .borrow()
                .values()
                .chain(self.served_again.borrow().iter()),
            [],
        )
    }

    /// The rows served and every source their words came from, once each, as Scope's `Sources`: what the audience rule
    /// and the route check judge (R5: "the readers of a derived row and the audience of a send take their floor from
    /// what the view served, not from a list the body hands in"). A served row that is gone from the view, or a source
    /// that could not be found at its write, makes the whole answer `Unproved`: no proof is no band, and nobody, the
    /// Owner included, is shown it (SC26). The sealed band is another thing: a row the Owner opens.
    pub fn sources(&self) -> Sources {
        match self.shown_and_proof() {
            (shown, true) => Sources::unaddressed(shown),
            (_, false) => Sources::Unproved,
        }
    }

    /// Revision-exact proved source group for a row this view actually served at `version`.
    /// Returns `None` when `(key, version)` was not served or when proof is absent or broken.
    pub fn word_sources(&self, key: &RowKey, version: Id) -> Option<WordSources> {
        word_sources::resolve(self, key, version)
    }

    /// [`Self::sources`] under its older signature: an unproved row or source is given at the sealed band.
    // TRIAL[join-unproved]: kept for the call door's sites, which bind `shown()` (the Owner's scope admits the sealed band); they move to `sources()` and `Audience::bind_sources`, and this goes.
    pub fn shown(&self) -> Vec<Shown> {
        self.shown_and_proof().0
    }

    fn shown_and_proof(&self) -> (Vec<Shown>, bool) {
        if let Some(kept) = self.shown_kept.borrow().as_ref() {
            return kept.clone();
        }
        let judged = self.shown_and_proof_read();
        *self.shown_kept.borrow_mut() = Some(judged.clone());
        judged
    }

    fn shown_and_proof_read(&self) -> (Vec<Shown>, bool) {
        let mut out: BTreeMap<(Id, Place, Moment), Shown> = BTreeMap::new();
        let mut proved = true;
        let (base, earlier) = (self.base.borrow(), self.earlier.borrow());
        let (served, again) = (self.served.borrow(), self.served_again.borrow());
        let served_at = self.served_at.borrow();
        for s in served.values().chain(again.iter()) {
            word_sources::collect_served_shown(
                &base,
                &earlier,
                &served_at,
                s,
                &mut out,
                &mut proved,
            );
        }
        (out.into_values().collect(), proved)
    }

    /// A row a door of this view gives the body from the whole store (an archived row of the pack's own kind) is
    /// recorded as served, its readers field with it (the served floor, D4): the floor sees every row the body was given.
    pub(crate) fn record_given(&self, key: &RowKey, row: &Row) {
        self.record(key, row);
    }

    fn record(&self, key: &RowKey, row: &Row) {
        let served = ServedRow {
            key: key.clone(),
            version: row.version(),
            place: row.place,
            written: row.stamp.when,
            part: None,
            readers: row.readers.clone(),
        };
        // A row read for a sum this view keeps is given as part of the sum, the first time and each time the sum
        // is given again alike: every reader of the act may read it (`gives`), and only a held row is recorded as
        // served, so the served floor is the same whether the sum was kept or not.
        if let Some(held) = self.summing.borrow_mut().as_mut() {
            if served.readers.is_none() {
                return;
            }
            held.push(served.clone());
        }
        self.record_served(served);
    }

    fn record_served(&self, served: ServedRow) {
        let snap_idx = self.earlier.borrow().len();
        let mut served_at = self.served_at.borrow_mut();
        let indices = served_at
            .entry((served.key.clone(), served.version))
            .or_default();
        if indices.last().copied() != Some(snap_idx) {
            indices.push(snap_idx);
            self.shown_kept.borrow_mut().take();
        }
        let key = &served.key;
        let mut first = self.served.borrow_mut();
        match first.get(key) {
            None => {
                first.insert(key.clone(), served);
                self.shown_kept.borrow_mut().take();
            }
            Some(was) if was.version != served.version => {
                let mut again = self.served_again.borrow_mut();
                if !again
                    .iter()
                    .any(|s| s.key == served.key && s.version == served.version)
                {
                    again.push(served);
                    self.shown_kept.borrow_mut().take();
                }
            }
            Some(_) => {}
        }
    }

    /// The row as the body is handed it, once [`Self::gives`] said yes. The text line's pass 5 (the second reading's
    /// MED): the mark of a document row an erase PURGED is given to a pack's body where the document is
    /// (`memory_admits`), also to a reader from whom the erased row was withheld; it is handed with what it says of
    /// the erase cut: an erase's `case` is the marked row's own key and its `detail` (the keys it reached, the
    /// machines that confirmed it) is none, a delete's `parts` are empty. The text layer reads only that the key is
    /// kept out (`Mark::keeps_out`). It can NOT tell which row the erase was asked for nor what else it reached.
    /// Such a mark that does not read as a mark, or whose cut form does not encode, is handed with an empty body:
    /// the cut fails closed.
    fn handed(&self, key: &RowKey, row: Row) -> Row {
        let purged_document_row = || {
            core_memory::keys::row_of_side_key(key).filter(|about| {
                about.table == core_memory::shapes::TABLE_DOCUMENT
                    && self.base.borrow().get(about).is_none()
            })
        };
        let about = match (&self.body, key.table == core_memory::shapes::TABLE_MARK) {
            (BodyOf::Pack(_), true) => purged_document_row(),
            _ => None,
        };
        let Some(about) = about else { return row };
        let cut = match row.read::<core_memory::Mark>() {
            Some(core_memory::Mark::Erased {
                at, stage, kind, ..
            }) => Some(core_memory::Mark::Erased {
                at,
                case: about,
                stage,
                detail: None,
                kind,
            }),
            Some(core_memory::Mark::Deleted {
                at,
                by_retention,
                kind,
                ..
            }) => Some(core_memory::Mark::Deleted {
                at,
                by_retention,
                parts: Vec::new(),
                kind,
            }),
            Some(redacted @ core_memory::Mark::Redacted { .. }) => Some(redacted),
            None => None,
        };
        Row {
            body: cut
                .and_then(|cut| postcard::to_allocvec(&cut).ok())
                .unwrap_or_default(),
            ..row
        }
    }

    /// True when the body may be given this row.
    fn gives(&self, key: &RowKey, row: &Row) -> bool {
        if !self.run_sight_admits_row(key, row) {
            return false;
        }
        match &self.body {
            BodyOf::Core => true,
            // The row's own readers field (the served floor, D9's first step) beside every arm below: the narrower holds.
            BodyOf::Pack(pack) if !self.field_admits(pack, key, row) => false,
            BodyOf::Pack(pack) => {
                if key.table.is_under(&MEMORY) {
                    // A pack's own Grant on the way of a person's act is asked the holders lists against that caller
                    // (see `packs` and `held_for`): it keeps the caller's name, it skips no term.
                    !self.readers.is_empty()
                        && self.readers.iter().enumerate().all(|(at, r)| {
                            self.memory_admits(r, self.held_for(at, pack, key, row), key, row)
                        })
                } else if self.tables.kinds.owner_of(&row.kind) == Some(pack) {
                    // A row of the pack's own plain table. A kind that declares who reads its rows (need G95) is
                    // given only where EVERY reader may read the row by that rule, as Memory judges it; a kind
                    // that declares no rule is given to its pack's body unnarrowed, as before the rule.
                    key.table.is_under(pack)
                        && self.tables.kinds.get(&row.kind).is_some_and(|kind| {
                            kind.readers.is_undeclared() || self.plain_row_admits(kind, key, row)
                        })
                } else {
                    // A row of ANOTHER pack's plain table (the packs' needs C-2, CHID-N4): given only of a kind this
                    // pack lists in `hears`, whose own pack declared "anyone in the place" or "the readers of its
                    // sources" as its readers, in a table of that pack's, and where EVERY reader of this act may read
                    // the row by that rule: for the entry that hears, the pack's own Grant must reach the row's place
                    // (and, by the second rule, every source of it). A kind with any other rule, or with none, is
                    // another pack's alone.
                    let heard = self
                        .tables
                        .hears
                        .get(pack)
                        .is_some_and(|kinds| kinds.contains(&row.kind));
                    let in_its_packs_table = self
                        .tables
                        .kinds
                        .owner_of(&row.kind)
                        .is_some_and(|owner| key.table.is_under(owner));
                    let shared = |rule: &ReaderRule| {
                        matches!(
                            rule,
                            ReaderRule::AnyoneInThePlace | ReaderRule::ReadersOfSources
                        )
                    };
                    heard
                        && in_its_packs_table
                        && self.tables.kinds.get(&row.kind).is_some_and(|kind| {
                            shared(&kind.readers) && self.plain_row_admits(kind, key, row)
                        })
                }
            }
        }
    }

    /// The row's own readers field (decision D1), for EVERY reader of the act, each with its own value
    /// (`core_memory::readers_field_admits`): true for a row that names none. A pack's own Grant on the way of an act
    /// a person started ([`HeldFor::Caller`]) is judged by every term, those that name people against that caller
    /// (the act's first reader, whose value is `values[0]`), so a held row is given only where its holder or the
    /// Owner started the act.
    fn field_admits(&self, pack: &Name, key: &RowKey, row: &Row) -> bool {
        row.readers.is_none() || {
            let values = self.values_for_row(key, row);
            !values.is_empty()
                && values.iter().enumerate().all(|(at, value)| {
                    match self.held_for(at, pack, key, row) {
                        HeldFor::Itself => {
                            core_memory::readers_field_admits(&*self.base.borrow(), value, row)
                        }
                        HeldFor::Caller => core_memory::readers_field_admits_as(
                            &*self.base.borrow(),
                            value,
                            &values[0],
                            row,
                        ),
                        HeldFor::OwnJob => {
                            core_memory::readers_field_admits_acting_for_its_holder(value, row)
                        }
                    }
                })
        }
    }

    /// Against whom the reader at `at` is asked the terms that name people (a holders list, a readers field's named
    /// and roster terms). A PACK's own Grant on the way of an act whose first reader, its caller, is no pack (a port
    /// call, a filler act, a verb a body called for a person): against that caller, who keeps its name through every
    /// pack on the way ([`HeldFor::Caller`]); a pack's own act with nobody on its way, over a row of `pack`'s own kind
    /// (its own job): [`HeldFor::OwnJob`]; every other reader: itself. It can NOT make a reader that is no pack's
    /// Grant pass less, nor give a held row to an act whose caller is neither its holder nor the Owner.
    fn held_for(&self, at: usize, pack: &Name, key: &RowKey, row: &Row) -> HeldFor {
        if !self.is_pack(at) {
            return HeldFor::Itself;
        }
        if at > 0 && !self.is_pack(0) {
            return HeldFor::Caller;
        }
        let alone = (0..self.readers.len()).all(|at| self.is_pack(at));
        // Row hole-list-index: an entry of Memory's order by time is judged by the row it names.
        let named = if key.table == core_memory::index::TABLE_ORDER
            || key.table == core_memory::index::TABLE_ORDER_ROW
        {
            core_memory::index::entry_of(key, row).map(|of| of.row)
        } else {
            None
        };
        let kind = if let Some(named) = named {
            self.base.borrow().get(&named).map(|about| about.kind)
        } else if key.table.is_under(&MEMORY) {
            self.base
                .borrow()
                .get(&core_memory::holders::row_named_by(key))
                .map(|about| about.kind)
        } else {
            Some(row.kind.clone())
        };
        match alone && kind.is_some_and(|kind| self.tables.kinds.owner_of(&kind) == Some(pack)) {
            true => HeldFor::OwnJob,
            false => HeldFor::Itself,
        }
    }

    /// The act's caller (its first reader) valued over `worlds`: whom a pack's Grant on its way is judged against.
    fn caller_over(&self, worlds: impl Fn(&Reader) -> BTreeSet<Id>) -> Option<ScopeValue> {
        self.readers
            .first()
            .map(|caller| caller.value_over(&worlds(caller)))
    }

    /// Memory's rule for a row of a plain table whose kind declares its readers (`core_memory::plain_row_shown_to`),
    /// called with each reader's own value, never one met into one.
    fn plain_row_admits(&self, kind: &core_rows::store::KindDecl, key: &RowKey, row: &Row) -> bool {
        core_memory::plain_row_shown_to(
            &*self.base.borrow(),
            kind,
            key,
            row,
            &self.values_for_row(key, row),
        )
    }

    /// The erase's word at a key an erase closed, for a row of `pack`'s: told only where EVERY reader of the act could
    /// have been shown the erased row (`core_memory::could_see_erased`, at every moment and band its mark does not
    /// rule out, each reader valued over the world of the place the mark keeps). No reader: the one word.
    pub(crate) fn erase_word_seen(&self, pack: &Name, kind: Option<&Name>, place: &Place) -> bool {
        self.run_sight
            .as_ref()
            .is_none_or(|s| s.admits_erase_word(pack, kind, place))
            && erase_word_seen(&self.readers, pack, kind, place)
    }

    /// True when EVERY reader of the act is shown a reading written at `place`, at `at`, in the band `band`: what
    /// `core_memory::put_table_row_in_batch_judged` asks before it hands an older reading of a rewritten source.
    pub(crate) fn sees_reading(&self, place: &Place, at: Moment, band: u8) -> bool {
        if self
            .run_sight
            .as_ref()
            .is_some_and(|s| !s.admits_reading(place, at, band))
        {
            return false;
        }
        let worlds = [place.world].into_iter().collect();
        !self.readers.is_empty()
            && self.readers.iter().all(|reader| {
                core_scope::ScopeValueRules::admits(&reader.value_over(&worlds), place, at, band)
            })
    }

    /// Each reader's own scope value for the row at `key`, the caller first: what Memory's rules for one row take.
    pub(crate) fn values_for_row(&self, key: &RowKey, row: &Row) -> Vec<ScopeValue> {
        self.readers
            .iter()
            .map(|reader| reader.value_over(&self.worlds_of_row(reader, key, row)))
            .collect()
    }

    /// A row of a document (an old-door edit, a text operation, or the key of one an erase purged) is given where
    /// the reader is given the entity's document whole (`core_memory::read_document_by_one_reader`).
    fn document_admits(&self, reader: &Reader, held: HeldFor, key: &RowKey) -> bool {
        let Some(entity) = core_memory::keys::entity_of_document_key(key) else {
            return false;
        };
        let scope = reader.value_over(&self.worlds_of_document(reader, entity));
        match held {
            HeldFor::Itself => {
                core_memory::read_document_by_one_reader(&*self.base.borrow(), &scope, entity)
                    .is_some()
            }
            HeldFor::Caller => self
                .caller_over(|caller| self.worlds_of_document(caller, entity))
                .is_some_and(|caller| {
                    core_memory::read_document_for_its_caller(
                        &*self.base.borrow(),
                        &scope,
                        &caller,
                        entity,
                    )
                    .is_some()
                }),
            HeldFor::OwnJob => core_memory::read_document_acting_for_its_holder(
                &*self.base.borrow(),
                &scope,
                entity,
            )
            .is_some(),
        }
    }

    /// Memory's read rule for one reader, called, not rewritten. Side rows (a row's lineage, its
    /// mark, its archive mark) are given where the row they are about is given, because Memory's
    /// own moves read them through the view the body hands on (`lineage_for` reads a source's
    /// lineage and marks). An index row is given by Memory's own rule for a body's view,
    /// `core_memory::index::entry_admitted`: an entry of one row where the reader may see that row
    /// by the marks the entry carries, a shared count only where the reader sees its whole
    /// partition (memory-21). So `narrowed::plain_search` is exact for the body, and Memory's index
    /// upkeep, which reads the count through this view and expects it as read, sees the count it
    /// will write over (notes-19, notes-21).
    // TRIAL[gate-j7c-1]: a count is withheld from a writer who sees its partition only through a window (Memory's rule), so that writer's upkeep expects it absent and every later put in the partition is refused `gate.stale`, which also tells him a hidden count exists; who keeps a shared count for such a writer is open.
    // TRIAL[gate-g3-29]: Memory's moves, run by a pack's body over this view, cannot see the erase mark of a row the caller may not see (ME-4: an erased id never comes back); the commit must check a body's Memory batch against the whole view.
    fn memory_admits(&self, reader: &Reader, held: HeldFor, key: &RowKey, row: &Row) -> bool {
        let t = &key.table;
        if content(t) {
            let scope = reader.value_over(&self.worlds_of_row(reader, key, row));
            // Each reader is judged alone, with that reader's own value: so the writer of a sealed row opens it. A
            // pack's Grant on a person's way is asked the holders term against that caller, never skipped.
            return match held {
                HeldFor::Itself => {
                    core_memory::read_row_by_one_reader(&*self.base.borrow(), &scope, key).is_some()
                }
                HeldFor::Caller => self
                    .caller_over(|caller| self.worlds_of_row(caller, key, row))
                    .is_some_and(|caller| {
                        core_memory::read_row_for_its_caller(
                            &*self.base.borrow(),
                            &scope,
                            &caller,
                            key,
                        )
                        .is_some()
                    }),
                HeldFor::OwnJob => {
                    core_memory::read_row_acting_for_its_holder(&*self.base.borrow(), &scope, key)
                        .is_some()
                }
            };
        }
        if *t == core_memory::shapes::TABLE_DOCUMENT {
            return self.document_admits(reader, held, key);
        }
        if *t == core_memory::shapes::TABLE_LINEAGE
            || *t == core_memory::shapes::TABLE_MARK
            || *t == core_memory::shapes::TABLE_ARCHIVED
        {
            let Some(about) = core_memory::keys::row_of_side_key(key) else {
                return false;
            };
            if !core_memory::shapes::is_content_table(&about.table) {
                return false;
            }
            let stands = self.base.borrow().get(&about);
            return match stands {
                Some(about_row) => self.memory_admits(reader, held, &about, &about_row),
                // The text line's pass 5 (HIGH): the mark of a document row an erase PURGED is given where the
                // document is, so the text layer reads the erase of an old-door edit and keeps the operations hung
                // on it (`core_memory::text_ops`). A mark tells that a key was erased, never a word of its row.
                None => {
                    *t == core_memory::shapes::TABLE_MARK
                        && about.table == core_memory::shapes::TABLE_DOCUMENT
                        && self.document_admits(reader, held, &about)
                }
            };
        }
        if t.is_under(&INDEX_PREFIX) && INDEX_TABLES.contains(t) {
            // The entry's body is read once for every rule below. A row that does not read as an entry of one row (a
            // shared count, a node of the vector graph, a body that does not decode) is given to no one.
            let Some(of) = core_memory::index::entry_of(key, row) else {
                return false;
            };
            // Row hole-list-index: Memory's order by time files every entity row, a held row and a sealed one too. Its
            // entries are given where the row is given, as a side row is (so the move that edits or takes the row out
            // reads the entries it replaces: the writer of a sealed row opens it, and so its entries), and to no one
            // else. Memory's own read of the order reads each row an entry names back through this view.
            if *t == core_memory::index::TABLE_ORDER || *t == core_memory::index::TABLE_ORDER_ROW {
                let stands = self.base.borrow().get(&of.row);
                return stands.is_some_and(|about_row| {
                    self.memory_admits(reader, held, &of.row, &about_row)
                });
            }
            // For a reader over every world, the worlds the entry's marks name: its row's place and every seen source.
            let mut worlds = BTreeSet::new();
            if reader.over_every_world() {
                worlds.insert(of.place.world);
                worlds.extend(of.sources.iter().filter_map(|source| match source {
                    SourceMark::Seen { place, .. } => Some(place.world),
                    SourceMark::Unknown => None,
                }));
            }
            // The entry carries the marks of its write. The row's lineage is read as it stands NOW, on the base
            // snapshot: a lineage that stopped reading leaves the row's sources unproved, the scoped read admits no
            // one to such a row, and so no entry of it is given either (the rule of Memory's scoped search).
            // A held row (`ReaderRule::Holders`; a list stands, or its kind declares it) has no entry in a shared index:
            // none is given, whoever wrote one (an entry made before its kind turned `Holders` included).
            // What the row as it stands says is the same for every reader: read once per row and act.
            let now = self.index_row_now(&of.row);
            if !now.reads_now {
                return false;
            }
            let value = reader.value_over(&worlds);
            return of.admitted(&value)
                && (!now.names_kept
                    || core_memory::kept_readers::roster_admits_row(
                        &*self.base.borrow(),
                        &value,
                        &of.row,
                    ));
        }
        false
    }

    /// `given` for the document of `entity`, asked once per act (again after an inner commit, and while a sum this
    /// view will keep is computed, so the tables it reads are noted).
    pub(crate) fn document_given_once(
        &self,
        entity: EntityId,
        given: impl FnOnce() -> bool,
    ) -> bool {
        let summing = self.summing.borrow().is_some();
        if !summing {
            if let Some(given) = self.documents_given.borrow().get(&entity) {
                return *given;
            }
        }
        let now = given();
        self.documents_given.borrow_mut().insert(entity, now);
        now
    }

    /// Ignore bands, windows and sources here: one sight covering the place is necessary,
    /// not sufficient. A partially visible ground still needs the full document scan.
    pub(crate) fn possible_word_ground(&self, place: &Place) -> bool {
        let worlds = BTreeSet::from([place.world]);
        self.readers.iter().all(|reader| {
            reader
                .value_over(&worlds)
                .sights
                .iter()
                .any(|s| place.is_inside(&s.place))
        })
    }

    /// Every reader must have an unbounded sight of the row and each source.
    /// Test each reader separately, just as for an individual index entry.
    pub(crate) fn whole_word_facet(
        &self,
        base: &Snapshot,
        facet: &core_rows::words::Facet,
    ) -> bool {
        if self
            .run_sight
            .as_ref()
            .is_some_and(|s| !s.admits_word_facet(facet))
        {
            return false;
        }
        let (table, place, _) = &facet.ground;
        let mut worlds = BTreeSet::from([place.world]);
        worlds.extend(facet.sources.iter().map(|(p, _)| p.world));
        let sees = |r: &Reader| core_memory::index::whole_sight(&r.value_over(&worlds), facet);
        self.readers.iter().all(sees)
            && base.word_index().is_some_and(|index| {
                index.kinds_at(table, *place).into_iter().all(|kind| {
                    base.kind_of(kind) != Some(ReaderRule::Holders) || self.always_held(base, kind)
                })
            })
    }

    /// The proof depends on the catalogue row, not on any word count. A pin
    /// change invalidates it in the very commit that accepts the upgrade.
    fn always_held(&self, base: &Snapshot, kind: &Name) -> bool {
        let Some(pack) = self.tables.kinds.owner_of(kind) else {
            return false;
        };
        let what = format!("memory.holders.history/{pack}/{kind}");
        let tables = [core_pack::TABLE_CATALOGUE];
        if let Some(answer) = base.kept_from(what.as_bytes(), &tables) {
            return answer == [1];
        }
        let Ok(Some((_, row))) = core_pack::read_row(base, pack) else {
            return false;
        };
        let pins = row.was_in_force();
        let always = !pins.is_empty()
            && pins.iter().all(|pin| {
                row.declaration(pin).is_ok_and(|decl| {
                    decl.kinds
                        .iter()
                        .any(|k| k.name == *kind && k.readers == ReaderRule::Holders)
                })
            });
        base.keep_from(what.as_bytes(), &tables, &[u8::from(always)]);
        always
    }

    /// [`IndexRowNow`] of the row at `row` on the base snapshot, kept for the act. While a sum this view will keep is
    /// computed it is read again, so the tables the sum was read from are noted whole ([`View::kept`]).
    fn index_row_now(&self, row: &RowKey) -> IndexRowNow {
        let summing = self.summing.borrow().is_some();
        if !summing {
            if let Some(now) = self.index_rows_now.borrow().get(row) {
                return *now;
            }
        }
        let now = {
            let base = self.base.borrow();
            let lineage = core_memory::lineage_held(&*base, row);
            IndexRowNow {
                reads_now: !matches!(lineage, core_memory::Held::Unreadable)
                    && !core_memory::is_held(&*base, row),
                names_kept: core_memory::kept_readers::names_kept(row, &lineage),
            }
        };
        self.index_rows_now.borrow_mut().insert(row.clone(), now);
        now
    }

    fn worlds_of_row(&self, reader: &Reader, key: &RowKey, row: &Row) -> BTreeSet<Id> {
        let mut worlds = BTreeSet::new();
        if reader.over_every_world() {
            worlds.insert(row.place.world);
            add_source_worlds(&*self.base.borrow(), key, &mut worlds);
        }
        worlds
    }

    fn worlds_of_document(&self, reader: &Reader, entity: EntityId) -> BTreeSet<Id> {
        let mut worlds = BTreeSet::new();
        if reader.over_every_world() {
            let ekey = RowKey::by_id(core_rows::memory::TABLE_ENTITY, entity.0);
            if let Some(row) = self.base.borrow().get(&ekey) {
                worlds.insert(row.place.world);
                add_source_worlds(&*self.base.borrow(), &ekey, &mut worlds);
            }
            for (k, edit) in self
                .base
                .borrow()
                .scan(&core_memory::shapes::TABLE_DOCUMENT, &entity.0.to_stored())
            {
                worlds.insert(edit.place.world);
                add_source_worlds(
                    &*self.base.borrow(),
                    &RowKey::new(core_memory::shapes::TABLE_DOCUMENT, k),
                    &mut worlds,
                );
            }
        }
        worlds
    }

    /// One page of `MemoryCalls::read_rows` / `read_rows_after`: rows of a content table selected
    /// by `filter`, whose key starts with `prefix` and sorts after `after`, cut at `limit` (0: no
    /// cut). `filter.selects(row)` runs BEFORE visibility and served-row recording, so a row
    /// excluded by the filter (such as another kind in `TABLE_ENTITY`) is never handed to the
    /// caller and never triggers `memory.owner_access`. Every matching row passes the exact same
    /// `in_kept_bound`, `gives`, and shown checks as `View::scan_range` + `narrowed::read_rows_after`,
    /// and is recorded as served before being returned.
    pub(crate) fn read_rows_after(
        &self,
        table: &Name,
        filter: &core_rows::memory::Filter,
        prefix: &[u8],
        after: Option<&[u8]>,
        limit: usize,
    ) -> Vec<core_rows::memory::Seen> {
        if !content(table) {
            return Vec::new();
        }
        let cut = if limit == 0 { usize::MAX } else { limit };
        let next_key = |key: &[u8]| [key, &[0]].concat();
        let mut cursor = after
            .map(next_key)
            .filter(|past| past.as_slice() > prefix)
            .unwrap_or_else(|| prefix.to_vec());
        let to = prefix_end(prefix);
        let mut window = if limit == 0 { usize::MAX } else { limit };
        let mut out: Vec<(RowKey, Row)> = Vec::new();
        while out.len() < cut {
            let rows = self
                .base
                .borrow()
                .scan_range(table, &cursor, to.as_deref(), window);
            let Some(last) = rows.last().map(|(k, _)| k.clone()) else {
                break;
            };
            let ended = rows.len() < window || !last.starts_with(prefix);
            for (k, row) in rows {
                if !k.starts_with(prefix) || out.len() >= cut {
                    break;
                }
                if !filter.selects(&row) || !self.in_kept_bound(table, &row) {
                    continue;
                }
                let key = RowKey::new(table.clone(), k);
                if !self.gives(&key, &row) {
                    continue;
                }
                let is_shown = {
                    let base = self.base.borrow();
                    core_memory::marks::presence(&*base, &key)
                        == Some(core_memory::life::PresenceState::Shown)
                        && core_memory::shapes::level_of(&*base, &key, &row).is_some()
                };
                if is_shown {
                    out.push((key, row));
                }
            }
            if ended {
                break;
            }
            cursor = next_key(&last);
            window = window.saturating_mul(2);
        }
        let mut seen = Vec::with_capacity(out.len());
        for (key, row) in out {
            self.record(&key, &row);
            let row = self.handed(&key, row);
            seen.push(core_rows::memory::Seen { key, row });
        }
        seen
    }

    /// The rows of `table` read from the base that this view gives, each recorded and handed as a get's is: a scan's
    /// rows and an index's (row m3-go-open-asks-read-by-person) are narrowed alike.
    fn narrowed(&self, table: &Name, rows: Vec<(Vec<u8>, Row)>) -> Vec<(Vec<u8>, Row)> {
        let out: Vec<(Vec<u8>, Row)> = rows
            .into_iter()
            .filter(|(k, row)| {
                self.in_kept_bound(table, row)
                    && self.gives(&RowKey::new(table.clone(), k.clone()), row)
            })
            .collect();
        for (k, row) in &out {
            self.record(&RowKey::new(table.clone(), k.clone()), row);
        }
        out.into_iter()
            .map(|(k, row)| (k.clone(), self.handed(&RowKey::new(table.clone(), k), row)))
            .collect()
    }
}

impl View for NarrowedView {
    fn get(&self, key: &RowKey) -> Option<Row> {
        let row = self.base.borrow().get(key)?;
        if !self.gives(key, &row) {
            return None;
        }
        self.record(key, &row);
        Some(self.handed(key, row))
    }

    /// The caller's value for the row, met with each other reader that judges a write (`judges_writes`: the people
    /// and machines on the act's way, not a pack's own Grant): a core verb's write lands only where each of them is
    /// shown the row. `met_into_one` keeps the caller's name, so a holder and the writer of a sealed row stay named.
    fn callers_value(&self, key: &RowKey) -> Option<ScopeValue> {
        let row = self.base.borrow().get(key)?;
        if !self.run_sight_admits_row(key, &row) {
            return None;
        }
        let mut judges = self
            .values_for_row(key, &row)
            .into_iter()
            .zip(&self.judges_writes)
            .filter(|(_, judges)| **judges)
            .map(|(value, _)| value);
        let caller = judges.next()?;
        let others: Vec<ScopeValue> = judges.collect();
        let combined = if others.is_empty() {
            caller
        } else {
            core_scope::reader::met_into_one(&caller, &others)
        };
        let Some(sight) = &self.run_sight else {
            return Some(combined);
        };
        let mut worlds = BTreeSet::from([row.place.world]);
        add_source_worlds(&self.base.borrow(), key, &mut worlds);
        Some(sight.narrow_scope(combined, &worlds))
    }

    fn kind_of(&self, kind: &Name) -> Option<ReaderRule> {
        self.tables.kinds.get(kind).map(|kind| kind.readers)
    }

    /// The sum kept under `what` for this view's body and readers, when no table it was read from has changed
    /// (`core_store::Snapshot::kept`). `None`: from here the tables the store is read from are noted, until `keep`.
    fn kept(&self, what: &[u8]) -> Option<Vec<u8>> {
        if self.run_sight.is_some() {
            return None;
        }
        let kept = self
            .base
            .borrow()
            .kept(&self.kept_name(what))
            .and_then(|value| value.downcast::<KeptSum>().ok())
            .filter(|kept| Arc::ptr_eq(&kept.tables, &self.tables));
        match kept {
            Some(kept) => {
                for served in &kept.held {
                    self.record_served(served.clone());
                }
                Some(kept.sum.clone())
            }
            None => {
                self.base.borrow_mut().note_reads();
                *self.summing.borrow_mut() = Some(Vec::new());
                None
            }
        }
    }

    fn keep(&self, what: &[u8], sum: &[u8]) {
        if self.run_sight.is_some() {
            return;
        }
        let Some(held) = self.summing.borrow_mut().take() else {
            return;
        };
        let Some(read) = self.base.borrow_mut().reads_noted() else {
            return;
        };
        self.base.borrow().keep(
            &self.kept_name(what),
            &read,
            Arc::new(KeptSum {
                tables: self.tables.clone(),
                sum: sum.to_vec(),
                held,
            }),
        );
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let rows = self.base.borrow().scan(table, prefix);
        self.narrowed(table, rows)
    }

    /// The rows the base's index files under `key`, narrowed as a scan's are; `None` where the base keeps no such
    /// index (row m3-go-open-asks-read-by-person).
    fn indexed(&self, index: &RowIndex, key: &[u8]) -> Option<Vec<(Vec<u8>, Row)>> {
        let rows = self.base.borrow().indexed(index, key)?;
        Some(self.narrowed(&index.table, rows))
    }

    /// The range is read in windows, each narrowed before the cut at `limit`, so a withheld row never
    /// takes the place of a row the body may see. The first window holds `limit` rows and each next
    /// one twice the last, from just after the last key read: a page costs the rows up to its last
    /// given row and at most as many again, not the rest of the table (need VIEWS-N5).
    fn scan_range(
        &self,
        table: &Name,
        from: &[u8],
        to: Option<&[u8]>,
        limit: usize,
    ) -> Vec<(Vec<u8>, Row)> {
        let (mut out, mut cursor, mut window) = (Vec::new(), from.to_vec(), limit);
        while out.len() < limit {
            let rows = self.base.borrow().scan_range(table, &cursor, to, window);
            let ended = rows.len() < window;
            if let Some((last, _)) = rows.last() {
                cursor = [last.as_slice(), &[0]].concat();
            }
            out.extend(rows.into_iter().filter(|(k, row)| {
                self.in_kept_bound(table, row)
                    && self.gives(&RowKey::new(table.clone(), k.clone()), row)
            }));
            if ended {
                break;
            }
            window = window.saturating_mul(2);
        }
        out.truncate(limit);
        for (k, row) in &out {
            self.record(&RowKey::new(table.clone(), k.clone()), row);
        }
        out.into_iter()
            .map(|(k, row)| (k.clone(), self.handed(&RowKey::new(table.clone(), k), row)))
            .collect()
    }

    fn seq(&self) -> u64 {
        self.base.borrow().seq()
    }
}

/// The smallest byte slice strictly greater than every key starting with `prefix`, or `None` when
/// no key can sort past `prefix` (empty or all `0xff`).
fn prefix_end(prefix: &[u8]) -> Option<Vec<u8>> {
    let mut end = prefix.to_vec();
    while let Some(last) = end.pop() {
        if last < u8::MAX {
            end.push(last + 1);
            return Some(end);
        }
    }
    None
}

/// The id a row carries in Scope's `Shown`: its table and key.
pub fn shown_id(key: &RowKey) -> Id {
    Id::of(
        PURPOSE_SHOWN_ROW,
        &[key.table.as_str().as_bytes(), &key.key],
    )
}

fn add_source_worlds(base: &Snapshot, key: &RowKey, into: &mut BTreeSet<Id>) {
    if let Some(lineage) = core_memory::lineage_of(base, key) {
        for mark in lineage.sources.values() {
            if let SourceMark::Seen { place, .. } = mark {
                into.insert(place.world);
            }
        }
    }
}

/// The band of a served row, for Scope's `Shown`. A row of a pack's plain table carries none and is
/// handed in at the unstamped band ("absence never reads public"); a body of Memory that does not
/// decode at the strictest.
// TRIAL[gate-g3-3]: Memory's `level_of` is private to Memory; the view reads the band from Memory's public body types itself.
fn level_of(base: &Snapshot, key: &RowKey, row: &Row) -> u8 {
    let t = &key.table;
    let read = if *t == core_rows::memory::TABLE_ENTITY {
        row.read::<EntityBody>().map(|b| b.level)
    } else if *t == core_rows::memory::TABLE_RECORD {
        row.read::<RecordBody>().map(|b| b.level)
    } else if *t == core_rows::memory::TABLE_CLAIM {
        row.read::<ClaimBody>().map(|b| b.level)
    } else if *t == core_memory::shapes::TABLE_EDGE {
        row.read::<EdgeBody>().map(|b| b.level)
    } else if *t == core_memory::shapes::TABLE_DOCUMENT {
        // An old-door edit and a text operation (need G37) alike: the level of the entity their KEY names.
        core_memory::level_of(base, key, row)
    } else if let Some(band) = core_rows::conversation::stamped_level(t, &row.body) {
        // Need G50: a conversation's row at the band its keeper stamped.
        return band;
    } else {
        return word_sources::plain_row_level(base, key, row);
    };
    read.unwrap_or(u8::MAX)
}

#[cfg(test)]
mod tests {
    //! J7-C: the index rows a pack's body is given (notes-19, notes-21, memory-21). The rows are
    //! written as a pack's body writes them: Memory's `put_record` over a [`NarrowedView`], its
    //! batch applied whole, so a stale expectation is refused as at the commit (GA-6).
    use super::*;
    use crate::folded::Folded;
    use crate::types::Times;
    use crate::verbs::VerbTable;
    use core_base::register::Refusal;
    use core_memory::index as ix;
    use core_memory::narrowed;
    use core_pack::put_together;
    use core_pack_api::{BodyForm, Declaration, Version};
    use core_rows::memory::Query;
    use core_rows::memory::{NewRecord, Source, WriteContext, Writer, WriterClass};
    use core_rows::replica::CopyState;
    use core_rows::store::{Batch, Change, Draft, Indexed, KindDecl, Shape, Stamp};
    use core_store::{Store, WriteHandle};

    const P: Purpose = Purpose::new("test.gate.view");
    const NOTES: Name = Name::new("notes");
    const NOTE: Name = Name::new("notes.note");
    const PAGE: Name = Name::new("notes.page");

    fn id(s: &str) -> Id {
        Id::of(P, &[s.as_bytes()])
    }
    fn world(s: &str) -> Place {
        Place::whole_world(id(s))
    }

    fn tables() -> Arc<Tables> {
        let mut core = core_pack::declaration_part();
        core.kinds.extend(core_memory::kinds());
        let mut notes = Declaration::new(NOTES, Version::new(1, 0, 0));
        notes.body = BodyForm::Compiled;
        let mut note = KindDecl::new(NOTE, core_rows::memory::TABLE_RECORD, Shape::Record);
        note.indexed = Indexed {
            words: true,
            vector: false,
            graph: false,
        };
        let page = KindDecl::new(
            PAGE,
            core_rows::memory::TABLE_ENTITY,
            Shape::Entity {
                document: Some(core_rows::store::DocumentForm::Text),
            },
        );
        notes.kinds = vec![note, page];
        Arc::new(put_together(&core, &[notes]).expect("the test build puts together"))
    }

    struct Vault {
        store: Store,
        write: WriteHandle,
        tables: Arc<Tables>,
    }

    fn vault() -> Vault {
        let tables = tables();
        let (store, mut write) = Store::open_in_memory();
        write.set_kinds(&tables.kinds).expect("the kinds are set");
        Vault {
            store,
            write,
            tables,
        }
    }

    fn read(v: &Vault) -> ReadState {
        ReadState {
            snapshot: v.store.snapshot(),
            folded: Folded::empty(),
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

    fn owner() -> Reader {
        Reader::Everything {
            reader: id("owner"),
            at: Moment(100),
        }
    }
    /// A person who sees `places` for all time, up to `floor`.
    fn person(name: &str, places: &[Place], floor: u8) -> Reader {
        Reader::Value(ScopeValue {
            reader: id(name),
            at: Moment(100),
            sights: places
                .iter()
                .map(|p| Sight {
                    place: *p,
                    window: Window::ALWAYS,
                    floor,
                })
                .collect(),
        })
    }

    fn view(v: &Vault, caller: Reader) -> NarrowedView {
        NarrowedView::new(&read(v), BodyOf::Pack(NOTES), caller, Vec::new())
    }

    /// A note put as the notes pack's body puts it, through the view for `caller`, and applied.
    fn put(
        v: &mut Vault,
        caller: Reader,
        place: Place,
        level: u8,
        text: &str,
        origin: &str,
    ) -> Result<RowKey, Refusal> {
        let kind = v
            .tables
            .kinds
            .get(&NOTE)
            .expect("the note kind is declared")
            .clone();
        let writer = caller.id();
        let cx = WriteContext {
            writer: Writer {
                id: writer,
                class: WriterClass::Human,
            },
            at: Moment(50),
        };
        let new = NewRecord {
            place,
            text: text.into(),
            fields: BTreeMap::new(),
            source: Source::UserStated,
            level,
            written_from: Vec::new(),
            origin: origin.as_bytes().to_vec(),
        };
        let (rid, batch) = core_memory::put_record(&view(v, caller), &kind, &cx, new)?;
        let stamp = Stamp {
            who: writer,
            when: Moment(50),
            basis: id("receipt"),
            machine: id("this machine"),
        };
        v.write.apply(Change::from_batch(batch, &stamp))?;
        Ok(RowKey::by_id(core_rows::memory::TABLE_RECORD, rid.0))
    }

    fn search(view: &NarrowedView, words: &str) -> Vec<(RowKey, u32)> {
        let query = Query {
            words: Some(words.into()),
            vector: None,
            vector_space: None,
            tables: vec![core_rows::memory::TABLE_RECORD],
            limit: 10,
        };
        narrowed::plain_search(view, &query)
            .into_iter()
            .map(|f| (f.hit.row, f.hit.score.to_bits()))
            .collect()
    }

    /// Every index row the view gives, by table, key and body: what a body can learn of the index.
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

    #[test]
    fn a_packs_body_finds_its_row_by_words_through_the_view() {
        let mut v = vault();
        let key = put(
            &mut v,
            owner(),
            world("a"),
            level::PRIVATE,
            "the harbour lights at dusk",
            "n1",
        )
        .expect("the note lands");
        let found = search(&view(&v, owner()), "harbour");
        assert_eq!(
            found.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>(),
            vec![key.clone()]
        );
        let ann = person("ann", &[world("a")], level::PRIVATE);
        assert_eq!(
            search(&view(&v, ann), "harbour").len(),
            1,
            "a person who sees the place finds it too"
        );
    }

    #[test]
    fn notes_21_a_second_and_third_note_at_one_place_and_level_land_through_the_view() {
        let mut v = vault();
        for (n, text) in ["first harbour", "second harbour", "third harbour"]
            .iter()
            .enumerate()
        {
            put(
                &mut v,
                owner(),
                world("a"),
                level::PRIVATE,
                text,
                &format!("o{n}"),
            )
            .expect("each note of the Owner lands");
        }
        let ann = person("ann", &[world("a")], level::PRIVATE);
        for (n, text) in ["ann's harbour", "ann's second harbour"].iter().enumerate() {
            put(
                &mut v,
                ann.clone(),
                world("a"),
                level::PRIVATE,
                text,
                &format!("a{n}"),
            )
            .expect("each note of a person lands");
        }
        // Since Memory's fourth pass no shared count row is written: each row's own word document
        // is its count, and a search sums the documents the reader may see.
        let tables = std::collections::BTreeSet::from([core_rows::memory::TABLE_RECORD]);
        let documents: u64 = ix::counts_in(&v.store.snapshot(), &tables)
            .iter()
            .map(|c| c.documents)
            .sum();
        assert_eq!(documents, 5, "every note was counted once");
        assert!(
            v.store.snapshot().scan(&ix::TABLE_COUNT, b"").is_empty(),
            "no shared count row"
        );
        assert_eq!(search(&view(&v, ann), "harbour").len(), 5);
    }

    #[test]
    fn two_callers_who_see_different_places_each_land_two_notes() {
        let mut v = vault();
        let ann = person("ann", &[world("a")], level::PRIVATE);
        let ben = person("ben", &[world("b")], level::PRIVATE);
        put(
            &mut v,
            ann.clone(),
            world("a"),
            level::PRIVATE,
            "ann harbour one",
            "a1",
        )
        .expect("ann's first");
        put(
            &mut v,
            ben.clone(),
            world("b"),
            level::PRIVATE,
            "ben harbour one",
            "b1",
        )
        .expect("ben's first");
        put(
            &mut v,
            ann.clone(),
            world("a"),
            level::PRIVATE,
            "ann harbour two",
            "a2",
        )
        .expect("ann's second");
        put(
            &mut v,
            ben.clone(),
            world("b"),
            level::PRIVATE,
            "ben harbour two",
            "b2",
        )
        .expect("ben's second");
        assert_eq!(
            search(&view(&v, ann), "harbour").len(),
            2,
            "ann finds only her place's notes"
        );
        assert_eq!(
            search(&view(&v, ben), "harbour").len(),
            2,
            "ben finds only his"
        );
        assert_eq!(search(&view(&v, owner()), "harbour").len(), 4);
    }

    /// Two vaults, written alike, the second without the rows `ann` may not see (another world, and
    /// her world at a level above her floor): through her view every index row, every hit and every
    /// score is the same, bit for bit, so a row she may not see adds nothing to a hit, a count or a
    /// score, and a count row she may not see cannot be told from an absent one.
    #[test]
    fn a_row_the_caller_may_not_see_adds_nothing_to_a_hit_a_count_or_a_score() {
        let ann = || person("ann", &[world("a")], level::PRIVATE);
        let shown = [
            ("the harbour lights", "s1"),
            ("harbour cranes and harbour gulls", "s2"),
            ("a quiet street", "s3"),
        ];
        let mut with = vault();
        let mut without = vault();
        for v in [&mut with, &mut without] {
            for (text, origin) in shown {
                put(v, owner(), world("a"), level::PRIVATE, text, origin).expect("a row ann sees");
            }
        }
        let other = put(
            &mut with,
            owner(),
            world("b"),
            level::PRIVATE,
            "harbour of another world",
            "h1",
        )
        .expect("another world");
        put(
            &mut with,
            owner(),
            world("a"),
            level::RESTRICTED,
            "harbour above her floor",
            "h2",
        )
        .expect("above her floor");
        put(
            &mut with,
            owner(),
            world("a"),
            level::RESTRICTED,
            "a second harbour above her floor",
            "h3",
        )
        .expect("a second one");

        let (seen_with, seen_without) = (view(&with, ann()), view(&without, ann()));
        assert_eq!(
            search(&seen_with, "harbour"),
            search(&seen_without, "harbour"),
            "hits and scores, bit for bit"
        );
        assert_eq!(
            search(&seen_with, "harbour street"),
            search(&seen_without, "harbour street")
        );
        assert_eq!(
            index_given(&seen_with),
            index_given(&seen_without),
            "every index row she is given, counts included"
        );
        // No shared count row exists any more (Memory's fourth pass), so there is no count that
        // could read as absent or tell of a hidden row: the comparisons above are the whole proof.
        assert!(
            with.store.snapshot().scan(&ix::TABLE_COUNT, b"").is_empty(),
            "no shared count row"
        );
        assert_eq!(
            search(&view(&with, owner()), "harbour").len(),
            5,
            "the Owner counts every row"
        );
        assert!(
            search(&view(&with, owner()), "harbour")
                .iter()
                .any(|(k, _)| *k == other)
        );
    }

    /// The corpus of a word search is kept beside the store for the view's body and readers. A second search is given
    /// the kept sum and scores bit for bit as the first; a note written since is counted (a kept sum is not given once
    /// a table it was read from has changed); and a sum made for one reader is not given to another. Each answer is
    /// held against a vault written alike that was never searched before.
    #[test]
    fn a_kept_corpus_scores_as_a_summed_one_and_is_not_given_after_a_change_or_to_another_reader() {
        let ann = || person("ann", &[world("a")], level::PRIVATE);
        let (mut kept, mut fresh) = (vault(), vault());
        for v in [&mut kept, &mut fresh] {
            put(
                v,
                owner(),
                world("a"),
                level::PRIVATE,
                "the harbour lights",
                "a1",
            )
            .expect("a row ann sees");
            put(
                v,
                owner(),
                world("a"),
                level::PRIVATE,
                "harbour cranes and harbour gulls over a quiet street",
                "a2",
            )
            .expect("a second one");
            put(
                v,
                owner(),
                world("b"),
                level::PRIVATE,
                "harbour of another world",
                "b1",
            )
            .expect("another world");
        }
        let what = [
            b"memory.index.words.corpus\0".as_slice(),
            core_rows::memory::TABLE_RECORD.as_str().as_bytes(),
        ]
        .concat();
        let is_kept = |v: &Vault| {
            let seen = view(v, ann());
            let name = seen.kept_name(&what);
            seen.base.borrow().kept(&name).is_some()
        };
        assert!(!is_kept(&kept), "nothing is kept before the first search");
        let first = search(&view(&kept, ann()), "harbour");
        assert!(is_kept(&kept), "the first search keeps its corpus");
        assert_eq!(
            search(&view(&kept, ann()), "harbour"),
            first,
            "the second search, from the kept corpus"
        );
        assert_eq!(first.len(), 2);
        assert_eq!(
            search(&view(&kept, owner()), "harbour"),
            search(&view(&fresh, owner()), "harbour"),
            "the Owner is not given ann's sum"
        );
        for v in [&mut kept, &mut fresh] {
            put(
                v,
                owner(),
                world("a"),
                level::PRIVATE,
                "a long walk along the harbour wall to the far end of the old pier",
                "a3",
            )
            .expect("a third row ann sees");
        }
        assert!(
            !is_kept(&kept),
            "a sum read from a table that changed is not given"
        );
        let after = search(&view(&kept, ann()), "harbour");
        assert_eq!(
            after,
            search(&view(&fresh, ann()), "harbour"),
            "the note written since is counted"
        );
        assert_eq!(after.len(), 3);
        assert_ne!(after[..], first[..]);
    }

    /// A door: an index entry keeps the marks of its write, and the view judges it against the row's lineage as it
    /// stands now. A row whose lineage stopped reading after its entries were written is admitted to no one by the
    /// scoped read, so a pack's body is given no entry of it and its search does not score it, the Owner's included.
    #[test]
    fn a_body_is_given_no_index_entry_of_a_row_whose_lineage_no_longer_reads() {
        let mut v = vault();
        let stale = put(
            &mut v,
            owner(),
            world("a"),
            level::PRIVATE,
            "harbour with a lineage that broke",
            "a1",
        )
        .expect("the first note");
        let kept = put(
            &mut v,
            owner(),
            world("a"),
            level::PRIVATE,
            "harbour that still reads",
            "a2",
        )
        .expect("the second note");
        let encoded = ix::encode_row_key(&stale);
        assert!(
            view(&v, owner())
                .get(&ix::posting_key(&ix::term_id("harbour"), &encoded))
                .is_some(),
            "given while the lineage reads"
        );
        let unreadable = Draft::new(
            core_memory::lineage_key(&stale),
            core_rows::memory::KIND_LINEAGE,
            world("a"),
            vec![0xff; 3],
        );
        let stamp = Stamp {
            who: id("owner"),
            when: Moment(60),
            basis: id("receipt"),
            machine: id("this machine"),
        };
        v.write
            .apply(Change::from_batch(Batch::new().put(unreadable), &stamp))
            .expect("the lineage row is overwritten");
        let after = view(&v, owner());
        assert_eq!(
            after.get(&ix::posting_key(&ix::term_id("harbour"), &encoded)),
            None,
            "no posting of it"
        );
        for (table, key, _) in index_given(&after) {
            assert!(
                !key.windows(encoded.len()).any(|w| w == encoded.as_slice()),
                "{table} gave an entry of the row"
            );
        }
        assert_eq!(
            search(&after, "harbour")
                .into_iter()
                .map(|(k, _)| k)
                .collect::<Vec<_>>(),
            vec![kept],
            "only the row that reads is found"
        );
    }

    #[test]
    fn a_body_cannot_read_an_index_row_of_a_place_it_may_not_see() {
        let mut v = vault();
        let hidden = put(
            &mut v,
            owner(),
            world("b"),
            level::PRIVATE,
            "harbour of world b",
            "b1",
        )
        .expect("world b");
        put(
            &mut v,
            owner(),
            world("a"),
            level::PRIVATE,
            "harbour of world a",
            "a1",
        )
        .expect("world a");
        let ann = view(&v, person("ann", &[world("a")], level::PRIVATE));
        let encoded = ix::encode_row_key(&hidden);
        assert_eq!(
            ann.get(&ix::posting_key(&ix::term_id("harbour"), &encoded)),
            None,
            "no posting of it"
        );
        assert_eq!(
            ann.get(&RowKey::new(ix::TABLE_ROW, encoded.clone())),
            None,
            "no list of its entries"
        );
        assert!(ann.get(&hidden).is_none(), "nor the row");
        for (table, key, _) in index_given(&ann) {
            assert!(
                !key.windows(encoded.len()).any(|w| w == encoded.as_slice()),
                "{table} gave an entry of the hidden row"
            );
        }
        let given = index_given(&ann);
        assert!(
            given.iter().any(|(t, _, _)| *t == ix::TABLE_DOCUMENT),
            "her own rows' word documents (their counts) are given"
        );
        assert!(
            ann.served().iter().all(|s| s.place.world == id("a")),
            "everything served sits in her world"
        );
        let owner_view = view(&v, owner());
        assert!(
            owner_view
                .get(&ix::posting_key(&ix::term_id("harbour"), &encoded))
                .is_some(),
            "the Owner is given it"
        );
    }

    /// Needs BOOK-N2: a row the body was served, which its own inner act then rewrote to a lower band, is judged
    /// as it was served, so the floor of what the act already read does not drop with it.
    #[test]
    fn a_served_row_its_own_inner_act_lowered_is_judged_as_it_was_served() {
        let mut v = vault();
        let key = put(
            &mut v,
            owner(),
            world("a"),
            level::RESTRICTED,
            "the harbour plans",
            "n1",
        )
        .expect("the note lands");
        let view = view(&v, owner());
        view.get(&key).expect("the body reads the note");
        let row = v.store.snapshot().get(&key).expect("the note");
        let mut body: RecordBody = row.read().expect("a record");
        body.level = level::PUBLIC;
        let stamp = Stamp {
            who: id("owner"),
            when: Moment(60),
            basis: id("the inner act's receipt"),
            machine: id("this machine"),
        };
        v.write
            .apply(Change::from_batch(
                Batch::new().put(Draft::of(key.clone(), row.kind.clone(), row.place, &body)),
                &stamp,
            ))
            .expect("the inner act lowers the note's band");
        view.see_own_inner_commit(v.store.snapshot());
        assert_eq!(
            view.shown().iter().map(|s| s.level).collect::<Vec<_>>(),
            vec![level::RESTRICTED],
            "the band it was served at"
        );
    }

    /// Need G50, the reading of the person's window (its HIGH on view.rs): a turn is shown at the band its keeper
    /// stamped, a SEALED turn SEALED (before this run every row outside Memory's five tables was UNSTAMPED), and a
    /// reader whose floor at its place is below that band is given nothing of it.
    #[test]
    fn a_turn_is_shown_at_the_band_its_keeper_stamped_and_given_to_no_reader_below_it() {
        use core_rows::conversation::{ConversationId, SessionId, TABLE_TURN, TurnBody, TurnId};
        let mut v = vault();
        let key = core_rows::conversation::turn_key(
            ConversationId::of(&[b"c"]),
            TurnId::of(&[b"a sealed turn"]),
        );
        let body = TurnBody {
            conversation: ConversationId::of(&[b"c"]),
            session: SessionId::of(&[b"s"]),
            author: id("owner"),
            at: Moment(50),
            follows: None,
            thread: None,
            text: "the harbour plans".into(),
            level: level::SEALED,
            kept: Vec::new(),
        };
        let stamp = Stamp {
            who: id("owner"),
            when: Moment(50),
            basis: id("the keeper's receipt"),
            machine: id("this machine"),
        };
        let draft =
            Draft::in_form(key.clone(), TABLE_TURN, world("a"), &body).expect("a turn encodes");
        v.write
            .apply(Change::from_batch(Batch::new().put(draft), &stamp))
            .expect("the turn lands");
        let owners = view(&v, owner());
        owners.get(&key).expect("the Owner opens the sealed turn");
        assert_eq!(
            owners.shown().iter().map(|s| s.level).collect::<Vec<_>>(),
            vec![level::SEALED],
            "shown at the band it was stamped"
        );
        let below = view(&v, person("bea", &[world("a")], level::RESTRICTED));
        assert!(
            below.get(&key).is_none() && below.scan(&TABLE_TURN, &[]).is_empty(),
            "a reader below its band is given nothing"
        );
    }

    /// The second reading of c-gate-23b (MED, view.rs record): a row the body read, its own inner act then RAISED, and
    /// the body read AGAIN is judged at the higher band too, so the floor holds what the act read last.
    #[test]
    fn a_served_row_its_own_inner_act_raised_and_read_again_is_judged_at_the_higher_band() {
        let mut v = vault();
        let key = put(
            &mut v,
            owner(),
            world("a"),
            level::PUBLIC,
            "the harbour plans",
            "n1",
        )
        .expect("the note lands");
        let view = view(&v, owner());
        view.get(&key).expect("the body reads the note");
        let row = v.store.snapshot().get(&key).expect("the note");
        let mut body: RecordBody = row.read().expect("a record");
        body.level = level::RESTRICTED;
        let stamp = Stamp {
            who: id("owner"),
            when: Moment(60),
            basis: id("the inner act's receipt"),
            machine: id("this machine"),
        };
        v.write
            .apply(Change::from_batch(
                Batch::new().put(Draft::of(key.clone(), row.kind.clone(), row.place, &body)),
                &stamp,
            ))
            .expect("the inner act raises the note's band");
        view.see_own_inner_commit(v.store.snapshot());
        view.get(&key).expect("the body reads the note again");
        assert_eq!(
            view.shown().iter().map(|s| s.level).max(),
            Some(level::RESTRICTED),
            "the higher band it read last"
        );
    }

    /// The reading of c-gate-24 (MED, view.rs record): a row the body read, its own inner act then MOVED to another
    /// place at the same band, and the body read again is judged at both places, the one it read last included.
    #[test]
    fn a_served_row_its_own_inner_act_moved_and_read_again_is_judged_at_both_places() {
        let mut v = vault();
        let key = put(
            &mut v,
            owner(),
            world("a"),
            level::PRIVATE,
            "the harbour plans",
            "n1",
        )
        .expect("the note lands");
        let view = view(&v, owner());
        view.get(&key).expect("the body reads the note");
        let row = v.store.snapshot().get(&key).expect("the note");
        let body: RecordBody = row.read().expect("a record");
        let stamp = Stamp {
            who: id("owner"),
            when: Moment(60),
            basis: id("the inner act's receipt"),
            machine: id("this machine"),
        };
        v.write
            .apply(Change::from_batch(
                Batch::new().put(Draft::of(key.clone(), row.kind.clone(), world("b"), &body)),
                &stamp,
            ))
            .expect("the inner act moves the note");
        view.see_own_inner_commit(v.store.snapshot());
        view.get(&key).expect("the body reads the note again");
        let places: BTreeSet<Place> = view.shown().iter().map(|s| s.place).collect();
        assert_eq!(
            places,
            BTreeSet::from([world("a"), world("b")]),
            "judged where it was read first and where it was read last"
        );
    }

    /// The second reading of c-gate-24b (MED, view.rs:352): a row the body read, its own inner act then wrote again at
    /// the same place and band at a later moment, and the body read again is judged at both moments it was read, so a
    /// reader whose sight ended between the two writings is not admitted to what the body read last.
    #[test]
    fn a_served_row_its_own_inner_act_wrote_again_and_read_again_is_judged_at_both_moments() {
        let mut v = vault();
        let key = put(
            &mut v,
            owner(),
            world("a"),
            level::PRIVATE,
            "the harbour plans",
            "n1",
        )
        .expect("the note lands");
        let view = view(&v, owner());
        view.get(&key).expect("the body reads the note");
        let row = v.store.snapshot().get(&key).expect("the note");
        let body: RecordBody = row.read().expect("a record");
        let stamp = Stamp {
            who: id("owner"),
            when: Moment(60),
            basis: id("the inner act's receipt"),
            machine: id("this machine"),
        };
        v.write
            .apply(Change::from_batch(
                Batch::new().put(Draft::of(key.clone(), row.kind.clone(), row.place, &body)),
                &stamp,
            ))
            .expect("the inner act writes the note again");
        view.see_own_inner_commit(v.store.snapshot());
        view.get(&key).expect("the body reads the note again");
        let moments: BTreeSet<Moment> = view.shown().iter().map(|s| s.written).collect();
        assert_eq!(
            moments,
            BTreeSet::from([row.stamp.when, Moment(60)]),
            "judged at the moment read first and at the moment read last"
        );
    }

    /// The other side of an act's own inner commit (the reading of c-gate-22, MED 3): the view reads the store the inner
    /// commit left through the same narrowing, so a row that commit wrote where the act's reader may not read stays
    /// hidden, and one it wrote where she may is given.
    #[test]
    fn a_row_its_own_inner_act_wrote_where_the_reader_may_not_read_stays_hidden() {
        let mut v = vault();
        let ann = view(&v, person("ann", &[world("a")], level::PRIVATE));
        let hidden = put(
            &mut v,
            owner(),
            world("b"),
            level::PRIVATE,
            "the harbour of world b",
            "b1",
        )
        .expect("world b");
        let given = put(
            &mut v,
            owner(),
            world("a"),
            level::PRIVATE,
            "the harbour of world a",
            "a1",
        )
        .expect("world a");
        ann.see_own_inner_commit(v.store.snapshot());
        assert!(
            ann.get(&hidden).is_none(),
            "the row at a world she may not read stays hidden"
        );
        assert!(ann.get(&given).is_some(), "the row at her world is given");
    }

    /// The merge's sentence (the second reading of c-gate-23b, MED): a row the body read, which its own inner act
    /// then DELETED, is still judged as it was served: the act's sources stay proved (no `gate.source_unproved`).
    #[test]
    fn a_served_row_its_own_inner_act_deleted_keeps_the_acts_sources_proved() {
        let mut v = vault();
        let key = put(
            &mut v,
            owner(),
            world("a"),
            level::PRIVATE,
            "the harbour plans",
            "n1",
        )
        .expect("the note lands");
        let view = view(&v, owner());
        view.get(&key).expect("the body reads the note");
        let stamp = Stamp {
            who: id("owner"),
            when: Moment(60),
            basis: id("the inner act's receipt"),
            machine: id("this machine"),
        };
        v.write
            .apply(Change::from_batch(Batch::new().delete(key.clone()), &stamp))
            .expect("the inner act deletes the note");
        view.see_own_inner_commit(v.store.snapshot());
        assert!(view.get(&key).is_none(), "the note is gone from the view");
        assert!(
            view.sources() != core_scope::reader::Sources::Unproved,
            "the act's sources stay proved"
        );
        assert_eq!(
            view.shown().iter().map(|s| s.level).collect::<Vec<_>>(),
            vec![level::PRIVATE],
            "judged as it was served"
        );
    }

    /// The third text-door run's LOW (reading 1, `handed`): the mark of a purged document row is handed to a pack's
    /// body cut; a row there that does not read as a mark is handed with an EMPTY body, never as it is stored (the cut
    /// fails closed). Before, it was handed as stored.
    #[test]
    fn a_purged_document_rows_mark_that_does_not_read_is_handed_with_an_empty_body() {
        let mut v = vault();
        let kind = v
            .tables
            .kinds
            .get(&PAGE)
            .expect("the page kind is declared")
            .clone();
        let cx = WriteContext {
            writer: Writer {
                id: id("owner"),
                class: WriterClass::Human,
            },
            at: Moment(50),
        };
        let entity = core_memory::entity_id(&PAGE, b"origin 1");
        let page = core_rows::memory::EntityBody::new(PAGE, "a page");
        let batch = core_memory::put_entity(
            &v.store.snapshot(),
            &kind,
            &cx,
            entity,
            world("home"),
            &page,
            &[],
        )
        .expect("Memory's put");
        let purged = core_memory::shapes::document_key(entity, 1, id("owner"));
        let mark = Draft {
            key: core_memory::mark_key_of(&purged),
            kind: core_memory::shapes::KIND_ERASE_MARK,
            place: world("home"),
            body: b"not a mark".to_vec(),
            readers: None,
        };
        let stamp = Stamp {
            who: id("owner"),
            when: Moment(50),
            basis: id("receipt"),
            machine: id("this machine"),
        };
        v.write
            .apply(Change::from_batch(batch.put(mark.clone()), &stamp))
            .expect("applied");
        let given = view(&v, owner())
            .get(&mark.key)
            .expect("the mark is given where the document is");
        assert!(
            given.body.is_empty(),
            "handed with an empty body, not as stored: {:?}",
            given.body
        );
    }

    /// `read_rows_after` applies `Filter.kinds` BEFORE visibility and served-row recording, so
    /// unrelated held rows never appear in `served()`, while held rows of the requested kind still
    /// obey reader visibility and remain recorded in `served()`.
    #[test]
    fn read_rows_after_applies_filter_before_recording_served_rows_and_paginates() {
        let person_kind = Name::new("notes.person");
        let diary_kind = Name::new("notes.diary");
        let mut core = core_pack::declaration_part();
        core.kinds.extend(core_memory::kinds());
        let mut notes = Declaration::new(NOTES, Version::new(1, 0, 0));
        notes.body = BodyForm::Compiled;
        let person_decl = KindDecl::new(
            person_kind.clone(),
            core_rows::memory::TABLE_ENTITY,
            Shape::Entity { document: None },
        );
        let diary_decl = KindDecl::new(
            diary_kind.clone(),
            core_rows::memory::TABLE_ENTITY,
            Shape::Entity { document: None },
        )
        .read_by(ReaderRule::Holders);
        notes.kinds = vec![person_decl.clone(), diary_decl.clone()];
        let tables = Arc::new(put_together(&core, &[notes]).expect("tables"));
        let (store, mut write) = Store::open_in_memory();
        write.set_kinds(&tables.kinds).expect("kinds");
        let mut v = Vault {
            store,
            write,
            tables,
        };
        let stamp = Stamp {
            who: id("owner"),
            when: Moment(50),
            basis: id("receipt"),
            machine: id("this machine"),
        };
        let ann_cx = WriteContext {
            writer: Writer {
                id: id("ann"),
                class: WriterClass::Human,
            },
            at: Moment(50),
        };
        let owner_cx = WriteContext {
            writer: Writer {
                id: id("owner"),
                class: WriterClass::Human,
            },
            at: Moment(50),
        };

        let diary_id = core_memory::entity_id(&diary_kind, b"ann-diary");
        let diary_body = EntityBody::new(diary_kind.clone(), "Private");
        let diary_batch = core_memory::put_entity(
            &v.store.snapshot(),
            &diary_decl,
            &ann_cx,
            diary_id,
            world("home"),
            &diary_body,
            &[],
        )
        .expect("put diary");
        v.write
            .apply(Change::from_batch(diary_batch, &stamp))
            .expect("apply diary");

        let mut person_keys = Vec::new();
        for origin in [b"p1".as_slice(), b"p2".as_slice(), b"p3".as_slice()] {
            let pid = core_memory::entity_id(&person_kind, origin);
            let body = EntityBody::new(person_kind.clone(), "Robin");
            let batch = core_memory::put_entity(
                &v.store.snapshot(),
                &person_decl,
                &owner_cx,
                pid,
                world("home"),
                &body,
                &[],
            )
            .expect("put person");
            v.write
                .apply(Change::from_batch(batch, &stamp))
                .expect("apply person");
            person_keys.push(RowKey::by_id(core_rows::memory::TABLE_ENTITY, pid.0));
        }
        person_keys.sort();
        let diary_key = RowKey::by_id(core_rows::memory::TABLE_ENTITY, diary_id.0);

        // 1. Filtering to `notes.person` paginates across 1-row pages and never records `diary_key`.
        let owner_view = view(&v, owner());
        let person_filter = core_rows::memory::Filter {
            kinds: vec![person_kind.clone()],
            ..core_rows::memory::Filter::default()
        };
        let mut collected = Vec::new();
        let mut after: Option<Vec<u8>> = None;
        loop {
            let page = owner_view.read_rows_after(
                &core_rows::memory::TABLE_ENTITY,
                &person_filter,
                b"",
                after.as_deref(),
                1,
            );
            let Some(last) = page.last().map(|seen| seen.key.key.clone()) else {
                break;
            };
            collected.extend(page.into_iter().map(|seen| seen.key));
            after = Some(last);
        }
        assert_eq!(collected, person_keys);
        let served: Vec<RowKey> = owner_view.served().into_iter().map(|s| s.key).collect();
        assert!(
            !served.contains(&diary_key),
            "unrelated held diary must not be recorded in served(): {served:?}"
        );
        assert_eq!(served, person_keys);

        // 2. Filtering to `notes.diary` as Owner DOES serve and record `diary_key`.
        let owner_diary_view = view(&v, owner());
        let diary_filter = core_rows::memory::Filter {
            kinds: vec![diary_kind.clone()],
            ..core_rows::memory::Filter::default()
        };
        let diary_rows = owner_diary_view.read_rows_after(
            &core_rows::memory::TABLE_ENTITY,
            &diary_filter,
            b"",
            None,
            10,
        );
        assert_eq!(diary_rows.len(), 1);
        assert_eq!(diary_rows[0].key, diary_key);
        let served_diary: Vec<RowKey> = owner_diary_view
            .served()
            .into_iter()
            .map(|s| s.key)
            .collect();
        assert!(served_diary.contains(&diary_key));

        // 3. Filtering to `notes.diary` as a non-holder Member withholds `diary_key`.
        let bob_view = view(&v, person("bob", &[world("home")], level::PRIVATE));
        let bob_rows = bob_view.read_rows_after(
            &core_rows::memory::TABLE_ENTITY,
            &diary_filter,
            b"",
            None,
            10,
        );
        assert!(bob_rows.is_empty());
        assert!(bob_view.served().is_empty());
    }
}
