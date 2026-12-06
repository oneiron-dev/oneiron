// PORTED FROM crates/oneiron-server/src/oneironer/dispatcher/eligibility.rs @ fc850abbb26
//! Which worker may run which call (old FIX 6755 slice 2b).
//!
//! Each call's window is counted once, as it is submitted; each worker carries the longest window it is qualified
//! for. A worker runs only the calls its window holds: live routing picks among the ready workers that hold the call,
//! a worker steals only a live call it holds, and a bulk take is the oldest bulk calls it holds, the others left
//! queued in place so a long call at the front never holds back the short ones behind it. Eligibility splits no work
//! by length. A call is answered without a worker only when no worker that holds it is ready or coming.
//!
//! Not kept: the moment a call was queued (a sequence number the caller hands in orders them), the lock and the room
//! counts (the caller gives back the room of every stranded call).

use std::collections::VecDeque;

use crate::dispatch_turns::{ExecutionPick, LiveCandidate, execution_reason, route_live};

/// A worker's state as eligibility sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkerState {
    /// Takes work now.
    Ready,
    /// Starting or starting again: may take work soon.
    Coming,
    /// Neither.
    Down,
}

/// A call in a queue: the call, its window in tokens, and the order it was queued in.
#[derive(Clone, Debug, PartialEq)]
pub struct QueuedCall<J> {
    pub call: J,
    pub window: usize,
    pub queued: u64,
}

/// One worker of the slot.
#[derive(Clone, Debug)]
pub struct WorkerSlot<J> {
    pub state: WorkerState,
    /// Its place in the measured rank: 0 is preferred.
    pub rank: usize,
    /// Running a unit now.
    pub busy: bool,
    /// The longest window it is qualified for.
    pub max_window_tokens: usize,
    /// Live calls routed to it, with the rule that routed each.
    pub live: VecDeque<(QueuedCall<J>, ExecutionPick)>,
}

impl<J> WorkerSlot<J> {
    pub fn new(state: WorkerState, rank: usize, max_window_tokens: usize) -> Self {
        Self { state, rank, busy: false, max_window_tokens, live: VecDeque::new() }
    }

    /// Whether its qualified window holds a call of `window` tokens.
    pub fn fits(&self, window: usize) -> bool {
        window <= self.max_window_tokens
    }

    fn ready_or_coming(&self) -> bool {
        self.state != WorkerState::Down
    }
}

/// The queues of one slot and its workers.
#[derive(Clone, Debug)]
pub struct EligibleQueues<J> {
    pub workers: Vec<WorkerSlot<J>>,
    /// Live calls no ready worker that holds them took yet, while one is coming.
    pub unrouted: VecDeque<QueuedCall<J>>,
    pub bulk: VecDeque<QueuedCall<J>>,
    /// The slot serves one configured worker.
    pub pinned: bool,
    cursor: usize,
}

impl<J> EligibleQueues<J> {
    pub fn new(workers: Vec<WorkerSlot<J>>, pinned: bool) -> Self {
        Self { workers, unrouted: VecDeque::new(), bulk: VecDeque::new(), pinned, cursor: 0 }
    }

    /// Whether a worker that holds a call of `window` tokens is ready or coming to run it.
    pub fn served(&self, window: usize) -> bool {
        self.workers.iter().any(|worker| worker.fits(window) && worker.ready_or_coming())
    }

    fn coming_for(&self, window: usize) -> bool {
        self.workers.iter().any(|worker| worker.fits(window) && worker.state == WorkerState::Coming)
    }

    /// Routes a live call to a ready worker that holds it, by the turns' rule; with none ready, it waits unrouted
    /// while one that holds it is coming. Handed back when none is ready or coming.
    pub fn route(&mut self, call: QueuedCall<J>) -> Result<(), QueuedCall<J>> {
        let candidates: Vec<LiveCandidate> = self
            .workers
            .iter()
            .enumerate()
            .filter(|(_, worker)| worker.state == WorkerState::Ready && worker.fits(call.window))
            .map(|(worker, slot)| LiveCandidate {
                worker,
                rank: slot.rank,
                free: !slot.busy && slot.live.is_empty(),
                waiting: slot.live.len(),
            })
            .collect();
        if let Some(route) = route_live(&candidates, self.cursor) {
            self.cursor = route.cursor;
            self.workers[route.worker].live.push_back((call, route.pick));
        } else if self.coming_for(call.window) {
            self.unrouted.push_back(call);
        } else {
            return Err(call);
        }
        Ok(())
    }

