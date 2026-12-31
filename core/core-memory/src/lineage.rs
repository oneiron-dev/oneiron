//! Lineage: a derived row names its sources, and from that alone follow who may read it and what an
//! erase, a redaction and a retention drop must reach (DESIGN.md 3.5; step 2, seams 7 and 8, R5;
//! ARCH-0099 and ARCH-0100).
//!
//! A derived row's [`Lineage`] is written once, in the write that gives the row its words, and it
//! only grows (ARCH-0099 C2). It holds every source the row's words came from, its direct sources
//! and theirs, each as the writer read it: where it sat, when it was written, its level. So the
//! read needs no walk and no other notion: a reader is admitted only where the row itself and
//! every source admit it, by the reader's [`ScopeValue`] alone (step 2, 4.1: "the one value it is
//! handed is the reader's scope value").

use crate::life::ApprovalState;
use crate::marks::{Mark, mark_of};
use crate::shapes::{
    ClaimBody, EdgeBody, KIND_LINEAGE, TABLE_CLAIM, TABLE_DOCUMENT, TABLE_EDGE, TABLE_LINEAGE,
    is_content_table, is_taken_by_key, key_bytes, key_from_bytes, level_of,
};
use crate::stored::Body;
use crate::words;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal, Register};
use core_rows::scope::{Moment, Place, level};
use core_rows::store::{
    BlobHash, Draft, KEY_PART, KindDecl, Row, RowKey, View, key_in_parts, subject_of_key,
};
use core_scope::ScopeValue;
use core_scope::audience::Shown;
use core_scope::reader::{Asked, PlainRow, Sources, plain_row_readable, readable};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// One source of a derived row, as it was read at the write.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SourceMark {
    /// The source was read: where it sat, when it was written (the recording clock), its level.
    Seen {
        place: Place,
        written: Moment,
        level: u8,
    },
    /// The source could not be read at the write: not on this machine, withheld from the writer,
    /// or deleted. It admits no one until the missing source is proved in the
    /// reader's view. Conflicting readings still require a new write.
    Unknown,
}

/// Why a derived row is sealed. Ordered from the weakest cause to the strongest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SealCause {
    SourceRedacted,
    SourceDropped,
    SourceErased,
}

/// What a derived row came from. Kept beside the row, under the row's key, in [`TABLE_LINEAGE`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Lineage {
    /// The rows it was written from (its direct sources).
    pub written_from: BTreeSet<RowKey>,
    /// Every source its words came from, each as it was read. Only grows.
    pub sources: BTreeMap<RowKey, SourceMark>,
    /// Set when a source was erased, redacted or dropped: nobody reads the row, the Owner included.
    pub sealed: Option<SealCause>,
    /// For each source whose reading is [`SourceMark::Unknown`] now: the highest level a known reading of it had on
    /// this row. The row's words may still hold what was read at that level, so a later known reading opens the row
    /// no lower ("a floor only grows"). No entry: the source was never read in a known state. Empty on most rows,
    /// and then not written: a lineage row with no unknown reading keeps the bytes it had before this field.
    #[serde(
        default,
        skip_serializing_if = "BTreeMap::is_empty",
        deserialize_with = "levels_if_kept"
    )]
    pub kept_levels: BTreeMap<RowKey, u8>,
}

/// The reader of the last field of a lineage: the kept levels where they were written, else none.
// TRIAL[seam-T16]: a body of Memory is positional, so a lineage with no kept level ENDS where the field would begin; this reads that end as "none kept" (as `crate::marks` reads a mark's kind). When Memory's bodies are stored forms with names, `default` alone does it and this function goes.
fn levels_if_kept<'de, D: serde::Deserializer<'de>>(
    reader: D,
) -> Result<BTreeMap<RowKey, u8>, D::Error> {
    Ok(BTreeMap::<RowKey, u8>::deserialize(reader).unwrap_or_default())
}

impl Lineage {
    /// The highest level a known reading of `key` had on this lineage: the reading's own while it is known, else the
    /// level kept beside the unknown reading. `None`: this lineage never read the source in a known state.
    pub(crate) fn level_read(&self, key: &RowKey) -> Option<u8> {
        match self.sources.get(key)? {
            SourceMark::Seen { level, .. } => {
                Some((*level).max(self.kept_levels.get(key).copied().unwrap_or(0)))
            }
            SourceMark::Unknown => self.kept_levels.get(key).copied(),
        }
    }
    /// Sets the reading of `key`, never below `floor`: a known reading stands at the higher of its own level and
    /// the floor, an unknown one keeps the floor beside it ([`Lineage::kept_levels`]).
    fn set(&mut self, key: RowKey, mark: SourceMark, floor: Option<u8>) {
        let (mark, kept) = match mark {
            SourceMark::Seen {
                place,
                written,
                level,
            } => (
                SourceMark::Seen {
                    place,
                    written,
                    level: floor.map_or(level, |floor| level.max(floor)),
                },
                None,
            ),
            SourceMark::Unknown => (mark, floor),
        };
        match kept {
            Some(level) => self.kept_levels.insert(key.clone(), level),
            None => self.kept_levels.remove(&key),
        };
        self.sources.insert(key, mark);
    }
    /// Adds one reading of a source made in THIS write; `kept` is the level kept beside it where it comes, unknown,
    /// from a source's own lineage. Two readings of one source in ONE write that differ in its place or its moment
    /// (the source as it stands, and another source whose words came from it as it stood): one reading cannot stand
    /// for both, and the row admits no one through it. The higher of their levels is kept beside the unknown
    /// reading. Two readings at ONE place and ONE moment are one state of the source, whatever their levels (a row
    /// made of it keeps the band it once read it at as its floor): the reading stands, at the higher level.
    fn add(&mut self, key: RowKey, mark: SourceMark, kept: Option<u8>) {
        let level = match mark {
            SourceMark::Seen { level, .. } => Some(level),
            SourceMark::Unknown => kept,
        };
        let floor = self.level_read(&key).max(level);
        let one_state = |held: &SourceMark| match (held, &mark) {
            (
                SourceMark::Seen {
                    place: held_at,
                    written: held_when,
                    ..
                },
                SourceMark::Seen { place, written, .. },
            ) => held_at == place && held_when == written,
            _ => *held == mark,
        };
        let mark = if self.sources.get(&key).is_some_and(|held| !one_state(held)) {
            SourceMark::Unknown
        } else {
            mark
        };
        self.set(key, mark, floor);
    }
    pub(crate) fn seal(&mut self, cause: SealCause) {
        self.sealed = self.sealed.max(Some(cause));
    }
    /// The marks of every source, each once, in order: what an index entry of the row carries so
    /// that the index narrows by the same rule as the read ([`reader_admits`]).
    pub fn marks(&self) -> Vec<SourceMark> {
        canonical_marks(self.sources.values().copied())
    }
    /// Whether this lineage holds the reading of `key` exactly as `other` does: the same mark and the same level
    /// kept beside it (both absent counts as the same).
    pub(crate) fn reads_as(&self, other: &Lineage, key: &RowKey) -> bool {
        self.sources.get(key) == other.sources.get(key)
            && self.kept_levels.get(key) == other.kept_levels.get(key)
    }
    /// Whether this write read `key` again, by its key, at a band no lower than `older` holds it: its place and
    /// moment may be later (the source saved again since). [`Lineage::join_named`] then keeps this write's own
    /// reading of it, with no byte of `older`'s. Need HEALTH-PUT-AGAIN.
    pub(crate) fn reads_again(&self, older: &Lineage, key: &RowKey) -> bool {
        self.sources.contains_key(key) && self.level_read(key) >= older.level_read(key)
    }
    /// Whether `older`, left as it stands, already says all this lineage would: every direct source of this one is
    /// one of `older`'s, every reading is `older`'s own, and this one is not sealed. Need HEALTH-PUT-AGAIN.
    pub(crate) fn adds_nothing_to(&self, older: &Lineage) -> bool {
        self.sealed.is_none()
            && self.written_from.is_subset(&older.written_from)
            && self.sources.keys().all(|key| self.reads_as(older, key))
    }
    /// Joins the lineage the row carried BEFORE this write of it (`self` is the later write's): it only grows, so
    /// every source the row ever named stays on it, and a seal stays. A source the later write read again keeps the
    /// LATER reading's place and moment: that write gives the row its words whole, so they came from the source as
    /// it read it (a note saved again or moved, then its summary written again). Its band only grows: the reading
    /// stands at the highest level ANY write of the row read the source at, also across an unknown reading, whose
    /// level is kept beside it. So a row closed by an unknown reading opens again, at its own key, when a later write
    /// reads that source in one known state, and never to a reader an older reading refused by its band. A source
    /// the later write could not read in one known state is unknown, and one it did not read stays as it was.
    /// Public for Replica, which meets two writes of one row made on two machines: it says which write is the later
    /// one (`self`) by its own merge rule, and of a source both read the LATER write's place and moment stand.
    pub fn join(&mut self, older: Lineage) {
        for (key, was) in &older.sources {
            let floor = older.level_read(key).max(self.level_read(key));
            let now = self.sources.get(key).copied().unwrap_or(*was);
            self.set(key.clone(), now, floor);
        }
        self.written_from.extend(older.written_from);
        if let Some(c) = older.sealed {
            self.seal(c);
        }
    }
    /// Need CHID-N8, for a put again of a plain row: [`Lineage::join`] of the older lineage CUT to the sources this
    /// write still names (directly or through a source). Their bands only grow, as a join keeps them; a source only
    /// the older write named is no source of the row any more, and the row's direct sources are this write's.
    pub(crate) fn join_named(&mut self, mut older: Lineage) {
        older
            .sources
            .retain(|key, _| self.sources.contains_key(key));
        older
            .kept_levels
            .retain(|key, _| self.sources.contains_key(key));
        older.written_from.clear();
        self.join(older);
    }
    /// Grows this lineage by `other`, with THIS lineage's readings kept: every source and direct source `other`
    /// names is added, a source both name stays as this lineage read it, and the stronger seal stands. For a caller
    /// that believes its own readings over the other's (Replica: the sources held here, grown by what a lineage that
    /// is not believed carried). It takes no source and no seal off either, and judges no reader; where the two
    /// are two writes of one row, [`Lineage::join`] is the rule, not this.
    pub fn grown_by(mut self, other: Lineage) -> Lineage {
        self.written_from.extend(other.written_from);
        for (key, read) in other.sources {
            if !self.sources.contains_key(&key) {
                let kept = other.kept_levels.get(&key).copied();
                self.set(key, read, kept);
            }
        }
        self.sealed = self.sealed.max(other.sealed);
        self
    }
}

