//! Case sets: cut, seal, retire, and the read.
//!
//! PORT of `skill_optimize/eval_set.rs` and `eval_set/cohort.rs` (the rules, behind rows of the pack): the purpose
//! is given to a whole family of sources first; a sealed cohort's cases are shown to nobody; a retired cohort
//! serves nothing; a case names its source row and goes with that row's erase.

use super::rows::{self, CaseRow, CohortRow, FamilyRow, FlagRow};
use super::{Call, done, draft, stored};
use crate::forms::{AuthorArgs, CasePurpose, CaseShown, CohortRef, CohortShown, CohortState, CutAudit, NearCopy};
use crate::{keys, kinds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Batch, Row, RowKey};
use core_pack_api::Answer;

pub(crate) fn load(call: &Call, cohort: Id) -> Result<(Row, CohortRow), Refusal> {
    let row = call.own_row(&rows::cohort_key(cohort)).ok_or_else(|| Refusal::new(words::NO_SUCH_COHORT, "no cohort of that id at this place"))?;
    let cohort = stored(&row, "the cohort's row")?;
    Ok((row, cohort))
}

pub(crate) fn state_of(cohort: Id, row: &CohortRow) -> CohortState {
    CohortState { cohort, purpose: row.purpose, sealed: row.sealed, retired: row.retired, cases: row.cases, servings: row.servings }
}

/// The cohort's row, written from its target: read by the thing's readers, gone with the thing. Every write of
/// the row goes through here, so it keeps its one source.
pub(crate) fn put_cohort(call: &Call, cohort: Id, place: core_pack_api::rows::scope::Place, row: &CohortRow) -> Result<Batch, Refusal> {
    let drafted = draft(rows::cohort_key(cohort), kinds::CASES, place, row)?;
    call.core.memory().put_table_row(call.view, call.kind(&kinds::CASES), &call.writer(), drafted, &[row.thing.clone()])
}

pub(crate) fn put(call: &Call, cohort: Id, place: core_pack_api::rows::scope::Place, row: &CohortRow) -> Result<Answer, Refusal> {
    done(&state_of(cohort, row), put_cohort(call, cohort, place, row)?)
}

/// The cases of a cohort that this act's view gives, in key order: a case whose source is gone or out of the
/// reader's reach is not among them.
pub(crate) fn cases_of(call: &Call, cohort: Id) -> Result<Vec<CaseRow>, Refusal> {
    call.own_rows(&kinds::CASE, &rows::prefix_under(cohort, &[rows::CASES])).iter().map(|(_, row)| stored(row, "a case's row")).collect()
}

pub(crate) fn author(call: &Call, args: AuthorArgs) -> Result<Answer, Refusal> {
    let most = call.int(&keys::CASES_AUTHORING_MAX_CANDIDATES);
    if args.cases.len() as u64 > most {
        return Err(Refusal::new(words::TOO_MANY_CASES, format!("{} cases in one call; {} allows {most}", args.cases.len(), keys::CASES_AUTHORING_MAX_CANDIDATES)));
    }
    if args.cases.is_empty() {
        return Err(Refusal::new(words::NO_CASE_TO_CUT, "a cohort is cut from at least one case"));
    }
    // A cohort is derived from its target: the thing is read through the caller's view. One answer for a thing
    // that does not stand and for one the caller is not shown.
    if call.view.get(&args.thing).is_none() {
        return Err(Refusal::new(words::TARGET_NOT_SHOWN, "the thing this cohort is cut for does not stand at a place the caller reads"));
    }
    // A thing keeps one fixed reference cohort (old `eval_set/cohort.rs`).
    if args.purpose == CasePurpose::Reference && cohorts(call)?.iter().any(|(_, cohort)| cohort.thing == args.thing && cohort.purpose == CasePurpose::Reference) {
        return Err(Refusal::new(words::REFERENCE_ALREADY_CUT, "this thing has its reference cohort: a thing keeps one, and it is never retired"));
    }
    let cohort = rows::cohort_id(&args.thing, args.purpose, call.cx.act);
    let place = call.cx.place;
    let mut batch = Batch::new();
    let mut cut = std::collections::BTreeSet::new();
    let mut marked = std::collections::BTreeSet::new();
    for case in &args.cases {
        // The purpose is the whole family's, and it is given first: a family never serves two purposes.
        let family = rows::family_key(&args.thing, case.family);
        match call.own_row(&family) {
            Some(row) if stored::<FamilyRow>(&row, "a family's row")?.purpose != args.purpose => {
                return Err(Refusal::new(words::FAMILY_HAS_ANOTHER_PURPOSE, "a family of sources named here already has another purpose for this thing"));
            }
            Some(_) => {}
            None if marked.insert(family.clone()) => {
                let drafted = draft(family, kinds::FAMILY, place, &FamilyRow { purpose: args.purpose })?;
                batch = batch.and(call.core.memory().put_table_row(call.view, call.kind(&kinds::FAMILY), &call.writer(), drafted, &[args.thing.clone()])?);
            }
            None => {}
        }
        let key = rows::case_key(cohort, &case.source);
        if !cut.insert(key.clone()) {
            continue;
        }
        let row = CaseRow { source: case.source.clone(), family: case.family, label: case.label };
        let put = call.core.memory().put_table_row(call.view, call.kind(&kinds::CASE), &call.writer(), draft(key, kinds::CASE, place, &row)?, &[case.source.clone()])?;
        batch = batch.and(put);
    }
    let sources: Vec<RowKey> = cut.iter().filter_map(|key| args.cases.iter().find(|case| &rows::case_key(cohort, &case.source) == key).map(|case| case.source.clone())).collect();
    let (audit, flags) = near_copy_audit(call, cohort, place, &args.thing, args.purpose, &sources)?;
    batch = batch.and(flags);
    let row = CohortRow { thing: args.thing, purpose: args.purpose, sealed: false, retired: false, cases: cut.len() as u32, servings: 0, cut_at: call.cx.at, cut_by: call.cx.actor.id, audit };
    done(&state_of(cohort, &row), batch.and(put_cohort(call, cohort, place, &row)?))
}

