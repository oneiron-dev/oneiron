// PORTED FROM crates/oneiron-server/src/oneironer/dispatcher/fair.rs @ fc850abbb26
// and crates/oneiron-server/src/oneironer/dispatcher/policy.rs, capacity.rs (the room rule) @ fc850abbb26
//! Turns between calls (old FIX 6755 rulings 3 and 4, FIX 9519).
//!
//! Claims that wait for room in a class are served in turn across callers and oldest first within each: a caller
//! with a long backlog takes one claim, then every other caller waiting takes one, before it takes its next. A claim
//! withdrawn while it waits leaves the queue at once, and the claim behind it is next. Nothing is refused for a
//! backlog: the pending caps pace alone, and every waiting claim is owed its room.
//!
//! Live goes before bulk at every unit, but not for ever: after `live_streak_cap` live units in a row, a worker that
//! holds a waiting bulk call takes one bulk unit before its next live one. A running unit is never pre-empted.
//!
//! The waiting itself (a condvar, an async signal), the clock and the restart back-off are the spine's; this module
//! is the state table and the rules it is read by.

use std::collections::{BTreeMap, BTreeSet};

/// Ceiling on the claims waiting in one class: far above both pending caps; it only keeps the process alive.
pub const WAITING_CLAIMS_AT_MOST: usize = 1 << 20;

/// The two classes of work.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum WorkClass {
    /// A person waits for it.
    Live,
    /// Nobody waits: a backlog.
    Bulk,
}

/// The dispatcher's numbers, each one Setting of the pack (`local.dispatch.*`); `Default` is today's value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DispatchCaps {
    /// Live units run in a row while a bulk call waits; the next unit then goes to bulk.
    pub live_streak_cap: usize,
    /// Live calls one worker runs as one unit: one turn, no live micro-batch.
    pub live_batch_cap: usize,
    /// Bulk calls one worker takes as one unit, at most.
    pub bulk_batch_cap: usize,
    /// Live calls claimed and not yet answered, queued or running.
    pub live_pending_cap: usize,
    /// Bulk calls claimed and not yet answered, queued or running.
    pub bulk_pending_cap: usize,
}

impl Default for DispatchCaps {
    fn default() -> Self {
        Self { live_streak_cap: 8, live_batch_cap: 1, bulk_batch_cap: 8, live_pending_cap: 64, bulk_pending_cap: 64 }
    }
}

impl DispatchCaps {
    /// The pending cap of `class`.
    pub fn pending_cap(&self, class: WorkClass) -> usize {
        match class {
            WorkClass::Live => self.live_pending_cap,
            WorkClass::Bulk => self.bulk_pending_cap,
        }
    }

    /// The batch cap of `class`.
    pub fn batch_cap(&self, class: WorkClass) -> usize {
        match class {
            WorkClass::Live => self.live_batch_cap,
            WorkClass::Bulk => self.bulk_batch_cap,
        }
    }
}

/// A claim could not enter its queue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClaimRefusal {
    /// The class already holds [`WAITING_CLAIMS_AT_MOST`] waiting claims.
    TooManyWaiting,
}

/// The claims waiting for room in one class, and the callers they belong to in the order their turns come round.
/// Every step is a lookup in an ordered map: no scan of the queue.
#[derive(Clone, Debug)]
struct ClassQueue<C> {
    /// Each caller's waiting tickets; the smallest is the oldest.
    by_caller: BTreeMap<C, BTreeSet<u64>>,
    caller_of: BTreeMap<u64, C>,
    /// Each caller with a waiting claim, once, by the number of its turn; the smallest turn is the front.
    turns: BTreeMap<u64, C>,
    turn_of: BTreeMap<C, u64>,
    next_turn: u64,
}

impl<C> Default for ClassQueue<C> {
    fn default() -> Self {
        Self {
            by_caller: BTreeMap::new(),
            caller_of: BTreeMap::new(),
            turns: BTreeMap::new(),
            turn_of: BTreeMap::new(),
            next_turn: 0,
        }
    }
}

impl<C: Ord + Clone> ClassQueue<C> {
    fn join_turns_at_the_back(&mut self, caller: &C) {
        let turn = self.next_turn;
        self.next_turn += 1;
        self.turns.insert(turn, caller.clone());
        self.turn_of.insert(caller.clone(), turn);
    }