/// The key of a row's lineage.
pub fn lineage_key(row: &RowKey) -> RowKey {
    RowKey::new(TABLE_LINEAGE, key_bytes(row))
}

/// A row's lineage as a read finds it. "No lineage" and "a lineage that cannot be read" are two
/// answers: the first is ground truth, the second is a row whose sources nobody can prove.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Held {
    /// Ground truth: the row names no source.
    Ground,
    Lineage(Lineage),
    /// A lineage row is there and does not read: the row's sources are unproved.
    Unreadable,
}

/// The lineage of a row, for a judgement of who may read it.
pub fn lineage_held(view: &dyn View, row: &RowKey) -> Held {
    let mut held = stored_lineage(view, row);
    if let Held::Lineage(lineage) = &mut held
        && lineage.sealed.is_none()
        && lineage.sources.values().any(|m| *m == SourceMark::Unknown)
    {
        resolve_waiting(view, row, lineage);
    }
    held
}

fn stored_lineage(view: &dyn View, row: &RowKey) -> Held {
    match view.get(&lineage_key(row)) {
        None => Held::Ground,
        Some(stored) => crate::word_band::decode_lineage(&stored.body)
            .map_or(Held::Unreadable, |(lineage, _)| Held::Lineage(lineage)),
    }
}

/// Prove late sources at this snapshot, including their own sources, without
/// depending on key sort order. Do not recurse through an arriving graph: a
/// cycle must leave an unknown reading. A genuinely pre-existing kept level
/// means there was a prior reading (possibly two incompatible states), not just
/// a missing row; only a rewrite can settle that case.
fn resolve_waiting(view: &dyn View, row: &RowKey, lineage: &mut Lineage) {
    let initially_kept: BTreeSet<RowKey> = lineage.kept_levels.keys().cloned().collect();
    let mut waiting: Vec<RowKey> = lineage
        .sources
        .iter()
        .filter_map(|(key, mark)| {
            (*mark == SourceMark::Unknown && !initially_kept.contains(key)).then(|| key.clone())
        })
        .collect();
    let mut tried = BTreeSet::from([row.clone()]);
    let mut arrived: BTreeMap<RowKey, (SourceMark, Option<Lineage>)> = BTreeMap::new();
    while let Some(key) = waiting.pop() {
        if !tried.insert(key.clone()) || initially_kept.contains(&key) {
            continue;
        }
        let Some(mark) = arrived_source(view, &key) else {
            continue;
        };
        let own = match stored_lineage(view, &key) {
            Held::Unreadable => continue,
            Held::Ground => None,
            Held::Lineage(own) => {
                if own.sealed.is_some()
                    || own.sources.contains_key(row)
                    || own.sources.contains_key(&key)
                {
                    continue;
                }
                for (source, reading) in &own.sources {
                    if *reading == SourceMark::Unknown
                        && !own.kept_levels.contains_key(source)
                        && !initially_kept.contains(source)
                    {
                        waiting.push(source.clone());
                    }
                }
                Some(own)
            }
        };
        arrived.insert(key, (mark, own));
    }
    if arrived.is_empty() {
        return;
    }
    let acyclic = acyclic_arrived(&arrived);
    if acyclic.is_empty() {
        return;
    }
    // Remove only unblocked Unknown placeholders that arrived cleanly and acyclically;
    // unresolved keys and pre-existing kept_levels conflicts stay Unknown so no peer reading
    // can falsely rescue them.
    for key in &acyclic {
        if lineage.sources.get(key) == Some(&SourceMark::Unknown) && !initially_kept.contains(key) {
            lineage.sources.remove(key);
        }
    }
    for key in &acyclic {
        let Some((mark, own)) = arrived.remove(key) else {
            continue;
        };
        lineage.add(key.clone(), mark, None);
        if let Some(own) = own {
            for (source, reading) in own.sources {
                let kept = own.kept_levels.get(&source).copied();
                if reading == SourceMark::Unknown && kept.is_none() && acyclic.contains(&source) {
                    continue;
                }
                lineage.add(source, reading, kept);
            }
        }
    }
}

