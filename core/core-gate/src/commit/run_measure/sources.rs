//! Typed source dependency witnesses, reverse point-prefix indexes, and erase/redaction/source-loss
//! invalidation and sweep for `gate.run_measure`.
//!
//! Row keys here are Gate-internal dependency witnesses only: no raw text, note, claim, argument,
//! or payload bytes are ever stored. Every reverse index entry is keyed by
//! `[b'd', source_hash(33), target_tag(1), target_id(33)]` (68 bytes) inside
//! `gate.run_measure_index`.

use super::{RunMeasure, measure_key};
use crate::kinds::{KIND_RUN_MEASURE_INDEX, TABLE_RUN_MEASURE, TABLE_RUN_MEASURE_INDEX};
use crate::types::ReceiptId;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Expected, Op, Row, RowKey, Stamp, View};
use core_vault::SignedAct;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const PURPOSE_DEP_KEY: Purpose = Purpose::new("gate.run_measure.dep_key");
pub(crate) const PURPOSE_INDEX_KEY: Purpose = Purpose::new("gate.run_measure.index_key");

pub(super) const PREFIX_DEP: u8 = b'd';
pub(super) const TARGET_MEASURE: u8 = b'm';
pub(super) const TARGET_INDEX: u8 = b'i';

/// Why a receipt measurement or pending index entry depends on a source row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum DepRole {
    /// Row served to this act's view (`out.served`).
    Served,
    /// Row read by an inner act (`out.read_inside`).
    InnerRead,
    /// Row read by an outer act (`Origin::Nested { read, .. }`).
    OuterRead,
    /// Row changed (put or deleted) by this commit.
    Changed,
    /// Owning row backing a verified producer fact.
    ProducerSource,
    /// Backing row carried across a keyed join (standing task, start locator, plan, opening, hold).
    JoinedSource,
}

/// Internal typed source dependency witness (exact key, version, place; never raw text/payload).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SourceWitness {
    pub key: RowKey,
    pub version: Id,
    pub place: Place,
    pub role: DepRole,
    /// True when deletion/loss of this row (not only erase or redaction) invalidates the
    /// dependent measure or pending index entry.
    pub required_live: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum DepTarget {
    Measure(ReceiptId),
    Index(Vec<u8>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct SourceDepEntry {
    pub source: RowKey,
    pub target: DepTarget,
    pub version: Id,
    pub required_live: bool,
}

/// Overlay view combining the pre-commit snapshot with the commit's staged ops (zero-copy borrow).
pub(super) struct CommitView<'a> {
    pub before: &'a dyn View,
    pub staged: BTreeMap<&'a RowKey, Option<&'a Row>>,
}

impl<'a> CommitView<'a> {
    pub(super) fn new(before: &'a dyn View, ops: &'a [Op]) -> Self {
        let mut staged = BTreeMap::new();
        for op in ops {
            match op {
                Op::Put { key, row } => {
                    staged.insert(key, Some(row));
                }
                Op::Delete { key } => {
                    staged.insert(key, None);
                }
                _ => {}
            }
        }
        Self { before, staged }
    }
}

impl View for CommitView<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        match self.staged.get(key) {
            Some(Some(row)) => Some((*row).clone()),
            Some(None) => None,
            None => self.before.get(key),
        }
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let mut merged: BTreeMap<Vec<u8>, Row> =
            self.before.scan(table, prefix).into_iter().collect();
        for (key, row) in &self.staged {
            if key.table == *table && key.key.starts_with(prefix) {
                match row {
                    Some(r) => {
                        merged.insert(key.key.clone(), (*r).clone());
                    }
                    None => {
                        merged.remove(&key.key);
                    }
                }
            }
        }
        merged.into_iter().collect()
    }

    fn seq(&self) -> u64 {
        self.before.seq()
    }
}

/// Source rows erased, redacted, or deleted in the current commit.
#[derive(Default)]
pub(super) struct LostSources {
    pub erased: BTreeSet<RowKey>,
    pub redacted: BTreeSet<RowKey>,
    pub deleted: BTreeSet<RowKey>,
}

impl LostSources {
    pub(super) fn is_empty(&self) -> bool {
        self.erased.is_empty() && self.redacted.is_empty() && self.deleted.is_empty()
    }

