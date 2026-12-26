//! Case sets: cut, seal, retire, and the read.
//!
//! PORT of `skill_optimize/eval_set.rs` and `eval_set/cohort.rs` (the rules, behind rows of the pack): the purpose
//! is given to a whole family of sources first; a sealed cohort's cases are shown to nobody; a retired cohort
//! serves nothing; a case names its source row and goes with that row's erase.

use super::rows::{self, CaseRow, CohortRow, ExposureRow, FamilyRow, FlagRow, SourceRow};
use super::{Call, done, draft, stored};
use crate::forms::{
    AuthorArgs, CasePurpose, CaseShown, CohortRef, CohortShown, CohortState, CutAudit,
    CutAuditShown, NearCopy,
};
use crate::{keys, kinds, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Batch, Row, RowKey};

pub(crate) fn load(call: &Call, cohort: Id) -> Result<(Row, CohortRow), Refusal> {
    let row = call
        .own_row(&rows::cohort_key(cohort))
        .ok_or_else(|| Refusal::new(words::NO_SUCH_COHORT, "no cohort of that id at this place"))?;
    let cohort = stored(&row, "the cohort's row")?;
    Ok((row, cohort))
}

pub(crate) fn state_of(cohort: Id, row: &CohortRow) -> CohortState {
    CohortState {
        cohort,
        purpose: row.purpose,
        sealed: row.sealed,
        retired: row.retired,
        cases: row.cases,
        servings: row.servings,
    }
}

/// The cohort's row, written from its target: read by the thing's readers, gone with the thing. Every write of
/// the row goes through here, so it keeps its one source.
pub(crate) fn put_cohort(
    call: &Call,
    cohort: Id,
    place: core_pack_api::rows::scope::Place,
    row: &CohortRow,
) -> Result<Batch, Refusal> {
    let drafted = draft(rows::cohort_key(cohort), kinds::CASES, place, row)?;
    call.core.memory().put_table_row(
        call.view,
        call.kind(&kinds::CASES),
        &call.writer(),
        drafted,
        &[row.thing.clone()],
    )
}

pub(crate) fn put(
    call: &Call,
    cohort: Id,
    place: core_pack_api::rows::scope::Place,
    row: &CohortRow,
) -> Result<Answer, Refusal> {
    done(
        &state_of(cohort, row),
        put_cohort(call, cohort, place, row)?,
    )
}

/// The cases of a cohort that this act's view gives, in key order: a case whose source is gone or out of the
/// reader's reach is not among them.
pub(crate) fn cases_of(call: &Call, cohort: Id) -> Result<Vec<CaseRow>, Refusal> {
    call.own_rows(&kinds::CASE, &rows::prefix_under(cohort, &[rows::CASES]))
        .iter()
        .map(|(_, row)| stored(row, "a case's row"))
        .collect()
}

/// The family a source already has for this thing: its own, from its first cut, else the family of a row it was
/// written from (old `eval_set.rs`, `record_case_in_txn`: a case's family is inherited, and lineage that spans
/// families is refused). Read through the view the Gate gave this act, wherever the earlier cut was made.
fn family_of_source(
    call: &Call,
    thing: &RowKey,
    source: &RowKey,
    in_batch: &std::collections::BTreeMap<RowKey, Id>,
) -> Result<Option<Id>, Refusal> {
    let recorded = |of: &RowKey| {
        if let Some(family) = in_batch.get(of).copied() {
            return Ok(Some(family));
        }
        call.view
            .get(&rows::source_key(thing, of))
            .map(|row| stored::<SourceRow>(&row, "a source's row").map(|row| row.family))
            .transpose()
    };
    if let Some(family) = recorded(source)? {
        return Ok(Some(family));
    }
    let mut inherited = None;
    for parent in call
        .core
        .memory()
        .sources_of(call.view, source)
        .map(|sources| sources.shown)
        .unwrap_or_default()
    {
        match (inherited, recorded(&parent)?) {
            (Some(family), Some(other)) if family != other => {
                return Err(Refusal::new(
                    words::SOURCE_HAS_ANOTHER_FAMILY,
                    "a source named here was written from rows of two families of sources for this thing",
                ));
            }
            (None, found) => inherited = found,
            _ => {}
        }
    }
    Ok(inherited)
}

