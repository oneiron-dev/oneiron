//! The writes of a claim on `calendar`'s event: a machine's outcome, the owner's answer, the opt-in. Each is
//! stated with Memory's move at the call's place, about an event the act's view shows (`calendar.read` answers it).

use super::{MeetingsBody, done, facts_of, outcomes, own_claims, owner_in_person, read_event, read_watch, watch_key, with_arms, writer};
use crate::body::reads::span_secs;
use crate::forms::{Basis, Evidence, OptIn, OptInStated, Outcome, OutcomeAnswer, OutcomeEvidence, OutcomeStated, OutcomeValue, WatchRow, opt_in_value};
use crate::{calendar, jobs, kinds, ladder, meeting_test, receipts, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{ClaimBody, ClaimId, EntityId, NewClaim, Source, Stake};
use core_pack_api::rows::scope::{Moment, Place, Window, level};
use core_pack_api::rows::store::{Batch, Draft, RowKey, View, Want};
use core_pack_api::{ActContext, Answer, CoreCalls};

/// The bases of `calendar.status` that are an EXPLICIT cancel (old `calendar/outcome.rs` 13 to 20: a lifecycle
/// cancel, an imported cancel); an absence after an import (`imported_absence`) never is.
const EXPLICIT_CANCEL: [&str; 3] = ["imported_cancel", "owner", "booking"];

/// What one cited row earns for `event` (start `start_secs`): only a believed `calendar.status` claim about the
/// event, `cancelled` on an explicit basis, earns `cancelled_pre_start`, when its own proved moment (the claim's
/// `;<UNIX seconds>`, MEET-N5) is before the start. Any other row is refused by a word of its own.
pub(super) fn cancel_earned(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, key: &RowKey, event: Id, start_secs: u64) -> Result<OutcomeValue, Refusal> {
    let not_evidence = |why: &str| Refusal::new(words::NOT_EVIDENCE, why.to_string());
    let claim = core
        .memory()
        .read_row(view, key)
        .filter(|row| row.kind == calendar::STATUS)
        .and_then(|row| row.read::<ClaimBody>())
        .filter(|claim| claim.subject == EntityId(event) && claim.believed_at(cx.at))
        .ok_or_else(|| not_evidence("the cited row is no believed calendar.status claim about this event"))?;
    let mut parts = claim.value.split(';');
    let (state, basis, said) = (parts.next(), parts.next().unwrap_or_default(), parts.next().and_then(|s| s.parse::<u64>().ok()));
    let said = said.filter(|_| state == Some("cancelled") && EXPLICIT_CANCEL.contains(&basis)).ok_or_else(|| not_evidence("only an explicit cancel is evidence; an absence after an import is none"))?;
    ladder::earned(start_secs, Evidence::CancelReceived, said).ok_or_else(|| Refusal::new(words::NO_EVIDENCE, "a cancel said at or after the start earns no outcome: it stays unknown"))
}

impl MeetingsBody {
    /// A machine's outcome: every cited row must be evidence this pack takes for the outcome, about this event; the
    /// outcome is worked out from the row's facts. `held` and `no_show` wait for `// NAMES[source-import]`.
    pub(super) fn outcome_record(&self, cx: &ActContext, view: &dyn View, args: OutcomeEvidence, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if args.sources.is_empty() {
            return Err(Refusal::new(words::NO_EVIDENCE, "a machine's outcome cites at least one evidence row"));
        }
        if args.sources.len() > ladder::SOURCES_AT_MOST {
            return Err(Refusal::new(words::INPUT_UNREADABLE, format!("more evidence rows than the ceiling of {}", ladder::SOURCES_AT_MOST)));
        }
        if args.evidence != Evidence::CancelReceived {
            return Err(Refusal::new(words::EVIDENCE_NOT_LANDED, "held and no show are earned by a session of source-import, whose names do not stand yet"));
        }
        let seen = read_event(core, args.event, None)?;
        let start = span_secs(&seen).0;
        let mut earned = None;
        for key in &args.sources {
            earned = Some(cancel_earned(cx, view, core, key, args.event, start)?);
        }
        let value = earned.ok_or_else(|| Refusal::new(words::NO_EVIDENCE, "no evidence row"))?;
        self.state_outcome(cx, view, core, args.event, value, args.sources, super::derived_source(cx, core), receipts::EARNED, cx.place)
    }

    /// The owner's answer: owner-attested, it stands over every machine claim; his newest answer withdraws his earlier
    /// ones. Only an Owner in person answers, only for a meeting that is not cancelled, and only held, no show or
    /// unknown (a cancel is the evidence's path).
    pub(super) fn outcome_answer(&self, cx: &ActContext, view: &dyn View, args: OutcomeAnswer, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        owner_in_person(cx, core)?;
        let seen = read_event(core, args.event, None)?;
        let (start, end) = span_secs(&seen);
        let meeting = !meeting_test::reasons(&facts_of(&seen, &own_claims(cx, view, core, args.event)), start, end).is_empty();
        if !meeting || args.outcome == Outcome::CancelledPreStart {
            return Err(Refusal::new(words::NOT_ANSWERABLE, "an answer is held, no show or unknown, for a meeting that is not cancelled"));
        }
        let value = OutcomeValue { outcome: args.outcome, basis: Basis::OwnerAttested, recorded_at: cx.at.0 / 1_000 };
        self.state_outcome(cx, view, core, args.event, value, Vec::new(), Source::UserStated, receipts::ANSWERED, cx.place)
    }

    /// States one outcome claim about `event` at `place`. A claim from evidence has ONE origin for its event and its
    /// first cited row, whatever the call. An owner's answer withdraws his earlier live answers in the same batch. A
    /// claim that lands PROPOSED settles nothing and disarms nothing, and the answer ends in `meetings.proposed`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn state_outcome(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        event: Id,
        value: OutcomeValue,
        sources: Vec<RowKey>,
        source: Source,
        word: Name,
        place: Place,
    ) -> Result<Answer, Refusal> {
        let origin = match sources.first() {
            Some(cited) => [b"evidence/".as_slice(), event.to_stored().as_slice(), cited.key.as_slice()].concat(),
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
        let written = writer(cx, core);
        let (ClaimId(claim), mut batch) = core.memory().state_claim(view, self.kind(&kinds::OUTCOME), &written, new)?;
        let believed = believed_in(&batch, claim, cx.at);
        let mine = own_claims(cx, view, core, event);
        let mut claims = outcomes(&mine);
        if believed {
            claims = if value.basis == Basis::OwnerAttested { ladder::after_answer(&claims, (claim, value)) } else { claims.into_iter().chain([(claim, value)]).collect() };
            for earlier in mine.iter().filter(|b| b.claim.predicate == kinds::OUTCOME && !claims.iter().any(|(id, _)| super::claim_of_key(&b.key).is_some_and(|(_, c)| c.0 == *id))) {
                batch = batch.and(core.memory().withdraw_claim(view, &written, &earlier.key)?);
            }
        }
        let out = OutcomeStated { event, claim, head: ladder::head_outcome(&claims), believed };
        // A believed outcome other than unknown leaves no ask open: the watch is settled and its question disarmed.
        let key = watch_key(event);
        let settle = read_watch(view, &key).filter(|(_, w)| believed && !w.settled && value.outcome != Outcome::Unknown);
        let Some((row, watch)) = settle else {
            return Ok(done(&out, batch).ending_in(if believed { word } else { receipts::PROPOSED }));
        };
        let settled = WatchRow { settled: true, ..watch };
        batch = batch.and(Batch::new().put(Draft::in_form(key.clone(), kinds::WATCH, row.place, &settled).map_err(|_| unreadable_row())?));
        Ok(done(&out, batch).ending_in(word).disarming(jobs::OUTCOME_ASK, key))
    }

    /// The owner wants a brief for the event, or does not: a claim on the event (the newest is in force), and in the
    /// same commit the watch armed or disarmed as the event now stands.
    pub(super) fn opt_in(&self, cx: &ActContext, view: &dyn View, args: OptIn, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        owner_in_person(cx, core)?;
        let seen = read_event(core, args.event, None)?;
        let new = NewClaim {
            subject: EntityId(args.event),
            predicate: kinds::OPT_IN,
            value: opt_in_value(args.wanted).to_string(),
            holds: Window::ALWAYS,
            place: cx.place,
            source: Source::UserStated,
            stake: Stake::Ordinary,
            level: level::PRIVATE,
            written_from: Vec::new(),
            origin: cx.act.to_stored().to_vec(),
        };
        let (ClaimId(claim), batch) = core.memory().state_claim(view, self.kind(&kinds::OPT_IN), &writer(cx, core), new)?;
        let facts = meeting_test::EventFacts { opted_in: args.wanted, ..facts_of(&seen, &[]) };
        let (_, watch_batch, arms) = self.watch_moves(cx, view, &seen, cx.place, facts)?;
        Ok(with_arms(done(&OptInStated { event: args.event, claim }, batch.and(watch_batch)), arms))
    }
}

/// Whether the claim `claim` the batch states is believed at `at` (read back from the batch Memory made).
fn believed_in(batch: &Batch, claim: Id, at: Moment) -> bool {
    batch.wants.iter().any(|want| match want {
        Want::Put(draft) if draft.kind == kinds::OUTCOME => {
            super::claim_of_key(&draft.key).is_some_and(|(_, c)| c.0 == claim) && postcard::from_bytes::<ClaimBody>(&draft.body).is_ok_and(|body| body.believed_at(at))
        }
        _ => false,
    })
}

fn unreadable_row() -> Refusal {
    Refusal::new(words::INPUT_UNREADABLE, "the watch row does not write in its form")
}