/// Keep only arrived keys whose dependency subgraph inside `arrived` is acyclic,
/// so multi-node cycles (e.g. A <-> B) fail closed as Unknown.
fn acyclic_arrived(arrived: &BTreeMap<RowKey, (SourceMark, Option<Lineage>)>) -> BTreeSet<RowKey> {
    let mut deps_left: BTreeMap<RowKey, usize> = BTreeMap::new();
    let mut dependents: BTreeMap<RowKey, Vec<RowKey>> = BTreeMap::new();
    for (key, (_, own)) in arrived {
        let mut count = 0usize;
        for src in own.iter().flat_map(|own| own.sources.keys()) {
            if arrived.contains_key(src) {
                count += 1;
                dependents.entry(src.clone()).or_default().push(key.clone());
            }
        }
        deps_left.insert(key.clone(), count);
    }
    let mut ready: Vec<RowKey> = deps_left
        .iter()
        .filter_map(|(k, &c)| (c == 0).then(|| k.clone()))
        .collect();
    let mut acyclic: BTreeSet<RowKey> = BTreeSet::new();
    while let Some(key) = ready.pop() {
        if !acyclic.insert(key.clone()) {
            continue;
        }
        for parent in dependents.get(&key).into_iter().flatten() {
            let count = deps_left.get_mut(parent).expect("parent in deps_left");
            *count -= 1;
            if *count == 0 {
                ready.push(parent.clone());
            }
        }
    }
    acyclic
}

fn arrived_source(view: &dyn View, key: &RowKey) -> Option<SourceMark> {
    use crate::word_band::{MarkState, mark_state, strict_content_level};
    if !is_content_table(&key.table) || mark_state(view, key) != MarkState::None {
        return None;
    }
    let row = view.get(key)?;
    if crate::is_archived(view, key) || row.readers.is_some() {
        return None;
    }
    if key.table == TABLE_CLAIM && row.body::<ClaimBody>()?.approval != ApprovalState::Approved {
        return None;
    }
    Some(SourceMark::Seen {
        place: row.place,
        written: row.stamp.when,
        level: strict_content_level(view, key, &row)?,
    })
}

/// The lineage of a row where it reads; `None` for ground truth AND for a lineage that cannot be
/// read. A judgement of a reader calls [`lineage_held`], which tells the two apart.
pub fn lineage_of(view: &dyn View, row: &RowKey) -> Option<Lineage> {
    match lineage_held(view, row) {
        Held::Lineage(lineage) => Some(lineage),
        Held::Ground | Held::Unreadable => None,
    }
}

/// The lineage a later write or an index entry of the row is made from: the row's own, the empty
/// one of ground truth, and for a lineage that cannot be read one unknown source, so that nothing
/// made from it (an index entry, a joined lineage) admits anyone.
pub(crate) fn lineage_carried(view: &dyn View, row: &RowKey) -> Lineage {
    match lineage_held(view, row) {
        Held::Lineage(lineage) => lineage,
        Held::Ground => Lineage::default(),
        Held::Unreadable => Lineage {
            sources: BTreeMap::from([(row.clone(), SourceMark::Unknown)]),
            ..Lineage::default()
        },
    }
}

pub fn lineage_draft(row: &RowKey, place: Place, lineage: &Lineage) -> Draft {
    crate::stored::draft(lineage_key(row), KIND_LINEAGE, place, lineage)
}

/// The lineage of a row about to be written from `written_from`, read through the writer's view.
///
/// A source erased here seals the new row (ME-7); one redacted or dropped by retention seals it too
/// (table 1.5, last row; ME-13). A source the view does not hold is `Unknown` and admits no one. A
/// proposed or rejected claim is not built on.
pub fn lineage_for(view: &dyn View, written_from: &[RowKey]) -> Result<Lineage, Refusal> {
    lineage_read(view, written_from, &BTreeSet::new())
}

/// [`lineage_for`] where some sources are rows of a plain table (`plain`; `crate::source_in_batch` says which it
/// takes). Such a row carries no band of its own: it is read at the band every plain row is judged at
/// (`level::UNSTAMPED`), with its place, its moment and the sources of its own lineage beside it.
pub(crate) fn lineage_read(
    view: &dyn View,
    written_from: &[RowKey],
    plain: &BTreeSet<RowKey>,
) -> Result<Lineage, Refusal> {
    let bands: BTreeMap<RowKey, Option<u8>> = plain
        .iter()
        .map(|key| {
            let band = view.get(key).and_then(|row| {
                crate::word_band::plain_band_level(crate::word_band::plain_band_of(view, key, &row))
            });
            (key.clone(), band)
        })
        .collect();
    lineage_read_with_bands(view, written_from, &bands)
}

pub(crate) fn lineage_read_with_bands(
    view: &dyn View,
    written_from: &[RowKey],
    plain: &BTreeMap<RowKey, Option<u8>>,
) -> Result<Lineage, Refusal> {
    read_sources(view, written_from, plain, false)
}

/// A conflict names the alternatives under review, not evidence for a new belief.
pub(crate) fn conflict_members(view: &dyn View, members: &[RowKey]) -> Result<Lineage, Refusal> {
    read_sources(view, members, &BTreeMap::new(), true)
}

fn read_sources(
    view: &dyn View,
    written_from: &[RowKey],
    plain: &BTreeMap<RowKey, Option<u8>>,
    conflict: bool,
) -> Result<Lineage, Refusal> {
    let mut out = Lineage::default();
    for key in written_from {
        if !is_content_table(&key.table) && !plain.contains_key(key) {
            return Err(Refusal::new(
                words::SOURCE_NOT_MEMORY,
                format!("a source in {} is not a row of Memory", key.table),
            ));
        }
        out.written_from.insert(key.clone());
        match mark_of(view, key) {
            Some(Mark::Erased { .. }) => {
                out.seal(SealCause::SourceErased);
                out.add(key.clone(), SourceMark::Unknown, None);
                continue;
            }
            Some(Mark::Deleted { by_retention, .. }) => {
                if by_retention {
                    out.seal(SealCause::SourceDropped);
                }
                out.add(key.clone(), SourceMark::Unknown, None);
                continue;
            }
            Some(Mark::Redacted { .. }) => out.seal(SealCause::SourceRedacted),
            None => {}
        }
        let Some(row) = view.get(key) else {
            out.add(key.clone(), SourceMark::Unknown, None);
            continue;
        };
        if key.table == TABLE_CLAIM {
            let allowed = row.body::<ClaimBody>().is_some_and(|c| {
                c.approval == ApprovalState::Approved
                    || (conflict && c.approval == ApprovalState::Proposed)
            });
            if !allowed {
                return Err(Refusal::new(
                    words::SOURCE_NOT_APPROVED,
                    "a proposed or rejected claim is not built on",
                ));
            }
        }
        let band = match plain.get(key) {
            Some(band) => *band,
            None => level_of(view, key, &row),
        };
        let mark = match band {
            Some(level) => SourceMark::Seen {
                place: row.place,
                written: row.stamp.when,
                level,
            },
            None => SourceMark::Unknown,
        };
        out.add(key.clone(), mark, None);
        // What the source carries: its own sources and its seal; a source whose own lineage does
        // not read carries one unknown source, so what is built on it is unproved too.
        let theirs = lineage_carried(view, key);
        for (k, m) in theirs.sources {
            let kept = theirs.kept_levels.get(&k).copied();
            out.add(k, m, kept);
        }
        if let Some(c) = theirs.sealed {
            out.seal(c);
        }
    }
    Ok(out)
}