pub(crate) fn author(call: &Call, args: AuthorArgs) -> Result<Answer, Refusal> {
    let most = call.cap(&keys::CASES_AUTHORING_MAX_CANDIDATES);
    if args.cases.len() as u64 > most {
        return Err(Refusal::new(
            words::TOO_MANY_CASES,
            format!(
                "{} cases in one call; {} allows {most}",
                args.cases.len(),
                keys::CASES_AUTHORING_MAX_CANDIDATES
            ),
        ));
    }
    if args.cases.is_empty() {
        return Err(Refusal::new(
            words::NO_CASE_TO_CUT,
            "a cohort is cut from at least one case",
        ));
    }
    // A cohort is derived from its target: the thing is read through the caller's view. One answer for a thing
    // that does not stand and for one the caller is not shown.
    if call.view.get(&args.thing).is_none() {
        return Err(Refusal::new(
            words::TARGET_NOT_SHOWN,
            "the thing this cohort is cut for does not stand at a place the caller reads",
        ));
    }
    // A thing keeps one fixed reference cohort (old `eval_set/cohort.rs`).
    if args.purpose == CasePurpose::Reference
        && cohorts(call)?.iter().any(|(_, cohort)| {
            cohort.thing == args.thing && cohort.purpose == CasePurpose::Reference
        })
    {
        return Err(Refusal::new(
            words::REFERENCE_ALREADY_CUT,
            "this thing has its reference cohort: a thing keeps one, and it is never retired",
        ));
    }
    let cohort = rows::cohort_id(&args.thing, args.purpose, call.cx.act);
    let place = call.cx.place;
    let memory = call.core.memory();
    let from_the_thing = [args.thing.clone()];
    let mut batch = Batch::new();
    let (mut sources, mut cut) = (Vec::new(), std::collections::BTreeMap::new());
    let mut marked = std::collections::BTreeSet::new();
    for case in &args.cases {
        // A source named twice is one case: it enters the list at its first naming.
        // Deduplicate before staging a family mark so a dropped duplicate entry never leaves an
        // unused family row behind.
        if cut.contains_key(&case.source) {
            continue;
        }
        // The family is the SOURCE's: the one it has, or the one of the row it was written from
        // (checking both pre-act rows and sources already accepted in this batch). A caller's other
        // id for it is refused, so no source is cut into development and held-out under two ids.
        if family_of_source(call, &args.thing, &case.source, &cut)?
            .is_some_and(|family| family != case.family)
        {
            return Err(Refusal::new(
                words::SOURCE_HAS_ANOTHER_FAMILY,
                "a source named here already has another family of sources for this thing, its own or the one of a row it was written from",
            ));
        }
        // The purpose is the whole family's, given first; and a family is cut ONCE, whole (old `eval_set/cohort.rs`,
        // `cut_members_in_txn`: a cut takes the families no earlier cohort holds). The same act run again meets
        // its own cohort.
        let family = rows::family_key(&args.thing, case.family);
        match call
            .view
            .get(&family)
            .map(|row| stored::<FamilyRow>(&row, "a family's row"))
            .transpose()?
        {
            Some(cut) if cut.purpose != args.purpose => {
                return Err(Refusal::new(
                    words::FAMILY_HAS_ANOTHER_PURPOSE,
                    "a family of sources named here already has another purpose for this thing",
                ));
            }
            Some(cut) if cut.cohort != cohort => {
                return Err(Refusal::new(
                    words::FAMILY_ALREADY_CUT,
                    "a family of sources named here was cut into an earlier cohort: a family is cut once, whole",
                ));
            }
            Some(_) => {}
            None if marked.insert(family.clone()) => {
                let drafted = draft(
                    family,
                    kinds::FAMILY,
                    place,
                    &FamilyRow {
                        purpose: args.purpose,
                        cohort,
                    },
                )?;
                batch = batch.and(memory.put_table_row(
                    call.view,
                    call.kind(&kinds::FAMILY),
                    &call.writer(),
                    drafted,
                    &from_the_thing,
                )?);
            }
            None => {}
        }
        cut.insert(case.source.clone(), case.family);
        sources.push(case.source.clone());
        let of_the_source = draft(
            rows::source_key(&args.thing, &case.source),
            kinds::SOURCE,
            place,
            &SourceRow {
                family: case.family,
            },
        )?;
        batch = batch.and(memory.put_table_row(
            call.view,
            call.kind(&kinds::SOURCE),
            &call.writer(),
            of_the_source,
            &[args.thing.clone(), case.source.clone()],
        )?);
        let row = CaseRow {
            source: case.source.clone(),
            family: case.family,
            label: case.label,
        };
        batch = batch.and(memory.put_table_row(
            call.view,
            call.kind(&kinds::CASE),
            &call.writer(),
            draft(
                rows::case_key(cohort, &case.source),
                kinds::CASE,
                place,
                &row,
            )?,
            &[case.source.clone()],
        )?);
    }
    let (audit, flags) = near_copy_audit(call, cohort, place, &args.thing, args.purpose, &sources)?;
    batch = batch.and(flags);
    let row = CohortRow {
        thing: args.thing,
        purpose: args.purpose,
        sealed: false,
        retired: false,
        cases: sources.len() as u32,
        servings: 0,
        cut_at: call.cx.at,
        cut_by: call.cx.actor.id,
        audit,
        retired_at: None,
        retired_by: None,
    };
    done(
        &state_of(cohort, &row),
        batch.and(put_cohort(call, cohort, place, &row)?),
    )
}