    /// True when `key` is erased or redacted in this commit, or is a Memory side-row
    /// (`memory.lineage`, `memory.archived`, `memory.holders`, `memory.goes_with_row`,
    /// `memory.mark`, `memory.erase_swept`) naming an erased or redacted row.
    pub(super) fn affects(&self, key: &RowKey) -> bool {
        if self.erased.is_empty() && self.redacted.is_empty() {
            return false;
        }
        self.erased.contains(key)
            || self.redacted.contains(key)
            || any_side_target(key, |target| {
                self.erased.contains(target) || self.redacted.contains(target)
            })
    }
}

/// True when `table` is a Memory side-row table whose keys embed another row's `RowKey`.
fn is_memory_side_table(table: &Name) -> bool {
    matches!(
        table.as_str(),
        "memory.mark"
            | "memory.lineage"
            | "memory.archived"
            | "memory.erase_swept"
            | "memory.goes_with_row"
            | "memory.holders"
    )
}

/// A side row disqualifies the source even when it is unreadable or changed in
/// this commit. In particular, a bad lineage or mark must not look like absence.
fn unrestricted(
    before: &dyn View,
    after: Option<&CommitView<'_>>,
    key: &RowKey,
    row: &Row,
) -> bool {
    let absent = |side: RowKey| {
        before.get(&side).is_none() && after.is_none_or(|v| !v.staged.contains_key(&side))
    };
    // Same two tests as Memory's is_held, using the row already fetched.
    row.readers.is_none()
        && before.kind_of(&row.kind) != Some(core_rows::store::ReaderRule::Holders)
        && absent(core_memory::holders_key(key))
        && absent(core_memory::lineage_key(key))
        && absent(core_memory::mark_key_of(key))
        && absent(core_memory::archive_key_of(key))
}

fn plain_body(before: &dyn View, after: Option<&CommitView<'_>>, key: &RowKey, row: &Row) -> bool {
    use core_rows::memory::{ClaimBody, EdgeBody, EntityBody, RecordBody};

    match key.table.as_str() {
        "memory.record" => row.read::<RecordBody>().is_some_and(|b| b.level == 0),
        "memory.entity" => row.read::<EntityBody>().is_some_and(|b| b.level == 0),
        "memory.edge" => row.read::<EdgeBody>().is_some_and(|b| b.level == 0),
        "memory.claim" => row.read::<ClaimBody>().is_some_and(|b| {
            // A claim also inherits its subject's holders.
            let subject = core_memory::entity_key(b.subject);
            b.level == 0
                && core_rows::memory::claim_of_key(key).is_some_and(|(id, _)| id == b.subject)
                && !core_memory::is_held(before, &subject)
                && after.is_none_or(|v| !core_memory::is_held(v, &subject))
        }),
        "memory.document" => {
            // Edits have no level of their own. Check the document owner too.
            let Some(edit) = row.read::<core_memory::shapes::DocumentEdit>() else {
                return false;
            };
            let owner = core_memory::entity_key(edit.entity);
            core_memory::document_key_parts(key).is_some_and(|(id, _, _)| id == edit.entity)
                && before.get(&owner).is_some_and(|entity| {
                    entity.place == row.place
                        && entity.read::<EntityBody>().is_some_and(|b| b.level == 0)
                        && unrestricted(before, after, &owner, &entity)
                })
        }
        _ => false,
    }
}

/// Whether this exact served version can be represented by place and time alone,
/// and its actual timestamp even when it must remain restricted.
pub(super) fn served_source(
    before: &dyn View,
    after: Option<&CommitView<'_>>,
    dep: &SourceWitness,
) -> Option<(bool, Moment)> {
    let key = &dep.key;
    let row = before.get(key).or_else(|| after?.get(key))?;
    let plain = core_memory::shapes::is_content_table(&key.table)
        && !is_memory_side_table(&key.table)
        && row.place == dep.place
        && row.version() == dep.version
        && unrestricted(before, after, key, &row)
        && plain_body(before, after, key, &row);
    Some((plain, row.stamp.when))
}

/// Calls `pred` for each underlying row key named by a Memory side-row key, returning `true` on
/// the first match. Short-circuits without allocation for non-side tables.
fn any_side_target(key: &RowKey, mut pred: impl FnMut(&RowKey) -> bool) -> bool {
    if !is_memory_side_table(&key.table) {
        return false;
    }
    if let Some(about) = core_memory::row_of_side_key(key)
        && pred(&about)
    {
        return true;
    }
    if key.table == core_memory::TABLE_GOES_WITH
        && let Ok((named, _)) = postcard::take_from_bytes::<RowKey>(&key.key)
        && pred(&named)
    {
        return true;
    }
    false
}