    /// The live call worker `index` takes next: its own queue's, else the oldest it holds waiting anywhere (taken
    /// as free). It never steals a call its window does not hold.
    pub fn next_live(&mut self, index: usize) -> Option<(QueuedCall<J>, ExecutionPick)> {
        if let Some(routed) = self.workers.get_mut(index)?.live.pop_front() {
            return Some(routed);
        }
        let max = self.workers[index].max_window_tokens;
        let held = |call: &QueuedCall<J>| call.window <= max;
        // (queue: None for the unrouted one, place, queued)
        let mut oldest: Option<(Option<usize>, usize, u64)> = None;
        let mut consider = |queue: Option<usize>, place: usize, queued: u64| {
            if oldest.is_none_or(|(_, _, held_at)| queued < held_at) {
                oldest = Some((queue, place, queued));
            }
        };
        for (place, call) in self.unrouted.iter().enumerate().filter(|(_, call)| held(call)) {
            consider(None, place, call.queued);
        }
        for (other, worker) in self.workers.iter().enumerate() {
            for (place, (call, _)) in worker.live.iter().enumerate().filter(|(_, (call, _))| held(call)) {
                consider(Some(other), place, call.queued);
            }
        }
        let call = match oldest? {
            (None, place, _) => self.unrouted.remove(place)?,
            (Some(other), place, _) => self.workers[other].live.remove(place)?.0,
        };
        Some((call, ExecutionPick::Free))
    }

    /// Up to `count` of the oldest bulk calls worker `index` holds, in queue order; a call it does not hold stays
    /// queued in place. One pass over the queue.
    pub fn take_bulk(&mut self, index: usize, count: usize) -> Vec<QueuedCall<J>> {
        let Some(max) = self.workers.get(index).map(|worker| worker.max_window_tokens) else { return Vec::new() };
        let mut taken = Vec::new();
        let mut kept = VecDeque::with_capacity(self.bulk.len());
        for call in self.bulk.drain(..) {
            if taken.len() < count && call.window <= max {
                taken.push(call);
            } else {
                kept.push_back(call);
            }
        }
        self.bulk = kept;
        taken
    }

    /// Why worker `index` runs a call of `window` tokens a routing `rule` gave it: fallback when a worker ranked above
    /// it that holds the call is not ready; free when it is the one ready worker that holds the call. A better-ranked
    /// worker too short for the call is no fallback's reason.
    pub fn reason(&self, index: usize, rule: ExecutionPick, window: usize) -> ExecutionPick {
        let rank = self.workers[index].rank;
        let preferred_away = self
            .workers
            .iter()
            .any(|worker| worker.rank < rank && worker.fits(window) && worker.state != WorkerState::Ready);
        let single =
            self.workers.iter().filter(|worker| worker.state == WorkerState::Ready && worker.fits(window)).count() == 1;
        execution_reason(self.pinned, preferred_away, single, rule)
    }

    /// Worker `index` left Ready: each live call routed to it goes through live routing again, or waits unrouted.
    pub fn reroute(&mut self, index: usize) {
        let routed = std::mem::take(&mut self.workers[index].live);
        for (call, _) in routed {
            if let Err(call) = self.route(call) {
                self.unrouted.push_back(call);
            }
        }
    }

