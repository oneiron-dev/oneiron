//! A pack sees its own plain rows, declared shared rows and the Memory rows all
//! readers may see. A core body normally reads the whole snapshot to judge a call.
//!
//! A view narrows before it scores or cuts a result. It records each served
//! revision so a later inner commit cannot lower the disclosure floor.
//! Probes also judge pending puts and tombstones, without serving them.

use crate::overlay::Pending;
use crate::types::{HeardRow, ReadState, ServedRow};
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
    Batch, Draft, Expectation, KindDecl, ROWS_A_LOOK, ReaderRule, Row, RowIndex, RowKey,
    StagedEntry, StagedView, View, Want,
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
mod tier_b;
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

fn side_table(table: &Name) -> bool {
    *table == core_memory::shapes::TABLE_LINEAGE
        || *table == core_memory::shapes::TABLE_MARK
        || *table == core_memory::shapes::TABLE_ARCHIVED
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
/// ([`NarrowedView::held_for_in`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HeldFor {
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
        // Only the destination roster can prove owner presence. A name supplied
        // by the caller can narrow disclosure but can never raise it.
        let proved = self
            .proved_audience
            .iter()
            .map(|r| (r, matches!(r, Reader::Everything { .. })));
        for (reader, is_owner) in proved.chain(self.narrowing_audience.iter().map(|r| (r, false))) {
            let target = if owner_tier_b && !is_owner {
                &tier_a_checks
            } else {
                checks
            };
            present.push(PresentReader {
                scope: reader.scope_for_shown_checks(view, worlds, target, true),
                class: ReaderClass::Present,
                is_owner,
            });
        }
        Clamp::for_present_readers(&caller_scope, &present, self.profile)
    }

    fn judges_tier_b(&self, at: usize, reader: &Reader) -> bool {
        at < self.holders.len() || self.is_proved_owner_id(reader.id())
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

/// A probe can see staged rows. It must never consume or populate the
/// ordinary read caches. Disclosure proofs always use the original snapshot.
#[derive(Clone, Copy)]
enum RowRead<'a> {
    Live {
        base: &'a Snapshot,
        heard: Option<&'a HeardRow>,
    },
    Probe {
        base: &'a Snapshot,
        rows: &'a dyn View,
    },
}

impl<'a> RowRead<'a> {
    fn base(self) -> &'a Snapshot {
        match self {
            Self::Live { base, .. } | Self::Probe { base, .. } => base,
        }
    }

    fn rows(self) -> &'a dyn View {
        match self {
            Self::Live { base, .. } => base,
            Self::Probe { rows, .. } => rows,
        }
    }

    fn heard(self) -> Option<&'a HeardRow> {
        match self {
            Self::Live { heard, .. } => heard,
            Self::Probe { .. } => None,
        }
    }
}

type ServedAtMap = BTreeMap<(RowKey, Id), Vec<usize>>;
type DocumentJudgements = BTreeMap<EntityId, Vec<(Reader, HeldFor, bool)>>;
type DocumentScan = (Vec<(Vec<u8>, Row)>, usize);
type DocumentScans = BTreeMap<Vec<u8>, DocumentScan>;

