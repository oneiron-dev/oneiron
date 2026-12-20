//! `critic.triage.make`, `critic.outcome.record` and the entry that hears `tasks.result` (PORT of the
//! triage of the old `critic.rs` and of `critic/review/outcomes.rs` and `team_outcome.rs`; REWRITE of
//! their persistence: each is a row written once beside the earlier ones, with its sources).

use super::{
    CriticBody, OUTCOME_PURPOSE, TRIAGE_PURPOSE, bounds, draft, findings_written, made_by_act,
    memory_row_at_hand, needs_anchor, output, own_id, part_key, parts_of, review_at, reviews_of,
    setting_int, triage_sources, writer,
};
use crate::declaration::EXPLORE_PER_MILLE;
use crate::forms::{
    Anchor, FindingBody, Heard, OutcomeArgs, OutcomeBody, OutcomeRecorded, OwnerVerdictArgs,
    PlacedRef, ReliabilityAnswer, ReliabilityAsked, TaskOutcome, TaskResultRow, TriageArgs,
    TriageBody, Triaged, TypeOf,
};
use crate::rules::{Read, Reliability, check_anchor, check_whole, scoring_of, triage, weights};
use crate::{keys, kinds, others, receipts, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::rows::memory::{TABLE_ENTITY, WriterClass};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, HeardChanges, HeardHow, InnerCall};
use std::collections::BTreeMap;

impl CriticBody {
    pub(super) fn triage_make(
        &self,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let (_, args): (_, TriageArgs) = self.input(&verbs::TRIAGE_MAKE, cx, input)?;
        let (review_row, review) = review_at(view, cx, &args.review)?;
        let findings: Vec<(Id, FindingBody)> = parts_of(view, &kinds::FINDING, &args.review)?;
        // A finding the caller may not read (one of its served rows is out of the caller's reach) is not left out
        // in silence: a triage of part of the findings is refused.
        check_whole(findings.len(), findings_written(view, &args.review))?;
        let reads = findings
            .iter()
            .map(|(id, body)| {
                let at = review
                    .runs
                    .iter()
                    .position(|run| run == &Some(body.run))
                    .ok_or_else(|| {
                        Refusal::new(
                            words::ROW_UNREADABLE,
                            "a finding names no run of its review",
                        )
                    })?;
                Ok(Read {
                    id: *id,
                    definition: review.critics[at].definition,
                    hard_check: review.critics[at].hard_check,
                    body,
                })
            })
            .collect::<Result<Vec<_>, Refusal>>()?;
        // Each critic's weight: `attribution.reliability` when that pack answers; "no such verb" is the normal case
        // of a vault without it, and every critic then weighs the same (CRIT-I3). Any other refusal (a power the
        // caller lacks) refuses the triage with its own word: it is not read as "not installed".
        let work_type = type_of(core, view, &review.subject)?;
        let mut rows = BTreeMap::new();
        let mut critics = Vec::new();
        for critic in &review.critics {
            if critics
                .iter()
                .any(|(definition, _)| definition == &critic.definition)
            {
                continue;
            }
            let row = reliability(core, &critic.definition, work_type)?;
            if let Some(row) = row {
                rows.insert(critic.definition, row);
            }
            critics.push((critic.definition, row));
        }
        let used = weights(&critics, setting_int(cx, &keys::EXPLORE, EXPLORE_PER_MILLE));
        let made = triage(&review.subject, &reads, &rows, &used);
        let triage_id = made_by_act(TRIAGE_PURPOSE, cx);
        let body = TriageBody {
            review: args.review,
            verdict: made.verdict,
            scores: made.scores,
            acted_on: made.acted_on,
            hard_vetoes: made.hard_vetoes,
            out_of_scope: made.out_of_scope,
            joined: made.joined,
            auto_resolved: made.auto_resolved,
            weights: used,
            work_type,
        };
        // Written from the reviewed row and from every finding it read (standing rows of the pack's own table).
        let read: Vec<Id> = findings.iter().map(|(finding, _)| *finding).collect();
        let sources = triage_sources(&review.subject, &args.review, &read);
        let row = draft(
            part_key(kinds::TRIAGE, &args.review, &triage_id),
            kinds::TRIAGE,
            review_row.place,
            &body,
        )?;
        let batch = core.memory().put_table_row_in_batch(
            view,
            self.kind(&kinds::TRIAGE),
            &writer(cx, core),
            row,
            &sources,
            &Batch::new(),
        )?;
        let out = Triaged {
            triage: triage_id,
            verdict: body.verdict,
            findings: findings.len() as u32,
            joined: body.joined.len() as u32,
        };
        Ok(Answer {
            output: output(&out),
            batch,
            ..Answer::default()
        }
        .ending_in(receipts::TRIAGED))
    }

