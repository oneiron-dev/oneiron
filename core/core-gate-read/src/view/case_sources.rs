//! Gate-private negative set over canonical `experiment.cases` / `experiment.case` rows for
//! writer-capable bound runs and their descendants.
//!
//! Reads canonical `FORM_V1` rows directly from the base [`Snapshot`] before user visibility,
//! with zero dependency on `pack-experiment-loop`. Joins `experiment.cases` and `experiment.case`
//! by the cohort `Id` and `/case/` key prefix, reads each cohort's `purpose`, `sealed`, and
//! `retired` fields and the stored `CaseRow.source` directly (never inferring a source from its
//! fingerprint), and fails closed whenever replica completeness is missing or any required cohort
//! or case membership row is missing or undecodable.

use super::BodyOf;
use crate::types::ReadState;
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_machine::settings::{KEY_RESIDENCE, residence_in_force};
use core_machine::{MachineId, MachineState};
use core_memory::keys::{entity_of_document_key, row_of_side_key};
use core_memory::marks::Mark;
use core_memory::shapes::{TABLE_CLAIM, TABLE_DOCUMENT, TABLE_EDGE, TABLE_MARK};
use core_replica::behind::Level;
use core_replica::copies::{Fullness, copy_state_row, export_fullness};
use core_replica::holding::Carriage;
use core_rows::memory::{ClaimBody, EdgeBody, TABLE_ENTITY};
use core_rows::scope::Moment;
use core_rows::store::{Row, RowKey, View};
use core_setting::{ReadAt, value_in_force};
use core_store::Snapshot;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Canonical table names and verb names of `pack-experiment-loop` (no crate dependency).
pub const TABLE_CASES: Name = Name::new("experiment.cases");
pub const TABLE_CASE: Name = Name::new("experiment.case");
pub const TABLE_CANDIDATE: Name = Name::new("experiment.candidate");
pub const TABLE_FLAG: Name = Name::new("experiment.flag");
pub const TABLE_FAMILY: Name = Name::new("experiment.family");

pub const PACK_EXPERIMENT: Name = Name::new("experiment");
pub const VERB_FORK: Name = Name::new("experiment.fork");
pub const VERB_WEAVE: Name = Name::new("experiment.weave");

const CASES_PART: &[u8] = b"/case/";
const STORED_ID_LEN: usize = 33;

/// Transport bookkeeping tables owned by `dispatch` and `loop` that carry no case content and
/// remain readable to their own carrier/seat entries even under fail-closed completeness refusal,
/// unless explicitly listed in `sticky_excluded`.
const TABLE_DISPATCH_CHILD: Name = Name::new("dispatch.child");
const TABLE_LOOP_STEP: Name = Name::new("loop.step");
const PACK_DISPATCH: Name = Name::new("dispatch");
const PACK_LOOP: Name = Name::new("loop");

/// Mirror of `pack_experiment_loop::forms::CasePurpose` pinned by compatibility tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CasePurpose {
    Development,
    HeldOut,
    Reference,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct CutAuditMirror {
    comparisons: u64,
    flagged: u32,
    gaps: u32,
    shingle_size: u32,
    threshold_per_mille: u32,
}

/// Mirror of `pack_experiment_loop::body::rows::CohortRow` pinned by compatibility tests.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct CohortMirror {
    thing: RowKey,
    purpose: CasePurpose,
    sealed: bool,
    retired: bool,
    cases: u32,
    servings: u32,
    cut_at: Moment,
    cut_by: Id,
    audit: CutAuditMirror,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    retired_at: Option<Moment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    retired_by: Option<Id>,
}

/// Mirror of `pack_experiment_loop::body::rows::CaseRow` pinned by compatibility tests.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct CaseMirror {
    source: RowKey,
    family: Id,
    label: Option<[u8; 32]>,
}

/// Mirror of `pack_experiment_loop::body::rows::FlagRow` pinned by compatibility tests.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct FlagMirror {
    member: RowKey,
    other: RowKey,
    other_cohort: Id,
    intersection: u64,
    union: u64,
}