fn key_matches_affected(key: &RowKey, affected: &BTreeSet<&RowKey>) -> bool {
    affected.contains(key) || any_side_target(key, |target| affected.contains(target))
}

pub(super) fn source_hash(key: &RowKey) -> Id {
    Id::of(PURPOSE_DEP_KEY, &[key.table.as_str().as_bytes(), &key.key])
}

pub(super) fn dep_prefix(key: &RowKey) -> Vec<u8> {
    let mut out = Vec::with_capacity(34);
    out.push(PREFIX_DEP);
    out.extend_from_slice(&source_hash(key).to_stored());
    out
}

pub(super) fn dep_key_for_measure(source: &RowKey, receipt: ReceiptId) -> RowKey {
    let mut key = Vec::with_capacity(68);
    key.push(PREFIX_DEP);
    key.extend_from_slice(&source_hash(source).to_stored());
    key.push(TARGET_MEASURE);
    key.extend_from_slice(&receipt.0.to_stored());
    RowKey::new(TABLE_RUN_MEASURE_INDEX, key)
}

pub(super) fn dep_key_for_index(source: &RowKey, index_key: &[u8]) -> RowKey {
    let target = Id::of(PURPOSE_INDEX_KEY, &[index_key]);
    let mut key = Vec::with_capacity(68);
    key.push(PREFIX_DEP);
    key.extend_from_slice(&source_hash(source).to_stored());
    key.push(TARGET_INDEX);
    key.extend_from_slice(&target.to_stored());
    RowKey::new(TABLE_RUN_MEASURE_INDEX, key)
}

/// True when `key` is a reverse-dependency entry belonging exclusively to `receipt`.
pub(super) fn is_measure_dep_key_for_receipt(key: &RowKey, receipt: &ReceiptId) -> bool {
    key.table == TABLE_RUN_MEASURE_INDEX
        && key.key.len() == 68
        && key.key[0] == PREFIX_DEP
        && key.key[34] == TARGET_MEASURE
        && key.key[35..] == receipt.0.to_stored()
}

/// Single-pass bitmask over a commit's ops so fast-path commits skip `CommitView`, `IndexBook`,
/// loss collection, and irrelevant join passes.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct OpsMask {
    pub has_lost_candidate: bool,
    pub has_run_cut: bool,
    pub has_run_work: bool,
    pub has_run_try: bool,
    pub has_line_hold: bool,
    pub has_opening: bool,
    pub has_outcome_owed: bool,
    pub has_local_non_transient_put: bool,
}

impl OpsMask {
    pub(super) fn scan(ops: &[Op], stamped_start: usize, acts: &[SignedAct]) -> Self {
        let mut mask = Self::default();
        for (idx, op) in ops.iter().enumerate() {
            match op {
                Op::Put { key, row } => {
                    let t = &key.table;
                    if *t == core_memory::shapes::TABLE_MARK
                        || *t == core_memory::shapes::TABLE_ERASE_SWEPT
                        || (row.kind == core_people::person::KIND_PERSON
                            && *t == core_rows::memory::TABLE_ENTITY)
                    {
                        mask.has_lost_candidate = true;
                    }
                    if idx >= stamped_start {
                        if *t == crate::kinds::TABLE_RUN_CUT {
                            mask.has_run_cut = true;
                        } else if *t == core_run::TABLE_WORK {
                            mask.has_run_work = true;
                        } else if *t == core_run::TABLE_TRY {
                            mask.has_run_try = true;
                        } else if *t == core_line::TABLE_HOLD && row.kind == core_line::KIND_HOLD {
                            mask.has_line_hold = true;
                        } else if *t == crate::kinds::opening::OPENING_TABLE {
                            mask.has_opening = true;
                        } else if *t == core_run::TABLE_OUTCOME_OWED {
                            mask.has_outcome_owed = true;
                        }
                        if !is_transient_lifecycle_table(t) {
                            mask.has_local_non_transient_put = true;
                        }
                    }
                }
                Op::Delete { key } => {
                    let t = &key.table;
                    if !is_transient_lifecycle_table(t) {
                        mask.has_lost_candidate = true;
                    }
                    if idx >= stamped_start && *t == crate::kinds::opening::OPENING_TABLE {
                        mask.has_opening = true;
                    }
                }
                Op::Owe { work, .. } => {
                    if idx >= stamped_start && *work == crate::kinds::WORK_OUTCOME_OWED {
                        mask.has_outcome_owed = true;
                    }
                }
                _ => {}
            }
        }
        if !mask.has_lost_candidate
            && acts
                .iter()
                .any(|a| a.body.kind == core_people::acts::KIND_PERSON_PUT_OUT)
        {
            mask.has_lost_candidate = true;
        }
        mask
    }