    pub(super) fn outcome_record(
        &self,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let (_, args): (_, OutcomeArgs) = self.input(&verbs::OUTCOME_RECORD, cx, input)?;
        let (_, review) = review_at(view, cx, &args.review)?;
        check_anchor(args.anchor.as_ref(), needs_anchor(cx), &bounds(cx))?;
        // The Owner's verdict is the act of its own verb, and a task's result comes only through the feed: a field
        // of a caller's input that names either proves nothing.
        match &args.anchor {
            Some(Anchor::OwnerVerdict { .. }) => {
                return Err(Refusal::new(
                    words::INPUT_UNREADABLE,
                    format!(
                        "the Owner's verdict is recorded with {}",
                        verbs::OUTCOME_OWNER_VERDICT
                    ),
                ));
            }
            Some(Anchor::TaskResult { .. }) => {
                return Err(Refusal::new(
                    words::INPUT_UNREADABLE,
                    "a task's result anchors an outcome only through the feed of tasks.result",
                ));
            }
            // What arrives is data: a held-out run or an audit anchors only as a row of Memory's that this act is
            // shown at its place; an id that names no such row anchors nothing. One that does is stated by the
            // caller and scores none: the row proves nothing of its kind.
            Some(Anchor::HeldOutRun { run: row } | Anchor::Audit { audit: row }) => {
                if !memory_row_at_hand(view, cx, row) {
                    return Err(Refusal::new(
                        words::NO_SUCH_ANCHOR,
                        "the row named as the anchor is no row of Memory's at hand at this place",
                    ));
                }
            }
            _ => {}
        }
        let place = triage_place(view, cx, &args.review, &args.triage)?;
        let anchored = args.anchor.is_some();
        let (outcome, batch) = self.outcome(
            cx,
            view,
            core,
            (place, &review.subject),
            &args.review,
            &args.triage,
            args.held,
            args.anchor,
        )?;
        let answer = Answer {
            output: output(&OutcomeRecorded { outcome, anchored }),
            batch,
            ..Answer::default()
        };
        Ok(if anchored {
            answer.ending_in(receipts::ANCHORED)
        } else {
            answer
        })
    }

    /// `critic.outcome.owner_verdict`: the anchor is the verb the Gate judged, never a field of the input.
    pub(super) fn owner_verdict(
        &self,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let (_, args): (_, OwnerVerdictArgs) =
            self.input(&verbs::OUTCOME_OWNER_VERDICT, cx, input)?;
        // A verdict is personal testimony by the proved human writer, even when the verb is open.
        let human = cx.actor.kind == HolderKind::Person
            && core
                .memory()
                .writer()
                .is_some_and(|writer| writer.class == WriterClass::Human);
        if !human {
            return Err(Refusal::new(
                words::NOT_A_PERSON,
                format!(
                    "{} is a person's own act: an agent, a pack or a machine gives no verdict of the Owner's",
                    verbs::OUTCOME_OWNER_VERDICT
                ),
            ));
        }
        // The opening confers authority, not identity. Another body cannot testify for the judge.
        if core.called_by_a_body() || !core.owner_access().is_open() {
            return Err(Refusal::new(
                words::NOT_THE_OWNER,
                format!(
                    "{} requires a direct call with Owner access",
                    verbs::OUTCOME_OWNER_VERDICT
                ),
            ));
        }
        let (_, review) = review_at(view, cx, &args.review)?;
        let place = triage_place(view, cx, &args.review, &args.triage)?;
        let (outcome, batch) = self.outcome(
            cx,
            view,
            core,
            (place, &review.subject),
            &args.review,
            &args.triage,
            args.held,
            Some(Anchor::OwnerVerdict { by: cx.actor.id }),
        )?;
        Ok(Answer {
            output: output(&OutcomeRecorded {
                outcome,
                anchored: true,
            }),
            batch,
            ..Answer::default()
        }
        .ending_in(receipts::ANCHORED))
    }