/// Mirror of `pack_experiment_loop::body::rows::FamilyRow` pinned by compatibility tests.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct FamilyMirror {
    purpose: CasePurpose,
    cohort: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum AxisKindMirror {
    Primary,
    Floor,
    Cost,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct AxisScoredMirror {
    axis: Id,
    kind: AxisKindMirror,
    before: u32,
    after: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum CandidateStateMirror {
    Made,
    Measured,
    Ready,
    Pruned,
    Invalid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum MarkReasonMirror {
    Lost,
    Duplicate,
    Broken,
    RuleBroken,
    Withdrawn,
}

/// Mirror of `pack_experiment_loop::body::rows::CandidateRow` pinned by compatibility tests.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct CandidateMirror {
    hash: [u8; 32],
    parents: Vec<[u8; 32]>,
    version: RowKey,
    writer: Id,
    state: CandidateStateMirror,
    reason: Option<MarkReasonMirror>,
    marked_from: Option<CandidateStateMirror>,
    axes: Vec<AxisScoredMirror>,
    made_at: Moment,
}

/// Result of scanning `experiment.cases` and `experiment.case` on one [`Snapshot`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SnapshotScan {
    /// All protected case source keys discovered on this snapshot.
    pub excluded: BTreeSet<RowKey>,
    /// True when any required cohort or membership row is missing, malformed, or undecodable.
    pub incomplete: bool,
}

/// Result of scanning `experiment.candidate` on one [`Snapshot`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CandidateScan {
    /// Stored candidate writers found across all campaigns in the vault.
    pub writers: BTreeSet<Id>,
    /// True when any `experiment.candidate` row could not be decoded canonically.
    pub incomplete: bool,
}

/// Sticky writer-run exclusion configuration carried inside [`super::run_sight::RunSight`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseSourcesFilter {
    /// Source keys protected when the run (or any ancestor/prior) opened, kept sticky for the
    /// lifetime of the run even if rows are later retired, removed, or packs switched off.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub sticky_excluded: BTreeSet<RowKey>,
    /// True when completeness or membership integrity already failed closed (at opening, on an
    /// ancestor/prior, or on a partial replica missing completeness).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fail_closed: bool,
}

/// Effective negative filter evaluated against one [`Snapshot`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EffectiveCaseExclusion {
    /// Completeness or membership integrity failed: withhold all affected data rows.
    FailClosed {
        /// Keys explicitly known to be excluded (withheld even on carrier tables).
        explicit: BTreeSet<RowKey>,
    },
    /// Complete snapshot scan unioned with sticky exclusions.
    Excluded(BTreeSet<RowKey>),
}

impl EffectiveCaseExclusion {
    /// True when a source key (or its owning document entity) is excluded.
    pub fn blocks_source_key(&self, key: &RowKey) -> bool {
        match self {
            EffectiveCaseExclusion::FailClosed { .. } => true,
            EffectiveCaseExclusion::Excluded(set) => key_in_set(set, key),
        }
    }

    /// True when a lineage source row (including a claim, edge, case, or flag referencing an
    /// excluded entity/source) is excluded on `base`.
    pub fn blocks_source_row(&self, base: &dyn View, key: &RowKey) -> bool {
        if self.blocks_source_key(key) {
            return true;
        }
        let EffectiveCaseExclusion::Excluded(set) = self else {
            return true;
        };
        if set.is_empty() {
            return false;
        }
        let Some(row) = base.get(key) else {
            return false;
        };
        if key.table == TABLE_CLAIM {
            return row
                .read::<ClaimBody>()
                .is_none_or(|c| set.contains(&RowKey::by_id(TABLE_ENTITY, c.subject.0)));
        }
        if key.table == TABLE_EDGE {
            return row.read::<EdgeBody>().is_none_or(|e| {
                set.contains(&RowKey::by_id(TABLE_ENTITY, e.from.0))
                    || set.contains(&RowKey::by_id(TABLE_ENTITY, e.to.0))
            });
        }
        if key.table == TABLE_CASE {
            return row
                .read_in_form::<CaseMirror>()
                .map_or(true, |c| key_in_set(set, &c.source));
        }
        if key.table == TABLE_FLAG {
            return row.read_in_form::<FlagMirror>().map_or(true, |f| {
                key_in_set(set, &f.member) || key_in_set(set, &f.other)
            });
        }
        false
    }

