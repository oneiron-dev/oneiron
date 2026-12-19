//! Receipt-sized observations of one try. Capture at the write, then review just that try's
//! receipts. The boundaries here are recording stamps, not durations: neither the judgement
//! clock in a journal entry nor the steady-clock lengths on a closing row date a write.

use crate::{ClosedAs, EndHow, JournalEntry, TryRef, TryRow, TryState, WaitFor, WaitRow};
use core_rows::scope::Moment;
use serde::{Deserialize, Serialize};

/// One side of a write. The journal image is for the key touched, not the journal's tail.
#[derive(Clone, Copy)]
pub struct Observation<'a> {
    pub row: &'a TryRow,
    pub at: Option<Moment>,
    pub wait: Option<(&'a WaitRow, Option<Moment>)>,
    pub journal: Option<(&'a JournalEntry, Option<Moment>)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Life {
    Unknown,
    Ready,
    Claimed,
    Running,
    PersonWait,
    OtherWait,
    Stopping,
    Unconfirmed,
    GivenBack,
    Done,
    Failed,
    Lapsed,
    Revoked,
    Cancelled,
    StoodDown,
    WrittenOff,
}

/// A half-open recording interval. Review never supplies its right boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub life: Life,
    pub from: Moment,
    pub until: Option<Moment>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Activity {
    pub life: Life,
    pub spans: Vec<Span>,
    pub last_signal: Option<Moment>,
    pub lease_end: Option<Moment>,
    pub ended_at: Option<Moment>,
    pub complete: bool,
}

// Link receipts even when several writes share a stamp or a renewal keeps the old deadline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Mark {
    state: TryState,
    entries: u32,
    at: Option<Moment>,
}

/// The receipt keeps no holder, model, cause, wait target or journal payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transition {
    reference: TryRef,
    fence: u64,
    before: Option<Mark>,
    after: Mark,
    signal: Option<Life>,
    lease_end: Option<Moment>,
}

impl Observation<'_> {
    fn mark(self) -> Mark {
        Mark {
            state: self.row.state(),
            entries: self.row.journal_entries,
            at: self.at,
        }
    }

    fn wait_life(self) -> Life {
        let Some((wait, Some(when))) = self.wait else {
            return Life::Unknown;
        };
        if wait.used || wait.try_id != self.row.id() || Some(when) != self.at {
            return Life::Unknown;
        }
        match wait.waits_for {
            WaitFor::Person(_) => Life::PersonWait,
            WaitFor::DueTime(_) | WaitFor::Kind(_) | WaitFor::Row(_) => Life::OtherWait,
        }
    }

    // A start or renewal appends exactly one entry in the same commit. A wake resumes the
    // existing start instead, marking the wait used and leaving the journal alone.
    fn running(self, before: Option<Observation<'_>>) -> Life {
        let entries = before.map_or(0, |old| old.row.journal_entries);
        if let Some(old) = before.filter(|old| old.row.state() == TryState::Parked) {
            return self.wake(old);
        }
        let Some((entry, Some(when))) = self.journal else {
            return Life::Unknown;
        };
        if entries.checked_add(1) != Some(self.row.journal_entries) || self.at != Some(when) {
            return Life::Unknown;
        }
        match entry {
            JournalEntry::Started { machine, boot, .. }
                if entries == 0
                    && *machine == self.row.machine()
                    && self.row.holder().is_some_and(|h| h.boot == *boot) =>
            {
                Life::Running
            }
            JournalEntry::Renewed { lease_end, .. }
                if entries > 0 && Some(*lease_end) == self.row.lease_end() =>
            {
                Life::Running
            }
            _ => Life::Unknown,
        }
    }

    fn wake(self, old: Observation<'_>) -> Life {
        let (Some((park, Some(_))), Some((used, Some(when)))) = (old.wait, self.wait) else {
            return Life::Unknown;
        };
        if !park.used
            && used.used
            && park.try_id == self.row.id()
            && used.try_id == park.try_id
            && used.parked_after == park.parked_after
            && used.waits_for == park.waits_for
            && self.at == Some(when)
            && old.row.journal_entries == self.row.journal_entries
        {
            Life::Running
        } else {
            Life::Unknown
        }
    }

    fn signal(self, before: Option<Observation<'_>>) -> Option<Life> {
        if let Some(old) = before {
            if old.row.reference() != self.row.reference() {
                return Some(Life::Unknown);
            }
            // A rewrite of provenance is not a heartbeat.
            if old.row.state() == self.row.state()
                && old.row.journal_entries == self.row.journal_entries
            {
                return None;
            }
        }
        Some(match self.row.state() {
            TryState::None => Life::Unknown,
            TryState::Ready => Life::Ready,
            TryState::Claimed => Life::Claimed,
            TryState::Running => self.running(before),
            TryState::Parked => self.wait_life(),
            TryState::Stopping => Life::Stopping,
            TryState::Unconfirmed => Life::Unconfirmed,
            TryState::Closed => closed(self.row.closed_as()),
            TryState::WrittenOff => Life::WrittenOff,
        })
    }
}

