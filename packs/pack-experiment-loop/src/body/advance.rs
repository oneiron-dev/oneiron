//! The pack's own job: for each running campaign it confirms what was exposed and has no verdict yet, and serves a
//! ready candidate that has no standing verdict (or an unknown one) on the newest sealed held-out cohort that has
//! not retired. It does both by nested calls of `experiment.expose` and `experiment.confirm`, so the exposure is a
//! commit of its own before any case is read. A verdict "trade-off" with no pick goes to `experiment.tradeoff`:
//! with no ask yet it is asked; with an ask, its settlement is read and becomes the pick.
//!
//! REWRITE of one attempt end to end (old `skill_optimize/job.rs`) and PORT of the size of one pass (old
//! `autoreason_campaign/research/continuation/pass.rs`): 16 steps over 32 roots, the rest stays owed.

use super::rows::{self, CampaignRow, CandidateRow, CohortRow, PassRow, VerdictRow, WaitingRow, WaitingStep};
use super::{Call, campaign, done, draft, encode, stored};
use crate::forms::{Advanced, CampaignStateWord, CandidateRef, CandidateStateWord, CasePurpose, ScoreArgs, VerdictRef, VerdictWord};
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
    Held(Id),
    /// Refused: the step stays owed and the firing goes on.
    Refused,
}

/// One nested call of a verb of the pack's own. It names every row its request is made from, so one yes covers
/// those rows and no other. The pack's own act names the campaign's place; a person's call by hand stays at the
/// call's place.
fn nested<A: serde::Serialize>(call: &Call, verb: &Name, place: Place, args: &A, binds: &[RowKey]) -> Nested {
    let input = ActInput { place: call.is_own().then_some(place), args: encode(args), binds: binds.to_vec(), ..ActInput::default() }.encode();
    match call.core.call_verb(verb, &input) {
        InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => Nested::Done,
        InnerCall::Held(held) => Nested::Held(held.0),
        InnerCall::Refused(_) => Nested::Refused,
    }
}

/// The rows an exposure's request is made from: the campaign and the candidate. The cohort's row is NOT among
/// them: every serving of the cohort to a sibling writes it (its count of servings), and a yes for one candidate
/// would end with each sibling's serving. The body judges the cohort as it stands when the yes runs it (sealed,
/// not retired, servings left).
fn rows_of(args: &ScoreArgs) -> Vec<RowKey> {
    vec![rows::campaign_key(args.candidate.campaign), rows::candidate_key(args.candidate.campaign, &args.candidate.hash)]
}

fn walked<T>(found: Vec<T>, what: &str) -> Result<Vec<T>, Refusal> {
    if found.len() > ROWS_WALKED_MAX {
        return Err(Refusal::new(words::CEILING_REACHED, format!("more than {ROWS_WALKED_MAX} {what} (ROWS_WALKED_MAX)")));
    }
    Ok(found)
}

/// How a step stands before it is tried.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Standing {
    /// Never tried while the rows it binds stood as they stand.
    Fresh,
    /// Refused while the rows it binds stood as they stand: tried again only with steps nothing fresh needs.
    Refused,
    /// Held while the rows it binds stood as they stand: its ask is open or was answered; nothing is tried.
    Waits,
}

/// One step of the job: a nested call of `verb` with `args`, the rows it binds, and where its mark sits. The mark
/// holds the fingerprint of EVERY bound row's version: a change of any of them (the campaign, the candidate
/// measured again; for a confirm its cohort's cases too) ends what a yes covered, and the step is tried, and
/// asked, again. A body is not told whether an act it left held still waits (the need EXP-N2), so the mark can
/// only compare the rows: neither an exposure nor a confirm therefore binds a row that a sibling's serving writes.
struct StepOf<'a, A> {
    verb: Name,
    of: WaitingStep,
    mark: RowKey,
    mark_place: Place,
    place: Place,
    args: &'a A,
    binds: Vec<RowKey>,
}

