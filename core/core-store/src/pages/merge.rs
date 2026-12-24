//! Several sorted runs read as one: what a merge of files writes, and what a rewrite of a file
//! for an erase leaves out.
//!
//! The runs are handed in newest first. Of the entries of one slot the newest run's is given
//! and the others are passed over: they are the older versions, and a file written from the
//! merge holds none of them. An entry that says its slot is gone stands for the delete while an
//! older file may still hold the slot; a merge that takes in the oldest file drops it.

use super::file::{Entry, Held, Slot, Unread};
use std::cmp::Ordering;
use std::collections::BinaryHeap;

/// One sorted run: the entries of a file read ahead, or the newest changes in memory.
pub(crate) type Run<'a> = Box<dyn Iterator<Item = Result<(Slot, Entry), Unread>> + 'a>;

/// The next entry of one run.
struct Front {
    slot: Slot,
    entry: Entry,
    /// The run it came from: 0 is the newest.
    run: usize,
}

impl PartialEq for Front {
    fn eq(&self, other: &Front) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Front {}

impl PartialOrd for Front {
    fn partial_cmp(&self, other: &Front) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Front {
    /// The greatest is the one a merge gives next: the least slot, and of one slot the newest run.
    fn cmp(&self, other: &Front) -> Ordering {
        other.slot.cmp(&self.slot).then(other.run.cmp(&self.run))
    }
}

/// The runs as one, in the order of the slots, each slot once ([`Merge::new`]).
pub(crate) struct Merge<'a> {
    runs: Vec<Run<'a>>,
    fronts: BinaryHeap<Front>,
    keep_gone: bool,
    begun: bool,
    /// What a run could not give: told once, and the merge gives nothing after it.
    unread: Option<Unread>,
    ended: bool,
}

impl<'a> Merge<'a> {
    /// `runs` newest first. With `keep_gone` an entry that says its slot is gone is given (an
    /// older file outside this merge may hold the slot); without, it is dropped with the
    /// versions it hides (the merge takes in the oldest file).
    pub fn new(runs: Vec<Run<'a>>, keep_gone: bool) -> Merge<'a> {
        let fronts = BinaryHeap::with_capacity(runs.len());
        Merge {
            runs,
            fronts,
            keep_gone,
            begun: false,
            unread: None,
            ended: false,
        }
    }

    /// Takes the next entry of `run` to the fronts.
    fn pull(&mut self, run: usize) {
        match self.runs[run].next() {
            Some(Ok((slot, entry))) => self.fronts.push(Front { slot, entry, run }),
            Some(Err(unread)) => {
                self.unread.get_or_insert(unread);
            }
            None => {}
        }
    }
}

impl Iterator for Merge<'_> {
    type Item = Result<(Slot, Entry), Unread>;

    fn next(&mut self) -> Option<Self::Item> {
        if !self.begun {
            self.begun = true;
            for run in 0..self.runs.len() {
                self.pull(run);
            }
        }
        loop {
            if self.ended {
                return None;
            }
            // A run that could not be read ends the merge before anything more is given: an
            // entry of that run may be the newest of the slot at hand.
            if let Some(unread) = self.unread.take() {
                self.ended = true;
                self.fronts.clear();
                return Some(Err(unread));
            }
            let newest = self.fronts.pop()?;
            self.pull(newest.run);
            while self
                .fronts
                .peek()
                .is_some_and(|older| older.slot == newest.slot)
            {
                if let Some(older) = self.fronts.pop() {
                    self.pull(older.run);
                }
            }
            if self.unread.is_some() {
                continue;
            }
            if newest.entry.held == Held::Gone && !self.keep_gone {
                continue;
            }
            return Some(Ok((newest.slot, newest.entry)));
        }
    }
}

/// `run` without the entries `hidden` names: what a file is written again from for an erase.
/// `hidden` says whether a newer entry of the slot stands elsewhere (a newer file, or the newest
/// changes in memory), so that this one is an older version and must go.
pub(crate) fn without<'a>(
    run: Run<'a>,
    mut hidden: impl FnMut(&Slot, &Entry) -> Result<bool, Unread> + 'a,
) -> Run<'a> {
    Box::new(run.filter_map(move |next| match next {
        Err(unread) => Some(Err(unread)),
        Ok((slot, entry)) => match hidden(&slot, &entry) {
            Ok(true) => None,
            Ok(false) => Some(Ok((slot, entry))),
            Err(unread) => Some(Err(unread)),
        },
    }))
}