    fn enqueue(&mut self, id: u64, caller: &C) {
        if !self.turn_of.contains_key(caller) {
            self.join_turns_at_the_back(caller);
        }
        self.by_caller.entry(caller.clone()).or_default().insert(id);
        self.caller_of.insert(id, caller.clone());
    }

    /// The claim whose turn it is: the oldest of the caller at the front.
    fn head(&self) -> Option<u64> {
        let (_, caller) = self.turns.first_key_value()?;
        self.by_caller.get(caller)?.first().copied()
    }

    /// Takes claim `id` out; whether it was waiting. Its caller's turn passes to the next caller when `served` and it
    /// was at the front, and the caller leaves the turns once it has no claim left.
    fn take(&mut self, id: u64, served: bool) -> bool {
        let Some(caller) = self.caller_of.remove(&id) else { return false };
        let more = match self.by_caller.get_mut(&caller) {
            Some(tickets) => {
                tickets.remove(&id);
                !tickets.is_empty()
            }
            None => false,
        };
        if !more {
            self.by_caller.remove(&caller);
        }
        let at_front = self.turns.first_key_value().is_some_and(|(_, front)| *front == caller);
        if let Some(turn) = self.turn_of.get(&caller).copied() {
            if !more {
                self.turns.remove(&turn);
                self.turn_of.remove(&caller);
            } else if served && at_front {
                self.turns.remove(&turn);
                self.join_turns_at_the_back(&caller);
            }
        }
        true
    }

    fn waiting(&self) -> usize {
        self.caller_of.len()
    }
}

/// The waiting claims of both classes. `C` names a caller (one person's or one job's calls).
#[derive(Clone, Debug)]
pub struct FairClaims<C> {
    next_ticket: u64,
    live: ClassQueue<C>,
    bulk: ClassQueue<C>,
}

impl<C> Default for FairClaims<C> {
    fn default() -> Self {
        Self { next_ticket: 0, live: ClassQueue::default(), bulk: ClassQueue::default() }
    }
}

impl<C: Ord + Clone> FairClaims<C> {
    fn class(&self, class: WorkClass) -> &ClassQueue<C> {
        match class {
            WorkClass::Live => &self.live,
            WorkClass::Bulk => &self.bulk,
        }
    }

    fn class_mut(&mut self, class: WorkClass) -> &mut ClassQueue<C> {
        match class {
            WorkClass::Live => &mut self.live,
            WorkClass::Bulk => &mut self.bulk,
        }
    }

    /// Enters a claim of `caller`'s in `class`; its ticket.
    pub fn enqueue(&mut self, class: WorkClass, caller: &C) -> Result<u64, ClaimRefusal> {
        if self.class(class).waiting() >= WAITING_CLAIMS_AT_MOST {
            return Err(ClaimRefusal::TooManyWaiting);
        }
        let ticket = self.next_ticket;
        self.next_ticket += 1;
        self.class_mut(class).enqueue(ticket, caller);
        Ok(ticket)
    }

    /// Whether claim `ticket` is the one whose turn it is in `class`.
    pub fn is_next(&self, class: WorkClass, ticket: u64) -> bool {
        self.class(class).head() == Some(ticket)
    }

    /// The room rule: claim `ticket` takes room only at its turn and only while its class holds fewer than `cap`
    /// pending calls. On `true` the claim has left the queue, its caller's turn passed on, and the caller counts one
    /// more pending call.
    pub fn take_room(&mut self, class: WorkClass, ticket: u64, pending: usize, cap: usize) -> bool {
        if pending >= cap || !self.is_next(class, ticket) {
            return false;
        }
        self.class_mut(class).take(ticket, true)
    }

    /// Claim `ticket` stopped waiting before it took room (its caller gone): it leaves the queue; whether it waited.
    pub fn withdraw(&mut self, class: WorkClass, ticket: u64) -> bool {
        self.class_mut(class).take(ticket, false)
    }
}

/// The class a worker's next unit comes from: live, unless `streak` live units have run in a row and a bulk call the
/// worker holds waits.
pub fn next_class(streak: usize, bulk_held: bool, live_streak_cap: usize) -> WorkClass {
    if streak >= live_streak_cap && bulk_held { WorkClass::Bulk } else { WorkClass::Live }
}

/// Why a worker ran a call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExecutionPick {
    /// The slot serves one configured worker.
    Pinned,
    /// A worker ranked above it was not ready.
    Fallback,
    /// It was the one free worker.
    Free,
    /// Several were free; the measured rank chose.
    Calibrated,
    /// None was free; the shorter waiting live queue chose.
    ShorterQueue,
}

