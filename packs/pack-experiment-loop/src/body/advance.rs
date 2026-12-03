//! The pack's own job: for each running campaign it confirms what was exposed and has no verdict yet, and serves a
//! ready candidate that has no standing verdict (or an unknown one) on the newest sealed held-out cohort that has
//! not retired. It does both by nested calls of `experiment.expose` and `experiment.confirm`, so the exposure is a
//! commit of its own before any case is read. A verdict "trade-off" with no pick and no ask goes to
//! `experiment.tradeoff`.
//!
//! REWRITE of one attempt end to end (old `skill_optimize/job.rs`) and PORT of the size of one pass (old
//! `autoreason_campaign/research/continuation/pass.rs`): 16 steps over 32 roots, the rest stays owed.

use super::rows::{self, CampaignRow, CandidateRow, CohortRow, VerdictRow, WaitingRow, WaitingStep};
use super::{Call, campaign, done, draft, encode, stored};
use crate::forms::{Advanced, CampaignStateWord, CandidateRef, CandidateStateWord, CasePurpose, ScoreArgs, VerdictWord};
use crate::{keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, RowKey};
use core_pack_api::{ActInput, Answer, HeardChanges, HeardHow, InnerCall};
use std::collections::BTreeSet;

/// The most rows of one table a firing reads to find its work. A ceiling that keeps the process alive, no policy.
pub const ROWS_WALKED_MAX: usize = 65_536;

/// What a nested call came to.
enum Nested {
    Done,
    /// Held for a person's yes: the held act stands, and the yes runs it alone.
    Held,
    /// Refused: the step stays owed and the firing goes on.
    Refused,
}

/// One nested call of a verb of the pack's own. It names every row its request is made from, so one yes covers
/// those rows and no other. The pack's own act names the campaign's place; a person's call by hand stays at the
/// call's place.
fn nested<A: serde::Serialize>(call: &Call, verb: &Name, place: Place, args: &A, binds: Vec<RowKey>) -> Nested {
    let input = ActInput { place: call.is_own().then_some(place), args: encode(args), binds, ..ActInput::default() }.encode();
    match call.core.call_verb(verb, &input) {
        InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => Nested::Done,
        InnerCall::Held(_) => Nested::Held,
        InnerCall::Refused(_) => Nested::Refused,
    }
}

/// The rows a scoring call's request is made from: the campaign, the candidate, the cohort.
fn rows_of(args: &ScoreArgs) -> Vec<RowKey> {
    vec![rows::campaign_key(args.candidate.campaign), rows::candidate_key(args.candidate.campaign, &args.candidate.hash), rows::cohort_key(args.cohort)]
}

fn walked<T>(found: Vec<T>, what: &str) -> Result<Vec<T>, Refusal> {
    if found.len() > ROWS_WALKED_MAX {
        return Err(Refusal::new(words::CEILING_REACHED, format!("more than {ROWS_WALKED_MAX} {what} (ROWS_WALKED_MAX)")));
    }
    Ok(found)
}

/// One step of the job, asked at most once while the row it is about stands as it is. A step that was held leaves
/// a mark (the row's version); the job passes a marked step over, so a firing opens no second ask for it. A row
/// that changed since (a candidate measured again) is asked about again. True when the step is done.
fn step<A: serde::Serialize>(call: &Call, batch: &mut Batch, verb: &Name, of: WaitingStep, mark: (RowKey, Place), about: &RowKey, place: Place, args: &A, binds: Vec<RowKey>) -> Result<bool, Refusal> {
    let Some(version) = call.own_row(about).map(|row| row.version()) else { return Ok(false) };
    let marked = call.own_row(&mark.0).map(|row| stored::<WaitingRow>(&row, "a waiting step's row")).transpose()?;
    if marked.is_some_and(|waiting| waiting.about == version) {
        return Ok(false);
    }
    match nested(call, verb, place, args, binds) {
        Nested::Done => Ok(true),
        Nested::Refused => Ok(false),
        Nested::Held => {
            let waiting = WaitingRow { step: of, about: version, at: call.cx.at };
            *batch = std::mem::take(batch).put(draft(mark.0, kinds::WAITING, mark.1, &waiting)?);
            Ok(false)
        }
    }
}

pub(crate) fn advance(call: &Call) -> Result<Answer, Refusal> {
    pass(call, None)
}

/// The entry that hears: a candidate or a verdict of the pack's own was written or changed by an act that was not
/// the pack's. It runs the pass for the campaigns those rows are keyed under. Answering acknowledges the stretch;
/// a step that is held or refused stays owed and refuses nothing here.
pub(crate) fn heard(call: &Call, input: &[u8]) -> Result<Answer, Refusal> {
    let stretch = HeardChanges::read(input)?;
    let campaigns: BTreeSet<Id> = stretch.changes.iter().filter(|change| matches!(change.how, HeardHow::Written | HeardHow::Changed)).filter_map(|change| rows::campaign_of(&change.key)).collect();
    pass(call, Some(&campaigns))
}

