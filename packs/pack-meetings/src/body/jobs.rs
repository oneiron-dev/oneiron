//! The watch of one meeting and its two armed jobs, and the entry that hears `calendar`'s changes. A watch row holds
//! ids, times and counts; the brief's job and the question's job are armed for it and read the event again before
//! they write.

use super::reads::span_secs;
use super::writes::cancel_earned;
use super::{EventRead, MeetingsBody, derived_source, done, encode, facts_of, outcomes, own_claims, own_firing, read_event, read_event_as, read_watch, unreadable, watch_key, writer};
use crate::calendar_forms::{EventSeen, Occurrences, OccurrencesQuery};
use crate::forms::{AskDone, BriefDelivered, Reconcile, Watched, WatchRow};
use crate::meeting_test::EventFacts;
use crate::meeting_test;
use crate::{calendar, jobs, keys, kinds, ladder, receipts, words};
use core_pack_api::rows::store::Row;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{EntityId, NewRecord, RecordId, claim_of_key};
use core_pack_api::rows::scope::{Moment, Place, level};
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, ArmMove, CoreCalls, HeardChanges, HeardHow, InnerCall, WorkTry, armed_about};

/// How long a firing waits for `calendar.read` to answer again: the core's own first back-off of refused work (page
/// 12: one minute after try 1).
const TRY_AGAIN_MS: u64 = 60_000;

/// A firing's read of the event gave no answer: the firing is not used up, it arms again.
pub(super) struct NoAnswer;

pub(super) fn put_watch(key: &RowKey, place: Place, row: &WatchRow) -> Result<Batch, Refusal> {
    Draft::in_form(key.clone(), kinds::WATCH, place, row)
        .map(|draft| Batch::new().put(draft))
        .map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the watch row does not write in its form"))
}

impl MeetingsBody {
    /// `meetings.watch`: the watch of one event at the call's place.
    pub(super) fn watch(&self, cx: &ActContext, view: &dyn View, event: Id, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let seen = read_event(core, event, None)?;
        let facts = facts_of(&seen, &own_claims(cx, view, core, event));
        let (watched, batch, arms) = self.watch_moves(cx, view, &seen, cx.place, facts)?;
        Ok(Answer { arms, ..done(&watched, batch) })
    }

    /// Reads the event and its claims, and says what to write and arm: nothing for an event that is no meeting and
    /// gets no brief (a watch that stood goes); else the watch row, the brief at the start less the lead while it
    /// was not delivered for this start, and the question at the end plus the grace while none was asked for this end.
    pub(super) fn watch_moves(&self, cx: &ActContext, view: &dyn View, seen: &EventSeen, place: Place, facts: EventFacts) -> Result<(Watched, Batch, Vec<ArmMove>), Refusal> {
        let event = seen.event;
        let (start, end) = span_secs(seen);
        let meeting = !meeting_test::reasons(&facts, start, end).is_empty();
        let briefed = meeting_test::brief_eligible(&facts, start, end, self.switch(cx, &keys::BRIEF_EXTERNAL_ONLY));
        let key = watch_key(event);
        let prior = read_watch(view, &key).map(|(_, watch)| watch);
        let off = |job: Name| ArmMove::Disarm { job, about: key.clone() };
        if !meeting && !briefed {
            let batch = if prior.is_some() { Batch::new().delete(key.clone()) } else { Batch::new() };
            let arms = if prior.is_some() { vec![off(jobs::BRIEF_DELIVER), off(jobs::OUTCOME_ASK)] } else { Vec::new() };
            return Ok((Watched { event, meeting, brief_at: None, ask_at: None }, batch, arms));
        }
        let (start_ms, end_ms) = (start.saturating_mul(1_000), end.saturating_mul(1_000));
        let same_start = prior.as_ref().is_some_and(|w| w.start_ms == start_ms);
        let same_end = prior.as_ref().is_some_and(|w| w.end_ms == end_ms);
        let mut row = WatchRow {
            event,
            revision: seen.revision,
            start_ms,
            end_ms,
            brief_due_ms: None,
            brief: prior.as_ref().filter(|_| same_start).and_then(|w| w.brief),
            asks: prior.as_ref().filter(|_| same_end).map_or(0, |w| w.asks),
            settled: prior.as_ref().filter(|_| same_end).is_some_and(|w| w.settled),
        };
        let mut arms = Vec::new();
        let lead = self.int(cx, &keys::BRIEF_LEAD_SECS);
        // Late: the brief still runs while the meeting has not started; a moment before the epoch is none.
        let brief_due = ladder::brief_due_secs(start, lead).map(|due| due.saturating_mul(1_000).max(cx.at.0)).filter(|due| *due < start_ms);
        match brief_due.filter(|_| briefed && row.brief.is_none()) {
            Some(due) => {
                row.brief_due_ms = Some(due);
                arms.push(ArmMove::Arm { job: jobs::BRIEF_DELIVER, about: key.clone(), due_at: Moment(due) });
            }
            None if prior.as_ref().is_some_and(|w| w.brief_due_ms.is_some()) => arms.push(off(jobs::BRIEF_DELIVER)),
            None => {}
        }
        let mut ask_at = None;
        if meeting && !row.settled && row.asks == 0 {
            let due = ladder::ask_due_secs(end, self.int(cx, &keys::OUTCOME_GRACE_SECS)).saturating_mul(1_000);
            ask_at = Some(due);
            arms.push(ArmMove::Arm { job: jobs::OUTCOME_ASK, about: key.clone(), due_at: Moment(due) });
        } else if !meeting {
            arms.push(off(jobs::OUTCOME_ASK));
        }
        let watched = Watched { event, meeting, brief_at: row.brief_due_ms, ask_at };
        Ok((watched, put_watch(&key, place, &row)?, arms))
    }

