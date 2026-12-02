//! The watch of one meeting and its two armed jobs, and the entry that hears `calendar`'s changes. A watch row holds
//! ids, times and counts; the brief's job and the question's job are armed for it and read the event again before
//! they write.

use super::reads::{facts_of, span_secs};
use super::{MeetingsBody, believed_about, derived_source, done, outcomes, own_act, read_event, read_watch, watch_key, writer};
use crate::calendar_forms::{EventSeen, Occurrences, OccurrencesQuery};
use crate::forms::{AskDone, BriefDelivered, Evidence, Watched, WatchRow};
use crate::meeting_test;
use crate::{calendar, jobs, keys, kinds, ladder, receipts, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{EntityId, NewRecord, RecordId, claim_of_key};
use core_pack_api::rows::scope::{Moment, Place, level};
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, HeardChanges, HeardHow, InnerCall, armed_about};

/// One step on the armings of the answer.
enum Arm {
    At(Name, RowKey, Moment),
    Off(Name, RowKey),
}

fn with_arms(mut answer: Answer, arms: Vec<Arm>) -> Answer {
    for arm in arms {
        answer = match arm {
            Arm::At(job, key, at) => answer.arming(job, key, at),
            Arm::Off(job, key) => answer.disarming(job, key),
        };
    }
    answer
}

fn put_watch(key: &RowKey, place: Place, row: &WatchRow) -> Result<Batch, Refusal> {
    Draft::in_form(key.clone(), kinds::WATCH, place, row)
        .map(|draft| Batch::new().put(draft))
        .map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the watch row does not write in its form"))
}

impl MeetingsBody {
    /// `meetings.watch`: the watch of one event at the call's place.
    pub(super) fn watch(&self, cx: &ActContext, view: &dyn View, event: Id, place: Place, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let seen = read_event(core, event)?;
        let (watched, batch, arms) = self.watch_moves(cx, view, &seen, place, core)?;
        Ok(with_arms(done(&watched, batch), arms))
    }

