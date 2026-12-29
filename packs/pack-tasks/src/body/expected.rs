//! Compare in the changing act, before building the ordinary move's batch.
//! The Gate holds its single writer across the scoped read and commit. No
//! cut or claim survives the act, and neither read proposes a product write.

use super::{Act, Reading, refuse};
use crate::forms::{
    CHECK, CreateArgs, CreateArgsFirst, ExpectedState, FinishArgs, NoteArgs, PauseArgs,
    ReviewedCreateArgs, SteerAction, SteerArgs, TableCut, TaskRef, Verdict,
};
use crate::{HAND_IN_CUT, purposes, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::{ActInput, Answer, InnerCall};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeSet;

/// Program's immutable proof, not a request to read another pack's rows.
#[derive(Deserialize, PartialEq)]
pub(super) struct Proof {
    pub(super) id: Id,
    pub(super) at: Moment,
    pub(super) work: String,
    pub(super) task: Id,
    pub(super) place: Place,
    pub(super) repo: String,
    pub(super) branch: String,
    pub(super) head: String,
    pub(super) holder: Id,
    pub(super) attempt: Id,
}

#[derive(Deserialize)]
struct PeerCut {
    cut: TableCut,
    history: Option<Vec<Proof>>,
    current: Option<Proof>,
    seq: Option<u64>,
}

pub(super) fn moved() -> Refusal {
    refuse(
        words::MOVED_SINCE_READ,
        "cannot establish the same task and hand-in cut",
    )
}

fn invalid() -> Refusal {
    refuse(words::INPUT_UNREADABLE, "invalid task write request")
}

fn take<T: DeserializeOwned>(bytes: &mut &[u8]) -> Result<T, Refusal> {
    let (value, rest) = postcard::take_from_bytes(bytes).map_err(|_| invalid())?;
    *bytes = rest;
    Ok(value)
}

// A missing legacy field is legal only at a clean boundary. In particular
// never swallow a truncated Option, or read the check as that Option.
fn legacy_option<T: DeserializeOwned>(bytes: &mut &[u8]) -> Result<Option<T>, Refusal> {
    match *bytes {
        [] | [CHECK, ..] => Ok(None),
        _ => take(bytes),
    }
}

fn check<T: DeserializeOwned>(bytes: &[u8]) -> Result<Option<T>, Refusal> {
    match bytes {
        [] => Ok(None),
        [CHECK, rest @ ..] => match postcard::take_from_bytes(rest) {
            Ok((expected, [])) => Ok(Some(expected)),
            _ => Err(invalid()),
        },
        _ => Err(invalid()),
    }
}

impl Act<'_> {
    fn compare(
        &self,
        expected: ExpectedState,
        target: Option<Id>,
    ) -> Reading<Option<(Proof, u64)>> {
        let cut = self
            .local_table()
            .map_err(|stop| match stop {
                super::Stop::Local(_) => moved().into(),
                other => other,
            })?
            .cut();
        self.compare_with_cut(cut, expected, target)
    }

    pub(super) fn compare_with_cut(
        &self,
        cut: TableCut,
        expected: ExpectedState,
        target: Option<Id>,
    ) -> Reading<Option<(Proof, u64)>> {
        if cut != expected.tasks {
            return Err(moved().into());
        }
        let task = target
            .map(|id| {
                self.try_load(id)?
                    .ok_or_else(|| super::Stop::Local(moved()))
            })
            .transpose()?;
        if task
            .as_ref()
            .is_some_and(|task| task.place != self.cx.place || task.standing.fork.is_some())
        {
            return Err(moved().into());
        }
        let holder = task.as_ref().and_then(|task| task.standing.holder);
        if holder.map(|h| h.by) != expected.holder || holder.map(|h| h.attempt) != expected.attempt
        {
            return Err(moved().into());
        }
        let work = target.map(|task| task.to_hex());
        let frame = ActInput {
            args: postcard::to_allocvec(&(&work, true)).expect("cut query"),
            ..ActInput::default()
        };
        let InnerCall::Done(bytes) = self.core.call_verb(&HAND_IN_CUT, &frame.encode()) else {
            return Err(moved().into());
        };
        let Ok((seen, [])) = postcard::take_from_bytes::<PeerCut>(&bytes) else {
            return Err(moved().into());
        };
        if seen.cut != expected.program || seen.history.is_some() != target.is_some() {
            return Err(moved().into());
        }
        let history = seen.history.unwrap_or_default();
        let mut ids = BTreeSet::new();
        for proof in &history {
            if proof.place != self.cx.place
                || proof.at.0 > seen.cut.through
                || Some(proof.task) != target
                || !proof.work.trim().eq_ignore_ascii_case(&proof.task.to_hex())
                || !ids.insert(proof.id)
            {
                return Err(moved().into());
            }
        }
        // A slot can outlive its try. A new try by the same person does
        // not inherit that acceptance, even with a fresh pair of stamps.
        let standing = match (seen.current, seen.seq) {
            (None, None) => None,
            (Some(proof), Some(seq))
                if history.last() == Some(&proof)
                    && seq == history.len() as u64
                    && task.as_ref().is_some_and(|task| {
                        task.standing
                            .tries
                            .iter()
                            .any(|held| held.attempt == proof.attempt && held.by == proof.holder)
                    }) =>
            {
                if Some(proof.attempt) != expected.attempt {
                    None
                } else if Some(proof.holder) == expected.holder
                    && Some(&proof.work) == work.as_ref()
                {
                    Some((proof, seq))
                } else {
                    return Err(moved().into());
                }
            }
            _ => return Err(moved().into()),
        };
        if standing.as_ref().map(|(proof, _)| proof.id) != expected.hand_in {
            return Err(moved().into());
        }
        Ok(standing)
    }

    pub(super) fn take_request(&self, mut bytes: &[u8]) -> Result<Answer, Refusal> {
        let args: TaskRef = take(&mut bytes)?;
        if let Some(expected) = check(bytes)? {
            ready!(self.compare(expected, Some(args.task)));
        }
        self.accept(&verbs::TAKE, args, true)
    }

    pub(super) fn create_request(&self, mut bytes: &[u8]) -> Result<Answer, Refusal> {
        let first: CreateArgsFirst = take(&mut bytes)?;
        let mut args = ReviewedCreateArgs::from(CreateArgs::from(first));
        if !bytes.is_empty() {
            args.create.written_from = take(&mut bytes)?;
            args.create.caller_key = legacy_option(&mut bytes)?;
            args.reviewer = legacy_option(&mut bytes)?;
            args.accept_after_ms = legacy_option(&mut bytes)?;
            // Added at the end on 29 Dec 2026: every form before ends here or at the check.
            args.short_name = legacy_option(&mut bytes)?;
        }
        if let Some(expected) = check(bytes)? {
            ready!(self.compare(expected, None));
        }
        self.create(args)
    }

    pub(super) fn give_back_request(&self, mut bytes: &[u8]) -> Result<Answer, Refusal> {
        let args = NoteArgs {
            task: take(&mut bytes)?,
            text: take(&mut bytes)?,
            attempt: legacy_option(&mut bytes)?,
        };
        if let Some(expected) = check::<ExpectedState>(bytes)? {
            ready!(self.compare(expected, Some(args.task)));
            if args.attempt.is_some() && args.attempt != expected.attempt {
                return Err(moved());
            }
        }
        self.give_back(args)
    }

    pub(super) fn pause_request(&self, mut bytes: &[u8]) -> Result<Answer, Refusal> {
        let mut args: PauseArgs = take(&mut bytes)?;
        if let Some(expected) = check::<ExpectedState>(bytes)? {
            let standing = ready!(self.compare(expected, Some(args.task)));
            if Some(args.attempt) != expected.attempt
                || standing
                    .as_ref()
                    .is_some_and(|(proof, _)| proof.head != args.head)
                || args
                    .hand_in_seq
                    .is_some_and(|n| Some(n) != standing.map(|(_, seq)| seq))
            {
                return Err(moved());
            }
            // Only the compared form can consume an ordinal. The native pause
            // still checks the holder, open gate, attempt and kit labels.
            args.hand_in_seq = None;
        }
        self.pause(args)
    }

    pub(super) fn finish_request(&self, mut bytes: &[u8]) -> Result<Answer, Refusal> {
        let mut args: FinishArgs = take(&mut bytes)?;
        if let Some((expected, verdict)) = check::<(ExpectedState, Option<Verdict>)>(bytes)? {
            let (proof, seq) = ready!(self.compare(expected, Some(args.task))).ok_or_else(moved)?;
            if args.attempt != Some(proof.attempt) {
                return Err(moved());
            }
            if let Some(verdict) = verdict {
                if proof.repo != verdict.repo
                    || proof.branch != verdict.branch
                    || proof.head != verdict.head
                    || verdict.hand_in_seq.is_some_and(|n| n != seq)
                {
                    return Err(moved());
                }
                if args.behind.is_some()
                    || verdict.commit.trim().is_empty()
                    || verdict.detail.is_empty()
                {
                    return Err(invalid());
                }
                // Bind the published commit and the exact original detail in
                // distinct fields of the verdict behind this result. This is
                // not a program.land or an edit to the hand-in.
                let evidence =
                    postcard::to_allocvec(&(proof.id, seq, verdict)).expect("plain data");
                args.behind = Some(Id::of(purposes::ROW, &[b"tasks.verdict", &evidence]));
            }
        }
        self.finish(args)
    }

    pub(super) fn checked_action(
        &self,
        expected: ExpectedState,
        action: SteerAction,
    ) -> Reading<SteerArgs> {
        use SteerAction as A;
        use SteerArgs as S;
        let target = match &action {
            A::Add(_) | A::AddAt { .. } => None,
            A::Answer { ask, .. } => Some(*ask),
            A::Change(change) => Some(change.task),
            A::Order { task, .. }
            | A::Close { task, .. }
            | A::Reopen { task, .. }
            | A::DisposeTry { task, .. }
            | A::Resume { task, .. }
            | A::CloseWithDone { task, .. }
            | A::AnswerLegacyQuestion { task, .. }
            | A::Carry { task, .. } => Some(*task),
        };
        self.compare(expected, target)?;
        Ok(match action {
            A::Add(row) => S::Add(row),
            A::Change(change) => S::Change(change),
            A::Order { task, to } => S::Order { task, to },
            A::Close { task, reason } => S::Close { task, reason },
            A::Reopen { task, left } => S::Reopen { task, left },
            A::Answer { ask, text } => S::Answer { ask, text },
            A::AddAt { row, to } => S::AddAt { row, to },
            A::DisposeTry {
                task,
                attempt,
                kind,
                reason,
            } => S::DisposeTry {
                task,
                attempt,
                kind,
                reason,
            },
            A::Resume { task, pause } => S::Resume { task, pause },
            A::CloseWithDone {
                task,
                reason,
                done_means,
            } => S::CloseWithDone {
                task,
                reason,
                done_means,
            },
            A::AnswerLegacyQuestion {
                task,
                expected_revision,
                answer,
            } => S::AnswerLegacyQuestion {
                task,
                expected_revision,
                answer,
            },
            A::Carry {
                task,
                expected: inner,
                source,
                events,
            } => {
                if inner != expected.tasks {
                    return Err(moved().into());
                }
                S::Carry {
                    task,
                    expected: inner,
                    source,
                    events,
                }
            }
        })
    }
}