/// The most flagged pairs one cut keeps. A ceiling that bounds what one act writes, no policy.
pub const FLAGS_KEPT_MAX: usize = 4_096;

const PURPOSE_SHINGLE: core_pack_api::base::fingerprint::Purpose = core_pack_api::base::fingerprint::Purpose::new("experiment.cut_audit.shingle");

/// The text of a case's source, read for this comparison alone: a record's text or an entity's document. `None`
/// is a gap of the audit.
fn text_of(call: &Call, source: &RowKey) -> Option<String> {
    use core_pack_api::rows::memory::{EntityId, RecordBody, TABLE_ENTITY, TABLE_RECORD};
    if source.table == TABLE_RECORD {
        call.view.get(source)?.read::<RecordBody>().map(|body| body.text)
    } else if source.table == TABLE_ENTITY {
        call.core.memory().read_document(call.view, EntityId(Id::from_stored(&source.key)?))
    } else {
        None
    }
}

/// The near-copy audit every cut commits with (old `eval_set/cut_audit.rs`): each case the cut takes against every
/// case of ANOTHER purpose for the same thing, retired cohorts too. It flags pairs for review and changes no
/// membership and no purpose; a case whose text cannot be read is a gap, never read as clean. The rows keep refs
/// and counts, never text or shingles: a flag is a row written from both sources.
fn near_copy_audit(call: &Call, cohort: Id, place: core_pack_api::rows::scope::Place, thing: &RowKey, purpose: CasePurpose, members: &[RowKey]) -> Result<(CutAudit, Batch), Refusal> {
    let (shingle_size, threshold) = (call.int(&keys::CASES_SHINGLE_SIZE), call.int(&keys::CASES_NEAR_COPY_THRESHOLD));
    let (mut others, mut cohort_of) = (Vec::new(), Vec::new());
    for (id, other) in cohorts(call)? {
        if &other.thing == thing && other.purpose != purpose {
            for case in cases_of(call, id)? {
                others.push(case.source);
                cohort_of.push(id);
            }
        }
    }
    let mut gaps = 0u32;
    let mut texts = |sources: &[RowKey], from: usize| -> Vec<(usize, Vec<String>)> {
        sources.iter().enumerate().map(|(n, source)| (from + n, text_of(call, source).map_or_else(|| { gaps += 1; Vec::new() }, |text| vec![text]))).collect()
    };
    let (member_texts, other_texts) = (texts(members, 0), texts(&others, members.len()));
    let hash = |bytes: &[u8]| u64::from_be_bytes(Id::of(PURPOSE_SHINGLE, &[bytes]).as_bytes()[..8].try_into().expect("eight bytes"));
    let (comparisons, flagged) = crate::case_cut_audit::near_copies(&member_texts, &other_texts, shingle_size as usize, threshold as u32, hash).map_err(|refusal| match refusal {
        crate::case_cut_audit::CutAuditRefusal::TooManyComparisons { members, compared, max } => Refusal::new(words::CEILING_REACHED, format!("the near-copy audit would score {members} cases of the cut against {compared} cases of other purposes, more than {max} pairs (COMPARISONS_MAX): cut in parts")),
        other => Refusal::new(words::CEILING_REACHED, format!("{} or {} is out of the audit's range ({other:?})", keys::CASES_SHINGLE_SIZE, keys::CASES_NEAR_COPY_THRESHOLD)),
    })?;
    if flagged.len() > FLAGS_KEPT_MAX {
        return Err(Refusal::new(words::CEILING_REACHED, format!("the near-copy audit flagged more than {FLAGS_KEPT_MAX} pairs (FLAGS_KEPT_MAX): cut in parts")));
    }
    let mut batch = Batch::new();
    let source_at = |n: usize| if n < members.len() { members[n].clone() } else { others[n - members.len()].clone() };
    for flag in &flagged {
        let (member, other) = (source_at(flag.member_case), source_at(flag.other_case));
        let row = FlagRow { member: member.clone(), other: other.clone(), other_cohort: cohort_of[flag.other_case - members.len()], intersection: flag.intersection, union: flag.union };
        let put = call.core.memory().put_table_row(call.view, call.kind(&kinds::FLAG), &call.writer(), draft(rows::flag_key(cohort, &member, &other), kinds::FLAG, place, &row)?, &[member, other])?;
        batch = batch.and(put);
    }
    Ok((CutAudit { comparisons, flagged: flagged.len() as u32, gaps, shingle_size: shingle_size as u32, threshold_per_mille: threshold as u32 }, batch))
}