    /// One outcome of one triage. The same settlement (triage, held, anchor) is one row: asked again it
    /// answers the row that stands and writes nothing; another settlement stands beside it.
    #[allow(clippy::too_many_arguments)]
    fn outcome(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        (place, subject): (Place, &RowKey),
        review: &Id,
        triage: &Id,
        held: bool,
        anchor: Option<Anchor>,
    ) -> Result<(Id, Batch), Refusal> {
        let settled = output(&(held, &anchor));
        let outcome = Id::of(OUTCOME_PURPOSE, &[&triage.to_stored(), &settled]);
        let key = part_key(kinds::OUTCOME, review, &outcome);
        if view.get(&key).is_some() {
            return Ok((outcome, Batch::new()));
        }
        let scoring = scoring_of(anchor.as_ref());
        let body = OutcomeBody {
            review: *review,
            triage: *triage,
            held,
            anchor,
            by: cx.actor.id,
            scoring,
        };
        let row = draft(key, kinds::OUTCOME, place, &body)?;
        // Written from the reviewed row AND the triage it settles (a standing row of the pack's own table, page 14 of
        // the core): an erase of the triage alone takes the outcome, with no body of ours.
        let sources = [subject.clone(), part_key(kinds::TRIAGE, review, triage)];
        let batch = core.memory().put_table_row_in_batch(
            view,
            self.kind(&kinds::OUTCOME),
            &writer(cx, core),
            row,
            &sources,
            &Batch::new(),
        )?;
        Ok((outcome, batch))
    }

    /// The entry that hears `tasks.result` (old `team_outcome.rs`): a task's result, Done or Failed (the old
    /// `TeamOutcome` carries `success` either way), is an outcome of every triage of every review of that task,
    /// with what the result says, and it SCORES NONE: only an Owner's verdict or a held-out run scores (old
    /// `team_outcome.rs` lines 122 to 126). The reviews come from this pack's rows, never from the settler; a
    /// change that does not read and an outcome that is refused are passed by and counted in `skipped`, and the
    /// settlement never fails on them.
    pub(super) fn outcome_heard(
        &self,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let heard = HeardChanges::read(input)?;
        let mut batch = Batch::new();
        let mut count = 0u32;
        let mut skipped = 0u32;
        // The same settlement heard twice in one stretch (written, then changed) is written once.
        let mut written = std::collections::BTreeSet::new();
        for change in heard.changes.iter().filter(|change| {
            change.kind == others::TASKS_RESULT
                && matches!(change.how, HeardHow::Written | HeardHow::Changed)
        }) {
            let Some(result) = view
                .get(&change.key)
                .and_then(|row| row.read_in_form::<TaskResultRow>().ok())
            else {
                skipped += 1;
                continue;
            };
            // The key of `tasks.result` as its names page publishes it: the task's 33 bytes, `/`, the result's own.
            let Some(result_id) = own_id(&change.key.key) else {
                skipped += 1;
                continue;
            };
            let subject = RowKey::by_id(TABLE_ENTITY, result.task);
            let anchor = Anchor::TaskResult {
                task: result.task,
                result: result_id,
                outcome: result.outcome,
                by: result.by,
                judged: result.judged,
            };
            // Only the reviews of the task that settled are read (old `team_outcome.rs`), by that task's prefix.
            for review in &reviews_of(view, &subject) {
                let Ok(triages) = parts_of::<TriageBody>(view, &kinds::TRIAGE, review) else {
                    skipped += 1;
                    continue;
                };
                for (triage, _) in triages {
                    let Some(place) = view
                        .get(&part_key(kinds::TRIAGE, review, &triage))
                        .map(|row| row.place)
                    else {
                        skipped += 1;
                        continue;
                    };
                    // Each outcome lands or fails by itself (old `team_outcome.rs`): a refused one is passed by and
                    // counted, and the stretch is acknowledged, so it is not told again at every tick.
                    let Ok((outcome, more)) = self.outcome(
                        cx,
                        view,
                        core,
                        (place, &subject),
                        review,
                        &triage,
                        result.outcome == TaskOutcome::Done,
                        Some(anchor.clone()),
                    ) else {
                        skipped += 1;
                        continue;
                    };
                    if !more.is_empty() && written.insert(outcome) {
                        count += 1;
                        batch = batch.and(more);
                    }
                }
            }
        }
        // An erase of a result is always told (VOL-HEARD-ERASE): the outcomes it anchored go with it, so nothing the
        // result said (its state, its writer, its judgement) stays in a row of this pack.
        for change in heard.changes.iter().filter(|change| {
            change.kind == others::TASKS_RESULT && matches!(change.how, HeardHow::Erased)
        }) {
            let (Some(task), Some(result_id)) = (
                change.key.key.get(..33).and_then(Id::from_stored),
                own_id(&change.key.key),
            ) else {
                skipped += 1;
                continue;
            };
            for review in &reviews_of(view, &RowKey::by_id(TABLE_ENTITY, task)) {
                let Ok(outcomes) = parts_of::<OutcomeBody>(view, &kinds::OUTCOME, review) else {
                    skipped += 1;
                    continue;
                };
                for (outcome, body) in outcomes {
                    if matches!(body.anchor, Some(Anchor::TaskResult { result, .. }) if result == result_id)
                    {
                        batch = batch.delete(part_key(kinds::OUTCOME, review, &outcome));
                    }
                }
            }
        }
        let answer = Answer {
            output: output(&Heard {
                outcomes: count,
                skipped,
            }),
            batch,
            ..Answer::default()
        };
        Ok(if count > 0 {
            answer.ending_in(receipts::ANCHORED)
        } else {
            answer
        })
    }
}

