//! The writes of a claim on `calendar`'s event: a machine's outcome, the owner's answer, the opt-in. Each is
//! stated with Memory's move at the place of the row it cites (the status claim, the event), never at the caller's,
//! about an event the act's view shows (`calendar.read` answers it).

use super::{
    MeetingsBody, done, event_key, facts_of, machine_writer, no_such_event, outcomes, own_claims,
    owner_in_person, publisher_stamp, read_event, read_watch, watch_key, writer,
};
use crate::body::reads::span_secs;
use crate::calendar_forms::EventSeen;
use crate::forms::{
    Basis, Evidence, OptIn, OptInStated, Outcome, OutcomeAnswer, OutcomeEvidence, OutcomeStated,
    OutcomeValue, WatchRow, opt_in_value,
};
use crate::{calendar, jobs, keys, kinds, ladder, meeting_test, receipts, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{ClaimBody, ClaimId, EntityId, NewClaim, Source, Stake};
use core_pack_api::rows::scope::{Moment, Place, Window, level};
use core_pack_api::rows::store::{Batch, RowKey, View, Want};
use core_pack_api::{ActContext, Answer, CoreCalls};

/// The bases of `calendar.status` that are an EXPLICIT cancel (old `calendar/outcome.rs` 13 to 20: a lifecycle
/// cancel, an imported cancel); an absence after an import (`imported_absence`) never is.
const EXPLICIT_CANCEL: [&str; 3] = ["imported_cancel", "owner", "booking"];

/// What one cited row earns for `event` (start `start_secs`): only a believed `calendar.status` claim about the
/// event with the publisher's stamp (an import, a tool's output or an Owner in person; never a member's hand through
/// Memory's generic door), `cancelled` on an explicit basis, earns `cancelled_pre_start`, when its own proved moment
/// (the claim's `;<UNIX seconds>`, MEET-N5) is before the start. Any other row is refused by a word of its own.
pub(super) fn cancel_earned(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    key: &RowKey,
    event: Id,
    start_secs: u64,
) -> Result<OutcomeValue, Refusal> {
    let not_evidence = |why: &str| Refusal::new(words::NOT_EVIDENCE, why.to_string());
    let claim = core
        .memory()
        .read_row(view, key)
        .filter(|row| row.kind == calendar::STATUS)
        .and_then(|row| row.read::<ClaimBody>())
        .filter(|claim| claim.subject == EntityId(event) && claim.believed_at(cx.at) && publisher_stamp(claim, &core.owners().unwrap_or_default()))
        .ok_or_else(|| not_evidence("the cited row is no believed calendar.status claim about this event in the publisher's hand"))?;
    let mut parts = claim.value.split(';');
    let (state, basis, said) = (
        parts.next(),
        parts.next().unwrap_or_default(),
        parts.next().and_then(|s| s.parse::<u64>().ok()),
    );
    let said = said
        .filter(|_| state == Some("cancelled") && EXPLICIT_CANCEL.contains(&basis))
        .ok_or_else(|| {
            not_evidence("only an explicit cancel is evidence; an absence after an import is none")
        })?;
    ladder::earned(start_secs, Evidence::CancelReceived, said).ok_or_else(|| {
        Refusal::new(
            words::NO_EVIDENCE,
            "a cancel said at or after the start earns no outcome: it stays unknown",
        )
    })
}

impl MeetingsBody {
    /// A machine's outcome: every cited row must be evidence this pack takes for the outcome, about this event; the
    /// outcome is worked out from the row's facts. `held` and `no_show` wait for `// NAMES[source-import]`.
    pub(super) fn outcome_record(
        &self,
        cx: &ActContext,
        view: &dyn View,
        args: OutcomeEvidence,
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        // A record whose claim would count at no head and settle no watch is refused FIRST: it would only take the id
        // the hearing states for the same evidence (CLAIM-KIND-DOOR).
        if !machine_writer(&writer(cx, core)?.writer, &core.owners()?) {
            return Err(Refusal::new(
                words::RECORD_NOT_COUNTED,
                "only an Owner's own record counts until a claim tells which verb stated it; nothing is written",
            ));
        }
        if args.sources.is_empty() {
            return Err(Refusal::new(
                words::NO_EVIDENCE,
                "a machine's outcome cites at least one evidence row",
            ));
        }
        if args.sources.len() > ladder::SOURCES_AT_MOST {
            return Err(Refusal::new(
                words::INPUT_UNREADABLE,
                format!(
                    "more evidence rows than the ceiling of {}",
                    ladder::SOURCES_AT_MOST
                ),
            ));
        }
        if args.evidence != Evidence::CancelReceived {
            return Err(Refusal::new(
                words::EVIDENCE_NOT_LANDED,
                "held and no show are earned by a session of source-import, whose names do not stand yet",
            ));
        }
        let seen = read_event(core, args.event, None)?;
        let start = span_secs(&seen).0;
        let mut earned = None;
        for key in &args.sources {
            earned = Some(cancel_earned(cx, view, core, key, args.event, start)?);
        }
        let value = earned.ok_or_else(|| Refusal::new(words::NO_EVIDENCE, "no evidence row"))?;
        // Stated at the FIRST cited status row's place, never at the caller's: the claim's id holds no place, so it is
        // the id the hearing states at the heard row's place, and the row is shown only to readers of the evidence.
        // A caller judged at a place that does not hold it is refused by the Gate (`gate.outside_the_place`).
        let place = args
            .sources
            .first()
            .and_then(|key| view.get(key))
            .map(|row| row.place)
            .ok_or_else(no_such_event)?;
        self.state_outcome(
            cx,
            view,
            core,
            &seen,
            value,
            args.sources,
            super::derived_source(&writer(cx, core)?),
            receipts::EARNED,
            place,
        )
    }

    /// The owner's answer: owner-attested, it stands over every machine claim; his newest answer withdraws his earlier
    /// ones. Only an Owner in person answers, only for a meeting that is not cancelled, only from the end plus the grace
    /// in force (the check-in is due then: old `calendar/meeting/mod.rs`, `CalendarCheckInDue`; a later correction
    /// stays open), and only held, no show or unknown (a cancel is the evidence's path). The answer names the event as
    /// its source and is written at the event's place, so it is shown to whoever is shown the event and no one else.
    pub(super) fn outcome_answer(
        &self,
        cx: &ActContext,
        view: &dyn View,
        args: OutcomeAnswer,
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        owner_in_person(core)?;
        let seen = read_event(core, args.event, None)?;
        let (start, end) = span_secs(&seen);
        let meeting = !meeting_test::reasons(
            &facts_of(&seen, &own_claims(cx, view, core, &seen)),
            start,
            end,
        )
        .is_empty();
        if !meeting || args.outcome == Outcome::CancelledPreStart {
            return Err(Refusal::new(
                words::NOT_ANSWERABLE,
                "an answer is held, no show or unknown, for a meeting that is not cancelled",
            ));
        }
        if cx.at.0 / 1_000 < ladder::ask_due_secs(end, self.int(cx, &keys::OUTCOME_GRACE_SECS)) {
            return Err(Refusal::new(
                words::NOT_ANSWERABLE,
                "the meeting is answered from its end plus the grace (meetings.outcome.grace_secs)",
            ));
        }
        let value = OutcomeValue {
            outcome: args.outcome,
            basis: Basis::OwnerAttested,
            recorded_at: cx.at.0 / 1_000,
        };
        let place = event_place(view, args.event)?;
        self.state_outcome(
            cx,
            view,
            core,
            &seen,
            value,
            vec![event_key(args.event)],
            Source::UserStated,
            receipts::ANSWERED,
            place,
        )
    }

    /// States one outcome claim about the event `seen` at `place`, citing `sources`. A claim from evidence has ONE
    /// origin for its event and its first cited row, whatever the call; an owner's answer has its act's. An owner's
    /// answer withdraws his earlier live answers in the same batch. A claim that lands PROPOSED, or a machine's claim
    /// whose writer the head does not count ([`machine_writer`]: an agent's or a member's record, CLAIM-KIND-DOOR),
    /// settles nothing and disarms nothing; the answer ends in `meetings.proposed` for the first.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn state_outcome(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        seen: &EventSeen,
        value: OutcomeValue,
        sources: Vec<RowKey>,
        source: Source,
        word: Name,
        place: Place,
    ) -> Result<Answer, Refusal> {
        let event = seen.event;
        let origin = match sources.first().filter(|_| value.basis == Basis::Machine) {
            Some(cited) => [
                b"evidence/".as_slice(),
                event.to_stored().as_slice(),
                cited.key.as_slice(),
            ]
            .concat(),
            None => cx.act.to_stored().to_vec(),
        };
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
            origin,
        };
        let written = writer(cx, core)?;
        let (ClaimId(claim), mut batch) =
            core.memory()
                .state_claim(view, self.kind(&kinds::OUTCOME), &written, new)?;
        let believed = believed_in(&batch, claim, cx.at);
        let counts = believed
            && (value.basis == Basis::OwnerAttested
                || machine_writer(&written.writer, &core.owners().unwrap_or_default()));
        let mine = own_claims(cx, view, core, seen);
        let mut claims = outcomes(&mine);
        if counts {
            claims = if value.basis == Basis::OwnerAttested {
                ladder::after_answer(&claims, (claim, value))
            } else {
                claims.into_iter().chain([(claim, value)]).collect()
            };
            // One pass: the ids kept live, then every earlier outcome claim not among them is withdrawn.
            let kept: std::collections::BTreeSet<Id> = claims.iter().map(|(id, _)| *id).collect();
            for earlier in mine.iter().filter(|b| {
                b.claim.predicate == kinds::OUTCOME
                    && !super::claim_of_key(&b.key).is_some_and(|(_, c)| kept.contains(&c.0))
            }) {
                batch = batch.and(core.memory().withdraw_claim(view, &written, &earlier.key)?);
            }
        }
        let out = OutcomeStated {
            event,
            claim,
            head: ladder::head_outcome(&claims),
            believed,
        };
        // A believed outcome other than unknown leaves no ask open: the watch is settled and its question disarmed.
        let key = watch_key(event);
        let settle = read_watch(view, &key)
            .filter(|(_, w)| counts && !w.settled && value.outcome != Outcome::Unknown);
        let Some((row, watch)) = settle else {
            return Ok(done(&out, batch).ending_in(if believed {
                word
            } else {
                receipts::PROPOSED
            }));
        };
        let settled = WatchRow {
            settled: true,
            ..watch
        };
        batch = batch.and(super::jobs::put_watch(&key, row.place, &settled)?);
        Ok(done(&out, batch)
            .ending_in(word)
            .disarming(jobs::OUTCOME_ASK, key))
    }

    /// The owner wants a brief for the event, or does not: a claim on the event that withdraws his earlier ones, and
    /// in the same commit the watch armed or disarmed as the event now stands.
    pub(super) fn opt_in(
        &self,
        cx: &ActContext,
        view: &dyn View,
        args: OptIn,
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        owner_in_person(core)?;
        let seen = read_event(core, args.event, None)?;
        let place = event_place(view, args.event)?;
        let new = NewClaim {
            subject: EntityId(args.event),
            predicate: kinds::OPT_IN,
            value: opt_in_value(args.wanted).to_string(),
            holds: Window::ALWAYS,
            place,
            source: Source::UserStated,
            stake: Stake::Ordinary,
            level: level::PRIVATE,
            written_from: vec![event_key(args.event)],
            origin: cx.act.to_stored().to_vec(),
        };
        let written = writer(cx, core)?;
        let (ClaimId(claim), mut batch) =
            core.memory()
                .state_claim(view, self.kind(&kinds::OPT_IN), &written, new)?;
        // The newest opt-in is the one in force: the earlier ones are withdrawn in the same batch, so two in one
        // moment never tie and the state written is the state the arming below follows.
        for earlier in own_claims(cx, view, core, &seen)
            .iter()
            .filter(|b| b.claim.predicate == kinds::OPT_IN)
        {
            batch = batch.and(core.memory().withdraw_claim(view, &written, &earlier.key)?);
        }
        let facts = meeting_test::EventFacts {
            opted_in: args.wanted,
            ..facts_of(&seen, &[])
        };
        let (_, watch_batch, arms) = self.watch_moves(cx, view, &seen, place, facts)?;
        Ok(Answer {
            arms,
            ..done(
                &OptInStated {
                    event: args.event,
                    claim,
                },
                batch.and(watch_batch),
            )
        })
    }
}

/// The place the event's row is shown at: the pack's claims about it are written there, citing it.
pub(super) fn event_place(view: &dyn View, event: Id) -> Result<Place, Refusal> {
    view.get(&event_key(event))
        .map(|row| row.place)
        .ok_or_else(no_such_event)
}

/// Whether the claim `claim` the batch states is believed at `at` (read back from the batch Memory made).
fn believed_in(batch: &Batch, claim: Id, at: Moment) -> bool {
    batch.wants.iter().any(|want| match want {
        Want::Put(draft) if draft.kind == kinds::OUTCOME => {
            super::claim_of_key(&draft.key).is_some_and(|(_, c)| c.0 == claim)
                && postcard::from_bytes::<ClaimBody>(&draft.body)
                    .is_ok_and(|body| body.believed_at(at))
        }
        _ => false,
    })
}