impl<A: serde::Serialize> StepOf<'_, A> {
    fn about(&self, call: &Call) -> Id {
        rows::bound(&self.binds.iter().map(|key| call.own_row(key).map(|row| row.version())).collect::<Vec<_>>())
    }

    fn standing(&self, call: &Call) -> Result<Standing, Refusal> {
        let marked = call.own_row(&self.mark).map(|row| stored::<WaitingRow>(&row, "a waiting step's row")).transpose()?;
        Ok(match marked {
            Some(waiting) if waiting.about == self.about(call) => if waiting.held.is_some() { Standing::Waits } else { Standing::Refused },
            _ => Standing::Fresh,
        })
    }

    /// Tries the step. True when it is done; held or refused, it leaves its mark and stays owed.
    fn tried(&self, call: &Call, batch: &mut Batch) -> Result<bool, Refusal> {
        let about = self.about(call);
        let held = match nested(call, &self.verb, self.place, self.args, &self.binds) {
            Nested::Done => return Ok(true),
            Nested::Held(held) => Some(held),
            Nested::Refused => None,
        };
        let waiting = WaitingRow { step: self.of, about, at: call.cx.at, held };
        *batch = std::mem::take(batch).put(draft(self.mark.clone(), kinds::WAITING, self.mark_place, &waiting)?);
        Ok(false)
    }
}

/// The exposure or the confirm of one serving, with its mark under the cohort it serves. A confirm also names the
/// cohort's cases this act is shown: each run it starts is bound to its case's row. Like an exposure, it does NOT
/// name the cohort's row, which every sibling's serving writes: a confirm that waits for a yes stays the same step
/// while its siblings are served, and its body judges the cohort as it stands when the yes runs it.
fn serving_step<'a>(call: &Call, campaign: Id, place: Place, of: WaitingStep, args: &'a ScoreArgs, cohort_place: Place) -> StepOf<'a, ScoreArgs> {
    let verb = if of == WaitingStep::Expose { verbs::EXPOSE } else { verbs::CONFIRM };
    let mut binds = rows_of(args);
    if of == WaitingStep::Confirm {
        binds.extend(call.own_rows(&kinds::CASE, &rows::prefix_under(args.cohort, &[rows::CASES])).into_iter().map(|(key, _)| RowKey::new(kinds::CASE, key)));
    }
    StepOf { verb, of, mark: rows::waiting_serving_key(args.cohort, campaign, &args.candidate.hash, of), mark_place: cohort_place, place, args, binds }
}

/// The trade-off of one verdict, with its mark under the campaign.
fn tradeoff_step<'a>(campaign: Id, place: Place, of: &'a VerdictRef, verdict: &RowKey) -> StepOf<'a, VerdictRef> {
    StepOf { verb: verbs::TRADEOFF, of: WaitingStep::Tradeoff, mark: rows::waiting_tradeoff_key(campaign, of.verdict), mark_place: place, place, args: of, binds: vec![rows::campaign_key(campaign), verdict.clone()] }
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

/// A piece of work a pass found: a serving of a ready candidate, or a trade-off with no pick and no ask.
enum Work {
    Serve { args: ScoreArgs, cohort_place: Place, exposed: bool },
    /// `asked`: an ask of it stands; the step reads its settlement, after every fresh step.
    Tradeoff { of: VerdictRef, verdict: RowKey, asked: bool },
}

/// Auto-close a running campaign whose goal moved in place. If the goal is not shown to this call
/// (e.g. erased or archived) or `put_campaign` refuses, return an empty batch so healthy campaigns
/// in the same pass are not aborted.
fn close_if_goal_shown(call: &Call, id: Id, place: Place, stored_campaign: CampaignRow) -> Batch {
    if !campaign::goal_is_shown(call, &stored_campaign) {
        return Batch::new();
    }
    let closed = CampaignRow {
        state: CampaignStateWord::Closed,
        ..stored_campaign
    };
    campaign::put_campaign(call, id, place, &closed).unwrap_or_else(|_| Batch::new())
}