    /// The one test each firing runs before it writes (old `calendar/prep/pack.rs` 115 to 130 checked eligibility
    /// again): the event read again at the watch row's place is still the watched occurrence (this start and this
    /// end), not cancelled, still a meeting (the brief: still due a brief), and `now` is not before `due_ms`. A firing
    /// that fails it ends done, writes nothing and counts no ask. A read that gave NO ANSWER confirms nothing:
    /// [`NoAnswer`], and the firing arms itself again.
    fn firing_holds(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, row: &Row, watch: &WatchRow, due_ms: u64, brief: bool) -> Result<Option<EventSeen>, NoAnswer> {
        let seen = match read_event_as(core, watch.event, Some(row.place)) {
            EventRead::Seen(seen) => *seen,
            EventRead::Absent => return Ok(None),
            EventRead::NoAnswer => return Err(NoAnswer),
        };
        let (start, end) = span_secs(&seen);
        let facts = facts_of(&seen, &own_claims(cx, view, core, watch.event));
        let still = if brief {
            meeting_test::brief_eligible(&facts, start, end, self.switch(cx, &keys::BRIEF_EXTERNAL_ONLY))
        } else {
            !meeting_test::reasons(&facts, start, end).is_empty()
        };
        let same = start.saturating_mul(1_000) == watch.start_ms && end.saturating_mul(1_000) == watch.end_ms;
        Ok((still && same && !facts.cancelled && cx.at.0 >= due_ms).then_some(seen))
    }

    /// `meetings.brief.deliver`, armed for a watch: delivers once for this start, while the meeting has not started;
    /// a blank brief writes nothing. Only the pack's own firing runs it.
    pub(super) fn deliver(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        own_firing(cx)?;
        let key = armed_about(input)?;
        let (row, watch) = self.armed_watch(view, &key)?;
        let nothing = done(&BriefDelivered { event: watch.event, brief: None, words: 0 }, Batch::new());
        if watch.brief.is_some() || cx.at.0 >= watch.start_ms || watch.brief_due_ms.is_none() {
            return Ok(nothing);
        }
        // The moment under the lead in force today: a firing early under it (the lead was cut after the arming) arms
        // again for that moment and is not used up.
        let lead = self.int(cx, &keys::BRIEF_LEAD_SECS);
        let due_ms = ladder::brief_due_secs(watch.start_ms / 1_000, lead).map_or(0, |due| due.saturating_mul(1_000));
        if cx.at.0 < due_ms {
            return Ok(nothing.arming(jobs::BRIEF_DELIVER, key, Moment(due_ms)));
        }
        let seen = match self.firing_holds(cx, view, core, &row, &watch, due_ms, true) {
            Ok(Some(seen)) => seen,
            Ok(None) => return Ok(nothing),
            Err(NoAnswer) => return Ok(nothing.arming(jobs::BRIEF_DELIVER, key, Moment(cx.at.0.saturating_add(TRY_AGAIN_MS)))),
        };
        let Some((assembled, cited)) = self.rendered(cx, &seen) else { return Ok(nothing) };
        let written = writer(cx, core)?;
        let new = NewRecord {
            place: row.place,
            text: assembled.text,
            fields: Default::default(),
            source: derived_source(&written),
            level: level::PRIVATE,
            written_from: cited,
            origin: cx.act.to_stored().to_vec(),
        };
        let (RecordId(brief), batch) = core.memory().put_record(view, self.kind(&kinds::BRIEF), &written, new)?;
        let delivered = WatchRow { brief: Some(brief), brief_due_ms: None, ..watch.clone() };
        let out = BriefDelivered { event: watch.event, brief: Some(brief), words: u32::try_from(assembled.words).unwrap_or(u32::MAX) };
        Ok(done(&out, batch.and(put_watch(&key, row.place, &delivered)?)).ending_in(receipts::BRIEFED))
    }