    /// True when `(key, row)` must be withheld from `body` at the view boundary.
    pub fn blocks_row(&self, body: &BodyOf, key: &RowKey, row: Option<&Row>) -> bool {
        match self {
            EffectiveCaseExclusion::FailClosed { explicit } => {
                if key_in_set(explicit, key) {
                    return true;
                }
                !is_carrier_bookkeeping_row(body, key)
            }
            EffectiveCaseExclusion::Excluded(set) => {
                if set.is_empty() {
                    return false;
                }
                if key_in_set(set, key) {
                    return true;
                }
                if key.table == TABLE_CLAIM {
                    let Some(row) = row else {
                        return true;
                    };
                    let Some(claim) = row.read::<ClaimBody>() else {
                        return true;
                    };
                    return set.contains(&RowKey::by_id(TABLE_ENTITY, claim.subject.0));
                }
                if key.table == TABLE_EDGE {
                    let Some(row) = row else {
                        return true;
                    };
                    let Some(edge) = row.read::<EdgeBody>() else {
                        return true;
                    };
                    return set.contains(&RowKey::by_id(TABLE_ENTITY, edge.from.0))
                        || set.contains(&RowKey::by_id(TABLE_ENTITY, edge.to.0));
                }
                if key.table == TABLE_CASE {
                    let Some(row) = row else {
                        return true;
                    };
                    let Ok(case) = row.read_in_form::<CaseMirror>() else {
                        return true;
                    };
                    return key_in_set(set, &case.source);
                }
                if key.table == TABLE_FLAG {
                    let Some(row) = row else {
                        return true;
                    };
                    let Ok(flag) = row.read_in_form::<FlagMirror>() else {
                        return true;
                    };
                    return key_in_set(set, &flag.member) || key_in_set(set, &flag.other);
                }
                false
            }
        }
    }

    /// True when any exclusion (fail-closed or non-empty set) is in effect, so whole-facet
    /// word-index shortcuts must be disabled.
    pub fn has_any_exclusion(&self) -> bool {
        match self {
            EffectiveCaseExclusion::FailClosed { .. } => true,
            EffectiveCaseExclusion::Excluded(set) => !set.is_empty(),
        }
    }
}

fn is_carrier_bookkeeping_row(body: &BodyOf, key: &RowKey) -> bool {
    matches!(
        body,
        BodyOf::Pack(pack)
            if (*pack == PACK_DISPATCH && key.table == TABLE_DISPATCH_CHILD)
                || (*pack == PACK_LOOP && key.table == TABLE_LOOP_STEP)
    )
}

fn key_in_set(set: &BTreeSet<RowKey>, key: &RowKey) -> bool {
    if set.contains(key) {
        return true;
    }
    if key.table == TABLE_DOCUMENT
        && let Some(entity) = entity_of_document_key(key)
        && set.contains(&RowKey::by_id(TABLE_ENTITY, entity.0))
    {
        return true;
    }
    false
}

/// Evaluates [`CaseSourcesFilter`] against `base`, unioning sticky initial exclusions with the
/// live snapshot's protected case sources and failing closed on any incompleteness or corruption.
pub fn evaluate(filter: &CaseSourcesFilter, base: &Snapshot) -> EffectiveCaseExclusion {
    let scan = scan_snapshot(base);
    let mut union = filter.sticky_excluded.clone();
    union.extend(scan.excluded);
    if filter.fail_closed || scan.incomplete {
        EffectiveCaseExclusion::FailClosed { explicit: union }
    } else {
        EffectiveCaseExclusion::Excluded(union)
    }
}