/// A held-out or a reference cohort is sealed before it serves. A development cohort is never sealed.
pub(crate) fn seal(call: &Call, of: CohortRef) -> Result<Answer, Refusal> {
    let (row, mut cohort) = load(call, of.cohort)?;
    if cohort.purpose == CasePurpose::Development {
        return Err(Refusal::new(words::COHORT_NOT_IN_STATE, "a development cohort is shown and is not sealed"));
    }
    cohort.sealed = true;
    put(call, of.cohort, row.place, &cohort)
}

/// Every cohort row within reach, by its id, with the place it stands at. Bounded in code.
pub(crate) fn cohorts_placed(call: &Call) -> Result<Vec<(Id, CohortRow, core_pack_api::rows::scope::Place)>, Refusal> {
    let found = call.own_rows(&kinds::CASES, &[]);
    if found.len() > COHORTS_WALKED_MAX {
        return Err(Refusal::new(words::CEILING_REACHED, format!("more than {COHORTS_WALKED_MAX} cohorts (COHORTS_WALKED_MAX)")));
    }
    Ok(found.iter().filter_map(|(key, row)| Id::from_stored(key).zip(stored::<CohortRow>(row, "a cohort's row").ok()).map(|(id, cohort)| (id, cohort, row.place))).collect())
}

pub(crate) fn cohorts(call: &Call) -> Result<Vec<(Id, CohortRow)>, Refusal> {
    Ok(cohorts_placed(call)?.into_iter().map(|(id, cohort, _)| (id, cohort)).collect())
}

/// The most cohort rows one act reads to find those of a thing. A ceiling that keeps the process alive, no policy.
pub const COHORTS_WALKED_MAX: usize = 65_536;

/// A held-out cohort retires to development: it serves no more and its cases may be shown. The reference is never
/// retired, and a cohort that served nothing is not retired (old `eval_set/cohort.rs`).
pub(crate) fn retire(call: &Call, of: CohortRef) -> Result<Answer, Refusal> {
    let (row, mut cohort) = load(call, of.cohort)?;
    if cohort.purpose != CasePurpose::HeldOut {
        return Err(Refusal::new(words::COHORT_NOT_IN_STATE, "only a held-out cohort retires; the reference cohort stays"));
    }
    if cohort.servings == 0 {
        return Err(Refusal::new(words::COHORT_NOT_IN_STATE, "a cohort that served nothing is not retired"));
    }
    cohort.retired = true;
    put(call, of.cohort, row.place, &cohort)
}

/// True when the cohort's cases may be shown and measured on: development cases, and a held-out cohort that retired.
pub(crate) fn is_shown(cohort: &CohortRow) -> bool {
    cohort.purpose == CasePurpose::Development || cohort.retired
}

pub(crate) fn get(call: &Call, of: CohortRef) -> Result<CohortShown, Refusal> {
    let (_, cohort) = load(call, of.cohort)?;
    // The cases of a held-out or a reference cohort are shown to nobody, sealed or not yet.
    let cases = if is_shown(&cohort) { cases_of(call, of.cohort)?.into_iter().map(|case| CaseShown { source: case.source, family: case.family, labelled: case.label.is_some() }).collect() } else { Vec::new() };
    // A flagged pair is listed to a reader of both sources, and only while the cases of BOTH cohorts are shown: a
    // pair with a sealed case would tell which source is one.
    let mut flags = Vec::new();
    if is_shown(&cohort) {
        for (_, row) in call.own_rows(&kinds::FLAG, &rows::prefix_under(of.cohort, &[rows::FLAGS])) {
            let flag: FlagRow = stored(&row, "a flag's row")?;
            if load(call, flag.other_cohort).is_ok_and(|(_, other)| is_shown(&other)) {
                flags.push(NearCopy { member: flag.member, other: flag.other, intersection: flag.intersection, union: flag.union });
            }
        }
    }
    Ok(CohortShown { state: state_of(of.cohort, &cohort), thing: cohort.thing, cut_at: cohort.cut_at, cases, audit: cohort.audit, flags })
}