    /// `meetings.outcome.ask`, armed for a watch: asks after the grace and once more the next morning, while no
    /// outcome stands; then, or when it runs past the catch-up window, the question rests `unknown` with no ask open.
    /// G9: the typed question to the owner is not in the core; the ask is counted and ends in `meetings.asked`.
    /// Only the pack's own firing runs it.
    pub(super) fn ask(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        own_firing(cx)?;
        let key = armed_about(input)?;
        let (row, watch) = self.armed_watch(view, &key)?;
        let event = watch.event;
        let quiet = |asked, rested| AskDone { event, asked, rested };
        let first_due = ladder::ask_due_secs(watch.end_ms / 1_000, self.int(cx, &keys::OUTCOME_GRACE_SECS));
        // A first firing early under the grace in force today (the grace was raised after the arming) is not used up:
        // it arms again for the right moment and writes nothing.
        let first_due_ms = first_due.saturating_mul(1_000);
        if !watch.settled && watch.asks == 0 && cx.at.0 < first_due_ms {
            return Ok(done(&quiet(false, false), Batch::new()).arming(jobs::OUTCOME_ASK, key, Moment(first_due_ms)));
        }
        let firing = if watch.settled { Ok(None) } else { self.firing_holds(cx, view, core, &row, &watch, first_due_ms, false) };
        let seen = match firing {
            Ok(Some(seen)) => seen,
            Ok(None) => return Ok(done(&quiet(false, false), Batch::new())),
            Err(NoAnswer) => return Ok(done(&quiet(false, false), Batch::new()).arming(jobs::OUTCOME_ASK, key, Moment(cx.at.0.saturating_add(TRY_AGAIN_MS)))),
        };
        let now = cx.at.0 / 1_000;
        let catch_up = self.int(cx, &keys::OUTCOME_CATCH_UP_SECS);
        let rest = |rested| -> Result<Answer, Refusal> {
            let settled = WatchRow { settled: true, ..watch.clone() };
            Ok(done(&quiet(false, rested), put_watch(&key, row.place, &settled)?))
        };
        if !outcomes(&own_claims(cx, view, core, event)).is_empty() {
            return rest(false);
        }
        if watch.asks >= 2 || (watch.asks == 0 && ladder::ask_lapsed(first_due, catch_up, now)) {
            return rest(true);
        }
        let asks = watch.asks + 1;
        // The first ask arms the morning's; the second arms the rest, `meetings.outcome.rested_keep_secs` later.
        let next = if asks == 1 {
            let hour = u8::try_from(self.int(cx, &keys::OUTCOME_RE_ASK_LOCAL_HOUR)).unwrap_or(9);
            let offset = offset_minutes(core, &seen, row.place);
            ladder::re_ask_secs(now, hour, |_| offset)
        } else {
            now.saturating_add(self.int(cx, &keys::OUTCOME_RESTED_KEEP_SECS))
        };
        let asked = WatchRow { asks, ..watch.clone() };
        let answer = done(&quiet(true, false), put_watch(&key, row.place, &asked)?).ending_in(receipts::ASKED);
        Ok(answer.arming(jobs::OUTCOME_ASK, key, Moment(next.saturating_mul(1_000))))
    }

    /// The watch row a job was armed for (the pack's own firing alone gets here).
    fn armed_watch(&self, view: &dyn View, key: &RowKey) -> Result<(Row, WatchRow), Refusal> {
        read_watch(view, key).ok_or_else(|| Refusal::new(words::NO_SUCH_EVENT, "no watched meeting at that key"))
    }