    pub(super) fn has_any_join_op(self) -> bool {
        self.has_run_cut
            || self.has_run_work
            || self.has_run_try
            || self.has_line_hold
            || self.has_opening
            || self.has_outcome_owed
    }
}

/// Tables whose normal lifecycle puts/deletes do not represent content source dependencies
/// (including erase/redaction/delete mark and carry metadata tables that embed target row keys).
pub(crate) fn is_transient_lifecycle_table(table: &Name) -> bool {
    table.is_under(&core_memory::index::INDEX_PREFIX)
        || matches!(
            table.as_str(),
            "gate.held"
                | "gate.waiting"
                | "gate.run_cut_pending"
                | "gate.act_seed"
                | "gate.paid_read"
                | "gate.measurement"
                | "gate.run_measure"
                | "gate.run_measure_index"
                | "gate.receipt"
                | "gate.receipt_of_arrival"
                | "gate.receipt_line"
                | "gate.receipt_line_here"
                | "gate.receipt_signature"
                | "gate.receipt_place_opening"
                | "gate.call"
                | "gate.heard"
                | "gate.read_left"
                | "gate.local"
                | "gate.run_layout"
                | "run.ready"
                | "run.open_try"
                | "run.wait_index"
                | "run.served"
                | "run.pack_work"
                | "run.done_with_a_hold"
                | "run.outcome_owed"
                | "run.wait"
                | "run.owned"
                | "line.work"
                | "memory.mark"
                | "memory.owner_access"
                | "memory.erase_swept"
                | "memory.erased_by_key"
                | "replica.erase_carry"
                | "replica.erase_confirmation"
                | "replica.delete_mark"
                | "store.feed_cursor"
                | "schedule.due_index"
        )
}

fn insert_erase_case_reach(
    before: &dyn View,
    after: &CommitView<'_>,
    asked: &RowKey,
    erased: &mut BTreeSet<RowKey>,
) {
    if let Some((_, case)) =
        core_memory::erase_case(after, asked).or_else(|| core_memory::erase_case(before, asked))
    {
        erased.extend(case.reach);
    }
}

fn collect_mark_put(
    before: &dyn View,
    after: &CommitView<'_>,
    key: &RowKey,
    row: &Row,
    lost: &mut LostSources,
) {
    let Some(target) = core_memory::row_of_mark_key(key) else {
        return;
    };
    if row.kind == core_memory::shapes::KIND_REDACTION_MARK {
        lost.redacted.insert(target);
        return;
    }
    let Some(mark) = row.read::<core_memory::Mark>() else {
        if row.kind == core_memory::shapes::KIND_ERASE_MARK {
            lost.erased.insert(target);
        }
        return;
    };
    match mark {
        core_memory::Mark::Erased { case, detail, .. } => {
            if let Some(erase_case) = detail {
                lost.erased.extend(erase_case.reach);
            } else {
                insert_erase_case_reach(before, after, &case, &mut lost.erased);
            }
            if target != case {
                insert_erase_case_reach(before, after, &target, &mut lost.erased);
            }
            lost.erased.insert(target);
        }
        core_memory::Mark::Redacted { .. } => {
            lost.redacted.insert(target);
        }
        core_memory::Mark::Deleted { parts, .. } => {
            lost.deleted.extend(parts);
            lost.deleted.insert(target);
        }
    }
}