/// One pass: over every running campaign within reach, or over those named. It goes on fairly from durable
/// progress (old `autoreason_campaign/research/continuation/pass.rs`: each step is persisted on its own, a step
/// that is held or refused is not taken again as if it were new): a whole pass starts after the campaign the last
/// one stopped at; a step that waits is passed over and spends nothing; a step that was refused as the rows stand
/// is tried again only after every fresh step; and the caps, where somebody set them, count what was really tried, a
/// trade-off as a serving.
fn pass(call: &Call, only: Option<&BTreeSet<Id>>) -> Result<Answer, Refusal> {
    let max_steps = call.cap(&keys::PASS_MAX_STEPS);
    let max_roots = call.cap(&keys::PASS_MAX_ROOTS);
    // The sealed cohorts within reach, the newest first.
    let mut cohorts: Vec<(Id, CohortRow, Place)> = super::cases::cohorts_placed(call)?.into_iter().filter(|(_, cohort, _)| cohort.sealed).collect();
    cohorts.sort_by(|a, b| b.1.cut_at.cmp(&a.1.cut_at).then(a.0.cmp(&b.0)));
    let mut advanced = Advanced::default();
    let mut batch = Batch::new();
    // The running campaigns whose pin stands, in key order, from the one after the last pass's stop.
    let mut campaigns = Vec::new();
    for (key, row) in walked(call.own_rows(&kinds::CAMPAIGN, &[]), "campaigns")? {
        let (Some(id), Ok(stored_campaign)) = (Id::from_stored(&key), stored::<CampaignRow>(&row, "a campaign's row")) else { continue };
        if stored_campaign.state == CampaignStateWord::Running
            && only.is_none_or(|only| only.contains(&id))
        {
            if campaign::pin_stands(call, &stored_campaign).is_err() {
                batch = batch.and(close_if_goal_shown(call, id, row.place, stored_campaign));
            } else {
                campaigns.push((id, stored_campaign, row.place));
            }
        }
    }
    let stopped_at = call.own_row(&rows::pass_key()).and_then(|row| stored::<PassRow>(&row, "the pass's row").ok());
    if let (None, Some(stop)) = (only, stopped_at) {
        let from = campaigns.iter().position(|(id, _, _)| *id > stop.after).unwrap_or(0);
        campaigns.rotate_left(from);
    }
    advanced.campaigns = campaigns.len() as u32;
    // What there is to do, each piece with how its next step stands.
    let mut work = Vec::new();
    for (id, stored_campaign, place) in &campaigns {
        let tree = campaign::candidates(call, *id)?;
        let mut due = std::collections::BTreeMap::new();
        for candidate in &tree {
            if candidate.state != CandidateStateWord::Ready {
                continue;
            }
            let of = CandidateRef { campaign: *id, hash: candidate.hash };
            if let Some((cohort, cohort_place, exposed)) =
                next_serving(call, &of, candidate, stored_campaign, *place, &cohorts)?
            {
                let args = ScoreArgs { candidate: of, cohort };
                let serving = Work::Serve { args, cohort_place, exposed };
                if exposed {
                    // Finish an outstanding serving before spending a new one.
                    work.push((*id, *place, serving));
                } else {
                    due.insert(candidate.hash, serving);
                }
            }
        }
        for row in campaign::ranked(stored_campaign, &tree, |row| due.contains_key(&row.hash))? {
            let serving = due.remove(&row.hash).expect("ranked a due serving");
            work.push((*id, *place, serving));
        }
        // A standing verdict "trade-off" that has no pick goes to the pack's own act: with no ask yet, to the
        // ladder; with an ask, to the read of its settlement, which records the pick once one asked has answered.
        for (of, verdict, asked) in super::scoring::unsettled_tradeoffs(call, *id, stored_campaign)? {
            work.push((*id, *place, Work::Tradeoff { of, verdict, asked }));
        }
    }
    let (mut steps, mut roots) = (0u64, BTreeSet::new());
    let mut last = None;
    // Fresh steps first, in the campaigns' order; then those refused as the rows stand. One that waits is owed.
    for round in [Standing::Fresh, Standing::Refused] {
        for (id, place, piece) in &work {
            let standing = match piece {
                Work::Serve { args, cohort_place, exposed } => serving_step(call, *id, *place, if *exposed { WaitingStep::Confirm } else { WaitingStep::Expose }, args, *cohort_place).standing(call)?,
                // The read of an ask that stands is taken after every fresh step: it waits on a person's answer.
                Work::Tradeoff { of, verdict, asked } => tradeoff_step(*id, *place, of, verdict).standing(call)?.max(if *asked { Standing::Refused } else { Standing::Fresh }),
            };
            if standing != round {
                advanced.owed += u32::from(round == Standing::Fresh && standing == Standing::Waits);
                continue;
            }
            // The caps count what is really tried: a step of a campaign not yet worked in this pass is a root.
            if steps >= max_steps || (!roots.contains(id) && roots.len() as u64 >= max_roots) {
                advanced.owed += 1;
                continue;
            }
            steps += 1;
            roots.insert(*id);
            last = Some(*id);
            match piece {
                Work::Serve { args, cohort_place, exposed } => {
                    let served = *exposed || serving_step(call, *id, *place, WaitingStep::Expose, args, *cohort_place).tried(call, &mut batch)?;
                    // The confirm follows its exposure in the same step, unless it already waits.
                    let confirm = serving_step(call, *id, *place, WaitingStep::Confirm, args, *cohort_place);
                    if served && (*exposed || confirm.standing(call)? != Standing::Waits) && confirm.tried(call, &mut batch)? {
                        advanced.confirmed += 1;
                    } else {
                        advanced.owed += 1;
                    }
                }
                Work::Tradeoff { of, verdict, .. } => {
                    tradeoff_step(*id, *place, of, verdict).tried(call, &mut batch)?;
                }
            }
        }
    }
    // Durable progress of a whole pass: where it stopped, so the next one goes on after it.
    if let (None, Some(after)) = (only, last) {
        if stopped_at != Some(PassRow { after }) {
            batch = batch.put(draft(rows::pass_key(), kinds::WAITING, call.cx.place, &PassRow { after })?);
        }
    }
    done(&advanced, batch)
}