/// The most flagged pairs one cut keeps as rows; past it the pairs are counted and not kept. A ceiling that bounds
/// what one act writes, no policy: it refuses no cut.
pub const FLAGS_KEPT_MAX: usize = 4_096;

const PURPOSE_SHINGLE: core_pack_api::base::fingerprint::Purpose =
    core_pack_api::base::fingerprint::Purpose::new("experiment.cut_audit.shingle");

/// The text of a row of Memory's, as this act's view gives it: a record's text or an entity's document. Read for
/// the near-copy audit of a cut (`None` is a gap of the audit) and for the fingerprint of a run's output.
pub(crate) fn text_of(call: &Call, source: &RowKey) -> Option<String> {
    use core_pack_api::rows::memory::{EntityId, RecordBody, TABLE_ENTITY, TABLE_RECORD};
    if source.table == TABLE_RECORD {
        call.view
            .get(source)?
            .read::<RecordBody>()
            .map(|body| body.text)
    } else if source.table == TABLE_ENTITY {
        call.core
            .memory()
            .read_document(call.view, EntityId(Id::from_stored(&source.key)?))
    } else {
        None
    }
}

/// The near-copy audit every cut commits with (old `eval_set/cut_audit.rs`): each case the cut takes against every
/// case of ANOTHER purpose for the same thing, retired cohorts too. It flags pairs for review and changes no
/// membership and no purpose; a case whose text cannot be read is a gap, never read as clean. The rows keep refs
/// and counts, never text or shingles: a flag is a row written from both sources.
fn near_copy_audit(
    call: &Call,
    cohort: Id,
    place: core_pack_api::rows::scope::Place,
    thing: &RowKey,
    purpose: CasePurpose,
    members: &[RowKey],
) -> Result<(CutAudit, Batch), Refusal> {
    let (shingle_size, threshold) = (
        call.int(&keys::CASES_SHINGLE_SIZE),
        call.int(&keys::CASES_NEAR_COPY_THRESHOLD),
    );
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
        sources
            .iter()
            .enumerate()
            .map(|(n, source)| {
                (
                    from + n,
                    text_of(call, source).map_or_else(
                        || {
                            gaps += 1;
                            Vec::new()
                        },
                        |text| vec![text],
                    ),
                )
            })
            .collect()
    };
    let (member_texts, other_texts) = (texts(members, 0), texts(&others, members.len()));
    let hash = |bytes: &[u8]| {
        u64::from_be_bytes(
            Id::of(PURPOSE_SHINGLE, &[bytes]).as_bytes()[..8]
                .try_into()
                .expect("eight bytes"),
        )
    };
    let (comparisons, flagged, total_flagged) = crate::case_cut_audit::near_copies_bounded(
        &member_texts,
        &other_texts,
        shingle_size as usize,
        threshold as u32,
        FLAGS_KEPT_MAX,
        hash,
    )
    .map_err(|refusal| {
        Refusal::new(
            words::CEILING_REACHED,
            format!(
                "{} or {} is out of the audit's range ({refusal:?})",
                keys::CASES_SHINGLE_SIZE,
                keys::CASES_NEAR_COPY_THRESHOLD
            ),
        )
    })?;
    // A flag is for review and changes no membership: a cut with more flagged pairs than one act keeps is still
    // cut whole. Every pair is counted; the first FLAGS_KEPT_MAX, in the audit's order, are kept as rows.
    let mut batch = Batch::new();
    let source_at = |n: usize| {
        if n < members.len() {
            members[n].clone()
        } else {
            others[n - members.len()].clone()
        }
    };
    for flag in &flagged {
        let (member, other) = (source_at(flag.member_case), source_at(flag.other_case));
        let row = FlagRow {
            member: member.clone(),
            other: other.clone(),
            other_cohort: cohort_of[flag.other_case - members.len()],
            intersection: flag.intersection,
            union: flag.union,
        };
        let put = call.core.memory().put_table_row(
            call.view,
            call.kind(&kinds::FLAG),
            &call.writer(),
            draft(
                rows::flag_key(cohort, &member, &other),
                kinds::FLAG,
                place,
                &row,
            )?,
            &[member, other],
        )?;
        batch = batch.and(put);
    }
    Ok((
        CutAudit {
            comparisons,
            flagged: u32::try_from(total_flagged).unwrap_or(u32::MAX),
            gaps,
            shingle_size: shingle_size as u32,
            threshold_per_mille: threshold as u32,
        },
        batch,
    ))
}