    /// Reads the event and its claims, and says what to write and arm: nothing for an event that is no meeting and
    /// gets no brief (a watch that stood goes); else the watch row, the brief at the start less the lead while it
    /// was not delivered for this start, and the question at the end plus the grace while none was asked for this end.
    fn watch_moves(&self, cx: &ActContext, view: &dyn View, seen: &EventSeen, place: Place, core: &dyn CoreCalls) -> Result<(Watched, Batch, Vec<Arm>), Refusal> {
        let event = seen.event;
        let (start, end) = span_secs(seen);
        let facts = facts_of(&believed_about(cx, view, core, event));
        let meeting = !meeting_test::reasons(&facts, start, end).is_empty();
        let briefed = meeting_test::brief_eligible(&facts, start, end, self.switch(cx, &keys::BRIEF_EXTERNAL_ONLY));
        let key = watch_key(event);
        let prior = read_watch(view, &key).map(|(_, watch)| watch);
        let off = |job: Name| Arm::Off(job, key.clone());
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
                arms.push(Arm::At(jobs::BRIEF_DELIVER, key.clone(), Moment(due)));
            }
            None if prior.as_ref().is_some_and(|w| w.brief_due_ms.is_some()) => arms.push(off(jobs::BRIEF_DELIVER)),
            None => {}
        }
        let mut ask_at = None;
        if meeting && !row.settled && row.asks == 0 {
            let due = ladder::ask_due_secs(end, self.int(cx, &keys::OUTCOME_GRACE_SECS)).saturating_mul(1_000);
            ask_at = Some(due);
            arms.push(Arm::At(jobs::OUTCOME_ASK, key.clone(), Moment(due)));
        } else if !meeting {
            arms.push(off(jobs::OUTCOME_ASK));
        }
        let watched = Watched { event, meeting, brief_at: row.brief_due_ms, ask_at };
        Ok((watched, put_watch(&key, place, &row)?, arms))
    }

    /// `meetings.brief.deliver`, armed for a watch: reads the event again; delivers once for this start, while the
    /// meeting has not started; a blank brief writes nothing. Only the pack's own firing delivers.
    pub(super) fn deliver(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let key = armed_about(input)?;
        let (row, watch) = self.armed_watch(cx, view, &key)?;
        let nothing = done(&BriefDelivered { event: watch.event, brief: None, words: 0 }, Batch::new());
        if !own_act(cx) {
            return Ok(nothing);
        }
        let Ok(seen) = read_event(core, watch.event) else { return Ok(nothing) };
        let moved = span_secs(&seen).0.saturating_mul(1_000) != watch.start_ms;
        if moved || watch.brief.is_some() || cx.at.0 >= watch.start_ms {
            return Ok(nothing);
        }
        let Some((assembled, cited)) = self.rendered(cx, view, core, &seen) else { return Ok(nothing) };
        let new = NewRecord {
            place: row.place,
            text: assembled.text,
            fields: Default::default(),
            source: derived_source(cx, core),
            level: level::PRIVATE,
            written_from: cited,
            origin: cx.act.to_stored().to_vec(),
        };
        let (RecordId(brief), batch) = core.memory().put_record(view, self.kind(&kinds::BRIEF), &writer(cx, core), new)?;
        let delivered = WatchRow { brief: Some(brief), brief_due_ms: None, ..watch.clone() };
        let out = BriefDelivered { event: watch.event, brief: Some(brief), words: u32::try_from(assembled.words).unwrap_or(u32::MAX) };
        Ok(done(&out, batch.and(put_watch(&key, row.place, &delivered)?)).ending_in(receipts::BRIEFED))
    }

    /// `meetings.outcome.ask`, armed for a watch: asks after the grace and once more the next morning, while no
    /// outcome stands; then, or when it runs past the catch-up window, the question rests `unknown` with no ask open.
    /// G9: the typed question to the owner is not in the core; the ask is counted and ends in `meetings.asked`.
    /// Only the pack's own firing counts: a call by hand writes nothing.
    pub(super) fn ask(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let key = armed_about(input)?;
        let (row, watch) = self.armed_watch(cx, view, &key)?;
        let event = watch.event;
        let quiet = |asked, rested| AskDone { event, asked, rested };
        if watch.settled || !own_act(cx) {
            return Ok(done(&quiet(false, false), Batch::new()));
        }
        let Ok(seen) = read_event(core, event) else { return Ok(done(&quiet(false, false), Batch::new())) };
        let (start, end) = span_secs(&seen);
        let claims = believed_about(cx, view, core, event);
        let facts = facts_of(&claims);
        let meeting = !meeting_test::reasons(&facts, start, end).is_empty();
        let now = cx.at.0 / 1_000;
        let catch_up = self.int(cx, &keys::OUTCOME_CATCH_UP_SECS);
        let first_due = ladder::ask_due_secs(end, self.int(cx, &keys::OUTCOME_GRACE_SECS));
        let rest = |rested| -> Result<Answer, Refusal> {
            let settled = WatchRow { settled: true, ..watch.clone() };
            Ok(done(&quiet(false, rested), put_watch(&key, row.place, &settled)?))
        };
        if !ladder::ask_is_due(meeting, facts.cancelled, &outcomes(&claims)) {
            return rest(false);
        }
        if watch.asks >= 2 || (watch.asks == 0 && ladder::ask_lapsed(first_due, catch_up, now)) {
            return rest(true);
        }
        let asks = watch.asks + 1;
        // The first ask arms the morning's; the second arms the rest, one catch-up window later.
        let next = if asks == 1 {
            let hour = u8::try_from(self.int(cx, &keys::OUTCOME_RE_ASK_LOCAL_HOUR).min(23)).unwrap_or(9);
            let offset = offset_minutes(core, &seen);
            ladder::re_ask_secs(now, hour, |_| offset)
        } else {
            now.saturating_add(catch_up)
        };
        let asked = WatchRow { asks, ..watch.clone() };
        let answer = done(&quiet(true, false), put_watch(&key, row.place, &asked)?).ending_in(receipts::ASKED);
        Ok(answer.arming(jobs::OUTCOME_ASK, key, Moment(next.saturating_mul(1_000))))
    }

    /// The watch row a job was armed for. The pack's own firing ends quietly on a row it is not given; a call by
    /// hand is cut to the call's place, and a row out of reach is one that is not there.
    fn armed_watch(&self, cx: &ActContext, view: &dyn View, key: &RowKey) -> Result<(core_pack_api::rows::store::Row, WatchRow), Refusal> {
        let found = read_watch(view, key).filter(|(row, _)| own_act(cx) || row.place.is_inside(&cx.place));
        found.ok_or_else(|| Refusal::new(words::NO_SUCH_EVENT, "no watched meeting at that key at the call's place"))
    }

    /// The entry that hears `calendar.event` and `calendar.status`: a written or changed event is watched again at
    /// its own place (a new time arms the jobs again); a cancellation said before the start writes
    /// `cancelled_pre_start`, citing the status claim. An erase takes the watch row with the event (`goes_with`).
    pub(super) fn heard(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let heard = HeardChanges::read(input)?;
        let mut events: Vec<Id> = Vec::new();
        for change in &heard.changes {
            if matches!(change.how, HeardHow::Erased | HeardHow::Archived) {
                continue;
            }
            let event = if change.kind == calendar::EVENT { Id::from_stored(&change.key.key) } else { claim_of_key(&change.key).map(|(EntityId(e), _)| e) };
            if let Some(event) = event.filter(|e| !events.contains(e)) {
                events.push(event);
            }
        }
        let mut answer = done(&(events.len() as u32), Batch::new());
        let mut batch = Batch::new();
        let mut arms = Vec::new();
        for event in events {
            let Some(place) = view.get(&RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, event)).map(|row| row.place) else { continue };
            let Ok(seen) = read_event(core, event) else { continue };
            let (moved_batch, moved_arms) = match self.watch_moves(cx, view, &seen, place, core) {
                Ok((_, b, a)) => (b, a),
                Err(_) => continue,
            };
            batch = batch.and(moved_batch);
            arms.extend(moved_arms);
            if let Some(cancel) = self.cancel_before_start(cx, view, core, &seen, place)? {
                batch = batch.and(cancel);
            }
        }
        answer.batch = batch;
        Ok(with_arms(answer, arms))
    }

    /// A believed `calendar.status` of `cancelled` heard before the start, with no outcome yet: `cancelled_pre_start`
    /// on the machine's basis, its source the status claim.
    fn cancel_before_start(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, seen: &EventSeen, place: Place) -> Result<Option<Batch>, Refusal> {
        let claims = believed_about(cx, view, core, seen.event);
        if !outcomes(&claims).is_empty() {
            return Ok(None);
        }
        let Some(status) = claims.iter().find(|b| b.claim.predicate == calendar::STATUS && b.claim.value.starts_with("cancelled;")) else { return Ok(None) };
        let Some(value) = ladder::earned(span_secs(seen).0, Evidence::CancelReceived, cx.at.0 / 1_000) else { return Ok(None) };
        let batch = self.state_outcome_at(cx, view, core, seen.event, value, vec![status.key.clone()], derived_source(cx, core), place)?;
        Ok(Some(batch))
    }
}

/// The zone's offset at the event's start, in minutes east of UTC, from `calendar.occurrences` in the event's own
/// zone (BOOK-N1: the zone rules are calendar's); 0 for an event with no zone or no answer.
fn offset_minutes(core: &dyn CoreCalls, seen: &EventSeen) -> i16 {
    let (Some(zone), (start, end)) = (seen.zone.clone(), span_secs(seen)) else { return 0 };
    let query = OccurrencesQuery { event: Some(seen.event), from_utc: start, to_utc: end, zone, cursor: None };
    let args = postcard::to_allocvec(&query).expect("the query encodes");
    match core.call_verb(&calendar::OCCURRENCES, &ActInput { args, ..ActInput::default() }.encode()) {
        InnerCall::Done(bytes) => postcard::from_bytes::<Occurrences>(&bytes).ok().and_then(|o| o.items.first().map(|i| i.start.offset_minutes)).unwrap_or(0),
        _ => 0,
    }
}
