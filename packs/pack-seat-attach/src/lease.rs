//! The pure parts: the lease of a carried try, the page of a take from a cursor, the marks of an ack, and every move
//! of an attachment row (attach, hand-over, ack, result, detach), so one property drives them in any order.

use crate::forms::{
    Acked, AttachmentRow, Cancelled, CarriedTry, EndedTry, ForkSpec, HarnessEnd, HarnessWant,
    InboxPlace, MarkedEnd, RunRef, SeatEnd, SeatRun, StreamMark,
};
use crate::words;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::{Moment, Place};
use std::collections::BTreeSet;

/// The lease in milliseconds, computed ONCE from `seatattach.lease_ms`: a value of 0 or below reads as the default
/// (the key has no range yet), never as "gone at once" nor as a park of 1 ms. The park and `gone` use this number.
pub fn lease_of(lease_ms: i64) -> u64 {
    if lease_ms > 0 { lease_ms as u64 } else { crate::declaration::LEASE_MS as u64 }
}

/// How many ended tries may wait unanswered, the carried try counted, computed ONCE from `seatattach.ended_kept`:
/// `None` (the key is not set) is any number, and a value below 1 reads as 1, the least with which a seat carries a
/// try. No end is ever dropped: while they are full, no new run is carried (`hand_over` gives it back).
pub fn kept_of(ended_kept: Option<i64>) -> usize {
    ended_kept.map_or(usize::MAX, |kept| {
        usize::try_from(kept.max(1)).unwrap_or(usize::MAX)
    })
}

/// True when more than `lease` ms passed since `last_call` (the newest of the harness's last recorded `alive`, ack or
/// result, or the hand-over of the try).
pub fn gone(last_call: Moment, at: Moment, lease: u64) -> bool {
    at.0 > last_call.0.saturating_add(lease)
}

/// The wakes of the carried try from `cursor` on, at most `page`, and the cursor to read on from. `handed` counts the
/// wakes of the tries before: a cursor below it starts at the carried try's first wake. At or
/// past the end, the page is empty and the cursor stays put.
/// A page of 0 or below reads as the default (`CHOICE[DISP-8]`: a page size refuses nothing).
pub fn page_from(handed: u64, wakes: &[Id], cursor: u64, page: i64) -> (Vec<Id>, u64) {
    if cursor >= handed.saturating_add(wakes.len() as u64) {
        return (Vec::new(), cursor);
    }
    let page = if page > 0 { page as usize } else { crate::declaration::WAKES_PAGE as usize };
    let start = cursor.saturating_sub(handed) as usize;
    let taken: Vec<Id> = wakes[start..].iter().take(page).copied().collect();
    let next = handed.saturating_add((start + taken.len()) as u64);
    (taken, next)
}

/// Marks the acknowledged wakes that belong to the try and were not marked yet; answers how many it marked. An id
/// of no wake of the try, and one marked before, changes nothing. Sets: the ack's ids are the caller's, unbounded.
pub fn mark(taken: &mut BTreeSet<Id>, wakes: &[Id], acked: &[Id]) -> u32 {
    let of_the_try: BTreeSet<&Id> = wakes.iter().collect();
    acked.iter().filter(|id| of_the_try.contains(id) && taken.insert(**id)).count() as u32
}

/// The wakes of the try the harness did not acknowledge, in the try's order.
pub fn undone(wakes: &[Id], taken: &BTreeSet<Id>) -> Vec<Id> {
    wakes.iter().filter(|id| !taken.contains(id)).copied().collect()
}

/// A new attachment, or the stored one attached again by `by`. Another person's standing attachment detaches first;
/// a re-attach of a standing attachment that carries a try waits for that try's end (the try's place lies inside the
/// attachment's). A detached attachment carries no try (`detach` ends it), so after a detach an attach always lands.
pub fn attach(stored: Option<&AttachmentRow>, agent: Id, by: Id, harness: String, place: Place, at: Moment) -> Result<AttachmentRow, Refusal> {
    match stored {
        Some(a) if a.attached && a.by != by => Err(Refusal::new(words::ATTACHED_BY_ANOTHER, "another person's attachment of that agent stands here: it detaches first")),
        Some(a) if a.carried.as_ref().is_some_and(|c| c.run.is_some() || c.end.is_none()) => {
            Err(Refusal::new(
                words::TRY_CARRIED,
                "the standing attachment carries a try: its result, its lease or a detach ends it first",
            ))
        }
        Some(a) => {
            let mut row = AttachmentRow {
                by,
                harness,
                place,
                attached: true,
                at: if a.attached { a.at } else { at },
                ..a.clone()
            };
            // The child fill cannot write back. Keep its exact answer until dispatch hears it.
            if let Some(child) = row.carried.take() {
                close_unanswered(&mut row, child);
            }
            Ok(row)
        }
        None => Ok(AttachmentRow { agent, by, harness, place, attached: true, at, handed: 0, carried: None, ended: None, unanswered: Vec::new(), occurrences_to: None }),
    }
}