/// Marks sorted and each kept once: two rows with the same marks carry the same list.
pub(crate) fn canonical_marks(marks: impl IntoIterator<Item = SourceMark>) -> Vec<SourceMark> {
    let set: BTreeSet<SourceMark> = marks.into_iter().collect();
    set.into_iter().collect()
}

/// Scope's `Shown` names a row by an id that the reader rule never compares, and the marks
/// Memory keeps of a source hold none: every `Shown` made here carries this one.
pub(crate) static UNNAMED: std::sync::LazyLock<Id> =
    std::sync::LazyLock::new(|| Id::of(crate::index::PURPOSE_SOURCES, &[]));

pub(crate) fn shown(place: Place, written: Moment, level: u8) -> Shown {
    Shown {
        row: *UNNAMED,
        place,
        written,
        level,
    }
}

/// The marks of a row's sources as Scope's reader rule takes them. One unknown source and the
/// sources are unproved: a failed proof is no band, and no reader passes it, the Owner included.
pub(crate) fn proved<'a>(marks: impl IntoIterator<Item = &'a SourceMark>) -> Sources {
    let sources: Option<Vec<Shown>> = marks
        .into_iter()
        .map(|m| match m {
            SourceMark::Seen {
                place,
                written,
                level,
            } => Some(shown(*place, *written, *level)),
            SourceMark::Unknown => None,
        })
        .collect();
    // TRIAL[join-addressed-sources]: a source mark of Memory carries no address yet, so every proved source is handed
    // on as addressed to nobody; Scope checks an addressed source once the mark carries whom it is addressed to.
    sources.map_or(Sources::Unproved, Sources::unaddressed)
}

/// THE question Memory asks of who may read: one row and its sources, put to Scope's reader rule
/// (`core_scope::reader::readable`, the one place the rule lives). The scoped read ([`admits`])
/// and every index entry (`index::IndexedRow::admitted`) call this, so the two narrow by one rule.
pub(crate) fn reader_admits(
    scope: &ScopeValue,
    place: Place,
    written: Moment,
    level: u8,
    sources: Sources,
) -> bool {
    !readable(
        scope,
        [Asked {
            row: shown(place, written, level),
            sources,
            body: (),
        }],
    )
    .is_empty()
}

/// The rule of seam 7: a row is shown to a reader only where the row itself and every source of
/// its lineage admit the reader. A sealed row is handed in at the sealed band, which the Owner's
/// scope alone reaches ("a sealed row is sealed from everyone else, and the Owner opens it"); a
/// lineage that cannot be read is unproved, and admits no one.
// CHOICE[C11]: what a derived row's band and sources are is Memory's alone; the rule that judges them is Scope's `readable`, asked here and nowhere else in Memory.
pub fn admits(scope: &ScopeValue, row: &Row, level: u8, lineage: &Held) -> bool {
    let (level, sources) = band_and_sources(level, lineage);
    reader_admits(scope, row.place, row.stamp.when, level, sources)
}

/// [`admits`] for ONE reader's own value (never a value met into one), and besides it the one reader who opens a row
/// stamped at the sealed band without being an Owner: the person who wrote it. Whether a row is its reader's own is
/// read from the row's stamp, which the Gate writes; the rule is Scope's
/// (`core_scope::reader::sealed_row_opened_by_its_writer`). A row sealed by its LINEAGE is not such a row.
pub(crate) fn admits_one_reader(own: &ScopeValue, row: &Row, level: u8, lineage: &Held) -> bool {
    let sealed_by_lineage = matches!(lineage, Held::Lineage(lineage) if lineage.sealed.is_some());
    let asked = || Asked {
        row: shown(row.place, row.stamp.when, level),
        sources: band_and_sources(level, lineage).1,
        body: (),
    };
    admits(own, row, level, lineage)
        || (!sealed_by_lineage
            && core_scope::reader::sealed_row_opened_by_its_writer(own, row.stamp.who, &asked()))
}

/// The band a row is judged at and the sources of its words, as Scope's reader rules take them
/// ([`admits`] for Memory's own rows; `core_scope::reader::plain_row_readable` for a row of a
/// plain table, which the Gate hands `level::UNSTAMPED`). A sealed lineage answers the sealed band.
pub fn band_and_sources(level: u8, lineage: &Held) -> (u8, Sources) {
    match lineage {
        Held::Ground => (level, Sources::Proved(Vec::new())),
        Held::Lineage(l) => match l.sealed {
            None => (level, proved(l.sources.values())),
            // Sealed by a redaction: the source is still there, and the Owner opens the row.
            Some(SealCause::SourceRedacted) => (level::SEALED, proved(l.sources.values())),
            // Sealed because a source was erased or dropped by retention: the source is gone, so what the row
            // says of it is proved by nothing, whatever marks the lineage carried when it arrived.
            Some(SealCause::SourceErased | SealCause::SourceDropped) => {
                (level::SEALED, Sources::Unproved)
            }
        },
        Held::Unreadable => (level, Sources::Unproved),
    }
}

/// Whether EVERY reader an answer reaches may read one row of a plain table, by the rule its kind declares (need
/// G95): the row's band and sources are read from its lineage here, its subject from its key, and each reader is
/// judged alone by Scope's `plain_row_readable` (hand in the caller's value and each other reader's, never one met
/// into one). A kind with no rule and a row with no lineage answers true for any reader: as before the rule.
/// With NO reader handed in the answer is false, under every rule: a row is shown to someone or to no one.
/// Beside its rule, every holders list on the row's way (each source's, and the entity's its key names first) must
/// admit each reader (`crate::holders`): a row that hangs on a held row is read by its holders alone; every
/// roster that judges a kept source on its lineage (`crate::kept_readers`); and the row's own readers field must
/// admit each reader (`crate::read::readers_field_admits`, the served floor): the narrower holds.
pub fn plain_row_shown_to<'a>(
    view: &dyn View,
    kind: &KindDecl,
    key: &RowKey,
    row: &Row,
    readers: impl IntoIterator<Item = &'a ScopeValue>,
) -> bool {
    let readers: Vec<&ScopeValue> = readers.into_iter().collect();
    plain_row_shown_to_with_packs(view, kind, key, row, &readers, &[])
}

/// [`plain_row_shown_to`] where `packs[i]` marks a pack's own Grant on the way of a non-pack
/// caller's act (`i > 0 && packs[i] && !packs[0]`): people-naming terms (holders, room/thread
/// rosters of kept sources, and `row.readers`) are judged against `readers[0]`, while the pack's
/// own Grant reach, window, and band stay enforced by `plain_row_readable`.
pub fn plain_row_shown_to_with_packs(
    view: &dyn View,
    kind: &KindDecl,
    key: &RowKey,
    row: &Row,
    readers: &[&ScopeValue],
    packs: &[bool],
) -> bool {
    admitted_plain_row(view, kind, key, row, readers, packs).is_some()
}