    /// The entry that hears `calendar`'s changes that can make or unmake a meeting (the event, an attendee, its time
    /// kind, its status): each event is read again through `calendar.read` AT THE HEARD ROW'S PLACE (page 15, C-9)
    /// and watched again there (a new time arms the jobs again); a heard explicit cancel said before the start writes
    /// `cancelled_pre_start`, citing the status claim. An erase takes the watch row with the event (`goes_with`). An
    /// event whose read gave NO ANSWER (or whose reconciliation was refused) is handed to `meetings.reconcile`, work
    /// keyed by the event and this act, tried again until calendar answers; calendar's own refusal confirms it.
    pub(super) fn heard(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let heard = HeardChanges::read(input)?;
        // Each event once, at the place of the first heard row about it, with the status claims heard about it.
        let mut events: Vec<Reconcile> = Vec::new();
        for change in heard.changes.iter().filter(|c| !matches!(c.how, HeardHow::Erased | HeardHow::Archived)) {
            let event = if change.kind == calendar::EVENT { Id::from_stored(&change.key.key) } else { claim_of_key(&change.key).map(|(EntityId(e), _)| e) };
            let (Some(event), Some(row)) = (event, view.get(&change.key)) else { continue };
            let status = (change.kind == calendar::STATUS).then(|| change.key.clone());
            match events.iter_mut().find(|r| r.event == event) {
                Some(seen) => seen.cancels.extend(status),
                None => events.push(Reconcile { event, place: row.place, cancels: status.into_iter().collect() }),
            }
        }
        let mut answer = done(&(events.len() as u32), Batch::new());
        for work in events {
            match self.reconciled(cx, view, core, &work) {
                Ok(Some((batch, arms))) => {
                    answer.batch = std::mem::take(&mut answer.batch).and(batch);
                    answer.arms.extend(arms);
                }
                Ok(None) | Err(_) => {
                    let key = [work.event.to_stored().as_slice(), cx.act.to_stored().as_slice()].concat();
                    answer = answer.enqueuing(jobs::RECONCILE, &key, encode(&work));
                }
            }
        }
        Ok(answer)
    }

    /// `meetings.reconcile`, the work of one event the hearing could not finish: done when calendar answered (the
    /// event, or its own refusal); refused `meetings.calendar_no_answer` when it gave none, which the core tries again
    /// with its own back-off (page 12). MEET-N7: a work's act may name no place outside the one it was judged at, so
    /// the read at the heard row's place is refused by the core today and the try never ends done. Only the core
    /// calls it.
    pub(super) fn reconcile(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let work: Reconcile = postcard::from_bytes(&WorkTry::read(input)?.bytes).map_err(|_| unreadable("the bytes of meetings.reconcile"))?;
        let (batch, arms) = self.reconciled(cx, view, core, &work)?.ok_or_else(|| Refusal::new(words::CALENDAR_NO_ANSWER, "calendar.read gave no answer; tried again"))?;
        Ok(Answer { arms, ..done(&1u32, batch) })
    }

    /// One event read again and watched again at the heard row's place, with the heard cancel stated; `None` when
    /// `calendar.read` gave no answer, nothing to write when calendar's own refusal says it is not there.
    fn reconciled(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, work: &Reconcile) -> Result<Option<(Batch, Vec<ArmMove>)>, Refusal> {
        let seen = match read_event_as(core, work.event, Some(work.place)) {
            EventRead::Seen(seen) => *seen,
            EventRead::Absent => return Ok(Some((Batch::new(), Vec::new()))),
            EventRead::NoAnswer => return Ok(None),
        };
        let claims = own_claims(cx, view, core, work.event);
        let (_, mut batch, arms) = self.watch_moves(cx, view, &seen, work.place, facts_of(&seen, &claims))?;
        let start = span_secs(&seen).0;
        let earned = work.cancels.iter().find_map(|key| cancel_earned(cx, view, core, key, work.event, start).ok().map(|value| (key.clone(), value)));
        // A lifecycle cancel goes over silence or an older unknown only; machine evidence an Owner's answer stands
        // over is kept beside it by `meetings.outcome.record`, and the head reads the Owner first.
        if let Some((key, value)) = earned.filter(|(_, value)| ladder::lifecycle_may_state(&outcomes(&claims), value)) {
            let stated = self.state_outcome(cx, view, core, work.event, value, vec![key], derived_source(&writer(cx, core)?), receipts::EARNED, work.place)?;
            batch = batch.and(stated.batch);
        }
        Ok(Some((batch, arms)))
    }
}

/// The zone's offset at the event's start, in minutes east of UTC, from `calendar.occurrences` in the event's own
/// zone (BOOK-N1: the zone rules are calendar's); 0 for an event with no zone or no answer.
fn offset_minutes(core: &dyn CoreCalls, seen: &EventSeen, place: Place) -> i16 {
    let (Some(zone), (start, end)) = (seen.zone.clone(), span_secs(seen)) else { return 0 };
    let query = OccurrencesQuery { event: Some(seen.event), from_utc: start, to_utc: end, zone, cursor: None };
    let args = postcard::to_allocvec(&query).expect("the query encodes");
    match core.call_verb(&calendar::OCCURRENCES, &ActInput { place: Some(place), args, ..ActInput::default() }.encode()) {
        InnerCall::Done(bytes) => postcard::from_bytes::<Occurrences>(&bytes).ok().and_then(|o| o.items.first().map(|i| i.start.offset_minutes)).unwrap_or(0),
        _ => 0,
    }
}