/// The carried try is closed with `end`: it is carried no more and its wakes enter the cursor's base. Answers its
/// kept end, for every later hand-over of that run id from `landed` on.
fn close(a: &mut AttachmentRow, c: CarriedTry, end: SeatEnd, landed: u32) -> EndedTry {
    a.handed += c.wakes.len() as u64;
    EndedTry {
        id: c.id,
        child: c.run.is_none(),
        landed,
        answer: MarkedEnd {
            end,
            undone: undone(&c.wakes, &c.taken),
            streams: c.streams,
        },
    }
}

/// A carried try ends with no try of the dispatcher there to hear it (a detach, or a try of another run): with the
/// harness's end when it handed one, else as "seat gone". Its end is kept until its run's next try is answered with
/// it, and never dropped: `hand_over` carries a new run only while the kept ends and the carried try stay within
/// `seatattach.ended_kept`, so this push keeps the row within it too.
fn close_unanswered(a: &mut AttachmentRow, c: CarriedTry) {
    if c.occurrence.is_some() {
        return close_occurrence(a, c);
    }
    let end = c.end.as_ref().map_or(SeatEnd::Failed { word: words::SEAT_GONE }, harness_end);
    let e = close(a, c, end, 0);
    a.unanswered.push(e);
}

/// The try of a scheduled occurrence, as the seat carries it from the wake of a job's firing: its id is the firing's
/// work, its one wake is that wake, and it says by itself which fork it is (an occurrence fork on that wake) and the
/// lane that fork is driven on. `at`: when the wake was recorded.
pub fn occurrence(agent: Id, work: Id, wake: Id, at: Moment) -> CarriedTry {
    let spec = ForkSpec::occurrence(wake, HarnessWant::default());
    let lane_key = Some(spec.lane(forms_dispatch::this_vault(), agent, work));
    CarriedTry {
        run: None,
        id: work,
        wakes: vec![wake],
        taken: BTreeSet::new(),
        last_call: at,
        end: None,
        streams: Vec::new(),
        wrap_at: None,
        fork_spec: Some(spec),
        lane_key,
        stop_rev: 0,
        stop_reason: None,
        occurrence: Some(at),
    }
}

/// True when the seat has an occurrence at `place` behind it: one that ended here, or an older one.
pub fn occurrence_is_behind(a: &AttachmentRow, place: InboxPlace) -> bool {
    a.occurrences_to.is_some_and(|to| place <= to)
}

/// A scheduled occurrence is closed by the seat itself, and no end of it is kept: nobody asked for it, so no try of
/// a dispatcher comes to hear one, and what it did stands in the vault. Its wake stays in the inbox for good, so the
/// seat moves on past it (`occurrences_to`) and never carries it again.
fn close_occurrence(a: &mut AttachmentRow, c: CarriedTry) {
    a.handed += c.wakes.len() as u64;
    if let (Some(at), Some(&wake)) = (c.occurrence, c.wakes.first()) {
        a.occurrences_to = a.occurrences_to.max(Some(InboxPlace { at, wake }));
    }
}

/// An occurrence that has its end is carried no longer.
fn close_an_ended_occurrence(a: &mut AttachmentRow) {
    if let Some(c) = a.carried.take_if(|c| c.occurrence.is_some() && c.end.is_some()) {
        close_occurrence(a, c);
    }
}

/// True when the try's run has passed its own end (`wrap_at`) with no result. It stops only what KEEPS the try
/// alive: the next hand-over ends it as "seat gone" whatever `alive` calls came, and an `alive` past it renews
/// nothing (its answer shows `wrap_at`). Ack and result still land while the try is carried, by the one rule that
/// holds after a lapsed lease too: until the try ends at the dispatcher's next hand-over.
pub fn past_wrap(c: &CarriedTry, at: Moment) -> bool {
    c.end.is_none() && c.wrap_at.is_some_and(|w| at > w)
}

fn harness_end(end: &HarnessEnd) -> SeatEnd {
    match end {
        HarnessEnd::Ended => SeatEnd::Ended,
        HarnessEnd::Failed { word } => SeatEnd::Failed { word: word.clone() },
    }
}

/// The attachment ends. A carried try ends IN THIS SAME WRITE, whatever the dispatcher does later: with the harness's
/// end when it handed one, else as "seat gone"; the carry is cleared and the next hand-over of that run id is
/// answered with that kept end. Answers the run id ended as "seat gone", if any.
pub fn detach(a: &mut AttachmentRow) -> Option<Id> {
    a.attached = false;
    let c = a.carried.take()?;
    let gone_now = c.end.is_none().then_some(c.id);
    close_unanswered(a, c);
    gone_now
}