/// The place of a triage of a review at the act's place; one out of reach answers as none.
fn triage_place(
    view: &dyn View,
    cx: &ActContext,
    review: &Id,
    triage: &Id,
) -> Result<Place, Refusal> {
    view.get(&part_key(kinds::TRIAGE, review, triage))
        .filter(|row| row.place.is_inside(&cx.place))
        .map(|row| row.place)
        .ok_or_else(|| {
            Refusal::new(
                words::NO_SUCH_REVIEW,
                "no triage with that id in this review at this place",
            )
        })
}

/// The Gate's word for a verb that no installed pack declares: the one refusal that reads as "not installed".
const NO_SUCH_VERB: Name = Name::new("gate.no_such_verb");

/// The answer of a read of another pack that may not be installed: its bytes; `None` only when the Gate knows no
/// such verb; any other refusal as it is; a read held for a person or done with no answer at hand refuses with
/// `critic.read_not_at_hand` (it is not read as "not installed").
fn read_if_installed(
    core: &dyn CoreCalls,
    verb: &Name,
    frame: ActInput,
) -> Result<Option<Vec<u8>>, Refusal> {
    match core.call_verb(verb, &frame.encode()) {
        InnerCall::Done(bytes) => Ok(Some(bytes)),
        InnerCall::Refused(refusal) if refusal.word == NO_SUCH_VERB => Ok(None),
        InnerCall::Refused(refusal) => Err(refusal),
        InnerCall::Held(_) => Err(Refusal::new(
            words::READ_NOT_AT_HAND,
            format!("{verb} is held for a person's answer"),
        )),
        InnerCall::DoneNotAtHand(_) => Err(Refusal::new(
            words::READ_NOT_AT_HAND,
            format!("{verb} is done and its answer is not at hand"),
        )),
    }
}

/// What `outcome-attribution` knows of one critic, when that pack is installed and answers.
// NAMES[outcome-attribution]: the question and the answer built against its brief.
fn reliability(
    core: &dyn CoreCalls,
    definition: &Id,
    work_type: Option<Id>,
) -> Result<Option<Reliability>, Refusal> {
    let frame = ActInput {
        args: output(&ReliabilityAsked {
            executor: *definition,
            work_type,
        }),
        ..ActInput::default()
    };
    let answer = read_if_installed(core, &others::ATTRIBUTION_RELIABILITY, frame)?
        .and_then(|bytes| postcard::from_bytes::<ReliabilityAnswer>(&bytes).ok());
    Ok(answer
        .filter(|a| a.alpha_milli > 0 && a.beta_milli > 0)
        .map(|a| Reliability {
            alpha: a.alpha_milli as f64 / 1000.0,
            beta: a.beta_milli as f64 / 1000.0,
            runs: a.runs,
        }))
}

/// The type of the reviewed work, when `task-types` is installed and placed it: `tasktype.of` at the reviewed row's
/// place. "No such verb" and no placement read as no type.
fn type_of(core: &dyn CoreCalls, view: &dyn View, subject: &RowKey) -> Result<Option<Id>, Refusal> {
    let Some(place) = view.get(subject).map(|row| row.place) else {
        return Ok(None);
    };
    let frame = ActInput {
        place: Some(place),
        args: output(&PlacedRef {
            placed: subject.clone(),
        }),
        ..ActInput::default()
    };
    let answer = read_if_installed(core, &others::TASKTYPE_OF, frame)?
        .and_then(|bytes| postcard::from_bytes::<TypeOf>(&bytes).ok());
    Ok(answer.and_then(|of| of.placed).map(|placed| placed.type_id))
}