    /// Every queued call no worker that holds it is ready or coming to run, taken off its queue; the caller gives
    /// back each one's room.
    pub fn stranded(&mut self) -> Vec<QueuedCall<J>> {
        let mut stranded = Vec::new();
        let unrouted = std::mem::take(&mut self.unrouted);
        let (keep, gone): (VecDeque<_>, VecDeque<_>) = unrouted.into_iter().partition(|call| self.served(call.window));
        self.unrouted = keep;
        stranded.extend(gone);
        let bulk = std::mem::take(&mut self.bulk);
        let (keep, gone): (VecDeque<_>, VecDeque<_>) = bulk.into_iter().partition(|call| self.served(call.window));
        self.bulk = keep;
        stranded.extend(gone);
        for index in 0..self.workers.len() {
            let live = std::mem::take(&mut self.workers[index].live);
            let (keep, gone): (VecDeque<_>, VecDeque<_>) = live.into_iter().partition(|(call, _)| self.served(call.window));
            self.workers[index].live = keep;
            stranded.extend(gone.into_iter().map(|(call, _)| call));
        }
        stranded
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(id: u32, window: usize, queued: u64) -> QueuedCall<u32> {
        QueuedCall { call: id, window, queued }
    }

    /// A short worker (rank 0, 128 tokens) and the built-in engine (rank 1, 4096 tokens).
    fn short_and_long() -> EligibleQueues<u32> {
        EligibleQueues::new(
            vec![WorkerSlot::new(WorkerState::Ready, 0, 128), WorkerSlot::new(WorkerState::Ready, 1, 4096)],
            false,
        )
    }

    #[test]
    fn a_call_longer_than_a_short_worker_goes_to_one_that_holds_it_never_refused_for_its_length() {
        let mut queues = short_and_long();
        queues.route(call(1, 1000, 0)).unwrap();
        assert_eq!(queues.workers[1].live.len(), 1);
        queues.route(call(2, 100, 1)).unwrap();
        assert_eq!(queues.workers[0].live.front().map(|(c, pick)| (c.call, *pick)), Some((2, ExecutionPick::Free)));
    }

    #[test]
    fn with_none_ready_a_call_waits_unrouted_while_one_is_coming_else_it_is_handed_back() {
        let mut queues = short_and_long();
        queues.workers[1].state = WorkerState::Coming;
        queues.route(call(1, 1000, 0)).unwrap();
        assert_eq!(queues.unrouted.len(), 1);
        queues.workers[1].state = WorkerState::Down;
        assert_eq!(queues.route(call(2, 1000, 1)).err().map(|c| c.call), Some(2));
        assert_eq!(queues.stranded().iter().map(|c| c.call).collect::<Vec<_>>(), vec![1]);
    }

    #[test]
    fn a_free_worker_steals_the_oldest_live_call_it_holds_and_never_one_it_does_not() {
        let mut queues = short_and_long();
        queues.workers[1].live.push_back((call(1, 1000, 0), ExecutionPick::ShorterQueue));
        queues.workers[1].live.push_back((call(2, 100, 1), ExecutionPick::ShorterQueue));
        queues.unrouted.push_back(call(3, 50, 2));
        assert_eq!(queues.next_live(0).map(|(c, pick)| (c.call, pick)), Some((2, ExecutionPick::Free)));
        assert_eq!(queues.next_live(0).map(|(c, _)| c.call), Some(3));
        assert_eq!(queues.next_live(0), None);
        assert_eq!(queues.next_live(1).map(|(c, _)| c.call), Some(1));
    }

    #[test]
    fn a_bulk_take_is_the_oldest_it_holds_and_a_long_call_at_the_front_stays_in_place() {
        let mut queues = short_and_long();
        queues.bulk.extend([call(1, 1000, 0), call(2, 10, 1), call(3, 10, 2), call(4, 10, 3)]);
        let taken: Vec<u32> = queues.take_bulk(0, 2).into_iter().map(|c| c.call).collect();
        assert_eq!(taken, vec![2, 3]);
        assert_eq!(queues.bulk.iter().map(|c| c.call).collect::<Vec<_>>(), vec![1, 4]);
    }

    #[test]
    fn the_reason_ignores_a_better_ranked_worker_too_short_for_the_call() {
        let mut queues = short_and_long();
        queues.workers[0].state = WorkerState::Coming;
        assert_eq!(queues.reason(1, ExecutionPick::Calibrated, 1000), ExecutionPick::Calibrated);
        assert_eq!(queues.reason(1, ExecutionPick::Calibrated, 100), ExecutionPick::Fallback);
        queues.workers[0].state = WorkerState::Down;
        assert_eq!(queues.reason(1, ExecutionPick::ShorterQueue, 1000), ExecutionPick::Free);
    }

    #[test]
    fn a_worker_that_leaves_ready_hands_its_live_calls_to_routing_again() {
        let mut queues = short_and_long();
        queues.workers[0].live.push_back((call(1, 100, 0), ExecutionPick::Free));
        queues.workers[0].state = WorkerState::Coming;
        queues.reroute(0);
        assert_eq!(queues.workers[1].live.front().map(|(c, _)| c.call), Some(1));
    }
}