/// A finished run must neither hold the seat by its heartbeats nor be offered again.
pub(crate) fn has_ended(a: &AttachmentRow, id: Id) -> bool {
    a.ended.as_ref().is_some_and(|e| e.id == id)
        || a.unanswered.iter().any(|e| e.id == id)
        || a.carried.as_ref().is_some_and(|c| c.id == id && c.end.is_some())
}

/// The port's "not now": the seat did not start the try, and nothing changed.
pub fn gave_back() -> MarkedEnd {
    MarkedEnd {
        end: SeatEnd::GaveBack,
        undone: Vec::new(),
        streams: Vec::new(),
    }
}

pub fn not_this_try() -> Refusal {
    Refusal::new(words::NOT_THIS_TRY, "the attachment carries no such try")
}

/// The carried try of `run`, whether its lease lapsed or its run passed its `wrap_at`: both end it only at the
/// dispatcher's next hand-over, so an ack or a result before that lands, the same either way.
fn carried_try<'a>(a: &'a mut AttachmentRow, run: &Id) -> Result<&'a mut CarriedTry, Refusal> {
    a.carried.as_mut().filter(|c| &c.id == run).ok_or_else(not_this_try)
}

/// The newest recorded `alive` of the agent, copied into the carried try when it is newer than its `last_call`;
/// answers whether it was. The lease runs from the newest of that moment, the last ack and the last result.
pub fn renew(a: &mut AttachmentRow, newest: Option<Moment>) -> bool {
    match (a.carried.as_mut(), newest) {
        (Some(c), Some(t)) if t > c.last_call => {
            c.last_call = t;
            true
        }
        _ => false,
    }
}

/// An ack of the carried try, and whether the row changed. Before the try's result it marks the wakes not marked yet
/// and renews the lease (an ack with no ids is a keep-alive). After the result it changes nothing: no mark, no lease
/// (the lease runs no more), so what the dispatcher is told as `undone` is what stood at the result.
pub fn ack(a: &mut AttachmentRow, run: &Id, wakes: &[Id], at: Moment) -> Result<(Acked, bool), Refusal> {
    let c = carried_try(a, run)?;
    if c.end.is_some() {
        return Ok((Acked { run: *run, marked: 0, taken: c.taken.len() as u32 }, false));
    }
    let marked = mark(&mut c.taken, &c.wakes, wakes);
    c.last_call = at;
    Ok((Acked { run: *run, marked, taken: c.taken.len() as u32 }, true))
}

/// The first result ends the try (the lease runs no more) and keeps each stream's mark, no byte; answers whether it
/// was the first (a repeat changes nothing). A scheduled occurrence is closed with it: there is no such try after.
pub fn result(
    a: &mut AttachmentRow,
    run: &Id,
    end: HarnessEnd,
    streams: &[StreamMark],
    at: Moment,
) -> Result<bool, Refusal> {
    let c = carried_try(a, run)?;
    if c.end.is_some() {
        return Ok(false);
    }
    c.end = Some(end);
    // A row of the pack's own table holds no word of content (DISP-N2 for a stream that used a secret).
    c.streams = streams.to_vec();
    c.last_call = at;
    close_an_ended_occurrence(a);
    Ok(true)
}

/// A cancel of the carried try, and whether the row changed: it ends with [`words::CANCELLED`], with no stream, and
/// counts its stop. A try that ended by itself keeps its own end, and a repeat changes nothing. A scheduled
/// occurrence is closed with it: its harness hears the stop as "no such try".
pub fn cancel(
    a: &mut AttachmentRow,
    run: &Id,
    reason: String,
    at: Moment,
) -> Result<(Cancelled, bool), Refusal> {
    let said = |first, stop_rev| Cancelled { run: *run, first, stop_rev };
    let Some(c) = a.carried.as_mut().filter(|c| &c.id == run) else {
        let ends = a.ended.iter().chain(&a.unanswered);
        let cancelled = SeatEnd::Failed { word: words::CANCELLED };
        let end = ends.into_iter().find(|e| &e.id == run).ok_or_else(not_this_try)?;
        return Ok((said(false, u64::from(end.answer.end == cancelled)), false));
    };
    if c.end.is_some() {
        return Ok((said(false, c.stop_rev), false));
    }
    c.end = Some(HarnessEnd::Failed { word: words::CANCELLED });
    c.stop_rev += 1;
    c.stop_reason = Some(reason).filter(|reason| !reason.trim().is_empty());
    c.last_call = at;
    let stop_rev = c.stop_rev;
    close_an_ended_occurrence(a);
    Ok((said(true, stop_rev), true))
}