/// The same admission, returning the verified, unadjusted band and the live lineage
/// so the Gate can prove a count without walking the same sources a second time.
pub fn admitted_plain_row(
    view: &dyn View,
    kind: &KindDecl,
    key: &RowKey,
    row: &Row,
    readers: &[&ScopeValue],
    packs: &[bool],
) -> Option<(u8, Held)> {
    let &caller = readers.first()?;
    let lineage = lineage_held(view, key);
    let band = crate::word_band::plain_band_of(view, key, row);
    let proved = crate::word_band::plain_band_level(band)?;
    let own_band = level::UNSTAMPED.max(proved);
    let (band, sources) = band_and_sources(own_band, &lineage);
    let asked = PlainRow {
        row: shown(row.place, row.stamp.when, band),
        subject: subject_of_key(&key.key),
        sources,
    };
    let mut on_the_way = crate::holders::on_the_way(view, key, None, &lineage);
    on_the_way.extend(asked.subject.and_then(|subject| {
        crate::holders::holders_of(view, &crate::entity_key(crate::EntityId(subject)))
    }));
    // Need G50: a plain row written from a kept row (a pack's stub of a turn) is read by that
    // row's roster, as a record is.
    let rostered = |who: &ScopeValue| {
        !crate::kept_readers::names_kept(key, &lineage)
            || crate::kept_readers::roster_admits(
                &crate::kept_readers::Rosters::of(view, who.reader),
                who,
                key,
                row,
                &lineage,
            )
    };
    let caller_is_pack = packs.first().copied().unwrap_or(false);
    let admitted = readers.iter().enumerate().all(|(at, &reader)| {
        if !plain_row_readable(kind.readers, reader, &asked) {
            return false;
        }
        let pack_on_way = at > 0 && !caller_is_pack && packs.get(at).copied().unwrap_or(false);
        if pack_on_way {
            crate::holders::held_admits_as(reader, caller, row, own_band, &lineage, &on_the_way)
                && rostered(caller)
                && crate::read::readers_field_admits_as(view, reader, caller, row)
        } else {
            crate::holders::held_admits(reader, row, own_band, &lineage, &on_the_way)
                && rostered(reader)
                && crate::read::readers_field_admits(view, reader, row)
        }
    });
    admitted.then_some((proved, lineage))
}

/// [`plain_row_shown_to`] for a pack's own job over a row of its own plain table (`HeldFor::OwnJob`):
/// judges the reader rule and any kept-row roster against `reader`, and the row's `readers` field by
/// [`crate::read::readers_field_admits_acting_for_its_holder`] (the same rule as
/// [`crate::read::read_row_acting_for_its_holder`] on Memory's own tables).
pub fn plain_row_shown_to_acting_for_its_holder(
    view: &dyn View,
    kind: &KindDecl,
    key: &RowKey,
    row: &Row,
    reader: &ScopeValue,
) -> bool {
    let lineage = lineage_held(view, key);
    let Some(own_band) = crate::word_band::plain_own_band(view, key, row) else {
        return false;
    };
    let (band, sources) = band_and_sources(own_band, &lineage);
    let asked = PlainRow {
        row: shown(row.place, row.stamp.when, band),
        subject: subject_of_key(&key.key),
        sources,
    };
    let rostered = !crate::kept_readers::names_kept(key, &lineage)
        || crate::kept_readers::roster_admits(
            &crate::kept_readers::Rosters::of(view, reader.reader),
            reader,
            key,
            row,
            &lineage,
        );
    plain_row_readable(kind.readers, reader, &asked)
        && rostered
        && crate::read::readers_field_admits_acting_for_its_holder(reader, row)
}

/// The Store files each lineage row under all of its sources, including
/// waiting ones. `WriteHandle::keep_index` builds it from existing rows and
/// maintains it on every commit, including replacements and replica writes.
pub const LINEAGE_BY_SOURCE: core_rows::store::RowIndex = core_rows::store::RowIndex {
    name: Name::new("memory.lineage_by_source"),
    table: TABLE_LINEAGE,
    keys: source_keys,
};

fn source_keys(row: &Row) -> BTreeSet<Vec<u8>> {
    let mut keys = BTreeSet::new();
    if let Some((lineage, _)) = crate::word_band::decode_lineage(&row.body) {
        for (source, mark) in lineage.sources {
            keys.insert(key_bytes(&source));
            if mark == SourceMark::Unknown {
                keys.insert(waiting_key(&source));
            }
        }
    }
    keys
}

// A complete encoded RowKey is self-delimiting. A trailing byte distinguishes
// the subset that couldn't copy the source's ancestors at write time.
fn waiting_key(source: &RowKey) -> Vec<u8> {
    let mut key = key_bytes(source);
    key.push(0);
    key
}

/// A view without a complete index (including an overlay) builds the same
/// reverse map once for the whole walk. Never infer coverage from a hit.
#[derive(Default)]
struct ReverseLineage {
    fallback: std::cell::OnceCell<BTreeMap<Vec<u8>, Vec<RowKey>>>,
}

impl ReverseLineage {
    fn under(&self, view: &dyn View, source: &[u8]) -> Vec<RowKey> {
        if let Some(rows) = view.indexed(&LINEAGE_BY_SOURCE, source) {
            return rows
                .into_iter()
                .filter_map(|(k, _)| key_from_bytes(&k))
                .collect();
        }
        let by_source = self.fallback.get_or_init(|| {
            let mut by_source = BTreeMap::<_, Vec<_>>::new();
            for (k, row) in view.scan(&TABLE_LINEAGE, b"") {
                let Some(derived) = key_from_bytes(&k) else {
                    continue;
                };
                for key in source_keys(&row) {
                    by_source.entry(key).or_default().push(derived.clone());
                }
            }
            by_source
        });
        by_source.get(source).cloned().unwrap_or_default()
    }
}

/// The rows whose lineage names any source, in lineage key order. A seen
/// reading already includes its ancestors. Follow waiting edges as well:
/// their source could have arrived later with sources of its own.
pub fn derived_from(view: &dyn View, sources: &BTreeSet<RowKey>) -> Vec<RowKey> {
    let index = ReverseLineage::default();
    let mut todo: Vec<_> = sources.iter().map(key_bytes).collect();
    let mut found = BTreeMap::new();
    while let Some(key) = todo.pop() {
        for derived in index.under(view, &key) {
            if let std::collections::btree_map::Entry::Vacant(entry) =
                found.entry(key_bytes(&derived))
            {
                todo.push(waiting_key(&derived));
                entry.insert(derived);
            }
        }
    }
    found.into_values().collect()
}

/// Every row whose stored lineage holds any key in `sources` as `SourceMark::Unknown`
/// (waiting edges), walked transitively so chained waiting rows `S -> B -> D` all refresh.
pub(crate) fn waiting_dependents(view: &dyn View, sources: &[RowKey]) -> Vec<RowKey> {
    let index = ReverseLineage::default();
    let mut todo: Vec<Vec<u8>> = sources.iter().map(waiting_key).collect();
    let mut found = BTreeMap::new();
    while let Some(key) = todo.pop() {
        for derived in index.under(view, &key) {
            if let std::collections::btree_map::Entry::Vacant(entry) =
                found.entry(key_bytes(&derived))
            {
                todo.push(waiting_key(&derived));
                entry.insert(derived);
            }
        }
    }
    found.into_values().collect()
}