/// A held-out or a reference cohort is sealed before it serves. A development cohort is never sealed.
pub(crate) fn seal(call: &Call, of: CohortRef) -> Result<Answer, Refusal> {
    let (row, mut cohort) = load(call, of.cohort)?;
    if cohort.purpose == CasePurpose::Development {
        return Err(Refusal::new(
            words::COHORT_NOT_IN_STATE,
            "a development cohort is shown and is not sealed",
        ));
    }
    cohort.sealed = true;
    put(call, of.cohort, row.place, &cohort)
}

/// Every cohort row within reach, by its id, with the place it stands at. Bounded in code.
pub(crate) fn cohorts_placed(
    call: &Call,
) -> Result<Vec<(Id, CohortRow, core_pack_api::rows::scope::Place)>, Refusal> {
    let found = call.own_rows(&kinds::CASES, &[]);
    if found.len() > COHORTS_WALKED_MAX {
        return Err(Refusal::new(
            words::CEILING_REACHED,
            format!("more than {COHORTS_WALKED_MAX} cohorts (COHORTS_WALKED_MAX)"),
        ));
    }
    Ok(found
        .iter()
        .filter_map(|(key, row)| {
            Id::from_stored(key)
                .zip(stored::<CohortRow>(row, "a cohort's row").ok())
                .map(|(id, cohort)| (id, cohort, row.place))
        })
        .collect())
}

pub(crate) fn cohorts(call: &Call) -> Result<Vec<(Id, CohortRow)>, Refusal> {
    Ok(cohorts_placed(call)?
        .into_iter()
        .map(|(id, cohort, _)| (id, cohort))
        .collect())
}

/// The most cohort rows one act reads to find those of a thing. A ceiling that keeps the process alive, no policy.
pub const COHORTS_WALKED_MAX: usize = 65_536;

/// True when a held-out cohort has had the servings `experiment.cohort.retire_after` allows: it takes no new one.
pub(crate) fn served_out(call: &Call, cohort: &CohortRow) -> bool {
    cohort.purpose == CasePurpose::HeldOut
        && u64::from(cohort.servings) >= call.int(&keys::COHORT_RETIRE_AFTER)
}