/// One ready worker as live routing sees it.
#[derive(Clone, Copy, Debug)]
pub struct LiveCandidate {
    pub worker: usize,
    /// Its place in the measured rank: 0 is preferred.
    pub rank: usize,
    /// Neither running a unit nor holding a waiting live call.
    pub free: bool,
    /// Live calls waiting in its queue.
    pub waiting: usize,
}

/// Where a live call goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiveRoute {
    pub worker: usize,
    pub pick: ExecutionPick,
    /// The routing cursor after this call: it moves past the worker given when a tie was broken by it.
    pub cursor: usize,
}

/// The ready worker a live call goes to, and the rule that chose it: a free worker first, by the measured rank when
/// several are free (the first of equal ranks); with none free, the shorter waiting live queue, counted in calls,
/// with ties taken in turn from `cursor`. `None` when no worker is ready.
pub fn route_live(candidates: &[LiveCandidate], cursor: usize) -> Option<LiveRoute> {
    let free = candidates.iter().filter(|candidate| candidate.free);
    if let Some(best) = free.clone().min_by_key(|candidate| candidate.rank) {
        let pick = if free.count() > 1 { ExecutionPick::Calibrated } else { ExecutionPick::Free };
        return Some(LiveRoute { worker: best.worker, pick, cursor });
    }
    let shortest = candidates.iter().map(|candidate| candidate.waiting).min()?;
    let tied = || candidates.iter().filter(move |c| c.waiting == shortest).map(|c| c.worker);
    let chosen = tied().find(|worker| *worker >= cursor).or_else(|| tied().next())?;
    Some(LiveRoute { worker: chosen, pick: ExecutionPick::ShorterQueue, cursor: chosen + 1 })
}