/// The rows written DIRECTLY from `source`, in the order of their lineage
/// rows. The caller narrows what it answers.
pub fn written_from(view: &dyn View, source: &RowKey) -> Vec<RowKey> {
    view.indexed(&LINEAGE_BY_SOURCE, &key_bytes(source))
        .unwrap_or_else(|| view.scan(&TABLE_LINEAGE, b""))
        .into_iter()
        .filter_map(|(k, row)| {
            let (lineage, _) = crate::word_band::decode_lineage(&row.body)?;
            lineage
                .written_from
                .contains(source)
                .then(|| key_from_bytes(&k))
                .flatten()
        })
        .collect()
}

/// Erase follows every stored edge, even before search indexing or after archival.
pub const EDGE_BY_TO: core_rows::store::RowIndex = core_rows::store::RowIndex {
    name: Name::new("memory.edge_by_to"),
    table: TABLE_EDGE,
    keys: edge_to_keys,
};

// The index sees only the row, not its key. File sealed or unreadable edges together
// under a key shorter than any stored ID so parts_of can check their plaintext keys.
const EDGE_TO_UNREADABLE: &[u8] = &[0u8];

fn edge_to_keys(row: &Row) -> BTreeSet<Vec<u8>> {
    let key = match row.body::<EdgeBody>() {
        Some(edge) => edge.to.0.to_stored().to_vec(),
        None => EDGE_TO_UNREADABLE.to_vec(),
    };
    BTreeSet::from([key])
}

/// The rows that are parts of a row and go with it: for an entity, the edits of its document, the
/// claims about it and the edges from and to it. A record, a claim and an edge have none.
pub fn parts_of(view: &dyn View, row: &RowKey) -> Vec<RowKey> {
    if row.table != crate::TABLE_ENTITY {
        return Vec::new();
    }
    let Some(id) = Id::from_stored(&row.key) else {
        return Vec::new();
    };
    let stored = id.to_stored();
    let mut out = Vec::new();
    for table in [TABLE_DOCUMENT, TABLE_CLAIM, TABLE_EDGE] {
        out.extend(
            view.scan(&table, &stored)
                .into_iter()
                .map(|(k, _)| RowKey::new(table.clone(), k)),
        );
    }
    // The prefix scan already took outward edges, including self-edges.
    let inward = |k: &[u8]| k.len() >= 66 && k[33..66] == stored && k[..33] != stored;
    if let Some(indexed_to) = view.indexed(&EDGE_BY_TO, &stored)
        && let Some(unreadable) = view.indexed(&EDGE_BY_TO, EDGE_TO_UNREADABLE)
    {
        let keys: BTreeSet<Vec<u8>> = indexed_to
            .into_iter()
            .chain(unreadable)
            .filter_map(|(k, _)| inward(&k).then_some(k))
            .collect();
        out.extend(keys.into_iter().map(|k| RowKey::new(TABLE_EDGE, k)));
    } else {
        for (k, _) in view.scan(&TABLE_EDGE, b"") {
            if inward(&k) {
                out.push(RowKey::new(TABLE_EDGE, k));
            }
        }
    }
    out
}

/// True when the key `longer` hangs on `key`. It starts with the whole of it; and when `longer` keeps the rule
/// of parts (`core_rows::store::key_in_parts`), what follows is nothing, a free part (`KEY_PART`), or, after a key
/// of whole stored ids, one more stored id: so `<id>/10` hangs on `<id>` and not on `<id>/1`. A longer key that
/// does NOT keep the rule (`<id>print`: a bare draft in a body's batch passes no check of its key) hangs on every
/// key it starts with: an erase takes too much rather than too little.
pub(crate) fn hangs_on(key: &[u8], longer: &[u8]) -> bool {
    let whole_ids = || key.chunks(33).all(|id| subject_of_key(id).is_some());
    longer.strip_prefix(key).is_some_and(|rest| {
        !key_in_parts(longer)
            || rest.first().is_none_or(|next| *next == KEY_PART)
            || (subject_of_key(rest).is_some() && whole_ids())
    })
}

/// The rows that go with `row` by what its kind DECLARES (`KindDecl::erased_with`, need G85) and by what other
/// kinds in force declare of it (`KindDecl::goes_with`: a pack's row about a person goes with that person), one
/// step: of each kind named so, also a kind of another installed pack, the rows whose key
/// hangs on `row`'s whole key ([`hangs_on`]; when that key starts with a stored id, as a claim's key
/// starts with its subject) and the rows whose lineage names `row`. Of Memory's own tables only the content
/// tables are read: a side row (a lineage row, an archive mark, a mark) goes with its row by its key
/// in every removal, and an index entry with the row it indexes.
/// Sorted by key, so the answer is the same whatever order the kinds were declared or listed in.
///
/// A row that is GONE (deleted before its erase, or never held on this machine) has no kind to read from the
/// row. For an ERASE (`for_an_erase`) what goes with it is what the kind its mark KEPT declares
/// (`Mark::kept_kind`: the delete's mark, and the erase's own mark when the erase is walked again), the same on a
/// machine that heard the delete first and on one that still held the row;
/// where no kind was kept (a mark written before the field, a row never held here), or the kept kind is not in the
/// register in force (its pack removed, the kind renamed), it is what EVERY kind in force of its table declares, so
/// a row written under a deleted row's key does not outlive that row's erase: too much rather than too little. For a
/// delete a gone row takes nothing declared: a delete already applied changes nothing when it is heard again (ME-10).
/// A row that is HELD and whose kind is not in the register in force is, for an erase, as a gone row with no kind
/// kept: what every kind in force of its table declares goes with it. For a delete such a row takes nothing declared.
/// `said` is the kind an ARRIVING erase's mark carries for `row`: read where this machine holds neither the row nor
/// a mark that kept its kind.
fn declared_with(
    view: &dyn View,
    index: &ReverseLineage,
    kinds: &Register<KindDecl>,
    row: &RowKey,
    for_an_erase: bool,
    said: Option<&Name>,
) -> Vec<(RowKey, Reach)> {
    // The kinds whose rows go with a row of `kind`: those its own declaration names (`erased_with`), and those
    // that name it from their side (`goes_with`). A kind that is not in force names none, and none goes with it.
    fn named_by<'k>(kinds: &'k Register<KindDecl>, kind: &Name) -> BTreeSet<&'k Name> {
        let Some(declared) = kinds.get(kind) else {
            return BTreeSet::new();
        };
        declared
            .erased_with
            .iter()
            .chain(
                kinds
                    .iter()
                    .filter(|other| other.what.goes_with.contains(kind))
                    .map(|other| &other.name),
            )
            .collect()
    }
    let kept = || {
        mark_of(view, row)
            .and_then(|mark| mark.kept_kind().cloned())
            .or_else(|| said.cloned())
    };
    // The row's kind: read from the row while it is held; for an erase of a gone row, the kind its mark kept.
    let kind = view
        .get(row)
        .map(|held| held.kind)
        .or_else(|| for_an_erase.then(kept).flatten());
    let named: BTreeSet<&Name> = match kind {
        Some(kind) if !for_an_erase || kinds.get(&kind).is_some() => named_by(kinds, &kind),
        _ if for_an_erase => kinds
            .iter()
            .filter(|kind| kind.what.table == row.table)
            .flat_map(|kind| named_by(kinds, &kind.name))
            .collect(),
        _ => BTreeSet::new(),
    };
    let derived = if named.is_empty() {
        Vec::new()
    } else {
        index.under(view, &key_bytes(row))
    };
    let by_prefix = subject_of_key(&row.key).is_some();
    let mut out: BTreeMap<RowKey, Reach> = BTreeMap::new();
    for kind in named.into_iter().filter_map(|name| kinds.get(name)) {
        if crate::shapes::is_side_table(&kind.table) {
            continue;
        }
        let of_kind = |key: &RowKey| view.get(key).is_some_and(|r| r.kind == kind.name);
        for d in derived.iter().filter(|d| of_kind(d)) {
            out.entry(d.clone())
                .or_insert_with(|| Reach::DerivedFrom(row.clone()));
        }
        if by_prefix {
            for (k, r) in view.scan(&kind.table, &row.key) {
                let key = RowKey::new(kind.table.clone(), k);
                if r.kind == kind.name && key != *row && hangs_on(&row.key, &key.key) {
                    out.entry(key).or_insert_with(|| Reach::PartOf(row.clone()));
                }
            }
        }
    }
    out.into_iter().collect()
}