/// True when an exposure with no verdict can still get one: its campaign stands, is running and its pin stands,
/// and its candidate is neither pruned nor marked invalid (`experiment.confirm` refuses each of the others). A
/// campaign that is closed, or that is not there (erased; its exposures go with it, and one that is left counts
/// for nothing), strands its exposures: a cohort serves every campaign on its thing, and one campaign's end must
/// not keep it sealed for the others. A candidate's row this act is not shown says nothing, and its scoring counts
/// as outstanding. A cohort retired over a stranded exposure says no verdict on it afterwards (`confirm`). (Old
/// `skill_optimize/eval_set/cohort.rs` retires on a named author's decision with the exposure counts that author
/// read; it has no rule for an exposure without a verdict.)
fn can_still_get_a_verdict(call: &Call, exposure: &ExposureRow) -> bool {
    use crate::forms::CandidateStateWord::{Invalid, Pruned};
    let campaign = call
        .own_row(&rows::campaign_key(exposure.campaign))
        .and_then(|row| stored::<rows::CampaignRow>(&row, "a campaign's row").ok());
    let candidate = call
        .own_row(&rows::candidate_key(exposure.campaign, &exposure.candidate))
        .and_then(|row| stored::<rows::CandidateRow>(&row, "a candidate's row").ok());
    campaign.is_some_and(|campaign| {
        campaign.state == crate::forms::CampaignStateWord::Running
            && super::campaign::pin_stands(call, &campaign).is_ok()
    }) && candidate.is_none_or(|candidate| !matches!(candidate.state, Pruned | Invalid))
}

/// The servings of a cohort whose scoring is outstanding: an exposure with no verdict this act is shown, that can
/// still get one. While one stands the cohort's cases are sealed, whatever its count of servings says. An
/// exposure whose candidate was pruned or marked invalid, or whose campaign's goal moved, or whose campaign was
/// closed or is gone, is stranded and holds no cohort sealed: once the cohort has retired, `experiment.confirm` says no verdict on it.
pub(crate) fn outstanding(call: &Call, cohort: Id) -> Result<usize, Refusal> {
    let mut open = 0;
    for (_, row) in call.own_rows(
        &kinds::EXPOSURE,
        &rows::prefix_under(cohort, &[rows::EXPOSURES]),
    ) {
        let exposure: ExposureRow = stored(&row, "an exposure's row")?;
        open += usize::from(
            call.own_row(&rows::verdict_key(
                exposure.campaign,
                &exposure.candidate,
                cohort,
            ))
            .is_none()
                && can_still_get_a_verdict(call, &exposure),
        );
    }
    Ok(open)
}

/// A held-out cohort retires to development: it serves no more and its cases may be shown. The reference is never
/// retired, and a cohort that served nothing is not retired (old `eval_set/cohort.rs`). Nor is a cohort retired
/// while a scoring it was served for is outstanding: its cases would be shown before the verdict.
pub(crate) fn retire(call: &Call, of: CohortRef) -> Result<Answer, Refusal> {
    let (row, mut cohort) = load(call, of.cohort)?;
    if cohort.purpose != CasePurpose::HeldOut {
        return Err(Refusal::new(
            words::COHORT_NOT_IN_STATE,
            "only a held-out cohort retires; the reference cohort stays",
        ));
    }
    if cohort.servings == 0 {
        return Err(Refusal::new(
            words::COHORT_NOT_IN_STATE,
            "a cohort that served nothing is not retired",
        ));
    }
    // The first retirement stands: said again, the cohort is answered as it is and nothing is written over it.
    if cohort.retired {
        return done(&state_of(of.cohort, &cohort), Batch::new());
    }
    if outstanding(call, of.cohort)? > 0 {
        return Err(Refusal::new(
            words::COHORT_NOT_IN_STATE,
            "a scoring this cohort was served for has no verdict yet: experiment.confirm first, then it retires",
        ));
    }
    retire_now(call, &mut cohort);
    put(call, of.cohort, row.place, &cohort)
}

/// Marks a cohort retired with the receipt of this, its first, retirement.
pub(crate) fn retire_now(call: &Call, cohort: &mut CohortRow) {
    cohort.retired = true;
    cohort.retired_at = Some(call.cx.at);
    cohort.retired_by = Some(call.cx.actor.id);
}

/// True when the cohort's cases may be shown and measured on: development cases, and a held-out cohort that retired.
pub(crate) fn is_shown(cohort: &CohortRow) -> bool {
    cohort.purpose == CasePurpose::Development || cohort.retired
}

/// The flagged pairs of a cut that this act's view gives (a reader of both sources), each with the other case's
/// cohort.
fn flags_of(call: &Call, cohort: Id) -> Result<Vec<FlagRow>, Refusal> {
    call.own_rows(&kinds::FLAG, &rows::prefix_under(cohort, &[rows::FLAGS]))
        .iter()
        .map(|(_, row)| stored(row, "a flag's row"))
        .collect()
}