/// One pass: over every running campaign within reach, or over those named.
fn pass(call: &Call, only: Option<&BTreeSet<Id>>) -> Result<Answer, Refusal> {
    let (max_steps, max_roots) = (call.int(&keys::PASS_MAX_STEPS), call.int(&keys::PASS_MAX_ROOTS));
    // The sealed cohorts within reach, the newest first.
    let mut cohorts: Vec<(Id, CohortRow, Place)> = super::cases::cohorts_placed(call)?.into_iter().filter(|(_, cohort, _)| cohort.sealed).collect();
    cohorts.sort_by(|a, b| b.1.cut_at.cmp(&a.1.cut_at).then(a.0.cmp(&b.0)));
    let mut advanced = Advanced::default();
    let mut batch = Batch::new();
    let (mut steps, mut roots) = (0u64, 0u64);
    for (key, row) in walked(call.own_rows(&kinds::CAMPAIGN, &[]), "campaigns")? {
        let (Some(id), Ok(stored_campaign)) = (Id::from_stored(&key), stored::<CampaignRow>(&row, "a campaign's row")) else { continue };
        if stored_campaign.state != CampaignStateWord::Running || only.is_some_and(|only| !only.contains(&id)) {
            continue;
        }
        // A campaign whose goal moved is served nothing: every step of it would be refused, at every firing.
        if campaign::pin_stands(call, &stored_campaign).is_err() {
            continue;
        }
        advanced.campaigns += 1;
        let mut worked = false;
        for candidate in campaign::candidates(call, id)? {
            if candidate.state != CandidateStateWord::Ready {
                continue;
            }
            let of = CandidateRef { campaign: id, hash: candidate.hash };
            let Some((cohort, cohort_place, exposed)) = next_serving(call, &of, &candidate, &stored_campaign, row.place, &cohorts)? else { continue };
            if steps >= max_steps || (!worked && roots >= max_roots) {
                advanced.owed += 1;
                continue;
            }
            if !worked {
                worked = true;
                roots += 1;
            }
            steps += 1;
            let args = ScoreArgs { candidate: of, cohort };
            let about = rows::candidate_key(id, &candidate.hash);
            let mark = |of_step| (rows::waiting_serving_key(cohort, id, &candidate.hash, of_step), cohort_place);
            let served = exposed || step(call, &mut batch, &verbs::EXPOSE, WaitingStep::Expose, mark(WaitingStep::Expose), &about, row.place, &args, rows_of(&args))?;
            if served && step(call, &mut batch, &verbs::CONFIRM, WaitingStep::Confirm, mark(WaitingStep::Confirm), &about, row.place, &args, rows_of(&args))? {
                advanced.confirmed += 1;
            } else {
                advanced.owed += 1;
            }
        }
        // A standing verdict "trade-off" that has no pick and no ask yet goes to the ladder: the pack's own act.
        for (of, verdict_key) in super::scoring::unsettled_tradeoffs(call, id, &stored_campaign)? {
            if steps >= max_steps {
                break;
            }
            steps += 1;
            let mark = (rows::waiting_tradeoff_key(id, of.verdict), row.place);
            step(call, &mut batch, &verbs::TRADEOFF, WaitingStep::Tradeoff, mark, &verdict_key, row.place, &of, vec![rows::campaign_key(id), verdict_key.clone()])?;
        }
    }
    done(&advanced, batch)
}

/// The cohort a ready candidate is served next, and whether its exposure is already there: first an exposure with
/// no verdict (a crash, a close or a hold came between the two acts); else, for a candidate with no standing verdict
/// or with a standing "unknown", the newest sealed held-out cohort that has not retired, never served it and was
/// not cut by its writer.
fn next_serving(call: &Call, of: &CandidateRef, candidate: &CandidateRow, campaign: &CampaignRow, place: Place, cohorts: &[(Id, CohortRow, Place)]) -> Result<Option<(Id, Place, bool)>, Refusal> {
    // A cohort of the thing that stands inside the campaign's place: the serving is an act at that place.
    let mine = || cohorts.iter().filter(|(_, cohort, at)| cohort.thing == campaign.target.thing && at.is_inside(&place)).map(|(id, cohort, at)| (id, cohort, *at));
    let has = |key: RowKey| call.own_row(&key).is_some();
    let mut settled = false;
    for (id, _, at) in mine() {
        let verdict = call.own_row(&rows::verdict_key(of.campaign, &of.hash, *id));
        match verdict {
            None if has(rows::exposure_key(*id, of.campaign, &of.hash)) => return Ok(Some((*id, at, true))),
            None => {}
            Some(row) => {
                let verdict: VerdictRow = stored(&row, "the verdict's row")?;
                settled |= !verdict.voided && verdict.word != VerdictWord::Unknown;
            }
        }
    }
    if settled {
        return Ok(None);
    }
    let serves = |cohort: &CohortRow| cohort.purpose == CasePurpose::HeldOut && !cohort.retired && !super::cases::served_out(call, cohort) && !super::scoring::cut_by_the_writer(cohort, candidate);
    Ok(mine().find(|(id, cohort, _)| serves(cohort) && !has(rows::exposure_key(**id, of.campaign, &of.hash))).map(|(id, _, at)| (*id, at, false)))
}
