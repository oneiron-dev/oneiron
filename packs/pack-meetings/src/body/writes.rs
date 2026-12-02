//! The writes of a claim on `calendar`'s event: a machine's outcome, the owner's answer, the opt-in. Each is
//! stated with Memory's move at the call's place, about an event the act's view shows (`calendar.read` answers it).

use super::{MeetingsBody, believed_about, done, outcomes, read_event, read_watch, watch_key, writer};
use crate::body::reads::span_secs;
use crate::forms::{Basis, OptIn, OptInStated, Outcome, OutcomeAnswer, OutcomeEvidence, OutcomeStated, OutcomeValue, WatchRow, opt_in_value};
use crate::{jobs, kinds, ladder, receipts, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{ClaimId, EntityId, NewClaim, Source, Stake, WriterClass};
use core_pack_api::rows::scope::{Place, Window, level};
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls};

impl MeetingsBody {
    /// A machine's outcome: it cites its evidence, and the ladder says what that evidence earns at this act's moment.
    pub(super) fn outcome_record(&self, cx: &ActContext, view: &dyn View, args: OutcomeEvidence, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if args.sources.is_empty() {
            return Err(Refusal::new(words::NO_EVIDENCE, "a machine's outcome cites at least one evidence row"));
        }
        if args.sources.len() > ladder::SOURCES_AT_MOST {
            return Err(Refusal::new(words::INPUT_UNREADABLE, format!("more evidence rows than the ceiling of {}", ladder::SOURCES_AT_MOST)));
        }
        let seen = read_event(core, args.event)?;
        let (start, _) = span_secs(&seen);
        let at_secs = cx.at.0 / 1_000;
        let value = ladder::earned(start, args.evidence, at_secs)
            .ok_or_else(|| Refusal::new(words::NO_EVIDENCE, "a cancellation at or after the start earns no outcome: it stays unknown"))?;
        // An agent's or a machine's word is observed; a person who records evidence states it.
        let source = match writer(cx, core).writer.class {
            WriterClass::Human => Source::UserStated,
            _ => Source::Observed,
        };
        self.state_outcome(cx, view, core, args.event, value, args.sources, source, receipts::EARNED)
    }

    /// The owner's answer: owner-attested, it stands over every machine claim. An agent's word is no owner's
    /// answer: it records evidence instead.
    pub(super) fn outcome_answer(&self, cx: &ActContext, view: &dyn View, args: OutcomeAnswer, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if writer(cx, core).writer.class != WriterClass::Human {
            return Err(Refusal::new(words::NO_EVIDENCE, "only a person answers; an agent records evidence with meetings.outcome.record"));
        }
        read_event(core, args.event)?;
        let value = OutcomeValue { outcome: args.outcome, basis: Basis::OwnerAttested, recorded_at: cx.at.0 / 1_000 };
        self.state_outcome(cx, view, core, args.event, value, Vec::new(), Source::UserStated, receipts::ANSWERED)
    }

    /// States one outcome claim about `event` at `place` (the call's place, or the event's own for the entry that
    /// hears); answers its id and Memory's batch, whole.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn state_outcome_at(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        event: Id,
        value: OutcomeValue,
        sources: Vec<RowKey>,
        source: Source,
        place: Place,
    ) -> Result<Batch, Refusal> {
        let new = NewClaim {
            subject: EntityId(event),
            predicate: kinds::OUTCOME,
            value: value.encode(),
            holds: Window::ALWAYS,
            place,
            source,
            stake: Stake::Ordinary,
            level: level::PRIVATE,
            written_from: sources,
            origin: cx.act.to_stored().to_vec(),
        };
        core.memory().state_claim(view, self.kind(&kinds::OUTCOME), &writer(cx, core), new).map(|(_, batch)| batch)
    }

    #[allow(clippy::too_many_arguments)]
    fn state_outcome(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        event: Id,
        value: OutcomeValue,
        sources: Vec<RowKey>,
        source: Source,
        word: core_pack_api::base::register::Name,
    ) -> Result<Answer, Refusal> {
        let new = NewClaim {
            subject: EntityId(event),
            predicate: kinds::OUTCOME,
            value: value.encode(),
            holds: Window::ALWAYS,
            place: cx.place,
            source,
            stake: Stake::Ordinary,
            level: level::PRIVATE,
            written_from: sources,
            origin: cx.act.to_stored().to_vec(),
        };
        let (ClaimId(claim), mut batch) = core.memory().state_claim(view, self.kind(&kinds::OUTCOME), &writer(cx, core), new)?;
        let mut claims = outcomes(&believed_about(cx, view, core, event));
        claims.push((claim, value));
        // An outcome earned or answered leaves no ask open: the watch is settled and its question disarmed.
        let key = watch_key(event);
        let mut answer_moves = None;
        if let Some((row, watch)) = read_watch(view, &key).filter(|(_, w)| !w.settled && value.outcome != Outcome::Unknown) {
            let settled = WatchRow { settled: true, ..watch };
            batch = batch.and(Batch::new().put(Draft::in_form(key.clone(), kinds::WATCH, row.place, &settled).map_err(|_| unreadable_row())?));
            answer_moves = Some(key);
        }
        let out = OutcomeStated { event, claim, head: ladder::head_outcome(&claims) };
        let mut answer = done(&out, batch).ending_in(word);
        if let Some(key) = answer_moves {
            answer = answer.disarming(jobs::OUTCOME_ASK, key);
        }
        Ok(answer)
    }

    /// The owner wants a brief for the event, or does not: a claim on the event; the newest is in force.
    pub(super) fn opt_in(&self, cx: &ActContext, view: &dyn View, args: OptIn, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        read_event(core, args.event)?;
        let new = NewClaim {
            subject: EntityId(args.event),
            predicate: kinds::OPT_IN,
            value: opt_in_value(args.wanted).to_string(),
            holds: Window::ALWAYS,
            place: cx.place,
            source: if writer(cx, core).writer.class == WriterClass::Human { Source::UserStated } else { Source::Inferred },
            stake: Stake::Ordinary,
            level: level::PRIVATE,
            written_from: Vec::new(),
            origin: cx.act.to_stored().to_vec(),
        };
        let (ClaimId(claim), batch) = core.memory().state_claim(view, self.kind(&kinds::OPT_IN), &writer(cx, core), new)?;
        Ok(done(&OptInStated { event: args.event, claim }, batch))
    }
}

fn unreadable_row() -> Refusal {
    Refusal::new(words::INPUT_UNREADABLE, "the watch row does not write in its form")
}
