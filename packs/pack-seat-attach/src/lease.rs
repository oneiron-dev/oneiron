//! The pure parts: the lease of a carried try, the page of a take from a cursor, the marks of an ack, and every move
//! of an attachment row (attach, hand-over, ack, result, detach), so one property drives them in any order.

use crate::forms::{Acked, AttachmentRow, CarriedTry, EndedTry, HarnessEnd, SeatEnd, SeatEnded, SeatRun, StreamLeft, StreamMark};
use crate::{STREAM_OUTSIDE_TOOL, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::{Moment, Place};
use std::collections::BTreeSet;

/// The lease in milliseconds, computed ONCE from `seatattach.lease_ms`: a value of 0 or below reads as the default
/// (the key has no range yet), never as "gone at once" nor as a park of 1 ms. The park and `gone` use this number.
pub fn lease_of(lease_ms: i64) -> u64 {
    if lease_ms > 0 { lease_ms as u64 } else { crate::declaration::LEASE_MS as u64 }
}

/// True when more than `lease` ms passed since `last_call` (the newest of the harness's last recorded `alive`, ack or
/// result, or the hand-over of the try).
pub fn gone(last_call: Moment, at: Moment, lease: u64) -> bool {
    at.0 > last_call.0.saturating_add(lease)
}

/// The wakes of the carried try from `cursor` on, at most `page`, and the cursor to read on from. `handed` counts the
/// wakes of the tries before: a cursor below it starts at the carried try's first wake, one past its end gives none.
/// A page of 0 or below reads as the default (`CHOICE[DISP-8]`: a page size refuses nothing).
pub fn page_from(handed: u64, wakes: &[Id], cursor: u64, page: i64) -> (Vec<Id>, u64) {
    let page = if page > 0 { page as usize } else { crate::declaration::WAKES_PAGE as usize };
    let start = cursor.saturating_sub(handed).min(wakes.len() as u64) as usize;
    let taken: Vec<Id> = wakes[start..].iter().take(page).copied().collect();
    let next = handed + (start + taken.len()) as u64;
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
        Some(a) if a.carried.is_some() => Err(Refusal::new(words::TRY_CARRIED, "the standing attachment carries a try: its result, its lease or a detach ends it first")),
        Some(a) => Ok(AttachmentRow { by, harness, place, attached: true, at, ..a.clone() }),
        None => Ok(AttachmentRow { agent, by, harness, place, attached: true, at, handed: 0, carried: None, ended: None, ended_runs: BTreeSet::new() }),
    }
}

/// The carried try is closed with `end`: it is carried no more, its wakes enter the cursor's base, and the answer is
/// kept for every later hand-over of that run id from `landed` on (the kept end); the run id joins `ended_runs`.
fn close(a: &mut AttachmentRow, c: CarriedTry, end: SeatEnd, landed: u32) -> SeatEnded {
    let streams = c.streams.iter().map(|s| StreamLeft { label: STREAM_OUTSIDE_TOOL, bytes: Vec::new(), used_a_secret: s.used_a_secret }).collect();
    let answer = SeatEnded { end, undone: undone(&c.wakes, &c.taken), streams };
    a.handed += c.wakes.len() as u64;
    a.ended_runs.insert(c.id);
    a.ended = Some(EndedTry { id: c.id, landed, answer: answer.clone() });
    answer
}

fn harness_end(end: &HarnessEnd) -> SeatEnd {
    match end {
        HarnessEnd::Ended => SeatEnd::Ended,
        HarnessEnd::Failed { word } => SeatEnd::Failed { word: word.clone() },
    }
}

/// The attachment ends. A carried try ends IN THIS SAME WRITE, whatever the dispatcher does later: with the harness's
/// end when it handed one, else as "seat gone"; the carry is cleared and every later hand-over of that run id is
/// answered with that kept end. Answers the run id ended as "seat gone", if any.
pub fn detach(a: &mut AttachmentRow) -> Option<Id> {
    a.attached = false;
    let c = a.carried.take()?;
    let gone_now = c.end.is_none().then_some(c.id);
    let end = c.end.as_ref().map_or(SeatEnd::Failed { word: words::SEAT_GONE }, harness_end);
    close(a, c, end, 0);
    gone_now
}

pub fn not_this_try() -> Refusal {
    Refusal::new(words::NOT_THIS_TRY, "the attachment carries no such try")
}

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
/// was the first (a repeat changes nothing).
pub fn result(a: &mut AttachmentRow, run: &Id, end: HarnessEnd, streams: &[StreamLeft], at: Moment) -> Result<bool, Refusal> {
    let c = carried_try(a, run)?;
    if c.end.is_some() {
        return Ok(false);
    }
    c.end = Some(end);
    // A row of the pack's own table holds no word of content (DISP-N2 for a stream that used a secret).
    c.streams = streams.iter().map(|s| StreamMark { used_a_secret: s.used_a_secret }).collect();
    c.last_call = at;
    Ok(true)
}

/// The answer of `dispatch.seat.run` for `request`, and whether the row changed. `last_alive`: the newest recorded
/// `alive` of the agent (a read the Gate logs), which renews the lease as an ack does. A new try is carried and parked
/// for the lease; a later try of the same run answers the harness's end, "seat gone" once the lease lapsed, or parks
/// again. A try of the run this seat last answered with an end (the entry's commit landed and the try's own was
/// lost, or a detach ended it) is answered the same and changes nothing: one carry, one end. A try of any other run
/// that ended once on this attachment is refused `not_this_try`: never carried again.
pub fn hand_over(a: &mut AttachmentRow, request: SeatRun, at: Moment, lease: u64, last_alive: Option<Moment>) -> Result<(SeatEnded, bool), Refusal> {
    let parked = SeatEnded { end: SeatEnd::Parked { after_ms: lease, left: Vec::new() }, undone: Vec::new(), streams: Vec::new() };
    if let Some(e) = a.ended.as_ref().filter(|e| e.id == request.id && request.landed >= e.landed) {
        return Ok((e.answer.clone(), false));
    }
    if a.ended_runs.contains(&request.id) {
        return Err(Refusal::new(words::NOT_THIS_TRY, "that run already ended once on this seat: it is not carried again"));
    }
    let renewed = renew(a, last_alive);
    match a.carried.take() {
        Some(c) if c.id == request.id => {
            let end = match &c.end {
                Some(end) => harness_end(end),
                None if gone(c.last_call, at, lease) => SeatEnd::Failed { word: words::SEAT_GONE },
                None => {
                    a.carried = Some(c);
                    return Ok((parked, renewed));
                }
            };
            Ok((close(a, c, end, request.landed), true))
        }
        carried if !a.attached => {
            a.carried = carried;
            Err(Refusal::new(words::AGENT_NOT_NAMED_HERE, "the harness of that agent was detached on this machine"))
        }
        Some(c) if c.end.is_none() && !gone(c.last_call, at, lease) => {
            a.carried = Some(c);
            Err(Refusal::new(words::NOT_THIS_TRY, "the attachment carries another live try of that agent"))
        }
        old => {
            // A try dropped here (its lease lapsed, or its result was never handed back) ended too: never carried again.
            a.ended_runs.extend(old.as_ref().map(|c| c.id));
            a.handed += old.map_or(0, |c| c.wakes.len() as u64);
            let wakes = request.wakes.iter().map(|w| w.wake).collect();
            a.carried = Some(CarriedTry { run: request.run, id: request.id, wakes, taken: BTreeSet::new(), last_call: at, end: None, streams: Vec::new() });
            Ok((parked, true))
        }
    }
}