/// The answer of `dispatch.seat.run` for `request`, and whether the row changed. `last_alive` is
/// the carried run's newest heartbeat. A new try is carried and parked for the lease; a later try
/// of the same run answers the harness's end, "seat gone" once the lease lapsed or the run's
/// `wrap_at` passed, or parks again. A try of the run this seat last answered (the entry's commit
/// landed and the try's own was lost) is answered the same and changes nothing; an older try of it is refused. A try
/// of a run that ended here unanswered (`unanswered`) is answered with its kept end, which is then the last answered:
/// one carry, one end, never carried again. A carried try of another run that ended (its result landed, its lease
/// lapsed or its wrap passed) is closed with its kept end before the new try is carried. No end is ever dropped:
/// while the kept ends and the carried try fill `kept`, a new run is given back (`GaveBack`, the port's "not now":
/// nothing changes) until the dispatcher has heard one. An answer that keeps a try carried copies
/// in the newest `alive` so the caller may delete the recorded calls. A give-back keeps the calls.
pub fn hand_over(
    a: &mut AttachmentRow,
    request: SeatRun,
    at: Moment,
    lease: u64,
    kept: usize,
    last_alive: Option<Moment>,
) -> Result<(MarkedEnd, bool), Refusal> {
    let parked = MarkedEnd {
        end: SeatEnd::Parked {
            after_ms: lease,
            left: Vec::new(),
        },
        undone: Vec::new(),
        streams: Vec::new(),
    };
    if let Some(e) = a.ended.as_ref().filter(|e| e.id == request.id) {
        if request.landed < e.landed {
            return Err(Refusal::new(
                words::NOT_THIS_TRY,
                "an older try of a run this seat answered with its end",
            ));
        }
        return Ok((e.answer.clone(), renew(a, last_alive)));
    }
    if let Some(i) = a.unanswered.iter().position(|e| e.id == request.id) {
        renew(a, last_alive);
        let e = a.unanswered.remove(i);
        let answer = e.answer.clone();
        a.ended = Some(EndedTry { landed: request.landed, ..e });
        return Ok((answer, true));
    }
    // Count the newest call for the lease, but leave it in the log on a give-back.
    let lapsed = |c: &CarriedTry| {
        let last_call = last_alive.map_or(c.last_call, |t| t.max(c.last_call));
        c.end.is_none() && (gone(last_call, at, lease) || past_wrap(c, at))
    };
    // An occurrence whose harness went away holds the seat no longer, and leaves no end to be kept.
    if a.attached
        && let Some(c) = a.carried.take_if(|c| c.occurrence.is_some() && lapsed(c))
    {
        close_occurrence(a, c);
    }
    match a.carried.take() {
        Some(c) if c.id == request.id => {
            let end = match &c.end {
                Some(end) => harness_end(end),
                None if lapsed(&c) => SeatEnd::Failed { word: words::SEAT_GONE },
                None => {
                    a.carried = Some(c);
                    return Ok((parked, renew(a, last_alive)));
                }
            };
            let e = close(a, c, end, request.landed);
            let answer = e.answer.clone();
            a.ended = Some(e);
            Ok((answer, true))
        }
        carried if !a.attached => {
            a.carried = carried;
            Err(Refusal::new(words::AGENT_NOT_NAMED_HERE, "the harness of that agent was detached on this machine"))
        }
        Some(c) if c.end.is_none() && !lapsed(&c) => {
            a.carried = Some(c);
            // A spawned child has its own queued work. Leave it there until this carry ends.
            if request.child.is_some() {
                return Ok((gave_back(), false));
            }
            Err(Refusal::new(words::NOT_THIS_TRY, "the attachment carries another live try of that agent"))
        }
        old if a.unanswered.len() + usize::from(old.is_some()) >= kept.max(1) => {
            a.carried = old;
            Ok((gave_back(), false))
        }
        old => {
            if let Some(c) = old {
                close_unanswered(a, c);
            }
            let wakes = request.wakes.iter().map(|w| w.wake).collect();
            let fork_spec = request.child.and_then(|child| child.fork_spec);
            let lane_key = match (&fork_spec, &request.run) {
                (Some(spec), RunRef::Child { asker, child }) => {
                    Some(spec.lane(forms_dispatch::this_vault(), *asker, *child))
                }
                _ => None,
            };
            a.carried = Some(CarriedTry {
                run: Some(request.run),
                id: request.id,
                wakes,
                taken: BTreeSet::new(),
                last_call: at,
                end: None,
                streams: Vec::new(),
                wrap_at: request.wrap_at,
                fork_spec,
                lane_key,
                stop_rev: 0,
                stop_reason: None,
                occurrence: None,
            });
            Ok((parked, true))
        }
    }
}
