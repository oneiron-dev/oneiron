//! `tasks.list` with `newest_first`: the tasks in the order they were made, the newest first. Every task the call asks
//! for is walked and ordered before the page is cut, so the first page holds the newest of the place, not of one walk.

use super::rows::{Loaded, ceilings};
use super::{Act, refuse};
use crate::facts::{Fact, FactSeen};
use crate::forms::ListSeen;
use crate::words;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Moment;
use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::ops::Range;

/// Where a task stands in this order: made later first, one whose making no fact proves last, then by id.
type Order = (Reverse<Option<Moment>>, Id);

/// Who made a task and when: the earliest Owner fact its own writer stamped (the one that proves the owner).
pub(super) fn made(task: &Loaded) -> Option<&FactSeen> {
    task.facts
        .iter()
        .filter(|seen| matches!(&seen.fact, Fact::Owner { owner } if *owner == seen.written_by))
        .min_by_key(|seen| (seen.at, seen.id))
}

fn order(task: &Loaded) -> Order {
    (Reverse(made(task).map(|seen| seen.at)), task.id)
}

/// The part of `ordered` that one call gives: at most `count`, from the first one after `after`.
fn page(ordered: &[Order], after: Option<Order>, count: usize) -> Range<usize> {
    let start = after.map_or(0, |after| ordered.partition_point(|at| *at <= after));
    start..start.saturating_add(count).min(ordered.len())
}

impl Act<'_> {
    /// The tasks `keep` picks, newest first. `next` names the page's last task when more follow, and a call with that
    /// `after` goes on after it in this order: when a task was made never changes, so one that ended since still names
    /// its place. Only the order of a walked task is held; the page's own tasks are read again.
    pub(super) fn newest_page(
        &self,
        after: Option<Id>,
        count: usize,
        keep: impl Fn(&Loaded) -> bool,
    ) -> Result<ListSeen, Refusal> {
        let (mut ordered, mut states) = (Vec::new(), BTreeMap::new());
        let (mut unreadable, mut from) = (0, None);
        loop {
            let walked = self.walk(from, ceilings::TASKS_READ, &keep);
            unreadable += walked.unreadable;
            ordered.extend(walked.tasks.iter().map(order));
            states.extend(Self::states(&walked.tasks));
            match walked.next {
                Some(next) => from = Some(next),
                None => break,
            }
        }
        ordered.sort_unstable();
        let after = match after {
            None => None,
            Some(after) => Some(self.try_load(after).map(|task| order(&task)).ok_or_else(|| {
                refuse(
                    words::INPUT_UNREADABLE,
                    "the `after` of a newest-first read names no task of this place the reader is shown",
                )
            })?),
        };
        let given = page(&ordered, after, count);
        let next =
            (given.end < ordered.len() && !given.is_empty()).then(|| ordered[given.end - 1].1);
        let (mut tasks, mut waits) = (Vec::new(), Vec::new());
        for task in ordered[given]
            .iter()
            .filter_map(|(_, task)| self.try_load(*task))
        {
            tasks.push((0, self.seen(&task, false, &states)));
            waits.extend(task.task_wait());
        }
        Ok(ListSeen {
            more: next.is_some(),
            tasks,
            unreadable,
            next,
            cut: None,
            waits,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::fingerprint::Purpose;
    use proptest::prelude::*;

    proptest! {
        /// Page after page, each going on after the last task of the one before, gives every task once: the newest
        /// first, those with no proved making last, ties by id.
        #[test]
        fn pages_give_every_task_once_newest_first(
            made in prop::collection::vec(prop::option::of(0u64..6), 0..40),
            count in 1usize..9,
        ) {
            let mut ordered: Vec<Order> = made
                .iter()
                .zip(0u32..)
                .map(|(at, n)| {
                    let task = Id::of(Purpose::new("tasks.task"), &[&n.to_be_bytes()]);
                    (Reverse(at.map(Moment)), task)
                })
                .collect();
            ordered.sort_unstable();
            let (mut given, mut after) = (Vec::new(), None);
            loop {
                let part = &ordered[page(&ordered, after, count)];
                prop_assert!(part.len() <= count);
                let Some(last) = part.last() else { break };
                after = Some(*last);
                given.extend_from_slice(part);
            }
            prop_assert_eq!(&given, &ordered);
            for pair in given.windows(2) {
                let ((Reverse(first), one), (Reverse(then), two)) = (pair[0], pair[1]);
                prop_assert!(first > then || (first == then && one < two));
            }
        }
    }
}
