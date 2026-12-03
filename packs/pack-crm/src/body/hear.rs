//! The entries only the core calls beside the firing of a due entry: the hearing of `saved-query`'s changes and of
//! `mail`'s outgoing rows, and the wake of a pause with a date.
//!
//! Old code: `crates/oneiron/src/campaign/enrollment/detection.rs` (the detection pass and its baseline are
//! `saved-query`'s now; this pack reads the heard `savedquery.change`), `enrollment/audience.rs`, and the half of
//! `crates/oneiron/src/saved_query/membership.rs` (lines 5 to 26) that writes the membership. The rules kept:
//! - "entered" enrols; "left" exits only a membership the query made; a newer "entered" is a new entry into the
//!   campaign (`reconcile_intake`); an intake is taken only while the campaign is launched (`intake_open`);
//! - an epoch is an opaque id: an Entered of the epoch the membership already carries changes nothing (the same
//!   change told twice is one membership and one due send), and a Left ends only the entry of its own epoch;
//! - a change whose cause is the reader's reach (Scope) is never applied by itself: an Entered enrols nobody and
//!   a Left pauses the member with no date, for a person to look at. (The old fix 9661 held such a change only
//!   when the declared-and-granted half of the scope moved; the heard record does not say which half moved.)
//! What this job states is the pack's own word, not a person's: Memory holds it for approval, and nothing is
//! built on it (no member, no due send) until a person accepts it (`crm.proposal.accept`).