/// Inspects committed ops (local and arrived) and signed acts for erased, redacted, or deleted
/// source rows.
pub(super) fn collect_lost_sources(
    before: &dyn View,
    after: &CommitView<'_>,
    ops: &[Op],
    acts: &[SignedAct],
) -> LostSources {
    let mut lost = LostSources::default();

    for op in ops {
        match op {
            Op::Put { key, row } => {
                if key.table == core_memory::shapes::TABLE_MARK {
                    collect_mark_put(before, after, key, row, &mut lost);
                } else if key.table == core_memory::shapes::TABLE_ERASE_SWEPT
                    && let Some(asked) = core_memory::row_of_side_key(key)
                {
                    insert_erase_case_reach(before, after, &asked, &mut lost.erased);
                    lost.erased.insert(asked);
                }
                if row.kind == core_people::person::KIND_PERSON
                    && key.table == core_rows::memory::TABLE_ENTITY
                    && let Ok(entity) =
                        postcard::from_bytes::<core_rows::memory::EntityBody>(&row.body)
                    && entity.kind == core_people::person::KIND_PERSON
                    && entity.fields.get("standing").map(String::as_str) == Some("out")
                {
                    lost.erased.insert(key.clone());
                }
            }
            Op::Delete { key } => {
                if !is_transient_lifecycle_table(&key.table) {
                    lost.deleted.insert(key.clone());
                }
            }
            _ => {}
        }
    }

    for act in acts {
        if act.body.kind == core_people::acts::KIND_PERSON_PUT_OUT
            && let Ok(put_out) =
                postcard::from_bytes::<core_people::acts::PutOut>(&act.body.payload)
        {
            lost.erased.insert(RowKey::by_id(
                core_rows::memory::TABLE_ENTITY,
                put_out.person.0,
            ));
        }
    }

    lost
}

/// Checks whether a single witnessed source row still stands in `view`.
pub(super) fn witness_stands(view: &dyn View, dep: &SourceWitness) -> bool {
    if is_transient_lifecycle_table(&dep.key.table) {
        return false;
    }
    match core_memory::mark_of(view, &dep.key) {
        Some(core_memory::Mark::Erased { .. }) => return false,
        Some(core_memory::Mark::Redacted { .. }) => {
            if !view
                .get(&dep.key)
                .is_some_and(|row| row.version() == dep.version)
            {
                return false;
            }
        }
        Some(core_memory::Mark::Deleted { .. }) if dep.required_live => return false,
        Some(core_memory::Mark::Deleted { .. }) | None => {}
    }
    if any_side_target(&dep.key, |about| match core_memory::mark_of(view, about) {
        Some(core_memory::Mark::Erased { .. }) => true,
        Some(core_memory::Mark::Deleted { .. }) => dep.required_live,
        _ => false,
    }) {
        return false;
    }
    if dep.required_live && view.get(&dep.key).is_none() {
        return false;
    }
    true
}

/// Checks whether every witnessed dependency still stands in `view`.
pub(super) fn all_witnesses_stand(view: &dyn View, deps: &[SourceWitness]) -> bool {
    deps.iter().all(|dep| witness_stands(view, dep))
}

fn is_write_role(role: DepRole) -> bool {
    matches!(role, DepRole::Changed | DepRole::ProducerSource)
}

fn role_rank(role: DepRole) -> u8 {
    match role {
        DepRole::ProducerSource => 5,
        DepRole::Changed => 4,
        DepRole::Served => 3,
        DepRole::InnerRead => 2,
        DepRole::OuterRead => 1,
        DepRole::JoinedSource => 0,
    }
}

/// Deduplicates and normalizes a list of source witnesses by `RowKey`, retaining one latest
/// post-write version per key and preserving the strongest `required_live` and `DepRole`.
pub(super) fn normalize_witnesses(raw: Vec<SourceWitness>) -> Vec<SourceWitness> {
    let mut by_key: BTreeMap<RowKey, (SourceWitness, bool)> = BTreeMap::new();
    for w in raw {
        if is_transient_lifecycle_table(&w.key.table) {
            continue;
        }
        let incoming_is_write = is_write_role(w.role);
        by_key
            .entry(w.key.clone())
            .and_modify(|(existing, has_write)| {
                if incoming_is_write || !*has_write {
                    existing.version = w.version;
                    existing.place = w.place;
                }
                *has_write |= incoming_is_write;
                existing.required_live |= w.required_live;
                if role_rank(w.role) > role_rank(existing.role) {
                    existing.role = w.role;
                }
            })
            .or_insert((w, incoming_is_write));
    }
    by_key.into_values().map(|(w, _)| w).collect()
}