/// The cohort a ready candidate is served next, and whether its exposure is already there: first an exposure with
/// no verdict (a crash, a close or a hold came between the two acts); else, for a candidate with no standing verdict
/// or with a standing "unknown", the newest sealed held-out cohort that has not had its servings, never served it
/// and was not cut by its writer. After a verdict "unknown" only a cohort cut LATER than the one it was said on
/// is a retry (the gate's sentence 4: "exposed on a newer cohort"): an older cohort that never served it is not.
fn next_serving(call: &Call, of: &CandidateRef, candidate: &CandidateRow, campaign: &CampaignRow, place: Place, cohorts: &[(Id, CohortRow, Place)]) -> Result<Option<(Id, Place, bool)>, Refusal> {
    // A cohort of the thing that stands inside the campaign's place: the serving is an act at that place.
    let mine = || cohorts.iter().filter(|(_, cohort, at)| cohort.thing == campaign.target.thing && at.is_inside(&place)).map(|(id, cohort, at)| (id, cohort, *at));
    let has = |key: RowKey| call.own_row(&key).is_some();
    let (mut settled, mut unknown_on) = (false, None);
    for (id, cohort, at) in mine() {
        let verdict = call.own_row(&rows::verdict_key(of.campaign, &of.hash, *id));
        match verdict {
            // An exposure on a cohort that retired since gets no verdict (`experiment.confirm` refuses it).
            None if !cohort.retired && has(rows::exposure_key(*id, of.campaign, &of.hash)) => return Ok(Some((*id, at, true))),
            None => {}
            Some(row) => {
                let verdict: VerdictRow = stored(&row, "the verdict's row")?;
                settled |= !verdict.voided && verdict.word != VerdictWord::Unknown;
                if !verdict.voided && verdict.word == VerdictWord::Unknown {
                    unknown_on = unknown_on.max(Some(cohort.cut_at));
                }
            }
        }
    }
    if settled {
        return Ok(None);
    }
    let serves = |cohort: &CohortRow| cohort.purpose == CasePurpose::HeldOut && !cohort.retired && !super::cases::served_out(call, cohort) && !super::scoring::cut_by_the_writer(cohort, candidate) && unknown_on.is_none_or(|last| cohort.cut_at > last);
    Ok(mine().find(|(id, cohort, _)| serves(cohort) && !has(rows::exposure_key(**id, of.campaign, &of.hash))).map(|(id, _, at)| (*id, at, false)))
}