/// True when this copy holds authoritative completeness over vault rows (`experiment.cases` /
/// `experiment.case`). Returns `false` on unjoined copies, partial-residence replicas (`Thin`,
/// `Shallow`, `FollowWorlds`, `RecentMonths`, `Predicted`), copies whose `machine.hold` Grant
/// does not reach the whole vault, or non-home replicas lacking a verified full compare.
pub fn replica_is_complete(read: &ReadState) -> bool {
    if !read.copy.joined {
        return false;
    }
    if copy_state_row(&read.snapshot).is_some_and(|(_, row)| !row.joined) {
        return false;
    }
    let me = MachineId(read.machine);
    let enrolled = read.folded.machine.state(&me) != MachineState::New;
    // Synthetic unrooted unit tests without enrolled machines or a storage-id row count as
    // complete only when `read.copy.joined` is true and no other machine is in the vault.
    if !enrolled
        && read.folded.machine.home().is_none()
        && read.folded.machine.everyone_in().is_empty()
        && core_rows::store::read_storage_id(&read.snapshot).is_none()
    {
        return true;
    }
    let at = ReadAt {
        machine: Some(me.0),
        ..ReadAt::default()
    };
    let level = match value_in_force(&read.snapshot, &read.tables.keys, &KEY_RESIDENCE, &at) {
        Ok(in_force) => residence_in_force(
            &in_force.value,
            &read.folded.grant,
            &me,
            read.times.authority,
        )
        .map_or(Level::Thin, |l| Level::of(l.residence())),
        Err(_) => Level::Thin,
    };
    let carries = Carriage::of_at(&read.folded.grant, me, read.times.authority);
    !matches!(
        export_fullness(&read.snapshot, &read.folded.machine, me, level, &carries),
        Fullness::NotProved(_)
    )
}

/// True when a cohort's cases are protected for a writer-capable run: every held-out and
/// reference cohort (whether pre-seal, sealed, or retired — retirement retains `purpose`), plus
/// any cohort explicitly marked `sealed`.
fn is_protected_cohort(cohort: &CohortMirror) -> bool {
    cohort.purpose != CasePurpose::Development || cohort.sealed
}

/// Parses an `experiment.case` row key `<33-byte cohort Id>/case/<33-byte row_named Id>` and
/// returns the cohort `Id` when well-formed.
fn cohort_of_case_key(key: &[u8]) -> Option<Id> {
    if key.len() != STORED_ID_LEN + CASES_PART.len() + STORED_ID_LEN {
        return None;
    }
    let (cohort_bytes, rest) = key.split_at(STORED_ID_LEN);
    let suffix = rest.strip_prefix(CASES_PART)?;
    let cohort = Id::from_stored(cohort_bytes)?;
    let _ = Id::from_stored(suffix)?;
    Some(cohort)
}

/// Counts legitimately erased/deleted `experiment.case` rows per cohort and records erased/deleted
/// `experiment.cases` cohort ids from `memory.mark`.
fn removed_experiment_marks(base: &dyn View) -> (BTreeMap<Id, usize>, BTreeSet<Id>) {
    let mut erased_cases: BTreeMap<Id, usize> = BTreeMap::new();
    let mut erased_cohorts: BTreeSet<Id> = BTreeSet::new();
    for (k, row) in base.scan(&TABLE_MARK, b"") {
        let mark_key = RowKey::new(TABLE_MARK, k);
        let Some(about) = row_of_side_key(&mark_key) else {
            continue;
        };
        let removed = matches!(
            row.read::<Mark>(),
            Some(Mark::Erased { .. } | Mark::Deleted { .. })
        );
        if !removed {
            continue;
        }
        if about.table == TABLE_CASE {
            if let Some(cohort) = cohort_of_case_key(&about.key) {
                *erased_cases.entry(cohort).or_default() += 1;
            }
        } else if about.table == TABLE_CASES
            && let Some(cohort) = Id::from_stored(&about.key)
        {
            erased_cohorts.insert(cohort);
        }
    }
    (erased_cases, erased_cohorts)
}