/// What goes with one row when it is erased or deleted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ErasedWith {
    /// The asked row first, then every row that goes with it, each with why.
    pub statement: EraseStatement,
    /// The staged large bytes those rows used, each once, in order of hash.
    pub large_bytes: Vec<BlobHash>,
}

/// THE closure of what goes with a row being erased or deleted (need G85): its parts, the rows
/// of the kinds its kind declares as erased with it ([`declared_with`]) and theirs in turn, and
/// under [`DerivedOnErase::ErasedWithSource`] every row derived from any of them; with the staged
/// large bytes those rows used (`large_bytes_of` is the Store's `blobs_of_row`, handed in).
///
/// It ends: a row is walked once, so a cycle of kinds that name each other adds nothing twice. It
/// is the same on every machine that holds the same rows: each step is sorted by value and no
/// order of declaration is read. An erase asks with `Walk::Erase(DERIVED_ON_ERASE)`; a delete with
/// [`Walk::Delete`], which follows parts and declared kinds and no other lineage.
/// It reads only `view`: on a narrowed view it answers only rows that view gives, so the Gate
/// asks it with the whole shown view of the vault.
pub fn erased_with(
    view: &dyn View,
    kinds: &Register<KindDecl>,
    large_bytes_of: &dyn Fn(&RowKey) -> Vec<BlobHash>,
    asked: &RowKey,
    walk: Walk,
) -> ErasedWith {
    let statement = erase_statement_met(view, Some(kinds), asked, walk).0;
    let large_bytes: BTreeSet<BlobHash> = statement
        .reach
        .iter()
        .flat_map(|r| large_bytes_of(&r.key))
        .collect();
    ErasedWith {
        statement,
        large_bytes: large_bytes.into_iter().collect(),
    }
}

/// Why a row is in an erase's reach.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reach {
    /// The row the erase was asked for.
    Asked,
    /// A part of this row (an entity's document, claims and edges).
    PartOf(RowKey),
    /// Derived from this row: its lineage names it.
    DerivedFrom(RowKey),
    /// An entity bound to go with the erase of this row (need TASK-ABOUT-READ; `crate::bind_goes_with`).
    GoesWith(RowKey),
}

/// One row an erase will reach on this machine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reached {
    pub key: RowKey,
    /// The row's kind, when this machine still holds the row.
    pub kind: Option<Name>,
    pub why: Reach,
    /// Who wrote the row, when this machine still holds it. With `place` it is what the Gate judges a delete or
    /// an erase by, row by row, before the batch commits; neither is written where the statement is kept or sent.
    #[serde(skip)]
    pub writer: Option<Id>,
    /// Where the row sits, when this machine still holds it.
    #[serde(skip)]
    pub place: Option<Place>,
}

impl Reached {
    /// One row of a reach as `view` holds it: its kind, its writer and its place, read from the row and never
    /// from its content.
    pub(crate) fn of(view: &dyn View, key: &RowKey, why: Reach) -> Reached {
        let row = view.get(key);
        Reached {
            key: key.clone(),
            kind: row.as_ref().map(|r| r.kind.clone()),
            why,
            writer: row.as_ref().map(|r| r.stamp.who),
            place: row.map(|r| r.place),
        }
    }
}

/// Memory's half of the statement before an erase (DESIGN.md part 5; step 2, 3.8: "Memory's
/// reach, then Replica's 'who holds this'"): every row the erase reaches here, by parts and by
/// lineage. What other copies hold is Replica's half and is not here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EraseStatement {
    pub asked: RowKey,
    pub reach: Vec<Reached>,
}

impl EraseStatement {
    pub fn keys(&self) -> Vec<RowKey> {
        self.reach.iter().map(|r| r.key.clone()).collect()
    }
}

/// What an erase does to a row that was derived from the erased row BEFORE the erase (one born
/// or arriving after it is sealed under either reading, ME-7's first half). The two readings
/// and the sentences each rests on are in `NOTES.md`, "Second pass", TRIAL[memory-9].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DerivedOnErase {
    /// It is in the erase's reach and is erased with its source (DESIGN.md 3.5: "what an erase
    /// must also remove, follow from lineage"; step 2, 3.8: "What must go follows lineage").
    ErasedWithSource,
    /// It stays, readable by the marks its lineage copied at its write (step 3, ME-7: "one that
    /// was judged against its source before that keeps what it had"; ARCH-0100 1.6).
    KeepsWhatItHad,
}

// TRIAL[memory-9]: the one switch between the two readings of ME-7 against DESIGN.md 3.5; built: ErasedWithSource.
pub const DERIVED_ON_ERASE: DerivedOnErase = DerivedOnErase::ErasedWithSource;

/// Whose walk a statement is. An erase and a delete differ in more than what they do to a derived row (for a row
/// that is gone, only an erase takes what its kind declared: `declared_with`), so the caller says which it is and
/// the walk never reads it from the reading of ME-7.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Walk {
    /// What an erase reaches, under one reading of what it does to a row derived before it.
    Erase(DerivedOnErase),
    /// What a delete takes: parts and declared kinds, and no other lineage.
    Delete,
}

/// The statement of what an erase of `asked` reaches on this machine. A row already in an erase
/// is not reached again.
// CHOICE[C30]: Memory says what must go; the Store destroys, Replica carries it on and says who holds it, Secret retires keys, the Gate puts it together.
pub fn erase_statement(view: &dyn View, asked: &RowKey) -> EraseStatement {
    erase_statement_by(view, asked, DERIVED_ON_ERASE)
}

/// The statement under one reading of what an erase does to a derived row. Only
/// [`erase_statement`] chooses the reading, by [`DERIVED_ON_ERASE`].
pub(crate) fn erase_statement_by(
    view: &dyn View,
    asked: &RowKey,
    reading: DerivedOnErase,
) -> EraseStatement {
    erase_statement_met(view, None, asked, Walk::Erase(reading)).0
}

/// [`erase_statement_by`], and the rows the walk met that another erase had already reached (not
/// reached again, and not walked through): an erase that arrives judges their marks by
/// [`crate::case_kept`] (fourth pass).
///
/// With the declared kinds in force (`kinds`), the rows each walked row's kind declares as erased
/// with it are reached too ([`declared_with`]); without them the walk is Memory's own parts and lineage.
pub(crate) fn erase_statement_met(
    view: &dyn View,
    kinds: Option<&Register<KindDecl>>,
    asked: &RowKey,
    walk: Walk,
) -> (EraseStatement, Vec<RowKey>) {
    erase_statement_said(view, kinds, asked, walk, None)
}

