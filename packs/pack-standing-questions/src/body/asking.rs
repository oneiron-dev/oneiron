//! Asking: `standq.ask` (each unit of a question's current version, one typed decision each), `standq.withdraw`
//! (what the asks of a version landed), and the job `standq.refresh` (the questions that are due, under the rules of
//! `refresh_plan`, a PORT of `Q/refresh/execution.rs` and `Q/refresh.rs`; the pump `Q/refresh/pump.rs` is the job).
//!
//! The typed decision is the core's `checkin.decide` (need G9), which the core does not offer yet: no unit can be
//! evaluated, so an ask lands nothing, counts every unit as not evaluated (never as a no, fix 2383) and ends in
//! `standq.not_evaluated`. A question whose decision cannot be made fails, as the old refresh failed a question whose
//! answerer could not be made, and only a failed question is held for `standq.refresh.retry` seconds (the old
//! `FAILED_REFRESH_HOLD_SECS`, `hold_failed`); a unit not evaluated is left for the next run.

use super::{StandqBody, encode, owned, put_head, reached, runs_for, schedule_head, version_of, writer};
use crate::forms::{AnswerShown, AnswerType, AnswerValue, AskAsked, AskDone, HeadRow, QuestionRow, QuestionState, RefreshDone, WithdrawAsked, Withdrawn, question_name};
use crate::refresh_plan::{RefreshInputs, RefreshTrigger, held_at, retry_at_after_failure, units_to_ask};
use crate::{keys, kinds, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{ClaimBody, EntityId, Filter, TABLE_CLAIM, claim_of_key};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, View};
use core_pack_api::{ActContext, Answer, CoreCalls};
use std::collections::BTreeSet;

/// The predicate of the answers of one version of a question: `standq.question.<id>.v<version>`.
pub fn answer_predicate(question: &EntityId, version: u32) -> Option<Name> {
    Name::parse(&format!("{}.v{version}", question_name(question))).ok()
}

/// What the decision of one unit gave. Today always `NotServed` (need G9).
enum UnitOutcome {
    NotServed,
}

/// The typed decision for one unit: the core's `checkin.decide` (need G9), which is not there to call.
fn decide(_question: &QuestionRow, _unit: &EntityId) -> UnitOutcome {
    UnitOutcome::NotServed
}

/// Asks `units` of `question` and counts what came of each; beside it, whether the question failed (its decision
/// could not be made: the unit is not evaluated, and the question is held).
fn ask_units(question: &QuestionRow, units: &[EntityId]) -> (AskDone, bool) {
    let mut done = AskDone::default();
    let mut failed = false;
    for unit in units {
        match decide(question, unit) {
            UnitOutcome::NotServed => {
                done.not_evaluated = done.not_evaluated.saturating_add(1);
                failed = true;
            }
        }
    }
    (done, failed)
}

/// A unit not evaluated ends the receipt in the sentence's own word.
fn ended_in(done: &AskDone) -> Option<Name> {
    (done.not_evaluated > 0).then_some(words::NOT_EVALUATED)
}

/// The head after a refresh of its question: a failed one waits `retry_seconds`; any other is a refresh done.
pub(crate) fn head_after_refresh(head: HeadRow, failed: bool, at: Moment, retry_seconds: u64) -> HeadRow {
    if failed { HeadRow { retry_at: Some(retry_at_after_failure(at, retry_seconds)), ..head } } else { HeadRow { last_refresh: Some(at), retry_at: None, ..head } }
}

pub(super) fn ask(_body: &StandqBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, asked: AskAsked) -> Result<Answer, Refusal> {
    let (_, head, question) = owned(cx, view, core, &asked.question)?;
    if head.state == QuestionState::Ended {
        return Err(Refusal::new(words::NOT_CURRENT, "the question is ended"));
    }
    let units = match asked.units {
        None => question.authored.units.clone(),
        Some(units) => {
            let of_version: BTreeSet<&EntityId> = question.authored.units.iter().collect();
            if let Some(stray) = units.iter().find(|unit| !of_version.contains(unit)) {
                return Err(Refusal::new(words::NOT_A_UNIT, format!("{stray} is not a unit of version {}", head.version)));
            }
            super::question::named_once(&units)?;
            units
        }
    };
    let (done, _) = ask_units(&question, &units);
    Ok(Answer { output: encode(&done), ends_in: ended_in(&done), ..Answer::default() })
}

/// The answers the act may read among the claims about each unit of a version: claims of the kind `standq.answer`,
/// read unit by unit (the claims about a unit sit under its id), never the vault's whole claim table.
fn answers_about(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, units: &[EntityId]) -> Vec<core_pack_api::rows::memory::Seen> {
    let filter = Filter { kinds: vec![kinds::ANSWER], inside: Some(cx.place), ..Filter::default() };
    units.iter().flat_map(|unit| core.memory().read_rows_after(view, &TABLE_CLAIM, &filter, &unit.id().to_stored(), None, 0)).collect()
}