fn pair_of(flag: FlagRow) -> NearCopy {
    NearCopy {
        member: flag.member,
        other: flag.other,
        intersection: flag.intersection,
        union: flag.union,
    }
}

pub(crate) fn get(call: &Call, of: CohortRef) -> Result<CohortShown, Refusal> {
    let (_, cohort) = load(call, of.cohort)?;
    // The cases of a held-out or a reference cohort are shown to nobody, sealed or not yet.
    let cases = if is_shown(&cohort) {
        cases_of(call, of.cohort)?
            .into_iter()
            .map(|case| CaseShown {
                source: case.source,
                family: case.family,
                labelled: case.label.is_some(),
            })
            .collect()
    } else {
        Vec::new()
    };
    // A flagged pair is listed to a reader of both sources, and only while the cases of BOTH cohorts are shown: a
    // pair with a sealed case would tell which source is one.
    let mut flags = Vec::new();
    if is_shown(&cohort) {
        for flag in flags_of(call, of.cohort)? {
            if load(call, flag.other_cohort).is_ok_and(|(_, other)| is_shown(&other)) {
                flags.push(pair_of(flag));
            }
        }
    }
    // Nothing computed across the seal is shown here: of the audit this read gives the method and the count of
    // the pairs it lists. The counts against sealed cases are the assessor's (`experiment.cases.audit`).
    let audit = CutAudit {
        comparisons: 0,
        flagged: flags.len() as u32,
        gaps: 0,
        shingle_size: cohort.audit.shingle_size,
        threshold_per_mille: cohort.audit.threshold_per_mille,
    };
    Ok(CohortShown {
        state: state_of(of.cohort, &cohort),
        thing: cohort.thing,
        cut_at: cohort.cut_at,
        cases,
        audit,
        flags,
    })
}

/// The assessor's read of a cut's audit: what it computed, across the seal too, and every flagged pair whose two
/// sources the caller reads. The Gate judged the power; the body refuses the two the seal is kept from: the one
/// who cut this cohort (she chose the probe) and the writer of a candidate for its thing, unless Owner access is open
/// for this call (`CoreCalls::owner_access`). Neutral assessors do not consult Owner access.

/// Pure pre-judgement power selector for `experiment.cases.audit`.
pub(crate) fn select_audit_power(
    cx: &core_pack_api::ActContext,
    view: &dyn core_pack_api::rows::store::View,
    pick: &dyn core_pack_api::PowerSelect,
    of: CohortRef,
) -> Result<core_pack_api::PowerRequirement, Refusal> {
    use core_pack_api::PowerRequirement;
    let key = rows::cohort_key(of.cohort);
    let Some(row) = view
        .get(&key)
        .filter(|row| row.kind == kinds::CASES && row.place.is_inside(&cx.place))
    else {
        return Err(Refusal::new(
            crate::words::NO_SUCH_COHORT,
            "no cohort with that id at this place",
        ));
    };
    let cohort: CohortRow = stored(&row, "a cohort's row")?;
    let bound = vec![(key, row.version())];
    let actor = cx.actor.id;
    let excluded = cohort.cut_by == actor
        || pick.actor_in_lineage_of(cohort.cut_by)
        || super::campaign::wrote_a_candidate_for_view(cx, view, pick, &cohort.thing, actor)?;
    if excluded {
        Ok(PowerRequirement::act_power_bound(bound))
    } else {
        Ok(PowerRequirement::ordinary_bound(bound))
    }
}

pub(crate) fn audit(call: &Call, of: CohortRef) -> Result<CutAuditShown, Refusal> {
    let (_, cohort) = load(call, of.cohort)?;
    let actor = call.cx.actor.id;
    let excluded = cohort.cut_by == actor
        || call.core.actor_in_lineage_of(cohort.cut_by)
        || super::campaign::wrote_a_candidate_for(call, &cohort.thing, actor)?;
    if excluded && !call.core.grant_basis().is_granted() {
        return Err(Refusal::new(
            words::AUDIT_IS_THE_ASSESSORS,
            "what a cut's audit computed across the seal is not shown to the one who cut the cohort nor to the writer of a candidate for its thing",
        ));
    }
    Ok(CutAuditShown {
        audit: cohort.audit,
        flags: flags_of(call, of.cohort)?
            .into_iter()
            .map(pair_of)
            .collect(),
    })
}
