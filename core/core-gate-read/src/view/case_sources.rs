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
    use crate::test_vault::{id, read, stamp, vault, world};
    use CasePurpose::*;
    use core_rows::store::{Batch, Change, Draft};
    use core_store::{Store, WriteHandle};

    fn apply(writer: &mut WriteHandle, drafts: impl IntoIterator<Item = Draft>) {
        let batch = drafts.into_iter().fold(Batch::new(), Batch::put);
        writer.apply(Change::from_batch(batch, &stamp(10))).unwrap();
    }

    fn snapshot(drafts: impl IntoIterator<Item = Draft>) -> Snapshot {
        let (store, mut writer) = Store::open_in_memory();
        apply(&mut writer, drafts);
        store.snapshot()
    }

    fn plain(label: &str) -> RowKey {
        RowKey::new(Name::new("holder.item"), label.as_bytes().to_vec())
    }

    fn cohort(label: &str, purpose: CasePurpose, sealed: bool, retired: bool, cases: u32) -> Draft {
        let row = CohortMirror {
            thing: RowKey::by_id(TABLE_ENTITY, id("thing")),
            purpose,
            sealed,
            retired,
            cases,
            servings: u32::from(retired),
            cut_at: Moment(1),
            cut_by: id("owner"),
            audit: CutAuditMirror::default(),
            retired_at: retired.then_some(Moment(5)),
            retired_by: retired.then_some(id("owner")),
        };
        let key = RowKey::by_id(TABLE_CASES, id(label));
        Draft::in_form(key, TABLE_CASES, world("world"), &row).unwrap()
    }

    fn case_key(cohort: &str, member: &str) -> RowKey {
        let mut bytes = id(cohort).to_stored().to_vec();
        bytes.extend_from_slice(b"/case/");
        bytes.extend_from_slice(&id(member).to_stored());
        RowKey::new(TABLE_CASE, bytes)
    }

    fn case(label: &str, source: &RowKey) -> Draft {
        let row = CaseMirror {
            source: source.clone(),
            family: id("member"),
            label: None,
        };
        Draft::in_form(case_key(label, "member"), TABLE_CASE, world("world"), &row).unwrap()
    }

    fn cut(label: &str, source: &RowKey) -> [Draft; 2] {
        [cohort(label, HeldOut, true, false, 1), case(label, source)]
    }

    #[test]
    fn covers_pre_seal_sealed_retired_held_out_and_reference_but_not_development() {
        let record = |tag| RowKey::by_id(Name::new("memory.record"), id(tag));
        let mut rows = vec![];
        for (label, purpose, sealed, retired, source) in [
            ("dev", Development, false, false, record("dev")),
            ("sealed-dev", Development, true, false, plain("also-sealed")),
            ("early", HeldOut, false, false, record("pre")),
            (
                "sealed",
                HeldOut,
                true,
                false,
                RowKey::by_id(TABLE_ENTITY, id("secret")),
            ),
            ("old", HeldOut, true, true, plain("retired")),
            ("ref", Reference, false, false, plain("ref")),
        ] {
            rows.push(cohort(label, purpose, sealed, retired, 1));
            rows.push(case(label, &source));
        }
        let scan = scan_snapshot(&snapshot(rows));
        assert!(!scan.incomplete);
        assert_eq!(
            scan.excluded,
            [
                record("pre"),
                RowKey::by_id(TABLE_ENTITY, id("secret")),
                plain("retired"),
                plain("ref"),
                plain("also-sealed")
            ]
            .into()
        );
    }

    #[test]
    fn missing_cohort_or_undecodable_membership_fails_closed() {
        let source = RowKey::by_id(Name::new("memory.record"), id("orphan"));
        let member = case("unknown", &source);
        let mut header = cohort("unknown", HeldOut, true, false, 1);
        let mut bad = member.clone();
        bad.body = vec![1, 0xde, 0xad];
        let invalid = snapshot([header.clone(), bad]);
        assert!(scan_snapshot(&invalid).incomplete);
        header.body = vec![0xff, 0, 1];
        assert!(scan_snapshot(&snapshot([header])).incomplete);
        let orphan = scan_snapshot(&snapshot([member]));
        assert!(orphan.incomplete);
        assert_eq!(orphan.excluded, [source].into());
    }

    #[test]
    fn sticky_exclusions_persist_after_row_deletion() {
        let source = plain("sticky");
        let initial = scan_snapshot(&snapshot(cut("cut", &source)));
        assert!(!initial.incomplete);
        let filter = CaseSourcesFilter {
            sticky_excluded: initial.excluded,
            fail_closed: false,
        };
        let (empty, _) = Store::open_in_memory();
        let eff = evaluate(&filter, &empty.snapshot());
        assert!(eff.blocks_row(&BodyOf::Pack(Name::new("holder")), &source, None));
    }

    #[test]
    fn erased_case_with_mark_is_complete_while_absent_case_without_mark_fails_closed() {
        let source = RowKey::by_id(Name::new("memory.record"), id("kept"));
        let rows = [cohort("cut", HeldOut, true, false, 2), case("cut", &source)];
        assert!(scan_snapshot(&snapshot(rows.clone())).incomplete);
        let key = case_key("cut", "gone");
        let mark_key = core_memory::marks::mark_key_of(&key);
        let mark = Mark::Erased {
            at: Moment(12),
            case: key,
            stage: core_memory::life::PresenceState::ErasedCompleteOnMachine,
            detail: None,
            kind: Some(TABLE_CASE),
        };
        let erased = Draft::of(mark_key, TABLE_MARK, world("world"), &mark);
        let scan = scan_snapshot(&snapshot(rows.into_iter().chain([erased])));
        assert!(!scan.incomplete);
        assert_eq!(scan.excluded, [source].into());
    }

    #[test]
    fn evaluate_is_monotonic_across_cut_retire_and_corruption() {
        use EffectiveCaseExclusion::{Excluded, FailClosed};
        let (a, b) = (plain("first"), plain("next"));
        let (store, mut writer) = Store::open_in_memory();
        apply(&mut writer, cut("old", &a));
        let first = scan_snapshot(&store.snapshot());
        assert!(!first.incomplete);
        assert_eq!(first.excluded, [a.clone()].into());
        let mut sticky = CaseSourcesFilter {
            sticky_excluded: first.excluded,
            fail_closed: false,
        };
        let [header, member] = cut("new", &b);
        apply(
            &mut writer,
            [cohort("old", HeldOut, true, true, 1), header, member],
        );
        let expected = BTreeSet::from([a, b]);
        assert_eq!(
            evaluate(&sticky, &store.snapshot()),
            Excluded(expected.clone())
        );
        sticky.sticky_excluded = expected.clone();
        let bad = Draft::new(
            case_key("new", "bad"),
            TABLE_CASE,
            world("world"),
            vec![0xff, 0],
        );
        apply(&mut writer, [bad]);
        assert_eq!(
            evaluate(&sticky, &store.snapshot()),
            FailClosed { explicit: expected }
        );
    }

    #[test]
    fn unjoined_replica_is_not_complete() {
        let mut state = read(&vault());
        assert!(replica_is_complete(&state));
        state.copy.joined = false;
        assert!(!replica_is_complete(&state));
    }
}
