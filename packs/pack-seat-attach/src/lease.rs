//! The pure parts: the lease of a carried try, the page of a take from a cursor, and the marks of an ack.

use crate::forms::WakeCarried;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;

/// True when the harness made no call for longer than `lease_ms` since `last_call`. A lease of 0 or below reads as
/// the default (`seatattach.lease_ms` has no range yet), never as "gone at once".
pub fn gone(last_call: Moment, at: Moment, lease_ms: i64) -> bool {
    let lease = if lease_ms > 0 { lease_ms as u64 } else { crate::declaration::LEASE_MS as u64 };
    at.0 > last_call.0.saturating_add(lease)
}

/// The wakes of the carried try from `cursor` on, at most `page`, and the cursor to read on from. `handed` counts the
/// wakes of the tries before: a cursor below it starts at the carried try's first wake, one past its end gives none.
/// A page of 0 or below reads as the default (`CHOICE[DISP-8]`: a page size refuses nothing).
pub fn page_from(handed: u64, wakes: &[WakeCarried], cursor: u64, page: i64) -> (Vec<WakeCarried>, u64) {
    let page = if page > 0 { page as usize } else { crate::declaration::WAKES_PAGE as usize };
    let start = cursor.saturating_sub(handed).min(wakes.len() as u64) as usize;
    let taken: Vec<WakeCarried> = wakes[start..].iter().take(page).cloned().collect();
    let next = handed + (start + taken.len()) as u64;
    (taken, next)
}

/// Marks the acknowledged wakes that belong to the try and were not marked yet; answers how many it marked. An id
/// of no wake of the try, and one marked before, changes nothing.
pub fn mark(taken: &mut Vec<Id>, wakes: &[WakeCarried], acked: &[Id]) -> u32 {
    let mut marked = 0;
    for id in acked {
        if wakes.iter().any(|w| &w.wake == id) && !taken.contains(id) {
            taken.push(*id);
            marked += 1;
        }
    }
    marked
}

/// The wakes of the try the harness did not acknowledge, in the try's order.
pub fn undone(wakes: &[WakeCarried], taken: &[Id]) -> Vec<Id> {
    wakes.iter().map(|w| w.wake).filter(|id| !taken.contains(id)).collect()
}