/// The read view of one body, including the revisions it has served.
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
    /// All entries naming the same row share one current-lineage check per snapshot.
    index_rows_now: RefCell<BTreeMap<RowKey, IndexRowNow>>,
    /// What [`NarrowedView::shown_and_proof`] last answered, until a row is served anew or the act sees its own inner
    /// commit: the call door asks it more than once of one act (`shown`, `sources`), each a read of every row served.
    shown_kept: RefCell<Option<(Vec<Shown>, bool)>>,
    /// For each entity whose document this act asked of Memory's door, whether the view gives it whole
    /// (`memory_door::ActMemory::document_given`): a find reads a note's version and its newest edit, each asking it.
    documents_given: RefCell<BTreeMap<EntityId, bool>>,
    /// All edits share one document decision per reader and holder. While
    /// counting, reread the tables so the saved sum tracks its dependencies.
    document_judgements: RefCell<DocumentJudgements>,
    /// Visibility for this body's ordinary reads of this snapshot. A sum must still
    /// read every table the judgement depends on, even for a previously seen key.
    row_judgements: RefCell<HashMap<RowKey, bool>>,
    /// Only between note_reads and the proof of a fresh count, on one immutable snapshot.
    counted_plain: RefCell<Option<Box<word_sources::PlainReadings>>>,
    /// The first scans on this snapshot. Serving a cached scan still records
    /// each row. Counts bypass the cache to record which tables they read.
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
    heard_rows: BTreeMap<RowKey, HeardRow>,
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
            && !self.view.core_memory_admits_in(
                RowRead::Probe {
                    base: self.base,
                    rows: self.base,
                },
                key,
                row,
            )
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
        Pending::scan(Some(self.staged), table, prefix).merge(self.base.scan(table, prefix))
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

