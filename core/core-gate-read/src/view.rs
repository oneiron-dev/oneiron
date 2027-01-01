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
use core_memory::read::{HitRead, HowFar, in_order, read_back};
use core_memory::{ClaimBody, EdgeBody, SourceMark};
use core_pack::Tables;
use core_rows::memory::{EntityBody, EntityId, RecordBody, WordCorpusStats};
use core_rows::scope::level;
use core_rows::scope::{Moment, Place, Window};
use core_rows::store::{
    Batch, Draft, Expectation, ROWS_A_LOOK, ReaderRule, Row, RowIndex, RowKey, StagedEntry,
    StagedView, View, Want,
};
use core_rows::time::StepClock;
use core_scope::audience::Shown;
use core_scope::reader::{Proved, Sources, reader_scope};
use core_scope::{ScopeValue, Sight};
use core_store::Snapshot;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

pub mod case_sources;
pub mod inputs;
mod narrowed_reader;
pub mod run_sight;
mod word_sources;

pub(crate) use narrowed_reader::NarrowedGrantSight;
pub use narrowed_reader::NarrowedReader;
pub use word_sources::WordSources;

/// The prefix of the tables Memory keeps: a row under it is given by Memory's read rule, reader by reader.
pub use core_rows::memory::MEMORY;
/// A table of Memory's content whose rows Memory's read judges one by one: every content table but the documents,
/// which are judged through their entity (the four tables of a conversation among them, need G50).
fn content(table: &Name) -> bool {
    *table != core_memory::shapes::TABLE_DOCUMENT && core_memory::shapes::is_content_table(table)
}

/// How many rows a read of a whole table takes from the store at a time, so that no more than these and the rows it
/// selects are held at once.
const ROWS_AT_ONCE: usize = 8_192;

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
    /// A non-Owner holder with at least one read Grant narrowed on a child sub-place: carries the
    /// unnarrowed base sights alongside each narrowed Grant's own reach and excluded sub-places.
    Narrowed(Box<NarrowedReader>),
}

impl Reader {
    pub fn id(&self) -> Id {
        match self {
            Reader::Everything { reader, .. } | Reader::EveryWorld { reader, .. } => *reader,
            Reader::Value(v) => v.reader,
            Reader::Narrowed(n) => n.base.reader,
        }
    }

    /// The scope value of this reader for rows in `worlds`. For a [`Reader::Value`] it is the value
    /// itself; `worlds` is read only for a reader over every world. Scope's `reader_scope` makes the
    /// value: the Owner's reaches the sealed band, nobody else's does. For a [`Reader::Narrowed`],
    /// this projection is fail-closed: a Grant sight is included only when no exclusion overlaps
    /// that world or place.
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
            Reader::Narrowed(n) => n.value_over(worlds),
        }
    }

    /// True for a reader whose value is made per row from the worlds the row sits in.
    pub(crate) fn over_every_world(&self) -> bool {
        match self {
            Reader::Everything { .. } | Reader::EveryWorld { .. } => true,
            Reader::Value(_) => false,
            Reader::Narrowed(n) => n.has_vault_grant(),
        }
    }
}

/// Returns `true` when `readers` is non-empty and every reader, valued over `place.world`,
/// could have been shown an erased row of `pack` (and optional `kind`) at `place`
/// (`core_memory::could_see_erased`). Used by [`NarrowedView`] and the commit check.
pub fn erase_word_seen(
    readers: &[Reader],
    pack: &Name,
    kind: Option<&Name>,
    place: &Place,
) -> bool {
    erase_word_seen_in(None, readers, pack, kind, place)
}

pub(super) fn erase_word_seen_in(
    view: Option<&dyn View>,
    readers: &[Reader],
    pack: &Name,
    kind: Option<&Name>,
    place: &Place,
) -> bool {
    !readers.is_empty()
        && readers.iter().all(|reader| {
            core_memory::could_see_erased(
                &reader.scope_for_place_any_time(view, place),
                pack,
                kind,
                place,
            )
        })
}

/// Shared live viewer-read disclosure inputs separating Gate-proved destination roster readers
/// (`proved_audience`) from untrusted / narrowing-only readers (`narrowing_audience`), evaluated
/// centrally through [`core_scope::disclosure::Clamp`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewerDisclosure {
    pub profile: core_scope::disclosure::DisclosureProfile,
    /// Actor/pack chain holders, always enforced.
    pub holders: Vec<Reader>,
    /// Gate-proved destination roster readers; ONLY live Owners (`Reader::Everything`) here may
    /// set `PresentReader { is_owner: true }`.
    pub proved_audience: Vec<Reader>,
    /// Untrusted `ActInput.audience` / `frame_audience` readers, non-proved members, and contacts;
    /// ALWAYS receive `PresentReader { is_owner: false }` (narrowing-only, never widening).
    pub narrowing_audience: Vec<Reader>,
    pub at: Moment,
    pub scope_of: Id,
}

impl ViewerDisclosure {
    /// True iff `self.proved_audience` contains a Gate-proved live Owner (`Reader::Everything`).
    pub fn has_proved_owner(&self) -> bool {
        self.proved_audience
            .iter()
            .any(|r| matches!(r, Reader::Everything { .. }))
    }

    /// True iff `id` belongs to a Gate-proved live Owner in `self.proved_audience`.
    pub fn is_proved_owner_id(&self, id: Id) -> bool {
        self.proved_audience
            .iter()
            .any(|r| matches!(r, Reader::Everything { .. }) && r.id() == id)
    }

    /// Builds the central [`core_scope::disclosure::Clamp`] over `worlds`: holders meet into
    /// `caller_scope`; only `proved_audience` `Reader::Everything` entries set `is_owner: true`;
    /// every `narrowing_audience` entry always receives `is_owner: false`.
    pub fn clamp_over(&self, worlds: &BTreeSet<Id>) -> core_scope::disclosure::Clamp {
        self.clamp_for_target(None, worlds, &[])
    }

    fn clamp_for_target(
        &self,
        view: Option<&dyn View>,
        worlds: &BTreeSet<Id>,
        checks: &[(Place, Moment, u8)],
    ) -> core_scope::disclosure::Clamp {
        use core_scope::disclosure::{Clamp, DisclosureProfile, PresentReader, ReaderClass};
        let owner_tier_b =
            self.profile == DisclosureProfile::OwnerPresentTierB && self.has_proved_owner();
        let tier_a_checks: Vec<(Place, Moment, u8)> = if owner_tier_b {
            checks
                .iter()
                .copied()
                .filter(|&(_, _, level)| level >= level::RESTRICTED)
                .collect()
        } else {
            Vec::new()
        };
        let holder_scopes: Vec<ScopeValue> = self
            .holders
            .iter()
            .map(|r| r.scope_for_shown_checks(view, worlds, checks, true))
            .collect();
        let caller_scope = match holder_scopes.split_first() {
            Some((first, rest)) => core_scope::reader::met_into_one(first, rest),
            None => ScopeValue::nothing(self.scope_of, self.at),
        };
        let mut present =
            Vec::with_capacity(self.proved_audience.len() + self.narrowing_audience.len());
        for r in &self.proved_audience {
            let is_owner = matches!(r, Reader::Everything { .. });
            let target_checks = if owner_tier_b && !is_owner {
                &tier_a_checks
            } else {
                checks
            };
            present.push(PresentReader {
                scope: r.scope_for_shown_checks(view, worlds, target_checks, true),
                class: ReaderClass::Present,
                is_owner,
            });
        }
        for r in &self.narrowing_audience {
            let target_checks = if owner_tier_b {
                &tier_a_checks
            } else {
                checks
            };
            present.push(PresentReader {
                scope: r.scope_for_shown_checks(view, worlds, target_checks, true),
                class: ReaderClass::Present,
                is_owner: false,
            });
        }
        Clamp::for_present_readers(&caller_scope, &present, self.profile)
    }

    /// All audience readers (`proved_audience` chained with `narrowing_audience`).
    pub fn all_audience_readers(&self) -> impl Iterator<Item = &Reader> {
        self.proved_audience
            .iter()
            .chain(self.narrowing_audience.iter())
    }
}

/// Fail-closed sensitivity band classification shared by `NarrowedView` and viewer-read
/// post-enforcement (`view_read.rs`).
pub fn viewer_row_level(view: &dyn View, key: &RowKey, row: &Row) -> u8 {
    match core_memory::word_band::mark_state(view, key) {
        core_memory::word_band::MarkState::Redacted
        | core_memory::word_band::MarkState::Unproved => return level::SEALED,
        core_memory::word_band::MarkState::None
        | core_memory::word_band::MarkState::ManualDelete => {}
    }
    let t = &key.table;
    if core_memory::shapes::is_content_table(t)
        || core_memory::keys::row_of_side_key(key).is_some()
        || t.is_under(&core_memory::index::INDEX_PREFIX)
    {
        return core_memory::shapes::level_of(view, key, row)
            .filter(|&b| core_memory::word_band::is_valid_band(b))
            .unwrap_or(level::SEALED);
    }
    if let Some(band) = core_rows::conversation::stamped_level(t, &row.body) {
        return if core_memory::word_band::is_valid_band(band) {
            band
        } else {
            level::SEALED
        };
    }
    if *t == core_scope::TABLE_RELEASE {
        return row
            .read::<core_scope::placement::ReleaseRecord>()
            .map(|r| r.target_band)
            .filter(|&b| core_memory::word_band::is_valid_band(b))
            .unwrap_or(level::SEALED);
    }
    match core_memory::word_band::plain_band_of(view, key, row) {
        core_memory::word_band::PlainBand::Stamped(b)
            if core_memory::word_band::is_valid_band(b) =>
        {
            b
        }
        core_memory::word_band::PlainBand::Unstamped => level::UNSTAMPED,
        _ => level::SEALED,
    }
}

/// The view a body reads through. It records every row it gives out; interior mutability, since
/// `View` reads through `&self`. It is made for one body run and dropped after it.
type ServedAtMap = BTreeMap<(RowKey, Id), Vec<usize>>;
type DocumentJudgements = BTreeMap<EntityId, Vec<(Reader, HeldFor, bool)>>;
type DocumentScan = (Vec<(Vec<u8>, Row)>, usize);
type DocumentScans = BTreeMap<Vec<u8>, DocumentScan>;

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
    has_audience: bool,
    served: RefCell<Arc<BTreeMap<RowKey, ServedRow>>>,
    /// Whether a cross-pack helper has already given this act a held row.
    held_from_helper: std::cell::Cell<bool>,
    /// A row served again at another version than its first (its own inner act changed it): each such reading,
    /// judged beside the first ([`NarrowedView::sources`]).
    served_again: RefCell<Vec<ServedRow>>,
    /// Exact snapshot indices in `earlier` (or `earlier.len()` for `base`) where each `(key, version)` was served.
    served_at: RefCell<Arc<ServedAtMap>>,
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
    /// Explicit answer to whether every reader in this view is the callee pack's own Grant alone
    /// (never a foreign pack on the way, and never an audience reader; [`NarrowedView::with_own_pack_alone`]).
    /// When `None`, [`Self::is_own_pack_alone`] fails closed to `self.readers.len() == 1 && self.is_pack(0)`.
    own_pack_alone: Option<bool>,
    /// `Some` while a sum is computed that this view will keep ([`View::kept`]): the held rows read for it so far.
    summing: RefCell<Option<Vec<ServedRow>>>,
    /// Facet sums depend on the whole snapshot, not just the tables read for individual rows.
    packed_sum: std::cell::Cell<bool>,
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
    /// For each entity whose document rows this act's view judged, what [`NarrowedView::document_admits`] answered for
    /// each reader asked and against whom (job oneiron-engine-perf-build-opus-20261229): that answer is made from the
    /// entity's whole document over the base and names no row of it, so every row of one document has the same one,
    /// and a list that judges each row of sixty documents three times reads each document once per reader instead of
    /// once per row and pass. Never asked while a sum is being taken, so the sum notes every table its judgement reads;
    /// it goes when the act sees its own inner commit (`base` changes), as `documents_given` does.
    document_judgements: RefCell<DocumentJudgements>,
    /// Visibility for this body's ordinary reads of this snapshot. A sum must still
    /// read every table the judgement depends on, even for a previously seen key.
    row_judgements: RefCell<HashMap<RowKey, bool>>,
    /// Only between note_reads and the proof of a fresh count, on one immutable snapshot.
    counted_plain: RefCell<Option<Box<word_sources::PlainReadings>>>,
    /// For each prefix of `memory.document` this act's view scanned, the rows of it the view gave (job
    /// oneiron-engine-perf-build-opus-20261229): a list reads each note's document three times (whether it is given
    /// whole, its newest edit, its version), and each read judged every row again. A later scan of the same prefix
    /// gives the same rows of the same base and records each as served again, as a scan does. Not kept while a sum is
    /// being taken (its tables are noted by the base's reads); it goes when the act sees its own inner commit.
    document_scans: RefCell<DocumentScans>,
    /// Optional restrictive negative filter (and its per-view sealed-case exclusion state)
    /// carried into this view under an active run cut. Boxed so plain runs keep `NarrowedView`
    /// small across deep nested calls.
    run_sight: Option<Box<RunSightState>>,
    /// What the input-only runs on this act's way were given ([`NarrowedView::with_inputs_only`]).
    inputs: inputs::InputsOnly,
    /// Set when the body ran a Memory search (`plain_search` or `search_each`) through this view.
    searched: std::cell::Cell<bool>,
    /// Objective 52: how many searches, walks or counts weigh rows through this view now ([`View::weighs`]); a sum
    /// that is being kept weighs too.
    weighing: std::cell::Cell<u32>,
    /// The rows given only while one weighed and never handed whole since ([`View::returns`], or a read of their own):
    /// served, and no use of them ([`NarrowedView::weighed`]).
    weighed: RefCell<Arc<BTreeSet<RowKey>>>,
    /// The act's deadline ([`NarrowedView::end_reads_at`]): the clock, and its reading at which the reads end.
    ends: RefCell<Option<(StepClock, u64)>>,
    /// Set when a read was cut there: it had more to do.
    cut: std::cell::Cell<bool>,
    /// Need ROOM-N3 (Design 12:33 + 14:01): kept rows handed to a hearing entry's stretch (and
    /// one hop to its direct nested pack calls), each paired with its writer strictly from
    /// `row.stamp.who` and exact revision `row.stamp.basis`.
    heard_rows: BTreeMap<RowKey, crate::types::HeardRow>,
    /// Unified viewer-read disclosure inputs evaluated through `core_scope::disclosure::Clamp`.
    /// Boxed so plain runs keep `NarrowedView` small across deep nested calls. OFF (`None`) outside
    /// viewer reads.
    viewer_disclosure: Option<Box<ViewerDisclosure>>,
    /// True when a CORE body is given only the rows EVERY reader of the act may be shown
    /// ([`NarrowedView::core_rows_seen_by_every_reader`]). Off by default: a core body reads what it judges by.
    core_rows_seen_by_every_reader: bool,
}

struct RunSightState {
    sight: run_sight::RunSight,
    /// Monotonically accumulated sticky sealed-case exclusion across `see_own_inner_commit`.
    case_sources_sticky: RefCell<case_sources::CaseSourcesFilter>,
    /// Cached evaluated sealed-case exclusion for the current `self.base` snapshot (`(seq, excl)`).
    case_sources_cache: RefCell<Option<(u64, Arc<case_sources::EffectiveCaseExclusion>)>>,
}

/// What the judgement of an index entry asks of the row it names as that row stands now, the same for every reader:
/// whether its lineage reads and no holders term holds it (`reads_now`), and whether it is a kept row or one written
/// from one (`names_kept`: only then is the reader's roster asked, `core_memory::kept_readers::roster_admits_row`).
#[derive(Clone, Copy)]
struct IndexRowNow {
    reads_now: bool,
    names_kept: bool,
}

/// The reusable counts and corpus sums are keyed only by positive sights. Never
/// turn a reader with exceptions into a cache key by dropping those exceptions.
struct KeptScope<'a> {
    body: &'a BodyOf,
    readers: Vec<KeptReader<'a>>,
    kept_from: Option<Place>,
    core_rows_seen_by_every_reader: bool,
    packs: &'a [bool],
    own_pack_alone: bool,
}

#[derive(serde::Serialize)]
enum KeptReader<'a> {
    Everything { reader: Id },
    EveryWorld { reader: Id },
    Value(KeptSights<'a>),
}

#[derive(serde::Serialize)]
struct KeptSights<'a> {
    reader: Id,
    sights: &'a [Sight],
}

impl KeptScope<'_> {
    /// The name a sum is kept under: what was asked, whose body reads, each reader (the moment its value was
    /// made left out: no rule that gives a row reads it), the bound of the kept kinds, whether a core view
    /// narrows rows to every reader, and which readers are packs on the way.
    fn kept_name(&self, what: &[u8]) -> Vec<u8> {
        use KeptReader as Reader;
        let readers: Vec<(u8, Id, &[Sight])> = self
            .readers
            .iter()
            .map(|reader| match reader {
                Reader::Everything { reader, .. } => (0, *reader, &[][..]),
                Reader::EveryWorld { reader, .. } => (1, *reader, &[][..]),
                Reader::Value(value) => (2, value.reader, value.sights),
            })
            .collect();
        let mut name = what.to_vec();
        name.push(0);
        name.extend_from_slice(
            format!(
                "{:?} {:?} {:?} {:?} {:?}",
                self.body,
                readers,
                self.kept_from,
                self.core_rows_seen_by_every_reader,
                self.packs
            )
            .as_bytes(),
        );
        name.push(u8::from(self.own_pack_alone));
        name
    }
}

/// A sum a view keeps beside the store (`core_store::Snapshot::keep`), under a name that says who reads: the
/// tables it was made with (the same ones, not ones like them), the sum, and the held rows that were read for it.
struct KeptSum {
    tables: Arc<Tables>,
    snapshot: Option<u64>,
    sum: Vec<u8>,
    held: Vec<ServedRow>,
}

/// A whole count made through a fresh view of one snapshot. Keep its evidence with
/// the counts, not just the held rows of a corpus sum. Further serves use copy-on-write.
struct KeptCount {
    tables: Arc<Tables>,
    query: Vec<u8>,
    counts: Vec<u8>,
    served: Arc<BTreeMap<RowKey, ServedRow>>,
    served_at: Arc<BTreeMap<(RowKey, Id), Vec<usize>>>,
    weighed: Arc<BTreeSet<RowKey>>,
    proof: (Vec<Shown>, bool),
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
            core_memory::index::TABLE_DOC_HEAD,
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
    #[allow(dead_code)]
    pub(crate) fn over_base<T>(&self, f: impl FnOnce(&dyn View) -> T) -> T {
        f(&InTime { store: &self.base.borrow(), act: self })
    }
}

fn is_filtered_index_table(table: &Name) -> bool {
    INDEX_TABLES.contains(table)
        && *table != core_memory::index::TABLE_COUNT
        && *table != core_memory::index::TABLE_VECTOR_NODE
}

fn is_keyed_by_row_index(table: &Name) -> bool {
    *table == core_memory::index::TABLE_ROW
        || *table == core_memory::index::TABLE_TEXT
        || *table == core_memory::index::TABLE_VECTOR
        || *table == core_memory::index::TABLE_ORDER_ROW
        || *table == core_memory::index::TABLE_DOC_HEAD
}

/// Pure read-only view for `BodyOf::Core` word-index walks: evaluates admission directly against
/// `base` without recording candidate or index rows into [`NarrowedView::served`].
struct AllHoldersWordView<'a> {
    base: &'a Snapshot,
    view: &'a NarrowedView,
    all_holders: bool,
    without_scope: bool,
    admitted: RefCell<HashMap<RowKey, bool>>,
}

impl<'a> AllHoldersWordView<'a> {
    fn new(base: &'a Snapshot, view: &'a NarrowedView, all_holders: bool) -> Self {
        Self {
            base,
            view,
            without_scope: false,
            all_holders,
            admitted: RefCell::new(HashMap::new()),
        }
    }

    fn admits(&self, key: &RowKey) -> bool {
        if let Some(&ok) = self.admitted.borrow().get(key) {
            return ok;
        }
        let ok = self
            .view
            .row_admitted_for_all_holders_in(self.base, self.base, key);
        self.admitted.borrow_mut().insert(key.clone(), ok);
        ok
    }

    fn admits_index_row(&self, key: &RowKey, row: &Row) -> bool {
        let Some(of) = core_memory::index::entry_of(key, row) else {
            return false;
        };
        if !self.view.gives_in(self.base, self.base, key, row) {
            return false;
        }
        if self.without_scope
            && !self.view.core_rows_seen_by_every_reader
            && !self.view.core_memory_admits_in(self.base, key, row)
        {
            return false;
        }
        !self.all_holders || self.admits(&of.row)
    }
}

impl View for AllHoldersWordView<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        let row = self.base.get(key)?;
        if is_filtered_index_table(&key.table) {
            return self.admits_index_row(key, &row).then_some(row);
        }
        Some(row)
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let rows = self.base.scan(table, prefix);
        if !is_filtered_index_table(table) {
            return rows;
        }
        rows.into_iter()
            .filter(|(k, row)| {
                self.admits_index_row(&RowKey::new(table.clone(), k.clone()), row)
            })
            .collect()
    }

    fn scan_in_time(&self, table: &Name, prefix: &[u8], each: &mut dyn FnMut(Row)) -> bool {
        if !is_filtered_index_table(table) {
            return self.base.scan_in_time(table, prefix, each);
        }
        for (at, (_, row)) in self.scan(table, prefix).into_iter().enumerate() {
            if at.is_multiple_of(ROWS_A_LOOK) && self.past_deadline() {
                return false;
            }
            each(row);
        }
        true
    }

    fn seq(&self) -> u64 {
        self.base.seq()
    }

    fn word_index(&self) -> Option<&dyn core_rows::words::WordIndex> {
        self.view.word_index()
    }

    fn fault(&self) -> Option<core_base::register::Refusal> {
        self.view.fault()
    }

    fn kind_of(&self, kind: &Name) -> Option<ReaderRule> {
        self.view.kind_of(kind)
    }

    fn weighs(&self, begins: bool) -> bool {
        self.view.weighs(begins)
    }

    fn returns(&self, key: &RowKey) {
        self.view.returns(key);
    }

    fn past_deadline(&self) -> bool {
        self.view.past_deadline()
    }

    fn has_time_for(&self, looked: usize) -> bool {
        self.view.has_time_for(looked)
    }

    fn ahead(&self, keys: &[RowKey]) {
        self.view.ahead(keys)
    }
}

/// Effective view combining staged changes (puts and tombstones) from an overlay/batch over the
/// raw base snapshot for document and multi-holder row admission checks without re-entering
/// [`NarrowedView::get`] / [`NarrowedView::scan`].
struct StagedOverBase<'a> {
    staged: &'a dyn StagedView,
    base: &'a Snapshot,
    tables: &'a Tables,
}

impl View for StagedOverBase<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        match self.staged.staged_get(key) {
            Some(StagedEntry::Put(row)) => Some(row),
            Some(StagedEntry::Delete) => None,
            None => self.base.get(key),
        }
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let mut merged: BTreeMap<Vec<u8>, Row> =
            self.base.scan(table, prefix).into_iter().collect();
        for (key, entry) in self.staged.staged_scan(table, prefix) {
            match entry {
                StagedEntry::Put(row) => {
                    merged.insert(key, row);
                }
                StagedEntry::Delete => {
                    merged.remove(&key);
                }
            }
        }
        merged.into_iter().collect()
    }
    fn seq(&self) -> u64 {
        self.base.seq()
    }
    fn kind_of(&self, kind: &Name) -> Option<ReaderRule> {
        self.base
            .kind_of(kind)
            .or_else(|| self.tables.kinds.get(kind).map(|k| k.readers))
    }
}

/// The store an act's view narrows, read under the act's deadline ([`NarrowedView::over_base`]).
struct InTime<'a> {
    store: &'a Snapshot,
    act: &'a NarrowedView,
}

impl View for InTime<'_> {
    fn past_deadline(&self) -> bool {
        self.act.past_deadline()
    }
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.store.get(key)
    }
    fn ahead(&self, keys: &[RowKey]) {
        self.store.ahead(keys)
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.store.scan(table, prefix)
    }
    fn scan_range(
        &self,
        table: &Name,
        from: &[u8],
        to: Option<&[u8]>,
        limit: usize,
    ) -> Vec<(Vec<u8>, Row)> {
        self.store.scan_range(table, from, to, limit)
    }
    fn seq(&self) -> u64 {
        self.store.seq()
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
            served_at: RefCell::default(),
            tables: read.tables.clone(),
            body,
            has_audience: readers.len() > 1,
            readers,
            served: RefCell::default(),
            held_from_helper: std::cell::Cell::new(false),
            made: RefCell::default(),
            writer: None,
            kept_from: None,
            judges_writes,
            packs: Vec::new(),
            own_pack_alone: None,
            summing: RefCell::new(None),
            packed_sum: std::cell::Cell::new(false),
            index_rows_now: RefCell::new(BTreeMap::new()),
            shown_kept: RefCell::new(None),
            documents_given: RefCell::new(BTreeMap::new()),
            document_judgements: RefCell::new(BTreeMap::new()),
            row_judgements: RefCell::default(),
            counted_plain: RefCell::default(),
            document_scans: RefCell::new(BTreeMap::new()),
            run_sight: None,
            inputs: inputs::InputsOnly::default(),
            searched: std::cell::Cell::new(false),
            weighing: std::cell::Cell::new(0),
            weighed: RefCell::default(),
            ends: RefCell::new(None),
            cut: std::cell::Cell::new(false),
            heard_rows: BTreeMap::new(),
            viewer_disclosure: None,
            core_rows_seen_by_every_reader: false,
        }
    }

    /// The act's deadline: from here on a search, a walk or a list of Memory's read through this view stops where it is
    /// once `clock` reads `end`, and answers with what it found by then ([`View::past_deadline`]). Of two ends the sooner
    /// holds. A read of one row by its key, a scan and a range are read whole: a body's own reads and Memory's moves
    /// build writes on them.
    pub fn end_reads_at(&self, clock: StepClock, end: u64) {
        let mut ends = self.ends.borrow_mut();
        let end = ends.as_ref().map_or(end, |(_, set)| end.min(*set));
        *ends = Some((clock, end));
    }

    /// True if a read was cut at the act's deadline: its receipt then says `partial`.
    pub fn reads_were_cut(&self) -> bool {
        self.cut.get()
    }

    /// How many rows a read that would take `most` from the store takes at a time: under a deadline no more than a few,
    /// so that the clock is asked between them.
    fn at_once(&self, most: usize) -> usize {
        match *self.ends.borrow() {
            Some(_) => most.min(ROWS_A_LOOK),
            None => most,
        }
    }

    /// Need ROOM-N3 (Design 12:33 + 14:01): attaches the kept rows of a hearing entry's stretch so
    /// this pack-alone view acts as each row's own writer for that row alone and no other.
    pub fn with_heard_rows(
        mut self,
        heard_rows: BTreeMap<RowKey, crate::types::HeardRow>,
    ) -> NarrowedView {
        self.row_judgements.get_mut().clear();
        self.heard_rows = heard_rows;
        self
    }

    /// Attaches unified [`ViewerDisclosure`] evaluated through `core_scope::disclosure::Clamp`
    /// for live viewer reads under ALL disclosure profiles. OFF (`None`) outside viewer reads.
    ///
    /// `field_admits_with_heard` (`row.readers`) ALWAYS evaluates EVERY reader
    /// (`0..self.readers.len()`). Non-Owner audience readers may be skipped ONLY when a row is
    /// strictly proved Tier B (`row_is_proved_tier_b`) AND `disclosure.clamp_over(&worlds)`
    /// admits `ViewerRead` `Tier::B` with `presence_notice == true`, while STILL evaluating EVERY
    /// holder
    /// (`0..disclosure.holders.len()`) and every proved Owner reader (`is_proved_owner_id`).
    pub fn with_viewer_disclosure(mut self, disclosure: ViewerDisclosure) -> NarrowedView {
        self.row_judgements.get_mut().clear();
        self.viewer_disclosure = Some(Box::new(disclosure));
        self
    }

    /// Need ROOM-N3 (Design 12:33 + 14:01): true when this view would give `key` when `heard` is
    /// handed to a hearing entry's stretch. Does not record `key` as served.
    pub fn gives_heard(&self, key: &RowKey, heard: Option<&crate::types::HeardRow>) -> bool {
        let Some(row) = self.base.borrow().get(key) else {
            return false;
        };
        self.gives_with_heard(key, &row, heard)
    }

    /// The step profile's handle of the call this view was made for, when its snapshot carries one.
    pub(crate) fn steps(&self) -> Option<core_rows::time::StepHandle> {
        self.base.borrow().steps()
    }

    pub(crate) fn note_searched(&self) {
        self.searched.set(true);
    }

    /// True if the body asked Memory's indexes on this view: a word/vector search (`plain_search` or
    /// `search_each`) or a walk of the graph (`graph_walk`).
    pub fn was_searched(&self) -> bool {
        self.searched.get()
    }

    fn kept_scope(&self) -> Option<KeptScope<'_>> {
        let readers = self
            .readers
            .iter()
            .map(|reader| match reader {
                Reader::Everything { reader, .. } => {
                    Some(KeptReader::Everything { reader: *reader })
                }
                Reader::EveryWorld { reader, .. } => {
                    Some(KeptReader::EveryWorld { reader: *reader })
                }
                Reader::Value(value) => Some(KeptReader::Value(KeptSights {
                    reader: value.reader,
                    sights: &value.sights,
                })),
                Reader::Narrowed(_) => None,
            })
            .collect::<Option<_>>()?;
        Some(KeptScope {
            body: &self.body,
            readers,
            kept_from: self.kept_from,
            core_rows_seen_by_every_reader: self.core_rows_seen_by_every_reader,
            packs: &self.packs,
            own_pack_alone: self.is_own_pack_alone(),
        })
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
        self.row_judgements.get_mut().clear();
        self.packs = (0..self.readers.len())
            .map(|at| packs.get(at).copied().unwrap_or(false))
            .collect();
        self
    }

    pub(crate) fn is_pack(&self, at: usize) -> bool {
        self.packs.get(at).copied().unwrap_or(false)
    }

    /// Marks whether every reader in this view is the callee pack's own Grant alone (never a
    /// foreign pack on the call path, and never an audience reader). Without this call,
    /// [`Self::is_own_pack_alone`] fails closed to `self.readers.len() == 1 && self.is_pack(0)`.
    pub fn with_own_pack_alone(mut self, own_pack_alone: bool) -> NarrowedView {
        self.row_judgements.get_mut().clear();
        self.own_pack_alone = Some(own_pack_alone);
        self
    }

    pub(crate) fn is_own_pack_alone(&self) -> bool {
        match self.own_pack_alone {
            Some(explicit) => {
                explicit
                    && !self.readers.is_empty()
                    && (0..self.readers.len()).all(|at| self.is_pack(at))
            }
            None => self.readers.len() == 1 && self.is_pack(0),
        }
    }

    pub fn judging_writes_by(mut self, judges: &[bool]) -> NarrowedView {
        // One flag per holder on the way. Only readers after those are audience.
        self.has_audience = self.readers.len() > judges.len();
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

    /// The view of a CORE verb's act whose body is given (by key or by scan) only the rows that EVERY reader of the act,
    /// the caller and each reader it carries, may be shown by the row's own `readers` served-floor predicate AND at the
    /// row's place, write time and band ([`Self::sees_reading`], the same rules Scope's audience check asks of every row
    /// shown; H-6). A row it does not give is neither served nor
    /// counted, so an act that carries an audience is never refused for a row its body was never handed. The Gate asks
    /// it of a verb whose answer lists rows and only ever loses an entry by a row it is not given (job
    /// engine-seat-upgrade-board-audience, 29 Dec 2026: `scope.read_rooms` read every room of the vault for a frame at
    /// a project). It can NOT widen what any reader is shown.
    pub fn core_rows_seen_by_every_reader(mut self) -> NarrowedView {
        self.row_judgements.get_mut().clear();
        self.document_scans.get_mut().clear();
        self.core_rows_seen_by_every_reader = true;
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
        let sticky = sight.case_sources.clone().unwrap_or_default();
        self.row_judgements.get_mut().clear();
        self.run_sight = Some(Box::new(RunSightState {
            sight,
            case_sources_sticky: RefCell::new(sticky),
            case_sources_cache: RefCell::new(None),
        }));
        self
    }

    /// Attaches what the input-only runs on this act's way were given, beside the run sight of the same cut.
    /// Can only narrow what this view serves; never widens any reader or rule.
    pub fn with_inputs_only(mut self, inputs: inputs::InputsOnly) -> NarrowedView {
        self.row_judgements.get_mut().clear();
        self.inputs = inputs;
        self
    }

    /// Evaluates (and caches per snapshot seq) the active writer-run sealed-case exclusion over
    /// `base`, unioning sticky initial exclusions with every protected case source present on
    /// `base` and accumulating them monotonically across same-act inner commits.
    fn effective_case_exclusion(
        &self,
        base: &Snapshot,
    ) -> Option<Arc<case_sources::EffectiveCaseExclusion>> {
        let state = self.run_sight.as_deref()?;
        state.sight.case_sources.as_ref()?;
        let seq = base.seq();
        if let Some((cached_seq, excl)) = state.case_sources_cache.borrow().as_ref()
            && *cached_seq == seq
        {
            return Some(excl.clone());
        }
        let evaluated = {
            let mut sticky = state.case_sources_sticky.borrow_mut();
            let eff = case_sources::evaluate(&sticky, base);
            match &eff {
                case_sources::EffectiveCaseExclusion::FailClosed { explicit } => {
                    sticky.fail_closed = true;
                    sticky.sticky_excluded.extend(explicit.iter().cloned());
                }
                case_sources::EffectiveCaseExclusion::Excluded(set) => {
                    sticky.sticky_excluded.extend(set.iter().cloned());
                }
            }
            Arc::new(eff)
        };
        *state.case_sources_cache.borrow_mut() = Some((seq, evaluated.clone()));
        Some(evaluated)
    }

    /// True when every standing reader and audience scope of this view admits plain level-0
    /// unheld content at `place` across the full inclusive moment span `[from, to]`.
    pub fn admits_plain_span(&self, place: &Place, from: Moment, to: Moment) -> bool {
        if from > to || !self.inputs.is_empty() || self.viewer_disclosure.is_some() {
            return false;
        }
        // Every sight's floor admits level zero. Require a single window per reader:
        // two separate windows covering the endpoints could hide a gap in between.
        let covers = |reader: &Reader| match reader {
            Reader::Everything { .. } | Reader::EveryWorld { .. } => true,
            Reader::Value(value) => value.sights.iter().any(|s| {
                place.is_inside(&s.place) && s.window.contains(from) && s.window.contains(to)
            }),
            // The summary has no keys to check grant exclusions on related rows.
            Reader::Narrowed(_) => false,
        };
        // `new` appends the audience to `readers` after the caller.
        !self.readers.is_empty()
            && self.readers.iter().all(covers)
            && self.run_sight.as_deref().is_none_or(|state| {
                let sight = &state.sight;
                sight.case_sources.is_none()
                    && sight.admits_place(place)
                    && sight.frozen_readers.iter().all(|r| covers(&r.as_reader()))
            })
    }

    /// True when no run-sight filter is active or the active filter admits `place`.
    pub fn run_sight_admits_place(&self, place: &Place) -> bool {
        self.run_sight
            .as_deref()
            .is_none_or(|state| state.sight.admits_place(place))
    }

    /// True when no run-sight filter is active or the active filter admits `(key, row)`.
    pub fn run_sight_admits_row(&self, key: &RowKey, row: &Row) -> bool {
        self.run_sight_admits_row_as(&self.body, key, row)
    }

    fn run_sight_admits_row_as(&self, body: &BodyOf, key: &RowKey, row: &Row) -> bool {
        self.inputs.admits(key, row)
            && self.run_sight.as_deref().is_none_or(|state| {
                let base = self.base.borrow();
                let excl = self.effective_case_exclusion(&base);
                state
                    .sight
                    .admits_row(&*base, &self.tables, body, key, row, excl.as_deref())
            })
    }

    /// True when no run-sight filter is active or the active filter admits the archived row.
    pub(crate) fn run_sight_admits_archived(&self, key: &RowKey, row: &Row) -> bool {
        self.inputs.admits(key, row)
            && self.run_sight.as_deref().is_none_or(|state| {
                let base = self.base.borrow();
                let excl = self.effective_case_exclusion(&base);
                state.sight.admits_archived(
                    &base,
                    &self.tables,
                    &self.body,
                    key,
                    row,
                    excl.as_deref(),
                )
            })
    }

    /// True when no run-sight filter is active or the active filter admits the archived document.
    pub(crate) fn run_sight_admits_archived_document(&self, entity: EntityId) -> bool {
        self.inputs.names(&core_memory::entity_key(entity))
            && self.run_sight.as_deref().is_none_or(|state| {
                let base = self.base.borrow();
                let excl = self.effective_case_exclusion(&base);
                state.sight.admits_archived_document(
                    &base,
                    &self.tables,
                    &self.body,
                    entity,
                    excl.as_deref(),
                )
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

    pub(crate) fn base_ref(&self) -> std::cell::Ref<'_, Snapshot> {
        self.base.borrow()
    }

    /// Needs BOOK-N2 and EXP-N1: an inner act of THIS act (a verb it called, a port it filled) committed, and the
    /// store as that commit left it is `now`; from here the view reads it, so the body is shown the rows its own inner
    /// act just wrote, through the same narrowing (the readers, the body's kinds, every reader rule). Only the Gate
    /// calls it, right after that commit, while the act holds the Gate: no other commit lands in between.
    /// It can NOT show a row the act's readers may not read, nor a row of a commit that is not this act's own.
    /// The store it read before is kept: a row served from it is judged as it was served, so a row the inner act
    /// changed or deleted since still counts, band and lineage, for what the act already read of it.
    pub fn see_own_inner_commit(&self, now: Snapshot) {
        {
            let current = self.base.borrow();
            let _ = self.effective_case_exclusion(&current);
        }
        let before = std::mem::replace(&mut *self.base.borrow_mut(), now.shown());
        self.earlier.borrow_mut().push(before);
        self.counted_plain.take();
        self.summing.borrow_mut().take();
        self.index_rows_now.borrow_mut().clear();
        self.shown_kept.borrow_mut().take();
        self.documents_given.borrow_mut().clear();
        self.document_judgements.borrow_mut().clear();
        self.row_judgements.borrow_mut().clear();
        self.document_scans.borrow_mut().clear();
        if let Some(state) = self.run_sight.as_deref() {
            state.case_sources_cache.borrow_mut().take();
        }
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
        let mut marks = word_sources::SourceMarks::new(&base, earlier.len());
        if earlier.is_empty() && let Some(readings) = self.counted_plain.take() {
            marks.plain = *readings;
        }
        for s in served.values().chain(again.iter()) {
            word_sources::collect_served_shown(
                &base,
                &earlier,
                &served_at,
                s,
                &mut out,
                &mut proved,
                &mut marks,
            );
        }
        (out.into_values().collect(), proved)
    }

    /// True when `View::get(key)` would give `key`, without recording it as served.
    pub fn admits_key_without_recording(&self, key: &RowKey) -> bool {
        let Some(row) = self.base.borrow().get(key) else {
            return false;
        };
        self.gives(key, &row)
    }

    /// True when [`Self::get_as_pack_if`] would give `key` under `pack`'s reader rules, without
    /// recording it as served or setting `held_from_helper`.
    pub fn admits_key_as_pack_without_recording(&self, pack: &Name, key: &RowKey) -> bool {
        let Some(row) = self.base.borrow().get(key) else {
            return false;
        };
        self.gives_as(&BodyOf::Pack(pack.clone()), key, &row, None)
    }

    /// A Gate helper may use another pack's reader rules, but still serves into *this* view.
    /// A denied request must leave no trace by which the body could tell it from an absent row.
    pub fn get_as_pack_if(
        &self,
        pack: &Name,
        key: &RowKey,
        admits: impl FnOnce(&Row) -> bool,
    ) -> Option<Row> {
        let row = self.base.borrow().get(key)?;
        if !self.gives_as(&BodyOf::Pack(pack.clone()), key, &row, None) || !admits(&row) {
            return None;
        }
        self.record(key, &row);
        if row.readers.is_some() {
            self.held_from_helper.set(true);
        }
        Some(self.handed(key, row))
    }

    /// A nested request can carry read revisions but not a held picture's readers.
    pub fn held_from_helper(&self) -> bool {
        self.held_from_helper.get()
    }

    /// A row a door of this view gives the body from the whole store (an archived row of the pack's own kind) is
    /// recorded as served, its readers field with it (the served floor, D4): the floor sees every row the body was given.
    pub(crate) fn record_given(&self, key: &RowKey, row: &Row) {
        self.record(key, row);
    }

    fn served_row(key: &RowKey, row: &Row) -> ServedRow {
        ServedRow {
            key: key.clone(),
            version: row.version(),
            place: row.place,
            written: row.stamp.when,
            part: None,
            readers: row.readers.clone(),
        }
    }

    fn record(&self, key: &RowKey, row: &Row) {
        // Only held rows contribute to a kept sum. They must be saved even on a repeat.
        let summing = self.summing.borrow().is_some();
        if summing && row.readers.is_none() {
            return;
        }
        self.note_weighed(key);
        let snap_idx = self.earlier.borrow().len();
        if !summing && let Some(was) = self.served.borrow().get(key) {
            // Before the first inner commit every serve is from the same immutable
            // snapshot: the version and its sole served_at index are already known.
            if snap_idx == 0
                || self
                    .served_at
                    .borrow()
                    .get(&(key.clone(), was.version))
                    .is_some_and(|indices| indices.last() == Some(&snap_idx))
            {
                return;
            }
        }
        let served = Self::served_row(key, row);
        if let Some(held) = self.summing.borrow_mut().as_mut() {
            held.push(served.clone());
        }
        self.record_served(served);
    }

    /// Objective 52: a row given while a search, a walk, a count or a sum weighs is weighed, unless the body was handed
    /// it before; one given while none weighs is handed, also when it was weighed before.
    fn note_weighed(&self, key: &RowKey) {
        if self.weighing.get() > 0 || self.summing.borrow().is_some() {
            if !self.served.borrow().contains_key(key) {
                Arc::make_mut(&mut *self.weighed.borrow_mut()).insert(key.clone());
            }
        } else if !self.weighed.borrow().is_empty() {
            Arc::make_mut(&mut *self.weighed.borrow_mut()).remove(key);
        }
    }

    /// The rows this view gave only to be weighed (objective 52): every other row of [`NarrowedView::served`] was
    /// handed to the body whole, a use of it.
    pub fn weighed(&self) -> BTreeSet<RowKey> {
        self.weighed.borrow().as_ref().clone()
    }

    fn record_served(&self, served: ServedRow) {
        let snap_idx = self.earlier.borrow().len();
        let mut served_at = self.served_at.borrow_mut();
        let indices = Arc::make_mut(&mut *served_at)
            .entry((served.key.clone(), served.version))
            .or_default();
        if indices.last() == Some(&snap_idx) {
            return;
        }
        let new_version = indices.is_empty();
        indices.push(snap_idx);
        self.shown_kept.borrow_mut().take();
        if new_version {
            let mut first = self.served.borrow_mut();
            if first.contains_key(&served.key) {
                self.served_again.borrow_mut().push(served);
            } else {
                Arc::make_mut(&mut *first).insert(served.key.clone(), served);
            }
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
        self.gives_with_heard(key, row, None)
    }

    fn heard_row_writer_with<'a>(
        &'a self,
        key: &RowKey,
        row: &Row,
        extra: Option<&'a crate::types::HeardRow>,
    ) -> Option<&'a Reader> {
        if !core_rows::conversation::KEPT_TABLES.contains(&key.table)
            || !(0..self.readers.len()).all(|at| self.is_pack(at))
        {
            return None;
        }
        let heard = extra
            .filter(|h| &h.key == key)
            .or_else(|| self.heard_rows.get(key))?;
        (heard.basis == row.stamp.basis && heard.writer == row.stamp.who)
            .then_some(&heard.writer_reader)
    }

    fn own_pack_or<'a>(&'a self, fallback: &'a Name) -> &'a Name {
        match &self.body {
            BodyOf::Pack(own) => own,
            BodyOf::Core => fallback,
        }
    }

    fn gives_with_heard(
        &self,
        key: &RowKey,
        row: &Row,
        extra: Option<&crate::types::HeardRow>,
    ) -> bool {
        self.gives_as(&self.body, key, row, extra)
    }

    fn has_multiple_judging_holders(&self) -> bool {
        self.judges_writes.iter().filter(|&&j| j).count() > 1
    }

    fn gives_as(
        &self,
        body: &BodyOf,
        key: &RowKey,
        row: &Row,
        extra: Option<&crate::types::HeardRow>,
    ) -> bool {
        let cache = extra.is_none()
            && std::ptr::eq(body, &self.body)
            && self.summing.borrow().is_none();
        if cache && let Some(&given) = self.row_judgements.borrow().get(key) {
            return given;
        }
        let given = self.judge_row(body, key, row, extra);
        if cache {
            self.row_judgements.borrow_mut().insert(key.clone(), given);
        }
        given
    }

    fn judge_row(
        &self,
        body: &BodyOf,
        key: &RowKey,
        row: &Row,
        extra: Option<&crate::types::HeardRow>,
    ) -> bool {
        // Unlike the order this contains a document version, not just a row key.
        // Only the Memory door may disclose it, after proving document admission.
        if key.table == core_memory::index::TABLE_DOC_HEAD {
            return false;
        }
        if !self.run_sight_admits_row_as(body, key, row) {
            return false;
        }
        match body {
            BodyOf::Core => {
                (!self.core_rows_seen_by_every_reader
                    || (self.core_field_admits(key, row)
                        && self.sees_reading(
                            &row.place,
                            row.stamp.when,
                            level_of(&self.base.borrow(), key, row),
                        )
                        && self.core_memory_admits(key, row)))
                    && self.core_narrowed_admits(key, row)
            }
            // The row's own readers field (the served floor, D9's first step) beside every arm below: the narrower holds.
            // Own-job access to held rows belongs only to the act's own pack, never to a borrowed pack's reader rules.
            BodyOf::Pack(pack)
                if !self.field_admits_with_heard(self.own_pack_or(pack), key, row, extra) =>
            {
                false
            }
            BodyOf::Pack(pack) => {
                let own = self.own_pack_or(pack);
                if key.table.is_under(&MEMORY) {
                    // A pack's own Grant on the way of a person's act is asked the holders lists against that caller
                    // (see `packs` and `held_for`): it keeps the caller's name, it skips no term.
                    let tier_b_vd = self.viewer_tier_b_disclosure(key, row);
                    !self.readers.is_empty()
                        && self.readers.iter().enumerate().all(|(at, r)| {
                            if let Some(vd) = tier_b_vd
                                && at >= vd.holders.len()
                                && !vd.is_proved_owner_id(r.id())
                            {
                                return true;
                            }
                            self.memory_admits_with_heard(
                                r,
                                self.held_for(at, own, key, row),
                                key,
                                row,
                                extra,
                            )
                        })
                } else if self.tables.kinds.owner_of(&row.kind) == Some(pack) {
                    // A row of the pack's own plain table. A kind that declares who reads its rows (need G95) is
                    // given only where EVERY reader may read the row by that rule, as Memory judges it; a kind
                    // that declares no rule is given to its pack's body unnarrowed, as before the rule.
                    key.table.is_under(pack)
                        && self.tables.kinds.get(&row.kind).is_some_and(|kind| {
                            if !kind.readers.is_undeclared() {
                                return self.plain_row_admits_own(own, kind, key, row);
                            }
                            let base = self.base.borrow();
                            if matches!(
                                core_memory::word_band::mark_state(&*base, key),
                                core_memory::word_band::MarkState::Redacted
                                    | core_memory::word_band::MarkState::Unproved
                            ) {
                                return false;
                            }
                            let lineage = core_memory::lineage_held(&*base, key);
                            if matches!(lineage, core_memory::Held::Unreadable) {
                                return false;
                            }
                            let has_seal = matches!(
                                &lineage,
                                core_memory::Held::Lineage(lin) if lin.sealed.is_some()
                            );
                            let has_holders = core_memory::holders_of(&*base, key).is_some();
                            let has_kept = core_memory::kept_readers::names_kept(key, &lineage);
                            drop(base);
                            if has_seal || has_holders || has_kept {
                                let synthetic = core_rows::store::KindDecl::new(
                                    kind.name.clone(),
                                    kind.table.clone(),
                                    kind.shape,
                                )
                                .read_by(if has_holders {
                                    ReaderRule::Holders
                                } else {
                                    ReaderRule::AnyoneInThePlace
                                });
                                return self.plain_row_admits(&synthetic, key, row);
                            }
                            true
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

    /// Core Memory reads also use the act's positive-only context. Before
    /// serving content or index entries, enforce each reader's exceptions
    /// here. Leave marks, lineage and holders intact for Memory's own checks.
    fn core_narrowed_admits(&self, key: &RowKey, row: &Row) -> bool {
        if !self.readers.iter().any(Reader::has_narrowed_grants) {
            return true;
        }
        let base = self.base.borrow();
        let t = &key.table;
        if *t == core_memory::shapes::TABLE_DOCUMENT {
            let Some(entity) = core_memory::keys::entity_of_document_row(key, row)
                .or_else(|| core_memory::keys::entity_of_document_key(key))
            else {
                return false;
            };
            return self.readers.iter().all(|reader| match reader {
                Reader::Narrowed(n) => !n.narrowing_blocks_document_in(&*base, entity),
                _ => true,
            });
        }
        if core_memory::shapes::is_content_table(t) {
            return self.readers.iter().all(|reader| match reader {
                Reader::Narrowed(n) => {
                    if self.core_rows_seen_by_every_reader {
                        n.admits_content_row_in(&*base, key, row)
                    } else {
                        !n.narrowing_blocks_content_row_in(&*base, key, row)
                    }
                }
                _ => true,
            });
        }
        if t.is_under(&INDEX_PREFIX) {
            if *t == core_memory::index::TABLE_COUNT
                || *t == core_memory::index::TABLE_VECTOR_NODE
            {
                return true;
            }
            let Some(of) = core_memory::index::entry_of(key, row) else {
                return false;
            };
            if *t == core_memory::index::TABLE_ORDER || *t == core_memory::index::TABLE_ORDER_ROW {
                let Some(about_row) = base.get(&of.row) else {
                    return false;
                };
                drop(base);
                return self.core_narrowed_admits(&of.row, &about_row);
            }
            if !INDEX_TABLES.contains(t) {
                return false;
            }
            return self.readers.iter().all(|reader| match reader {
                Reader::Narrowed(n) => {
                    if self.core_rows_seen_by_every_reader {
                        n.admits_index_entry_in(&*base, &of)
                    } else {
                        !n.narrowing_blocks_index_entry_in(&*base, &of)
                    }
                }
                _ => true,
            });
        }
        if *t == core_replica::TABLE_THIN_INDEX {
            return self.readers.iter().all(|reader| match reader {
                Reader::Narrowed(n) => {
                    if self.core_rows_seen_by_every_reader {
                        n.admits_place_at_in(
                            Some(&*base),
                            &row.place,
                            row.stamp.when,
                            level::PUBLIC,
                        )
                    } else {
                        !n.narrowing_blocks_place_at_in(
                            &*base,
                            &row.place,
                            row.stamp.when,
                            level::PUBLIC,
                        )
                    }
                }
                _ => true,
            });
        }
        if *t == core_scope::TABLE_RELEASE {
            let level = viewer_row_level(&*base, key, row);
            return self.readers.iter().all(|reader| match reader {
                Reader::Narrowed(n) => {
                    if self.core_rows_seen_by_every_reader {
                        n.admits_place_at_in(Some(&*base), &row.place, row.stamp.when, level)
                    } else {
                        !n.narrowing_blocks_place_at_in(&*base, &row.place, row.stamp.when, level)
                    }
                }
                _ => true,
            });
        }
        if !t.is_under(&MEMORY)
            && let Some(kind) = self.tables.kinds.get(&row.kind)
            && (!kind.readers.is_undeclared()
                || self.tables.kinds.owner_of(&row.kind) != Some(&core_pack::CORE))
        {
            let rule = if kind.readers.is_undeclared()
                && core_memory::holders_of(&*base, key).is_some()
            {
                ReaderRule::Holders
            } else {
                kind.readers
            };
            return self.readers.iter().all(|reader| match reader {
                Reader::Narrowed(n) => {
                    if self.core_rows_seen_by_every_reader {
                        n.admits_plain_row_in(&*base, rule, key, row)
                    } else {
                        !n.narrowing_blocks_plain_row_in(&*base, rule, key, row)
                    }
                }
                _ => true,
            });
        }
        true
    }

    /// The row's own readers field (decision D1), for EVERY reader of the act, each with its own value
    /// (`core_memory::readers_field_admits`): true for a row that names none. A pack's own Grant on the way of an act
    /// a person started ([`HeldFor::Caller`]) is judged by every term, those that name people against that caller
    /// (the act's first reader, whose value is `values[0]`), so a held row is given only where its holder or the
    /// Owner started the act.
    /// The row's own `readers` served-floor predicate (H-6) checked across every reader of a
    /// `BodyOf::Core` act with `core_rows_seen_by_every_reader` enabled.
    fn core_field_admits(&self, key: &RowKey, row: &Row) -> bool {
        row.readers.is_none() || {
            let values = self.values_for_row(key, row);
            !values.is_empty()
                && values.iter().all(|value| {
                    core_memory::readers_field_admits(&*self.base.borrow(), value, row)
                })
        }
    }

    /// Full Memory admission guard for `BodyOf::Core` acts with `core_rows_seen_by_every_reader`
    /// (`memory.read_row`, `memory.search`; H-6): ensures `TABLE_DOCUMENT` edits (including
    /// lineage-sealed / vault-only ops), content rows, and per-row index entries honor every
    /// reader in `self.readers`, while leaving non-Memory tables (e.g. `scope.room`), side tables,
    /// and shared index tables to `core_field_admits` + `sees_reading`.
    fn core_memory_admits(&self, key: &RowKey, row: &Row) -> bool {
        let t = &key.table;
        let check_memory = content(t)
            || *t == core_memory::shapes::TABLE_DOCUMENT
            || (t.is_under(&INDEX_PREFIX)
                && INDEX_TABLES.contains(t)
                && *t != core_memory::index::TABLE_COUNT
                && *t != core_memory::index::TABLE_VECTOR_NODE);
        if !check_memory {
            return true;
        }
        !self.readers.is_empty()
            && self.readers.iter().enumerate().all(|(at, reader)| {
                let held = if self.is_pack(at) && at > 0 && !self.is_pack(0) {
                    HeldFor::Caller
                } else {
                    HeldFor::Itself
                };
                self.memory_admits_with_heard(reader, held, key, row, None)
            })
    }

    fn field_admits_with_heard(
        &self,
        pack: &Name,
        key: &RowKey,
        row: &Row,
        extra: Option<&crate::types::HeardRow>,
    ) -> bool {
        row.readers.is_none() || {
            let values = self.values_for_row(key, row);
            if values.is_empty() {
                return false;
            }
            if let Some(writer) = self.heard_row_writer_with(key, row, extra) {
                let writer_scope = writer.value_for_row_in(&*self.base.borrow(), key, row);
                return values.iter().all(|value| {
                    core_memory::readers_field_admits_as(
                        &*self.base.borrow(),
                        value,
                        &writer_scope,
                        row,
                    )
                });
            }
            values
                .iter()
                .enumerate()
                .all(|(at, value)| match self.held_for(at, pack, key, row) {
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
        let alone = self.is_own_pack_alone();
        // Per-row index entries (including `TABLE_ROW`, `TABLE_ORDER`, `TABLE_ORDER_ROW`, etc.)
        // are judged by the target row they name; shared `TABLE_COUNT`/`TABLE_VECTOR_NODE` return `None`.
        let named = if key.table.is_under(&INDEX_PREFIX) && INDEX_TABLES.contains(&key.table) {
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

    /// Resolves `(target_key, target_place, target_when, target_level)` for a side/index row or
    /// falls back to `(None, row.place, row.stamp.when, viewer_row_level(snap, key, row))`.
    fn viewer_tier_b_target(
        snap: &Snapshot,
        key: &RowKey,
        row: &Row,
    ) -> (Option<RowKey>, Place, Moment, u8) {
        let t = &key.table;
        if (*t == core_memory::shapes::TABLE_LINEAGE
            || *t == core_memory::shapes::TABLE_MARK
            || *t == core_memory::shapes::TABLE_ARCHIVED)
            && let Some(about) = core_memory::keys::row_of_side_key(key)
            && let Some(about_row) = snap.get(&about)
        {
            let level = viewer_row_level(snap, &about, &about_row);
            return (Some(about), about_row.place, about_row.stamp.when, level);
        }
        if t.is_under(&INDEX_PREFIX)
            && INDEX_TABLES.contains(t)
            && let Some(of) = core_memory::index::entry_of(key, row)
            && let Some(target_row) = snap.get(&of.row)
        {
            let level = viewer_row_level(snap, &of.row, &target_row);
            return (Some(of.row), target_row.place, target_row.stamp.when, level);
        }
        (
            None,
            row.place,
            row.stamp.when,
            viewer_row_level(snap, key, row),
        )
    }

    /// Returns `Some(vd)` iff unified [`ViewerDisclosure`] is attached, `(key, row)` is strictly
    /// proved Tier B (`row_is_proved_tier_b`), and `vd.clamp_over(&worlds).admits_row(ViewerRead,
    /// Tier::B, ...)` admits with `presence_notice == true` (requiring `OwnerPresentTierB` and a
    /// Gate-proved Owner in `proved_audience`).
    fn viewer_tier_b_disclosure(&self, key: &RowKey, row: &Row) -> Option<&ViewerDisclosure> {
        let vd = self.viewer_disclosure.as_deref()?;
        if vd.profile != core_scope::disclosure::DisclosureProfile::OwnerPresentTierB
            || !vd.has_proved_owner()
        {
            return None;
        }
        if !self.row_is_proved_tier_b(key, row) {
            return None;
        }
        let snap = self.base.borrow();
        let (target_key, target_place, target_when, target_level) =
            Self::viewer_tier_b_target(&snap, key, row);
        let mut worlds = BTreeSet::new();
        worlds.insert(row.place.world);
        worlds.insert(target_place.world);
        add_source_worlds(&*snap, key, &mut worlds);
        if let Some(ref tk) = target_key {
            add_source_worlds(&*snap, tk, &mut worlds);
        }
        let verdict = vd
            .clamp_for_target(
                Some(&*snap),
                &worlds,
                &[(target_place, target_when, target_level)],
            )
            .admits_row(
                core_scope::disclosure::DisclosureSurface::ViewerRead,
                core_scope::disclosure::Tier::B,
                &target_place,
                target_when,
                target_level,
            );
        (verdict.admitted && verdict.presence_notice).then_some(vd)
    }

    /// Strict fail-closed check: returns `true` iff `(key, row)` and every transitive lineage or
    /// source row it depends on is proved non-redacted, valid-band, and strictly `< level::RESTRICTED`.
    fn row_is_proved_tier_b(&self, key: &RowKey, row: &Row) -> bool {
        let snap = self.base.borrow();
        let mut active = BTreeSet::new();
        let mut proved = BTreeSet::new();
        self.row_is_proved_tier_b_in(&snap, key, row, 0, &mut active, &mut proved)
    }

    fn row_is_proved_tier_b_in(
        &self,
        snap: &Snapshot,
        key: &RowKey,
        row: &Row,
        depth: u8,
        active: &mut BTreeSet<RowKey>,
        proved: &mut BTreeSet<RowKey>,
    ) -> bool {
        if proved.contains(key) {
            return true;
        }
        if depth > 16 || !active.insert(key.clone()) {
            return false;
        }
        let ok = self.row_is_proved_tier_b_inner(snap, key, row, depth, active, proved);
        active.remove(key);
        if ok {
            proved.insert(key.clone());
        }
        ok
    }

    fn row_is_proved_tier_b_inner(
        &self,
        snap: &Snapshot,
        key: &RowKey,
        row: &Row,
        depth: u8,
        active: &mut BTreeSet<RowKey>,
        proved: &mut BTreeSet<RowKey>,
    ) -> bool {
        if row.readers.is_some() {
            return false;
        }
        match core_memory::word_band::mark_state(snap, key) {
            core_memory::word_band::MarkState::Redacted
            | core_memory::word_band::MarkState::Unproved => return false,
            core_memory::word_band::MarkState::None
            | core_memory::word_band::MarkState::ManualDelete => {}
        }
        let t = &key.table;
        if *t == core_memory::shapes::TABLE_DOCUMENT {
            return false;
        }
        if content(t) {
            if core_memory::is_held(snap, key) {
                return false;
            }
            let Some(own_band) = core_memory::word_band::strict_content_level(snap, key, row)
            else {
                return false;
            };
            if !core_memory::word_band::is_valid_band(own_band) || own_band >= level::RESTRICTED {
                return false;
            }
            if *t == core_rows::memory::TABLE_ENTITY {
                let Some(entity_id) = Id::from_stored(&key.key).map(EntityId) else {
                    return false;
                };
                for (k, edit_row) in snap.scan(
                    &core_memory::shapes::TABLE_DOCUMENT,
                    &entity_id.0.to_stored(),
                ) {
                    let edit_key = RowKey::new(core_memory::shapes::TABLE_DOCUMENT, k);
                    if edit_row.readers.is_some()
                        || core_memory::word_band::checked_document_entity(&edit_key, &edit_row)
                            != Some(entity_id)
                    {
                        return false;
                    }
                    match core_memory::word_band::mark_state(snap, &edit_key) {
                        core_memory::word_band::MarkState::Redacted
                        | core_memory::word_band::MarkState::Unproved => return false,
                        core_memory::word_band::MarkState::None
                        | core_memory::word_band::MarkState::ManualDelete => {}
                    }
                    if !self.lineage_sources_proved_tier_b(
                        snap,
                        &edit_key,
                        depth + 1,
                        active,
                        proved,
                    ) {
                        return false;
                    }
                }
            }
            return self.lineage_sources_proved_tier_b(snap, key, depth + 1, active, proved);
        }
        if *t == core_memory::shapes::TABLE_LINEAGE
            || *t == core_memory::shapes::TABLE_MARK
            || *t == core_memory::shapes::TABLE_ARCHIVED
        {
            let Some(about) = core_memory::keys::row_of_side_key(key) else {
                return false;
            };
            let Some(about_row) = snap.get(&about) else {
                return false;
            };
            return self.row_is_proved_tier_b_in(
                snap,
                &about,
                &about_row,
                depth + 1,
                active,
                proved,
            );
        }
        if t.is_under(&INDEX_PREFIX) {
            if !INDEX_TABLES.contains(t) {
                return false;
            }
            let Some(of) = core_memory::index::entry_of(key, row) else {
                return false;
            };
            if *t != core_memory::index::TABLE_ORDER
                && *t != core_memory::index::TABLE_ORDER_ROW
                && !of.sources.iter().all(|source| match source {
                    SourceMark::Seen { level, .. } => {
                        core_memory::word_band::is_valid_band(*level) && *level < level::RESTRICTED
                    }
                    SourceMark::Unknown => false,
                })
            {
                return false;
            }
            let Some(target_row) = snap.get(&of.row) else {
                return false;
            };
            return self.row_is_proved_tier_b_in(
                snap,
                &of.row,
                &target_row,
                depth + 1,
                active,
                proved,
            );
        }
        if t.is_under(&MEMORY) {
            return false;
        }
        let Some(kind) = self.tables.kinds.get(&row.kind) else {
            return false;
        };
        if matches!(
            kind.readers,
            ReaderRule::Holders | ReaderRule::SubjectAndOwner
        ) || core_memory::is_held(snap, key)
        {
            return false;
        }
        let own_band = if *t == core_scope::TABLE_RELEASE {
            match row.read::<core_scope::placement::ReleaseRecord>() {
                Some(rec) => rec.target_band,
                None => return false,
            }
        } else {
            match core_memory::word_band::plain_band_of(snap, key, row) {
                core_memory::word_band::PlainBand::Stamped(b) => b,
                core_memory::word_band::PlainBand::Unstamped => level::UNSTAMPED,
                core_memory::word_band::PlainBand::Unproved => return false,
            }
        };
        if !core_memory::word_band::is_valid_band(own_band) || own_band >= level::RESTRICTED {
            return false;
        }
        if matches!(kind.readers, ReaderRule::ReadersOfSources)
            && !matches!(
                core_memory::lineage_held(snap, key),
                core_memory::Held::Lineage(ref lin) if !lin.sources.is_empty()
            )
        {
            return false;
        }
        self.lineage_sources_proved_tier_b(snap, key, depth + 1, active, proved)
    }

    fn lineage_sources_proved_tier_b(
        &self,
        snap: &Snapshot,
        owner_key: &RowKey,
        depth: u8,
        active: &mut BTreeSet<RowKey>,
        proved: &mut BTreeSet<RowKey>,
    ) -> bool {
        if depth > 16 {
            return false;
        }
        match core_memory::lineage_held(snap, owner_key) {
            core_memory::Held::Unreadable => false,
            core_memory::Held::Ground => true,
            core_memory::Held::Lineage(lin) => {
                if lin.sealed.is_some() {
                    return false;
                }
                if !lin.written_from.iter().all(|k| lin.sources.contains_key(k)) {
                    return false;
                }
                if !lin.kept_levels.keys().all(|k| lin.sources.contains_key(k)) {
                    return false;
                }
                for (src_key, mark) in &lin.sources {
                    if src_key == owner_key {
                        return false;
                    }
                    let SourceMark::Seen { level: stored, .. } = mark else {
                        return false;
                    };
                    if !core_memory::word_band::is_valid_band(*stored)
                        || *stored >= level::RESTRICTED
                    {
                        return false;
                    }
                    if let Some(&kept) = lin.kept_levels.get(src_key)
                        && (!core_memory::word_band::is_valid_band(kept)
                            || kept >= level::RESTRICTED)
                    {
                        return false;
                    }
                    match core_memory::word_band::mark_state(snap, src_key) {
                        core_memory::word_band::MarkState::Redacted
                        | core_memory::word_band::MarkState::Unproved => return false,
                        core_memory::word_band::MarkState::None
                        | core_memory::word_band::MarkState::ManualDelete => {}
                    }
                    let Some(src_row) = snap.get(src_key) else {
                        return false;
                    };
                    if !self.row_is_proved_tier_b_in(
                        snap,
                        src_key,
                        &src_row,
                        depth + 1,
                        active,
                        proved,
                    ) {
                        return false;
                    }
                }
                true
            }
        }
    }

    /// Memory's rule for a row of a plain table whose kind declares its readers (`core_memory::plain_row_shown_to`),
    /// called with each reader's own value, never one met into one.
    fn plain_row_admits_own(
        &self,
        pack: &Name,
        kind: &core_rows::store::KindDecl,
        key: &RowKey,
        row: &Row,
    ) -> bool {
        if self.is_own_pack_alone()
            && self.viewer_tier_b_disclosure(key, row).is_none()
            && matches!(self.held_for(0, pack, key, row), HeldFor::OwnJob)
        {
            let values = self.values_for_plain_row(kind.readers, key, row);
            return !values.is_empty()
                && values.iter().all(|value| {
                    core_memory::plain_row_shown_to_acting_for_its_holder(
                        &*self.base.borrow(),
                        kind,
                        key,
                        row,
                        value,
                    )
                });
        }
        self.plain_row_admits(kind, key, row)
    }

    fn plain_row_admits(&self, kind: &core_rows::store::KindDecl, key: &RowKey, row: &Row) -> bool {
        let values = self.values_for_plain_row(kind.readers, key, row);
        if let Some(vd) = self.viewer_tier_b_disclosure(key, row) {
            let mut refs = Vec::with_capacity(values.len());
            let mut packs = Vec::with_capacity(values.len());
            for (at, (reader, value)) in self.readers.iter().zip(&values).enumerate() {
                if at < vd.holders.len() || vd.is_proved_owner_id(reader.id()) {
                    refs.push(value);
                    packs.push(self.is_pack(at));
                }
            }
            return core_memory::plain_row_shown_to_with_packs(
                &*self.base.borrow(),
                kind,
                key,
                row,
                &refs,
                &packs,
            );
        }
        let refs: Vec<&ScopeValue> = values.iter().collect();
        let Some(reading) = core_memory::lineage::admitted_plain_row(
            &*self.base.borrow(),
            kind,
            key,
            row,
            &refs,
            &self.packs,
        ) else {
            return false;
        };
        if let Some(readings) = self.counted_plain.borrow_mut().as_mut()
            && !core_memory::shapes::is_content_table(&key.table)
            && core_memory::keys::row_of_side_key(key).is_none()
            && !key.table.is_under(&INDEX_PREFIX)
        {
            readings.insert(key.clone(), reading);
        }
        true
    }

    /// The erase's word at a key an erase closed, for a row of `pack`'s: told only where EVERY reader of the act could
    /// have been shown the erased row (`core_memory::could_see_erased`, at every moment and band its mark does not
    /// rule out, each reader valued over the world of the place the mark keeps). No reader: the one word.
    pub(crate) fn erase_word_seen(&self, pack: &Name, kind: Option<&Name>, place: &Place) -> bool {
        // The place alone does not say which row it was: under an input-only run the one word stands.
        let base = self.base.borrow();
        self.inputs.is_empty()
            && self
                .run_sight
                .as_deref()
                .is_none_or(|s| s.sight.admits_erase_word(&base, pack, kind, place))
            && erase_word_seen_in(Some(&*base), &self.readers, pack, kind, place)
    }

    /// True when EVERY reader of the act is shown a reading written at `place`, at `at`, in the band `band`: what
    /// `core_memory::put_table_row_in_batch_judged` asks before it hands an older reading of a rewritten source.
    pub(crate) fn sees_reading(&self, place: &Place, at: Moment, band: u8) -> bool {
        let base = self.base.borrow();
        if self
            .run_sight
            .as_deref()
            .is_some_and(|s| !s.sight.admits_reading(&*base, place, at, band))
        {
            return false;
        }
        !self.readers.is_empty()
            && self
                .readers
                .iter()
                .all(|reader| reader.admits_at_in(Some(&*base), place, at, band))
    }

    /// Each reader's own scope value for `(key, row)`'s own placement and band (without lineage
    /// sources), used by `ActMemory::sources_seen`.
    pub(crate) fn values_for_own_row(&self, key: &RowKey, row: &Row) -> Vec<ScopeValue> {
        let base = self.base.borrow();
        self.readers
            .iter()
            .map(|reader| reader.value_for_own_row_in(&*base, key, row))
            .collect()
    }

    /// Each reader's own scope value for the row at `key`, the caller first: what Memory's rules for one row take.
    pub(crate) fn values_for_row(&self, key: &RowKey, row: &Row) -> Vec<ScopeValue> {
        let base = self.base.borrow();
        self.readers
            .iter()
            .map(|reader| reader.value_for_row_in(&*base, key, row))
            .collect()
    }

    fn values_for_plain_row(&self, rule: ReaderRule, key: &RowKey, row: &Row) -> Vec<ScopeValue> {
        let base = self.base.borrow();
        self.readers
            .iter()
            .map(|reader| reader.value_for_plain_row_in(&*base, rule, key, row))
            .collect()
    }

    /// Each reader's own scope value for the document of `entity`, checking entity + every edit +
    /// every lineage source under Grant-level sub-place exclusions.
    pub(crate) fn values_for_document(&self, entity: EntityId) -> Vec<ScopeValue> {
        let base = self.base.borrow();
        self.readers
            .iter()
            .map(|reader| reader.value_for_document_in(&*base, entity))
            .collect()
    }

    /// A row of a document (an old-door edit, a text operation, or the key of one an erase purged) is given where
    /// the reader is given the entity's document whole (`core_memory::read_document_by_one_reader`).
    fn document_admits(&self, reader: &Reader, held: HeldFor, key: &RowKey) -> bool {
        let Some(entity) = core_memory::keys::entity_of_document_key(key) else {
            return false;
        };
        self.document_admits_over_scan(&*self.base.borrow(), reader, held, entity)
    }

    fn document_admits_over_scan(
        &self,
        view: &dyn View,
        reader: &Reader,
        held: HeldFor,
        entity: EntityId,
    ) -> bool {
        let summing = self.summing.borrow().is_some();
        let judged =
            |(who, against, _): &&(Reader, HeldFor, bool)| who == reader && *against == held;
        if !summing
            && let Some((_, _, admits)) = self
                .document_judgements
                .borrow()
                .get(&entity)
                .and_then(|all| all.iter().find(judged))
        {
            return *admits;
        }
        let admits = self.document_admits_in_view(view, reader, held, entity);
        let mut judgements = self.document_judgements.borrow_mut();
        let all = judgements.entry(entity).or_default();
        all.retain(|(who, against, _)| !(who == reader && *against == held));
        all.push((reader.clone(), held, admits));
        admits
    }

    fn document_admits_in_view(
        &self,
        view: &dyn View,
        reader: &Reader,
        held: HeldFor,
        entity: EntityId,
    ) -> bool {
        let scope = reader.value_for_document_in(view, entity);
        match held {
            HeldFor::Itself => {
                core_memory::read_document_by_one_reader(view, &scope, entity).is_some()
            }
            HeldFor::Caller => self
                .readers
                .first()
                .map(|caller| caller.value_for_document_in(view, entity))
                .is_some_and(|caller| {
                    core_memory::read_document_for_its_caller(view, &scope, &caller, entity)
                        .is_some()
                }),
            HeldFor::OwnJob => {
                core_memory::read_document_acting_for_its_holder(view, &scope, entity).is_some()
            }
        }
    }

    fn needs_document_admission_check(&self) -> bool {
        !self.inputs.is_empty()
            || self.run_sight.is_some()
            || self.core_rows_seen_by_every_reader
            || self.readers.iter().any(Reader::has_narrowed_grants)
    }

    fn document_admitted_in(
        &self,
        view: &dyn View,
        raw_base: &Snapshot,
        entity: EntityId,
    ) -> bool {
        let ekey = core_memory::entity_key(entity);
        if view.get(&ekey).is_none() {
            return false;
        }
        let newly_staged = !self.inputs.is_empty() && raw_base.get(&ekey).is_none();
        if !newly_staged && !self.inputs.names(&ekey) {
            return false;
        }
        if let Some(state) = self.run_sight.as_deref() {
            let excl = self.effective_case_exclusion(raw_base);
            if !state
                .sight
                .admits_document(view, &self.tables, &self.body, entity, excl.as_deref())
            {
                return false;
            }
        }
        if self.core_rows_seen_by_every_reader {
            if self.readers.is_empty() {
                return false;
            }
            let Some(erow) = view.get(&ekey) else {
                return false;
            };
            let Some(elevel) = core_memory::shapes::level_of(view, &ekey, &erow) else {
                return false;
            };
            for (k, edit) in view.scan(&core_memory::shapes::TABLE_DOCUMENT, &entity.0.to_stored())
            {
                let edit_key = RowKey::new(core_memory::shapes::TABLE_DOCUMENT, k);
                if edit.readers.is_some() {
                    let values: Vec<ScopeValue> = self
                        .readers
                        .iter()
                        .map(|reader| reader.value_for_row_in(view, &edit_key, &edit))
                        .collect();
                    if !values
                        .iter()
                        .all(|value| core_memory::readers_field_admits(view, value, &edit))
                    {
                        return false;
                    }
                }
                if !self.readers.iter().all(|reader| {
                    reader.admits_at_in(Some(view), &edit.place, edit.stamp.when, elevel)
                }) {
                    return false;
                }
            }
            let every_reader_admits = self.readers.iter().enumerate().all(|(at, reader)| {
                let held = if self.is_pack(at) && at > 0 && !self.is_pack(0) {
                    HeldFor::Caller
                } else {
                    HeldFor::Itself
                };
                self.document_admits_in_view(view, reader, held, entity)
            });
            if !every_reader_admits {
                return false;
            }
        }
        self.readers.iter().all(|r| match r {
            Reader::Narrowed(n) => !n.narrowing_blocks_document_in(view, entity),
            _ => true,
        })
    }

    fn run_sight_admits_row_in(
        &self,
        view: &dyn View,
        raw_base: &Snapshot,
        body: &BodyOf,
        key: &RowKey,
        row: &Row,
    ) -> bool {
        if !self.inputs.is_empty() && key.table.is_under(&MEMORY) {
            let named = core_memory::index::entry_of(key, row).map(|of| of.row);
            let about = core_memory::holders::row_named_by(named.as_ref().unwrap_or(key));
            let newly_staged = raw_base.get(&about).is_none();
            if !newly_staged && !self.inputs.names(&about) {
                return false;
            }
        }
        let Some(state) = self.run_sight.as_deref() else {
            return true;
        };
        let excl = self.effective_case_exclusion(raw_base);
        state
            .sight
            .admits_row(view, &self.tables, body, key, row, excl.as_deref())
    }

    fn sees_reading_in(
        &self,
        view: &dyn View,
        place: &Place,
        at: Moment,
        band: u8,
    ) -> bool {
        if self
            .run_sight
            .as_deref()
            .is_some_and(|s| !s.sight.admits_reading(view, place, at, band))
        {
            return false;
        }
        !self.readers.is_empty()
            && self
                .readers
                .iter()
                .all(|reader| reader.admits_at_in(Some(view), place, at, band))
    }

    fn core_field_admits_in(&self, view: &dyn View, key: &RowKey, row: &Row) -> bool {
        row.readers.is_none() || {
            let values: Vec<ScopeValue> = self
                .readers
                .iter()
                .map(|reader| reader.value_for_row_in(view, key, row))
                .collect();
            !values.is_empty()
                && values
                    .iter()
                    .all(|value| core_memory::readers_field_admits(view, value, row))
        }
    }

    fn core_memory_admits_in(&self, view: &dyn View, key: &RowKey, row: &Row) -> bool {
        let t = &key.table;
        let check_memory = content(t)
            || *t == core_memory::shapes::TABLE_DOCUMENT
            || (t.is_under(&INDEX_PREFIX) && is_filtered_index_table(t));
        if !check_memory {
            return true;
        }
        !self.readers.is_empty()
            && self.readers.iter().enumerate().all(|(at, reader)| {
                let held = if self.is_pack(at) && at > 0 && !self.is_pack(0) {
                    HeldFor::Caller
                } else {
                    HeldFor::Itself
                };
                self.memory_admits_in(view, reader, held, key, row)
            })
    }

    fn core_narrowed_admits_in(&self, view: &dyn View, key: &RowKey, row: &Row) -> bool {
        if !self.readers.iter().any(Reader::has_narrowed_grants) {
            return true;
        }
        let t = &key.table;
        if *t == core_memory::shapes::TABLE_DOCUMENT {
            let Some(entity) = core_memory::keys::entity_of_document_row(key, row)
                .or_else(|| core_memory::keys::entity_of_document_key(key))
            else {
                return false;
            };
            return self.readers.iter().all(|reader| match reader {
                Reader::Narrowed(n) => !n.narrowing_blocks_document_in(view, entity),
                _ => true,
            });
        }
        if core_memory::shapes::is_content_table(t) {
            return self.readers.iter().all(|reader| match reader {
                Reader::Narrowed(n) => {
                    if self.core_rows_seen_by_every_reader {
                        n.admits_content_row_in(view, key, row)
                    } else {
                        !n.narrowing_blocks_content_row_in(view, key, row)
                    }
                }
                _ => true,
            });
        }
        if t.is_under(&INDEX_PREFIX) {
            if *t == core_memory::index::TABLE_COUNT
                || *t == core_memory::index::TABLE_VECTOR_NODE
            {
                return true;
            }
            let Some(of) = core_memory::index::entry_of(key, row) else {
                return false;
            };
            if *t == core_memory::index::TABLE_ORDER || *t == core_memory::index::TABLE_ORDER_ROW {
                let Some(about_row) = view.get(&of.row) else {
                    return false;
                };
                return self.core_narrowed_admits_in(view, &of.row, &about_row);
            }
            if !INDEX_TABLES.contains(t) {
                return false;
            }
            return self.readers.iter().all(|reader| match reader {
                Reader::Narrowed(n) => {
                    if self.core_rows_seen_by_every_reader {
                        n.admits_index_entry_in(view, &of)
                    } else {
                        !n.narrowing_blocks_index_entry_in(view, &of)
                    }
                }
                _ => true,
            });
        }
        if *t == core_replica::TABLE_THIN_INDEX {
            return self.readers.iter().all(|reader| match reader {
                Reader::Narrowed(n) => {
                    if self.core_rows_seen_by_every_reader {
                        n.admits_place_at_in(Some(view), &row.place, row.stamp.when, level::PUBLIC)
                    } else {
                        !n.narrowing_blocks_place_at_in(
                            view,
                            &row.place,
                            row.stamp.when,
                            level::PUBLIC,
                        )
                    }
                }
                _ => true,
            });
        }
        if *t == core_scope::TABLE_RELEASE {
            let level = viewer_row_level(view, key, row);
            return self.readers.iter().all(|reader| match reader {
                Reader::Narrowed(n) => {
                    if self.core_rows_seen_by_every_reader {
                        n.admits_place_at_in(Some(view), &row.place, row.stamp.when, level)
                    } else {
                        !n.narrowing_blocks_place_at_in(view, &row.place, row.stamp.when, level)
                    }
                }
                _ => true,
            });
        }
        if !t.is_under(&MEMORY)
            && let Some(kind) = self.tables.kinds.get(&row.kind)
            && (!kind.readers.is_undeclared()
                || self.tables.kinds.owner_of(&row.kind) != Some(&core_pack::CORE))
        {
            let rule = if kind.readers.is_undeclared()
                && core_memory::holders_of(view, key).is_some()
            {
                ReaderRule::Holders
            } else {
                kind.readers
            };
            return self.readers.iter().all(|reader| match reader {
                Reader::Narrowed(n) => {
                    if self.core_rows_seen_by_every_reader {
                        n.admits_plain_row_in(view, rule, key, row)
                    } else {
                        !n.narrowing_blocks_plain_row_in(view, rule, key, row)
                    }
                }
                _ => true,
            });
        }
        true
    }

    fn held_for_in(
        &self,
        view: &dyn View,
        at: usize,
        pack: &Name,
        key: &RowKey,
        row: &Row,
    ) -> HeldFor {
        if !self.is_pack(at) {
            return HeldFor::Itself;
        }
        if at > 0 && !self.is_pack(0) {
            return HeldFor::Caller;
        }
        let alone = self.is_own_pack_alone();
        let named = if key.table.is_under(&INDEX_PREFIX) && INDEX_TABLES.contains(&key.table) {
            core_memory::index::entry_of(key, row).map(|of| of.row)
        } else {
            None
        };
        let kind = if let Some(named) = named {
            view.get(&named).map(|about| about.kind)
        } else if key.table.is_under(&MEMORY) {
            view.get(&core_memory::holders::row_named_by(key))
                .map(|about| about.kind)
        } else {
            Some(row.kind.clone())
        };
        if alone && kind.is_some_and(|kind| self.tables.kinds.owner_of(&kind) == Some(pack)) {
            HeldFor::OwnJob
        } else {
            HeldFor::Itself
        }
    }

    fn field_admits_in(&self, view: &dyn View, pack: &Name, key: &RowKey, row: &Row) -> bool {
        row.readers.is_none() || {
            let values: Vec<ScopeValue> = self
                .readers
                .iter()
                .map(|reader| reader.value_for_row_in(view, key, row))
                .collect();
            if values.is_empty() {
                return false;
            }
            if let Some(writer) = self.heard_row_writer_with(key, row, None) {
                let writer_scope = writer.value_for_row_in(view, key, row);
                return values.iter().all(|value| {
                    core_memory::readers_field_admits_as(view, value, &writer_scope, row)
                });
            }
            values
                .iter()
                .enumerate()
                .all(|(at, value)| match self.held_for_in(view, at, pack, key, row) {
                    HeldFor::Itself => core_memory::readers_field_admits(view, value, row),
                    HeldFor::Caller => {
                        core_memory::readers_field_admits_as(view, value, &values[0], row)
                    }
                    HeldFor::OwnJob => {
                        core_memory::readers_field_admits_acting_for_its_holder(value, row)
                    }
                })
        }
    }

    fn viewer_tier_b_disclosure_in(
        &self,
        raw_base: &Snapshot,
        key: &RowKey,
        row: &Row,
    ) -> Option<&ViewerDisclosure> {
        let vd = self.viewer_disclosure.as_deref()?;
        if vd.profile != core_scope::disclosure::DisclosureProfile::OwnerPresentTierB
            || !vd.has_proved_owner()
        {
            return None;
        }
        let mut active = BTreeSet::new();
        let mut proved = BTreeSet::new();
        if !self.row_is_proved_tier_b_in(raw_base, key, row, 0, &mut active, &mut proved) {
            return None;
        }
        let (target_key, target_place, target_when, target_level) =
            Self::viewer_tier_b_target(raw_base, key, row);
        let mut worlds = BTreeSet::new();
        worlds.insert(row.place.world);
        worlds.insert(target_place.world);
        add_source_worlds(raw_base, key, &mut worlds);
        if let Some(ref tk) = target_key {
            add_source_worlds(raw_base, tk, &mut worlds);
        }
        let verdict = vd
            .clamp_for_target(
                Some(raw_base),
                &worlds,
                &[(target_place, target_when, target_level)],
            )
            .admits_row(
                core_scope::disclosure::DisclosureSurface::ViewerRead,
                core_scope::disclosure::Tier::B,
                &target_place,
                target_when,
                target_level,
            );
        (verdict.admitted && verdict.presence_notice).then_some(vd)
    }

    fn memory_admits_in(
        &self,
        view: &dyn View,
        reader: &Reader,
        held: HeldFor,
        key: &RowKey,
        row: &Row,
    ) -> bool {
        let t = &key.table;
        if content(t) {
            let scope = reader.value_for_row_in(view, key, row);
            if let Some(writer) = self.heard_row_writer_with(key, row, None) {
                let writer_scope = writer.value_for_row_in(view, key, row);
                return core_memory::read_row_for_its_caller(view, &scope, &writer_scope, key)
                    .is_some();
            }
            return match held {
                HeldFor::Itself => core_memory::read_row_by_one_reader(view, &scope, key).is_some(),
                HeldFor::Caller => self
                    .readers
                    .first()
                    .map(|caller| caller.value_for_row_in(view, key, row))
                    .is_some_and(|caller| {
                        core_memory::read_row_for_its_caller(view, &scope, &caller, key).is_some()
                    }),
                HeldFor::OwnJob => {
                    core_memory::read_row_acting_for_its_holder(view, &scope, key).is_some()
                }
            };
        }
        if *t == core_memory::shapes::TABLE_DOCUMENT {
            return core_memory::keys::entity_of_document_key(key)
                .is_some_and(|entity| self.document_admits_in_view(view, reader, held, entity));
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
            return match view.get(&about) {
                Some(about_row) => self.memory_admits_in(view, reader, held, &about, &about_row),
                None => {
                    *t == core_memory::shapes::TABLE_MARK
                        && about.table == core_memory::shapes::TABLE_DOCUMENT
                        && core_memory::keys::entity_of_document_key(&about).is_some_and(|entity| {
                            self.document_admits_in_view(view, reader, held, entity)
                        })
                }
            };
        }
        if t.is_under(&INDEX_PREFIX) && INDEX_TABLES.contains(t) {
            let Some(of) = core_memory::index::entry_of(key, row) else {
                return false;
            };
            if *t == core_memory::index::TABLE_ORDER || *t == core_memory::index::TABLE_ORDER_ROW {
                return view.get(&of.row).is_some_and(|about_row| {
                    self.memory_admits_in(view, reader, held, &of.row, &about_row)
                });
            }
            let lineage = core_memory::lineage_held(view, &of.row);
            if matches!(lineage, core_memory::Held::Unreadable)
                || core_memory::is_held(view, &of.row)
                || view.get(&of.row).is_some_and(|r| r.readers.is_some())
            {
                return false;
            }
            let names_kept = core_memory::kept_readers::names_kept(&of.row, &lineage);
            let value = reader.value_for_index_entry_in(view, &of);
            let roster_ok = !names_kept
                || match held {
                    HeldFor::Caller => self
                        .readers
                        .first()
                        .map(|caller| caller.value_for_index_entry_in(view, &of))
                        .is_some_and(|caller| {
                            core_memory::kept_readers::roster_admits_row(view, &caller, &of.row)
                        }),
                    _ => core_memory::kept_readers::roster_admits_row(view, &value, &of.row),
                };
            return of.admitted(&value) && roster_ok;
        }
        false
    }

    fn plain_row_admits_in(
        &self,
        view: &dyn View,
        raw_base: &Snapshot,
        kind: &core_rows::store::KindDecl,
        key: &RowKey,
        row: &Row,
    ) -> bool {
        let values: Vec<ScopeValue> = self
            .readers
            .iter()
            .map(|reader| reader.value_for_plain_row_in(view, kind.readers, key, row))
            .collect();
        if let Some(vd) = self.viewer_tier_b_disclosure_in(raw_base, key, row) {
            let mut refs = Vec::with_capacity(values.len());
            let mut packs = Vec::with_capacity(values.len());
            for (at, (reader, value)) in self.readers.iter().zip(&values).enumerate() {
                if at < vd.holders.len() || vd.is_proved_owner_id(reader.id()) {
                    refs.push(value);
                    packs.push(self.is_pack(at));
                }
            }
            return core_memory::plain_row_shown_to_with_packs(view, kind, key, row, &refs, &packs);
        }
        let refs: Vec<&ScopeValue> = values.iter().collect();
        core_memory::lineage::admitted_plain_row(view, kind, key, row, &refs, &self.packs).is_some()
    }

    fn plain_row_admits_own_in(
        &self,
        view: &dyn View,
        raw_base: &Snapshot,
        pack: &Name,
        kind: &core_rows::store::KindDecl,
        key: &RowKey,
        row: &Row,
    ) -> bool {
        if self.is_own_pack_alone()
            && self.viewer_tier_b_disclosure_in(raw_base, key, row).is_none()
            && matches!(self.held_for_in(view, 0, pack, key, row), HeldFor::OwnJob)
        {
            let values: Vec<ScopeValue> = self
                .readers
                .iter()
                .map(|reader| reader.value_for_plain_row_in(view, kind.readers, key, row))
                .collect();
            return !values.is_empty()
                && values.iter().all(|value| {
                    core_memory::plain_row_shown_to_acting_for_its_holder(
                        view, kind, key, row, value,
                    )
                });
        }
        self.plain_row_admits_in(view, raw_base, kind, key, row)
    }

    fn gives_in(&self, view: &dyn View, raw_base: &Snapshot, key: &RowKey, row: &Row) -> bool {
        if key.table == core_memory::index::TABLE_DOC_HEAD {
            return false;
        }
        if !self.run_sight_admits_row_in(view, raw_base, &self.body, key, row) {
            return false;
        }
        match &self.body {
            BodyOf::Core => {
                (!self.core_rows_seen_by_every_reader
                    || (self.core_field_admits_in(view, key, row)
                        && self.sees_reading_in(
                            view,
                            &row.place,
                            row.stamp.when,
                            level_of_in(view, key, row),
                        )
                        && self.core_memory_admits_in(view, key, row)))
                    && self.core_narrowed_admits_in(view, key, row)
            }
            BodyOf::Pack(pack) if !self.field_admits_in(view, self.own_pack_or(pack), key, row) => {
                false
            }
            BodyOf::Pack(pack) => {
                let own = self.own_pack_or(pack);
                if key.table.is_under(&MEMORY) {
                    let tier_b_vd = self.viewer_tier_b_disclosure_in(raw_base, key, row);
                    !self.readers.is_empty()
                        && self.readers.iter().enumerate().all(|(at, r)| {
                            if let Some(vd) = tier_b_vd
                                && at >= vd.holders.len()
                                && !vd.is_proved_owner_id(r.id())
                            {
                                return true;
                            }
                            self.memory_admits_in(
                                view,
                                r,
                                self.held_for_in(view, at, own, key, row),
                                key,
                                row,
                            )
                        })
                } else if self.tables.kinds.owner_of(&row.kind) == Some(pack) {
                    key.table.is_under(pack)
                        && self.tables.kinds.get(&row.kind).is_some_and(|kind| {
                            if !kind.readers.is_undeclared() {
                                return self
                                    .plain_row_admits_own_in(view, raw_base, own, kind, key, row);
                            }
                            if matches!(
                                core_memory::word_band::mark_state(view, key),
                                core_memory::word_band::MarkState::Redacted
                                    | core_memory::word_band::MarkState::Unproved
                            ) {
                                return false;
                            }
                            let lineage = core_memory::lineage_held(view, key);
                            if matches!(lineage, core_memory::Held::Unreadable) {
                                return false;
                            }
                            let has_seal = matches!(
                                &lineage,
                                core_memory::Held::Lineage(lin) if lin.sealed.is_some()
                            );
                            let has_holders = core_memory::holders_of(view, key).is_some();
                            let has_kept = core_memory::kept_readers::names_kept(key, &lineage);
                            if has_seal || has_holders || has_kept {
                                let synthetic = core_rows::store::KindDecl::new(
                                    kind.name.clone(),
                                    kind.table.clone(),
                                    kind.shape,
                                )
                                .read_by(if has_holders {
                                    ReaderRule::Holders
                                } else {
                                    ReaderRule::AnyoneInThePlace
                                });
                                return self
                                    .plain_row_admits_in(view, raw_base, &synthetic, key, row);
                            }
                            true
                        })
                } else {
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
                            shared(&kind.readers)
                                && self.plain_row_admits_in(view, raw_base, kind, key, row)
                        })
                }
            }
        }
    }

    fn callers_value_in(
        &self,
        view: &dyn View,
        raw_base: &Snapshot,
        key: &RowKey,
        row: &Row,
    ) -> Option<ScopeValue> {
        let judges: Vec<ScopeValue> = self
            .readers
            .iter()
            .zip(&self.judges_writes)
            .filter(|(_, judges)| **judges)
            .map(|(reader, _)| reader.value_for_row_in(view, key, row))
            .collect();
        let (caller, others) = judges.split_first()?;
        if !self.run_sight_admits_row_in(view, raw_base, &self.body, key, row) {
            return Some(ScopeValue::nothing(caller.reader, caller.at));
        }
        if !others.is_empty() {
            let mut holders_list = Vec::new();
            if let Some(h) = core_memory::holders_of(view, key) {
                holders_list.push(h);
            } else if self
                .tables
                .kinds
                .get(&row.kind)
                .is_some_and(|k| k.readers == ReaderRule::Holders)
            {
                holders_list.push(core_rows::memory::Holders { named: Vec::new() });
            }
            if let Some((entity, _)) = core_rows::memory::claim_of_key(key) {
                let ekey = core_memory::entity_key(entity);
                if let Some(h) = core_memory::holders_of(view, &ekey) {
                    holders_list.push(h);
                }
            }
            let lineage = core_memory::lineage_held(view, key);
            if matches!(lineage, core_memory::Held::Unreadable) {
                return Some(ScopeValue::nothing(caller.reader, caller.at));
            }
            if let core_memory::Held::Lineage(ref lin) = lineage {
                for src in lin.sources.keys() {
                    if let Some(h) = core_memory::holders_of(view, src) {
                        holders_list.push(h);
                    }
                }
            }
            let names_kept = core_memory::kept_readers::names_kept(key, &lineage);
            let sealed_by_lineage =
                matches!(&lineage, core_memory::Held::Lineage(lin) if lin.sealed.is_some());
            let stamped_sealed = viewer_row_level(view, key, row) == level::SEALED;
            for other in others {
                if !core_memory::readers_field_admits(view, other, row) {
                    return Some(ScopeValue::nothing(caller.reader, caller.at));
                }
                if !holders_list.is_empty()
                    && !core_scope::reader::owner_access(other, &row.place, row.stamp.when)
                    && !holders_list.iter().all(|h| h.names_person(other.reader))
                {
                    return Some(ScopeValue::nothing(caller.reader, caller.at));
                }
                if names_kept && !core_memory::kept_readers::roster_admits_row(view, other, key) {
                    return Some(ScopeValue::nothing(caller.reader, caller.at));
                }
                if sealed_by_lineage
                    && !core_scope::reader::owner_access(other, &row.place, row.stamp.when)
                {
                    return Some(ScopeValue::nothing(caller.reader, caller.at));
                }
                if stamped_sealed
                    && !core_scope::reader::owner_access(other, &row.place, row.stamp.when)
                    && other.reader != row.stamp.who
                {
                    return Some(ScopeValue::nothing(caller.reader, caller.at));
                }
            }
        }
        let combined = if others.is_empty() {
            caller.clone()
        } else {
            core_scope::reader::met_into_one(caller, others)
        };
        let Some(state) = self.run_sight.as_deref() else {
            return Some(combined);
        };
        let frozen: Vec<ScopeValue> = state
            .sight
            .frozen_readers
            .iter()
            .map(|fr| fr.as_reader().value_for_row_in(view, key, row))
            .collect();
        let met = if frozen.is_empty() {
            combined
        } else {
            core_scope::reader::met_into_one(&combined, &frozen)
        };
        let Some(allowed) = &state.sight.places else {
            return Some(met);
        };
        let mut narrowed_sights = Vec::new();
        for sight in met.sights {
            for place in allowed {
                if let Some(inter) = sight.place.stricter(place) {
                    narrowed_sights.push(Sight {
                        place: inter,
                        window: sight.window,
                        floor: sight.floor,
                    });
                }
            }
        }
        Some(ScopeValue {
            sights: narrowed_sights,
            ..met
        })
    }

    /// Evaluates multi-holder read admission strictly read-only against `view` without mutating
    /// `self.served`, `self.served_again`, `self.served_at`, or `self.weighed`.
    fn row_admitted_for_all_holders_in(
        &self,
        view: &dyn View,
        raw_base: &Snapshot,
        key: &RowKey,
    ) -> bool {
        let Some(row) = view.get(key) else {
            return false;
        };
        if !self.gives_in(view, raw_base, key, &row) {
            return false;
        }
        let Some(checked) = self.callers_value_in(view, raw_base, key, &row) else {
            return false;
        };
        !checked.sights.is_empty() && core_memory::read_row(view, &checked, key).is_some()
    }

    fn probe_target_row(key: &RowKey, row: &Row) -> Option<RowKey> {
        core_memory::index::entry_of(key, row)
            .map(|of| of.row)
            .or_else(|| {
                is_keyed_by_row_index(&key.table)
                    .then(|| core_memory::index::decode_row_key(&key.key))
                    .flatten()
            })
    }

    fn shared_index_allows_row(view: &dyn View, target: &RowKey) -> bool {
        let held = core_memory::lineage_held(view, target);
        if matches!(held, core_memory::Held::Unreadable)
            || core_memory::is_held(view, target)
            || view.get(target).is_some_and(|r| r.readers.is_some())
        {
            return false;
        }
        if let core_memory::Held::Lineage(ref lin) = held
            && lin
                .sources
                .keys()
                .any(|src| view.get(src).is_some_and(|r| r.readers.is_some()))
        {
            return false;
        }
        true
    }

    /// Evaluates one candidate search-index row strictly read-only against `view` without mutating
    /// `self.served`, `self.served_again`, `self.served_at`, or `self.weighed`.
    fn probe_admits_in(
        &self,
        view: &dyn View,
        raw_base: &Snapshot,
        key: &RowKey,
        row: &Row,
        cache: &RefCell<HashMap<RowKey, bool>>,
    ) -> bool {
        if !core_rows::store::is_search_index_table(&key.table) {
            return false;
        }
        if key.table == core_memory::index::TABLE_VECTOR_NODE {
            return matches!(self.body, BodyOf::Core) && self.gives_in(view, raw_base, key, row);
        }
        if !is_filtered_index_table(&key.table) {
            return false;
        }
        if !self.gives_in(view, raw_base, key, row) {
            return false;
        }
        let Some(target) = Self::probe_target_row(key, row) else {
            return false;
        };
        if let Some(&ok) = cache.borrow().get(&target) {
            return ok;
        }
        let is_order = key.table == core_memory::index::TABLE_ORDER
            || key.table == core_memory::index::TABLE_ORDER_ROW;
        let ok = self.row_admitted_for_all_holders_in(view, raw_base, &target)
            && (is_order || Self::shared_index_allows_row(view, &target));
        cache.borrow_mut().insert(target, ok);
        ok
    }

    fn probe_search_index_get_in(
        &self,
        staged: Option<&dyn StagedView>,
        key: &RowKey,
    ) -> Option<Row> {
        if !core_rows::store::is_search_index_table(&key.table) {
            return None;
        }
        if key.key.is_empty() && is_keyed_by_row_index(&key.table) {
            return None;
        }
        let base = self.base.borrow();
        let cache = RefCell::new(HashMap::new());
        match staged {
            Some(staged) => {
                let merged = StagedOverBase {
                    staged,
                    base: &base,
                    tables: &self.tables,
                };
                let row = merged.get(key)?;
                self.probe_admits_in(&merged, &base, key, &row, &cache)
                    .then_some(row)
            }
            None => {
                let row = base.get(key)?;
                self.probe_admits_in(&*base, &base, key, &row, &cache)
                    .then_some(row)
            }
        }
    }

    fn emit_probe_batch(
        &self,
        staged: Option<&dyn StagedView>,
        table: &Name,
        rows: Vec<(Vec<u8>, Row)>,
        cache: &RefCell<HashMap<RowKey, bool>>,
        on_row: &mut dyn FnMut(Vec<u8>, Row),
    ) {
        if rows.is_empty() {
            return;
        }
        if *table == core_memory::index::TABLE_VECTOR_NODE {
            let base = self.base.borrow();
            match staged {
                Some(staged) => {
                    let merged = StagedOverBase {
                        staged,
                        base: &base,
                        tables: &self.tables,
                    };
                    for (k, row) in rows {
                        let key = RowKey::new(table.clone(), k);
                        if self.probe_admits_in(&merged, &base, &key, &row, cache) {
                            on_row(key.key, row);
                        }
                    }
                }
                None => {
                    for (k, row) in rows {
                        let key = RowKey::new(table.clone(), k);
                        if self.probe_admits_in(&*base, &base, &key, &row, cache) {
                            on_row(key.key, row);
                        }
                    }
                }
            }
            return;
        }
        let read_by = |(k, row): &(Vec<u8>, Row)| {
            let key = RowKey::new(table.clone(), k.clone());
            let target = Self::probe_target_row(&key, row)?;
            (!cache.borrow().contains_key(&target)).then_some(target)
        };
        read_back(self, HowFar::Whole, 0, in_order(rows), read_by, |(k, row)| {
            let key = RowKey::new(table.clone(), k);
            let base = self.base.borrow();
            let ok = match staged {
                Some(staged) => {
                    let merged = StagedOverBase {
                        staged,
                        base: &base,
                        tables: &self.tables,
                    };
                    self.probe_admits_in(&merged, &base, &key, &row, cache)
                }
                None => self.probe_admits_in(&*base, &base, &key, &row, cache),
            };
            if ok {
                on_row(key.key, row);
                HitRead::Kept
            } else {
                HitRead::Dropped
            }
        });
    }

    fn probe_search_index_scan_in_time_in(
        &self,
        staged: Option<&dyn StagedView>,
        table: &Name,
        prefix: &[u8],
        each: &mut dyn FnMut(Row),
    ) -> bool {
        if !core_rows::store::is_search_index_table(table) {
            return true;
        }
        let staged_map: BTreeMap<Vec<u8>, StagedEntry> = match staged {
            Some(s) => s.staged_scan(table, prefix).into_iter().collect(),
            None => BTreeMap::new(),
        };
        let mut staged_puts = staged_map
            .iter()
            .filter_map(|(k, e)| match e {
                StagedEntry::Put(r) => Some((k.clone(), r.clone())),
                StagedEntry::Delete => None,
            })
            .peekable();
        let cache = RefCell::new(HashMap::new());
        let mut on_row = |_, row: Row| each(row);

        if self.ends.borrow().is_none() {
            let base_rows = self.base.borrow().scan(table, prefix);
            let merged = if staged_map.is_empty() {
                base_rows
            } else {
                let mut out = Vec::with_capacity(base_rows.len() + staged_map.len());
                for (bk, brow) in base_rows {
                    while let Some((sk, _)) = staged_puts.peek() {
                        if sk.as_slice() < bk.as_slice() {
                            out.push(staged_puts.next().unwrap());
                        } else {
                            break;
                        }
                    }
                    if staged_map.contains_key(&bk) {
                        if staged_puts.peek().is_some_and(|(sk, _)| sk == &bk) {
                            out.push(staged_puts.next().unwrap());
                        }
                    } else {
                        out.push((bk, brow));
                    }
                }
                out.extend(staged_puts);
                out
            };
            self.emit_probe_batch(staged, table, merged, &cache, &mut on_row);
            return true;
        }

        let whole = self.scan_pages_in_time(table, prefix, |base_rows| {
            let batch = if staged_map.is_empty() {
                base_rows
            } else {
                let mut out = Vec::with_capacity(base_rows.len());
                for (bk, brow) in base_rows {
                    while let Some((sk, _)) = staged_puts.peek() {
                        if sk.as_slice() < bk.as_slice() {
                            out.push(staged_puts.next().unwrap());
                        } else {
                            break;
                        }
                    }
                    if staged_map.contains_key(&bk) {
                        if staged_puts.peek().is_some_and(|(sk, _)| sk == &bk) {
                            out.push(staged_puts.next().unwrap());
                        }
                    } else {
                        out.push((bk, brow));
                    }
                }
                out
            };
            self.emit_probe_batch(staged, table, batch, &cache, &mut on_row);
        });
        if !whole {
            return false;
        }
        let remaining: Vec<(Vec<u8>, Row)> = staged_puts.collect();
        for chunk in remaining.chunks(ROWS_A_LOOK) {
            if self.past_deadline() {
                return false;
            }
            self.emit_probe_batch(staged, table, chunk.to_vec(), &cache, &mut on_row);
        }
        true
    }

    fn probe_search_index_scan_in(
        &self,
        staged: Option<&dyn StagedView>,
        table: &Name,
        prefix: &[u8],
    ) -> Vec<(Vec<u8>, Row)> {
        if !core_rows::store::is_search_index_table(table) {
            return Vec::new();
        }
        let staged_map: BTreeMap<Vec<u8>, StagedEntry> = match staged {
            Some(s) => s.staged_scan(table, prefix).into_iter().collect(),
            None => BTreeMap::new(),
        };
        let base_rows = self.base.borrow().scan(table, prefix);
        let merged = if staged_map.is_empty() {
            base_rows
        } else {
            let mut staged_puts = staged_map
                .iter()
                .filter_map(|(k, e)| match e {
                    StagedEntry::Put(r) => Some((k.clone(), r.clone())),
                    StagedEntry::Delete => None,
                })
                .peekable();
            let mut out = Vec::with_capacity(base_rows.len() + staged_map.len());
            for (bk, brow) in base_rows {
                while let Some((sk, _)) = staged_puts.peek() {
                    if sk.as_slice() < bk.as_slice() {
                        out.push(staged_puts.next().unwrap());
                    } else {
                        break;
                    }
                }
                if staged_map.contains_key(&bk) {
                    if staged_puts.peek().is_some_and(|(sk, _)| sk == &bk) {
                        out.push(staged_puts.next().unwrap());
                    }
                } else {
                    out.push((bk, brow));
                }
            }
            out.extend(staged_puts);
            out
        };
        let cache = RefCell::new(HashMap::new());
        let mut out = Vec::new();
        let mut on_row = |k: Vec<u8>, row: Row| out.push((k, row));
        self.emit_probe_batch(staged, table, merged, &cache, &mut on_row);
        out
    }

    fn probe_search_index_scan_range_in(
        &self,
        staged: Option<&dyn StagedView>,
        table: &Name,
        from: &[u8],
        to: Option<&[u8]>,
        limit: usize,
    ) -> Vec<(Vec<u8>, Row)> {
        if !core_rows::store::is_search_index_table(table) || limit == 0 {
            return Vec::new();
        }
        let staged_map: BTreeMap<Vec<u8>, StagedEntry> = match staged {
            Some(s) => {
                let shared = match to {
                    Some(hi) => from.iter().zip(hi).take_while(|(a, b)| a == b).count(),
                    None => 0,
                };
                s.staged_scan(table, &from[..shared])
                    .into_iter()
                    .filter(|(k, _)| {
                        k.as_slice() >= from && to.is_none_or(|hi| k.as_slice() < hi)
                    })
                    .collect()
            }
            None => BTreeMap::new(),
        };
        let mut staged_puts = staged_map
            .iter()
            .filter_map(|(k, e)| match e {
                StagedEntry::Put(r) => Some((k.clone(), r.clone())),
                StagedEntry::Delete => None,
            })
            .peekable();
        let cache = RefCell::new(HashMap::new());
        let mut out = Vec::new();
        let mut cursor = from.to_vec();
        let mut window = limit;
        while out.len() < limit {
            let take = window.min(ROWS_AT_ONCE);
            let rows = self.base.borrow().scan_range(table, &cursor, to, take);
            let Some((last, _)) = rows.last() else {
                break;
            };
            if last < &cursor {
                break;
            }
            cursor.clone_from(last);
            cursor.push(0);
            let ended = rows.len() < take;
            let batch = if staged_map.is_empty() {
                rows
            } else {
                let mut merged = Vec::with_capacity(rows.len());
                for (bk, brow) in rows {
                    while let Some((sk, _)) = staged_puts.peek() {
                        if sk.as_slice() < bk.as_slice() {
                            merged.push(staged_puts.next().unwrap());
                        } else {
                            break;
                        }
                    }
                    if staged_map.contains_key(&bk) {
                        if staged_puts.peek().is_some_and(|(sk, _)| sk == &bk) {
                            merged.push(staged_puts.next().unwrap());
                        }
                    } else {
                        merged.push((bk, brow));
                    }
                }
                merged
            };
            let mut on_row = |k: Vec<u8>, row: Row| {
                if out.len() < limit {
                    out.push((k, row));
                }
            };
            self.emit_probe_batch(staged, table, batch, &cache, &mut on_row);
            if ended || (out.len() < limit && to.is_some_and(|hi| cursor.as_slice() >= hi)) {
                break;
            }
            window = window.saturating_mul(2);
        }
        if out.len() < limit {
            let remaining: Vec<(Vec<u8>, Row)> = staged_puts.collect();
            let mut on_row = |k: Vec<u8>, row: Row| {
                if out.len() < limit {
                    out.push((k, row));
                }
            };
            self.emit_probe_batch(staged, table, remaining, &cache, &mut on_row);
        }
        out.truncate(limit);
        out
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
    fn memory_admits_with_heard(
        &self,
        reader: &Reader,
        held: HeldFor,
        key: &RowKey,
        row: &Row,
        extra: Option<&crate::types::HeardRow>,
    ) -> bool {
        let t = &key.table;
        if content(t) {
            let base = self.base.borrow();
            let scope = reader.value_for_row_in(&*base, key, row);
            if let Some(writer) = self.heard_row_writer_with(key, row, extra) {
                let writer_scope = writer.value_for_row_in(&*base, key, row);
                return core_memory::read_row_for_its_caller(&*base, &scope, &writer_scope, key)
                    .is_some();
            }
            // Each reader is judged alone, with that reader's own value: so the writer of a sealed row opens it. A
            // pack's Grant on a person's way is asked the holders term against that caller, never skipped.
            return match held {
                HeldFor::Itself => {
                    core_memory::read_row_by_one_reader(&*base, &scope, key).is_some()
                }
                HeldFor::Caller => self
                    .readers
                    .first()
                    .map(|caller| caller.value_for_row_in(&*base, key, row))
                    .is_some_and(|caller| {
                        core_memory::read_row_for_its_caller(&*base, &scope, &caller, key).is_some()
                    }),
                HeldFor::OwnJob => {
                    core_memory::read_row_acting_for_its_holder(&*base, &scope, key).is_some()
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
                Some(about_row) => {
                    self.memory_admits_with_heard(reader, held, &about, &about_row, extra)
                }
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
                    self.memory_admits_with_heard(reader, held, &of.row, &about_row, extra)
                });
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
            let base = self.base.borrow();
            let value = reader.value_for_index_entry_in(&*base, &of);
            let roster_ok = !now.names_kept
                || match held {
                    HeldFor::Caller => self
                        .readers
                        .first()
                        .map(|caller| caller.value_for_index_entry_in(&*base, &of))
                        .is_some_and(|caller| {
                            core_memory::kept_readers::roster_admits_row(&*base, &caller, &of.row)
                        }),
                    _ => core_memory::kept_readers::roster_admits_row(&*base, &value, &of.row),
                };
            return of.admitted(&value) && roster_ok;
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
        if !summing && let Some(given) = self.documents_given.borrow().get(&entity) {
            return *given;
        }
        let now = given();
        self.documents_given.borrow_mut().insert(entity, now);
        now
    }

    /// Ignore bands, windows and sources here: one sight covering the place is necessary,
    /// not sufficient. A partially visible ground still needs the full document scan.
    pub(crate) fn possible_word_ground(&self, place: &Place) -> bool {
        let base = self.base.borrow();
        self.readers
            .iter()
            .all(|reader| reader.admits_place_any_time_in(Some(&*base), place))
    }

    /// Like a word walk, a count uses the snapshot's sums only for facets seen whole.
    /// There is no separate caller scope here: individual entries must pass the view.
    pub(crate) fn word_corpus_stats(
        &self,
        tables: &[Name],
        inside: &[Place],
        terms: &[String],
    ) -> Option<WordCorpusStats> {
        let base = self.whole();
        let possible = |place: &Place| self.possible_word_ground(place);
        let whole = |facet: &core_rows::words::Facet| self.whole_word_facet(&base, facet);
        let stats = |view: &dyn View| {
            core_memory::index::word_corpus_stats(
                &base, view, tables, inside, terms, None, &possible, &whole,
            )
        };
        match &self.body {
            BodyOf::Pack(_) => {
                self.weighs(true);
                self.packed_sum.set(true);
                let answer = stats(self);
                self.packed_sum.set(false);
                self.weighs(false);
                answer
            }
            BodyOf::Core => {
                let multi_judge = self.has_multiple_judging_holders();
                let mut guard = AllHoldersWordView::new(&base, self, multi_judge);
                guard.without_scope = true;
                stats(&guard)
            }
        }
    }

    /// The search by words of this view, over the counts its snapshot keeps ([`core_memory::index::walk_words`]): for a
    /// pack's body narrowed to the act's readers; for a core body, whose reads are its own to judge, by the `scope` it
    /// names, and when `core_rows_seen_by_every_reader` is set or any reader carries narrowed grants, narrowed on
    /// word-index grounds and facets to every reader as well as `scope`. `None` for a pack's body that names one,
    /// and where the snapshot keeps no counts.
    fn search_words(
        &self,
        query: &core_rows::memory::Query,
        scope: Option<&ScopeValue>,
        each: &mut dyn FnMut(core_rows::memory::Hit) -> bool,
    ) -> Option<()> {
        use core_memory::index::{sights_reach, walk_words, whole_sight};
        let base = self.whole();
        match (&self.body, scope) {
            (BodyOf::Pack(_), None) => {
                let possible = |place: &Place| self.possible_word_ground(place);
                let whole = |facet: &_| self.whole_word_facet(&base, facet);
                walk_words(&base, self, query, None, &possible, &whole, each)
            }
            (BodyOf::Core, Some(scope)) => {
                let multi_judge = self.has_multiple_judging_holders()
                    || self
                        .readers
                        .iter()
                        .zip(&self.judges_writes)
                        .any(|(r, &judges)| judges && r.id() != scope.reader);
                if multi_judge {
                    let reach = sights_reach(scope);
                    let all_readers = self.core_rows_seen_by_every_reader
                        || self.readers.iter().any(Reader::has_narrowed_grants);
                    let possible = |place: &Place| {
                        reach(place)
                            && !self.readers.is_empty()
                            && if all_readers {
                                self.possible_word_ground(place)
                            } else {
                                self.possible_word_ground_for_judges(&base, place)
                            }
                    };
                    let whole = |facet: &core_rows::words::Facet| {
                        facet.ground.2 < level::SEALED
                            && whole_sight(scope, facet)
                            && !self.readers.is_empty()
                            && if all_readers {
                                self.whole_word_facet(&base, facet)
                            } else {
                                self.whole_word_facet_for_judges(&base, facet)
                            }
                    };
                    let guard = AllHoldersWordView::new(&base, self, true);
                    walk_words(&base, &guard, query, Some(scope), &possible, &whole, each)
                } else if self.core_rows_seen_by_every_reader
                    || self.readers.iter().any(Reader::has_narrowed_grants)
                {
                    let reach = sights_reach(scope);
                    let possible = |place: &Place| {
                        reach(place)
                            && !self.readers.is_empty()
                            && self.possible_word_ground(place)
                    };
                    let whole = |facet: &core_rows::words::Facet| {
                        (self.readers.len() <= 1 || facet.ground.2 < level::SEALED)
                            && whole_sight(scope, facet)
                            && !self.readers.is_empty()
                            && self.whole_word_facet(&base, facet)
                    };
                    let guard = AllHoldersWordView::new(&base, self, false);
                    walk_words(&base, &guard, query, Some(scope), &possible, &whole, each)
                } else {
                    let whole = |facet: &core_rows::words::Facet| {
                        whole_sight(scope, facet) && self.counts_word_facet(&base, facet)
                    };
                    let guard = AllHoldersWordView::new(&base, self, false);
                    walk_words(
                        &base,
                        &guard,
                        query,
                        Some(scope),
                        &sights_reach(scope),
                        &whole,
                        each,
                    )
                }
            }
            _ => None,
        }
    }

    /// Every reader must have an unbounded sight of the row and each source.
    /// Test each reader separately, just as for an individual index entry.
    pub(crate) fn whole_word_facet(
        &self,
        base: &Snapshot,
        facet: &core_rows::words::Facet,
    ) -> bool {
        let sees = |r: &Reader| r.admits_whole_facet_in(Some(base), facet);
        self.readers.iter().all(sees) && self.counts_word_facet(base, facet)
    }

    fn possible_word_ground_for_judges(&self, base: &Snapshot, place: &Place) -> bool {
        self.readers
            .iter()
            .zip(&self.judges_writes)
            .filter(|(_, judges)| **judges)
            .all(|(reader, _)| reader.admits_place_any_time_in(Some(base), place))
    }

    fn whole_word_facet_for_judges(
        &self,
        base: &Snapshot,
        facet: &core_rows::words::Facet,
    ) -> bool {
        self.readers
            .iter()
            .zip(&self.judges_writes)
            .filter(|(_, judges)| **judges)
            .all(|(reader, _)| reader.admits_whole_facet_in(Some(base), facet))
            && self.counts_word_facet(base, facet)
    }

    /// Whether the documents of `facet` may be counted by its sums, whoever reads: this act's run sight and inputs cut
    /// none of them, and no kind that stands at its place holds its rows (or it always did).
    fn counts_word_facet(&self, base: &Snapshot, facet: &core_rows::words::Facet) -> bool {
        let excl = self.effective_case_exclusion(base);
        if !self.inputs.is_empty()
            || self
                .run_sight
                .as_deref()
                .is_some_and(|s| !s.sight.admits_word_facet(base, facet, excl.as_deref()))
        {
            return false;
        }
        let (table, place, _) = &facet.ground;
        base.word_index().is_some_and(|index| {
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
        if !summing && let Some(now) = self.index_rows_now.borrow().get(row) {
            return *now;
        }
        let now = {
            let base = self.base.borrow();
            let lineage = core_memory::lineage_held(&*base, row);
            let mut now = IndexRowNow {
                reads_now: !matches!(lineage, core_memory::Held::Unreadable)
                    && !core_memory::is_held(&*base, row),
                names_kept: core_memory::kept_readers::names_kept(row, &lineage),
            };
            if now.reads_now && base.get(row).is_some_and(|r| r.readers.is_some()) {
                now.reads_now = false;
            }
            now
        };
        self.index_rows_now.borrow_mut().insert(row.clone(), now);
        now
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
        self.page(table, filter, None, prefix, after, limit)
    }

    /// `MemoryCalls::read_entities_about`: rows of `TABLE_ENTITY` whose `about` names `about` and
    /// that `filter` selects, cut at `limit` (0: no cut). `None` when the base snapshot keeps no
    /// `ENTITY_BY_ABOUT` index. `filter.selects(row)` runs BEFORE visibility judgement and
    /// served-row recording, so an excluded row (such as another place or another kind) is never
    /// judged or recorded, and every returned row passes the exact same `in_kept_bound`, `gives`,
    /// `PresenceState::Shown`, and `level_of` checks as [`Self::read_rows_after`].
    pub(crate) fn read_entities_about(
        &self,
        about: Id,
        filter: &core_rows::memory::Filter,
        limit: usize,
    ) -> Option<Vec<core_rows::memory::Seen>> {
        let cut = if limit == 0 { usize::MAX } else { limit };
        let filed = about.to_stored();
        let end = [filed.as_slice(), &[0]].concat();
        let mut next = Vec::new();
        let mut window = if limit == 0 { usize::MAX } else { limit };
        let mut out: Vec<(RowKey, Row)> = Vec::new();
        let mut looked = 0;
        while out.len() < cut {
            let at_once = self.at_once(window);
            let entries = self.base.borrow().indexed_entries(
                &core_rows::memory::ENTITY_BY_ABOUT,
                (&filed, &next),
                Some(&end),
                at_once,
            )?;
            let Some((_, last, _)) = entries.last() else {
                break;
            };
            let ended = entries.len() < at_once;
            let next_after = [last.as_slice(), &[0]].concat();
            for (_, k, row) in entries {
                if out.len() >= cut {
                    break;
                }
                if !self.has_time_for(looked) {
                    return Some(self.hand_out(out));
                }
                looked += 1;
                if !filter.selects(&row) {
                    continue;
                }
                let key = RowKey::new(core_rows::memory::TABLE_ENTITY, k);
                if self.shows(&key, &row) {
                    out.push((key, row));
                }
            }
            if ended {
                break;
            }
            next = next_after;
            window = window.saturating_mul(2);
        }
        Some(self.hand_out(out))
    }

    /// `MemoryCalls::read_by_clocks`: the rows of a content table `filter` and `by` select, cut at `limit` (0: no
    /// cut), in key order or the rows written last first. As in [`Self::read_rows_after`], a row neither selects is
    /// passed over before it is judged or recorded; and so is every row past the cut.
    pub(crate) fn read_by_clocks(
        &self,
        table: &Name,
        filter: &core_rows::memory::Filter,
        by: &core_rows::memory::ByClocks,
        limit: usize,
    ) -> Vec<core_rows::memory::Seen> {
        if !by.last_written_first {
            return self.page(table, filter, Some(by), b"", None, limit);
        }
        let selects = |row: &Row| filter.selects(row) && by.selects(table, row);
        if !content(table) {
            return Vec::new();
        }
        let cut = if limit == 0 { usize::MAX } else { limit };
        self.hand_out(self.last_written(table, filter, &selects, cut))
    }

    /// The rows of a content table `selects` says yes to and this view shows, the last written first, at most `cut`.
    /// Entities written since a moment inside a place are found by the order Memory keeps of them; any other table is
    /// read to its end, or as far as the act has time. A row past the cut is not judged.
    fn last_written(
        &self,
        table: &Name,
        filter: &core_rows::memory::Filter,
        selects: &dyn Fn(&Row) -> bool,
        cut: usize,
    ) -> Vec<(RowKey, Row)> {
        use core_memory::index;
        let base = self.base.borrow();
        let written = |(_, row): &(RowKey, Row)| std::cmp::Reverse(row.stamp.when);
        let mut rows: Vec<(RowKey, Row)> = Vec::new();
        if let (Some(place), Some(since)) = (filter.inside, filter.written.from)
            && *table == core_rows::memory::TABLE_ENTITY
            && index::order_kept()
        {
            let read = |key: &RowKey| {
                base.get(key)
                    .filter(|row| selects(row) && self.shows(key, row))
            };
            let kinds: BTreeSet<&Name> = filter.kinds.iter().collect();
            let mut facets: Vec<String> = kinds.into_iter().map(index::facet_of_row_kind).collect();
            if facets.is_empty() {
                facets.push(String::new());
            }
            let in_time = InTime { store: &base, act: self };
            for facet in &facets {
                let any = |_: &index::IndexedRow| true;
                let since = Some(since);
                let page = index::newest_rows(
                    &in_time, &place, facet, false, since, None, cut, &any, &read,
                );
                rows.extend(page.0);
            }
            rows.sort_by_key(written);
            rows.truncate(cut);
            return rows;
        }
        let at_once = self.at_once(ROWS_AT_ONCE);
        let mut from = Vec::new();
        while !self.past_deadline() {
            let read = base.scan_range(table, &from, None, at_once);
            let ended = read.len() < at_once;
            if let Some((last, _)) = read.last() {
                from = [last.as_slice(), &[0]].concat();
            }
            let selected = read.into_iter().filter(|(_, row)| selects(row));
            rows.extend(selected.map(|(k, row)| (RowKey::new(table.clone(), k), row)));
            if ended {
                break;
            }
        }
        rows.sort_by_key(written);
        let in_time = rows.into_iter().enumerate();
        let in_time = in_time.take_while(|(looked, _)| self.has_time_for(*looked));
        let shown = in_time.map(|(_, row)| row).filter(|(key, row)| self.shows(key, row));
        shown.take(cut).collect()
    }

    /// The page of [`Self::read_rows_after`], optionally narrowed by clocks as well.
    fn page(
        &self,
        table: &Name,
        filter: &core_rows::memory::Filter,
        by: Option<&core_rows::memory::ByClocks>,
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
        // A single kind's entries are already in row-key order. Use the same cursor and
        // visibility checks, but let the snapshot trace only that kind, even on a miss.
        let indexed = match (prefix, filter.kinds.as_slice()) {
            ([], [kind]) => core_memory::read::by_kind(table).map(|index| {
                let key = kind.as_str().as_bytes();
                (index, key, next_key(key))
            }),
            _ => None,
        };
        let window_from = |cursor: &[u8], size| {
            let base = self.base.borrow();
            if let Some((index, key, end)) = &indexed
                && let Some(rows) = base.indexed_entries(index, (key, cursor), Some(end), size)
            {
                return rows.into_iter().map(|(_, k, row)| (k, row)).collect();
            }
            base.scan_range(table, cursor, to.as_deref(), size)
        };
        let mut window = if limit == 0 { usize::MAX } else { limit };
        let mut out: Vec<(RowKey, Row)> = Vec::new();
        let mut looked = 0;
        while out.len() < cut {
            let at_once = self.at_once(window);
            let rows = window_from(&cursor, at_once);
            let Some(last) = rows.last().map(|(k, _)| k.clone()) else {
                break;
            };
            let ended = rows.len() < at_once || !last.starts_with(prefix);
            for (k, row) in rows {
                if !k.starts_with(prefix) || out.len() >= cut {
                    break;
                }
                if !self.has_time_for(looked) {
                    return self.hand_out(out);
                }
                looked += 1;
                if !filter.selects(&row) || by.is_some_and(|clock| !clock.selects(table, &row)) {
                    continue;
                }
                let key = RowKey::new(table.clone(), k);
                if self.shows(&key, &row) {
                    out.push((key, row));
                }
            }
            if ended {
                break;
            }
            cursor = next_key(&last);
            window = window.saturating_mul(2);
        }
        self.hand_out(out)
    }

    /// True when a read of rows may hand this row of a content table to the body.
    fn shows(&self, key: &RowKey, row: &Row) -> bool {
        if !self.in_kept_bound(&key.table, row) || !self.gives(key, row) {
            return false;
        }
        let base = self.base.borrow();
        core_memory::marks::presence(&*base, key) == Some(core_memory::life::PresenceState::Shown)
            && core_memory::shapes::level_of(&*base, key, row).is_some()
    }

    /// The rows a read hands to the body, each recorded as served.
    fn hand_out(&self, rows: Vec<(RowKey, Row)>) -> Vec<core_rows::memory::Seen> {
        let mut seen = Vec::with_capacity(rows.len());
        for (key, row) in rows {
            self.record(&key, &row);
            let row = self.handed(&key, row);
            seen.push(core_rows::memory::Seen { key, row });
        }
        seen
    }

    /// The rows of `table` read from the base that this view gives, each recorded and handed as a get's is: a scan's
    /// rows and an index's (row m3-go-open-asks-read-by-person) are narrowed alike.
    fn narrowed(&self, table: &Name, rows: Vec<(Vec<u8>, Row)>) -> Vec<(Vec<u8>, Row)> {
        let out = self.given(table, rows);
        for (k, row) in &out {
            self.record(&RowKey::new(table.clone(), k.clone()), row);
        }
        out.into_iter()
            .map(|(k, row)| (k.clone(), self.handed(&RowKey::new(table.clone(), k), row)))
            .collect()
    }

    fn scan_pages_in_time(
        &self,
        table: &Name,
        prefix: &[u8],
        mut page: impl FnMut(Vec<(Vec<u8>, Row)>),
    ) -> bool {
        let (mut from, to) = (prefix.to_vec(), prefix_end(prefix));
        while !self.past_deadline() {
            let rows = self
                .base
                .borrow()
                .scan_range(table, &from, to.as_deref(), ROWS_A_LOOK);
            let ended = rows.len() < ROWS_A_LOOK;
            if let Some((last, _)) = rows.last() {
                from = [last.as_slice(), &[0]].concat();
            }
            page(rows);
            if ended {
                return true;
            }
        }
        false
    }

    /// A walk may use a private edge without handing its posting to any reader. Only the
    /// actual edge gives that link's direction and weight. Memory reads it and the other
    /// endpoint back through this act before either can contribute to a score.
    pub(crate) fn walk_edges(
        &self,
        node: &Id,
        inside: &[Place],
        each: &mut dyn FnMut(&RowKey, Id, bool, f32),
    ) {
        use core_memory::index::{EdgeEntry, TABLE_EDGE};
        self.scan_pages_in_time(&TABLE_EDGE, &node.to_stored(), |rows| {
            for (k, row) in rows {
                let key = RowKey::new(TABLE_EDGE, k);
                let Some(entry) = row.read::<EdgeEntry>() else { continue };
                if self.gives(&key, &row) {
                    self.record(&key, &row);
                    if entry.of.place.is_inside_one_of(inside) {
                        each(&entry.of.row, entry.other, entry.outward, entry.weight);
                    }
                } else if row.readers.is_none()
                    && entry.of.row.table == core_rows::memory::TABLE_EDGE
                    && self.run_sight_admits_row(&key, &row)
                    && let Some(edge) = self.private_edge(&key, &entry.of.row, inside)
                {
                    let outward = edge.from.0 == *node;
                    let other = if outward { edge.to } else { edge.from };
                    each(&entry.of.row, other.0, outward, edge.weight);
                }
            }
        });
    }

    fn private_edge(&self, hint: &RowKey, key: &RowKey, inside: &[Place]) -> Option<EdgeBody> {
        let row = self.base.borrow().get(key)?;
        if row.readers.is_none()
            || !row.place.is_inside_one_of(inside)
            || !self.tables.kinds.get(&row.kind)?.indexed.graph
            || !self.gives(key, &row)
        {
            return None;
        }
        let edge = row.read::<EdgeBody>()?;
        if edge.from == edge.to
            || !edge.weight.is_finite()
            || edge.weight <= 0.0
            || core_memory::edge_key(edge.from, edge.to, &edge.relation) != *key
        {
            return None;
        }
        // The key, not the shared posting's payload, must point back to this exact link.
        let encoded = core_memory::index::encode_row_key(key);
        let (from, to) = (&edge.from.0, &edge.to.0);
        (core_memory::index::edge_key(from, to, true, &encoded) == *hint
            || core_memory::index::edge_key(to, from, false, &encoded) == *hint)
            .then_some(edge)
    }

    /// The rows of `rows`, read from the base, that this view gives. A pack's body is given an index row by the row it
    /// is an entry of, which the judgement reads whole ([`Self::index_row_now`]): those rows are asked for ahead
    /// together, turn by turn, as every reader of a question's bodies asks for them (`core_memory::read::read_back`).
    fn given(&self, table: &Name, rows: Vec<(Vec<u8>, Row)>) -> Vec<(Vec<u8>, Row)> {
        let mut out = Vec::new();
        let read_by = |(k, row): &(Vec<u8>, Row)| self.judged_by(table, k, row);
        read_back(self, HowFar::Whole, 0, in_order(rows), read_by, |(k, row): (Vec<u8>, Row)| {
            let key = RowKey::new(table.clone(), k.clone());
            if !self.in_kept_bound(table, &row) || !self.gives(&key, &row) {
                return HitRead::Dropped;
            }
            out.push((k, row));
            HitRead::Kept
        });
        out
    }

    /// The row the index row of `table` at `k` is an entry of, where judging it for a pack's body reads that row whole
    /// and this act has not read it so yet ([`Self::index_row_now`]).
    fn judged_by(&self, table: &Name, k: &[u8], row: &Row) -> Option<RowKey> {
        let index = table.is_under(&INDEX_PREFIX) && INDEX_TABLES.contains(table);
        if !index {
            return None;
        }
        let core_reads_row =
            matches!(self.body, BodyOf::Core) && self.core_rows_seen_by_every_reader;
        if !matches!(self.body, BodyOf::Pack(_)) && !core_reads_row {
            return None;
        }
        let of = core_memory::index::entry_of(&RowKey::new(table.clone(), k.to_vec()), row)?;
        let judged = self.index_rows_now.borrow().contains_key(&of.row);
        (!judged).then_some(of.row)
    }

    /// The rows admitted, and the number before narrowing, from the same scan.
    /// Only the Memory door may compare the two: a pack never sees the raw count.
    pub(crate) fn document_rows_and_count(&self, entity: EntityId) -> DocumentScan {
        self.document_scan(&core_memory::shapes::TABLE_DOCUMENT, &entity.0.to_stored())
    }

    /// A head substitutes for serving the edits only when no receipt or audience
    /// needs their individual keys. One sight must cover BOTH ends: the union of
    /// two windows can have a hole in the middle.
    pub(crate) fn document_head_admitted(
        &self,
        entity: EntityId,
        head: &core_memory::index::DocumentHeadSummary,
    ) -> bool {
        if self.run_sight.is_some()
            || !self.inputs.is_empty()
            || self.viewer_disclosure.is_some()
            || self.summing.borrow().is_some()
            || self.needs_document_admission_check()
            || !self.document_admitted(entity)
        {
            return false;
        }
        if head.doc_row_count == 0 {
            return head.edited.is_none();
        }
        if self.has_audience
            || head.min_when > head.max_when
            || head.edited.map(|(at, _)| at) != Some(head.max_when)
            || !self
                .base
                .borrow()
                .scan_range(&core_replica::TABLE_VERSION_BESIDE, &[], None, 1)
                .is_empty()
        {
            return false;
        }
        let of = &head.of;
        let worlds = BTreeSet::from([of.place.world]);
        self.readers.iter().all(|reader| {
            reader.value_over(&worlds).sights.iter().any(|s| {
                of.place.is_inside(&s.place)
                    && of.level <= s.floor
                    && s.window.contains(head.min_when)
                    && s.window.contains(head.max_when)
            })
        })
    }

    /// Share the base scan with the whole-document reader rule, which itself
    /// consults the operations for each reader. `given` still judges every row.
    fn scan_for_judgement(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let base = self.base.borrow();
        let (BodyOf::Pack(pack), Some(id)) = (&self.body, Id::from_stored(prefix)) else {
            return base.scan(table, prefix);
        };
        let entity = EntityId(id);
        let once = core_memory::text_ops::scanned_once(&*base, entity);
        let rows = once.scan(table, prefix);
        if let Some((k, row)) = rows.first() {
            let key = RowKey::new(table.clone(), k.clone());
            for (at, reader) in self.readers.iter().enumerate() {
                let held = self.held_for(at, pack, &key, row);
                self.document_admits_over_scan(&once, reader, held, entity);
            }
        }
        rows
    }

    /// [`View::scan`] of one document's rows ([`NarrowedView::document_scans`]): the rows this view gave of `prefix` the
    /// first time, each recorded as served at every scan, as [`NarrowedView::narrowed`] records them. A row of a
    /// document is handed as it stands (`handed` changes only the mark of a purged row).
    fn document_scan(&self, table: &Name, prefix: &[u8]) -> DocumentScan {
        if self.summing.borrow().is_some() {
            let rows = self.base.borrow().scan(table, prefix);
            let total = rows.len();
            let given = self.narrowed(table, rows);
            return (given, total);
        }
        let kept = self.document_scans.borrow().get(prefix).cloned();
        let (given, total) = match kept {
            Some(scan) => scan,
            None => {
                let rows = self.scan_for_judgement(table, prefix);
                let total = rows.len();
                let given = self.given(table, rows);
                // An act that reads many documents (an export, a sweep) keeps the first ones only: what it reads again is
                // a list's own notes, and the rest is read as before.
                let mut scans = self.document_scans.borrow_mut();
                if scans.len() < DOCUMENT_SCANS_KEPT {
                    scans.insert(prefix.to_vec(), (given.clone(), total));
                }
                (given, total)
            }
        };
        for (k, row) in &given {
            self.record(&RowKey::new(table.clone(), k.clone()), row);
        }
        (given, total)
    }

    /// Gives up any sum being computed for [`View::kept`], so later reads are recorded as rows and
    /// the base snapshot stops noting read tables.
    fn abandon_sum(&self) {
        if self.summing.borrow_mut().take().is_some()
            && let Ok(mut base) = self.base.try_borrow_mut()
        {
            base.reads_noted();
        }
    }
}

/// How many documents' rows one act's view keeps for its later scans of them ([`NarrowedView::document_scans`]).
const DOCUMENT_SCANS_KEPT: usize = 1024;

impl View for NarrowedView {
    /// Asked of the clock until it said yes once: that yes cut a read, and every later one is cut with it. A sum that
    /// was being taken is given up on the first cut and on every later look too, so the rows given from then on are
    /// recorded as rows and not as parts of it.
    fn past_deadline(&self) -> bool {
        if !self.cut.get() {
            let ends = self.ends.borrow();
            let past = |(clock, end): &(StepClock, u64)| clock() >= *end;
            if ends.as_ref().is_some_and(past) {
                self.cut.set(true);
            }
        }
        if self.cut.get() {
            self.abandon_sum();
            return true;
        }
        false
    }

    /// Under a deadline the rows are read and narrowed a few at a time, the clock asked before each lot.
    fn scan_in_time(&self, table: &Name, prefix: &[u8], each: &mut dyn FnMut(Row)) -> bool {
        if self.ends.borrow().is_none() {
            self.scan(table, prefix).into_iter().for_each(|(_, row)| each(row));
            return true;
        }
        self.scan_pages_in_time(table, prefix, |rows| {
            for (_, row) in self.narrowed(table, rows) {
                each(row);
            }
        })
    }

    fn find_words(
        &self,
        query: &core_rows::memory::Query,
        scope: Option<&ScopeValue>,
        each: &mut dyn FnMut(core_rows::memory::Hit) -> bool,
    ) -> Option<()> {
        self.search_words(query, scope, each)
    }

    fn weighs(&self, begins: bool) -> bool {
        let now = self.weighing.get();
        self.weighing
            .set(if begins { now.saturating_add(1) } else { now.saturating_sub(1) });
        now > 0
    }

    fn returns(&self, key: &RowKey) {
        if !self.weighed.borrow().is_empty() {
            Arc::make_mut(&mut *self.weighed.borrow_mut()).remove(key);
        }
    }

    /// The store reads ahead what it holds of these rows; what this view gives of them is as each read says.
    fn ahead(&self, keys: &[RowKey]) {
        self.base.borrow().ahead(keys)
    }

    fn get(&self, key: &RowKey) -> Option<Row> {
        let row = self.base.borrow().get(key)?;
        if !self.gives(key, &row) {
            return None;
        }
        self.record(key, &row);
        Some(self.handed(key, row))
    }

    fn get_for_display(&self, key: &RowKey) -> Option<Row> {
        let base = self.base.borrow();
        let row = base.get(key)?;
        if !self.gives(key, &row) {
            return None;
        }
        // Prove this candidate on the current snapshot only. The real served set,
        // including earlier revisions, stays untouched until the row is admitted.
        let mut shown = BTreeMap::new();
        let mut proved = true;
        word_sources::collect_served_shown(
            &base,
            &[],
            &BTreeMap::new(),
            &Self::served_row(key, &row),
            &mut shown,
            &mut proved,
            &mut word_sources::SourceMarks::new(&base, 0),
        );
        if !proved
            || !shown
                .values()
                .all(|s| self.sees_reading(&s.place, s.written, s.level))
        {
            return None;
        }
        self.record(key, &row);
        Some(self.handed(key, row))
    }

    /// The caller's value for the row, met with each other reader that judges a write (`judges_writes`: the people
    /// and machines on the act's way, not a pack's own Grant): a core verb's write lands only where each of them is
    /// shown the row. `met_into_one` keeps the caller's name, so a holder and the writer of a sealed row stay named.
    fn callers_value(&self, key: &RowKey) -> Option<ScopeValue> {
        let base = self.base.borrow();
        let row = base.get(key)?;
        self.callers_value_in(&*base, &base, key, &row)
    }

    fn kind_of(&self, kind: &Name) -> Option<ReaderRule> {
        self.tables.kinds.get(kind).map(|kind| kind.readers)
    }

    fn document_admitted(&self, entity: EntityId) -> bool {
        if !self.needs_document_admission_check() {
            return true;
        }
        let base = self.base.borrow();
        self.document_admitted_in(&*base, &base, entity)
    }

    fn document_admitted_over(&self, staged: &dyn StagedView, entity: EntityId) -> Option<bool> {
        let ekey = core_memory::entity_key(entity);
        if matches!(staged.staged_get(&ekey), Some(StagedEntry::Delete)) {
            return Some(false);
        }
        if !self.needs_document_admission_check() {
            return Some(true);
        }
        let base = self.base.borrow();
        let merged = StagedOverBase {
            staged,
            base: &base,
            tables: &self.tables,
        };
        Some(self.document_admitted_in(&merged, &base, entity))
    }

    fn row_admitted_for_all_holders(&self, key: &RowKey) -> Option<bool> {
        let base = self.base.borrow();
        Some(self.row_admitted_for_all_holders_in(&*base, &base, key))
    }

    fn row_admitted_for_all_holders_over(
        &self,
        staged: &dyn StagedView,
        key: &RowKey,
    ) -> Option<bool> {
        if matches!(staged.staged_get(key), Some(StagedEntry::Delete)) {
            return Some(false);
        }
        let base = self.base.borrow();
        let merged = StagedOverBase {
            staged,
            base: &base,
            tables: &self.tables,
        };
        Some(self.row_admitted_for_all_holders_in(&merged, &base, key))
    }

    fn probe_search_index_get(&self, key: &RowKey) -> Option<Row> {
        self.probe_search_index_get_in(None, key)
    }

    fn probe_search_index_get_over(
        &self,
        staged: &dyn StagedView,
        key: &RowKey,
    ) -> Option<Option<Row>> {
        Some(self.probe_search_index_get_in(Some(staged), key))
    }

    fn probe_search_index_scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.probe_search_index_scan_in(None, table, prefix)
    }

    fn probe_search_index_scan_over(
        &self,
        staged: &dyn StagedView,
        table: &Name,
        prefix: &[u8],
    ) -> Option<Vec<(Vec<u8>, Row)>> {
        Some(self.probe_search_index_scan_in(Some(staged), table, prefix))
    }

    fn probe_search_index_scan_in_time(
        &self,
        table: &Name,
        prefix: &[u8],
        each: &mut dyn FnMut(Row),
    ) -> bool {
        self.probe_search_index_scan_in_time_in(None, table, prefix, each)
    }

    fn probe_search_index_scan_in_time_over(
        &self,
        staged: &dyn StagedView,
        table: &Name,
        prefix: &[u8],
        each: &mut dyn FnMut(Row),
    ) -> Option<bool> {
        Some(self.probe_search_index_scan_in_time_in(Some(staged), table, prefix, each))
    }

    fn probe_search_index_scan_range(
        &self,
        table: &Name,
        from: &[u8],
        to: Option<&[u8]>,
        limit: usize,
    ) -> Vec<(Vec<u8>, Row)> {
        self.probe_search_index_scan_range_in(None, table, from, to, limit)
    }

    fn probe_search_index_scan_range_over(
        &self,
        staged: &dyn StagedView,
        table: &Name,
        from: &[u8],
        to: Option<&[u8]>,
        limit: usize,
    ) -> Option<Vec<(Vec<u8>, Row)>> {
        Some(self.probe_search_index_scan_range_in(Some(staged), table, from, to, limit))
    }

    fn counted(
        &self,
        what: &[u8],
        count: &mut dyn FnMut() -> Result<Vec<u8>, core_base::register::Refusal>,
    ) -> Result<Vec<u8>, core_base::register::Refusal> {
        let BodyOf::Pack(pack) = &self.body else {
            return count();
        };
        if self.weighing.get() == 0
            || self.counted_plain.borrow().is_some()
            || self.run_sight.is_some()
            || !self.inputs.is_empty()
            || !self.heard_rows.is_empty()
            || self.viewer_disclosure.is_some()
            || self.ends.borrow().is_some()
            || self.summing.borrow().is_some()
            || !self.earlier.borrow().is_empty()
            || !self.served.borrow().is_empty()
            || !self.row_judgements.borrow().is_empty()
            || !self.document_judgements.borrow().is_empty()
            || !self.documents_given.borrow().is_empty()
            || !self.document_scans.borrow().is_empty()
            || !self.index_rows_now.borrow().is_empty()
        {
            return count();
        }
        // One slot per pack, not one large proof per possible query. Compare full
        // reader identities and sights, including the packs acting for the caller.
        let slot = [b"gate.count/".as_slice(), pack.as_str().as_bytes()].concat();
        let Some(scope) = self.kept_scope() else {
            return count();
        };
        let query = postcard::to_allocvec(&(
            what,
            scope.kept_from,
            &self.packs,
            scope.own_pack_alone,
            scope.readers,
        ))
            .expect("reader scopes encode");
        if let Some(hit) = self
            .base
            .borrow()
            .kept(&slot)
            .and_then(|value| value.downcast::<KeptCount>().ok())
            .filter(|hit| Arc::ptr_eq(&self.tables, &hit.tables) && query == hit.query)
        {
            *self.served.borrow_mut() = hit.served.clone();
            *self.served_at.borrow_mut() = hit.served_at.clone();
            *self.weighed.borrow_mut() = hit.weighed.clone();
            *self.shown_kept.borrow_mut() = Some(hit.proof.clone());
            return Ok(hit.counts.clone());
        }
        self.base.borrow_mut().note_reads();
        self.counted_plain.replace(Some(Box::default()));
        let result = count();
        // Include the tables read by the proof (notably live marks), even when
        // they were not needed to admit a row. Never save a partial count.
        let proof = result.as_ref().ok().map(|_| self.shown_and_proof());
        self.counted_plain.take();
        let read = self.base.borrow_mut().reads_noted();
        if let (Ok(counts), Some(proof), Some(read)) = (&result, proof, read)
            && !self.cut.get()
            && self.earlier.borrow().is_empty()
            && self.base.borrow().fault().is_none()
            && !self.held_from_helper()
        {
            let kept = KeptCount {
                tables: self.tables.clone(),
                query,
                counts: counts.clone(),
                served: self.served.borrow().clone(),
                served_at: self.served_at.borrow().clone(),
                weighed: self.weighed.borrow().clone(),
                proof,
            };
            self.base.borrow().keep(&slot, &read, Arc::new(kept));
        }
        result
    }

    /// The sum kept under `what` for this view's body and readers, when no table it was read from has changed
    /// (`core_store::Snapshot::kept`). `None`: from here the tables the store is read from are noted, until `keep`
    /// (unless the view is already past its deadline, when no sum is opened).
    fn kept(&self, what: &[u8]) -> Option<Vec<u8>> {
        if self.run_sight.is_some()
            || !self.heard_rows.is_empty()
            || self.viewer_disclosure.is_some()
        {
            return None;
        }
        if self.cut.get() {
            self.abandon_sum();
            return None;
        }
        let kept = self
            .base
            .borrow()
            .kept(&self.kept_scope()?.kept_name(what))
            .and_then(|value| value.downcast::<KeptSum>().ok())
            .filter(|kept| Arc::ptr_eq(&kept.tables, &self.tables))
            .filter(|kept| kept.snapshot.is_none_or(|seq| seq == self.seq()));
        match kept {
            Some(kept) => {
                // The rows of a sum were weighed for it, not handed (objective 52).
                self.weighs(true);
                for served in &kept.held {
                    self.note_weighed(&served.key);
                    self.record_served(served.clone());
                }
                self.weighs(false);
                Some(kept.sum.clone())
            }
            None => {
                if !self.past_deadline() {
                    self.base.borrow_mut().note_reads();
                    *self.summing.borrow_mut() = Some(Vec::new());
                }
                None
            }
        }
    }

    fn keep(&self, what: &[u8], sum: &[u8]) {
        if self.run_sight.is_some()
            || !self.heard_rows.is_empty()
            || self.viewer_disclosure.is_some()
        {
            return;
        }
        let Some(held) = self.summing.borrow_mut().take() else {
            return;
        };
        let Some(read) = self.base.borrow_mut().reads_noted() else {
            return;
        };
        if self.cut.get() {
            return;
        }
        let Some(scope) = self.kept_scope() else {
            return;
        };
        self.base.borrow().keep(
            &scope.kept_name(what),
            &read,
            Arc::new(KeptSum {
                tables: self.tables.clone(),
                snapshot: self.packed_sum.get().then(|| self.seq()),
                sum: sum.to_vec(),
                held,
            }),
        );
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        if *table == core_memory::shapes::TABLE_DOCUMENT && !prefix.is_empty() && self.summing.borrow().is_none() {
            return self.document_scan(table, prefix).0;
        }
        let rows = self.base.borrow().scan(table, prefix);
        // Core walks the full lineage table only to rebuild a reverse lookup when a
        // view cannot forward LINEAGE_BY_SOURCE. Record every row for Sight, but
        // looking for dependents is not a use of every lineage in the vault.
        if *table == core_memory::shapes::TABLE_LINEAGE
            && prefix.is_empty()
            && matches!(self.body, BodyOf::Core)
        {
            self.weighs(true);
            let found = self.narrowed(table, rows);
            self.weighs(false);
            return found;
        }
        self.narrowed(table, rows)
    }

    /// The rows the base's index files under `key`, narrowed as a scan's are; `None` where the base keeps no such
    /// index (row m3-go-open-asks-read-by-person).
    fn indexed(&self, index: &RowIndex, key: &[u8]) -> Option<Vec<(Vec<u8>, Row)>> {
        let rows = self.base.borrow().indexed(index, key)?;
        Some(self.narrowed(&index.table, rows))
    }

    /// The base's entries of `index`, read in windows and narrowed as [`View::scan_range`] narrows its rows (each window
    /// judged before the cut at `limit`, so a withheld row never takes the place of a row the body may see, and the
    /// next window starts just after the last entry read), each row given recorded as served and handed as a scan's.
    fn indexed_entries(
        &self,
        index: &RowIndex,
        from: (&[u8], &[u8]),
        to: Option<&[u8]>,
        limit: usize,
    ) -> Option<Vec<(Vec<u8>, Vec<u8>, Row)>> {
        let table = &index.table;
        let (mut filed, mut at) = (from.0.to_vec(), from.1.to_vec());
        let (mut out, mut window) = (Vec::new(), limit.max(1));
        while out.len() < limit {
            let entries = self.base.borrow().indexed_entries(index, (&filed, &at), to, window)?;
            let ended = entries.len() < window;
            if let Some((last_filed, last_at, _)) = entries.last() {
                filed = last_filed.clone();
                at = [last_at.as_slice(), &[0]].concat();
            }
            // `given` keeps the order of what it is handed and drops what it withholds: each row it gives is matched
            // with its own entry by walking the entries alongside, so a row filed under two keys keeps both.
            let mut filed_keys = entries.iter().map(|(filed, at, _)| (filed.clone(), at.clone())).collect::<Vec<_>>().into_iter();
            let given = self.given(table, entries.into_iter().map(|(_, at, row)| (at, row)).collect());
            for (at, row) in given {
                if let Some((filed, _)) = filed_keys.by_ref().find(|(_, of)| *of == at) {
                    out.push((filed, at, row));
                }
            }
            if ended {
                break;
            }
            window = window.saturating_mul(2);
        }
        out.truncate(limit);
        for (_, k, row) in &out {
            self.record(&RowKey::new(table.clone(), k.clone()), row);
        }
        Some(
            out.into_iter()
                .map(|(filed, k, row)| {
                    let handed = self.handed(&RowKey::new(table.clone(), k.clone()), row);
                    (filed, k, handed)
                })
                .collect(),
        )
    }

    /// The range is read in windows, each narrowed before the cut at `limit`, so a withheld row never
    /// takes the place of a row the body may see. Windows double from `limit` up to
    /// `ROWS_AT_ONCE`, always starting strictly after the last key read (need VIEWS-N5).
    fn scan_range(
        &self,
        table: &Name,
        from: &[u8],
        to: Option<&[u8]>,
        limit: usize,
    ) -> Vec<(Vec<u8>, Row)> {
        let (mut out, mut cursor, mut window) = (Vec::new(), from.to_vec(), limit);
        while out.len() < limit {
            let take = window.min(ROWS_AT_ONCE);
            let rows = self.base.borrow().scan_range(table, &cursor, to, take);
            let Some((last, _)) = rows.last() else { break };
            if last < &cursor {
                break;
            }
            cursor.clone_from(last);
            cursor.push(0);
            let ended = rows.len() < take;
            out.extend(self.given(table, rows));
            if ended {
                break;
            }
            window = window.saturating_mul(2);
        }
        out.into_iter()
            .take(limit)
            .map(|(k, row)| {
                let key = RowKey::new(table.clone(), k);
                self.record(&key, &row);
                let row = self.handed(&key, row);
                (key.key, row)
            })
            .collect()
    }

    fn seq(&self) -> u64 {
        self.base.borrow().seq()
    }

    fn fault(&self) -> Option<core_base::register::Refusal> {
        self.base.borrow().fault()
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

fn add_source_worlds(base: &dyn View, key: &RowKey, into: &mut BTreeSet<Id>) {
    if let Some(lineage) = core_memory::lineage_of(base, key) {
        for mark in lineage.sources.values() {
            if let SourceMark::Seen { place, .. } = mark {
                into.insert(place.world);
            }
        }
    }
}

/// Overlay view projecting a single standing version (either live at `row_key` or beside at
/// `storage_key`) as if it stood at `row_key` with its own lineage and holders list, and without
/// any delete mark at `row_key` hiding it (an erase mark still denies).
struct VersionOverlay<'a> {
    base: &'a dyn View,
    row_key: &'a RowKey,
    version_row: &'a Row,
    row_lineage: RowKey,
    src_lineage: RowKey,
    row_holders: RowKey,
    src_holders: RowKey,
    row_mark: RowKey,
}

impl<'a> VersionOverlay<'a> {
    fn of(
        base: &'a dyn View,
        row_key: &'a RowKey,
        storage_key: &RowKey,
        version_row: &'a Row,
    ) -> VersionOverlay<'a> {
        VersionOverlay {
            base,
            row_key,
            version_row,
            row_lineage: core_memory::lineage_key(row_key),
            src_lineage: core_memory::lineage_key(storage_key),
            row_holders: core_memory::holders_key(row_key),
            src_holders: core_memory::holders_key(storage_key),
            row_mark: core_memory::mark_key_of(row_key),
        }
    }

    /// Each reader's own value over the worlds this version speaks of: a row of a document speaks of its whole document's.
    fn values(&self, tables: &Tables, readers: &[Reader]) -> Vec<ScopeValue> {
        let mut extra_worlds = BTreeSet::from([self.version_row.place.world]);
        add_source_worlds(self, self.row_key, &mut extra_worlds);
        if let Some((entity, _)) = core_rows::memory::claim_of_key(self.row_key)
            && let Some(erow) = self.get(&core_memory::entity_key(entity))
        {
            extra_worlds.insert(erow.place.world);
        }
        let doc_entity = core_memory::keys::entity_of_document_row(self.row_key, self.version_row)
            .or_else(|| core_memory::entity_of_document_key(self.row_key));
        if let Some(entity) = doc_entity {
            extra_worlds.extend(run_sight::worlds_of_document(self, true, entity));
        }
        let plain_rule = (!self.row_key.table.is_under(&MEMORY)).then(|| {
            let rule = tables
                .kinds
                .get(&self.version_row.kind)
                .map(|k| k.readers)
                .or_else(|| self.kind_of(&self.version_row.kind))
                .unwrap_or(ReaderRule::Undeclared);
            if rule.is_undeclared() && core_memory::holders_of(self, self.row_key).is_some() {
                ReaderRule::Holders
            } else {
                rule
            }
        });
        let empty_worlds = BTreeSet::new();
        readers
            .iter()
            .map(|reader| {
                if let Reader::Narrowed(n) = reader {
                    return match doc_entity {
                        Some(entity) => n.value_for_document_in(self, entity),
                        None => match plain_rule {
                            Some(rule) => n.value_for_plain_row_in(
                                self,
                                rule,
                                self.row_key,
                                self.version_row,
                            ),
                            None => n.value_for_row_in(self, self.row_key, self.version_row),
                        },
                    };
                }
                let worlds = if reader.over_every_world() {
                    &extra_worlds
                } else {
                    &empty_worlds
                };
                reader.value_over(worlds)
            })
            .collect()
    }
}

impl View for VersionOverlay<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        if key == self.row_key {
            return Some(self.version_row.clone());
        }
        if key == &self.row_lineage {
            return self.base.get(&self.src_lineage);
        }
        if key == &self.row_holders {
            return self.base.get(&self.src_holders);
        }
        if key == &self.row_mark {
            return self.base.get(key).filter(|r| {
                !matches!(
                    r.read::<core_memory::Mark>(),
                    Some(core_memory::Mark::Deleted { .. })
                )
            });
        }
        self.base.get(key)
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let mut rows = self.base.scan(table, prefix);
        if *table == self.row_key.table && self.row_key.key.starts_with(prefix) {
            let version = (self.row_key.key.clone(), self.version_row.clone());
            match rows.binary_search_by(|(key, _)| key.cmp(&self.row_key.key)) {
                Ok(at) => rows[at] = version,
                Err(at) => rows.insert(at, version),
            }
        }
        rows
    }

    fn seq(&self) -> u64 {
        self.base.seq()
    }

    fn kind_of(&self, kind: &Name) -> Option<ReaderRule> {
        self.base.kind_of(kind)
    }
}

/// True when EVERY reader in `readers` may read `version_row` (belonging to `row_key`, stored
/// either live at `storage_key == row_key` or in `replica.version_beside` at `storage_key`),
/// respecting place, window, band, readers field, holders list, and lineage (including seals).
/// A version of a row of a document is read where the document is given whole with that version at
/// the row's key, as the row itself is.
///
/// `judged_place`: when `Some(place)`, admits a plain table whose `ReaderRule` is `Undeclared`
/// (or whose kind is unknown on this machine) at places inside `place` (used when the caller
/// already passed the verb's own power at that place), while still enforcing `row.readers`, any
/// holders list, and any lineage seal.
pub fn version_readable_by(
    snapshot: &dyn View,
    tables: &Tables,
    readers: &[Reader],
    row_key: &RowKey,
    storage_key: &RowKey,
    version_row: &Row,
    judged_place: Option<Place>,
) -> bool {
    if readers.is_empty() {
        return false;
    }
    let overlay = VersionOverlay::of(snapshot, row_key, storage_key, version_row);
    let values = overlay.values(tables, readers);

    if version_row.readers.is_some()
        && !values
            .iter()
            .all(|v| core_memory::readers_field_admits(&overlay, v, version_row))
    {
        return false;
    }
    if core_memory::shapes::is_content_table(&row_key.table) {
        let document = core_memory::keys::entity_of_document_row(row_key, version_row);
        return values.iter().all(|v| match document {
            Some(entity) => core_memory::document_given_to_one_reader(&overlay, v, entity),
            None => core_memory::read_row_by_one_reader(&overlay, v, row_key).is_some(),
        });
    }
    if let Some(kind) = tables.kinds.get(&version_row.kind)
        && !kind.readers.is_undeclared()
    {
        let refs: Vec<&ScopeValue> = values.iter().collect();
        let packs = vec![false; values.len()];
        return core_memory::plain_row_shown_to_with_packs(
            &overlay,
            kind,
            row_key,
            version_row,
            &refs,
            &packs,
        );
    }
    // Plain table with undeclared reader rule (or kind unknown on this machine):
    // fail closed on redacted/unproved marks, unreadable or sealed lineage, kept-reader roster,
    // any holders list, and check reader scope against the row's actual band (never hardcoding PUBLIC).
    if matches!(
        core_memory::word_band::mark_state(&overlay, row_key),
        core_memory::word_band::MarkState::Redacted
            | core_memory::word_band::MarkState::Unproved
    ) {
        return false;
    }
    let lineage = core_memory::lineage_held(&overlay, row_key);
    match &lineage {
        core_memory::Held::Unreadable => return false,
        core_memory::Held::Lineage(lin) if lin.sealed.is_some() => return false,
        _ => {}
    }
    if core_memory::kept_readers::names_kept(row_key, &lineage)
        && !values
            .iter()
            .all(|v| core_memory::kept_readers::roster_admits_row(&overlay, v, row_key))
    {
        return false;
    }
    if core_memory::holders_of(&overlay, row_key).is_some() {
        let refs: Vec<&ScopeValue> = values.iter().collect();
        let packs = vec![false; values.len()];
        let synthetic = core_rows::store::KindDecl::new(
            version_row.kind.clone(),
            row_key.table.clone(),
            core_rows::store::Shape::Table,
        )
        .read_by(core_rows::store::ReaderRule::Holders);
        if !core_memory::plain_row_shown_to_with_packs(
            &overlay,
            &synthetic,
            row_key,
            version_row,
            &refs,
            &packs,
        ) {
            return false;
        }
    }
    let band = match core_memory::word_band::plain_band_of(&overlay, row_key, version_row) {
        core_memory::word_band::PlainBand::Stamped(b)
            if core_memory::word_band::is_valid_band(b) =>
        {
            b
        }
        core_memory::word_band::PlainBand::Unstamped => level::UNSTAMPED,
        _ => return false,
    };
    if band == level::SEALED {
        return values.iter().all(|v| {
            core_scope::reader::owner_access(v, &version_row.place, version_row.stamp.when)
        });
    }
    if judged_place.is_some_and(|p| version_row.place.is_inside(&p)) {
        return true;
    }
    values.iter().all(|v| {
        core_scope::ScopeValueRules::admits(
            v,
            &version_row.place,
            version_row.stamp.when,
            band,
        )
    })
}

/// The words of one standing version (`storage_key` and `version_row` as [`version_readable_by`] takes them) of a row
/// whose kind is an entity with a text document: the text that version was put with. Given only where EVERY reader is
/// given that version and the document whole. `None` for any other kind (one this machine does not know too), for a
/// version that names no text, and where that text is not all here.
pub fn version_text(
    snapshot: &dyn View,
    tables: &Tables,
    readers: &[Reader],
    row_key: &RowKey,
    storage_key: &RowKey,
    version_row: &Row,
) -> Option<String> {
    let kind = tables.kinds.get(&version_row.kind)?;
    let core_rows::store::Shape::Entity { document } = kind.shape else {
        return None;
    };
    if document != Some(core_rows::store::DocumentForm::Text) {
        return None;
    }
    let entity = EntityId(Id::from_stored(&row_key.key)?);
    let overlay = VersionOverlay::of(snapshot, row_key, storage_key, version_row);
    let values: Vec<ScopeValue> = readers
        .iter()
        .map(|reader| reader.value_for_document_in(&overlay, entity))
        .collect();
    core_memory::read_named_text_by_each_reader(&overlay, &values, entity)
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
    } else if t.is_under(&INDEX_PREFIX) && *t != core_memory::index::TABLE_VECTOR_NODE {
        // An index entry carries the band of the row (or partition) it indexes; an unreadable entry fails closed.
        core_memory::level_of(base, key, row)
    } else if let Some(band) = core_rows::conversation::stamped_level(t, &row.body) {
        // Need G50: a conversation's row at the band its keeper stamped.
        return band;
    } else {
        return word_sources::plain_row_level(base, key, row);
    };
    read.unwrap_or(u8::MAX)
}

fn level_of_in(view: &dyn View, key: &RowKey, row: &Row) -> u8 {
    let t = &key.table;
    let read = if *t == core_rows::memory::TABLE_ENTITY {
        row.read::<EntityBody>().map(|b| b.level)
    } else if *t == core_rows::memory::TABLE_RECORD {
        row.read::<RecordBody>().map(|b| b.level)
    } else if *t == core_rows::memory::TABLE_CLAIM {
        row.read::<ClaimBody>().map(|b| b.level)
    } else if *t == core_memory::shapes::TABLE_EDGE {
        row.read::<EdgeBody>().map(|b| b.level)
    } else if *t == core_memory::shapes::TABLE_DOCUMENT
        || (t.is_under(&INDEX_PREFIX) && *t != core_memory::index::TABLE_VECTOR_NODE)
    {
        core_memory::level_of(view, key, row)
    } else if let Some(band) = core_rows::conversation::stamped_level(t, &row.body) {
        return band;
    } else {
        return match core_memory::word_band::plain_band_of(view, key, row) {
            core_memory::word_band::PlainBand::Stamped(band) => band,
            core_memory::word_band::PlainBand::Unstamped => level::UNSTAMPED,
            core_memory::word_band::PlainBand::Unproved => level::SEALED,
        };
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
    use core_rows::store::{Change, Draft, Indexed, KindDecl, Shape, Stamp};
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
            folded: std::sync::Arc::new(Folded::empty()),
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
            occurred: None,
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
            inside: Vec::new(),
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
    fn archiving_a_restricted_row_removes_its_index_list_without_serving_it() {
        use core_rows::memory::MemoryCalls;
        use core_rows::readers::Readers;

        let mut v = vault();
        let here = world("a");
        let key = put(&mut v, owner(), here, level::PRIVATE, "harbour", "h").unwrap();
        let list = RowKey::new(ix::TABLE_ROW, ix::encode_row_key(&key));
        let row = v.store.snapshot().get(&key).unwrap();
        let held = Draft::new(key.clone(), row.kind, row.place, row.body)
            .with_readers(Some(Readers::named([id("owner")])));
        v.write.apply(Change::from_batch(Batch::new().put(held), &row.stamp)).unwrap();
        assert!(v.store.snapshot().get(&list).is_some());
        let cx = WriteContext {
            writer: Writer { id: id("owner"), class: WriterClass::Human },
            at: Moment(100),
        };
        let other = view(&v, person("other", &[here], level::PRIVATE));
        let act = view(&v, owner());
        assert!(other.memory().archive(&act, &cx, &key).is_err());
        assert!(act.get(&list).is_none());
        let batch = act.memory().archive(&other, &cx, &key).unwrap();
        assert!(!act.served().iter().any(|served| served.key == list));
        v.write.apply(Change::from_batch(batch, &row.stamp)).unwrap();
        assert!(v.store.snapshot().get(&list).is_none());
    }

    #[test]
    fn a_reverse_lineage_walk_records_the_scan_but_only_a_direct_read_uses_the_side_row() {
        let mut v = vault();
        let here = world("a");
        let source = put(&mut v, owner(), here, level::PRIVATE, "report", "s").unwrap();
        let note = put(&mut v, owner(), here, level::PRIVATE, "summary", "n").unwrap();
        let base = v.store.snapshot();
        let lineage = core_memory::lineage_for(&base, &[source]).unwrap();
        let side = core_memory::lineage_draft(&note, here, &lineage);
        let key = side.key.clone();
        let stamp = base.get(&note).unwrap().stamp;
        v.write.apply(Change::from_batch(Batch::new().put(side), &stamp)).unwrap();

        let act = NarrowedView::new(&read(&v), BodyOf::Core, owner(), Vec::new());
        let walk = || core_memory::lineage::written_from(&act, &note);
        assert!(walk().is_empty());
        assert!(act.served().iter().any(|row| row.key == key));
        assert!(act.weighed().contains(&key));
        assert!(act.get(&key).is_some());
        assert!(walk().is_empty());
        assert!(!act.weighed().contains(&key));
    }

    /// A core body's view gives every row, whoever else reads the act; with `core_rows_seen_by_every_reader` it gives,
    /// by key and by scan, only the rows every reader may be shown (another world, a level above a reader's floor are
    /// left out), and serves and counts nothing else.
    #[test]
    fn a_core_view_bound_to_every_reader_gives_and_serves_only_rows_each_reader_may_be_shown() {
        let mut v = vault();
        let ann = || person("ann", &[world("a")], level::PRIVATE);
        let seen = put(
            &mut v,
            owner(),
            world("a"),
            level::PRIVATE,
            "the harbour lights",
            "c1",
        )
        .expect("a row ann sees");
        let elsewhere = put(
            &mut v,
            owner(),
            world("b"),
            level::PRIVATE,
            "another world",
            "c2",
        )
        .expect("another world");
        let above = put(
            &mut v,
            owner(),
            world("a"),
            level::RESTRICTED,
            "above her floor",
            "c3",
        )
        .expect("above her floor");
        let core = || NarrowedView::new(&read(&v), BodyOf::Core, owner(), vec![ann()]);
        let keys = |view: &NarrowedView| -> BTreeSet<Vec<u8>> {
            view.scan(&core_rows::memory::TABLE_RECORD, b"")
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
        let served: Vec<RowKey> = bound.served().into_iter().map(|s| s.key).collect();
        assert_eq!(served, vec![seen.clone()], "nothing else is served");
        assert!(
            bound.shown().iter().all(|s| s.row == shown_id(&seen)),
            "nor shown"
        );

        // A display read of an optional input can also drop a row the normal
        // body needs for judgement. Nothing was served in order to drop it.
        let display = core();
        assert!(display.get_for_display(&elsewhere).is_none());
        assert!(display.get_for_display(&above).is_none());
        assert!(display.served().is_empty());
        assert!(display.get_for_display(&seen).is_some());
        assert_eq!(display.served().len(), 1);

        let mut late = person("late", &[world("a")], level::PRIVATE);
        let Reader::Value(scope) = &mut late else {
            unreachable!()
        };
        scope.sights[0].window.from = Some(Moment(51)); // `put` stamped the row at 50.
        let recent = NarrowedView::new(&read(&v), BodyOf::Core, owner(), vec![late]);
        assert!(recent.get_for_display(&seen).is_none());
        let recent = recent.core_rows_seen_by_every_reader();
        assert!(keys(&recent).is_empty());
        assert!(recent.served().is_empty());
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

    /// The act's Memory gives a stored vector by the act's own view, and only where the view a body hands in shows the row
    /// too: the Owner's view in the hand of a body that acts for `ann` opens her no vector of a row she is not given.
    #[test]
    fn a_stored_vector_is_given_by_the_acts_own_view_whatever_view_a_body_hands_in() {
        use core_rows::memory::MemoryCalls;
        let mut v = vault();
        let text = "a heron by the weir";
        let kept = (vec![0.6_f32, 0.8], id("a space"));
        // The first alone is hers to read: the second is above her floor, the third of another world.
        let rows = [
            ("v1", world("a"), level::PRIVATE),
            ("v2", world("a"), level::RESTRICTED),
            ("v3", world("b"), level::PRIVATE),
        ]
        .map(|(origin, place, level)| {
            let row = put(&mut v, owner(), place, level, text, origin).expect("a note");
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
            let stamp = Stamp {
                who: id("owner"),
                when: at,
                basis: id("receipt"),
                machine: id("this machine"),
            };
            let batch = core_rows::store::Batch::new().put(entry);
            let applied = v.write.apply(Change::from_batch(batch, &stamp));
            applied.expect("the vector applies");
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
            let vectors = rows.iter().map(|row| act.memory().stored_vector(handed, row));
            let vectors: Vec<Option<(Vec<f32>, Id)>> = vectors.collect();
            let mut expected = vec![None; rows.len()];
            expected[..given].fill(Some(kept.clone()));
            assert_eq!(vectors, expected);
        }
    }

    /// A read by the clocks hands a body the rows written last since a moment, at most its limit, and none other is
    /// among the rows the act was served: not one written before the moment, not one past the cut. So of records, whose
    /// table is read to its end, and of entities, which are found by the order Memory keeps.
    #[test]
    fn a_read_by_the_clocks_serves_no_row_from_before_its_window_nor_past_its_cut() {
        use core_rows::memory::{ByClocks, EntityBody, Filter, MemoryCalls};
        use core_rows::memory::{TABLE_ENTITY, TABLE_RECORD};
        let mut v = vault();
        let kinds = [NOTE, PAGE].map(|kind| v.tables.kinds.get(&kind).expect("declared").clone());
        let (mut notes, mut pages) = (Vec::new(), Vec::new());
        for when in [10_u64, 20, 30, 40] {
            let origin = when.to_be_bytes();
            let (who, home) = (id("owner"), world("home"));
            let class = WriterClass::Human;
            let writer = Writer { id: who, class };
            let at = Moment(when);
            let cx = WriteContext { writer, at };
            let stamp = Stamp {
                who,
                when: at,
                basis: id("receipt"),
                machine: id("this machine"),
            };
            let new = NewRecord {
                place: home,
                text: "a note".into(),
                fields: BTreeMap::new(),
                source: Source::UserStated,
                level: level::PRIVATE,
                written_from: Vec::new(),
                origin: origin.to_vec(),
                occurred: None,
            };
            let (note, batch) = core_memory::put_record(&v.store.snapshot(), &kinds[0], &cx, new)
                .expect("Memory's put of a record");
            v.write
                .apply(Change::from_batch(batch, &stamp))
                .expect("applied");
            notes.push(RowKey::by_id(TABLE_RECORD, note.0));
            let page = core_memory::entity_id(&PAGE, &origin);
            let body = EntityBody::new(PAGE, "a page");
            let base = v.store.snapshot();
            let batch = core_memory::put_entity(&base, &kinds[1], &cx, page, home, &body, &[])
                .expect("Memory's put of an entity");
            v.write
                .apply(Change::from_batch(batch, &stamp))
                .expect("applied");
            pages.push(RowKey::by_id(TABLE_ENTITY, page.0));
        }
        let filter = Filter {
            inside: Some(world("home")),
            written: Window {
                from: Some(Moment(20)),
                until: None,
            },
            ..Filter::default()
        };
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

    /// Row an-acts-deadline-cuts-the-cores-reads: a list or a search is cut at EVERY look it takes at the clock, from
    /// its first on. Each time it gives rows of the whole answer and no other, and the view says it was cut; the first
    /// one no look cuts gives what a view with no deadline gives, and says nothing. What a cut view gave, before the cut
    /// and after it, is recorded as served.
    #[test]
    fn a_read_is_cut_at_any_look_at_the_clock_and_what_it_gave_is_recorded_as_served() {
        use core_rows::memory::{ByClocks, EntityBody, Filter, MemoryCalls};
        use core_rows::memory::{TABLE_ENTITY, TABLE_RECORD};
        use std::sync::atomic::{AtomicU64, Ordering};
        const ROWS: usize = ROWS_A_LOOK + 12;
        let mut v = vault();
        let page = v.tables.kinds.get(&PAGE).expect("declared").clone();
        let (who, at) = (id("owner"), Moment(50));
        let class = WriterClass::Human;
        let writer = Writer { id: who, class };
        let cx = WriteContext { writer, at };
        let stamp = Stamp {
            who,
            when: at,
            basis: id("receipt"),
            machine: id("this machine"),
        };
        let mut note = None;
        for n in 0..ROWS {
            let (origin, home) = (format!("origin {n}"), world("home"));
            let put = put(&mut v, owner(), home, level::PRIVATE, "a heron", &origin);
            note = Some(put.expect("a note"));
            let entity = core_memory::entity_id(&PAGE, origin.as_bytes());
            let body = EntityBody::new(PAGE, "a page");
            let base = v.store.snapshot();
            let batch = core_memory::put_entity(&base, &page, &cx, entity, home, &body, &[]);
            let batch = batch.expect("Memory's put of an entity");
            v.write
                .apply(Change::from_batch(batch, &stamp))
                .expect("applied");
        }
        let note = note.expect("the last note");
        let filter = Filter {
            inside: Some(world("home")),
            written: Window {
                from: Some(Moment(20)),
                until: None,
            },
            ..Filter::default()
        };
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
                let served = view.served().into_iter().map(|row| row.key);
                let served: BTreeSet<RowKey> = served.collect();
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

    /// A scan and a range are read whole for a body whose act's time is over: it builds its writes on them. So of a
    /// table of content, and of an index table, whose rows are judged by the rows they are entries of.
    #[test]
    fn a_scan_for_a_body_under_a_passed_deadline_hands_the_same_rows_as_with_none() {
        const ROWS: usize = 100;
        let mut v = vault();
        for n in 0..ROWS {
            let (origin, home) = (format!("origin {n}"), world("home"));
            put(&mut v, owner(), home, level::PRIVATE, "a heron", &origin).expect("a note");
        }
        let (with_none, passed) = (view(&v, owner()), view(&v, owner()));
        passed.end_reads_at(Arc::new(|| 1), 0);
        for table in [core_rows::memory::TABLE_RECORD, ix::TABLE_DOCUMENT] {
            let whole = with_none.scan(&table, b"");
            assert_eq!(whole.len(), ROWS, "{table}");
            assert_eq!(passed.scan(&table, b""), whole, "{table}: a scan");
            let range = passed.scan_range(&table, b"", None, ROWS);
            assert_eq!(range, whole, "{table}: a range");
        }
        assert!(!passed.reads_were_cut());
    }

    /// Row an-acts-deadline-cuts-the-cores-reads-fix-hold: a second search hitting `corpus` on an
    /// already-cut view must never leave `summing` open, or subsequent unheld `get()` reads are
    /// returned to the body yet omitted from `served()`, `shown()`, and `sources()`.
    #[test]
    fn a_second_search_after_a_cut_still_records_later_unheld_gets_as_served() {
        use core_rows::memory::MemoryCalls;

        let mut v = vault();
        let note = put(
            &mut v,
            owner(),
            world("home"),
            level::PRIVATE,
            "a heron",
            "origin 1",
        )
        .expect("a note");

        let view = view(&v, owner());
        view.end_reads_at(Arc::new(|| 0), 0);

        let query = Query {
            words: Some("heron".into()),
            vector: Some(vec![1.0]),
            ..Query::default()
        };

        // 1. Cut a first read so `self.cut` becomes true.
        let first = view.memory().plain_search(&view, &query);
        assert!(first.is_empty());
        assert!(view.reads_were_cut());

        // 2. Run a second search on the same cut view that hits `corpus` with no cached sum.
        let second = narrowed::plain_search(&view, &query);
        assert!(second.is_empty());
        assert!(view.reads_were_cut());
        assert!(view.summing.borrow().is_none());

        // 3. Call `get()` on a row with no `readers` field.
        let got = view.get(&note).expect("one row is read whatever the time");
        assert!(got.readers.is_none(), "row has no readers field");

        // 4. The row is recorded in `served()`, `shown()`, and `sources()`.
        assert!(
            view.served().iter().any(|s| s.key == note),
            "unheld row read after a second cut search must appear in served()"
        );
        let expected_shown = shown_id(&note);
        assert!(
            view.shown().iter().any(|s| s.row == expected_shown),
            "unheld row read after a second cut search must appear in shown()"
        );
        match view.sources() {
            Sources::Proved(sources) => assert!(
                sources.iter().any(|s| s.shown.row == expected_shown),
                "unheld row read after a second cut search must appear in sources()"
            ),
            Sources::Unproved => panic!("expected proved sources for served row"),
        }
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

    // Guards against one reader being given another reader's kept corpus sum.
    #[test]
    fn a_kept_corpus_is_not_given_to_another_reader() {
        let ann = || person("ann", &[world("a")], level::PRIVATE);
        let (mut kept, mut fresh) = (vault(), vault());
        for v in [&mut kept, &mut fresh] {
            put(v, owner(), world("a"), level::PRIVATE, "the harbour lights", "a1").expect("a row ann sees");
            put(v, owner(), world("a"), level::PRIVATE, "harbour cranes and harbour gulls over a quiet street", "a2").expect("a second one");
            put(v, owner(), world("b"), level::PRIVATE, "harbour of another world", "b1").expect("another world");
        }
        let first = search(&view(&kept, ann()), "harbour");
        assert_eq!(first.len(), 2, "ann sees her two rows");
        assert_eq!(search(&view(&kept, ann()), "harbour"), first, "ann's second search uses her kept sum");
        assert_eq!(
            search(&view(&kept, owner()), "harbour"),
            search(&view(&fresh, owner()), "harbour"),
            "the Owner is not given ann's sum"
        );
    }

    #[test]
    fn row_judgements_cache_clears_on_inner_commit_and_preserves_served_accounting() {
        use core_rows::readers::Readers;

        let mut v = vault();
        let here = world("a");
        let key = put(&mut v, owner(), here, level::PRIVATE, "plans", "a1").unwrap();
        let source = put(&mut v, owner(), here, level::PRIVATE, "survey", "a2").unwrap();
        let base = v.store.snapshot();
        let row = base.get(&key).unwrap();
        let readers = Readers::named([id("ann")]);
        let held =
            Draft::new(key.clone(), NOTE, here, row.body).with_readers(Some(readers.clone()));
        let lineage = core_memory::lineage_for(&base, std::slice::from_ref(&source)).unwrap();
        let side = Draft::of(
            core_memory::lineage_key(&key),
            core_rows::memory::KIND_LINEAGE,
            here,
            &lineage,
        );
        v.write
            .apply(Change::from_batch(
                Batch::new().put(held).put(side),
                &row.stamp,
            ))
            .unwrap();

        let ann = || person("ann", &[here], level::PRIVATE);
        let act = view(&v, ann());
        let _ = act.weighs(true);
        act.counted(b"plans", &mut || {
            let first = act.get(&key).unwrap();
            assert_eq!(act.row_judgements.borrow().get(&key), Some(&true));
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
        assert!(act.shown_kept.borrow().is_some());
        assert_eq!(act.served(), served);
        let cx = WriteContext {
            writer: Writer {
                id: id("owner"),
                class: WriterClass::Human,
            },
            at: Moment(75),
        };
        let archive = core_memory::archive(&v.store.snapshot(), &cx, &key).unwrap();
        v.write
            .apply(Change::from_batch(archive, &row.stamp))
            .unwrap();
        act.see_own_inner_commit(v.store.snapshot());
        assert!(act.row_judgements.borrow().is_empty());
        assert!(act.get(&key).is_none());
        assert_eq!(act.row_judgements.borrow().get(&key), Some(&false));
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
            let key = put(
                &mut v,
                owner(),
                place,
                level::PRIVATE,
                "note",
                &i.to_string(),
            )
            .unwrap();
            if place == here {
                visible.push(key);
            }
        }
        visible.sort();
        for limit in [0, 1, usize::MAX] {
            let act = view(&v, person("ann", &[here], level::PRIVATE));
            let rows = act.scan_range(&core_rows::memory::TABLE_RECORD, b"", None, limit);
            let keys: Vec<_> = act.served().into_iter().map(|s| s.key).collect();
            assert_eq!(keys, visible[..limit.min(visible.len())]);
            assert!(rows.iter().map(|(k, _)| k).eq(keys.iter().map(|k| &k.key)));
        }
    }

    // A row lowered after it was read must still be judged at the band it was served at, or the shown floor drops.
    #[test]
    fn a_row_lowered_after_it_was_read_is_judged_at_the_band_it_was_served() {
        let mut v = vault();
        let key = put(&mut v, owner(), world("a"), level::RESTRICTED, "the harbour plans", "n1").expect("the note lands");
        let view = view(&v, owner());
        view.get(&key).expect("the body reads the note");
        let row = v.store.snapshot().get(&key).expect("the note");
        let mut body: RecordBody = row.read().expect("a record");
        body.level = level::PUBLIC;
        let stamp = Stamp { who: id("owner"), when: Moment(60), basis: id("the inner act's receipt"), machine: id("this machine") };
        v.write.apply(Change::from_batch(Batch::new().put(Draft::of(key.clone(), row.kind.clone(), row.place, &body)), &stamp)).expect("the inner act lowers the note");
        view.see_own_inner_commit(v.store.snapshot());
        assert_eq!(view.shown().iter().map(|s| s.level).collect::<Vec<_>>(), vec![level::RESTRICTED], "the band it was served at");
    }

    // A document with one edit the reader is not shown must never be given partly, or an edit proceeds on a shorter text.
    #[test]
    fn a_document_with_a_withheld_newest_edit_is_not_given_partly() {
        use core_rows::document::{DocumentId, TextChange};
        use core_rows::memory::{MemoryCalls, NewEntity};
        let mut v = vault();
        let kind = v.tables.kinds.get(&PAGE).expect("the page kind").clone();
        let cx = WriteContext { writer: Writer { id: id("owner"), class: WriterClass::Human }, at: Moment(10) };
        let stamp = |when: u64| Stamp { who: id("owner"), when: Moment(when), basis: id("receipt"), machine: id("this machine") };
        let new = NewEntity { origin: b"act-1/note".to_vec(), place: world("a"), label: "field notes".into(), fields: BTreeMap::new(), level: level::PUBLIC, document: Some("the heron stands".into()), source: Source::UserStated, written_from: Vec::new() };
        let (entity, batch) = core_memory::put_entity_with_document(&v.store.snapshot(), &|_: &RowKey| true, &kind, &cx, new).expect("the note");
        v.write.apply(Change::from_batch(batch, &stamp(10))).expect("the note lands");
        let source = put(&mut v, owner(), world("a"), level::RESTRICTED, "seen at dusk", "act-2/1").expect("the source lands");
        let change = core_memory::DocumentChange { offset: 16, remove: 0, insert: " at dusk".into(), source: Source::UserStated, written_from: vec![source] };
        let batch = core_memory::edit_document(&v.store.snapshot(), &kind, &cx, entity, change).expect("the edit lands");
        v.write.apply(Change::from_batch(batch, &stamp(30))).expect("applied");
        let snapshot = v.store.snapshot();
        let whole_view = view(&v, person("reader", &[world("a")], level::RESTRICTED));
        let whole = whole_view.memory();
        assert_eq!(whole.read_document(&snapshot, entity).as_deref(), Some("the heron stands at dusk"), "a reader shown every edit reads the whole text");
        let reader_view = view(&v, person("reader", &[world("a")], level::SENSITIVE));
        assert!(reader_view.get(&core_memory::entity_key(entity)).is_some(), "the entity itself is still shown");
        let door = reader_view.memory();
        assert_eq!(door.read_document(&snapshot, entity), None, "one withheld edit withholds the document whole");
        let owner_view = view(&v, owner());
        let read = owner_view.memory().read_at(&snapshot, DocumentId::head(entity), None).expect("the Owner reads the document whole");
        let refusal = door.edit(&snapshot, &kind, &cx, DocumentId::head(entity), &read.version, vec![TextChange { from: read.cursor(0), to: read.cursor(0), insert: "x".into() }], Source::UserStated, &[]).expect_err("no edit of a document not given whole");
        assert_eq!(refusal.word, core_memory::words::NOT_SHOWN, "refused as not shown whole, never by editing a shorter text");
    }

    #[test]
    fn head_disclosure_matches_the_whole_prefix_even_for_non_plain_or_corrupt_edits() {
        use core_memory::lineage::{Lineage, SealCause, lineage_draft};
        use core_memory::shapes::TABLE_DOCUMENT;
        use core_memory::text_ops::{OpRow, head_edited_scanned};
        use core_rows::memory::{Holders, KIND_HOLDERS, MemoryCalls, NewEntity};
        use core_rows::readers::Readers;

        let mut v = vault();
        let kind = v.tables.kinds.get(&PAGE).unwrap().clone();
        let place = world("a");
        let stamp = |at| Stamp {
            who: id("owner"),
            when: Moment(at),
            basis: id("receipt"),
            machine: id("machine"),
        };
        let mut cx = WriteContext {
            writer: Writer {
                id: stamp(10).who,
                class: WriterClass::Human,
            },
            at: Moment(10),
        };
        let new = NewEntity {
            origin: b"page/1".to_vec(),
            place,
            label: "pond".into(),
            fields: BTreeMap::new(),
            level: level::PUBLIC,
            document: Some("a".into()),
            source: Source::UserStated,
            written_from: Vec::new(),
        };
        let (entity, birth) =
            core_memory::put_entity_with_document(&v.store.snapshot(), &|_| true, &kind, &cx, new)
                .unwrap();
        v.write
            .apply(Change::from_batch(birth, &stamp(10)))
            .unwrap();
        for at in [20, 30] {
            cx.at = Moment(at);
            let change = core_memory::DocumentChange {
                offset: 1,
                remove: 0,
                insert: "b".into(),
                source: Source::UserStated,
                written_from: Vec::new(),
            };
            let edit = core_memory::edit_document(&v.store.snapshot(), &kind, &cx, entity, change)
                .unwrap();
            v.write.apply(Change::from_batch(edit, &stamp(at))).unwrap();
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
                    .any(|r| r.key == core_memory::entity_key(entity))
            );
            answer
        };
        assert!(check(&v, reader.clone(), true).0.is_some());
        let Reader::Value(mut cut) = reader.clone() else {
            unreachable!()
        };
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
        let holders = Draft::of(
            core_memory::holders::holders_key(&edit),
            KIND_HOLDERS,
            place,
            &Holders::of_writer(cx.writer.id),
        );
        let source = put(
            &mut v,
            owner(),
            place,
            level::RESTRICTED,
            "secret",
            "source",
        )
        .unwrap();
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
            v.write
                .apply(Change::from_batch(Batch::new().put(draft), &stamp(30)))
                .unwrap();
            let refresh = core_memory::index_arrived(&v.store.snapshot(), &key, &v.tables.kinds);
            v.write
                .apply(Change::from_batch(refresh, &stamp(31)))
                .unwrap();
            check(&v, reader.clone(), false);
            let undo = if key == edit {
                Batch::new().put(original.clone())
            } else {
                Batch::new().delete(key)
            };
            v.write.apply(Change::from_batch(undo, &stamp(30))).unwrap();
        }
    }

    // Guards forged human provenance written by an act no human made.
    #[test]
    fn an_act_no_human_made_never_writes_as_human_through_the_memory_door() {
        use core_rows::memory::{MemoryCalls, RecordBody, TABLE_RECORD};
        let mut v = vault();
        let kind = v
            .tables
            .kinds
            .get(&NOTE)
            .expect("the note kind is declared")
            .clone();
        let view = view(&v, owner()).written_by(Writer {
            id: id("agent"),
            class: WriterClass::Agent,
        });
        let cx = WriteContext {
            writer: Writer { id: id("ann"), class: WriterClass::Human },
            at: Moment(50),
        };
        let new = NewRecord {
            place: world("a"),
            text: "words an agent brought in".into(),
            fields: BTreeMap::new(),
            source: Source::ToolOutput,
            level: level::PRIVATE,
            written_from: Vec::new(),
            origin: b"agent words".to_vec(),
            occurred: None,
        };
        let (rid, batch) = view
            .memory()
            .put_record(&view, &kind, &cx, new)
            .expect("the agent's record is put");
        let stamp = Stamp {
            who: id("agent"),
            when: Moment(50),
            basis: id("receipt"),
            machine: id("this machine"),
        };
        v.write
            .apply(Change::from_batch(batch, &stamp))
            .expect("applied");
        let row = v
            .store
            .snapshot()
            .get(&RowKey::by_id(TABLE_RECORD, rid.0))
            .expect("the record row");
        let body = row.read::<RecordBody>().expect("the record reads");
        assert_eq!(body.writer.id, id("agent"), "the proved writer's id");
        assert_eq!(
            body.writer.class,
            WriterClass::Agent,
            "the proved writer's class, not the body's Human"
        );
    }

    // A row whose lineage stopped reading, or that a holders term holds, gives no index entry to a scan or a search.
    #[test]
    fn no_index_entry_is_given_for_a_row_whose_lineage_no_longer_reads_or_that_is_held() {
        let mut v = vault();
        let stale = put(
            &mut v,
            owner(),
            world("a"),
            level::PRIVATE,
            "harbour with a lineage that broke",
            "a1",
        )
        .expect("the row whose lineage will break");
        let held = put(
            &mut v,
            owner(),
            world("a"),
            level::PRIVATE,
            "harbour held by its writer",
            "a2",
        )
        .expect("the row that will be held");
        let kept = put(
            &mut v,
            owner(),
            world("a"),
            level::PRIVATE,
            "harbour that still reads",
            "a3",
        )
        .expect("the row that still reads");
        let posting = |key: &RowKey| ix::posting_key(&ix::term_id("harbour"), &ix::encode_row_key(key));
        let before = view(&v, owner());
        assert!(before.get(&posting(&stale)).is_some(), "given while its lineage reads");
        assert!(before.get(&posting(&held)).is_some(), "given while no holders term holds it");
        let unreadable = Draft::new(
            core_memory::lineage_key(&stale),
            core_rows::memory::KIND_LINEAGE,
            world("a"),
            vec![0xff; 3],
        );
        let holders = Draft::of(
            core_memory::holders_key(&held),
            core_rows::memory::KIND_HOLDERS,
            world("a"),
            &core_rows::memory::Holders::of_writer(id("owner")),
        );
        let stamp = Stamp {
            who: id("owner"),
            when: Moment(60),
            basis: id("receipt"),
            machine: id("this machine"),
        };
        v.write
            .apply(Change::from_batch(Batch::new().put(unreadable).put(holders), &stamp))
            .expect("the lineage breaks and the holders term stands");
        let after = view(&v, owner());
        assert_eq!(
            after.get(&posting(&stale)),
            None,
            "no posting of a row whose lineage no longer reads"
        );
        assert_eq!(after.get(&posting(&held)), None, "no posting of a held row");
        assert_eq!(
            search(&after, "harbour").into_iter().map(|(k, _)| k).collect::<Vec<_>>(),
            vec![kept],
            "only the row that reads and is not held is found"
        );
    }

    // A row read again after its own inner act raised, moved and rewrote it is judged at both readings in shown().
    #[test]
    fn a_row_read_again_at_a_new_version_is_judged_in_shown_at_the_new_band_place_and_moment() {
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
                Batch::new().put(Draft::of(key.clone(), row.kind.clone(), world("b"), &body)),
                &stamp,
            ))
            .expect("the inner act raises and moves the note");
        view.see_own_inner_commit(v.store.snapshot());
        view.get(&key).expect("the body reads the note again");
        let shown = view.shown();
        assert!(
            shown.iter().any(|s| s.level == level::PUBLIC && s.place == world("a") && s.written == Moment(50)),
            "judged as it was read first: {shown:?}"
        );
        assert!(
            shown.iter().any(|s| s.level == level::RESTRICTED && s.place == world("b") && s.written == Moment(60)),
            "judged as it was read again, at the higher band, new place and later moment: {shown:?}"
        );
    }

    // A turn is shown at the band its keeper stamped, so a reader below that band is given nothing of it.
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
        let draft = Draft::in_form(key.clone(), TABLE_TURN, world("a"), &body).expect("a turn encodes");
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

    #[test]
    fn get_as_pack_if_denies_another_packs_own_job_on_held_rows() {
        let mut v = vault();
        let key = put(&mut v, owner(), world("a"), level::PRIVATE, "secret", "held")
            .expect("note lands");
        let readers = core_rows::readers::Readers::named([id("ada")]);
        let mut row = v.store.snapshot().get(&key).expect("standing note");
        row.readers = Some(readers.clone());
        v.write
            .apply(Change {
                expects: Vec::new(),
                ops: vec![core_rows::store::Op::Put {
                    key: key.clone(),
                    row,
                }],
            })
            .expect("held readers stamped");

        let other_job = NarrowedView::new(
            &read(&v),
            BodyOf::Pack(Name::new("other")),
            person("other-pack", &[world("a")], level::PRIVATE),
            Vec::new(),
        )
        .with_packs_on_the_way(&[true]);
        assert!(other_job.get_as_pack_if(&NOTES, &key, |_| true).is_none());
        assert!(other_job.served().is_empty());
        assert!(!other_job.held_from_helper());

        let ada = NarrowedView::new(
            &read(&v),
            BodyOf::Pack(Name::new("other")),
            person("ada", &[world("a")], level::PRIVATE),
            Vec::new(),
        );
        assert!(ada.get_as_pack_if(&NOTES, &key, |_| true).is_some());
        assert_eq!(ada.served_floor(), Some(readers));
        assert!(ada.held_from_helper());
    }

    #[test]
    fn p10_viewer_disclosure_narrowing_audience_owner_never_widens_clamp() {
        use core_rows::scope::Axis;
        use core_scope::disclosure::{DisclosureProfile, DisclosureSurface, Presence, Tier};

        let mut v = vault();
        let whole = world("p10-vd-vault");
        let room_place = Place {
            relationship: Axis::One(id("p10-vd-room")),
            ..whole
        };
        let family_place = Place {
            facet: Axis::One(id("p10-vd-family")),
            ..whole
        };
        let owner_reader = owner();
        let guest_reader = person("guest", &[room_place], level::PRIVATE);
        let worlds: BTreeSet<Id> = [whole.world].into_iter().collect();

        // 1. Untrusted Owner in `narrowing_audience` receives `is_owner: false` -> `NoOwner`
        //    under `OwnerPresentTierB`, never widening Tier B over a non-Owner proved roster.
        let vd_untrusted = ViewerDisclosure {
            profile: DisclosureProfile::OwnerPresentTierB,
            holders: vec![owner_reader.clone()],
            proved_audience: vec![guest_reader.clone()],
            narrowing_audience: vec![owner_reader.clone()],
            at: Moment(100),
            scope_of: owner_reader.id(),
        };
        assert!(!vd_untrusted.has_proved_owner());
        assert!(!vd_untrusted.is_proved_owner_id(owner_reader.id()));
        let clamp_untrusted = vd_untrusted.clamp_over(&worlds);
        assert_eq!(clamp_untrusted.presence, Presence::NoOwner);
        assert!(!clamp_untrusted.presence_notice());
        let fam_b_untrusted = clamp_untrusted.admits_row(
            DisclosureSurface::ViewerRead,
            Tier::B,
            &family_place,
            Moment(50),
            level::PRIVATE,
        );
        assert!(!fam_b_untrusted.admitted && !fam_b_untrusted.presence_notice);
        let room_b_untrusted = clamp_untrusted.admits_row(
            DisclosureSurface::ViewerRead,
            Tier::B,
            &room_place,
            Moment(50),
            level::PRIVATE,
        );
        assert!(room_b_untrusted.admitted && !room_b_untrusted.presence_notice);

        // 2. Proved Owner in `proved_audience` yields `OwnerWithOthers` for Tier B under
        //    `OwnerPresentTierB`, while Tier A / `RESTRICTED` / `SEALED` still meet all readers.
        let vd_proved = ViewerDisclosure {
            profile: DisclosureProfile::OwnerPresentTierB,
            holders: vec![owner_reader.clone()],
            proved_audience: vec![owner_reader.clone(), guest_reader.clone()],
            narrowing_audience: Vec::new(),
            at: Moment(100),
            scope_of: owner_reader.id(),
        };
        assert!(vd_proved.has_proved_owner());
        assert!(vd_proved.is_proved_owner_id(owner_reader.id()));
        assert!(!vd_proved.is_proved_owner_id(guest_reader.id()));
        let clamp_proved = vd_proved.clamp_over(&worlds);
        assert_eq!(clamp_proved.presence, Presence::OwnerWithOthers);
        assert!(clamp_proved.presence_notice());
        let fam_b_proved = clamp_proved.admits_row(
            DisclosureSurface::ViewerRead,
            Tier::B,
            &family_place,
            Moment(50),
            level::PRIVATE,
        );
        assert!(fam_b_proved.admitted && fam_b_proved.presence_notice);
        for (tier, band) in [
            (Tier::A, level::PRIVATE),
            (Tier::B, level::RESTRICTED),
            (Tier::B, level::SEALED),
        ] {
            let denied = clamp_proved.admits_row(
                DisclosureSurface::ViewerRead,
                tier,
                &family_place,
                Moment(50),
                band,
            );
            assert!(
                !denied.admitted && !denied.presence_notice,
                "tier={tier:?} band={band} must still meet all readers"
            );
        }

        // 3. `MeetAllReaders` never grants `presence_notice` and withholds `family_place` Tier B.
        let vd_meet = ViewerDisclosure {
            profile: DisclosureProfile::MeetAllReaders,
            ..vd_proved.clone()
        };
        let clamp_meet = vd_meet.clamp_over(&worlds);
        assert_eq!(clamp_meet.presence, Presence::OwnerWithOthers);
        assert!(!clamp_meet.presence_notice());
        let fam_b_meet = clamp_meet.admits_row(
            DisclosureSurface::ViewerRead,
            Tier::B,
            &family_place,
            Moment(50),
            level::PRIVATE,
        );
        assert!(!fam_b_meet.admitted && !fam_b_meet.presence_notice);

        // 4. Unified `NarrowedView::with_viewer_disclosure` enforces the exact same rule on rows.
        let rk_fam_b = put(
            &mut v,
            owner_reader.clone(),
            family_place,
            level::PRIVATE,
            "fam-b",
            "fb",
        )
        .expect("fam-b lands");
        let rk_fam_a = put(
            &mut v,
            owner_reader.clone(),
            family_place,
            level::RESTRICTED,
            "fam-a",
            "fa",
        )
        .expect("fam-a lands");
        let rk_room_b = put(
            &mut v,
            owner_reader.clone(),
            room_place,
            level::PRIVATE,
            "room-b",
            "rb",
        )
        .expect("room-b lands");

        let view_untrusted = NarrowedView::new(
            &read(&v),
            BodyOf::Pack(NOTES),
            owner_reader.clone(),
            vec![guest_reader.clone(), owner_reader.clone()],
        )
        .with_viewer_disclosure(vd_untrusted);
        assert!(view_untrusted.get(&rk_fam_b).is_none());
        assert!(view_untrusted.get(&rk_fam_a).is_none());
        assert!(view_untrusted.get(&rk_room_b).is_some());

        let view_proved = NarrowedView::new(
            &read(&v),
            BodyOf::Pack(NOTES),
            owner_reader.clone(),
            vec![owner_reader.clone(), guest_reader.clone()],
        )
        .with_viewer_disclosure(vd_proved);
        assert!(view_proved.get(&rk_fam_b).is_some());
        assert!(view_proved.get(&rk_fam_a).is_none());
        assert!(view_proved.get(&rk_room_b).is_some());

        let view_meet = NarrowedView::new(
            &read(&v),
            BodyOf::Pack(NOTES),
            owner_reader.clone(),
            vec![owner_reader, guest_reader],
        )
        .with_viewer_disclosure(vd_meet);
        assert!(view_meet.get(&rk_fam_b).is_none());
        assert!(view_meet.get(&rk_room_b).is_some());
    }

    fn narrowed_world_reader(name: &str, parent: Place, excluded: Vec<Place>) -> Reader {
        let base = ScopeValue::nothing(id(name), Moment(100));
        let grant = NarrowedGrantSight::new(core_decls::grant::Reach::At(parent), excluded)
            .expect("valid narrowed grant sight");
        NarrowedReader::into_reader(base, vec![grant])
    }

    #[test]
    fn core_narrowed_document_withholds_narrowed_edit_whole_and_keeps_sealed_edit_entity_visible() {
        use core_rows::document::DocumentId;
        use core_rows::memory::NewEntity;
        use core_rows::scope::Axis;

        let mut v = vault();
        let kind = v.tables.kinds.get(&PAGE).expect("the page kind").clone();
        let w_a = world("a");
        let proj_a = Place { project: Axis::One(id("proj-a")), ..w_a };
        let proj_b = Place { project: Axis::One(id("proj-b")), ..w_a };
        let cx = WriteContext {
            writer: Writer { id: id("owner"), class: WriterClass::Human },
            at: Moment(10),
        };
        let stamp = |when: u64| Stamp {
            who: id("owner"),
            when: Moment(when),
            basis: id("receipt"),
            machine: id("this machine"),
        };

        // Doc 1: entity at Project A, edited with a source from narrowed Project B.
        let (e_narrowed, b1) = core_memory::put_entity_with_document(
            &v.store.snapshot(),
            &|_: &RowKey| true,
            &kind,
            &cx,
            NewEntity {
                origin: b"doc-narrowed".to_vec(),
                place: proj_a,
                label: "narrowed-edit-doc".into(),
                fields: BTreeMap::new(),
                level: level::PUBLIC,
                document: Some("public intro".into()),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("doc 1 entity");
        v.write.apply(Change::from_batch(b1, &stamp(10))).expect("doc 1 lands");
        let src_b = put(&mut v, owner(), proj_b, level::PUBLIC, "secret bravo", "src-b")
            .expect("proj_b source");
        let edit_narrowed = core_memory::edit_document(
            &v.store.snapshot(),
            &kind,
            &cx,
            e_narrowed,
            core_memory::DocumentChange {
                offset: 12,
                remove: 0,
                insert: " + bravo".into(),
                source: Source::UserStated,
                written_from: vec![src_b.clone()],
            },
        )
        .expect("doc 1 edit");
        v.write.apply(Change::from_batch(edit_narrowed, &stamp(20))).expect("doc 1 edit lands");

        // Doc 2: entity at Project A, edited with a SEALED source at Project A (not narrowed).
        let (e_sealed, b2) = core_memory::put_entity_with_document(
            &v.store.snapshot(),
            &|_: &RowKey| true,
            &kind,
            &cx,
            NewEntity {
                origin: b"doc-sealed".to_vec(),
                place: proj_a,
                label: "sealed-edit-doc".into(),
                fields: BTreeMap::new(),
                level: level::PUBLIC,
                document: Some("public intro".into()),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("doc 2 entity");
        v.write.apply(Change::from_batch(b2, &stamp(30))).expect("doc 2 lands");
        let src_sealed = put(&mut v, owner(), proj_a, level::SEALED, "sealed alpha", "src-sealed")
            .expect("sealed source");
        let edit_sealed = core_memory::edit_document(
            &v.store.snapshot(),
            &kind,
            &cx,
            e_sealed,
            core_memory::DocumentChange {
                offset: 12,
                remove: 0,
                insert: " + sealed".into(),
                source: Source::UserStated,
                written_from: vec![src_sealed],
            },
        )
        .expect("doc 2 edit");
        v.write.apply(Change::from_batch(edit_sealed, &stamp(40))).expect("doc 2 edit lands");

        // Doc 3: entity and edit both unnarrowed at Project A.
        let (e_open, b3) = core_memory::put_entity_with_document(
            &v.store.snapshot(),
            &|_: &RowKey| true,
            &kind,
            &cx,
            NewEntity {
                origin: b"doc-open".to_vec(),
                place: proj_a,
                label: "open-doc".into(),
                fields: BTreeMap::new(),
                level: level::PUBLIC,
                document: Some("visible text".into()),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("doc 3 entity");
        v.write.apply(Change::from_batch(b3, &stamp(50))).expect("doc 3 lands");

        let reader = narrowed_world_reader("bob", w_a, vec![proj_b]);
        let core_scope = reader.value_for_core_context(&w_a);
        let core_view = NarrowedView::new(&read(&v), BodyOf::Core, reader, Vec::new());

        // Doc 1 (narrowed edit source): NEVER returned as empty string; withheld whole.
        assert_eq!(
            core_memory::read_document(&core_view, &core_scope, e_narrowed),
            None
        );
        assert_eq!(
            core_memory::read_document_at(
                &core_view,
                &core_scope,
                DocumentId::head(e_narrowed),
                None,
            ),
            None
        );

        // Doc 2 (sealed edit at Project A): entity stays visible, document withheld whole.
        assert!(
            core_memory::read_row(&core_view, &core_scope, &core_memory::entity_key(e_sealed))
                .is_some()
        );
        assert_eq!(
            core_memory::read_document(&core_view, &core_scope, e_sealed),
            None
        );
        assert_eq!(
            core_memory::read_document_at(
                &core_view,
                &core_scope,
                DocumentId::head(e_sealed),
                None,
            ),
            None
        );

        // Doc 3 (unnarrowed): readable in full.
        assert_eq!(
            core_memory::read_document(&core_view, &core_scope, e_open).as_deref(),
            Some("visible text")
        );

        // `callers_value` enforces Grant sub-place exclusions per row: excluded sub-place collapses
        // to empty sights while unnarrowed sibling retains visibility.
        let excluded_cv = core_view
            .callers_value(&src_b)
            .expect("callers_value returns Some for existing row");
        assert!(
            excluded_cv.sights.is_empty(),
            "callers_value must collapse excluded sub-place to empty sights: {excluded_cv:?}"
        );
        let open_key = core_memory::entity_key(e_open);
        let open_cv = core_view
            .callers_value(&open_key)
            .expect("callers_value returns Some for unnarrowed row");
        assert!(
            !open_cv.sights.is_empty(),
            "callers_value must keep unnarrowed sibling visible"
        );

        // `version_text` checks every edit and lineage source even when the entity stands at the
        // unnarrowed parent place (never leaking a narrowed child edit through parent sight).
        let (e_parent_narrowed, b4) = core_memory::put_entity_with_document(
            &v.store.snapshot(),
            &|_: &RowKey| true,
            &kind,
            &cx,
            NewEntity {
                origin: b"doc-parent-narrowed".to_vec(),
                place: w_a,
                label: "parent-with-narrowed-edit".into(),
                fields: BTreeMap::new(),
                level: level::PUBLIC,
                document: Some("parent intro".into()),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("doc 4 entity");
        v.write
            .apply(Change::from_batch(b4, &stamp(60)))
            .expect("doc 4 lands");
        let edit_parent_narrowed = core_memory::edit_document(
            &v.store.snapshot(),
            &kind,
            &cx,
            e_parent_narrowed,
            core_memory::DocumentChange {
                offset: 12,
                remove: 0,
                insert: " + bravo".into(),
                source: Source::UserStated,
                written_from: vec![src_b],
            },
        )
        .expect("doc 4 edit");
        v.write
            .apply(Change::from_batch(edit_parent_narrowed, &stamp(70)))
            .expect("doc 4 edit lands");
        let snap = v.store.snapshot();
        let parent_key = core_memory::entity_key(e_parent_narrowed);
        let parent_row = snap.get(&parent_key).expect("parent entity row");
        let open_row = snap.get(&open_key).expect("open entity row");
        let vt_reader = narrowed_world_reader("bob", w_a, vec![proj_b]);
        assert!(
            version_text(
                &snap,
                &v.tables,
                &[owner()],
                &parent_key,
                &parent_key,
                &parent_row,
            )
            .is_some(),
            "owner reads parent entity version_text"
        );
        assert_eq!(
            version_text(
                &snap,
                &v.tables,
                std::slice::from_ref(&vt_reader),
                &parent_key,
                &parent_key,
                &parent_row,
            ),
            None,
            "version_text must withhold parent entity whose document edit cites narrowed sub-place"
        );
        assert_eq!(
            version_text(
                &snap,
                &v.tables,
                &[vt_reader],
                &open_key,
                &open_key,
                &open_row,
            )
            .as_deref(),
            Some("visible text"),
            "version_text keeps unnarrowed document visible"
        );
    }

    #[test]
    fn core_narrowed_view_blocks_release_rows_at_excluded_sub_place() {
        use core_rows::scope::Axis;
        use core_scope::disclosure::DisclosureProfile;
        use core_scope::placement::ReleaseRecord;

        let mut core = core_pack::declaration_part();
        core.kinds.extend(core_memory::kinds());
        core.kinds.push(KindDecl::new(
            core_scope::KIND_RELEASE,
            core_scope::TABLE_RELEASE,
            Shape::Table,
        ));
        let tables = Arc::new(put_together(&core, &[]).expect("release tables put together"));
        let (store, mut write) = Store::open_in_memory();
        write.set_kinds(&tables.kinds).expect("the kinds are set");
        let mut v = Vault { store, write, tables };
        let w_a = world("a");
        let proj_a = Place { project: Axis::One(id("proj-a")), ..w_a };
        let proj_b = Place { project: Axis::One(id("proj-b")), ..w_a };
        let stamp = Stamp {
            who: id("owner"),
            when: Moment(50),
            basis: id("receipt"),
            machine: id("this machine"),
        };
        let put_release = |v: &mut Vault, tag: &str, place: Place| {
            let deriv = id(tag);
            let key = RowKey::by_id(core_scope::TABLE_RELEASE, deriv);
            let rec = ReleaseRecord {
                derivative_id: deriv,
                content_hash: id("hash"),
                bound_digest: id("digest"),
                sink: place,
                target_band: level::PUBLIC,
                sources: Vec::new(),
                disclosure_profile: DisclosureProfile::MeetAllReaders,
                presence_notice: false,
            };
            let draft = Draft::of(key.clone(), core_scope::KIND_RELEASE, place, &rec);
            let batch = Batch::new().put(draft);
            v.write.apply(Change::from_batch(batch, &stamp)).expect("release row lands");
            key
        };

        let k_a = put_release(&mut v, "rel-a", proj_a);
        let k_b = put_release(&mut v, "rel-b", proj_b);

        let owner_view = NarrowedView::new(&read(&v), BodyOf::Core, owner(), Vec::new());
        assert!(owner_view.get(&k_b).is_some(), "owner sees release row at proj_b");

        let reader = narrowed_world_reader("bob", w_a, vec![proj_b]);
        let core_view = NarrowedView::new(&read(&v), BodyOf::Core, reader, Vec::new());
        assert!(
            core_view.get(&k_a).is_some(),
            "unnarrowed release row stays visible"
        );
        assert!(
            core_view.get(&k_b).is_none(),
            "narrowed release row is hidden from BodyOf::Core"
        );
    }

    #[test]
    fn sources_seen_reports_withheld_for_row_sourced_from_narrowed_sub_place() {
        use core_rows::memory::{MemoryCalls, SourcesSeen};
        use core_rows::scope::Axis;

        let mut v = vault();
        let w_a = world("a");
        let proj_a = Place { project: Axis::One(id("proj-a")), ..w_a };
        let proj_b = Place { project: Axis::One(id("proj-b")), ..w_a };

        let src_a =
            put(&mut v, owner(), proj_a, level::PUBLIC, "alpha source", "s-a").expect("src a");
        let src_b =
            put(&mut v, owner(), proj_b, level::PUBLIC, "bravo source", "s-b").expect("src b");

        let kind = v.tables.kinds.get(&NOTE).expect("note kind").clone();
        let cx = WriteContext {
            writer: Writer { id: id("owner"), class: WriterClass::Human },
            at: Moment(60),
        };
        let (rid, batch) = core_memory::put_record(
            &view(&v, owner()),
            &kind,
            &cx,
            NewRecord {
                place: proj_a,
                text: "derived note".into(),
                fields: BTreeMap::new(),
                source: Source::UserStated,
                level: level::PUBLIC,
                written_from: vec![src_a, src_b],
                origin: b"derived-note".to_vec(),
                occurred: None,
            },
        )
        .expect("derived note");
        let stamp = Stamp {
            who: id("owner"),
            when: Moment(60),
            basis: id("receipt"),
            machine: id("this machine"),
        };
        v.write.apply(Change::from_batch(batch, &stamp)).expect("derived lands");
        let derived_key = RowKey::by_id(core_rows::memory::TABLE_RECORD, rid.0);

        let reader = narrowed_world_reader("bob", w_a, vec![proj_b]);
        let pack_view = view(&v, reader);
        assert!(pack_view.get(&derived_key).is_none(), "derived row itself stays hidden");
        let snap = v.store.snapshot();
        assert_eq!(
            pack_view.memory().sources_seen(&snap, &derived_key),
            Some(SourcesSeen {
                shown: 1,
                withheld: 1,
                gone: 0,
            }),
            "sources_seen reports narrowed Project B source as withheld"
        );
    }

    #[test]
    fn narrowed_view_enforces_multi_holder_undeclared_plain_band_and_row_readers_isolation() {
        use core_rows::conversation::{
            ConversationBody, ConversationId, SessionId, TABLE_CONVERSATION, TABLE_TURN, TurnBody,
            TurnId, Within, conversation_key, turn_key,
        };
        use core_rows::memory::{Holders, NewEntity};
        use core_rows::readers::Readers;
        use core_rows::scope::Axis;
        use core_scope::disclosure::DisclosureProfile;
        use core_scope::log::History;
        use core_scope::placement::ReleaseRecord;
        use core_scope::roles::RoomRoles;
        use core_scope::room::RoomRoster;
        use core_scope::{
            Actor, ActorKind, KIND_RELEASE, KIND_ROOM_ROSTER, TABLE_RELEASE, TABLE_ROOM,
        };

        const PLAIN_UNDECL: Name = Name::new("notes.plain_undecl");
        const PLAIN_TABLE: Name = Name::new("notes.plain");

        let mut core = core_pack::declaration_part();
        core.kinds.extend(core_memory::kinds());
        core.kinds.push(KindDecl::new(KIND_RELEASE, TABLE_RELEASE, Shape::Table));
        core.kinds.push(KindDecl::new(KIND_ROOM_ROSTER, TABLE_ROOM, Shape::Table));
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
        let plain_undecl = KindDecl::new(PLAIN_UNDECL, PLAIN_TABLE, Shape::Table);
        notes.kinds = vec![note, page, plain_undecl];
        let tables = Arc::new(put_together(&core, &[notes]).expect("test build puts together"));
        let (store, mut write) = Store::open_in_memory();
        write.set_kinds(&tables.kinds).expect("kinds set");
        let mut v = Vault {
            store,
            write,
            tables,
        };

        let w = world("sec-t1-world");
        let other_w = world("sec-t1-other-world");
        let room_place = Place {
            relationship: Axis::One(id("sec-t1-room")),
            ..w
        };
        let family_place = Place {
            facet: Axis::One(id("sec-t1-family")),
            ..w
        };

        let own = owner();
        let alice = person("alice", &[w], level::PRIVATE);
        let bob = person("bob", &[w], level::PRIVATE);
        let carol = person("carol", &[w], level::PRIVATE);
        let carol_sens = person("carol", &[w], level::SENSITIVE);
        let pub_reader = person("pub", &[w], level::PUBLIC);
        let guest_room = person("guest", &[room_place], level::PRIVATE);

        let stamp_of = |who: &str, when: u64, tag: &str| Stamp {
            who: id(who),
            when: Moment(when),
            basis: id(tag),
            machine: id("this machine"),
        };

        // Room roster at room_place containing alice and carol (NOT bob).
        let room_id = id("sec-t1-kept-room");
        let alice_actor = Actor {
            who: id("alice"),
            kind: ActorKind::Human,
        };
        let roster = RoomRoster::make(
            room_id,
            room_place,
            RoomRoles::shipped(),
            &alice_actor,
            Moment(10),
        )
        .expect("room make")
        .roster
        .add(&alice_actor, id("carol"), History::Full, None, Moment(12))
        .expect("carol joins")
        .roster;
        let conv_id = ConversationId::of(&[b"sec-t1-conv"]);
        let conv_key = conversation_key(conv_id);
        let conv_body = ConversationBody {
            person: id("alice"),
            at: Moment(20),
            level: level::PRIVATE,
            within: Some(Within::Room(room_id)),
            kept: Vec::new(),
        };
        let turn_k = turn_key(conv_id, TurnId::of(&[b"sec-t1-turn"]));
        let turn_body = TurnBody {
            conversation: conv_id,
            session: SessionId::of(&[b"sec-t1-sess"]),
            author: id("alice"),
            at: Moment(30),
            follows: None,
            thread: None,
            text: "room kept secret".into(),
            level: level::PRIVATE,
            kept: Vec::new(),
        };
        v.write
            .apply(Change::from_batch(
                Batch::new()
                    .put(Draft::new(
                        RowKey::by_id(TABLE_ROOM, room_id),
                        KIND_ROOM_ROSTER,
                        room_place,
                        roster.to_bytes(),
                    ))
                    .put(
                        Draft::in_form(conv_key, TABLE_CONVERSATION, room_place, &conv_body)
                            .expect("conv draft"),
                    )
                    .put(
                        Draft::in_form(turn_k.clone(), TABLE_TURN, room_place, &turn_body)
                            .expect("turn draft"),
                    ),
                &stamp_of("alice", 30, "kept-setup"),
            ))
            .expect("kept setup applies");

        // --- 1. Multi-holder callers_value enforcement (F-T1-05) ---
        let rk_readers = put(&mut v, alice.clone(), w, level::PRIVATE, "readers note", "r1")
            .expect("readers note");
        let existing_r = v.store.snapshot().get(&rk_readers).expect("row");
        v.write
            .apply(Change::from_batch(
                Batch::new().put(
                    Draft::new(
                        rk_readers.clone(),
                        existing_r.kind,
                        existing_r.place,
                        existing_r.body,
                    )
                        .with_readers(Some(Readers::named([id("alice"), id("carol")]))),
                ),
                &stamp_of("alice", 51, "set-readers"),
            ))
            .expect("set readers");

        let rk_holders = put(&mut v, alice.clone(), w, level::PRIVATE, "holders note", "r2")
            .expect("holders note");
        v.write
            .apply(Change::from_batch(
                Batch::new().put(Draft::of(
                    core_memory::holders_key(&rk_holders),
                    core_rows::memory::KIND_HOLDERS,
                    w,
                    &Holders {
                        named: vec![
                            core_rows::memory::Holder::Person(id("alice")),
                            core_rows::memory::Holder::Person(id("carol")),
                        ],
                    },
                )),
                &stamp_of("alice", 52, "set-holders"),
            ))
            .expect("set holders");

        let rk_sealed_lin = put(&mut v, own.clone(), w, level::PRIVATE, "sealed lineage note", "r3")
            .expect("sealed lineage note");
        let sealed_lin = core_memory::Lineage {
            sealed: Some(core_memory::SealCause::SourceRedacted),
            ..core_memory::Lineage::default()
        };
        v.write
            .apply(Change::from_batch(
                Batch::new().put(Draft::of(
                    core_memory::lineage_key(&rk_sealed_lin),
                    core_rows::memory::KIND_LINEAGE,
                    w,
                    &sealed_lin,
                )),
                &stamp_of("owner", 53, "set-sealed-lin"),
            ))
            .expect("set sealed lin");

        let rk_stamped_sealed =
            put(&mut v, alice.clone(), w, level::SEALED, "alice sealed note", "r4")
                .expect("alice sealed note");

        let judge_view = |primary: Reader, secondary: Vec<Reader>| {
            let judges = vec![true; 1 + secondary.len()];
            NarrowedView::new(&read(&v), BodyOf::Core, primary, secondary)
                .judging_writes_by(&judges)
        };

        // Secondary judge bob denied on readers-field, holders, lineage-sealed, stamped-sealed, and kept-turn.
        let v_alice_bob = judge_view(alice.clone(), vec![bob.clone()]);
        let v_owner_bob = judge_view(own.clone(), vec![bob.clone()]);
        for (label, vw, key) in [
            ("readers_field", &v_alice_bob, &rk_readers),
            ("holders", &v_alice_bob, &rk_holders),
            ("sealed_lineage_alice_bob", &v_alice_bob, &rk_sealed_lin),
            ("sealed_lineage_owner_bob", &v_owner_bob, &rk_sealed_lin),
            ("stamped_sealed_alice_bob", &v_alice_bob, &rk_stamped_sealed),
            ("kept_turn_alice_bob", &v_alice_bob, &turn_k),
        ] {
            let sv = vw
                .callers_value(key)
                .unwrap_or_else(|| {
                    panic!("{label}: callers_value must return Some(nothing), not None")
                });
            assert!(
                sv.sights.is_empty(),
                "{label}: unauthorized secondary judge bob must collapse callers_value to nothing: {sv:?}"
            );
        }

        // Legitimate single- and multi-holder callers_value succeed.
        let v_alice_carol = judge_view(alice.clone(), vec![carol.clone()]);
        let v_alice_only = judge_view(alice.clone(), Vec::new());
        let v_alice_owner = judge_view(alice.clone(), vec![own.clone()]);
        let v_owner_only = judge_view(own.clone(), Vec::new());
        for (label, vw, key) in [
            ("readers_single", &v_alice_only, &rk_readers),
            ("readers_multi", &v_alice_carol, &rk_readers),
            ("holders_multi", &v_alice_carol, &rk_holders),
            ("holders_with_owner", &v_alice_owner, &rk_holders),
            ("sealed_lineage_owner", &v_owner_only, &rk_sealed_lin),
            ("stamped_sealed_alice_owner", &v_alice_owner, &rk_stamped_sealed),
            ("kept_turn_multi", &v_alice_carol, &turn_k),
        ] {
            let sv = vw.callers_value(key).unwrap_or_else(|| panic!("{label}: expected Some"));
            assert!(
                !sv.sights.is_empty(),
                "{label}: legitimate holders must retain non-empty scope: {sv:?}"
            );
        }

        // RunSight refusal on callers_value returns Some(ScopeValue::nothing), never None.
        let v_run_sight = judge_view(alice.clone(), Vec::new()).with_run_sight(run_sight::RunSight {
            places: Some(BTreeSet::from([other_w])),
            frozen_readers: Vec::new(),
            incarnation: id("inc-cut"),
            case_sources: None,
        });
        let cut_sv = v_run_sight
            .callers_value(&rk_readers)
            .expect("run_sight refusal must return Some(nothing), not None");
        assert!(cut_sv.sights.is_empty());

        // --- 2. Undeclared own-pack plain tables & version_readable_by (F-T1-08) ---
        let put_plain = |v: &mut Vault, tag: &str, place: Place| -> RowKey {
            let k = RowKey::by_id(PLAIN_TABLE, id(tag));
            v.write
                .apply(Change::from_batch(
                    Batch::new().put(Draft::new(
                        k.clone(),
                        PLAIN_UNDECL,
                        place,
                        b"plain-body".to_vec(),
                    )),
                    &stamp_of("alice", 60, tag),
                ))
                .expect("put plain");
            k
        };

        let pk_clean = put_plain(&mut v, "plain-clean", w);
        let pk_redacted = put_plain(&mut v, "plain-redacted", w);
        let pk_bad_mark = put_plain(&mut v, "plain-bad-mark", w);
        let pk_bad_lin = put_plain(&mut v, "plain-bad-lin", w);
        let pk_sealed = put_plain(&mut v, "plain-sealed", w);
        let pk_held = put_plain(&mut v, "plain-held", w);
        let pk_kept = put_plain(&mut v, "plain-kept", room_place);

        let mut kept_lin = core_memory::Lineage::default();
        kept_lin.written_from.insert(turn_k.clone());
        kept_lin.sources.insert(
            turn_k.clone(),
            SourceMark::Seen {
                place: room_place,
                written: Moment(30),
                level: level::PRIVATE,
            },
        );
        v.write
            .apply(Change::from_batch(
                Batch::new()
                    .put(Draft::of(
                        core_memory::mark_key_of(&pk_redacted),
                        core_memory::shapes::KIND_REDACTION_MARK,
                        w,
                        &core_memory::Mark::Redacted { at: Moment(61) },
                    ))
                    .put(Draft::new(
                        core_memory::mark_key_of(&pk_bad_mark),
                        core_memory::shapes::KIND_REDACTION_MARK,
                        w,
                        vec![0xff; 5],
                    ))
                    .put(Draft::new(
                        core_memory::lineage_key(&pk_bad_lin),
                        core_rows::memory::KIND_LINEAGE,
                        w,
                        vec![0xff; 3],
                    ))
                    .put(Draft::of(
                        core_memory::lineage_key(&pk_sealed),
                        core_rows::memory::KIND_LINEAGE,
                        w,
                        &sealed_lin,
                    ))
                    .put(Draft::of(
                        core_memory::holders_key(&pk_held),
                        core_rows::memory::KIND_HOLDERS,
                        w,
                        &Holders::of_writer(id("alice")),
                    ))
                    .put(Draft::of(
                        core_memory::lineage_key(&pk_kept),
                        core_rows::memory::KIND_LINEAGE,
                        room_place,
                        &kept_lin,
                    )),
                &stamp_of("owner", 62, "plain-side-rows"),
            ))
            .expect("plain side rows");

        let pack_alice = view(&v, alice.clone());
        let pack_bob = view(&v, bob.clone());
        let pack_carol_sens = view(&v, carol_sens.clone());
        let pack_owner = view(&v, own.clone());

        assert!(
            pack_alice.get(&pk_clean).is_some(),
            "clean own-pack undeclared row stays readable"
        );
        assert!(pack_alice.get(&pk_redacted).is_none(), "redacted undeclared plain row denied");
        assert!(
            pack_owner.get(&pk_redacted).is_none(),
            "redacted undeclared plain row denied even to owner"
        );
        assert!(pack_alice.get(&pk_bad_mark).is_none(), "unproved mark denied");
        assert!(pack_owner.get(&pk_bad_mark).is_none(), "unproved mark denied even to owner");
        assert!(pack_alice.get(&pk_bad_lin).is_none(), "unreadable lineage denied");
        assert!(pack_owner.get(&pk_bad_lin).is_none(), "unreadable lineage denied even to owner");
        assert!(
            pack_alice.get(&pk_sealed).is_none(),
            "sealed undeclared plain row denied to non-owner"
        );
        assert!(
            pack_owner.get(&pk_sealed).is_some(),
            "owner opens source-redacted sealed plain row"
        );
        assert!(pack_alice.get(&pk_held).is_none(), "held undeclared plain row fails closed");
        assert!(
            pack_bob.get(&pk_kept).is_none(),
            "off-roster reader denied kept-derived undeclared plain row"
        );
        assert!(
            pack_carol_sens.get(&pk_kept).is_some(),
            "rostered reader at band reads kept-derived undeclared plain row"
        );

        // Stamped word-band undeclared plain rows for version_readable_by.
        let pk_wb_priv = RowKey::by_id(PLAIN_TABLE, id("plain-wb-priv"));
        let mut wb_priv_batch =
            Batch::new().put(Draft::new(pk_wb_priv.clone(), PLAIN_UNDECL, w, b"priv".to_vec()));
        let wb_priv_stamp = stamp_of("owner", 63, "wb-priv");
        core_memory::seal_word_band(
            &v.store.snapshot(),
            &mut wb_priv_batch,
            &pk_wb_priv,
            &wb_priv_stamp,
            level::PRIVATE,
        )
        .expect("seal PRIVATE word band");
        v.write
            .apply(Change::from_batch(wb_priv_batch, &wb_priv_stamp))
            .expect("apply wb-priv");

        let pk_wb_sealed = RowKey::by_id(PLAIN_TABLE, id("plain-wb-sealed"));
        let mut wb_sealed_batch =
            Batch::new().put(Draft::new(pk_wb_sealed.clone(), PLAIN_UNDECL, w, b"sealed".to_vec()));
        let wb_sealed_stamp = stamp_of("owner", 64, "wb-sealed");
        core_memory::seal_word_band(
            &v.store.snapshot(),
            &mut wb_sealed_batch,
            &pk_wb_sealed,
            &wb_sealed_stamp,
            level::SEALED,
        )
        .expect("seal SEALED word band");
        v.write
            .apply(Change::from_batch(wb_sealed_batch, &wb_sealed_stamp))
            .expect("apply wb-sealed");

        let snap = v.store.snapshot();
        let vr = |readers: &[Reader], key: &RowKey, judged: Option<Place>| {
            let row = snap.get(key).expect("row stands");
            version_readable_by(&snap, &v.tables, readers, key, key, &row, judged)
        };
        assert!(
            !vr(std::slice::from_ref(&pub_reader), &pk_clean, None),
            "unstamped undeclared plain version is UNSTAMPED (SENSITIVE), never PUBLIC"
        );
        assert!(
            vr(std::slice::from_ref(&carol_sens), &pk_clean, None),
            "SENSITIVE reader reads unstamped undeclared plain version"
        );
        assert!(
            !vr(std::slice::from_ref(&pub_reader), &pk_wb_priv, None),
            "PUBLIC reader denied PRIVATE-stamped undeclared plain version"
        );
        assert!(
            vr(std::slice::from_ref(&alice), &pk_wb_priv, None),
            "PRIVATE reader reads PRIVATE-stamped undeclared plain version"
        );
        assert!(
            !vr(std::slice::from_ref(&alice), &pk_wb_sealed, Some(w)),
            "SEALED-stamped undeclared plain version denied to non-owner even inside judged_place"
        );
        assert!(
            vr(std::slice::from_ref(&own), &pk_wb_sealed, Some(w)),
            "Owner opens SEALED-stamped undeclared plain version"
        );
        for (label, key) in [
            ("redacted", &pk_redacted),
            ("bad_mark", &pk_bad_mark),
            ("bad_lin", &pk_bad_lin),
            ("sealed_lin", &pk_sealed),
            ("held", &pk_held),
        ] {
            assert!(
                !vr(std::slice::from_ref(&own), key, Some(w)),
                "version_readable_by must fail closed on {label}"
            );
        }
        assert!(
            !vr(std::slice::from_ref(&bob), &pk_kept, Some(room_place)),
            "version_readable_by denies off-roster reader on kept-derived undeclared plain row"
        );

        // --- 3. row.readers Tier-B & shared-index isolation + TABLE_RELEASE target_band (F-T1-09) ---
        let rk_idx_readers = put(
            &mut v,
            own.clone(),
            w,
            level::PRIVATE,
            "quartz readers indexed",
            "idx-r",
        )
        .expect("idx readers");
        let rk_idx_plain = put(
            &mut v,
            own.clone(),
            w,
            level::PRIVATE,
            "quartz plain indexed",
            "idx-p",
        )
        .expect("idx plain");
        let posting = |key: &RowKey| {
            ix::posting_key(&ix::term_id("quartz"), &ix::encode_row_key(key))
        };
        assert!(
            view(&v, own.clone()).get(&posting(&rk_idx_readers)).is_some(),
            "posting stands before row.readers is set"
        );
        let idx_row = v.store.snapshot().get(&rk_idx_readers).expect("idx row");
        v.write
            .apply(Change::from_batch(
                Batch::new().put(
                    Draft::new(rk_idx_readers.clone(), idx_row.kind, idx_row.place, idx_row.body)
                        .with_readers(Some(Readers::named([id("owner"), id("alice")]))),
                ),
                &stamp_of("owner", 70, "idx-add-readers"),
            ))
            .expect("rewrite with readers");
        let after_idx = view(&v, own.clone());
        assert_eq!(
            after_idx.get(&posting(&rk_idx_readers)),
            None,
            "row with row.readers must have no shared index posting given, even to owner"
        );
        assert!(
            after_idx.get(&posting(&rk_idx_plain)).is_some(),
            "control row without row.readers stays indexed"
        );
        assert_eq!(
            search(&after_idx, "quartz")
                .into_iter()
                .map(|(k, _)| k)
                .collect::<Vec<_>>(),
            vec![rk_idx_plain]
        );

        // Tier-B isolation under OwnerPresentTierB with proved Owner + room-only guest.
        let rk_fam_plain = put(
            &mut v,
            own.clone(),
            family_place,
            level::PRIVATE,
            "family tier b control",
            "tb-ctrl",
        )
        .expect("fam plain");
        let rk_fam_readers = put(
            &mut v,
            own.clone(),
            family_place,
            level::PRIVATE,
            "family readers tier a",
            "tb-rdr",
        )
        .expect("fam readers");
        let fam_r = v.store.snapshot().get(&rk_fam_readers).expect("fam r");
        v.write
            .apply(Change::from_batch(
                Batch::new().put(
                    Draft::new(rk_fam_readers.clone(), fam_r.kind, fam_r.place, fam_r.body)
                        .with_readers(Some(Readers::named([id("owner"), id("guest")]))),
                ),
                &stamp_of("owner", 71, "fam-set-readers"),
            ))
            .expect("fam set readers");

        // Document entity at family_place whose entity row has readers == None, but a document edit
        // row carries row.readers.is_some() -> excluded from Tier B.
        let page_kind = v.tables.kinds.get(&PAGE).expect("page kind").clone();
        let wcx = WriteContext {
            writer: Writer {
                id: id("owner"),
                class: WriterClass::Human,
            },
            at: Moment(72),
        };
        let (doc_entity, doc_batch) = core_memory::put_entity_with_document(
            &v.store.snapshot(),
            &|_: &RowKey| true,
            &page_kind,
            &wcx,
            NewEntity {
                origin: b"sec-t1-doc".to_vec(),
                place: family_place,
                label: "tier b doc".into(),
                fields: BTreeMap::new(),
                level: level::PRIVATE,
                document: Some("initial text".into()),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("doc entity");
        v.write
            .apply(Change::from_batch(doc_batch, &stamp_of("owner", 72, "doc-init")))
            .expect("apply doc");
        let doc_ekey = core_memory::entity_key(doc_entity);
        let doc_edits = v
            .store
            .snapshot()
            .scan(&core_memory::shapes::TABLE_DOCUMENT, &doc_entity.0.to_stored());
        assert!(!doc_edits.is_empty(), "document edit row exists");
        let (edit_k, edit_row) = doc_edits[0].clone();
        v.write
            .apply(Change::from_batch(
                Batch::new().put(
                    Draft::new(
                        RowKey::new(core_memory::shapes::TABLE_DOCUMENT, edit_k),
                        edit_row.kind,
                        edit_row.place,
                        edit_row.body,
                    )
                    .with_readers(Some(Readers::named([id("owner"), id("guest")]))),
                ),
                &stamp_of("owner", 73, "doc-edit-readers"),
            ))
            .expect("rewrite doc edit with readers");

        // TABLE_RELEASE rows: target_band PRIVATE (Tier B ok), RESTRICTED/SEALED/corrupt (refused).
        let make_release = |tag: &str, band: u8| -> (RowKey, Draft) {
            let did = id(tag);
            let key = RowKey::by_id(TABLE_RELEASE, did);
            let rec = ReleaseRecord {
                derivative_id: did,
                content_hash: id("ch"),
                bound_digest: id("bd"),
                sink: family_place,
                target_band: band,
                sources: Vec::new(),
                disclosure_profile: DisclosureProfile::OwnerPresentTierB,
                presence_notice: false,
            };
            (key.clone(), Draft::of(key, KIND_RELEASE, family_place, &rec))
        };
        let (rel_priv_k, rel_priv_d) = make_release("rel-priv", level::PRIVATE);
        let (rel_rest_k, rel_rest_d) = make_release("rel-rest", level::RESTRICTED);
        let (rel_seal_k, rel_seal_d) = make_release("rel-seal", level::SEALED);
        let rel_bad_k = RowKey::by_id(TABLE_RELEASE, id("rel-bad"));
        let rel_bad_d = Draft::new(rel_bad_k.clone(), KIND_RELEASE, family_place, vec![0xff; 3]);
        v.write
            .apply(Change::from_batch(
                Batch::new()
                    .put(rel_priv_d)
                    .put(rel_rest_d)
                    .put(rel_seal_d)
                    .put(rel_bad_d),
                &stamp_of("owner", 74, "releases"),
            ))
            .expect("apply releases");

        let vd_proved = ViewerDisclosure {
            profile: DisclosureProfile::OwnerPresentTierB,
            holders: vec![own.clone()],
            proved_audience: vec![own.clone(), guest_room.clone()],
            narrowing_audience: Vec::new(),
            at: Moment(100),
            scope_of: own.id(),
        };
        let tb_view = NarrowedView::new(
            &read(&v),
            BodyOf::Pack(NOTES),
            own.clone(),
            vec![own.clone(), guest_room],
        )
        .with_viewer_disclosure(vd_proved);

        assert!(
            tb_view.get(&rk_fam_plain).is_some(),
            "control row without row.readers still passes Tier B under OwnerPresentTierB"
        );
        assert!(
            tb_view.get(&rk_fam_readers).is_none(),
            "row with row.readers.is_some() is excluded from Tier B"
        );
        let doc_erow = v.store.snapshot().get(&doc_ekey).expect("doc entity row");
        assert!(
            !tb_view.row_is_proved_tier_b(&doc_ekey, &doc_erow),
            "entity with a row.readers document edit is excluded from Tier B"
        );
        assert!(
            tb_view.get(&doc_ekey).is_none(),
            "entity with a row.readers document edit is not served via Tier B"
        );

        let snap_final = v.store.snapshot();
        assert!(
            tb_view.row_is_proved_tier_b(&rel_priv_k, &snap_final.get(&rel_priv_k).unwrap()),
            "TABLE_RELEASE with target_band PRIVATE passes Tier B"
        );
        assert!(
            !tb_view.row_is_proved_tier_b(&rel_rest_k, &snap_final.get(&rel_rest_k).unwrap()),
            "TABLE_RELEASE with target_band RESTRICTED fails Tier B"
        );
        assert!(
            !tb_view.row_is_proved_tier_b(&rel_seal_k, &snap_final.get(&rel_seal_k).unwrap()),
            "TABLE_RELEASE with target_band SEALED fails Tier B"
        );
        assert!(
            !tb_view.row_is_proved_tier_b(&rel_bad_k, &snap_final.get(&rel_bad_k).unwrap()),
            "TABLE_RELEASE with corrupt body fails closed in Tier B"
        );
    }


    #[test]
    fn nested_weighs_returns_prior_active_state_and_preserves_outer_depth() {
        let v = vault();
        let view = NarrowedView::new(&read(&v), BodyOf::Core, owner(), Vec::new());
        assert!(!view.weighs(true));
        assert_eq!(view.weighing.get(), 1);
        assert!(view.weighs(true));
        assert_eq!(view.weighing.get(), 2);
        assert!(view.weighs(false));
        assert_eq!(view.weighing.get(), 1);
        assert!(view.weighs(false));
        assert_eq!(view.weighing.get(), 0);
        assert!(!view.weighs(false));
        assert_eq!(view.weighing.get(), 0);
    }

    #[test]
    fn core_view_bound_to_every_reader_search_words_excludes_hidden_facets_from_hits_and_scores() {
        let ann = || person("ann", &[world("a")], level::PRIVATE);
        let visible = [
            ("the harbour lights", "v1"),
            ("harbour cranes and harbour gulls", "v2"),
            ("a quiet street", "v3"),
        ];
        let mut with = vault();
        let mut without = vault();
        for v in [&mut with, &mut without] {
            for (text, origin) in visible {
                put(v, owner(), world("a"), level::PRIVATE, text, origin).expect("visible row");
            }
        }
        let hidden_world = put(
            &mut with,
            owner(),
            world("b"),
            level::PRIVATE,
            "harbour of another world",
            "h1",
        )
        .expect("other world row");
        let hidden_band = put(
            &mut with,
            owner(),
            world("a"),
            level::RESTRICTED,
            "harbour above her floor",
            "h2",
        )
        .expect("above floor row");

        assert!(
            with.store.snapshot().word_index().is_some(),
            "packed word index is active on with"
        );
        assert!(
            without.store.snapshot().word_index().is_some(),
            "packed word index is active on without"
        );

        let owner_scope = ScopeValue {
            reader: id("owner"),
            at: Moment(100),
            sights: vec![
                Sight {
                    place: world("a"),
                    window: Window::ALWAYS,
                    floor: level::SEALED,
                },
                Sight {
                    place: world("b"),
                    window: Window::ALWAYS,
                    floor: level::SEALED,
                },
            ],
        };
        let query = Query {
            words: Some("harbour".into()),
            vector: None,
            vector_space: None,
            tables: vec![core_rows::memory::TABLE_RECORD],
            limit: 10,
            inside: Vec::new(),
        };
        let bits = |hits: Vec<core_rows::memory::Hit>| -> Vec<(RowKey, u32)> {
            hits.into_iter()
                .map(|h| (h.row, h.score.to_bits()))
                .collect()
        };

        let bound_with = NarrowedView::new(&read(&with), BodyOf::Core, owner(), vec![ann()])
            .core_rows_seen_by_every_reader();
        let bound_without = NarrowedView::new(&read(&without), BodyOf::Core, owner(), vec![ann()])
            .core_rows_seen_by_every_reader();

        let hits_with = bits(core_memory::index::search(&bound_with, &owner_scope, &query));
        let hits_without = bits(core_memory::index::search(
            &bound_without,
            &owner_scope,
            &query,
        ));
        assert!(
            bound_with
                .find_words(&query, Some(&owner_scope), &mut |_| true)
                .is_some(),
            "packed word-index walk_words path runs for core view"
        );
        assert_eq!(hits_with.len(), 2, "ann sees both matching rows in world a");
        assert_eq!(
            hits_with, hits_without,
            "hidden facets neither appear in hits nor perturb BM25 scores"
        );

        let served_with: BTreeSet<RowKey> =
            bound_with.served().into_iter().map(|s| s.key).collect();
        let served_without: BTreeSet<RowKey> =
            bound_without.served().into_iter().map(|s| s.key).collect();
        assert_eq!(
            served_with, served_without,
            "served rows match the vault without hidden rows"
        );
        assert!(
            bound_with.served().iter().all(|s| {
                s.place == world("a") && s.key != hidden_world && s.key != hidden_band
            }),
            "no hidden row is served"
        );
        let hidden_shown = [shown_id(&hidden_world), shown_id(&hidden_band)];
        assert!(
            bound_with.shown().iter().all(|s| {
                s.place == world("a")
                    && s.level <= level::PRIVATE
                    && !hidden_shown.contains(&s.row)
            }),
            "no hidden row is shown"
        );

        let mut late = person("late", &[world("a")], level::PRIVATE);
        let Reader::Value(scope) = &mut late else {
            unreachable!()
        };
        scope.sights[0].window.from = Some(Moment(51)); // `put` stamped rows at Moment(50).
        let bound_late = NarrowedView::new(&read(&with), BodyOf::Core, owner(), vec![late])
            .core_rows_seen_by_every_reader();
        assert!(
            core_memory::index::search(&bound_late, &owner_scope, &query).is_empty(),
            "time-windowed audience member sees zero hits"
        );
        assert!(
            bound_late.served().is_empty(),
            "time-windowed search serves nothing"
        );

        let plain_with = NarrowedView::new(&read(&with), BodyOf::Core, owner(), vec![ann()]);
        let plain_hits = core_memory::index::search(&plain_with, &owner_scope, &query);
        assert_eq!(
            plain_hits.len(),
            4,
            "unnarrowed core view still sees all matching rows"
        );
        assert!(plain_hits.iter().any(|h| h.row == hidden_world));
        assert!(plain_hits.iter().any(|h| h.row == hidden_band));
    }

    #[test]
    fn kept_sum_key_separates_core_every_reader_and_packs_on_the_way() {
        use core_rows::readers::Readers;

        let mut v = vault();
        let in_a = put(
            &mut v,
            owner(),
            world("a"),
            level::PRIVATE,
            "world a record",
            "k1",
        )
        .expect("world a row");
        let in_b = put(
            &mut v,
            owner(),
            world("b"),
            level::PRIVATE,
            "world b record",
            "k2",
        )
        .expect("world b row");
        let base = v.store.snapshot();
        for key in [&in_a, &in_b] {
            let row = base.get(key).expect("written row");
            let held = Draft::new(key.clone(), row.kind, row.place, row.body)
                .with_readers(Some(Readers::named([id("owner"), id("ann")])));
            v.write
                .apply(Change::from_batch(Batch::new().put(held), &row.stamp))
                .expect("mark row held");
        }

        let rs = read(&v);
        let ann = || person("ann", &[world("a")], level::PRIVATE);

        let plain_1 = NarrowedView::new(&rs, BodyOf::Core, owner(), vec![ann()]);
        assert_eq!(plain_1.kept(b"sum.test"), None);
        let plain_rows = plain_1.scan(&core_rows::memory::TABLE_RECORD, b"");
        assert_eq!(plain_rows.len(), 2, "plain core view scans both rows");
        let plain_1_served: BTreeSet<RowKey> =
            plain_1.served().into_iter().map(|s| s.key).collect();
        assert_eq!(plain_1_served, BTreeSet::from([in_a.clone(), in_b.clone()]));
        plain_1.keep(b"sum.test", b"plain:2");

        let narrowed_1 = NarrowedView::new(&rs, BodyOf::Core, owner(), vec![ann()])
            .core_rows_seen_by_every_reader();
        assert_eq!(
            narrowed_1.kept(b"sum.test"),
            None,
            "narrowed core view misses plain core kept sum"
        );
        assert!(
            narrowed_1.served().is_empty(),
            "cache miss does not replay hidden world b row into served"
        );
        let narrowed_rows = narrowed_1.scan(&core_rows::memory::TABLE_RECORD, b"");
        assert_eq!(narrowed_rows.len(), 1, "narrowed core view scans only world a");
        assert_eq!(narrowed_rows[0].0, in_a.key);
        narrowed_1.keep(b"sum.test", b"narrowed:1");

        let narrowed_2 = NarrowedView::new(&rs, BodyOf::Core, owner(), vec![ann()])
            .core_rows_seen_by_every_reader();
        assert_eq!(
            narrowed_2.kept(b"sum.test"),
            Some(b"narrowed:1".to_vec()),
            "second narrowed core view hits narrowed kept sum"
        );
        let narrowed_2_served: Vec<RowKey> =
            narrowed_2.served().into_iter().map(|s| s.key).collect();
        assert_eq!(
            narrowed_2_served,
            vec![in_a.clone()],
            "narrowed hit replays only world a row into served"
        );

        let plain_2 = NarrowedView::new(&rs, BodyOf::Core, owner(), vec![ann()]);
        assert_eq!(
            plain_2.kept(b"sum.test"),
            Some(b"plain:2".to_vec()),
            "second plain core view still hits plain kept sum"
        );
        let plain_2_served: BTreeSet<RowKey> =
            plain_2.served().into_iter().map(|s| s.key).collect();
        assert_eq!(plain_2_served, BTreeSet::from([in_a, in_b]));

        let pack_0 = NarrowedView::new(&rs, BodyOf::Pack(NOTES), owner(), vec![ann()])
            .with_packs_on_the_way(&[false, false]);
        assert_eq!(pack_0.kept(b"sum.packs"), None);
        let _ = pack_0.scan(&core_rows::memory::TABLE_RECORD, b"");
        pack_0.keep(b"sum.packs", b"packs:0");

        let pack_1 = NarrowedView::new(&rs, BodyOf::Pack(NOTES), owner(), vec![ann()])
            .with_packs_on_the_way(&[false, true]);
        assert_eq!(
            pack_1.kept(b"sum.packs"),
            None,
            "pack view with different packs_on_the_way misses cached sum"
        );
        let _ = pack_1.scan(&core_rows::memory::TABLE_RECORD, b"");
        pack_1.keep(b"sum.packs", b"packs:1");

        let pack_0_again = NarrowedView::new(&rs, BodyOf::Pack(NOTES), owner(), vec![ann()])
            .with_packs_on_the_way(&[false, false]);
        assert_eq!(
            pack_0_again.kept(b"sum.packs"),
            Some(b"packs:0".to_vec()),
            "subsequent [false, false] pack view hits only its own sum"
        );

        let pack_1_again = NarrowedView::new(&rs, BodyOf::Pack(NOTES), owner(), vec![ann()])
            .with_packs_on_the_way(&[false, true]);
        assert_eq!(
            pack_1_again.kept(b"sum.packs"),
            Some(b"packs:1".to_vec()),
            "subsequent [false, true] pack view hits only its own sum"
        );
    }
    #[test]
    fn sub_place_narrowing_hold_fixes_claim_target_entity_excluded_and_unnarrowed_sibling() {
        use core_rows::memory::{MemoryCalls, NewClaim, NewEntity, Stake, TABLE_CLAIM};
        use core_rows::scope::Axis;

        const CLAIM_KIND: Name = Name::new("notes.claim");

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
        let claim_kind = KindDecl::new(CLAIM_KIND, TABLE_CLAIM, Shape::Claim);
        notes.kinds = vec![note, page.clone(), claim_kind.clone()];
        let tables = Arc::new(put_together(&core, &[notes]).expect("claim test build"));
        let (store, mut write) = Store::open_in_memory();
        write.set_kinds(&tables.kinds).expect("kinds set");
        let mut v = Vault {
            store,
            write,
            tables,
        };

        let w_a = world("a");
        let proj_a = Place {
            project: Axis::One(id("proj-a")),
            ..w_a
        };
        let proj_b = Place {
            project: Axis::One(id("proj-b")),
            ..w_a
        };
        let proj_c = Place {
            project: Axis::One(id("proj-c")),
            ..w_a
        };

        let cx = WriteContext {
            writer: Writer {
                id: id("owner"),
                class: WriterClass::Human,
            },
            at: Moment(10),
        };
        let stamp = |when: u64| Stamp {
            who: id("owner"),
            when: Moment(when),
            basis: id("receipt"),
            machine: id("this machine"),
        };

        let src_a = put(
            &mut v,
            owner(),
            proj_a,
            level::PUBLIC,
            "alpha source",
            "src-a",
        )
        .expect("src_a");

        // Entity E at narrowed Project B; claim C at parent World A WITHOUT E in written_from.
        let (e_b, b_eb) = core_memory::put_entity_with_document(
            &v.store.snapshot(),
            &|_: &RowKey| true,
            &page,
            &cx,
            NewEntity {
                origin: b"entity-b".to_vec(),
                place: proj_b,
                label: "secret entity b".into(),
                fields: BTreeMap::new(),
                level: level::PUBLIC,
                document: None,
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("entity at proj_b");
        v.write
            .apply(Change::from_batch(b_eb, &stamp(20)))
            .expect("e_b lands");

        let (cid_b, b_cb) = core_memory::state_claim(
            &v.store.snapshot(),
            &claim_kind,
            &cx,
            NewClaim {
                subject: e_b,
                predicate: Name::new("notes.status"),
                value: "active".into(),
                holds: Window::ALWAYS,
                place: w_a,
                source: Source::UserStated,
                stake: Stake::Ordinary,
                level: level::PUBLIC,
                written_from: vec![src_a],
                origin: b"claim-on-b".to_vec(),
            },
        )
        .expect("claim on e_b at w_a");
        v.write
            .apply(Change::from_batch(b_cb, &stamp(30)))
            .expect("c_b lands");
        let c_b_key = core_memory::claim_key(e_b, cid_b);

        // Entity E2 at unnarrowed Project A; claim C2 at unnarrowed sibling Project C.
        let (e_a, b_ea) = core_memory::put_entity_with_document(
            &v.store.snapshot(),
            &|_: &RowKey| true,
            &page,
            &cx,
            NewEntity {
                origin: b"entity-a".to_vec(),
                place: proj_a,
                label: "open entity a".into(),
                fields: BTreeMap::new(),
                level: level::PUBLIC,
                document: None,
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("entity at proj_a");
        v.write
            .apply(Change::from_batch(b_ea, &stamp(40)))
            .expect("e_a lands");

        let (cid_a, b_ca) = core_memory::state_claim(
            &v.store.snapshot(),
            &claim_kind,
            &cx,
            NewClaim {
                subject: e_a,
                predicate: Name::new("notes.status"),
                value: "open".into(),
                holds: Window::ALWAYS,
                place: proj_c,
                source: Source::UserStated,
                stake: Stake::Ordinary,
                level: level::PUBLIC,
                written_from: Vec::new(),
                origin: b"claim-on-a".to_vec(),
            },
        )
        .expect("claim on e_a at proj_c");
        v.write
            .apply(Change::from_batch(b_ca, &stamp(50)))
            .expect("c_a lands");
        let c_a_key = core_memory::claim_key(e_a, cid_a);

        let reader = narrowed_world_reader("bob", w_a, vec![proj_b]);
        let Reader::Narrowed(ref nr) = reader else {
            panic!("expected Reader::Narrowed");
        };
        let snap = v.store.snapshot();
        let c_b_row = snap.get(&c_b_key).expect("c_b row");
        let c_a_row = snap.get(&c_a_key).expect("c_a row");

        // Excluded target entity: withheld across content_row_checks, value_for_own_row_in,
        // callers_value, NarrowedView (Pack & Core), and sources_seen.
        assert!(!nr.admits_content_row_in(&snap, &c_b_key, &c_b_row));
        assert!(
            nr.value_for_content_row_in(&snap, &c_b_key, &c_b_row)
                .sights
                .is_empty()
        );
        assert!(
            nr.value_for_own_row_in(&snap, &c_b_key, &c_b_row)
                .sights
                .is_empty()
        );

        let pack_view = view(&v, reader.clone());
        let core_view = NarrowedView::new(&read(&v), BodyOf::Core, reader.clone(), Vec::new());
        assert!(pack_view.get(&c_b_key).is_none());
        assert!(core_view.get(&c_b_key).is_none());
        assert!(
            core_view
                .callers_value(&c_b_key)
                .expect("callers_value for c_b")
                .sights
                .is_empty()
        );
        assert_eq!(
            pack_view.memory().sources_seen(&snap, &c_b_key),
            None,
            "sources_seen must not leak counts for a claim targeting a narrowed entity"
        );

        // Unnarrowed sibling entity + claim: admitted by value_for_content_row_in and NarrowedView.
        assert!(nr.admits_content_row_in(&snap, &c_a_key, &c_a_row));
        let c_a_scope = nr.value_for_content_row_in(&snap, &c_a_key, &c_a_row);
        assert!(core_memory::read_row_by_one_reader(&snap, &c_a_scope, &c_a_key).is_some());
        assert!(pack_view.get(&c_a_key).is_some());
        assert!(core_view.get(&c_a_key).is_some());
    }

    #[test]
    fn sub_place_narrowing_hold_fixes_core_entity_visible_doc_withheld_shared_index_and_write_view()
    {
        use core_rows::document::DocumentId;
        use core_rows::memory::NewEntity;
        use core_rows::scope::Axis;

        let mut v = vault();
        let kind = v.tables.kinds.get(&PAGE).expect("page kind").clone();
        let w_a = world("a");
        let w_b = world("b");
        let proj_a = Place {
            project: Axis::One(id("proj-a")),
            ..w_a
        };
        let proj_b = Place {
            project: Axis::One(id("proj-b")),
            ..w_a
        };
        let cx = WriteContext {
            writer: Writer {
                id: id("owner"),
                class: WriterClass::Human,
            },
            at: Moment(10),
        };
        let stamp = |when: u64| Stamp {
            who: id("owner"),
            when: Moment(when),
            basis: id("receipt"),
            machine: id("this machine"),
        };

        // 2a: Entity at unnarrowed Project A with edit sourced from narrowed Project B.
        let (e_doc, b_e) = core_memory::put_entity_with_document(
            &v.store.snapshot(),
            &|_: &RowKey| true,
            &kind,
            &cx,
            NewEntity {
                origin: b"doc-entity-visible".to_vec(),
                place: proj_a,
                label: "visible entity withheld doc".into(),
                fields: BTreeMap::new(),
                level: level::PUBLIC,
                document: Some("public intro".into()),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("doc entity");
        v.write
            .apply(Change::from_batch(b_e, &stamp(10)))
            .expect("entity lands");
        let src_b = put(
            &mut v,
            owner(),
            proj_b,
            level::PUBLIC,
            "secret bravo",
            "src-b",
        )
        .expect("src_b");
        let b_edit = core_memory::edit_document(
            &v.store.snapshot(),
            &kind,
            &cx,
            e_doc,
            core_memory::DocumentChange {
                offset: 12,
                remove: 0,
                insert: " + bravo".into(),
                source: Source::UserStated,
                written_from: vec![src_b.clone()],
            },
        )
        .expect("edit with narrowed source");
        v.write
            .apply(Change::from_batch(b_edit, &stamp(20)))
            .expect("edit lands");

        // 2b: Shared index rows (`TABLE_COUNT` and `TABLE_VECTOR_NODE`).
        let count_key = RowKey::new(ix::TABLE_COUNT, b"count-row".to_vec());
        let count_body = ix::WordCount {
            table: core_rows::memory::TABLE_ENTITY,
            place: w_a,
            level: level::PUBLIC,
            sources: Vec::new(),
            documents: 1,
            length: 5,
        };
        let vnode_key = RowKey::new(ix::TABLE_VECTOR_NODE, b"vnode-row".to_vec());
        let vnode_body = ix::NodeEntry {
            neighbours: Vec::new(),
        };
        v.write
            .apply(Change::from_batch(
                Batch::new()
                    .put(Draft::of(
                        count_key.clone(),
                        ix::TABLE_COUNT,
                        w_a,
                        &count_body,
                    ))
                    .put(Draft::of(
                        vnode_key.clone(),
                        ix::TABLE_VECTOR_NODE,
                        w_a,
                        &vnode_body,
                    )),
                &stamp(30),
            ))
            .expect("shared index rows land");

        // 2c: Non-narrowing rows (`level::SEALED` by another actor at proj_a, and other-world w_b).
        let k_sealed = put(
            &mut v,
            owner(),
            proj_a,
            level::SEALED,
            "owner sealed",
            "k-sealed",
        )
        .expect("sealed row");
        let k_other_world = put(
            &mut v,
            owner(),
            w_b,
            level::PUBLIC,
            "other world row",
            "k-world-b",
        )
        .expect("other world row");

        let reader = narrowed_world_reader("bob", w_a, vec![proj_b]);
        let core_scope = reader.value_for_core_context(&w_a);
        let core_view = NarrowedView::new(&read(&v), BodyOf::Core, reader.clone(), Vec::new());
        let bound_view = NarrowedView::new(&read(&v), BodyOf::Core, reader, Vec::new())
            .core_rows_seen_by_every_reader();

        // 2a assertions: entity stays visible while document is withheld whole (never Some("")).
        let ekey = core_memory::entity_key(e_doc);
        assert!(
            core_view.get(&ekey).is_some(),
            "unnarrowed entity row stays visible"
        );
        assert!(core_memory::read_row(&core_view, &core_scope, &ekey).is_some());
        assert!(!core_view.document_admitted(e_doc));
        assert!(!crate::overlay::Overlay::new(&core_view).document_admitted(e_doc));
        assert_eq!(
            core_memory::read_document(&core_view, &core_scope, e_doc),
            None
        );
        assert_eq!(
            core_memory::read_document_at(&core_view, &core_scope, DocumentId::head(e_doc), None),
            None
        );
        assert!(
            core_view
                .scan(&core_memory::shapes::TABLE_DOCUMENT, &e_doc.0.to_stored())
                .is_empty(),
            "TABLE_DOCUMENT rows stay hidden on raw scans"
        );

        // 2b assertions: shared index tables remain readable in BodyOf::Core.
        assert!(
            core_view.get(&count_key).is_some(),
            "TABLE_COUNT readable in core_view"
        );
        assert!(
            core_view.get(&vnode_key).is_some(),
            "TABLE_VECTOR_NODE readable in core_view"
        );
        assert!(
            bound_view.get(&count_key).is_some(),
            "TABLE_COUNT readable in bound core_view"
        );
        assert!(
            bound_view.get(&vnode_key).is_some(),
            "TABLE_VECTOR_NODE readable in bound core_view"
        );

        // 2c assertions: default core_view (`core_rows_seen_by_every_reader == false`) keeps
        // non-narrowing rows intact while hiding narrowing-excluded Project B; bound_view hides all 3.
        assert!(
            core_view.get(&k_sealed).is_some(),
            "sealed row stays visible to core write view"
        );
        assert!(
            core_view.get(&k_other_world).is_some(),
            "other-world row stays visible to core write view"
        );
        assert!(
            core_view.get(&src_b).is_none(),
            "narrowed Project B row is hidden"
        );
        assert!(bound_view.get(&k_sealed).is_none());
        assert!(bound_view.get(&k_other_world).is_none());
        assert!(bound_view.get(&src_b).is_none());
    }

    #[test]
    fn sub_place_narrowing_hold_fixes_core_context_dual_grants_and_undeclared_plain_table() {
        use core_rows::scope::Axis;
        use core_scope::ScopeValueRules;
        use core_scope::{KIND_ROOM_ROSTER, TABLE_ROOM};

        const PLAIN_UNDECL: Name = Name::new("notes.plain_undecl");
        const PLAIN_TABLE: Name = Name::new("notes.plain");

        let mut core = core_pack::declaration_part();
        core.kinds.extend(core_memory::kinds());
        core.kinds
            .push(KindDecl::new(KIND_ROOM_ROSTER, TABLE_ROOM, Shape::Table));
        let mut notes = Declaration::new(NOTES, Version::new(1, 0, 0));
        notes.body = BodyForm::Compiled;
        let note = KindDecl::new(NOTE, core_rows::memory::TABLE_RECORD, Shape::Record);
        let plain_undecl = KindDecl::new(PLAIN_UNDECL, PLAIN_TABLE, Shape::Table);
        notes.kinds = vec![note, plain_undecl];
        let tables = Arc::new(put_together(&core, &[notes]).expect("plain test build"));
        let (store, mut write) = Store::open_in_memory();
        write.set_kinds(&tables.kinds).expect("kinds set");
        let mut v = Vault {
            store,
            write,
            tables,
        };

        let w_a = world("a");
        let proj_a = Place {
            project: Axis::One(id("proj-a")),
            ..w_a
        };
        let proj_b = Place {
            project: Axis::One(id("proj-b")),
            ..w_a
        };
        let stamp = Stamp {
            who: id("owner"),
            when: Moment(20),
            basis: id("receipt"),
            machine: id("this machine"),
        };

        let rec_w = put(&mut v, owner(), w_a, level::PUBLIC, "parent rec", "rw").expect("rw");
        let rec_a = put(&mut v, owner(), proj_a, level::PUBLIC, "sibling rec", "ra").expect("ra");

        // Dual grants: Grant A (`w_a \ proj_b`) + independent unnarrowed Grant B (`proj_b` in base).
        let base_b = reader_scope(
            id("bob"),
            Moment(100),
            Proved::Sights(&[Sight {
                place: proj_b,
                window: Window::ALWAYS,
                floor: level::RESTRICTED,
            }]),
        );
        let grant_a = NarrowedGrantSight::new(core_decls::grant::Reach::At(w_a), vec![proj_b])
            .expect("grant_a");
        let dual_reader = NarrowedReader::into_reader(base_b, vec![grant_a]);

        // Invoking a core verb at `act_place = proj_b` retains `w_a` reach in ActContext.scope.
        let ctx_at_b = dual_reader.value_for_core_context(&proj_b);
        assert!(ScopeValueRules::admits(
            &ctx_at_b,
            &w_a,
            Moment(20),
            level::PUBLIC
        ));
        assert!(ScopeValueRules::admits(
            &ctx_at_b,
            &proj_a,
            Moment(20),
            level::PUBLIC
        ));
        assert!(ScopeValueRules::admits(
            &ctx_at_b,
            &proj_b,
            Moment(20),
            level::PUBLIC
        ));
        let dual_core_view = NarrowedView::new(&read(&v), BodyOf::Core, dual_reader, Vec::new());
        assert!(core_memory::read_row(&dual_core_view, &ctx_at_b, &rec_w).is_some());
        assert!(core_memory::read_row(&dual_core_view, &ctx_at_b, &rec_a).is_some());

        // Undeclared non-core pack plain table row at narrowed Project B is blocked in BodyOf::Core,
        // while unnarrowed Project A pack plain row and core system notion row stay visible.
        let plain_a = RowKey::new(PLAIN_TABLE, b"pa".to_vec());
        let plain_b = RowKey::new(PLAIN_TABLE, b"pb".to_vec());
        let room_b = RowKey::by_id(TABLE_ROOM, id("sys-room-b"));
        v.write
            .apply(Change::from_batch(
                Batch::new()
                    .put(Draft::new(
                        plain_a.clone(),
                        PLAIN_UNDECL,
                        proj_a,
                        b"ok-a".to_vec(),
                    ))
                    .put(Draft::new(
                        plain_b.clone(),
                        PLAIN_UNDECL,
                        proj_b,
                        b"sec-b".to_vec(),
                    ))
                    .put(Draft::new(
                        room_b.clone(),
                        KIND_ROOM_ROSTER,
                        proj_b,
                        b"sys".to_vec(),
                    )),
                &stamp,
            ))
            .expect("plain rows land");

        let single_reader = narrowed_world_reader("bob", w_a, vec![proj_b]);
        let core_view = NarrowedView::new(&read(&v), BodyOf::Core, single_reader, Vec::new());
        assert!(
            core_view.get(&plain_a).is_some(),
            "unnarrowed pack plain row visible"
        );
        assert!(
            core_view.get(&plain_b).is_none(),
            "narrowed undeclared non-core pack plain row must be blocked"
        );
        assert!(
            core_view.get(&room_b).is_some(),
            "undeclared core system notion row remains untouched"
        );
    }

    #[test]
    fn sub_place_narrowing_hold_fixes_own_row_sealed_lowering() {
        use core_rows::scope::Axis;
        use core_scope::ScopeValueRules;

        let mut v = vault();
        let w_a = world("a");
        let proj_a = Place {
            project: Axis::One(id("proj-a")),
            ..w_a
        };
        let proj_b = Place {
            project: Axis::One(id("proj-b")),
            ..w_a
        };
        let kind = v.tables.kinds.get(&NOTE).expect("note kind").clone();

        let put_sealed = |v: &mut Vault, writer_name: &str, place: Place, tag: &str| {
            let cx = WriteContext {
                writer: Writer {
                    id: id(writer_name),
                    class: WriterClass::Human,
                },
                at: Moment(15),
            };
            let (rid, batch) = core_memory::put_record(
                &v.store.snapshot(),
                &kind,
                &cx,
                NewRecord {
                    place,
                    text: format!("sealed body {tag}"),
                    fields: BTreeMap::new(),
                    source: Source::UserStated,
                    level: level::SEALED,
                    written_from: Vec::new(),
                    origin: tag.as_bytes().to_vec(),
                    occurred: None,
                },
            )
            .expect("put sealed record");
            let stamp = Stamp {
                who: id(writer_name),
                when: Moment(15),
                basis: id(tag),
                machine: id("this machine"),
            };
            v.write
                .apply(Change::from_batch(batch, &stamp))
                .expect("sealed lands");
            RowKey::by_id(core_rows::memory::TABLE_RECORD, rid.0)
        };

        let k_bob_a = put_sealed(&mut v, "bob", proj_a, "bob-sealed-a");
        let k_other_a = put_sealed(&mut v, "owner", proj_a, "owner-sealed-a");
        let k_bob_b = put_sealed(&mut v, "bob", proj_b, "bob-sealed-b");

        let reader = narrowed_world_reader("bob", w_a, vec![proj_b]);
        let snap = v.store.snapshot();

        let own_a = reader.value_for_own_row_in(&snap, &k_bob_a, &snap.get(&k_bob_a).unwrap());
        assert!(
            !own_a.sights.is_empty(),
            "own sealed row at unnarrowed proj_a keeps sight"
        );
        assert!(ScopeValueRules::admits(
            &own_a,
            &proj_a,
            Moment(15),
            level::PUBLIC
        ));

        let other_a =
            reader.value_for_own_row_in(&snap, &k_other_a, &snap.get(&k_other_a).unwrap());
        assert!(
            other_a.sights.is_empty(),
            "another writer's sealed row returns ScopeValue::nothing"
        );

        let own_b = reader.value_for_own_row_in(&snap, &k_bob_b, &snap.get(&k_bob_b).unwrap());
        assert!(
            own_b.sights.is_empty(),
            "own sealed row at narrowed proj_b still returns ScopeValue::nothing"
        );
    }

    #[test]
    fn sub_place_narrowing_hold_fixes_held_undeclared_plain_lineage_and_reparented_erase_word() {
        use core_project::{InForce, ProjectId, ProjectState, Seats, Slice};
        use core_rows::memory::{Holder, Holders};
        use core_rows::scope::Axis;

        const PLAIN_UNDECL: Name = Name::new("notes.plain_undecl");
        const PLAIN_TABLE: Name = Name::new("notes.plain");

        let mut core = core_pack::declaration_part();
        core.kinds.extend(core_memory::kinds());
        core.kinds.extend(core_project::kinds());
        let mut notes = Declaration::new(NOTES, Version::new(1, 0, 0));
        notes.body = BodyForm::Compiled;
        let note = KindDecl::new(NOTE, core_rows::memory::TABLE_RECORD, Shape::Record);
        let plain_undecl = KindDecl::new(PLAIN_UNDECL, PLAIN_TABLE, Shape::Table);
        notes.kinds = vec![note, plain_undecl];
        let tables = Arc::new(put_together(&core, &[notes]).expect("item 7 test build"));
        let (store, mut write) = Store::open_in_memory();
        write.set_kinds(&tables.kinds).expect("kinds set");
        let mut v = Vault {
            store,
            write,
            tables,
        };

        let w_a = world("a");
        let proj_a = Place {
            project: Axis::One(id("proj-a")),
            ..w_a
        };
        let proj_b_id = ProjectId(id("proj-b"));
        let proj_b = Place {
            project: Axis::One(proj_b_id.0),
            ..w_a
        };
        let child_id = ProjectId(id("proj-child"));
        let child_place = Place {
            project: Axis::One(child_id.0),
            ..w_a
        };
        let stamp = Stamp {
            who: id("owner"),
            when: Moment(30),
            basis: id("receipt"),
            machine: id("this machine"),
        };

        // 7a: Held undeclared plain row at World A with lineage source at narrowed Project B.
        let src_a = put(&mut v, owner(), proj_a, level::PUBLIC, "alpha src", "s7a").expect("s7a");
        let src_b = put(&mut v, owner(), proj_b, level::PUBLIC, "bravo src", "s7b").expect("s7b");
        let held_b_key = RowKey::new(PLAIN_TABLE, b"held-from-b".to_vec());
        let held_a_key = RowKey::new(PLAIN_TABLE, b"held-from-a".to_vec());
        let holders = Holders {
            named: vec![Holder::Person(id("bob"))],
        };
        let lin_from = |src: &RowKey, place: Place| core_memory::Lineage {
            written_from: BTreeSet::from([src.clone()]),
            sources: BTreeMap::from([(
                src.clone(),
                SourceMark::Seen {
                    place,
                    written: Moment(30),
                    level: level::PUBLIC,
                },
            )]),
            sealed: None,
            kept_levels: BTreeMap::new(),
        };
        v.write
            .apply(Change::from_batch(
                Batch::new()
                    .put(Draft::new(
                        held_b_key.clone(),
                        PLAIN_UNDECL,
                        w_a,
                        b"hb".to_vec(),
                    ))
                    .put(Draft::of(
                        core_memory::holders_key(&held_b_key),
                        core_rows::memory::KIND_HOLDERS,
                        w_a,
                        &holders,
                    ))
                    .put(core_memory::lineage_draft(
                        &held_b_key,
                        w_a,
                        &lin_from(&src_b, proj_b),
                    ))
                    .put(Draft::new(
                        held_a_key.clone(),
                        PLAIN_UNDECL,
                        w_a,
                        b"ha".to_vec(),
                    ))
                    .put(Draft::of(
                        core_memory::holders_key(&held_a_key),
                        core_rows::memory::KIND_HOLDERS,
                        w_a,
                        &holders,
                    ))
                    .put(core_memory::lineage_draft(
                        &held_a_key,
                        w_a,
                        &lin_from(&src_a, proj_a),
                    )),
                &stamp,
            ))
            .expect("held plain rows land");

        let reader = narrowed_world_reader("bob", w_a, vec![proj_b]);
        let snap = v.store.snapshot();
        assert!(
            reader
                .value_for_row_in(&snap, &held_b_key, &snap.get(&held_b_key).unwrap())
                .sights
                .is_empty(),
            "held undeclared plain row sourced from narrowed Project B collapses to nothing"
        );
        let core_view = NarrowedView::new(&read(&v), BodyOf::Core, reader.clone(), Vec::new());
        assert!(
            core_view
                .callers_value(&held_b_key)
                .expect("callers_value for held_b")
                .sights
                .is_empty()
        );
        assert!(
            !reader
                .value_for_row_in(&snap, &held_a_key, &snap.get(&held_a_key).unwrap())
                .sights
                .is_empty(),
            "held undeclared plain row sourced from unnarrowed Project A keeps sight"
        );
        assert!(
            !core_view
                .callers_value(&held_a_key)
                .expect("callers_value for held_a")
                .sights
                .is_empty()
        );

        // 7b: RunSight::admits_erase_word uses live snapshot for post-launch project reparenting.
        let empty_digest = core_project::revision::folded_digest(&BTreeSet::new());
        let make_in_force = |project: ProjectId, place: Place, parents: Vec<ProjectId>| InForce {
            project,
            state: ProjectState::Started,
            head: None,
            seats: Seats {
                lead: None,
                board: Vec::new(),
                members: Vec::new(),
                parents,
            },
            goal: None,
            home_room: id("room"),
            place,
            slice: Slice::whole(),
            fork: None,
            folded: empty_digest,
            quarantined: Vec::new(),
            held_aside: Vec::new(),
        };
        v.write
            .apply(Change::from_batch(
                Batch::new()
                    .put(Draft::of(
                        core_project::read::in_force_key(proj_b_id),
                        core_project::KIND_IN_FORCE,
                        proj_b,
                        &make_in_force(proj_b_id, proj_b, Vec::new()),
                    ))
                    .put(Draft::of(
                        core_project::read::in_force_key(child_id),
                        core_project::KIND_IN_FORCE,
                        child_place,
                        &make_in_force(child_id, child_place, Vec::new()),
                    )),
                &stamp,
            ))
            .expect("projects land");

        let sight = run_sight::RunSight {
            places: None,
            frozen_readers: vec![run_sight::FrozenReader::from_reader(&reader, Vec::new())],
            incarnation: id("inc-erase"),
            case_sources: None,
        };
        let snap_before = v.store.snapshot();
        assert!(
            !reader
                .scope_for_place_any_time(Some(&snap_before), &child_place)
                .sights
                .is_empty(),
            "unparented child project has any-time sight before reparenting"
        );
        assert!(
            sight.admits_reading(&snap_before, &child_place, Moment(30), level::PUBLIC),
            "unparented child project is admitted before reparenting"
        );

        // Post-launch reparenting: move child_id under excluded proj_b_id.
        v.write
            .apply(Change::from_batch(
                Batch::new().put(Draft::of(
                    core_project::read::in_force_key(child_id),
                    core_project::KIND_IN_FORCE,
                    child_place,
                    &make_in_force(child_id, child_place, vec![proj_b_id]),
                )),
                &stamp,
            ))
            .expect("reparent lands");

        let snap_after = v.store.snapshot();
        assert!(
            reader
                .scope_for_place_any_time(Some(&snap_after), &child_place)
                .sights
                .is_empty(),
            "scope_for_place_any_time must block child reparented under excluded parent"
        );
        assert!(
            !reader
                .scope_for_place_any_time(Some(&snap_after), &proj_a)
                .sights
                .is_empty(),
            "unnarrowed sibling keeps any-time sight"
        );
        assert!(
            !sight.admits_reading(&snap_after, &child_place, Moment(30), level::PUBLIC),
            "RunSight blocks reparented child on live snapshot"
        );
        assert!(
            !sight.admits_erase_word(&snap_after, &NOTES, Some(&NOTE), &child_place),
            "RunSight::admits_erase_word must block child reparented under excluded parent"
        );
        let owner_sight = run_sight::RunSight {
            places: None,
            frozen_readers: vec![run_sight::FrozenReader::from_reader(&owner(), Vec::new())],
            incarnation: id("inc-erase-owner"),
            case_sources: None,
        };
        assert!(
            owner_sight.admits_erase_word(&snap_after, &NOTES, Some(&NOTE), &child_place),
            "Owner-only RunSight still sees erase word"
        );
        let nv = NarrowedView::new(&read(&v), BodyOf::Pack(NOTES), owner(), Vec::new())
            .with_run_sight(sight);
        assert!(!nv.erase_word_seen(&NOTES, Some(&NOTE), &child_place));
    }

    #[test]
    fn sub_place_narrowing_hold_fixes_viewer_disclosure_clamp_for_target() {
        use core_rows::scope::Axis;
        use core_scope::disclosure::{DisclosureProfile, DisclosureSurface, Tier};

        let w_a = world("a");
        let proj_a = Place {
            project: Axis::One(id("proj-a")),
            ..w_a
        };
        let proj_b = Place {
            project: Axis::One(id("proj-b")),
            ..w_a
        };
        let bob = narrowed_world_reader("bob", w_a, vec![proj_b]);
        let worlds = BTreeSet::from([w_a.world]);

        let mixed = [
            (proj_a, Moment(10), level::RESTRICTED),
            (proj_b, Moment(10), level::PUBLIC),
        ];
        let tier_a_excluded = [(proj_b, Moment(10), level::RESTRICTED)];
        let owner_absent_mixed = [
            (w_a, Moment(10), level::RESTRICTED),
            (proj_b, Moment(10), level::PUBLIC),
        ];

        // Owner present under OwnerPresentTierB: mixed Tier A (unnarrowed) + Tier B (narrowed) passes.
        let vd_owner = ViewerDisclosure {
            profile: DisclosureProfile::OwnerPresentTierB,
            holders: vec![owner()],
            proved_audience: vec![owner(), bob.clone()],
            narrowing_audience: Vec::new(),
            at: Moment(100),
            scope_of: id("owner"),
        };
        let clamp_mixed = vd_owner.clamp_for_target(None, &worlds, &mixed);
        assert!(
            clamp_mixed
                .admits_row(
                    DisclosureSurface::ViewerRead,
                    Tier::A,
                    &proj_a,
                    Moment(10),
                    level::RESTRICTED
                )
                .admitted
        );
        assert!(
            clamp_mixed
                .admits_row(
                    DisclosureSurface::ViewerRead,
                    Tier::B,
                    &proj_b,
                    Moment(10),
                    level::PUBLIC
                )
                .admitted
        );
        // Tier A at narrowed Project B is still refused.
        let clamp_bad_a = vd_owner.clamp_for_target(None, &worlds, &tier_a_excluded);
        assert!(
            !clamp_bad_a
                .admits_row(
                    DisclosureSurface::ViewerRead,
                    Tier::A,
                    &proj_b,
                    Moment(10),
                    level::RESTRICTED
                )
                .admitted
        );

        // Owner absent under OwnerPresentTierB: Tier B at narrowed Project B is refused even with Tier A at World A.
        let vd_no_owner = ViewerDisclosure {
            profile: DisclosureProfile::OwnerPresentTierB,
            holders: vec![owner()],
            proved_audience: vec![bob],
            narrowing_audience: Vec::new(),
            at: Moment(100),
            scope_of: id("owner"),
        };
        let clamp_no_owner = vd_no_owner.clamp_for_target(None, &worlds, &owner_absent_mixed);
        assert!(
            !clamp_no_owner
                .admits_row(
                    DisclosureSurface::ViewerRead,
                    Tier::B,
                    &proj_b,
                    Moment(10),
                    level::PUBLIC
                )
                .admitted
        );
    }

    #[test]
    fn held_for_index_entry_own_job() {
        use core_rows::readers::Readers;

        const OTHER_PACK: Name = Name::new("other");
        const OTHER_NOTE: Name = Name::new("other.note");

        let mut core = core_pack::declaration_part();
        core.kinds.extend(core_memory::kinds());
        let mut notes = Declaration::new(NOTES, Version::new(1, 0, 0));
        notes.body = BodyForm::Compiled;
        let mut note = KindDecl::new(NOTE, core_rows::memory::TABLE_RECORD, Shape::Record);
        note.indexed.words = true;
        notes.kinds = vec![note];
        let mut other = Declaration::new(OTHER_PACK, Version::new(1, 0, 0));
        other.body = BodyForm::Compiled;
        let mut other_note =
            KindDecl::new(OTHER_NOTE, core_rows::memory::TABLE_RECORD, Shape::Record);
        other_note.indexed.words = true;
        other.kinds = vec![other_note];

        let tables = Arc::new(put_together(&core, &[notes, other]).expect("held_for build"));
        let (store, mut write) = Store::open_in_memory();
        write.set_kinds(&tables.kinds).expect("kinds set");
        let mut v = Vault {
            store,
            write,
            tables,
        };

        let w_a = world("a");
        let stamp = Stamp {
            who: id("alice"),
            when: Moment(20),
            basis: id("receipt"),
            machine: id("this machine"),
        };
        let held_readers = Some(Readers::named([id("alice")]));

        let k_own = put(
            &mut v,
            owner(),
            w_a,
            level::PUBLIC,
            "own held note",
            "own-1",
        )
        .expect("own note");
        let own_row = v.store.snapshot().get(&k_own).expect("own row");
        let k_own_idx = RowKey::new(ix::TABLE_ROW, core_memory::index::encode_row_key(&k_own));
        let own_entries = ix::RowEntries {
            of: ix::IndexedRow {
                row: k_own.clone(),
                place: w_a,
                written: Moment(20),
                level: level::PUBLIC,
                sources: Vec::new(),
            },
            terms: Vec::new(),
            length: Some(3),
            edges: Vec::new(),
            text: false,
            counted: None,
        };

        let other_kind = v.tables.kinds.get(&OTHER_NOTE).expect("other kind").clone();
        let cx = WriteContext {
            writer: Writer {
                id: id("alice"),
                class: WriterClass::Human,
            },
            at: Moment(20),
        };
        let (other_rid, other_batch) = core_memory::put_record(
            &v.store.snapshot(),
            &other_kind,
            &cx,
            NewRecord {
                place: w_a,
                text: "other held note".into(),
                fields: BTreeMap::new(),
                source: Source::UserStated,
                level: level::PUBLIC,
                written_from: Vec::new(),
                origin: b"other-1".to_vec(),
                occurred: None,
            },
        )
        .expect("other note");
        v.write
            .apply(Change::from_batch(other_batch, &stamp))
            .expect("other note lands");
        let k_other = RowKey::by_id(core_rows::memory::TABLE_RECORD, other_rid.0);
        let k_other_idx = RowKey::new(ix::TABLE_ROW, core_memory::index::encode_row_key(&k_other));
        let other_entries = ix::RowEntries {
            of: ix::IndexedRow {
                row: k_other.clone(),
                place: w_a,
                written: Moment(20),
                level: level::PUBLIC,
                sources: Vec::new(),
            },
            terms: Vec::new(),
            length: Some(3),
            edges: Vec::new(),
            text: false,
            counted: None,
        };

        v.write
            .apply(Change::from_batch(
                Batch::new()
                    .put(
                        Draft::new(k_own.clone(), own_row.kind, own_row.place, own_row.body)
                            .with_readers(held_readers.clone()),
                    )
                    .put(
                        Draft::of(k_own_idx.clone(), ix::TABLE_ROW, w_a, &own_entries)
                            .with_readers(held_readers.clone()),
                    )
                    .put(
                        Draft::of(k_other_idx.clone(), ix::TABLE_ROW, w_a, &other_entries)
                            .with_readers(held_readers),
                    ),
                &stamp,
            ))
            .expect("held rows and TABLE_ROW entries land");

        let pack_reader = person("notes-pack", &[w_a], level::RESTRICTED);
        let alice_reader = person("alice", &[w_a], level::RESTRICTED);
        let snap = v.store.snapshot();
        let own_idx_row = snap.get(&k_own_idx).expect("own TABLE_ROW");
        let other_idx_row = snap.get(&k_other_idx).expect("other TABLE_ROW");

        let own_job = NarrowedView::new(
            &read(&v),
            BodyOf::Pack(NOTES),
            pack_reader.clone(),
            Vec::new(),
        )
        .with_packs_on_the_way(&[true]);
        assert_eq!(
            own_job.held_for(0, &NOTES, &k_own_idx, &own_idx_row),
            HeldFor::OwnJob
        );
        assert!(
            own_job.field_admits_with_heard(&NOTES, &k_own_idx, &own_idx_row, None),
            "pack own job field_admits_with_heard must admit memory.index.row via HeldFor::OwnJob"
        );
        assert_eq!(
            own_job.held_for(0, &NOTES, &k_other_idx, &other_idx_row),
            HeldFor::Itself,
            "another pack's kind never resolves to HeldFor::OwnJob"
        );
        assert!(
            !own_job.field_admits_with_heard(&NOTES, &k_other_idx, &other_idx_row, None),
            "another pack's kind memory.index.row must not pass HeldFor::OwnJob readers check"
        );

        let caller_act = NarrowedView::new(
            &read(&v),
            BodyOf::Pack(NOTES),
            alice_reader,
            vec![pack_reader],
        )
        .with_packs_on_the_way(&[false, true]);
        assert_eq!(
            caller_act.held_for(1, &NOTES, &k_own_idx, &own_idx_row),
            HeldFor::Caller
        );
        assert_eq!(
            caller_act.held_for(0, &NOTES, &k_own_idx, &own_idx_row),
            HeldFor::Itself
        );
        let bob_reader = person("bob", &[w_a], level::RESTRICTED);
        let bob_view = NarrowedView::new(&read(&v), BodyOf::Pack(NOTES), bob_reader, Vec::new());
        assert!(
            bob_view.get(&k_own_idx).is_none(),
            "unauthorized reader must never see memory.index.row of another holder's row"
        );
    }

    #[test]
    fn narrowed_hold_claim_on_sealed_or_other_world_or_unknown_lineage_excluded_entity_is_withheld() {
        use core_rows::memory::{NewClaim, NewEntity, Stake, TABLE_CLAIM};
        use core_rows::scope::Axis;

        const CLAIM_KIND: Name = Name::new("notes.claim");

        let mut core = core_pack::declaration_part();
        core.kinds.extend(core_memory::kinds());
        let mut notes = Declaration::new(NOTES, Version::new(1, 0, 0));
        notes.body = BodyForm::Compiled;
        let note = KindDecl::new(NOTE, core_rows::memory::TABLE_RECORD, Shape::Record);
        let page = KindDecl::new(
            PAGE,
            core_rows::memory::TABLE_ENTITY,
            Shape::Entity {
                document: Some(core_rows::store::DocumentForm::Text),
            },
        );
        let claim_kind = KindDecl::new(CLAIM_KIND, TABLE_CLAIM, Shape::Claim);
        notes.kinds = vec![note, page.clone(), claim_kind.clone()];
        let tables = Arc::new(put_together(&core, &[notes]).expect("claim hold test build"));
        let (store, mut write) = Store::open_in_memory();
        write.set_kinds(&tables.kinds).expect("kinds set");
        let mut v = Vault {
            store,
            write,
            tables,
        };

        let w_a = world("a");
        let w_b = world("b");
        let proj_a = Place {
            project: Axis::One(id("proj-a")),
            ..w_a
        };
        let proj_b = Place {
            project: Axis::One(id("proj-b")),
            ..w_a
        };
        let cx = WriteContext {
            writer: Writer {
                id: id("owner"),
                class: WriterClass::Human,
            },
            at: Moment(10),
        };
        let stamp = |when: u64| Stamp {
            who: id("owner"),
            when: Moment(when),
            basis: id("receipt"),
            machine: id("this machine"),
        };

        let src_wb = put(&mut v, owner(), w_b, level::PUBLIC, "world b src", "src-wb")
            .expect("world b source");

        let put_entity = |v: &mut Vault,
                          origin: &[u8],
                          place: Place,
                          lvl: u8,
                          written_from: Vec<RowKey>,
                          when: u64|
         -> EntityId {
            let (eid, batch) = core_memory::put_entity_with_document(
                &v.store.snapshot(),
                &|_: &RowKey| true,
                &page,
                &cx,
                NewEntity {
                    origin: origin.to_vec(),
                    place,
                    label: "ent".into(),
                    fields: BTreeMap::new(),
                    level: lvl,
                    document: None,
                    source: Source::UserStated,
                    written_from,
                },
            )
            .expect("put entity");
            v.write
                .apply(Change::from_batch(batch, &stamp(when)))
                .expect("entity lands");
            eid
        };

        // (a) PUBLIC excluded entity with World B lineage source.
        let e_wb = put_entity(&mut v, b"e-wb", proj_b, level::PUBLIC, vec![src_wb.clone()], 20);
        // (b) SEALED excluded entity written by another actor (owner).
        let e_sealed = put_entity(&mut v, b"e-sealed", proj_b, level::SEALED, Vec::new(), 21);
        // (c1) Excluded entity with sealed (redacted) lineage.
        let e_redacted = put_entity(&mut v, b"e-redacted", proj_b, level::PUBLIC, Vec::new(), 22);
        // (c2) Excluded entity with SourceMark::Unknown lineage.
        let e_unknown = put_entity(&mut v, b"e-unknown", proj_b, level::PUBLIC, Vec::new(), 23);
        // (c3) Unnarrowed Project A entity with SourceMark::Unknown lineage (cannot be verified).
        let e_open_unknown =
            put_entity(&mut v, b"e-open-unk", proj_a, level::PUBLIC, Vec::new(), 24);
        // Legitimate unnarrowed Project A entity with readable ground lineage.
        let e_open = put_entity(&mut v, b"e-open", proj_a, level::PUBLIC, Vec::new(), 25);

        let put_claim = |v: &mut Vault, subject: EntityId, origin: &[u8], when: u64| {
            let (cid, batch) = core_memory::state_claim(
                &v.store.snapshot(),
                &claim_kind,
                &cx,
                NewClaim {
                    subject,
                    predicate: Name::new("notes.status"),
                    value: "active".into(),
                    holds: Window::ALWAYS,
                    place: w_a,
                    source: Source::UserStated,
                    stake: Stake::Ordinary,
                    level: level::PUBLIC,
                    written_from: Vec::new(),
                    origin: origin.to_vec(),
                },
            )
            .expect("state claim");
            v.write
                .apply(Change::from_batch(batch, &stamp(when)))
                .expect("claim lands");
            (subject, cid, core_memory::claim_key(subject, cid))
        };

        let blocked = [
            ("e_wb", put_claim(&mut v, e_wb, b"c-wb", 30)),
            ("e_sealed", put_claim(&mut v, e_sealed, b"c-sealed", 31)),
            ("e_redacted", put_claim(&mut v, e_redacted, b"c-redacted", 32)),
            ("e_unknown", put_claim(&mut v, e_unknown, b"c-unknown", 33)),
            ("e_open_unknown", put_claim(&mut v, e_open_unknown, b"c-open-unk", 34)),
        ];
        let (open_subj, open_cid, open_key) = put_claim(&mut v, e_open, b"c-open", 35);

        let missing_src =
            RowKey::by_id(core_rows::memory::TABLE_RECORD, id("missing-unknown-src"));
        let sealed_lin = core_memory::Lineage {
            written_from: BTreeSet::from([src_wb.clone()]),
            sources: BTreeMap::from([(
                src_wb.clone(),
                core_memory::SourceMark::Seen {
                    place: proj_a,
                    written: Moment(10),
                    level: level::PUBLIC,
                },
            )]),
            sealed: Some(core_memory::SealCause::SourceRedacted),
            kept_levels: BTreeMap::new(),
        };
        let unknown_lin = core_memory::Lineage {
            written_from: BTreeSet::from([missing_src.clone()]),
            sources: BTreeMap::from([(missing_src, core_memory::SourceMark::Unknown)]),
            sealed: None,
            kept_levels: BTreeMap::new(),
        };
        v.write
            .apply(Change::from_batch(
                Batch::new()
                    .put(core_memory::lineage_draft(
                        &core_memory::entity_key(e_redacted),
                        proj_b,
                        &sealed_lin,
                    ))
                    .put(core_memory::lineage_draft(
                        &core_memory::entity_key(e_unknown),
                        proj_b,
                        &unknown_lin,
                    ))
                    .put(core_memory::lineage_draft(
                        &core_memory::entity_key(e_open_unknown),
                        proj_a,
                        &unknown_lin,
                    )),
                &stamp(36),
            ))
            .expect("lineages land");

        let reader = narrowed_world_reader("bob", w_a, vec![proj_b]);
        let core_scope = reader.value_for_core_context(&w_a);
        let core_view = NarrowedView::new(&read(&v), BodyOf::Core, reader, Vec::new());

        for (label, (subject, cid, ckey)) in &blocked {
            assert!(core_view.get(ckey).is_none(), "{label}: claim {ckey:?} must be hidden");
            assert!(
                core_memory::read_row(&core_view, &core_scope, ckey).is_none(),
                "{label}: read_row must withhold claim {ckey:?}"
            );
            assert!(
                core_memory::read_claim(&core_view, &core_scope, *subject, *cid).is_none(),
                "{label}: read_claim must withhold claim {ckey:?}"
            );
            assert!(
                core_memory::claims_about(&core_view, &core_scope, *subject).is_empty(),
                "{label}: claims_about must withhold claims on {subject:?}"
            );
        }

        let by_place = core_memory::read_by_place(&core_view, &core_scope, &TABLE_CLAIM, w_a, 100);
        assert_eq!(by_place.len(), 1);
        assert_eq!(by_place[0].key, open_key);

        let by_kind = core_memory::read_by_kind(&core_view, &core_scope, &claim_kind, 100);
        assert_eq!(by_kind.len(), 1);
        assert_eq!(by_kind[0].key, open_key);

        assert!(core_memory::read_claim(&core_view, &core_scope, open_subj, open_cid).is_some());
        assert_eq!(
            core_memory::claims_about(&core_view, &core_scope, open_subj).len(),
            1
        );
    }

    #[test]
    fn narrowed_hold_multi_check_plain_row_and_index_entry_with_other_world_source_is_withheld() {
        use core_rows::memory::{Holder, Holders};
        use core_rows::scope::Axis;

        const PLAIN_SRC: Name = Name::new("notes.plain_src");
        const PLAIN_UNDECL: Name = Name::new("notes.plain_undecl");
        const PLAIN_TABLE: Name = Name::new("notes.plain");

        let mut core = core_pack::declaration_part();
        core.kinds.extend(core_memory::kinds());
        let mut notes = Declaration::new(NOTES, Version::new(1, 0, 0));
        notes.body = BodyForm::Compiled;
        let note = KindDecl::new(NOTE, core_rows::memory::TABLE_RECORD, Shape::Record);
        let plain_src = KindDecl::new(PLAIN_SRC, PLAIN_TABLE, Shape::Table)
            .read_by(ReaderRule::ReadersOfSources);
        let plain_undecl = KindDecl::new(PLAIN_UNDECL, PLAIN_TABLE, Shape::Table);
        notes.kinds = vec![note, plain_src, plain_undecl];
        let tables = Arc::new(put_together(&core, &[notes]).expect("plain+idx hold test build"));
        let (store, mut write) = Store::open_in_memory();
        write.set_kinds(&tables.kinds).expect("kinds set");
        let mut v = Vault {
            store,
            write,
            tables,
        };

        let w_a = world("a");
        let w_b = world("b");
        let proj_a = Place {
            project: Axis::One(id("proj-a")),
            ..w_a
        };
        let proj_b = Place {
            project: Axis::One(id("proj-b")),
            ..w_a
        };
        let stamp = Stamp {
            who: id("owner"),
            when: Moment(20),
            basis: id("receipt"),
            machine: id("this machine"),
        };

        let src_a = put(&mut v, owner(), proj_a, level::PUBLIC, "alpha", "s-a").expect("src_a");
        let src_b = put(&mut v, owner(), proj_b, level::PUBLIC, "bravo", "s-b").expect("src_b");
        let src_wb = put(&mut v, owner(), w_b, level::PUBLIC, "world b", "s-wb").expect("src_wb");
        let missing_src =
            RowKey::by_id(core_rows::memory::TABLE_RECORD, id("plain-missing-src"));

        let seen = |place: Place| core_memory::SourceMark::Seen {
            place,
            written: Moment(20),
            level: level::PUBLIC,
        };
        let make_lin = |entries: Vec<(RowKey, core_memory::SourceMark)>| core_memory::Lineage {
            written_from: entries.iter().map(|(k, _)| k.clone()).collect(),
            sources: entries.into_iter().collect(),
            sealed: None,
            kept_levels: BTreeMap::new(),
        };

        let p_b_wb = RowKey::new(PLAIN_TABLE, b"p-b-wb".to_vec());
        let p_a_b_wb = RowKey::new(PLAIN_TABLE, b"p-a-b-wb".to_vec());
        let p_a_b_unk = RowKey::new(PLAIN_TABLE, b"p-a-b-unk".to_vec());
        let p_a_unk = RowKey::new(PLAIN_TABLE, b"p-a-unk".to_vec());
        let p_undecl_held = RowKey::new(PLAIN_TABLE, b"p-undecl-held".to_vec());
        let p_ok = RowKey::new(PLAIN_TABLE, b"p-ok".to_vec());

        let holders = Holders {
            named: vec![Holder::Person(id("bob"))],
        };

        let idx_row = |tag: &[u8], place: Place, sources: Vec<core_memory::SourceMark>| {
            let name = format!("r-{}", String::from_utf8_lossy(tag));
            let target = RowKey::by_id(core_rows::memory::TABLE_RECORD, id(&name));
            let key = RowKey::new(ix::TABLE_ROW, ix::encode_row_key(&target));
            let body = ix::RowEntries {
                of: ix::IndexedRow {
                    row: target,
                    place,
                    written: Moment(20),
                    level: level::PUBLIC,
                    sources,
                },
                terms: Vec::new(),
                length: Some(1),
                edges: Vec::new(),
                text: false,
                counted: None,
            };
            (key, body)
        };
        let idx_post = |tag: &[u8], place: Place, sources: Vec<core_memory::SourceMark>| {
            let name = format!("p-{}", String::from_utf8_lossy(tag));
            let target = RowKey::by_id(core_rows::memory::TABLE_RECORD, id(&name));
            let key = RowKey::new(ix::TABLE_POSTING, tag.to_vec());
            let body = ix::Posting {
                of: ix::IndexedRow {
                    row: target,
                    place,
                    written: Moment(20),
                    level: level::PUBLIC,
                    sources,
                },
                frequency: Default::default(),
                length: Default::default(),
            };
            (key, body)
        };

        let (ir_b_wb, ir_b_wb_body) = idx_row(b"b-wb", proj_b, vec![seen(w_b)]);
        let (ir_a_b_wb, ir_a_b_wb_body) = idx_row(b"a-b-wb", proj_a, vec![seen(proj_b), seen(w_b)]);
        let (ir_a_b_unk, ir_a_b_unk_body) =
            idx_row(b"a-b-unk", proj_a, vec![seen(proj_b), core_memory::SourceMark::Unknown]);
        let (ip_a_b_wb, ip_a_b_wb_body) =
            idx_post(b"a-b-wb", proj_a, vec![seen(proj_b), seen(w_b)]);
        let (ip_b_unk, ip_b_unk_body) =
            idx_post(b"b-unk", proj_b, vec![core_memory::SourceMark::Unknown]);
        let (ir_ok, ir_ok_body) = idx_row(b"ok", proj_a, vec![seen(proj_a)]);
        let (ip_ok, ip_ok_body) = idx_post(b"ok", proj_a, vec![seen(proj_a)]);

        let batch = Batch::new()
            .put(Draft::new(p_b_wb.clone(), PLAIN_SRC, proj_b, b"1".to_vec()))
            .put(core_memory::lineage_draft(
                &p_b_wb,
                proj_b,
                &make_lin(vec![(src_wb.clone(), seen(w_b))]),
            ))
            .put(Draft::new(p_a_b_wb.clone(), PLAIN_SRC, proj_a, b"2".to_vec()))
            .put(core_memory::lineage_draft(
                &p_a_b_wb,
                proj_a,
                &make_lin(vec![(src_b.clone(), seen(proj_b)), (src_wb.clone(), seen(w_b))]),
            ))
            .put(Draft::new(p_a_b_unk.clone(), PLAIN_SRC, proj_a, b"3".to_vec()))
            .put(core_memory::lineage_draft(
                &p_a_b_unk,
                proj_a,
                &make_lin(vec![
                    (src_b.clone(), seen(proj_b)),
                    (missing_src.clone(), core_memory::SourceMark::Unknown),
                ]),
            ))
            .put(Draft::new(p_a_unk.clone(), PLAIN_SRC, proj_a, b"4".to_vec()))
            .put(core_memory::lineage_draft(
                &p_a_unk,
                proj_a,
                &make_lin(vec![(missing_src, core_memory::SourceMark::Unknown)]),
            ))
            .put(Draft::new(p_undecl_held.clone(), PLAIN_UNDECL, proj_a, b"6".to_vec()))
            .put(Draft::of(
                core_memory::holders_key(&p_undecl_held),
                core_rows::memory::KIND_HOLDERS,
                proj_a,
                &holders,
            ))
            .put(core_memory::lineage_draft(
                &p_undecl_held,
                proj_a,
                &make_lin(vec![(src_b.clone(), seen(proj_b)), (src_wb.clone(), seen(w_b))]),
            ))
            .put(Draft::new(p_ok.clone(), PLAIN_SRC, proj_a, b"ok".to_vec()))
            .put(core_memory::lineage_draft(
                &p_ok,
                proj_a,
                &make_lin(vec![(src_a.clone(), seen(proj_a))]),
            ))
            .put(Draft::of(ir_b_wb.clone(), ix::TABLE_ROW, proj_b, &ir_b_wb_body))
            .put(Draft::of(ir_a_b_wb.clone(), ix::TABLE_ROW, proj_a, &ir_a_b_wb_body))
            .put(Draft::of(ir_a_b_unk.clone(), ix::TABLE_ROW, proj_a, &ir_a_b_unk_body))
            .put(Draft::of(ip_a_b_wb.clone(), ix::TABLE_POSTING, proj_a, &ip_a_b_wb_body))
            .put(Draft::of(ip_b_unk.clone(), ix::TABLE_POSTING, proj_b, &ip_b_unk_body))
            .put(Draft::of(ir_ok.clone(), ix::TABLE_ROW, proj_a, &ir_ok_body))
            .put(Draft::of(ip_ok.clone(), ix::TABLE_POSTING, proj_a, &ip_ok_body));

        v.write
            .apply(Change::from_batch(batch, &stamp))
            .expect("plain and index rows land");

        let reader = narrowed_world_reader("bob", w_a, vec![proj_b]);
        let core_view = NarrowedView::new(&read(&v), BodyOf::Core, reader, Vec::new());

        for key in [
            &p_b_wb,
            &p_a_b_wb,
            &p_a_b_unk,
            &p_a_unk,
            &p_undecl_held,
            &ir_b_wb,
            &ir_a_b_wb,
            &ir_a_b_unk,
            &ip_a_b_wb,
            &ip_b_unk,
        ] {
            assert!(
                core_view.get(key).is_none(),
                "multi-check excluded/unknown row {key:?} must be withheld"
            );
        }

        let Reader::Narrowed(ref nr) = narrowed_world_reader("bob", w_a, vec![proj_b]) else {
            panic!("expected Reader::Narrowed");
        };
        let snap = v.store.snapshot();
        let undecl_row = snap.get(&p_undecl_held).expect("held undeclared plain row");
        assert!(nr.narrowing_blocks_plain_row_in(
            &snap,
            ReaderRule::Holders,
            &p_undecl_held,
            &undecl_row
        ));
        assert!(core_view.get(&p_ok).is_some(), "unnarrowed plain row stays visible");
        assert!(core_view.get(&ir_ok).is_some(), "unnarrowed TABLE_ROW entry stays visible");
        assert!(core_view.get(&ip_ok).is_some(), "unnarrowed TABLE_POSTING entry stays visible");
    }

    #[test]
    fn narrowed_hold_document_admitted_respects_run_sight_and_returns_none_not_empty() {
        use core_rows::document::DocumentId;
        use core_rows::memory::NewEntity;
        use core_rows::scope::Axis;

        let mut v = vault();
        let kind = v.tables.kinds.get(&PAGE).expect("page kind").clone();
        let w_a = world("a");
        let proj_a = Place {
            project: Axis::One(id("proj-a")),
            ..w_a
        };
        let proj_b = Place {
            project: Axis::One(id("proj-b")),
            ..w_a
        };
        let cx = WriteContext {
            writer: Writer {
                id: id("owner"),
                class: WriterClass::Human,
            },
            at: Moment(10),
        };
        let stamp = |when: u64| Stamp {
            who: id("owner"),
            when: Moment(when),
            basis: id("receipt"),
            machine: id("this machine"),
        };

        let src_b = put(&mut v, owner(), proj_b, level::PUBLIC, "secret b", "rs-src-b")
            .expect("proj_b source");
        let (e_hidden_edit, b1) = core_memory::put_entity_with_document(
            &v.store.snapshot(),
            &|_: &RowKey| true,
            &kind,
            &cx,
            NewEntity {
                origin: b"rs-hidden-edit".to_vec(),
                place: proj_a,
                label: "doc-rs".into(),
                fields: BTreeMap::new(),
                level: level::PUBLIC,
                document: Some("alpha".into()),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("e_hidden_edit");
        v.write.apply(Change::from_batch(b1, &stamp(10))).expect("doc lands");
        let edit_b = core_memory::edit_document(
            &v.store.snapshot(),
            &kind,
            &cx,
            e_hidden_edit,
            core_memory::DocumentChange {
                offset: 5,
                remove: 0,
                insert: " + bravo".into(),
                source: Source::UserStated,
                written_from: vec![src_b],
            },
        )
        .expect("edit from proj_b");
        v.write.apply(Change::from_batch(edit_b, &stamp(20))).expect("edit lands");

        // Genuinely empty admitted document at Project A (zero edits).
        let (e_empty, b2) = core_memory::put_entity_with_document(
            &v.store.snapshot(),
            &|_: &RowKey| true,
            &kind,
            &cx,
            NewEntity {
                origin: b"rs-empty".to_vec(),
                place: proj_a,
                label: "empty-doc".into(),
                fields: BTreeMap::new(),
                level: level::PUBLIC,
                document: None,
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("e_empty");
        v.write.apply(Change::from_batch(b2, &stamp(30))).expect("empty lands");

        let bob_narrowed = narrowed_world_reader("bob", w_a, vec![proj_b]);
        let owner_scope = owner().value_over(&BTreeSet::from([w_a.world]));

        let view_frozen_narrowed =
            NarrowedView::new(&read(&v), BodyOf::Core, owner(), Vec::new()).with_run_sight(
                run_sight::RunSight {
                    places: None,
                    frozen_readers: vec![run_sight::FrozenReader::from_reader(
                        &bob_narrowed,
                        Vec::new(),
                    )],
                    incarnation: id("inc-rs-narrowed"),
                    case_sources: None,
                },
            );
        let view_places_cut =
            NarrowedView::new(&read(&v), BodyOf::Core, owner(), Vec::new()).with_run_sight(
                run_sight::RunSight {
                    places: Some(BTreeSet::from([proj_a])),
                    frozen_readers: vec![run_sight::FrozenReader::from_reader(
                        &owner(),
                        Vec::new(),
                    )],
                    incarnation: id("inc-rs-places"),
                    case_sources: None,
                },
            );

        for (label, cv) in [
            ("frozen_narrowed", &view_frozen_narrowed),
            ("places_cut", &view_places_cut),
        ] {
            assert!(
                cv.get(&core_memory::entity_key(e_hidden_edit)).is_some(),
                "{label}: entity row itself remains visible"
            );
            assert!(
                !cv.document_admitted(e_hidden_edit),
                "{label}: document_admitted must reject when RunSight hides edits"
            );
            assert_eq!(
                core_memory::read_document(cv, &owner_scope, e_hidden_edit),
                None,
                "{label}: read_document must return None, never Some(\"\")"
            );
            assert_eq!(
                core_memory::read_document_at(
                    cv,
                    &owner_scope,
                    DocumentId::head(e_hidden_edit),
                    None,
                ),
                None,
                "{label}: read_document_at must return None, never empty DocumentRead"
            );

            assert!(
                cv.document_admitted(e_empty),
                "{label}: genuinely empty admitted document stays admitted"
            );
            assert_eq!(
                core_memory::read_document(cv, &owner_scope, e_empty).as_deref(),
                Some(""),
                "{label}: genuinely empty admitted document reads as Some(\"\")"
            );
            assert_eq!(
                core_memory::read_document_at(cv, &owner_scope, DocumentId::head(e_empty), None)
                    .map(|d| d.text)
                    .as_deref(),
                Some(""),
                "{label}: genuinely empty admitted read_document_at reads as empty text"
            );
        }
    }

    #[test]
    fn narrowed_hold_document_admitted_respects_every_reader_when_all_readers_enabled() {
        use core_rows::document::DocumentId;
        use core_rows::memory::NewEntity;
        use core_rows::scope::Axis;

        let mut v = vault();
        let kind = v.tables.kinds.get(&PAGE).expect("page kind").clone();
        let w_a = world("a");
        let w_b = world("b");
        let proj_a = Place {
            project: Axis::One(id("proj-a")),
            ..w_a
        };
        let proj_b = Place {
            project: Axis::One(id("proj-b")),
            ..w_a
        };
        let cx = WriteContext {
            writer: Writer {
                id: id("owner"),
                class: WriterClass::Human,
            },
            at: Moment(10),
        };
        let stamp = |when: u64| Stamp {
            who: id("owner"),
            when: Moment(when),
            basis: id("receipt"),
            machine: id("this machine"),
        };

        // Entity at Project A with an edit placed in World B (outside bob's positive reach).
        let (e_wb_edit, b1) = core_memory::put_entity_with_document(
            &v.store.snapshot(),
            &|_: &RowKey| true,
            &kind,
            &cx,
            NewEntity {
                origin: b"all-readers-wb".to_vec(),
                place: proj_a,
                label: "doc-wb-edit".into(),
                fields: BTreeMap::new(),
                level: level::PUBLIC,
                document: Some("alpha".into()),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("e_wb_edit");
        v.write.apply(Change::from_batch(b1, &stamp(10))).expect("doc lands");
        let mut edit_wb = core_memory::edit_document(
            &v.store.snapshot(),
            &kind,
            &cx,
            e_wb_edit,
            core_memory::DocumentChange {
                offset: 5,
                remove: 0,
                insert: " + wb".into(),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("wb edit");
        for want in &mut edit_wb.wants {
            if let core_rows::store::Want::Put(draft) = want
                && draft.key.table == core_memory::shapes::TABLE_DOCUMENT
            {
                draft.place = w_b;
            }
        }
        v.write.apply(Change::from_batch(edit_wb, &stamp(20))).expect("wb edit lands");

        // Genuinely empty admitted document at Project A.
        let (e_empty, b2) = core_memory::put_entity_with_document(
            &v.store.snapshot(),
            &|_: &RowKey| true,
            &kind,
            &cx,
            NewEntity {
                origin: b"all-readers-empty".to_vec(),
                place: proj_a,
                label: "empty".into(),
                fields: BTreeMap::new(),
                level: level::PUBLIC,
                document: None,
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("e_empty");
        v.write.apply(Change::from_batch(b2, &stamp(30))).expect("empty lands");

        let owner_scope = owner().value_over(&BTreeSet::from([w_a.world, w_b.world]));
        let bob_value = person("bob", &[w_a], level::RESTRICTED);
        let bob_narrowed = narrowed_world_reader("bob", w_a, vec![proj_b]);

        let view_value = NarrowedView::new(&read(&v), BodyOf::Core, owner(), vec![bob_value])
            .core_rows_seen_by_every_reader();
        let view_narrowed = NarrowedView::new(&read(&v), BodyOf::Core, owner(), vec![bob_narrowed])
            .core_rows_seen_by_every_reader();

        for (label, cv) in [("bob_value", &view_value), ("bob_narrowed", &view_narrowed)] {
            assert!(
                cv.get(&core_memory::entity_key(e_wb_edit)).is_some(),
                "{label}: entity row at Project A stays visible"
            );
            assert!(
                !cv.document_admitted(e_wb_edit),
                "{label}: document_admitted must reject when an edit sits outside bob's reach"
            );
            assert_eq!(
                core_memory::read_document(cv, &owner_scope, e_wb_edit),
                None,
                "{label}: read_document must return None, never Some(\"\")"
            );
            assert_eq!(
                core_memory::read_document_at(cv, &owner_scope, DocumentId::head(e_wb_edit), None),
                None,
                "{label}: read_document_at must return None, never empty DocumentRead"
            );

            assert!(
                cv.document_admitted(e_empty),
                "{label}: genuinely empty admitted document stays admitted"
            );
            assert_eq!(
                core_memory::read_document(cv, &owner_scope, e_empty).as_deref(),
                Some(""),
                "{label}: genuinely empty admitted document reads as Some(\"\")"
            );
        }
    }

    #[test]
    fn narrowed_hold_overlay_staged_new_entity_document_admitted_and_excluded_staged_denied() {
        use core_rows::document::DocumentId;
        use core_rows::memory::NewEntity;
        use core_rows::scope::Axis;

        let mut v = vault();
        let kind = v.tables.kinds.get(&PAGE).expect("page kind").clone();
        let w_a = world("a");
        let proj_a = Place {
            project: Axis::One(id("proj-a")),
            ..w_a
        };
        let proj_b = Place {
            project: Axis::One(id("proj-b")),
            ..w_a
        };
        let cx = WriteContext {
            writer: Writer {
                id: id("owner"),
                class: WriterClass::Human,
            },
            at: Moment(10),
        };
        let stamp = |when: u64| Stamp {
            who: id("owner"),
            when: Moment(when),
            basis: id("receipt"),
            machine: id("this machine"),
        };

        let src_b = put(&mut v, owner(), proj_b, level::PUBLIC, "secret b", "ov-src-b")
            .expect("proj_b source");

        // Pre-existing admitted entity at Project A.
        let (e_existing, b_exist) = core_memory::put_entity_with_document(
            &v.store.snapshot(),
            &|_: &RowKey| true,
            &kind,
            &cx,
            NewEntity {
                origin: b"ov-ent-1".to_vec(),
                place: proj_a,
                label: "existing".into(),
                fields: BTreeMap::new(),
                level: level::PUBLIC,
                document: Some("base text".into()),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("e_existing");
        v.write.apply(Change::from_batch(b_exist, &stamp(10))).expect("existing lands");

        // Pre-existing entity at Project A that ALREADY has an excluded Project B edit in base.
        let (e_pre_bad, b_pre) = core_memory::put_entity_with_document(
            &v.store.snapshot(),
            &|_: &RowKey| true,
            &kind,
            &cx,
            NewEntity {
                origin: b"ov-ent-2".to_vec(),
                place: proj_a,
                label: "pre-bad".into(),
                fields: BTreeMap::new(),
                level: level::PUBLIC,
                document: Some("public".into()),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("e_pre_bad");
        v.write.apply(Change::from_batch(b_pre, &stamp(15))).expect("pre_bad lands");
        let pre_bad_edit = core_memory::edit_document(
            &v.store.snapshot(),
            &kind,
            &cx,
            e_pre_bad,
            core_memory::DocumentChange {
                offset: 6,
                remove: 0,
                insert: " + secret".into(),
                source: Source::UserStated,
                written_from: vec![src_b.clone()],
            },
        )
        .expect("pre_bad edit");
        v.write
            .apply(Change::from_batch(pre_bad_edit, &stamp(16)))
            .expect("pre_bad edit lands");

        let reader = narrowed_world_reader("bob", w_a, vec![proj_b]);
        let core_scope = reader.value_for_core_context(&w_a);
        let core_view = NarrowedView::new(&read(&v), BodyOf::Core, reader, Vec::new());

        // 1. Newly staged entity at unnarrowed Project A: readable through Overlay.
        let (e_new, b_new) = core_memory::put_entity_with_document(
            &v.store.snapshot(),
            &|_: &RowKey| true,
            &kind,
            &cx,
            NewEntity {
                origin: b"ov-ent-3".to_vec(),
                place: proj_a,
                label: "staged-open".into(),
                fields: BTreeMap::new(),
                level: level::PUBLIC,
                document: Some("staged alpha".into()),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("e_new");
        let mut over_new = crate::overlay::Overlay::new(&core_view);
        over_new.take_in(b_new.clone());
        assert!(!core_view.document_admitted(e_new));
        assert!(over_new.document_admitted(e_new));
        assert_eq!(
            core_memory::read_document(&over_new, &core_scope, e_new).as_deref(),
            Some("staged alpha")
        );
        assert_eq!(
            core_memory::read_document_at(&over_new, &core_scope, DocumentId::head(e_new), None)
                .map(|d| d.text)
                .as_deref(),
            Some("staged alpha")
        );

        // 2. Newly staged entity at EXCLUDED Project B: denied through Overlay.
        let (e_excl, b_excl) = core_memory::put_entity_with_document(
            &v.store.snapshot(),
            &|_: &RowKey| true,
            &kind,
            &cx,
            NewEntity {
                origin: b"ov-ent-4".to_vec(),
                place: proj_b,
                label: "staged-excl".into(),
                fields: BTreeMap::new(),
                level: level::PUBLIC,
                document: Some("staged secret".into()),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("e_excl");
        let mut over_excl = crate::overlay::Overlay::new(&core_view);
        over_excl.take_in(b_excl.clone());
        assert!(!over_excl.document_admitted(e_excl));
        assert_eq!(core_memory::read_document(&over_excl, &core_scope, e_excl), None);
        assert_eq!(
            core_memory::read_document_at(&over_excl, &core_scope, DocumentId::head(e_excl), None),
            None
        );

        // 3. Newly staged entity at Project A sourced from EXCLUDED Project B: denied.
        let (e_mixed, b_mixed) = core_memory::put_entity_with_document(
            &v.store.snapshot(),
            &|_: &RowKey| true,
            &kind,
            &cx,
            NewEntity {
                origin: b"ov-ent-5".to_vec(),
                place: proj_a,
                label: "staged-mixed".into(),
                fields: BTreeMap::new(),
                level: level::PUBLIC,
                document: Some("leaked bravo".into()),
                source: Source::UserStated,
                written_from: vec![src_b.clone()],
            },
        )
        .expect("e_mixed");
        let mut over_mixed = crate::overlay::Overlay::new(&core_view);
        over_mixed.take_in(b_mixed);
        assert!(!over_mixed.document_admitted(e_mixed));
        assert_eq!(core_memory::read_document(&over_mixed, &core_scope, e_mixed), None);

        // 4. Existing admitted entity with a newly staged edit sourced from EXCLUDED Project B: denied.
        let b_bad_edit = core_memory::edit_document(
            &v.store.snapshot(),
            &kind,
            &cx,
            e_existing,
            core_memory::DocumentChange {
                offset: 9,
                remove: 0,
                insert: " + bravo".into(),
                source: Source::UserStated,
                written_from: vec![src_b],
            },
        )
        .expect("bad staged edit");
        let mut over_bad_edit = crate::overlay::Overlay::new(&core_view);
        over_bad_edit.take_in(b_bad_edit);
        assert!(!over_bad_edit.document_admitted(e_existing));
        assert_eq!(core_memory::read_document(&over_bad_edit, &core_scope, e_existing), None);

        // 5. Pre-existing entity with hidden Project B edit in base stays denied even with benign staged edit.
        let b_benign = core_memory::edit_document(
            &v.store.snapshot(),
            &kind,
            &cx,
            e_pre_bad,
            core_memory::DocumentChange {
                offset: 0,
                remove: 0,
                insert: "prefix ".into(),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("benign edit");
        let mut over_pre_bad = crate::overlay::Overlay::new(&core_view);
        over_pre_bad.take_in(b_benign);
        assert!(!over_pre_bad.document_admitted(e_pre_bad));
        assert_eq!(core_memory::read_document(&over_pre_bad, &core_scope, e_pre_bad), None);

        // 6. RunSight places cut on Overlay: staged at Project A admitted, staged at Project B denied.
        let rs_view = NarrowedView::new(&read(&v), BodyOf::Core, owner(), Vec::new())
            .with_run_sight(run_sight::RunSight {
                places: Some(BTreeSet::from([proj_a])),
                frozen_readers: vec![run_sight::FrozenReader::from_reader(&owner(), Vec::new())],
                incarnation: id("inc-ov-rs"),
                case_sources: None,
            });
        let owner_scope = owner().value_over(&BTreeSet::from([w_a.world]));
        let mut over_rs_ok = crate::overlay::Overlay::new(&rs_view);
        over_rs_ok.take_in(b_new);
        assert!(over_rs_ok.document_admitted(e_new));
        assert_eq!(
            core_memory::read_document(&over_rs_ok, &owner_scope, e_new).as_deref(),
            Some("staged alpha")
        );
        let mut over_rs_excl = crate::overlay::Overlay::new(&rs_view);
        over_rs_excl.take_in(b_excl);
        assert!(!over_rs_excl.document_admitted(e_excl));
        assert_eq!(core_memory::read_document(&over_rs_excl, &owner_scope, e_excl), None);
    }

    #[test]
    fn overlay_tombstone_hold_inputs_only_admits_newly_staged_entity_and_still_blocks_preexisting_or_excluded() {
        use core_rows::document::DocumentId;
        use core_rows::memory::NewEntity;
        use core_rows::scope::Axis;

        let mut v = vault();
        let kind = v.tables.kinds.get(&PAGE).expect("page kind").clone();
        let w_a = world("a");
        let proj_a = Place {
            project: Axis::One(id("proj-a")),
            ..w_a
        };
        let proj_b = Place {
            project: Axis::One(id("proj-b")),
            ..w_a
        };
        let cx = WriteContext {
            writer: Writer {
                id: id("owner"),
                class: WriterClass::Human,
            },
            at: Moment(10),
        };
        let stamp = |when: u64| Stamp {
            who: id("owner"),
            when: Moment(when),
            basis: id("receipt"),
            machine: id("this machine"),
        };

        let (e_in_inputs, b_in_inputs) = core_memory::put_entity_with_document(
            &v.store.snapshot(),
            &|_: &RowKey| true,
            &kind,
            &cx,
            NewEntity {
                origin: b"tomb-io-1".to_vec(),
                place: proj_a,
                label: "in-inputs".into(),
                fields: BTreeMap::new(),
                level: level::PUBLIC,
                document: Some("allowed existing".into()),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("e_in_inputs");
        v.write
            .apply(Change::from_batch(b_in_inputs, &stamp(10)))
            .expect("e_in_inputs lands");

        let (e_old, b_old) = core_memory::put_entity_with_document(
            &v.store.snapshot(),
            &|_: &RowKey| true,
            &kind,
            &cx,
            NewEntity {
                origin: b"tomb-io-2".to_vec(),
                place: proj_a,
                label: "old-hidden".into(),
                fields: BTreeMap::new(),
                level: level::PUBLIC,
                document: Some("hidden existing".into()),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("e_old");
        v.write
            .apply(Change::from_batch(b_old, &stamp(11)))
            .expect("e_old lands");

        let (e_new, b_new) = core_memory::put_entity_with_document(
            &v.store.snapshot(),
            &|_: &RowKey| true,
            &kind,
            &cx,
            NewEntity {
                origin: b"tomb-io-3".to_vec(),
                place: proj_a,
                label: "staged-new".into(),
                fields: BTreeMap::new(),
                level: level::PUBLIC,
                document: Some("staged under inputs-only".into()),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("e_new");

        let (e_excl, b_excl) = core_memory::put_entity_with_document(
            &v.store.snapshot(),
            &|_: &RowKey| true,
            &kind,
            &cx,
            NewEntity {
                origin: b"tomb-io-4".to_vec(),
                place: proj_b,
                label: "staged-excl".into(),
                fields: BTreeMap::new(),
                level: level::PUBLIC,
                document: Some("secret staged at b".into()),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("e_excl");

        let b_edit_old = core_memory::edit_document(
            &v.store.snapshot(),
            &kind,
            &cx,
            e_old,
            core_memory::DocumentChange {
                offset: 0,
                remove: 0,
                insert: "extra ".into(),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("edit on e_old");

        let inputs = inputs::InputsOnly::default().given([core_memory::entity_key(e_in_inputs)]);
        let owner_scope = owner().value_over(&BTreeSet::from([w_a.world]));
        let owner_view = NarrowedView::new(&read(&v), BodyOf::Core, owner(), Vec::new())
            .with_inputs_only(inputs.clone());

        let bob_narrowed = narrowed_world_reader("bob", w_a, vec![proj_b]);
        let bob_scope = bob_narrowed.value_for_core_context(&w_a);
        let narrowed_view =
            NarrowedView::new(&read(&v), BodyOf::Core, bob_narrowed, Vec::new())
                .with_inputs_only(inputs);

        for (label, cv, scope) in [
            ("owner", &owner_view, &owner_scope),
            ("narrowed", &narrowed_view, &bob_scope),
        ] {
            assert!(
                cv.document_admitted(e_in_inputs),
                "{label}: named input stays admitted"
            );
            assert!(
                !cv.document_admitted(e_old),
                "{label}: unnamed pre-existing entity stays denied"
            );
            assert!(
                !cv.document_admitted(e_new),
                "{label}: absent entity stays denied on direct view"
            );

            // Newly staged entity at admitted Project A reads through Overlay and Written.
            let mut over_new = crate::overlay::Overlay::new(cv);
            over_new.take_in(b_new.clone());
            assert!(
                over_new.document_admitted(e_new),
                "{label}: newly staged entity admitted under InputsOnly"
            );
            assert_eq!(
                core_memory::read_document(&over_new, scope, e_new).as_deref(),
                Some("staged under inputs-only"),
                "{label}: read_document reads newly staged entity under InputsOnly"
            );
            assert_eq!(
                core_memory::read_document_at(&over_new, scope, DocumentId::head(e_new), None)
                    .map(|d| d.text)
                    .as_deref(),
                Some("staged under inputs-only"),
                "{label}: read_document_at reads newly staged entity under InputsOnly"
            );
            assert_eq!(
                core_memory::text_ops::read_written(cv, &b_new, e_new)
                    .map(|d| d.text)
                    .as_deref(),
                Some("staged under inputs-only"),
                "{label}: read_written reads newly staged entity under InputsOnly"
            );

            // Pre-existing entity NOT in inputs remains denied even with a staged edit.
            let mut over_old = crate::overlay::Overlay::new(cv);
            over_old.take_in(b_edit_old.clone());
            assert!(
                !over_old.document_admitted(e_old),
                "{label}: pre-existing unnamed entity remains denied with staged edit"
            );
            assert_eq!(
                core_memory::read_document(&over_old, scope, e_old),
                None,
                "{label}: read_document denies pre-existing unnamed entity"
            );
            assert_eq!(
                core_memory::read_document_at(&over_old, scope, DocumentId::head(e_old), None),
                None,
                "{label}: read_document_at denies pre-existing unnamed entity"
            );

            // Pre-existing entity IN inputs deleted in Overlay returns false.
            let mut over_del = crate::overlay::Overlay::new(cv);
            over_del.take_in(Batch::new().delete(core_memory::entity_key(e_in_inputs)));
            assert!(
                !over_del.document_admitted(e_in_inputs),
                "{label}: deleted named entity returns false"
            );
            assert_eq!(
                core_memory::read_document(&over_del, scope, e_in_inputs),
                None,
                "{label}: read_document returns None for deleted named entity"
            );
        }

        // Brand-new entity staged at excluded Project B under Reader::Narrowed + InputsOnly stays denied.
        let mut over_excl = crate::overlay::Overlay::new(&narrowed_view);
        over_excl.take_in(b_excl);
        assert!(!over_excl.document_admitted(e_excl));
        assert_eq!(
            core_memory::read_document(&over_excl, &bob_scope, e_excl),
            None
        );
        assert_eq!(
            core_memory::read_document_at(&over_excl, &bob_scope, DocumentId::head(e_excl), None),
            None
        );
    }

    #[test]
    fn overlay_tombstone_hold_staged_restore_deleting_archive_and_mark_admits_under_run_sight_and_all_readers() {
        use core_rows::document::DocumentId;
        use core_rows::memory::NewEntity;
        use core_rows::scope::Axis;
        use core_rows::store::Op;

        let mut v = vault();
        let kind = v.tables.kinds.get(&PAGE).expect("page kind").clone();
        let w_a = world("a");
        let proj_a = Place {
            project: Axis::One(id("proj-a")),
            ..w_a
        };
        let cx = WriteContext {
            writer: Writer {
                id: id("owner"),
                class: WriterClass::Human,
            },
            at: Moment(10),
        };
        let stamp = |when: u64| Stamp {
            who: id("owner"),
            when: Moment(when),
            basis: id("receipt"),
            machine: id("this machine"),
        };

        let (e, b_ent) = core_memory::put_entity_with_document(
            &v.store.snapshot(),
            &|_: &RowKey| true,
            &kind,
            &cx,
            NewEntity {
                origin: b"tomb-restore-ent".to_vec(),
                place: proj_a,
                label: "archived-doc".into(),
                fields: BTreeMap::new(),
                level: level::PUBLIC,
                document: Some("restored document body".into()),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("e");
        v.write
            .apply(Change::from_batch(b_ent, &stamp(10)))
            .expect("entity lands");

        let ekey = core_memory::entity_key(e);
        let pre_snap = v.store.snapshot();
        let erow = pre_snap.get(&ekey).expect("entity row");
        let mut carried: Vec<Op> = vec![Op::Put {
            key: ekey.clone(),
            row: erow,
        }];
        for (k, row) in pre_snap.scan(&core_memory::shapes::TABLE_DOCUMENT, &e.0.to_stored()) {
            carried.push(Op::Put {
                key: RowKey::new(core_memory::shapes::TABLE_DOCUMENT, k),
                row,
            });
        }

        let arch_batch = core_memory::archive(&pre_snap, &cx, &ekey).expect("archive e");
        v.write
            .apply(Change::from_batch(arch_batch, &stamp(20)))
            .expect("archive lands");

        let arch_key = core_memory::archive_key_of(&ekey);
        let mark_key = core_memory::mark_key_of(&ekey);
        let deleted_mark = core_memory::Mark::Deleted {
            at: Moment(21),
            by_retention: false,
            parts: Vec::new(),
            kind: Some(PAGE),
        };
        let mark_batch = Batch::new().put(Draft::of(
            mark_key.clone(),
            core_memory::shapes::KIND_DELETE_MARK,
            w_a,
            &deleted_mark,
        ));
        v.write
            .apply(Change::from_batch(mark_batch, &stamp(21)))
            .expect("mark lands");

        assert!(v.store.snapshot().get(&arch_key).is_some());
        assert!(v.store.snapshot().get(&mark_key).is_some());

        let owner_scope = owner().value_over(&BTreeSet::from([w_a.world]));
        let view_run_sight = NarrowedView::new(&read(&v), BodyOf::Core, owner(), Vec::new())
            .with_run_sight(run_sight::RunSight {
                places: Some(BTreeSet::from([proj_a])),
                frozen_readers: vec![run_sight::FrozenReader::from_reader(&owner(), Vec::new())],
                incarnation: id("inc-tomb-restore"),
                case_sources: None,
            });
        let bob = person("bob", &[w_a], level::RESTRICTED);
        let view_all_readers = NarrowedView::new(&read(&v), BodyOf::Core, owner(), vec![bob])
            .core_rows_seen_by_every_reader();

        for (label, cv) in [
            ("run_sight", &view_run_sight),
            ("all_readers", &view_all_readers),
        ] {
            assert!(
                !cv.document_admitted(e),
                "{label}: archived/marked entity denied before restore"
            );
            assert_eq!(core_memory::read_document(cv, &owner_scope, e), None);

            // Pure Want::Delete tombstones admit in StagedOverBase without resurrecting marks.
            let mut over_del_only = crate::overlay::Overlay::new(cv);
            over_del_only.take_in(
                Batch::new()
                    .delete(arch_key.clone())
                    .delete(mark_key.clone()),
            );
            assert!(
                over_del_only.document_admitted(e),
                "{label}: pure delete overlay must honor TABLE_ARCHIVED and TABLE_MARK tombstones"
            );

            // Deleting only one of the two marks still withholds the document.
            let mut over_arch_only = crate::overlay::Overlay::new(cv);
            over_arch_only.lay(&carried);
            over_arch_only.take_in(Batch::new().delete(arch_key.clone()));
            assert!(
                !over_arch_only.document_admitted(e),
                "{label}: remaining TABLE_MARK still denies"
            );
            assert_eq!(
                core_memory::read_document(&over_arch_only, &owner_scope, e),
                None
            );

            let mut over_mark_only = crate::overlay::Overlay::new(cv);
            over_mark_only.lay(&carried);
            over_mark_only.take_in(Batch::new().delete(mark_key.clone()));
            assert!(
                !over_mark_only.document_admitted(e),
                "{label}: remaining TABLE_ARCHIVED still denies"
            );
            assert_eq!(
                core_memory::read_document(&over_mark_only, &owner_scope, e),
                None
            );

            // Deleting both marks restores admission and document reads.
            let mut over_restored = crate::overlay::Overlay::new(cv);
            over_restored.lay(&carried);
            over_restored.take_in(
                Batch::new()
                    .delete(arch_key.clone())
                    .delete(mark_key.clone()),
            );
            assert!(
                over_restored.document_admitted(e),
                "{label}: restored overlay must admit document"
            );
            assert_eq!(
                core_memory::read_document(&over_restored, &owner_scope, e).as_deref(),
                Some("restored document body"),
                "{label}: read_document must return restored text"
            );
            assert_eq!(
                core_memory::read_document_at(
                    &over_restored,
                    &owner_scope,
                    DocumentId::head(e),
                    None,
                )
                .map(|d| d.text)
                .as_deref(),
                Some("restored document body"),
                "{label}: read_document_at must return restored text"
            );
        }
    }

    #[test]
    fn overlay_tombstone_hold_staged_delete_of_excluded_document_or_lineage_row_does_not_resurrect() {
        use core_rows::document::DocumentId;
        use core_rows::memory::NewEntity;
        use core_rows::scope::Axis;
        use core_rows::store::Op;

        let mut v = vault();
        let kind = v.tables.kinds.get(&PAGE).expect("page kind").clone();
        let w_a = world("a");
        let proj_a = Place {
            project: Axis::One(id("proj-a")),
            ..w_a
        };
        let proj_b = Place {
            project: Axis::One(id("proj-b")),
            ..w_a
        };
        let cx = WriteContext {
            writer: Writer {
                id: id("owner"),
                class: WriterClass::Human,
            },
            at: Moment(10),
        };
        let stamp = |when: u64| Stamp {
            who: id("owner"),
            when: Moment(when),
            basis: id("receipt"),
            machine: id("this machine"),
        };

        let src_b = put(&mut v, owner(), proj_b, level::PUBLIC, "secret b", "tomb-src-b")
            .expect("proj_b source");

        // Case 1: entity at Project A with an excluded TABLE_DOCUMENT edit placed at Project B.
        let (e1, b1) = core_memory::put_entity_with_document(
            &v.store.snapshot(),
            &|_: &RowKey| true,
            &kind,
            &cx,
            NewEntity {
                origin: b"tomb-del-doc-ent".to_vec(),
                place: proj_a,
                label: "del-doc".into(),
                fields: BTreeMap::new(),
                level: level::PUBLIC,
                document: Some("alpha".into()),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("e1");
        v.write
            .apply(Change::from_batch(b1, &stamp(10)))
            .expect("e1 lands");
        let e1_init_docs: Vec<Op> = v
            .store
            .snapshot()
            .scan(&core_memory::shapes::TABLE_DOCUMENT, &e1.0.to_stored())
            .into_iter()
            .map(|(k, row)| Op::Put {
                key: RowKey::new(core_memory::shapes::TABLE_DOCUMENT, k),
                row,
            })
            .collect();

        let mut edit_b = core_memory::edit_document(
            &v.store.snapshot(),
            &kind,
            &cx,
            e1,
            core_memory::DocumentChange {
                offset: 5,
                remove: 0,
                insert: " + secret".into(),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("edit_b");
        let mut excl_doc_key = None;
        for want in &mut edit_b.wants {
            if let Want::Put(draft) = want
                && draft.key.table == core_memory::shapes::TABLE_DOCUMENT
            {
                draft.place = proj_b;
                excl_doc_key = Some(draft.key.clone());
            }
        }
        let excl_doc_key = excl_doc_key.expect("excluded TABLE_DOCUMENT key");
        v.write
            .apply(Change::from_batch(edit_b, &stamp(20)))
            .expect("edit_b lands");

        // Case 2: entity at Project A with an excluded TABLE_LINEAGE row citing src_b.
        let (e2, b2) = core_memory::put_entity_with_document(
            &v.store.snapshot(),
            &|_: &RowKey| true,
            &kind,
            &cx,
            NewEntity {
                origin: b"tomb-del-lin-ent".to_vec(),
                place: proj_a,
                label: "del-lin".into(),
                fields: BTreeMap::new(),
                level: level::PUBLIC,
                document: Some("clean".into()),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("e2");
        v.write
            .apply(Change::from_batch(b2, &stamp(30)))
            .expect("e2 lands");

        let edit_lin = core_memory::edit_document(
            &v.store.snapshot(),
            &kind,
            &cx,
            e2,
            core_memory::DocumentChange {
                offset: 5,
                remove: 0,
                insert: " + cited".into(),
                source: Source::UserStated,
                written_from: vec![src_b],
            },
        )
        .expect("edit_lin");
        let excl_lin_keys: Vec<RowKey> = edit_lin
            .wants
            .iter()
            .filter_map(|want| match want {
                Want::Put(draft) if draft.key.table == core_memory::shapes::TABLE_LINEAGE => {
                    Some(draft.key.clone())
                }
                _ => None,
            })
            .collect();
        assert!(!excl_lin_keys.is_empty(), "edit_lin wrote TABLE_LINEAGE");
        v.write
            .apply(Change::from_batch(edit_lin, &stamp(40)))
            .expect("edit_lin lands");
        let e2_docs: Vec<Op> = v
            .store
            .snapshot()
            .scan(&core_memory::shapes::TABLE_DOCUMENT, &e2.0.to_stored())
            .into_iter()
            .map(|(k, row)| Op::Put {
                key: RowKey::new(core_memory::shapes::TABLE_DOCUMENT, k),
                row,
            })
            .collect();

        let reader = narrowed_world_reader("bob", w_a, vec![proj_b]);
        let core_scope = reader.value_for_core_context(&w_a);
        let core_view = NarrowedView::new(&read(&v), BodyOf::Core, reader, Vec::new());

        // Case 1 assertions.
        assert!(!core_view.document_admitted(e1));
        assert_eq!(core_memory::read_document(&core_view, &core_scope, e1), None);

        let mut over1_del = crate::overlay::Overlay::new(&core_view);
        over1_del.take_in(Batch::new().delete(excl_doc_key.clone()));
        assert!(over1_del.document_admitted(e1));
        assert!(core_memory::read_document(&over1_del, &core_scope, e1).is_some());

        let mut over1_full = crate::overlay::Overlay::new(&core_view);
        over1_full.lay(&e1_init_docs);
        over1_full.take_in(Batch::new().delete(excl_doc_key));
        assert!(over1_full.document_admitted(e1));
        assert_eq!(
            core_memory::read_document(&over1_full, &core_scope, e1).as_deref(),
            Some("alpha")
        );
        assert_eq!(
            core_memory::read_document_at(&over1_full, &core_scope, DocumentId::head(e1), None)
                .map(|d| d.text)
                .as_deref(),
            Some("alpha")
        );

        // Case 2 assertions.
        assert!(!core_view.document_admitted(e2));
        assert_eq!(core_memory::read_document(&core_view, &core_scope, e2), None);

        let mut del_lin_batch = Batch::new();
        for key in &excl_lin_keys {
            del_lin_batch = del_lin_batch.delete(key.clone());
        }
        let mut over2_del = crate::overlay::Overlay::new(&core_view);
        over2_del.take_in(del_lin_batch.clone());
        assert!(over2_del.document_admitted(e2));
        assert!(core_memory::read_document(&over2_del, &core_scope, e2).is_some());

        let mut over2_full = crate::overlay::Overlay::new(&core_view);
        over2_full.lay(&e2_docs);
        over2_full.take_in(del_lin_batch);
        assert!(over2_full.document_admitted(e2));
        assert_eq!(
            core_memory::read_document(&over2_full, &core_scope, e2).as_deref(),
            Some("clean + cited")
        );
        assert_eq!(
            core_memory::read_document_at(&over2_full, &core_scope, DocumentId::head(e2), None)
                .map(|d| d.text)
                .as_deref(),
            Some("clean + cited")
        );
    }

    #[test]
    fn overlay_tombstone_hold_nested_overlay_tombstones_and_puts_compose_cleanly() {
        use core_rows::memory::NewEntity;
        use core_rows::scope::Axis;
        use core_rows::store::Op;

        let mut v = vault();
        let kind = v.tables.kinds.get(&PAGE).expect("page kind").clone();
        let w_a = world("a");
        let proj_a = Place {
            project: Axis::One(id("proj-a")),
            ..w_a
        };
        let proj_b = Place {
            project: Axis::One(id("proj-b")),
            ..w_a
        };
        let cx = WriteContext {
            writer: Writer {
                id: id("owner"),
                class: WriterClass::Human,
            },
            at: Moment(10),
        };
        let stamp = |when: u64| Stamp {
            who: id("owner"),
            when: Moment(when),
            basis: id("receipt"),
            machine: id("this machine"),
        };

        // 1. Live entity at Project A.
        let (e_live, b_live) = core_memory::put_entity_with_document(
            &v.store.snapshot(),
            &|_: &RowKey| true,
            &kind,
            &cx,
            NewEntity {
                origin: b"tomb-nest-1".to_vec(),
                place: proj_a,
                label: "live".into(),
                fields: BTreeMap::new(),
                level: level::PUBLIC,
                document: Some("base text".into()),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("e_live");
        v.write
            .apply(Change::from_batch(b_live, &stamp(10)))
            .expect("e_live lands");

        // 2. Archived entity at Project A.
        let (e_arch, b_arch) = core_memory::put_entity_with_document(
            &v.store.snapshot(),
            &|_: &RowKey| true,
            &kind,
            &cx,
            NewEntity {
                origin: b"tomb-nest-2".to_vec(),
                place: proj_a,
                label: "arch".into(),
                fields: BTreeMap::new(),
                level: level::PUBLIC,
                document: Some("archived text".into()),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("e_arch");
        v.write
            .apply(Change::from_batch(b_arch, &stamp(11)))
            .expect("e_arch lands");
        let e_arch_key = core_memory::entity_key(e_arch);
        let pre_arch = v.store.snapshot();
        let mut arch_carried = vec![Op::Put {
            key: e_arch_key.clone(),
            row: pre_arch.get(&e_arch_key).expect("e_arch row"),
        }];
        for (k, row) in pre_arch.scan(&core_memory::shapes::TABLE_DOCUMENT, &e_arch.0.to_stored()) {
            arch_carried.push(Op::Put {
                key: RowKey::new(core_memory::shapes::TABLE_DOCUMENT, k),
                row,
            });
        }
        let b_do_arch = core_memory::archive(&pre_arch, &cx, &e_arch_key).expect("archive e_arch");
        v.write
            .apply(Change::from_batch(b_do_arch, &stamp(12)))
            .expect("archive lands");
        let e_arch_mark_key = core_memory::archive_key_of(&e_arch_key);

        // 3. Entity at Project A with an excluded TABLE_DOCUMENT edit in base.
        let (e_with_edit, b_we) = core_memory::put_entity_with_document(
            &v.store.snapshot(),
            &|_: &RowKey| true,
            &kind,
            &cx,
            NewEntity {
                origin: b"tomb-nest-3".to_vec(),
                place: proj_a,
                label: "with-edit".into(),
                fields: BTreeMap::new(),
                level: level::PUBLIC,
                document: Some("clean".into()),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("e_with_edit");
        v.write
            .apply(Change::from_batch(b_we, &stamp(13)))
            .expect("e_with_edit lands");
        let mut b_base_excl = core_memory::edit_document(
            &v.store.snapshot(),
            &kind,
            &cx,
            e_with_edit,
            core_memory::DocumentChange {
                offset: 5,
                remove: 0,
                insert: " + secret".into(),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("base excl edit");
        let mut base_excl_draft = None;
        for want in &mut b_base_excl.wants {
            if let Want::Put(draft) = want
                && draft.key.table == core_memory::shapes::TABLE_DOCUMENT
            {
                draft.place = proj_b;
                base_excl_draft = Some(draft.clone());
            }
        }
        let base_excl_draft = base_excl_draft.expect("excluded TABLE_DOCUMENT draft");
        let base_excl_key = base_excl_draft.key.clone();
        v.write
            .apply(Change::from_batch(b_base_excl, &stamp(14)))
            .expect("base excl edit lands");

        // Staged excluded edit on e_live (for sub-case 1).
        let mut b_live_bad = core_memory::edit_document(
            &v.store.snapshot(),
            &kind,
            &cx,
            e_live,
            core_memory::DocumentChange {
                offset: 9,
                remove: 0,
                insert: " + bad".into(),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("staged bad edit");
        let mut live_bad_key = None;
        for want in &mut b_live_bad.wants {
            if let Want::Put(draft) = want
                && draft.key.table == core_memory::shapes::TABLE_DOCUMENT
            {
                draft.place = proj_b;
                live_bad_key = Some(draft.key.clone());
            }
        }
        let live_bad_key = live_bad_key.expect("staged bad edit key");

        // Staged new entity (for sub-case 3).
        let (e_new, b_new) = core_memory::put_entity_with_document(
            &v.store.snapshot(),
            &|_: &RowKey| true,
            &kind,
            &cx,
            NewEntity {
                origin: b"tomb-nest-4".to_vec(),
                place: proj_a,
                label: "nested-new".into(),
                fields: BTreeMap::new(),
                level: level::PUBLIC,
                document: Some("nested new body".into()),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("e_new");

        let reader = narrowed_world_reader("bob", w_a, vec![proj_b]);
        let core_scope = reader.value_for_core_context(&w_a);
        let owner_scope = owner().value_over(&BTreeSet::from([w_a.world]));
        let narrowed_view = NarrowedView::new(&read(&v), BodyOf::Core, reader, Vec::new());
        let plain_owner_view = NarrowedView::new(&read(&v), BodyOf::Core, owner(), Vec::new());
        let rs_view = NarrowedView::new(&read(&v), BodyOf::Core, owner(), Vec::new())
            .with_run_sight(run_sight::RunSight {
                places: Some(BTreeSet::from([proj_a])),
                frozen_readers: vec![run_sight::FrozenReader::from_reader(&owner(), Vec::new())],
                incarnation: id("inc-nested-arch"),
                case_sources: None,
            });

        // Sub-case 1: inner puts excluded TABLE_DOCUMENT edit, outer deletes it -> admitted!
        let mut inner1 = crate::overlay::Overlay::new(&narrowed_view);
        inner1.take_in(b_live_bad);
        assert!(!inner1.document_admitted(e_live));
        assert_eq!(core_memory::read_document(&inner1, &core_scope, e_live), None);
        let mut outer1 = crate::overlay::Overlay::new(&inner1);
        outer1.take_in(Batch::new().delete(live_bad_key));
        assert!(outer1.document_admitted(e_live));
        assert_eq!(
            core_memory::read_document(&outer1, &core_scope, e_live).as_deref(),
            Some("base text")
        );

        // Sub-case 2: inner deletes TABLE_ARCHIVED, outer leaves it untouched -> still admitted!
        let mut inner2_del = crate::overlay::Overlay::new(&rs_view);
        inner2_del.take_in(Batch::new().delete(e_arch_mark_key.clone()));
        let outer2_del = crate::overlay::Overlay::new(&inner2_del);
        assert!(outer2_del.document_admitted(e_arch));

        let mut inner2 = crate::overlay::Overlay::new(&rs_view);
        inner2.lay(&arch_carried);
        inner2.take_in(Batch::new().delete(e_arch_mark_key));
        let outer2 = crate::overlay::Overlay::new(&inner2);
        assert!(inner2.document_admitted(e_arch));
        assert!(outer2.document_admitted(e_arch));
        assert_eq!(
            core_memory::read_document(&outer2, &owner_scope, e_arch).as_deref(),
            Some("archived text")
        );

        // Sub-case 3: inner puts new entity, outer deletes its TABLE_ENTITY -> denied (false)!
        for (label, cv, scope) in [
            ("narrowed", &narrowed_view, &core_scope),
            ("plain_owner", &plain_owner_view, &owner_scope),
        ] {
            let mut inner3 = crate::overlay::Overlay::new(cv);
            inner3.take_in(b_new.clone());
            assert!(inner3.document_admitted(e_new), "{label}: inner admits new entity");
            let mut outer3 = crate::overlay::Overlay::new(&inner3);
            outer3.take_in(Batch::new().delete(core_memory::entity_key(e_new)));
            assert!(
                !outer3.document_admitted(e_new),
                "{label}: outer delete of TABLE_ENTITY denies"
            );
            assert_eq!(core_memory::read_document(&outer3, scope, e_new), None);
        }

        // Sub-case 4: inner deletes excluded TABLE_DOCUMENT edit, outer puts excluded edit at same key -> denied!
        let mut inner4 = crate::overlay::Overlay::new(&narrowed_view);
        inner4.take_in(Batch::new().delete(base_excl_key));
        assert!(inner4.document_admitted(e_with_edit));
        let mut outer4 = crate::overlay::Overlay::new(&inner4);
        outer4.take_in(Batch::new().put(base_excl_draft));
        assert!(!outer4.document_admitted(e_with_edit));
        assert_eq!(
            core_memory::read_document(&outer4, &core_scope, e_with_edit),
            None
        );
    }

    #[test]
    fn search_served_hold_overlay_tombstone_and_staged_readers_edit_respected_with_zero_served() {
        use core_rows::readers::Readers;

        let mut v = vault();
        let w_a = world("a");
        let cx = WriteContext {
            writer: Writer {
                id: id("owner"),
                class: WriterClass::Human,
            },
            at: Moment(10),
        };
        let stamp = |when: u64, tag: &str| Stamp {
            who: id("owner"),
            when: Moment(when),
            basis: id(tag),
            machine: id("this machine"),
        };

        let rk_live =
            put(&mut v, owner(), w_a, level::PUBLIC, "live row", "sh-live").expect("live row");
        let rk_arch =
            put(&mut v, owner(), w_a, level::PUBLIC, "archived row", "sh-arch").expect("arch row");
        let rk_mark =
            put(&mut v, owner(), w_a, level::PUBLIC, "marked row", "sh-mark").expect("mark row");

        let arch_batch =
            core_memory::archive(&v.store.snapshot(), &cx, &rk_arch).expect("archive rk_arch");
        v.write
            .apply(Change::from_batch(arch_batch, &stamp(20, "sh-arch-op")))
            .expect("archive lands");
        let arch_key = core_memory::archive_key_of(&rk_arch);

        let mark_key = core_memory::mark_key_of(&rk_mark);
        let deleted_mark = core_memory::Mark::Deleted {
            at: Moment(21),
            by_retention: false,
            parts: Vec::new(),
            kind: Some(NOTE),
        };
        v.write
            .apply(Change::from_batch(
                Batch::new().put(Draft::of(
                    mark_key.clone(),
                    core_memory::shapes::KIND_DELETE_MARK,
                    w_a,
                    &deleted_mark,
                )),
                &stamp(21, "sh-mark-op"),
            ))
            .expect("mark lands");

        let snap = v.store.snapshot();
        let live_row = snap.get(&rk_live).expect("live row exists");
        let arch_row = snap.get(&rk_arch).expect("arch row exists");

        let bob = person("bob", &[w_a], level::PUBLIC);
        let build_views = || {
            let plain = NarrowedView::new(&read(&v), BodyOf::Core, owner(), vec![bob.clone()])
                .judging_writes_by(&[true, true]);
            let bound = NarrowedView::new(&read(&v), BodyOf::Core, owner(), vec![bob.clone()])
                .judging_writes_by(&[true, true])
                .core_rows_seen_by_every_reader();
            [("plain_core", plain), ("bound_core", bound)]
        };

        for (label, narrowed) in build_views() {
            assert_eq!(
                narrowed.row_admitted_for_all_holders(&rk_live),
                Some(true),
                "{label}: live PUBLIC row admitted to owner + bob"
            );
            assert_eq!(
                narrowed.row_admitted_for_all_holders(&rk_arch),
                Some(false),
                "{label}: archived row denied"
            );
            assert_eq!(
                narrowed.row_admitted_for_all_holders(&rk_mark),
                Some(false),
                "{label}: marked-deleted row denied"
            );

            // 1. Single Overlay: Want::Delete tombstone on live row denies it.
            let mut ov_tomb = crate::overlay::Overlay::new(&narrowed);
            ov_tomb.take_in(Batch::new().delete(rk_live.clone()));
            assert_eq!(
                ov_tomb.row_admitted_for_all_holders(&rk_live),
                Some(false),
                "{label}: staged Want::Delete tombstone denies live row"
            );

            // 2. Single Overlay: Want::Delete on TABLE_ARCHIVED and TABLE_MARK restores both rows.
            let mut ov_restore = crate::overlay::Overlay::new(&narrowed);
            ov_restore.take_in(
                Batch::new()
                    .delete(arch_key.clone())
                    .delete(mark_key.clone()),
            );
            assert_eq!(
                ov_restore.row_admitted_for_all_holders(&rk_arch),
                Some(true),
                "{label}: staged delete of TABLE_ARCHIVED admits restored row"
            );
            assert_eq!(
                ov_restore.row_admitted_for_all_holders(&rk_mark),
                Some(true),
                "{label}: staged delete of TABLE_MARK admits restored row"
            );

            // 3. Single Overlay: staged row.readers edit denying second judging holder bob.
            let mut ov_readers = crate::overlay::Overlay::new(&narrowed);
            ov_readers.take_in(Batch::new().put(
                Draft::new(
                    rk_live.clone(),
                    live_row.kind.clone(),
                    live_row.place,
                    live_row.body.clone(),
                )
                .with_readers(Some(Readers::named([id("owner")]))),
            ));
            assert_eq!(
                ov_readers.row_admitted_for_all_holders(&rk_live),
                Some(false),
                "{label}: staged row.readers excluding bob denies row"
            );

            // 4. Nested Overlay over Overlay:
            let outer_keep_tomb = crate::overlay::Overlay::new(&ov_tomb);
            assert_eq!(
                outer_keep_tomb.row_admitted_for_all_holders(&rk_live),
                Some(false),
                "{label}: nested overlay inherits inner tombstone"
            );
            let mut outer_reput = crate::overlay::Overlay::new(&ov_tomb);
            outer_reput.take_in(Batch::new().put(Draft::new(
                rk_live.clone(),
                live_row.kind.clone(),
                live_row.place,
                live_row.body.clone(),
            )));
            assert_eq!(
                outer_reput.row_admitted_for_all_holders(&rk_live),
                Some(true),
                "{label}: nested outer put over inner tombstone re-admits"
            );

            let outer_keep_restore = crate::overlay::Overlay::new(&ov_restore);
            assert_eq!(
                outer_keep_restore.row_admitted_for_all_holders(&rk_arch),
                Some(true),
                "{label}: nested overlay inherits inner TABLE_ARCHIVED restore"
            );
            assert_eq!(
                outer_keep_restore.row_admitted_for_all_holders(&rk_mark),
                Some(true),
                "{label}: nested overlay inherits inner TABLE_MARK restore"
            );
            let mut outer_narrow_restored = crate::overlay::Overlay::new(&ov_restore);
            outer_narrow_restored.take_in(Batch::new().put(
                Draft::new(
                    rk_arch.clone(),
                    arch_row.kind.clone(),
                    arch_row.place,
                    arch_row.body.clone(),
                )
                .with_readers(Some(Readers::named([id("owner")]))),
            ));
            assert_eq!(
                outer_narrow_restored.row_admitted_for_all_holders(&rk_arch),
                Some(false),
                "{label}: nested outer row.readers excluding bob denies inner-restored row"
            );

            let mut outer_widen_readers = crate::overlay::Overlay::new(&ov_readers);
            outer_widen_readers.take_in(Batch::new().put(
                Draft::new(
                    rk_live.clone(),
                    live_row.kind.clone(),
                    live_row.place,
                    live_row.body.clone(),
                )
                .with_readers(Some(Readers::named([id("owner"), id("bob")]))),
            ));
            assert_eq!(
                outer_widen_readers.row_admitted_for_all_holders(&rk_live),
                Some(true),
                "{label}: nested outer row.readers naming owner + bob re-admits"
            );

            assert!(
                narrowed.served().is_empty(),
                "{label}: NarrowedView::served() must remain completely empty, got {:?}",
                narrowed.served()
            );
            assert!(
                narrowed.weighed().is_empty(),
                "{label}: NarrowedView::weighed() must remain completely empty"
            );
        }

        // 5. InputsOnly: newly staged row in Overlay admitted, preexisting unlisted row blocked.
        let inputs = inputs::InputsOnly::default().given([rk_arch.clone()]);
        let io_view = NarrowedView::new(&read(&v), BodyOf::Core, owner(), vec![bob])
            .judging_writes_by(&[true, true])
            .with_inputs_only(inputs);
        assert_eq!(io_view.row_admitted_for_all_holders(&rk_live), Some(false));
        let rk_new = RowKey::new(core_rows::memory::TABLE_RECORD, b"sh-staged-new".to_vec());
        let mut ov_new = crate::overlay::Overlay::new(&io_view);
        ov_new.take_in(Batch::new().put(Draft::new(
            rk_new.clone(),
            live_row.kind.clone(),
            live_row.place,
            live_row.body.clone(),
        )));
        assert_eq!(
            ov_new.row_admitted_for_all_holders(&rk_new),
            Some(true),
            "InputsOnly admits newly staged row in Overlay"
        );
        assert_eq!(
            ov_new.row_admitted_for_all_holders(&rk_live),
            Some(false),
            "InputsOnly still blocks preexisting unlisted row"
        );
        assert!(io_view.served().is_empty());
    }

    #[test]
    fn search_served_hold_meso_word_view_enforces_f_t1_09_on_non_whole_facets() {
        use core_rows::memory::{Holder, Holders, KIND_HOLDERS};
        use core_rows::readers::Readers;
        use core_rows::scope::{ScopeValue, Sight};

        let mut v = vault();
        let w_a = world("a");
        let stamp = |at: u64, tag: &str| Stamp {
            who: id("owner"),
            when: Moment(at),
            basis: id(tag),
            machine: id("m"),
        };

        let rk_readers = put(
            &mut v,
            owner(),
            w_a,
            level::PUBLIC,
            "beryl readers named both",
            "meso-f4-readers",
        )
        .expect("readers row");
        let rk_held = put(
            &mut v,
            owner(),
            w_a,
            level::PUBLIC,
            "beryl holders named both",
            "meso-f4-held",
        )
        .expect("held row");
        let rk_plain = put(
            &mut v,
            owner(),
            w_a,
            level::PUBLIC,
            "beryl plain control",
            "meso-f4-plain",
        )
        .expect("plain row");
        let rk_sealed_readers = put(
            &mut v,
            owner(),
            w_a,
            level::SEALED,
            "beryl sealed readers named both",
            "meso-f4-sealed-r",
        )
        .expect("sealed readers row");
        let rk_sealed_held = put(
            &mut v,
            owner(),
            w_a,
            level::SEALED,
            "beryl sealed holders named both",
            "meso-f4-sealed-h",
        )
        .expect("sealed held row");

        // Keep existing shared index rows while attaching row.readers and TABLE_HOLDERS that
        // explicitly name BOTH owner and bob.
        let snap0 = v.store.snapshot();
        let r_row = snap0.get(&rk_readers).expect("readers row");
        let sr_row = snap0.get(&rk_sealed_readers).expect("sealed readers row");
        let mut both_holders = vec![Holder::Person(id("owner")), Holder::Person(id("bob"))];
        both_holders.sort();
        let holders_body = Holders {
            named: both_holders,
        };
        let both_readers = Readers::named([id("owner"), id("bob")]);
        v.write
            .apply(Change::from_batch(
                Batch::new()
                    .put(
                        Draft::new(rk_readers.clone(), r_row.kind, r_row.place, r_row.body)
                            .with_readers(Some(both_readers.clone())),
                    )
                    .put(core_memory::stored::draft(
                        core_memory::holders::holders_key(&rk_held),
                        KIND_HOLDERS,
                        w_a,
                        &holders_body,
                    ))
                    .put(
                        Draft::new(
                            rk_sealed_readers.clone(),
                            sr_row.kind,
                            sr_row.place,
                            sr_row.body,
                        )
                        .with_readers(Some(both_readers)),
                    )
                    .put(core_memory::stored::draft(
                        core_memory::holders::holders_key(&rk_sealed_held),
                        KIND_HOLDERS,
                        w_a,
                        &holders_body,
                    )),
                &stamp(60, "meso-f4-restrict"),
            ))
            .expect("restrictions apply");

        let posting_of =
            |rk: &RowKey| ix::posting_key(&ix::term_id("beryl"), &ix::encode_row_key(rk));
        let row_list_of = |rk: &RowKey| RowKey::new(ix::TABLE_ROW, ix::encode_row_key(rk));

        let windowed_bob = Reader::Value(ScopeValue {
            reader: id("bob"),
            at: Moment(100),
            sights: vec![Sight {
                place: w_a,
                window: Window {
                    from: Some(Moment(1)),
                    until: Some(Moment(200)),
                },
                floor: level::PUBLIC,
            }],
        });
        let plain_bob = person("bob", &[w_a], level::PUBLIC);
        let run_sight = run_sight::RunSight {
            places: None,
            frozen_readers: vec![run_sight::FrozenReader::from_reader(&plain_bob, Vec::new())],
            incarnation: id("meso-f4-inc"),
            case_sources: None,
        };
        let inputs = inputs::InputsOnly::default().given([
            rk_readers.clone(),
            rk_held.clone(),
            rk_plain.clone(),
        ]);

        let scenarios: [(&str, NarrowedView, &[RowKey], &[RowKey]); 4] = [
            (
                "time-windowed",
                NarrowedView::new(&read(&v), BodyOf::Core, owner(), vec![windowed_bob])
                    .judging_writes_by(&[true, true])
                    .core_rows_seen_by_every_reader(),
                &[rk_readers.clone(), rk_held.clone()],
                &[rk_plain.clone()],
            ),
            (
                "run_sight",
                NarrowedView::new(&read(&v), BodyOf::Core, owner(), vec![plain_bob.clone()])
                    .judging_writes_by(&[true, true])
                    .with_run_sight(run_sight)
                    .core_rows_seen_by_every_reader(),
                &[rk_readers.clone(), rk_held.clone()],
                &[rk_plain.clone()],
            ),
            (
                "inputs_only",
                NarrowedView::new(&read(&v), BodyOf::Core, owner(), vec![plain_bob])
                    .judging_writes_by(&[true, true])
                    .with_inputs_only(inputs)
                    .core_rows_seen_by_every_reader(),
                &[rk_readers.clone(), rk_held.clone()],
                &[rk_plain.clone()],
            ),
            (
                "sealed_owner_only",
                NarrowedView::new(&read(&v), BodyOf::Core, owner(), Vec::new())
                    .core_rows_seen_by_every_reader(),
                &[
                    rk_readers.clone(),
                    rk_held.clone(),
                    rk_sealed_readers.clone(),
                    rk_sealed_held.clone(),
                ],
                &[rk_plain.clone()],
            ),
        ];

        for (label, nv, denied_rows, allowed_rows) in scenarios {
            let base = nv.whole();
            for all_holders in [false, true] {
                let word_view = AllHoldersWordView::new(&base, &nv, all_holders);
                let scanned_postings: BTreeSet<Vec<u8>> = word_view
                    .scan(&ix::TABLE_POSTING, &ix::term_id("beryl").to_stored())
                    .into_iter()
                    .map(|(k, _)| k)
                    .collect();
                let scanned_lists: BTreeSet<Vec<u8>> = word_view
                    .scan(&ix::TABLE_ROW, b"")
                    .into_iter()
                    .map(|(k, _)| k)
                    .collect();

                for rk in denied_rows {
                    let pk = posting_of(rk);
                    let lk = row_list_of(rk);
                    assert_eq!(
                        word_view.get(&pk),
                        None,
                        "{label} (all_holders={all_holders}): AllHoldersWordView::get must deny TABLE_POSTING for F-T1-09 row {rk:?}"
                    );
                    assert_eq!(
                        word_view.get(&lk),
                        None,
                        "{label} (all_holders={all_holders}): AllHoldersWordView::get must deny TABLE_ROW for F-T1-09 row {rk:?}"
                    );
                    assert!(
                        !scanned_postings.contains(&pk.key),
                        "{label} (all_holders={all_holders}): AllHoldersWordView::scan must omit TABLE_POSTING for {rk:?}"
                    );
                    assert!(
                        !scanned_lists.contains(&lk.key),
                        "{label} (all_holders={all_holders}): AllHoldersWordView::scan must omit TABLE_ROW for {rk:?}"
                    );
                }
                for rk in allowed_rows {
                    let pk = posting_of(rk);
                    let lk = row_list_of(rk);
                    assert!(
                        word_view.get(&pk).is_some(),
                        "{label} (all_holders={all_holders}): control plain row TABLE_POSTING must be admitted"
                    );
                    assert!(
                        word_view.get(&lk).is_some(),
                        "{label} (all_holders={all_holders}): control plain row TABLE_ROW must be admitted"
                    );
                }
            }
            assert!(
                nv.served().is_empty(),
                "{label}: AllHoldersWordView probes must leave served() empty"
            );
            // Cross-check parity with NarrowedView::get and NarrowedView::scan.
            for rk in denied_rows {
                assert_eq!(nv.get(&posting_of(rk)), None, "{label}: NarrowedView::get parity");
                assert_eq!(nv.get(&row_list_of(rk)), None, "{label}: NarrowedView::get parity");
            }
        }
    }

    #[test]
    fn search_served_hold_meso_run_sight_evaluates_staged_narrowing_and_widening() {
        use core_rows::memory::{Holder, Holders, KIND_HOLDERS};
        use core_rows::readers::Readers;

        let mut v = vault();
        let w_a = world("a");
        let stamp = |at: u64, tag: &str| Stamp {
            who: id("owner"),
            when: Moment(at),
            basis: id(tag),
            machine: id("m"),
        };

        let rk_open = put(
            &mut v,
            owner(),
            w_a,
            level::PUBLIC,
            "garnet open row",
            "meso-f5-open",
        )
        .expect("open row");
        let rk_restricted = put(
            &mut v,
            owner(),
            w_a,
            level::PUBLIC,
            "garnet base readers restricted",
            "meso-f5-restricted",
        )
        .expect("restricted row");
        let rk_held = put(
            &mut v,
            owner(),
            w_a,
            level::PUBLIC,
            "garnet base holders restricted",
            "meso-f5-held",
        )
        .expect("held row");

        let snap0 = v.store.snapshot();
        let open_row = snap0.get(&rk_open).expect("open row");
        let restricted_row = snap0.get(&rk_restricted).expect("restricted row");
        let hk_open = core_memory::holders::holders_key(&rk_open);
        let hk_held = core_memory::holders::holders_key(&rk_held);

        v.write
            .apply(Change::from_batch(
                Batch::new()
                    .put(
                        Draft::new(
                            rk_restricted.clone(),
                            restricted_row.kind.clone(),
                            restricted_row.place,
                            restricted_row.body.clone(),
                        )
                        .with_readers(Some(Readers::named([id("owner")]))),
                    )
                    .put(core_memory::stored::draft(
                        hk_held.clone(),
                        KIND_HOLDERS,
                        w_a,
                        &Holders::of_writer(id("owner")),
                    )),
                &stamp(60, "meso-f5-prep"),
            ))
            .expect("base restrictions land");

        // RunSight carries frozen_reader `carol` who is NOT in self.readers (`[owner()]`).
        let carol = person("carol", &[w_a], level::PUBLIC);
        let run_sight = run_sight::RunSight {
            places: None,
            frozen_readers: vec![run_sight::FrozenReader::from_reader(&carol, Vec::new())],
            incarnation: id("meso-f5-inc"),
            case_sources: None,
        };
        let nv = NarrowedView::new(&read(&v), BodyOf::Core, owner(), Vec::new())
            .with_run_sight(run_sight);

        // Baseline checks against unstaged snapshot.
        assert_eq!(nv.row_admitted_for_all_holders(&rk_open), Some(true));
        assert_eq!(nv.row_admitted_for_all_holders(&rk_restricted), Some(false));
        assert_eq!(nv.row_admitted_for_all_holders(&rk_held), Some(false));

        // 1. Staged narrowing via row.readers excluding frozen_reader carol -> fail closed!
        let mut ov_narrow_readers = crate::overlay::Overlay::new(&nv);
        ov_narrow_readers.take_in(Batch::new().put(
            Draft::new(
                rk_open.clone(),
                open_row.kind.clone(),
                open_row.place,
                open_row.body.clone(),
            )
            .with_readers(Some(Readers::named([id("owner")]))),
        ));
        assert_eq!(
            ov_narrow_readers.row_admitted_for_all_holders(&rk_open),
            Some(false),
            "staged row.readers excluding RunSight frozen_reader carol must fail closed"
        );

        // 2. Staged narrowing via TABLE_HOLDERS excluding frozen_reader carol -> fail closed!
        let mut ov_narrow_holders = crate::overlay::Overlay::new(&nv);
        ov_narrow_holders.take_in(Batch::new().put(core_memory::stored::draft(
            hk_open,
            KIND_HOLDERS,
            w_a,
            &Holders::of_writer(id("owner")),
        )));
        assert_eq!(
            ov_narrow_holders.row_admitted_for_all_holders(&rk_open),
            Some(false),
            "staged TABLE_HOLDERS excluding RunSight frozen_reader carol must fail closed"
        );

        // 3. Staged widening via row.readers naming owner + carol (and None) -> admitted!
        let mut ov_widen_named = crate::overlay::Overlay::new(&nv);
        ov_widen_named.take_in(Batch::new().put(
            Draft::new(
                rk_restricted.clone(),
                restricted_row.kind.clone(),
                restricted_row.place,
                restricted_row.body.clone(),
            )
            .with_readers(Some(Readers::named([id("owner"), id("carol")]))),
        ));
        assert_eq!(
            ov_widen_named.row_admitted_for_all_holders(&rk_restricted),
            Some(true),
            "staged widened row.readers naming frozen_reader carol must admit"
        );

        let mut ov_widen_none = crate::overlay::Overlay::new(&nv);
        ov_widen_none.take_in(Batch::new().put(Draft::new(
            rk_restricted.clone(),
            restricted_row.kind,
            restricted_row.place,
            restricted_row.body,
        )));
        assert_eq!(
            ov_widen_none.row_admitted_for_all_holders(&rk_restricted),
            Some(true),
            "staged row.readers cleared to None must admit"
        );

        // 4. Staged widening via deleting TABLE_HOLDERS (and via adding carol to TABLE_HOLDERS) -> admitted!
        let mut ov_del_holders = crate::overlay::Overlay::new(&nv);
        ov_del_holders.take_in(Batch::new().delete(hk_held.clone()));
        assert_eq!(
            ov_del_holders.row_admitted_for_all_holders(&rk_held),
            Some(true),
            "staged Delete(TABLE_HOLDERS) must admit frozen_reader carol"
        );

        let mut both_holders = vec![Holder::Person(id("owner")), Holder::Person(id("carol"))];
        both_holders.sort();
        let mut ov_add_holder = crate::overlay::Overlay::new(&nv);
        ov_add_holder.take_in(Batch::new().put(core_memory::stored::draft(
            hk_held,
            KIND_HOLDERS,
            w_a,
            &Holders {
                named: both_holders,
            },
        )));
        assert_eq!(
            ov_add_holder.row_admitted_for_all_holders(&rk_held),
            Some(true),
            "staged TABLE_HOLDERS adding frozen_reader carol must admit"
        );

        assert!(
            nv.served().is_empty(),
            "RunSight staged narrowing/widening checks must leave served() empty"
        );
    }
}