/// Scans `experiment.cases`, `experiment.case`, and `experiment.family` on `base` (before user
/// visibility) to compute the protected source keys and verify membership completeness.
pub fn scan_snapshot(base: &dyn View) -> SnapshotScan {
    let mut scan = SnapshotScan::default();
    let mut cohorts: BTreeMap<Id, CohortMirror> = BTreeMap::new();
    for (k, row) in base.scan(&TABLE_CASES, b"") {
        let Some(id) = Id::from_stored(&k) else {
            scan.incomplete = true;
            continue;
        };
        match row.read_in_form::<CohortMirror>() {
            Ok(cohort) => {
                cohorts.insert(id, cohort);
            }
            Err(_) => {
                scan.incomplete = true;
            }
        }
    }

    let mut present_per_cohort: BTreeMap<Id, usize> = BTreeMap::new();
    for (k, row) in base.scan(&TABLE_CASE, b"") {
        let Some(cohort_id) = cohort_of_case_key(&k) else {
            scan.incomplete = true;
            continue;
        };
        let decoded = row.read_in_form::<CaseMirror>();
        match (cohorts.get(&cohort_id), decoded) {
            (Some(cohort), Ok(case)) => {
                *present_per_cohort.entry(cohort_id).or_default() += 1;
                if is_protected_cohort(cohort) {
                    scan.excluded.insert(case.source);
                }
            }
            (Some(_), Err(_)) => {
                scan.incomplete = true;
            }
            (None, Ok(case)) => {
                // Missing required cohort row: retain the source exclusion AND fail closed.
                scan.excluded.insert(case.source);
                scan.incomplete = true;
            }
            (None, Err(_)) => {
                scan.incomplete = true;
            }
        }
    }

    // Check cohort case count completeness and non-development family references.
    let mut missing_check_needed = cohorts.iter().any(|(id, c)| {
        is_protected_cohort(c)
            && present_per_cohort.get(id).copied().unwrap_or(0) < c.cases as usize
    });
    let family_rows = base.scan(&TABLE_FAMILY, b"");
    let mut missing_family_cohorts: Vec<Id> = Vec::new();
    for (_, row) in family_rows {
        match row.read_in_form::<FamilyMirror>() {
            Ok(family) => {
                if family.purpose != CasePurpose::Development
                    && !cohorts.contains_key(&family.cohort)
                {
                    missing_family_cohorts.push(family.cohort);
                    missing_check_needed = true;
                }
            }
            Err(_) => {
                scan.incomplete = true;
            }
        }
    }

    if missing_check_needed {
        let (erased_cases, erased_cohorts) = removed_experiment_marks(base);
        for (id, cohort) in &cohorts {
            if !is_protected_cohort(cohort) {
                continue;
            }
            let present = present_per_cohort.get(id).copied().unwrap_or(0);
            let erased = erased_cases.get(id).copied().unwrap_or(0);
            if present.saturating_add(erased) < cohort.cases as usize {
                scan.incomplete = true;
            }
        }
        for cohort_id in missing_family_cohorts {
            if !erased_cohorts.contains(&cohort_id) {
                scan.incomplete = true;
            }
        }
    }

    scan
}