use super::rows;
use super::{Call, campaign, member, refuse, send};
use crate::declaration::leans;
use crate::forms::leans::{Cause, Change, ChangesArgs, OutgoingRowHead, Transition};
use crate::forms::{CampaignState, ChannelArg, MemberStateSeen, MemberStored, ProgramStored};
use crate::member_fold::{IntakeSource, MemberState, QueryTransition, Reconciled, reconcile_intake};
use crate::step_rules::{Lifecycle, SavedQueryIntake, intake_open};
use crate::{kinds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{EntityBody, EntityId, Filter, TABLE_ENTITY, claim_of_key};
use core_pack_api::{ActInput, Answer, HeardChanges, HeardHow, InnerCall, armed_about};
use std::collections::BTreeMap;

/// The words of a refusal of Memory's that one change passes over: the row is not there for this act, its key is
/// shut, or a person's own word stands in the way. The run goes on.
const PASSED_OVER: &[&str] = &["memory.not_shown", "memory.row_erased", "memory.id_taken", "memory.row_exists", "memory.model_over_person", "memory.source_not_shown"];

/// The most pages of one query's changes one run reads: a ceiling that keeps the process alive, no policy.
pub const CHANGE_PAGES_CEILING: usize = 1_024;
/// The rows `savedquery.changes` gives for a limit of 0, as its page publishes it.
const SAVEDQUERY_PAGE_ROWS: usize = 4_096;

/// Every program the act's view gives that draws from a saved query (from `only`, where one is named).
fn programs(call: &Call, only: Option<Id>) -> Vec<ProgramStored> {
    let filter = Filter { kinds: vec![kinds::PROGRAM], ..Filter::default() };
    let rows = call.core.memory().read_rows(call.view, &TABLE_ENTITY, &filter, 0);
    rows.into_iter().filter_map(|seen| rows::entity::<ProgramStored>(call, &kinds::PROGRAM, Id::from_stored(&seen.key.key)?)).map(|(_, _, program)| program).filter(|program| program.query.is_some() && (only.is_none() || program.query == only)).collect()
}

/// `crm.enrol`: one stretch of heard changes. Each heard change of `saved-query` says only WHICH query moved: what
/// moved is read through `saved-query`'s own read verb, as the backstop reads it. Each heard outgoing row of
/// `mail` is read AS IT STANDS through this act's view (never by how it was told: one line a row a stretch), and
/// an entry in mail's hands whose row has ended is settled from it at once.
pub(crate) fn enrol(call: &Call, input: &[u8]) -> Result<Answer, Refusal> {
    let heard = HeardChanges::read(input)?;
    let outgoing = heard.changes.iter().filter(|change| change.kind == leans::MAIL_OUTGOING).filter_map(|change| Some((Id::from_stored(&change.key.key)?, call.view.get(&change.key)?.read::<OutgoingRowHead>()?.state)));
    let ended: Vec<_> = outgoing.collect();
    let mut queries: Vec<Id> = heard.changes.iter().filter(|change| change.kind == leans::SAVEDQUERY_CHANGE && matches!(change.how, HeardHow::Written | HeardHow::Changed)).filter_map(|change| call.view.get(&change.key)?.read_in_form::<Change>().ok()).map(|told| told.query).collect();
    queries.sort();
    queries.dedup();
    let mut answer = send::settle_heard(call, &ended)?;
    for program in queries.into_iter().flat_map(|query| programs(call, Some(query))) {
        answer = take(call, &program, answer)?;
    }
    Ok(answer)
}

/// `crm.enrol.scan`: the backstop. Every program that draws from a saved query takes that query's changes.
pub(crate) fn scan(call: &Call) -> Result<Answer, Refusal> {
    let mut answer = Answer::default();
    for program in programs(call, None) {
        answer = take(call, &program, answer)?;
    }
    Ok(answer)
}

/// One page-wise read of a query's changes through `saved-query`'s own read verb, for one person or for all.
/// `None`: the query is not shown to this act, or the read is not at hand.
fn changes_of(call: &Call, query: Id, entity: Option<Id>, place: Option<core_pack_api::rows::scope::Place>) -> Result<Option<Vec<Change>>, Refusal> {
    let (mut told, mut after) = (Vec::<Change>::new(), None);
    for page in 0.. {
        if page >= CHANGE_PAGES_CEILING {
            return Err(refuse(words::INPUT_UNREADABLE, "one saved query holds more pages of changes than CHANGE_PAGES_CEILING (1,024)"));
        }
        let frame = ActInput { place, args: postcard::to_allocvec(&ChangesArgs { query, entity, after, limit: 0 }).expect("plain data"), ..ActInput::default() };
        let InnerCall::Done(bytes) = call.core.call_verb(&leans::SAVEDQUERY_CHANGES, &frame.encode()) else { return Ok(None) };
        let rows: Vec<Change> = postcard::from_bytes(&bytes).map_err(|_| refuse(words::ANSWER_UNREADABLE, "the answer of savedquery.changes does not read as the form its pack publishes"))?;
        after = rows.last().map(|change| (change.entity, change.epoch, change.id));
        let full = rows.len() >= SAVEDQUERY_PAGE_ROWS;
        told.extend(rows);
        if !full {
            break;
        }
    }
    Ok(Some(told))
}

/// True when `saved-query` shows a Left of `epoch` for this person, or does not show the query at all.
pub(crate) fn epoch_has_left(call: &Call, query: Id, person: EntityId, epoch: Id) -> Result<bool, Refusal> {
    Ok(changes_of(call, query, Some(person.0), None)?.is_none_or(|told| told.iter().any(|change| change.epoch == epoch && change.transition == Transition::Left)))
}

/// One program takes its query's changes as they stand: read whole through `saved-query`'s read verb, at the
/// campaign's place. For each person at most ONE change is applied in a run: the Left that ends the entry the
/// membership carries, else the Entered of the epoch that stands open (an Entered with no Left). An epoch is an
/// opaque id: nothing here orders two epochs.
fn take(call: &Call, program: &ProgramStored, mut answer: Answer) -> Result<Answer, Refusal> {
    let (Some(query), Ok((campaign_row, _, stored))) = (program.query, campaign::load(call, program.campaign)) else { return Ok(answer) };
    // An intake is taken only while the campaign is launched (`intake_open`).
    let lifecycle = if stored.state == CampaignState::Launched { Lifecycle::Active } else { Lifecycle::Paused };
    if !intake_open(lifecycle, lifecycle, Some(SavedQueryIntake { active: true, judged_by_hand: false })) {
        return Ok(answer);
    }
    // The pack's own job names the place of the campaign's row it read in this act. A query that is not shown,
    // or a read that is not at hand: this program takes nothing in this run.
    let Some(told) = changes_of(call, query, None, call.own_act().then_some(campaign_row.place))? else { return Ok(answer) };
    let mut by_person: BTreeMap<Id, Vec<&Change>> = BTreeMap::new();
    for change in &told {
        by_person.entry(change.entity).or_default().push(change);
    }
    for (entity, changes) in by_person {
        let standing = member::of(call, EntityId(entity), program.campaign)?;
        let carried = standing.as_ref().and_then(|member| member.effective.value.derivation.as_ref().map(|derivation| derivation.epoch));
        let left = |epoch: Id| changes.iter().find(|change| change.transition == Transition::Left && change.epoch == epoch);
        // The Left of the carried entry is taken only while that entry still runs (enrolled or paused): once it
        // has exited the member, the epoch that stands open is what is left to take (a re-entry).
        let runs = standing.as_ref().is_some_and(|member| matches!(member.state(), MemberState::Enrolled | MemberState::Paused { .. }));
        let ends_the_carried = carried.filter(|_| runs).and_then(left);
        let open = changes.iter().find(|change| change.transition == Transition::Entered && left(change.epoch).is_none());
        let Some(change) = ends_the_carried.or(open) else { continue };
        answer = match apply(call, change, program, answer.clone()) {
            Ok(after) => after,
            Err(refusal) if PASSED_OVER.contains(&refusal.word.as_str()) => answer,
            Err(refusal) => return Err(refusal),
        };
    }
    Ok(answer)
}

/// One change for one program: the membership it makes, and the first step it makes due.
fn apply(call: &Call, told: &Change, program: &ProgramStored, mut answer: Answer) -> Result<Answer, Refusal> {
    let Ok((campaign_row, _, _)) = campaign::load(call, program.campaign) else { return Ok(answer) };
    let person = EntityId(told.entity);
    let Ok((_, shown)): Result<(_, EntityBody), _> = rows::person(call, person) else { return Ok(answer) };
    // A stop anywhere forbids an enrolment by the query as it forbids one by hand.
    if told.transition == Transition::Entered && member::stopped(call, person) {
        return Ok(answer);
    }
    let before = member::of(call, person, program.campaign)?;
    let carried = before.as_ref().and_then(|member| member.effective.value.derivation.as_ref()).map(|derivation| derivation.epoch);
    let (transition, state) = match told.transition {
        // An epoch enters once.
        Transition::Entered if carried == Some(told.epoch) => return Ok(answer),
        // A change of the reader's reach enrols nobody by itself.
        Transition::Entered if told.cause == Cause::Scope => return Ok(answer),
        Transition::Entered => (QueryTransition::Entered, MemberStateSeen::Enrolled),
        // A Left ends the entry of its own epoch only.
        Transition::Left if carried != Some(told.epoch) => return Ok(answer),
        Transition::Left if told.cause == Cause::Scope => (QueryTransition::Exited, MemberStateSeen::Paused { until: None, new_trigger: false }),
        Transition::Left => (QueryTransition::Exited, MemberStateSeen::Exited),
    };
    // The channels a member of this program is reached on: each step's, with the sender that then stays.
    let mut channels: Vec<ChannelArg> = Vec::new();
    for step in program.steps.iter().filter_map(|id| campaign::step(call, *id)).map(|(_, step, _)| step) {
        if !channels.iter().any(|row| row.channel == step.channel) {
            channels.push(ChannelArg { channel: step.channel, basis_evidence: step.basis_evidence, sender: step.sender });
        }
    }
    let now = call.now_secs();
    let incoming = MemberStored { campaign: program.campaign, enrollment: told.epoch, state, channels, derivation: Some((told.query, told.epoch)), since: now };
    let source = IntakeSource::Query { query_ref: told.query, transition, detected_at: told.detected_at / 1000 };
    let mut reconciled = reconcile_intake(before.as_ref().map(|member| &member.effective), &member::value_of(&incoming), source, now);
    // A Left by a change of reach pauses where the intake rule would exit.
    if reconciled.outcome == Reconciled::Applied && transition == QueryTransition::Exited {
        reconciled.value.state = member::state_of(state);
    }
    let entered = transition == QueryTransition::Entered && reconciled.outcome == Reconciled::Applied;
    let enrollment = if entered { told.epoch } else { before.as_ref().map_or(told.epoch, |member| member.enrollment) };
    let after = member::stored(&reconciled.value, enrollment, reconciled.kept_since.unwrap_or(now));
    // Nothing moved: the same change told again writes nothing.
    if before.as_ref().is_some_and(|member| member.heads.len() == 1 && member.head().value == after) {
        return Ok(answer);
    }
    let (_, _, written, landed) = member::write_told(call, person, shown.level, campaign_row.place, before.as_ref(), &after, &told.id.to_stored())?;
    answer.batch = answer.batch.and(written);
    // A due send is made only for a membership that is believed: one that waits for a person arms nothing.
    if landed && entered && reconciled.value.state == MemberState::Enrolled {
        answer = send::arm_first(call, answer, campaign_row.place, program.campaign, person, enrollment)?.0;
    }
    Ok(answer)
}

/// `crm.member.wake`: the date of a pause has come. The member is enrolled again where the head the firing is
/// about is still the one that stands and is still paused until a date that has passed.
pub(crate) fn wake(call: &Call, input: &[u8]) -> Result<Answer, Refusal> {
    let key = armed_about(input)?;
    let (person, claim) = claim_of_key(&key).ok_or_else(|| refuse(words::NO_SUCH_ROW, "the wake is about no membership"))?;
    let Some(head) = rows::claims::<MemberStored>(call, &kinds::MEMBER, person).into_iter().find(|head| head.id == claim) else { return Ok(Answer::default()) };
    let due = matches!(head.value.state, MemberStateSeen::Paused { until: Some(until), .. } if until <= call.now_secs());
    let stands = member::of(call, person, head.value.campaign)?.is_some_and(|member| member.heads.len() == 1 && member.head().id == claim);
    if !due || !stands {
        return Ok(Answer::default());
    }
    match member::change(call, person, head.value.campaign, MemberState::Enrolled) {
        Ok(Some((_, _, batch))) => Ok(Answer { batch, ..Answer::default() }),
        Ok(None) => Ok(Answer::default()),
        Err(refusal) if PASSED_OVER.contains(&refusal.word.as_str()) => Ok(Answer::default()),
        Err(refusal) => Err(refusal),
    }
}