/// [`erase_statement_met`] for an erase whose mark ARRIVES: `said` is the kind that mark carries for the asked row.
pub(crate) fn erase_statement_said(
    view: &dyn View,
    kinds: Option<&Register<KindDecl>>,
    asked: &RowKey,
    walk: Walk,
    said: Option<&Name>,
) -> (EraseStatement, Vec<RowKey>) {
    let mut met: Vec<RowKey> = Vec::new();
    let mut reach: Vec<Reached> = vec![Reached::of(view, asked, Reach::Asked)];
    let mut seen: BTreeSet<RowKey> = BTreeSet::from([asked.clone()]);
    let index = ReverseLineage::default();
    let mut todo = vec![asked.clone()];
    while let Some(k) = todo.pop() {
        let mut part_keys = parts_of(view, &k);
        if let Some(Mark::Deleted { parts, .. }) = mark_of(view, &k) {
            // The parts a delete mark names are bytes a sender may have written (F09): a part walks on only where
            // this machine relates it to the deleted row, or where it was deleted here too (its own mark, judged
            // when it landed, says so: no row that stands is reached through the list).
            let related = related_reach(view, &k, None, &parts);
            part_keys.extend(parts.into_iter().filter(|p| {
                related.contains(p) || matches!(mark_of(view, p), Some(Mark::Deleted { .. }))
            }));
        }
        let parts = part_keys.into_iter().map(|p| (p, Reach::PartOf(k.clone())));
        let said = said.filter(|_| k == *asked);
        let parts = parts.chain(
            kinds
                .map(|kinds| {
                    declared_with(
                        view,
                        &index,
                        kinds,
                        &k,
                        matches!(walk, Walk::Erase(_)),
                        said,
                    )
                })
                .unwrap_or_default(),
        );
        // Only an erase under the reading "erased with its source" follows lineage; a delete keeps what was derived.
        let derived = match walk {
            Walk::Erase(DerivedOnErase::ErasedWithSource) => index.under(view, &key_bytes(&k)),
            Walk::Erase(DerivedOnErase::KeepsWhatItHad) | Walk::Delete => Vec::new(),
        };
        let derived = derived
            .into_iter()
            .map(|d| (d, Reach::DerivedFrom(k.clone())));
        // An erase-only bind is followed by an erase, under either reading, and never by a delete.
        let bound = if matches!(walk, Walk::Erase(_)) {
            crate::goes_with_erase_of(view, &k)
        } else {
            Vec::new()
        };
        let bound = bound.into_iter().map(|b| (b, Reach::GoesWith(k.clone())));
        for (key, why) in parts.chain(derived).chain(bound).collect::<Vec<_>>() {
            // THE fence of a reach: a key enters it only where Memory takes a row out by that key when asked. The
            // parts a held delete mark names and the key a lineage row sits under are bytes a sender may have
            // written (Replica lands a mark and a lineage row as sent), so neither walks another notion's row, or
            // a side row of Memory's, into an erase or a delete.
            if seen.contains(&key) || !is_taken_by_key(&key.table) {
                continue;
            }
            if matches!(mark_of(view, &key), Some(Mark::Erased { .. })) {
                seen.insert(key.clone());
                met.push(key);
                continue;
            }
            seen.insert(key.clone());
            reach.push(Reached::of(view, &key, why));
            todo.push(key);
        }
    }
    (
        EraseStatement {
            asked: asked.clone(),
            reach,
        },
        met,
    )
}

/// True when `row` is ONE step of a reach from `from` that this machine can see for itself (ARCH-0038: an erase
/// reaches a row's parts and its declared or derived dependants, never unrelated content of the same kind): a part
/// by key (an entity's document, claims and edges from and to it, as [`parts_of`]; a row whose key hangs on a key
/// that starts with a stored id, as [`declared_with`]), a row whose held lineage names `from`, or an entity bound
/// to go with `from`'s erase. Read from keys and this machine's own rows, never from a list a sender wrote.
fn one_step_from(view: &dyn View, from: &RowKey, row: &RowKey) -> bool {
    if from.table == crate::TABLE_ENTITY && Id::from_stored(&from.key).is_some() {
        let under = [TABLE_DOCUMENT, TABLE_CLAIM, TABLE_EDGE].contains(&row.table)
            && row.key.starts_with(&from.key);
        let edge_to =
            row.table == TABLE_EDGE && row.key.len() >= 66 && row.key[33..66] == from.key[..];
        if under || edge_to {
            return true;
        }
    }
    (subject_of_key(&from.key).is_some() && hangs_on(&from.key, &row.key))
        || lineage_of(view, row).is_some_and(|l| l.sources.contains_key(from))
        || crate::goes_with::is_bound(view, from, row)
}

/// THE check of a reach a stored list names (F09): an erase case's reach on the asked row's mark, a delete mark's
/// parts. Replica lands a mark as sent, so those lists are bytes a sender may have written; the fence of a table
/// says only that a key is of a kind Memory takes out, not that it belongs to THIS subject. Of `named`, in order,
/// the keys this machine relates to `subject`: the subject itself; a row that carries here the mark of the erase
/// `case` (this machine's own walk, its purge, or that row's own mark judged when it arrived, wrote it); and,
/// step by step from the subject, a row one step of a reach ([`one_step_from`]) from a row already related. A key
/// none of these relate stays out: an erase never reaches an unrelated row through a list.
pub(crate) fn related_reach(
    view: &dyn View,
    subject: &RowKey,
    case: Option<&RowKey>,
    named: &[RowKey],
) -> Vec<RowKey> {
    let of_case = |k: &RowKey| {
        case.is_some_and(
            |c| matches!(mark_of(view, k), Some(Mark::Erased { case: held, .. }) if &held == c),
        )
    };
    let mut related: BTreeSet<&RowKey> = BTreeSet::from([subject]);
    let mut open: Vec<&RowKey> = named
        .iter()
        .filter(|k| *k != subject && is_taken_by_key(&k.table))
        .collect();
    loop {
        let before = open.len();
        open.retain(|k| {
            let found = of_case(k) || related.iter().any(|from| one_step_from(view, from, k));
            if found {
                related.insert(k);
            }
            !found
        });
        if open.len() == before {
            break;
        }
    }
    let mut out = Vec::new();
    for k in named {
        if related.contains(k) && !out.contains(k) {
            out.push(k.clone());
        }
    }
    out
}

/// The lineage an arriving row is landed with: a source erased, redacted or dropped here seals it
/// (ME-7: "One that is born, or arrives, after its source was erased is sealed"). It only grows.
pub fn seal_arrival(view: &dyn View, carried: &Lineage) -> Lineage {
    let mut out = carried.clone();
    for key in carried.sources.keys() {
        match mark_of(view, key) {
            Some(Mark::Erased { .. }) => out.seal(SealCause::SourceErased),
            Some(Mark::Deleted {
                by_retention: true, ..
            }) => out.seal(SealCause::SourceDropped),
            Some(Mark::Redacted { .. }) => out.seal(SealCause::SourceRedacted),
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests;