/// Read the base under the act's deadline without serving the index entries themselves.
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
    pub fn with_heard_rows(mut self, heard_rows: BTreeMap<RowKey, HeardRow>) -> NarrowedView {
        self.row_judgements.get_mut().clear();
        self.heard_rows = heard_rows;
        self
    }

    /// A Tier B presence notice can relax the audience check only for proved
    /// Tier B rows. Every holder, proved Owner and explicit row term still applies.
    pub fn with_viewer_disclosure(mut self, disclosure: ViewerDisclosure) -> NarrowedView {
        self.row_judgements.get_mut().clear();
        self.viewer_disclosure = Some(Box::new(disclosure));
        self
    }

    /// Need ROOM-N3 (Design 12:33 + 14:01): true when this view would give `key` when `heard` is
    /// handed to a hearing entry's stretch. Does not record `key` as served.
    pub fn gives_heard(&self, key: &RowKey, heard: Option<&HeardRow>) -> bool {
        let Some(row) = self.base.borrow().get(key) else {
            return false;
        };
        self.gives_as(&self.body, key, &row, heard)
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

    fn is_own_pack_alone(&self) -> bool {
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
        let read = RowRead::Live {
            base: &self.base.borrow(),
            heard: None,
        };
        self.run_sight_admits_row_in(read, &self.body, key, row)
    }

    /// True when no run-sight filter is active or the active filter admits the archived row.
    pub(crate) fn run_sight_admits_archived(&self, key: &RowKey, row: &Row) -> bool {
        self.inputs.admits(key, row, None)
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
    /// (`memory_admits_in`), also to a reader from whom the erased row was withheld; it is handed with what it says of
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
        self.gives_as(&self.body, key, row, None)
    }

    fn heard_row_writer_with<'a>(
        &'a self,
        key: &RowKey,
        row: &Row,
        extra: Option<&'a HeardRow>,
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

    fn has_multiple_judging_holders(&self) -> bool {
        self.judges_writes.iter().filter(|&&j| j).count() > 1
    }

    fn gives_as(&self, body: &BodyOf, key: &RowKey, row: &Row, extra: Option<&HeardRow>) -> bool {
        let cache =
            extra.is_none() && std::ptr::eq(body, &self.body) && self.summing.borrow().is_none();
        if cache && let Some(&given) = self.row_judgements.borrow().get(key) {
            return given;
        }
        let heard = extra.filter(|_| matches!(body, BodyOf::Pack(_)));
        let read = RowRead::Live {
            base: &self.base.borrow(),
            heard,
        };
        let given = self.judge_row(read, body, key, row);
        if cache {
            self.row_judgements.borrow_mut().insert(key.clone(), given);
        }
        given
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
        self.sees_reading_in(&*self.base.borrow(), place, at, band)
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
        self.values_for_row_in(&*self.base.borrow(), key, row)
    }

    fn values_for_row_in(&self, view: &dyn View, key: &RowKey, row: &Row) -> Vec<ScopeValue> {
        self.readers
            .iter()
            .map(|reader| reader.value_for_row_in(view, key, row))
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

    fn document_admits(
        &self,
        read: RowRead<'_>,
        reader: &Reader,
        held: HeldFor,
        key: &RowKey,
    ) -> bool {
        let Some(entity) = core_memory::keys::entity_of_document_key(key) else {
            return false;
        };
        match read {
            RowRead::Live { base, .. } => {
                self.document_admits_over_scan(base, reader, held, entity)
            }
            RowRead::Probe { rows, .. } => self.document_admits_in_view(rows, reader, held, entity),
        }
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
                let held = self.core_held_for(at);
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
        read: RowRead<'_>,
        body: &BodyOf,
        key: &RowKey,
        row: &Row,
    ) -> bool {
        let staged_over = match read {
            RowRead::Live { .. } => None,
            RowRead::Probe { base, .. } => Some(base),
        };
        if !self.inputs.admits(key, row, staged_over) {
            return false;
        }
        self.run_sight.as_deref().is_none_or(|state| {
            let excluded = self.effective_case_exclusion(read.base());
            state.sight.admits_row(
                read.rows(),
                &self.tables,
                body,
                key,
                row,
                excluded.as_deref(),
            )
        })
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
        row.readers.is_none()
            || (!self.readers.is_empty()
                && self.readers.iter().all(|reader| {
                    let scope = reader.value_for_row_in(view, key, row);
                    core_memory::readers_field_admits(view, &scope, row)
                }))
    }

    /// Some core bodies judge writes against unfiltered tables. Even then,
    /// per-Grant exceptions still apply in core_narrowed_admits_in.
    fn core_memory_admits_in(&self, read: RowRead<'_>, key: &RowKey, row: &Row) -> bool {
        let t = &key.table;
        let check_memory = content(t)
            || *t == core_memory::shapes::TABLE_DOCUMENT
            || (t.is_under(&INDEX_PREFIX) && is_filtered_index_table(t));
        if !check_memory {
            return true;
        }
        !self.readers.is_empty()
            && self.readers.iter().enumerate().all(|(at, reader)| {
                let held = self.core_held_for(at);
                self.memory_admits_in(read, reader, held, key, row)
            })
    }

    fn core_narrowed_admits_in(&self, view: &dyn View, key: &RowKey, row: &Row) -> bool {
        let mut narrowed = self
            .readers
            .iter()
            .filter_map(|reader| match reader {
                Reader::Narrowed(n) => Some(n),
                _ => None,
            })
            .peekable();
        if narrowed.peek().is_none() {
            return true;
        }
        let t = &key.table;
        if *t == core_memory::shapes::TABLE_DOCUMENT {
            let Some(entity) = core_memory::keys::entity_of_document_row(key, row)
                .or_else(|| core_memory::keys::entity_of_document_key(key))
            else {
                return false;
            };
            return narrowed.all(|n| !n.narrowing_blocks_document_in(view, entity));
        }
        if core_memory::shapes::is_content_table(t) {
            return narrowed.all(|n| {
                if self.core_rows_seen_by_every_reader {
                    n.admits_content_row_in(view, key, row)
                } else {
                    !n.narrowing_blocks_content_row_in(view, key, row)
                }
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
            return narrowed.all(|n| {
                if self.core_rows_seen_by_every_reader {
                    n.admits_index_entry_in(view, &of)
                } else {
                    !n.narrowing_blocks_index_entry_in(view, &of)
                }
            });
        }
        if *t == core_replica::TABLE_THIN_INDEX || *t == core_scope::TABLE_RELEASE {
            let level = if *t == core_replica::TABLE_THIN_INDEX {
                level::PUBLIC
            } else {
                viewer_row_level(view, key, row)
            };
            return narrowed.all(|n| {
                if self.core_rows_seen_by_every_reader {
                    n.admits_place_at_in(Some(view), &row.place, row.stamp.when, level)
                } else {
                    !n.narrowing_blocks_place_at_in(view, &row.place, row.stamp.when, level)
                }
            });
        }
        if !t.is_under(&MEMORY)
            && let Some(kind) = self.tables.kinds.get(&row.kind)
            && (!kind.readers.is_undeclared()
                || self.tables.kinds.owner_of(&row.kind) != Some(&core_pack::CORE))
        {
            let rule =
                if kind.readers.is_undeclared() && core_memory::holders_of(view, key).is_some() {
                    ReaderRule::Holders
                } else {
                    kind.readers
                };
            return narrowed.all(|n| {
                if self.core_rows_seen_by_every_reader {
                    n.admits_plain_row_in(view, rule, key, row)
                } else {
                    !n.narrowing_blocks_plain_row_in(view, rule, key, row)
                }
            });
        }
        true
    }

    fn core_held_for(&self, at: usize) -> HeldFor {
        if at > 0 && self.is_pack(at) && !self.is_pack(0) {
            HeldFor::Caller
        } else {
            HeldFor::Itself
        }
    }

    /// A pack on a person's call retains the caller's identity. Only a job
    /// reading its own kind, with no other reader, may act for the holder.
    pub(super) fn own_kind_held_for(&self, at: usize) -> HeldFor {
        if self.is_pack(at) && self.is_own_pack_alone() {
            HeldFor::OwnJob
        } else {
            self.core_held_for(at)
        }
    }

    fn held_for_in(
        &self,
        view: &dyn View,
        at: usize,
        pack: &Name,
        key: &RowKey,
        row: &Row,
    ) -> HeldFor {
        let against = self.own_kind_held_for(at);
        if against != HeldFor::OwnJob {
            return against;
        }
        // A posting belongs to the pack of its target, not the index table.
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
        if kind.is_some_and(|kind| self.tables.kinds.owner_of(&kind) == Some(pack)) {
            HeldFor::OwnJob
        } else {
            HeldFor::Itself
        }
    }

    fn field_admits_in(&self, read: RowRead<'_>, pack: &Name, key: &RowKey, row: &Row) -> bool {
        let view = read.rows();
        row.readers.is_none() || {
            let values = self.values_for_row_in(view, key, row);
            if values.is_empty() {
                return false;
            }
            if let Some(writer) = self.heard_row_writer_with(key, row, read.heard()) {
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

    // TRIAL[gate-j7c-1]: a count is withheld from a writer who sees its partition only through a window (Memory's rule), so that writer's upkeep expects it absent and every later put in the partition is refused `gate.stale`, which also tells him a hidden count exists; who keeps a shared count for such a writer is open.
    // TRIAL[gate-g3-29]: Memory's moves, run by a pack's body over this view, cannot see the erase mark of a row the caller may not see (ME-4: an erased id never comes back); the commit must check a body's Memory batch against the whole view.
    fn memory_admits_in(
        &self,
        read: RowRead<'_>,
        reader: &Reader,
        held: HeldFor,
        key: &RowKey,
        row: &Row,
    ) -> bool {
        let view = read.rows();
        let t = &key.table;
        if content(t) {
            let scope = reader.value_for_row_in(view, key, row);
            if let Some(writer) = self.heard_row_writer_with(key, row, read.heard()) {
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
            return self.document_admits(read, reader, held, key);
        }
        if side_table(t) {
            let Some(about) = core_memory::keys::row_of_side_key(key) else {
                return false;
            };
            if !core_memory::shapes::is_content_table(&about.table) {
                return false;
            }
            return match view.get(&about) {
                Some(about_row) => self.memory_admits_in(read, reader, held, &about, &about_row),
                None => {
                    *t == core_memory::shapes::TABLE_MARK
                        && about.table == core_memory::shapes::TABLE_DOCUMENT
                        // A purged edit leaves a mark. The reader gets the mark
                        // only with the whole document, sanitized by handed().
                        && self.document_admits(read, reader, held, &about)
                }
            };
        }
        if t.is_under(&INDEX_PREFIX) && INDEX_TABLES.contains(t) {
            let Some(of) = core_memory::index::entry_of(key, row) else {
                return false;
            };
            // Memory's time order includes held and sealed entities. Edits need
            // their order entries wherever the underlying row is visible.
            if *t == core_memory::index::TABLE_ORDER || *t == core_memory::index::TABLE_ORDER_ROW {
                return view.get(&of.row).is_some_and(|about_row| {
                    self.memory_admits_in(read, reader, held, &of.row, &about_row)
                });
            }
            let now = self.index_row_now(read, &of.row);
            if !now.reads_now {
                return false;
            }
            let value = reader.value_for_index_entry_in(view, &of);
            let roster_ok = !now.names_kept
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

    fn gives_in(&self, rows: &dyn View, base: &Snapshot, key: &RowKey, row: &Row) -> bool {
        self.judge_row(RowRead::Probe { base, rows }, &self.body, key, row)
    }

    fn judge_row(&self, read: RowRead<'_>, body: &BodyOf, key: &RowKey, row: &Row) -> bool {
        // Only the Memory door may disclose a document version after admitting the document.
        if key.table == core_memory::index::TABLE_DOC_HEAD
            || !self.run_sight_admits_row_in(read, body, key, row)
        {
            return false;
        }
        let view = read.rows();
        let BodyOf::Pack(pack) = body else {
            return (!self.core_rows_seen_by_every_reader
                || (self.core_field_admits_in(view, key, row)
                    && self.sees_reading_in(
                        view,
                        &row.place,
                        row.stamp.when,
                        level_of(view, key, row),
                    )
                    && self.core_memory_admits_in(read, key, row)))
                && self.core_narrowed_admits_in(view, key, row);
        };

        // A helper may borrow a pack's reader rules but never its own-job exception.
        let own = self.own_pack_or(pack);
        if !self.field_admits_in(read, own, key, row) {
            return false;
        }
        if key.table.is_under(&MEMORY) {
            let tier_b = self.viewer_tier_b_disclosure_in(read.base(), key, row);
            return !self.readers.is_empty()
                && self.readers.iter().enumerate().all(|(at, reader)| {
                    if tier_b.is_some_and(|vd| !vd.judges_tier_b(at, reader)) {
                        return true;
                    }
                    let held = self.held_for_in(view, at, own, key, row);
                    self.memory_admits_in(read, reader, held, key, row)
                });
        }

        let Some(owner) = self.tables.kinds.owner_of(&row.kind) else {
            return false;
        };
        if !key.table.is_under(owner) {
            return false;
        }
        let Some(kind) = self.tables.kinds.get(&row.kind) else {
            return false;
        };
        if owner != pack {
            return matches!(
                kind.readers,
                ReaderRule::AnyoneInThePlace | ReaderRule::ReadersOfSources
            ) && self
                .tables
                .hears
                .get(pack)
                .is_some_and(|heard| heard.contains(&row.kind))
                && self.plain_row_admits_in(read, None, kind, key, row);
        }
        if !kind.readers.is_undeclared() {
            return self.plain_row_admits_in(read, Some(own), kind, key, row);
        }
        self.undeclared_row_admits(read, kind, key, row)
    }

    /// A pack's private table has no declared reader rule. A seal, holder list
    /// or kept source still imposes a floor, even for the pack's own job.
    fn undeclared_row_admits(
        &self,
        read: RowRead<'_>,
        kind: &KindDecl,
        key: &RowKey,
        row: &Row,
    ) -> bool {
        let view = read.rows();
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
        let rule = if core_memory::holders_of(view, key).is_some() {
            ReaderRule::Holders
        } else if matches!(&lineage, core_memory::Held::Lineage(lin) if lin.sealed.is_some())
            || core_memory::kept_readers::names_kept(key, &lineage)
        {
            ReaderRule::AnyoneInThePlace
        } else {
            return true;
        };
        let declared =
            KindDecl::new(kind.name.clone(), kind.table.clone(), kind.shape).read_by(rule);
        self.plain_row_admits_in(read, None, &declared, key, row)
    }

    fn plain_row_admits_in(
        &self,
        read: RowRead<'_>,
        own: Option<&Name>,
        kind: &KindDecl,
        key: &RowKey,
        row: &Row,
    ) -> bool {
        let view = read.rows();
        let values: Vec<_> = self
            .readers
            .iter()
            .map(|reader| reader.value_for_plain_row_in(view, kind.readers, key, row))
            .collect();
        if let Some(vd) = self.viewer_tier_b_disclosure_in(read.base(), key, row) {
            let (refs, packs): (Vec<_>, Vec<_>) = self
                .readers
                .iter()
                .zip(&values)
                .enumerate()
                .filter(|(at, (reader, _))| vd.judges_tier_b(*at, reader))
                .map(|(at, (_, value))| (value, self.is_pack(at)))
                .unzip();
            return core_memory::plain_row_shown_to_with_packs(view, kind, key, row, &refs, &packs);
        }
        if let Some(pack) = own
            && self.is_own_pack_alone()
            && self.held_for_in(view, 0, pack, key, row) == HeldFor::OwnJob
        {
            return !values.is_empty()
                && values.iter().all(|value| {
                    core_memory::plain_row_shown_to_acting_for_its_holder(
                        view, kind, key, row, value,
                    )
                });
        }
        let refs: Vec<_> = values.iter().collect();
        let Some(reading) =
            core_memory::lineage::admitted_plain_row(view, kind, key, row, &refs, &self.packs)
        else {
            return false;
        };
        if matches!(read, RowRead::Live { .. })
            && let Some(readings) = self.counted_plain.borrow_mut().as_mut()
            && !core_memory::shapes::is_content_table(&key.table)
            && core_memory::keys::row_of_side_key(key).is_none()
            && !key.table.is_under(&INDEX_PREFIX)
        {
            readings.insert(key.clone(), reading);
        }
        true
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
        if !self.run_sight_admits_row_in(
            RowRead::Probe {
                base: raw_base,
                rows: view,
            },
            &self.body,
            key,
            row,
        ) {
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
        Some(match self.run_sight.as_deref() {
            Some(state) => state.sight.narrow_scope_for_row(view, key, row, combined),
            None => combined,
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
        let mut pending = Pending::scan(staged, table, prefix);
        let cache = RefCell::new(HashMap::new());
        let mut on_row = |_, row: Row| each(row);
        if self.ends.borrow().is_none() {
            let merged = pending.merge(self.base.borrow().scan(table, prefix));
            self.emit_probe_batch(staged, table, merged, &cache, &mut on_row);
            return true;
        }
        let whole = self.scan_pages_in_time(table, prefix, |rows| {
            self.emit_probe_batch(staged, table, pending.page(rows), &cache, &mut on_row);
        });
        if !whole {
            return false;
        }
        let remaining: Vec<_> = pending.remaining().collect();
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
        let merged =
            Pending::scan(staged, table, prefix).merge(self.base.borrow().scan(table, prefix));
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
        let mut pending = Pending::range(staged, table, from, to);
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
            let batch = pending.page(rows);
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
            let remaining = pending.remaining().collect();
            let mut on_row = |k: Vec<u8>, row: Row| {
                if out.len() < limit {
                    out.push((k, row));
                }
            };
            self.emit_probe_batch(staged, table, remaining, &cache, &mut on_row);
        }
        out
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
    fn index_row_now(&self, read: RowRead<'_>, row: &RowKey) -> IndexRowNow {
        let live = matches!(read, RowRead::Live { .. });
        if live
            && self.summing.borrow().is_none()
            && let Some(now) = self.index_rows_now.borrow().get(row)
        {
            return *now;
        }
        let now = {
            let base = read.rows();
            let lineage = core_memory::lineage_held(base, row);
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
        if live {
            self.index_rows_now.borrow_mut().insert(row.clone(), now);
        }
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
                let held = self.held_for_in(&*base, at, pack, &key, row);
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
fn level_of(base: &dyn View, key: &RowKey, row: &Row) -> u8 {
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
mod tests;