/// The answers of one version the act may read: claims of the kind `standq.answer` with the version's predicate.
pub(super) fn answers_of(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, question: &EntityId, version: u32) -> Vec<AnswerShown> {
    let Some(predicate) = answer_predicate(question, version) else { return Vec::new() };
    let Ok(row) = version_of(cx, view, core, question, version) else { return Vec::new() };
    let mut shown = Vec::new();
    for seen in answers_about(cx, view, core, &row.authored.units) {
        let (Some(claim), Some((unit, id))) = (seen.row.read::<ClaimBody>(), claim_of_key(&seen.key)) else { continue };
        if claim.predicate != predicate {
            continue;
        }
        let Some(value) = value_of_text(&row.authored.answer_type, &claim.value) else { continue };
        shown.push(AnswerShown { answer: id.0, unit, version, value, at: claim.believed.from.unwrap_or(seen.row.stamp.when) });
    }
    shown
}

/// The value of an answer's text read back by the question's answer type; `None` for a text that is no such value.
pub fn value_of_text(answer_type: &AnswerType, text: &str) -> Option<AnswerValue> {
    match answer_type {
        AnswerType::YesNo => match text {
            "yes" => Some(AnswerValue::YesNo(true)),
            "no" => Some(AnswerValue::YesNo(false)),
            _ => None,
        },
        AnswerType::Choice { options } => options.iter().any(|o| o == text).then(|| AnswerValue::Choice(text.to_string())),
        AnswerType::Score { lowest, highest } => text.parse::<i64>().ok().filter(|n| (*lowest..=*highest).contains(n)).map(AnswerValue::Score),
        AnswerType::Location => text.split(',').map(|n| n.parse::<i64>().ok()).collect::<Option<Vec<_>>>().map(AnswerValue::Location),
    }
}

pub(super) fn withdraw(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, asked: WithdrawAsked) -> Result<Answer, Refusal> {
    let (_, head, _) = owned(cx, view, core, &asked.question)?;
    if asked.version == 0 || asked.version > head.version {
        return Err(super::no_such_question(&asked.question));
    }
    let Some(predicate) = answer_predicate(&asked.question, asked.version) else { return Err(super::no_such_question(&asked.question)) };
    let units = version_of(cx, view, core, &asked.question, asked.version)?.authored.units;
    let writer = writer(cx, core);
    let mut batch = Batch::new();
    let mut withdrawn = 0u32;
    for seen in answers_about(cx, view, core, &units) {
        let Some(claim) = seen.row.read::<ClaimBody>() else { continue };
        if claim.predicate != predicate || claim.belief != core_pack_api::rows::memory::BeliefState::Believed {
            continue;
        }
        batch = batch.and(core.memory().withdraw_claim(view, &writer, &seen.key)?);
        withdrawn = withdrawn.saturating_add(1);
    }
    Ok(Answer { output: encode(&Withdrawn { withdrawn }), batch, ..Answer::default() })
}

/// The job (and a call by hand at a place): each question that is due is asked again, unit by unit; a paused or ended
/// question, or one held by a failed refresh, is not. While a job's act does not run with the view of the person who
/// armed it (need G12), the job asks only the questions whose asker is an Owner and leaves the others due
/// (CHOICE[STANDQ-G3]). The same run labels open windows by the facts that came and closes those past their end (needs G112 and G81).
pub(super) fn refresh(body: &StandqBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
    let own_job = cx.is_own_act_of(&crate::PACK);
    let owners = if own_job { core.owners()? } else { Vec::new() };
    let retry_seconds = body.whole_setting(cx, &keys::REFRESH_RETRY);
    let mut done = RefreshDone::default();
    let mut batch = Batch::new();
    let none = BTreeSet::new();
    for (_, row) in view.scan(&kinds::TABLE_HEAD, b"") {
        if !reached(cx, &row) {
            continue;
        }
        let Ok(head) = row.read_in_form::<HeadRow>() else { continue };
        let schedule = schedule_head(&head);
        if held_at(&schedule, cx.at) {
            continue;
        }
        let Ok(question) = version_of(cx, view, core, &head.question, head.version) else { continue };
        if !runs_for(cx, &owners, question.asker) {
            continue;
        }
        let inputs = RefreshInputs {
            units: &question.authored.units,
            cadence: question.authored.keeping.cadence(),
            version_written_at: question.written_at,
            backfill: None,
            answered_at_head: &none,
            arrival_waiting: false,
        };
        let units: Vec<EntityId> = units_to_ask(RefreshTrigger::Schedule, &schedule, &inputs, cx.at).into_iter().map(|u| u.unit).collect();
        if units.is_empty() {
            continue;
        }
        let (asked, failed) = ask_units(&question, &units);
        done.questions = done.questions.saturating_add(1);
        done.units.landed = done.units.landed.saturating_add(asked.landed);
        done.units.not_evaluated = done.units.not_evaluated.saturating_add(asked.not_evaluated);
        let next = head_after_refresh(head, failed, cx.at, retry_seconds);
        batch = put_head(body, cx, view, core, &next, row.place, batch)?;
    }
    let (_labelled, closed, close_batch) = super::labels::sweep(body, cx, view, core, &owners)?;
    done.windows_closed = closed;
    let ends_in = ended_in(&done.units);
    Ok(Answer { output: encode(&done), batch: batch.and(close_batch), ends_in, ..Answer::default() })
}