fn closed(reason: Option<&ClosedAs>) -> Life {
    match reason {
        None => Life::Unknown,
        Some(ClosedAs::GivenBack) => Life::GivenBack,
        Some(ClosedAs::Ended(EndHow::Done)) => Life::Done,
        Some(ClosedAs::Ended(EndHow::Failed { .. })) => Life::Failed,
        Some(ClosedAs::Lapsed) => Life::Lapsed,
        Some(ClosedAs::Revoked) => Life::Revoked,
        Some(ClosedAs::Cancelled) => Life::Cancelled,
        Some(ClosedAs::StoodDown) => Life::StoodDown,
    }
}

/// Project a touched try and its evidence before the rows leave the writer's view.
/// `fence` is the governing fence, which can differ from the try's on stand-down.
pub fn transition(
    before: Option<Observation<'_>>,
    after: Observation<'_>,
    fence: u64,
) -> Transition {
    Transition {
        reference: after.row.reference(),
        fence,
        before: before.map(Observation::mark),
        after: after.mark(),
        signal: after.signal(before),
        lease_end: after.row.lease_end(),
    }
}

impl Transition {
    fn follows(&self, previous: Option<&Self>) -> bool {
        match (previous, self.before) {
            // Due work can start out claimed, and enqueue and start can be one commit.
            (None, None) => matches!(
                self.after.state,
                TryState::Ready | TryState::Claimed | TryState::Running
            ),
            (Some(old), Some(mark)) => old.reference == self.reference && old.after == mark,
            _ => false,
        }
    }

    fn current_lease(&self, at: TryRef, now: Option<Moment>) -> Option<Moment> {
        let now = now?;
        if self.reference != at || self.fence != at.fence || self.after.at? > now {
            return None;
        }
        self.lease_end.filter(|end| *end > now)
    }
}

impl Activity {
    // Never extend an interval over a missing receipt or an undated boundary.
    fn gap(&mut self) {
        self.complete = false;
        self.life = Life::Unknown;
        self.last_signal = None;
        if self.spans.last().is_some_and(|s| s.until.is_none()) {
            self.spans.pop();
        }
    }

    fn close_span(&mut self, when: Moment) {
        let Some(span) = self.spans.last_mut().filter(|s| s.until.is_none()) else {
            return;
        };
        if span.from < when {
            span.until = Some(when);
        } else {
            self.spans.pop();
        }
    }

    fn record(&mut self, life: Life, when: Moment, open: bool) {
        if life == Life::Unknown {
            // The write is dated even if the new state has no usable reason.
            self.close_span(when);
            self.gap();
            return;
        }
        self.last_signal = Some(when);
        if self.life == life {
            return;
        }
        self.close_span(when);
        self.life = life;
        if !open {
            self.ended_at = Some(when);
        } else if let Some(last) = self.spans.last_mut()
            && last.life == life
            && last.until == Some(when)
        {
            // A zero-length intervening state left two adjoining intervals of the same kind.
            last.until = None;
        } else {
            self.spans.push(Span {
                life,
                from: when,
                until: None,
            });
        }
    }
}

/// Reduce this try's receipts in commit order, including after a reopen. An expired lease is
/// not itself a recorded lapse; only Run's closing write can date that end.
pub fn fold(at: TryRef, now: Option<Moment>, transitions: &[Transition]) -> Activity {
    let mut activity = Activity {
        life: Life::Unknown,
        spans: Vec::new(),
        last_signal: None,
        lease_end: None,
        ended_at: None,
        complete: true,
    };
    let mut previous: Option<&Transition> = None;
    let mut latest = None;
    for change in transitions
        .iter()
        .filter(|t| t.reference.try_id == at.try_id)
    {
        if previous == Some(change) {
            continue;
        }
        if !change.follows(previous) {
            activity.gap();
        }
        previous = Some(change);
        let open = change.after.state.is_open();
        if let Some(when) = change.after.at.filter(|stamp| Some(*stamp) >= latest) {
            latest = Some(when);
            if let Some(life) = change.signal {
                activity.record(life, when, open);
            }
        } else {
            activity.gap();
        }
        if !open {
            break;
        }
    }
    activity.complete &= previous.is_some();
    if matches!(
        activity.life,
        Life::Claimed | Life::Running | Life::Stopping
    ) {
        activity.lease_end = previous.and_then(|last| last.current_lease(at, now));
    }
    activity
}