/// Emits reverse dependencies for a measure or pending index entry's `required_live` sources.
/// Non-`required_live` dependencies (`Served`, `InnerRead`, `OuterRead`, ordinary `Changed`) are
/// stored directly in `RunMeasure.dependencies` and swept on rare erase/redaction commits without
/// per-row index amplification on ordinary reads and writes.
pub(super) fn measure_dep_ops(
    target: DepTarget,
    deps: &[SourceWitness],
    place: Place,
    stamp: &Stamp,
) -> Vec<Op> {
    if !deps.iter().any(|d| d.required_live) {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut seen_keys: BTreeSet<RowKey> = BTreeSet::new();
    for dep in deps {
        if !dep.required_live {
            continue;
        }
        let key = match &target {
            DepTarget::Measure(receipt) => dep_key_for_measure(&dep.key, *receipt),
            DepTarget::Index(index_key) => dep_key_for_index(&dep.key, index_key),
        };
        if !seen_keys.insert(key.clone()) {
            continue;
        }
        let entry = SourceDepEntry {
            source: dep.key.clone(),
            target: target.clone(),
            version: dep.version,
            required_live: true,
        };
        if let Ok(body) = postcard::to_allocvec(&entry) {
            out.push(Op::Put {
                key,
                row: Row::new(KIND_RUN_MEASURE_INDEX, place, *stamp, body),
            });
        }
    }
    out
}

/// Computes all `Op::Delete` invalidation ops for erased, redacted, or lost required sources in the
/// current commit, sweeping both dependent `RunMeasure` rows AND pending index entries (plus their
/// reverse index entries) atomically before any later act can reuse them.
pub(super) fn invalidation_ops(
    before: &dyn View,
    _after: &CommitView<'_>,
    lost: &LostSources,
) -> (Vec<Op>, BTreeSet<Vec<u8>>) {
    let mut deletes: BTreeSet<RowKey> = BTreeSet::new();
    let mut existing_deletes: BTreeSet<RowKey> = BTreeSet::new();
    let mut swept_indexes: BTreeSet<Vec<u8>> = BTreeSet::new();

    // 1. O(1) prefix lookup for deleted `required_live` sources.
    for source in &lost.deleted {
        if lost.erased.contains(source) || lost.redacted.contains(source) {
            continue;
        }
        for (raw_dep_key, dep_row) in before.scan(&TABLE_RUN_MEASURE_INDEX, &dep_prefix(source)) {
            let dep_key = RowKey::new(TABLE_RUN_MEASURE_INDEX, raw_dep_key);
            let Some(entry) = dep_row.read::<SourceDepEntry>() else {
                existing_deletes.insert(dep_key);
                continue;
            };
            if entry.source != *source || !entry.required_live {
                continue;
            }
            existing_deletes.insert(dep_key);
            match entry.target {
                DepTarget::Measure(receipt) => {
                    let mkey = measure_key(&receipt);
                    if let Some(mrow) = before.get(&mkey) {
                        existing_deletes.insert(mkey);
                        if let Some(stored) = super::decode_stored_measure(&mrow) {
                            for dep in &stored.measure.dependencies {
                                if dep.required_live {
                                    deletes.insert(dep_key_for_measure(&dep.key, receipt));
                                }
                            }
                        }
                    }
                }
                DepTarget::Index(idx_bytes) => {
                    swept_indexes.insert(idx_bytes.clone());
                    let ikey = RowKey::new(TABLE_RUN_MEASURE_INDEX, idx_bytes.clone());
                    if let Some(irow) = before.get(&ikey) {
                        existing_deletes.insert(ikey);
                        for dep in super::joins::sources_of_index_row(&idx_bytes, &irow) {
                            if dep.required_live {
                                deletes.insert(dep_key_for_index(&dep.key, &idx_bytes));
                            }
                        }
                    }
                }
            }
        }
    }

    // 2. On erase, redaction, or person put_out, scan local measures and pending indexes once to
    // sweep every dependent entry (including non-`required_live` served/read/changed dependencies).
    if !lost.erased.is_empty() || !lost.redacted.is_empty() {
        let affected: BTreeSet<&RowKey> = lost.erased.iter().chain(lost.redacted.iter()).collect();
        collect_affected_sweeps(
            before,
            &affected,
            &mut existing_deletes,
            &mut deletes,
            &mut swept_indexes,
        );
    }

    for key in deletes {
        if !existing_deletes.contains(&key) && before.get(&key).is_some() {
            existing_deletes.insert(key);
        }
    }
    let ops = existing_deletes
        .into_iter()
        .map(|key| Op::Delete { key })
        .collect();
    (ops, swept_indexes)
}

fn measure_matches_witness(
    measured: &RunMeasure,
    mut pred: impl FnMut(&SourceWitness) -> bool,
) -> bool {
    measured.dependencies.iter().any(&mut pred)
        || measured
            .producer_facts
            .iter()
            .any(|pf| pf.sources().iter().any(&mut pred))
}

/// A missing place cannot rule out *any* bulk read. Exact witnesses still
/// match by key and version, including those on a legacy measure.
#[derive(Default)]
struct AffectedPlaces {
    places: BTreeSet<Place>,
    any_place: bool,
}

impl AffectedPlaces {
    fn include(&mut self, row: Option<Row>) {
        if let Some(row) = row {
            self.places.insert(row.place);
        } else {
            self.any_place = true;
        }
    }

    fn matches(&self, stored: &super::StoredRunMeasure) -> bool {
        stored
            .overflow
            .as_ref()
            .is_some_and(|ov| self.any_place || ov.places.iter().any(|p| self.places.contains(p)))
    }
}

fn collect_affected_sweeps(
    before: &dyn View,
    affected: &BTreeSet<&RowKey>,
    existing_deletes: &mut BTreeSet<RowKey>,
    deletes: &mut BTreeSet<RowKey>,
    swept_indexes: &mut BTreeSet<Vec<u8>>,
) {
    let mut affected_places = AffectedPlaces::default();
    for key in affected {
        affected_places.include(before.get(key));
        any_side_target(key, |target| {
            affected_places.include(before.get(target));
            affected_places.any_place
        });
        if affected_places.any_place {
            break;
        }
    }
    for (raw_mkey, mrow) in before.scan(&TABLE_RUN_MEASURE, &[]) {
        let Some(stored) = super::decode_stored_measure(&mrow) else {
            continue;
        };
        let measured = &stored.measure;
        if measure_matches_witness(measured, |d| key_matches_affected(&d.key, affected))
            || affected_places.matches(&stored)
        {
            existing_deletes.insert(RowKey::new(TABLE_RUN_MEASURE, raw_mkey));
            for dep in &measured.dependencies {
                if dep.required_live {
                    deletes.insert(dep_key_for_measure(&dep.key, measured.receipt));
                }
            }
        }
    }

    for (raw_ikey, irow) in before.scan(&TABLE_RUN_MEASURE_INDEX, &[]) {
        if raw_ikey.first() == Some(&PREFIX_DEP) {
            match irow.read::<SourceDepEntry>() {
                None => {
                    existing_deletes.insert(RowKey::new(TABLE_RUN_MEASURE_INDEX, raw_ikey));
                }
                Some(entry) if key_matches_affected(&entry.source, affected) => {
                    existing_deletes.insert(RowKey::new(TABLE_RUN_MEASURE_INDEX, raw_ikey));
                    match entry.target {
                        DepTarget::Measure(receipt) => {
                            deletes.insert(measure_key(&receipt));
                        }
                        DepTarget::Index(idx_bytes) => {
                            swept_indexes.insert(idx_bytes.clone());
                            deletes.insert(RowKey::new(TABLE_RUN_MEASURE_INDEX, idx_bytes));
                        }
                    }
                }
                Some(_) => {}
            }
            continue;
        }
        let deps = super::joins::sources_of_index_row(&raw_ikey, &irow);
        if deps.iter().any(|d| key_matches_affected(&d.key, affected)) {
            swept_indexes.insert(raw_ikey.clone());
            existing_deletes.insert(RowKey::new(TABLE_RUN_MEASURE_INDEX, raw_ikey.clone()));
            for dep in &deps {
                if dep.required_live {
                    deletes.insert(dep_key_for_index(&dep.key, &raw_ikey));
                }
            }
        }
    }
}

/// True when `view` holds at least one measure or pending index entry depending on `key`.
/// Used by `call::held::owed_by_a_redaction` so redaction sweeps (and WAL compaction) always fire.
pub(crate) fn has_dependent_measures(view: &dyn View, key: &RowKey) -> bool {
    let matches_key = |k: &RowKey| k == key || any_side_target(k, |about| about == key);
    let key_place = view.get(key).map(|row| row.place);
    for (_, mrow) in view.scan(&TABLE_RUN_MEASURE, &[]) {
        let Some(stored) = super::decode_stored_measure(&mrow) else {
            continue;
        };
        if measure_matches_witness(&stored.measure, |d| matches_key(&d.key))
            || stored
                .overflow
                .as_ref()
                .is_some_and(|ov| key_place.is_none_or(|place| ov.places.contains(&place)))
        {
            return true;
        }
    }
    for (raw_ikey, irow) in view.scan(&TABLE_RUN_MEASURE_INDEX, &[]) {
        if raw_ikey.first() == Some(&PREFIX_DEP) {
            if let Some(entry) = irow.read::<SourceDepEntry>()
                && matches_key(&entry.source)
            {
                return true;
            }
        } else if super::joins::sources_of_index_row(&raw_ikey, &irow)
            .iter()
            .any(|d| matches_key(&d.key))
        {
            return true;
        }
    }
    false
}

/// Builds a sweep `Batch` for `tick::erase` (`sweep` and `sweep_after_redactions`) deleting every
/// remaining `RunMeasure`, pending index entry, and reverse dependency entry referencing any row in
/// `keys`, before log compaction.
pub(crate) fn sweep_erased_or_redacted(view: &dyn View, keys: &[RowKey]) -> Batch {
    if keys.is_empty() {
        return Batch::new();
    }
    let mut affected_places = AffectedPlaces::default();
    let mut status: BTreeMap<&RowKey, (bool, bool, Option<Id>)> = BTreeMap::new();
    for source in keys {
        status.entry(source).or_insert_with(|| {
            let mark = core_memory::mark_of(view, source);
            let is_erased = matches!(mark, Some(core_memory::Mark::Erased { .. }));
            let is_redacted = matches!(mark, Some(core_memory::Mark::Redacted { .. }));
            let current = view.get(source);
            let current_ver = current.as_ref().map(Row::version);
            if is_erased || is_redacted {
                affected_places
                    .include(current.or_else(|| view.get(&core_memory::mark_key_of(source))));
            }
            (is_erased, is_redacted, current_ver)
        });
    }
    let is_stale = |key: &RowKey, ver: Id, required_live: bool| -> bool {
        let check = |k: &RowKey, is_side: bool| -> bool {
            let Some(&(is_erased, is_redacted, current_ver)) = status.get(k) else {
                return false;
            };
            if is_erased {
                return true;
            }
            if is_redacted {
                return is_side || current_ver != Some(ver);
            }
            !is_side && required_live && current_ver.is_none()
        };
        check(key, false) || any_side_target(key, |about| check(about, true))
    };

    let mut deletes: BTreeSet<RowKey> = BTreeSet::new();

    for (raw_mkey, mrow) in view.scan(&TABLE_RUN_MEASURE, &[]) {
        let Some(stored) = super::decode_stored_measure(&mrow) else {
            continue;
        };
        let measured = &stored.measure;
        if measure_matches_witness(measured, |d| is_stale(&d.key, d.version, d.required_live))
            || affected_places.matches(&stored)
        {
            deletes.insert(RowKey::new(TABLE_RUN_MEASURE, raw_mkey));
            for dep in &measured.dependencies {
                if dep.required_live {
                    deletes.insert(dep_key_for_measure(&dep.key, measured.receipt));
                }
            }
        }
    }

    for (raw_ikey, irow) in view.scan(&TABLE_RUN_MEASURE_INDEX, &[]) {
        if raw_ikey.first() == Some(&PREFIX_DEP) {
            let dep_key = RowKey::new(TABLE_RUN_MEASURE_INDEX, raw_ikey);
            let Some(entry) = irow.read::<SourceDepEntry>() else {
                deletes.insert(dep_key);
                continue;
            };
            if is_stale(&entry.source, entry.version, entry.required_live) {
                deletes.insert(dep_key);
                match entry.target {
                    DepTarget::Measure(receipt) => {
                        deletes.insert(measure_key(&receipt));
                    }
                    DepTarget::Index(idx_bytes) => {
                        deletes.insert(RowKey::new(TABLE_RUN_MEASURE_INDEX, idx_bytes));
                    }
                }
            }
            continue;
        }
        let deps = super::joins::sources_of_index_row(&raw_ikey, &irow);
        if deps
            .iter()
            .any(|d| is_stale(&d.key, d.version, d.required_live))
        {
            deletes.insert(RowKey::new(TABLE_RUN_MEASURE_INDEX, raw_ikey.clone()));
            for dep in &deps {
                if dep.required_live {
                    deletes.insert(dep_key_for_index(&dep.key, &raw_ikey));
                }
            }
        }
    }

    let mut batch = Batch::new();
    for key in deletes {
        if let Some(row) = view.get(&key)
            && [TABLE_RUN_MEASURE, TABLE_RUN_MEASURE_INDEX].contains(&key.table)
        {
            batch = batch
                .expect(key.clone(), Expected::Version(row.version()))
                .delete(key);
        }
    }
    batch
}