/// Scans `experiment.candidate` on `base` (before user visibility) to collect all recorded
/// candidate writers. Fails closed (`incomplete = true`) if any candidate row is undecodable.
pub fn scan_candidate_writers(base: &dyn View) -> CandidateScan {
    let mut out = CandidateScan::default();
    for (_, row) in base.scan(&TABLE_CANDIDATE, b"") {
        match row.read_in_form::<CandidateMirror>() {
            Ok(candidate) => {
                out.writers.insert(candidate.writer);
            }
            Err(_) => {
                out.incomplete = true;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::fingerprint::Purpose;
    use core_rows::scope::Place;
    use core_rows::store::{Batch, Change, Draft, Stamp};
    use core_store::Store;

    const P: Purpose = Purpose::new("test.case_sources");

    fn id(tag: &[u8]) -> Id {
        Id::of(P, &[tag])
    }

    fn place() -> Place {
        Place::whole_world(id(b"world"))
    }

    fn stamp() -> Stamp {
        Stamp {
            who: id(b"who"),
            when: Moment(10),
            basis: id(b"basis"),
            machine: id(b"machine"),
        }
    }

    fn case_key(cohort: Id, source_tag: &[u8]) -> RowKey {
        let mut k = cohort.to_stored().to_vec();
        k.extend_from_slice(CASES_PART);
        k.extend_from_slice(&id(source_tag).to_stored());
        RowKey::new(TABLE_CASE, k)
    }

    fn cohort_draft(
        cohort: Id,
        purpose: CasePurpose,
        sealed: bool,
        retired: bool,
        cases: u32,
    ) -> Draft {
        let row = CohortMirror {
            thing: RowKey::by_id(Name::new("memory.entity"), id(b"thing")),
            purpose,
            sealed,
            retired,
            cases,
            servings: u32::from(retired),
            cut_at: Moment(1),
            cut_by: id(b"owner"),
            audit: CutAuditMirror::default(),
            retired_at: retired.then_some(Moment(5)),
            retired_by: retired.then_some(id(b"owner")),
        };
        Draft::in_form(
            RowKey::by_id(TABLE_CASES, cohort),
            TABLE_CASES,
            place(),
            &row,
        )
        .expect("cohort encodes")
    }

    fn case_draft(cohort: Id, tag: &[u8], source: RowKey) -> Draft {
        let row = CaseMirror {
            source,
            family: id(tag),
            label: None,
        };
        Draft::in_form(case_key(cohort, tag), TABLE_CASE, place(), &row).expect("case encodes")
    }

    #[test]
    fn covers_pre_seal_sealed_retired_held_out_and_reference_but_not_development() {
        let (store, mut w) = Store::open_in_memory();
        let dev_src = RowKey::by_id(Name::new("memory.record"), id(b"dev"));
        let pre_seal_src = RowKey::by_id(Name::new("memory.record"), id(b"pre-seal"));
        let sealed_src = RowKey::by_id(Name::new("memory.entity"), id(b"sealed"));
        let retired_src = RowKey::new(Name::new("holder.item"), b"retired-plain".to_vec());
        let ref_src = RowKey::new(Name::new("holder.item"), b"ref-plain".to_vec());

        let c_dev = id(b"c-dev");
        let c_pre = id(b"c-pre");
        let c_sealed = id(b"c-sealed");
        let c_ret = id(b"c-ret");
        let c_ref = id(b"c-ref");

        let batch = Batch::new()
            .put(cohort_draft(
                c_dev,
                CasePurpose::Development,
                false,
                false,
                1,
            ))
            .put(case_draft(c_dev, b"dev", dev_src.clone()))
            .put(cohort_draft(c_pre, CasePurpose::HeldOut, false, false, 1))
            .put(case_draft(c_pre, b"pre", pre_seal_src.clone()))
            .put(cohort_draft(c_sealed, CasePurpose::HeldOut, true, false, 1))
            .put(case_draft(c_sealed, b"sealed", sealed_src.clone()))
            .put(cohort_draft(c_ret, CasePurpose::HeldOut, true, true, 1))
            .put(case_draft(c_ret, b"ret", retired_src.clone()))
            .put(cohort_draft(c_ref, CasePurpose::Reference, false, false, 1))
            .put(case_draft(c_ref, b"ref", ref_src.clone()));
        w.apply(Change::from_batch(batch, &stamp())).expect("apply");

        let scan = scan_snapshot(&store.snapshot());
        assert!(!scan.incomplete, "complete cohorts must not fail closed");
        assert!(!scan.excluded.contains(&dev_src));
        assert!(scan.excluded.contains(&pre_seal_src));
        assert!(scan.excluded.contains(&sealed_src));
        assert!(scan.excluded.contains(&retired_src));
        assert!(scan.excluded.contains(&ref_src));
    }

    #[test]
    fn missing_cohort_or_undecodable_membership_fails_closed() {
        // Case 1: orphan case row with missing cohort row.
        let (store, mut w) = Store::open_in_memory();
        let orphan_src = RowKey::by_id(Name::new("memory.record"), id(b"orphan"));
        w.apply(Change::from_batch(
            Batch::new().put(case_draft(id(b"missing-cohort"), b"o", orphan_src.clone())),
            &stamp(),
        ))
        .expect("apply");
        let scan = scan_snapshot(&store.snapshot());
        assert!(scan.incomplete, "missing cohort must fail closed");
        assert!(scan.excluded.contains(&orphan_src));

        // Case 2: undecodable cohort row.
        let (store, mut w) = Store::open_in_memory();
        w.apply(Change::from_batch(
            Batch::new().put(Draft::new(
                RowKey::by_id(TABLE_CASES, id(b"corrupt")),
                TABLE_CASES,
                place(),
                vec![0xff, 0x00, 0x01],
            )),
            &stamp(),
        ))
        .expect("apply");
        assert!(scan_snapshot(&store.snapshot()).incomplete);

        // Case 3: undecodable case row.
        let (store, mut w) = Store::open_in_memory();
        let c = id(b"c-bad-case");
        w.apply(Change::from_batch(
            Batch::new()
                .put(cohort_draft(c, CasePurpose::HeldOut, true, false, 1))
                .put(Draft::new(
                    case_key(c, b"corrupt-case"),
                    TABLE_CASE,
                    place(),
                    vec![0x01, 0xde, 0xad],
                )),
            &stamp(),
        ))
        .expect("apply");
        assert!(scan_snapshot(&store.snapshot()).incomplete);

        // Case 4: protected cohort declaring 2 cases with only 1 live case and no erase mark.
        let (store, mut w) = Store::open_in_memory();
        let c2 = id(b"c-missing-member");
        w.apply(Change::from_batch(
            Batch::new()
                .put(cohort_draft(c2, CasePurpose::HeldOut, true, false, 2))
                .put(case_draft(
                    c2,
                    b"only-one",
                    RowKey::by_id(Name::new("memory.record"), id(b"s1")),
                )),
            &stamp(),
        ))
        .expect("apply");
        assert!(scan_snapshot(&store.snapshot()).incomplete);
    }

    #[test]
    fn sticky_exclusions_persist_after_row_deletion() {
        let (store, mut w) = Store::open_in_memory();
        let src = RowKey::new(Name::new("holder.item"), b"secret-1".to_vec());
        let c = id(b"c-sticky");
        w.apply(Change::from_batch(
            Batch::new()
                .put(cohort_draft(c, CasePurpose::HeldOut, true, false, 1))
                .put(case_draft(c, b"s1", src.clone())),
            &stamp(),
        ))
        .expect("apply");
        let initial = scan_snapshot(&store.snapshot());
        assert!(!initial.incomplete);
        let filter = CaseSourcesFilter {
            sticky_excluded: initial.excluded,
            fail_closed: initial.incomplete,
        };
        // Even if the cohort and case rows vanish later, sticky exclusions remain in force.
        let (empty_store, _) = Store::open_in_memory();
        let eff = evaluate(&filter, &empty_store.snapshot());
        assert!(eff.blocks_row(&BodyOf::Pack(Name::new("holder")), &src, None));
    }

    #[test]
    fn erased_case_with_mark_is_complete_while_absent_case_without_mark_fails_closed() {
        let (store, mut w) = Store::open_in_memory();
        let c = id(b"c-erased");
        let kept_src = RowKey::by_id(Name::new("memory.record"), id(b"kept"));
        let erased_case_key = case_key(c, b"gone");
        let mark_key = core_memory::marks::mark_key_of(&erased_case_key);
        let mark = Mark::Erased {
            at: Moment(12),
            case: erased_case_key.clone(),
            stage: core_memory::life::PresenceState::ErasedCompleteOnMachine,
            detail: None,
            kind: Some(TABLE_CASE),
        };
        w.apply(Change::from_batch(
            Batch::new()
                .put(cohort_draft(c, CasePurpose::HeldOut, true, false, 2))
                .put(case_draft(c, b"kept", kept_src.clone()))
                .put(Draft::of(mark_key, TABLE_MARK, place(), &mark)),
            &stamp(),
        ))
        .expect("apply");
        let scan = scan_snapshot(&store.snapshot());
        assert!(
            !scan.incomplete,
            "legitimately erased case with Mark::Erased must not trigger false incompleteness"
        );
        assert!(scan.excluded.contains(&kept_src));
    }

    #[test]
    fn evaluate_is_monotonic_across_cut_retire_and_corruption() {
        let (store, mut w) = Store::open_in_memory();
        let s1 = RowKey::new(Name::new("holder.item"), b"s1".to_vec());
        let s2 = RowKey::new(Name::new("holder.item"), b"s2".to_vec());
        let c1 = id(b"c1");
        let c2 = id(b"c2");
        w.apply(Change::from_batch(
            Batch::new()
                .put(cohort_draft(c1, CasePurpose::HeldOut, true, false, 1))
                .put(case_draft(c1, b"s1", s1.clone())),
            &stamp(),
        ))
        .expect("apply c1");

        let mut sticky = CaseSourcesFilter {
            sticky_excluded: scan_snapshot(&store.snapshot()).excluded,
            fail_closed: false,
        };
        assert!(sticky.sticky_excluded.contains(&s1));

        // Cut a second held-out cohort and retire the first during the run.
        w.apply(Change::from_batch(
            Batch::new()
                .put(cohort_draft(c1, CasePurpose::HeldOut, true, true, 1))
                .put(cohort_draft(c2, CasePurpose::HeldOut, true, false, 1))
                .put(case_draft(c2, b"s2", s2.clone())),
            &stamp(),
        ))
        .expect("apply c2");

        let eff = evaluate(&sticky, &store.snapshot());
        match &eff {
            EffectiveCaseExclusion::Excluded(set) => {
                assert!(set.contains(&s1), "retired initial source stays excluded");
                assert!(set.contains(&s2), "mid-run cut source is newly excluded");
                sticky.sticky_excluded.extend(set.iter().cloned());
            }
            EffectiveCaseExclusion::FailClosed { .. } => panic!("unexpected fail closed"),
        }

        // Introduce an undecodable case row -> fails closed while preserving explicit keys.
        w.apply(Change::from_batch(
            Batch::new().put(Draft::new(
                case_key(c2, b"bad"),
                TABLE_CASE,
                place(),
                vec![0xff, 0x00],
            )),
            &stamp(),
        ))
        .expect("apply corrupt");
        let eff_corrupt = evaluate(&sticky, &store.snapshot());
        assert!(matches!(
            eff_corrupt,
            EffectiveCaseExclusion::FailClosed { ref explicit }
                if explicit.contains(&s1) && explicit.contains(&s2)
        ));
    }

    #[test]
    fn unjoined_replica_is_not_complete() {
        let (store, _) = Store::open_in_memory();
        let make_read = |joined: bool| ReadState {
            snapshot: store.snapshot(),
            folded: std::sync::Arc::new(crate::folded::Folded::empty()),
            tables: std::sync::Arc::new(
                core_pack::put_together(&core_pack::declaration_part(), &[]).expect("tables"),
            ),
            verbs: std::sync::Arc::new(crate::verbs::VerbTable::default()),
            copy: core_rows::replica::CopyState {
                storage: id(b"copy"),
                joined,
            },
            machine: id(b"machine"),
            times: crate::types::Times {
                recording: Moment(10),
                authority: Moment(10),
            },
        };
        assert!(!replica_is_complete(&make_read(false)));
        assert!(replica_is_complete(&make_read(true)));
    }
}