/// Why a worker runs a call a routing `rule` gave it: pinned when the slot serves one configured worker; fallback
/// when a worker ranked above it is not ready; free when it is the one ready worker and the rule names a queue choice
/// none was made from; else the rule itself.
pub fn execution_reason(pinned: bool, preferred_away: bool, single: bool, rule: ExecutionPick) -> ExecutionPick {
    if pinned {
        ExecutionPick::Pinned
    } else if preferred_away {
        ExecutionPick::Fallback
    } else if single && rule == ExecutionPick::ShorterQueue {
        ExecutionPick::Free
    } else {
        rule
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// Serves every waiting claim of `class` one at a time, as the room rule hands them out; the callers in order.
    fn serve_all(claims: &mut FairClaims<char>, tickets: &[(u64, char)]) -> Vec<char> {
        let mut order = Vec::new();
        while order.len() < tickets.len() {
            let (ticket, caller) = tickets.iter().find(|(t, _)| claims.is_next(WorkClass::Live, *t)).copied().unwrap();
            assert!(claims.take_room(WorkClass::Live, ticket, 0, 1));
            order.push(caller);
        }
        order
    }

    #[test]
    fn fix_9519_a_long_backlog_takes_one_then_every_other_caller_takes_one() {
        let mut claims = FairClaims::default();
        let mut tickets = Vec::new();
        for caller in ['a', 'a', 'a', 'b', 'c', 'b'] {
            tickets.push((claims.enqueue(WorkClass::Live, &caller).unwrap(), caller));
        }
        assert_eq!(serve_all(&mut claims, &tickets), vec!['a', 'b', 'c', 'a', 'b', 'a']);
    }

    #[test]
    fn fix_9519_a_withdrawn_claim_leaves_at_once_and_the_next_is_owed_its_room() {
        let mut claims = FairClaims::default();
        let first = claims.enqueue(WorkClass::Bulk, &'a').unwrap();
        let second = claims.enqueue(WorkClass::Bulk, &'b').unwrap();
        assert!(claims.withdraw(WorkClass::Bulk, first));
        assert!(!claims.withdraw(WorkClass::Bulk, first));
        assert!(claims.is_next(WorkClass::Bulk, second));
    }

    #[test]
    fn fix_6755_past_the_pending_cap_a_claim_waits_and_is_never_refused() {
        let mut claims = FairClaims::default();
        let ticket = claims.enqueue(WorkClass::Live, &'a').unwrap();
        let caps = DispatchCaps::default();
        assert!(!claims.take_room(WorkClass::Live, ticket, caps.pending_cap(WorkClass::Live), caps.live_pending_cap));
        assert!(claims.is_next(WorkClass::Live, ticket));
        assert!(claims.take_room(WorkClass::Live, ticket, caps.live_pending_cap - 1, caps.live_pending_cap));
    }

    #[test]
    fn only_the_claim_whose_turn_it_is_takes_room() {
        let mut claims = FairClaims::default();
        let _first = claims.enqueue(WorkClass::Live, &'a').unwrap();
        let second = claims.enqueue(WorkClass::Live, &'b').unwrap();
        assert!(!claims.take_room(WorkClass::Live, second, 0, 64));
        // The classes are apart: a bulk claim is first in its own queue.
        let bulk = claims.enqueue(WorkClass::Bulk, &'b').unwrap();
        assert!(claims.is_next(WorkClass::Bulk, bulk));
    }

    #[test]
    fn live_goes_first_until_the_streak_cap_and_only_when_bulk_waits() {
        let cap = DispatchCaps::default().live_streak_cap;
        assert_eq!(next_class(cap - 1, true, cap), WorkClass::Live);
        assert_eq!(next_class(cap, true, cap), WorkClass::Bulk);
        assert_eq!(next_class(cap + 5, false, cap), WorkClass::Live);
    }

    #[test]
    fn a_live_call_goes_to_a_free_worker_by_rank_else_the_shorter_queue_in_turn() {
        let c = |worker, rank, free, waiting| LiveCandidate { worker, rank, free, waiting };
        let one_free = [c(0, 0, false, 2), c(1, 1, true, 0)];
        assert_eq!(route_live(&one_free, 0).map(|r| (r.worker, r.pick)), Some((1, ExecutionPick::Free)));
        let two_free = [c(0, 1, true, 0), c(1, 0, true, 0)];
        assert_eq!(route_live(&two_free, 0).map(|r| (r.worker, r.pick)), Some((1, ExecutionPick::Calibrated)));
        let busy = [c(0, 0, false, 1), c(1, 1, false, 1), c(2, 2, false, 3)];
        let first = route_live(&busy, 0).unwrap();
        assert_eq!((first.worker, first.pick, first.cursor), (0, ExecutionPick::ShorterQueue, 1));
        assert_eq!(route_live(&busy, first.cursor).unwrap().worker, 1);
        assert_eq!(route_live(&busy, 2).unwrap().worker, 0, "the cursor wraps to the first tie");
        assert_eq!(route_live(&[], 0), None);
    }

    #[test]
    fn the_reason_names_pinned_then_fallback_then_a_lone_worker_as_free() {
        use ExecutionPick::*;
        assert_eq!(execution_reason(true, true, true, Calibrated), Pinned);
        assert_eq!(execution_reason(false, true, true, Calibrated), Fallback);
        assert_eq!(execution_reason(false, false, true, ShorterQueue), Free);
        assert_eq!(execution_reason(false, false, false, ShorterQueue), ShorterQueue);
    }

    proptest! {
        /// Within one caller, claims are served oldest first; between two turns of one caller, every other caller
        /// that was waiting before the first of them is served once.
        #[test]
        fn every_caller_is_served_oldest_first_and_in_turn(callers in proptest::collection::vec(0u8..4, 1..40)) {
            let mut claims = FairClaims::default();
            let tickets: Vec<(u64, u8)> =
                callers.iter().map(|c| (claims.enqueue(WorkClass::Live, c).unwrap(), *c)).collect();
            let mut served: Vec<(u64, u8)> = Vec::new();
            while served.len() < tickets.len() {
                let next = *tickets.iter().find(|(t, _)| claims.is_next(WorkClass::Live, *t)).unwrap();
                prop_assert!(claims.take_room(WorkClass::Live, next.0, 0, 1));
                served.push(next);
            }
            for caller in 0u8..4 {
                let mine: Vec<u64> = served.iter().filter(|(_, c)| *c == caller).map(|(t, _)| *t).collect();
                prop_assert!(mine.windows(2).all(|w| w[0] < w[1]));
            }
            let distinct = callers.iter().collect::<BTreeSet<_>>().len();
            // The first round serves every caller once before any second claim.
            let first_round: BTreeSet<u8> = served.iter().take(distinct).map(|(_, c)| *c).collect();
            prop_assert_eq!(first_round.len(), distinct);
        }
    }
}
