//! Machine evidence. None of these fields are appended to the positional scalar offer.

use super::disk::{Claim, Verdict};
use crate::forms::{Blocker, OfferRow, OrderRow, WorkloadPin};
use crate::{blocker, fit, keys, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, Place};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Capacity {
    pub total: u64,
    pub free: u64,
    pub leased: u64,
    pub ceiling: u64,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Card {
    pub slot: Id,
    pub kind: Name,
    pub vram: Capacity,
    pub used_mib: u64,
    pub use_pct: u32,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Load {
    pub threads: Option<Capacity>,
    pub ram: Option<Capacity>,
    pub unheld_mib: Option<u64>,
    pub load_milli: Option<u32>,
    pub pressure: Option<u32>,
    pub cards: Vec<Card>,
    pub running: Vec<(Id, Option<Moment>)>,
    pub strengths: Vec<Name>,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Mount {
    pub id: Id,
    pub role: Name,
    pub volume: Id,
    pub lane: Place,
    pub floor: u64,
    pub booked: u64,
    pub quota: Option<u64>,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Reading {
    pub total: u64,
    pub free: u64,
    pub used: u64,
    pub folders: Vec<(Id, u64)>,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Probe {
    pub mount: Mount,
    pub elapsed_ms: u64,
    pub result: Option<Reading>,
}
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub machine: Id,
    pub membership: u64,
    pub boot: u64,
    pub seq: u64,
    pub at: Moment,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Sample {
    pub stamp: Stamp,
    pub load: Load,
    pub probes: Vec<Probe>,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum State {
    Known(Reading, bool),
    Timeout,
    Unsupported,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Disk {
    pub mount: Mount,
    pub reserve: u64,
    pub at: Moment,
    pub age_ms: u64,
    pub state: State,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Snapshot {
    pub stamp: Stamp,
    pub age_ms: u64,
    pub stale: bool,
    pub load: Load,
    pub places: Vec<Disk>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AssessOrigin {
    ScalarOrExpiry,
    SnapshotFreshCapacity,
    SnapshotUnavailable,
    Fit,
}

impl Stamp {
    pub(crate) fn follows(&self, previous: &Stamp) -> bool {
        self.membership >= previous.membership
            && (self.boot, self.seq) > (previous.boot, previous.seq)
            && self.at >= previous.at
    }
}

impl Probe {
    pub(super) fn disk(self, at: Moment, timeout_ms: u64, configured: u64) -> Disk {
        let reserve = configured.max(self.mount.floor);
        let state = if self.elapsed_ms >= timeout_ms {
            State::Timeout
        } else if let Some(reading) = self.result {
            // Bookings are not a measurement of the bytes free on the volume.
            let low = reading.free < reserve;
            State::Known(reading, low)
        } else {
            State::Unsupported
        };
        Disk {
            mount: self.mount,
            reserve,
            at,
            age_ms: 0,
            state,
        }
    }
}

impl Snapshot {
    pub(super) fn refresh(&mut self, now: Moment, stale_after_ms: u64) {
        self.age_ms = now.0.saturating_sub(self.stamp.at.0);
        self.stale = self.age_ms > stale_after_ms;
        for disk in &mut self.places {
            disk.age_ms = now.0.saturating_sub(disk.at.0);
        }
    }
}

fn enough(need: u64, offered_total: u64, measured: Option<&Capacity>) -> bool {
    need == 0
        || (offered_total > 0
            && measured.is_some_and(|c| need <= c.total.min(c.free).min(c.ceiling)))
}

/// A snapshot can veto a fit, never establish one. Mounts have no binding to the
/// order's scalar disk request; only the offer can answer that part of the question.
/// A disk the pin names is the other way about: only the snapshot can answer for it.
/// It is judged here on every place the snapshot shows, as if nothing else were
/// promised there. The loops judge it for the order's own lanes, beside every lease.
pub fn assess(
    snapshot: Option<&Snapshot>,
    pin: &WorkloadPin,
    order: &OrderRow,
    machine: Id,
    offer: &OfferRow,
    now: Moment,
    window_ms: u64,
) -> Vec<Blocker> {
    let claim = Claim::bare(pin, &order.request, machine);
    assess_parts(
        snapshot,
        pin,
        order,
        machine,
        offer,
        now,
        window_ms,
        false,
        claim.as_ref(),
    )
    .1
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn assess_parts(
    snapshot: Option<&Snapshot>,
    pin: &WorkloadPin,
    order: &OrderRow,
    machine: Id,
    offer: &OfferRow,
    now: Moment,
    window_ms: u64,
    waive_missing_ram: bool,
    claim: Option<&Claim>,
) -> (AssessOrigin, Vec<Blocker>) {
    let not_ready = |key| Blocker {
        key,
        ..blocker::because(words::MACHINE_NOT_READY, Some(machine))
    };
    if fit::window_passed(offer.seen_at, now, window_ms) {
        return (
            AssessOrigin::ScalarOrExpiry,
            vec![not_ready(Some(keys::OFFER_STALE_AFTER_MS))],
        );
    }
    // Keep every scalar reason, including capability failures that cannot clear
    // by waiting. A transient measurement can veto only an otherwise usable offer.
    let blocked = fit::fit(order, pin, machine, offer, now);
    if !blocked.is_empty() {
        return (AssessOrigin::ScalarOrExpiry, blocked);
    }
    if let Some(head) = snapshot {
        let (origin, blocked) = snapshot_veto(head, order, machine, offer, waive_missing_ram);
        if origin != AssessOrigin::Fit {
            return (origin, blocked);
        }
    }
    claim.map_or((AssessOrigin::Fit, blocked), |claim| {
        disk_veto(claim, snapshot, machine)
    })
}

/// A named disk that is measured full closes the machine as a busy one does; one nobody can vouch for, as a
/// machine with no reading does.
fn disk_veto(
    claim: &Claim,
    snapshot: Option<&Snapshot>,
    machine: Id,
) -> (AssessOrigin, Vec<Blocker>) {
    let verdict = claim.verdict(snapshot);
    let origin = match verdict {
        Verdict::Fits => AssessOrigin::Fit,
        Verdict::NoRoom => AssessOrigin::SnapshotFreshCapacity,
        Verdict::NoAnswer(_) => AssessOrigin::SnapshotUnavailable,
    };
    let reason = |word| blocker::because(word, Some(machine));
    (origin, verdict.word().map(reason).into_iter().collect())
}

fn snapshot_veto(
    head: &Snapshot,
    order: &OrderRow,
    machine: Id,
    offer: &OfferRow,
    waive_missing_ram: bool,
) -> (AssessOrigin, Vec<Blocker>) {
    let not_ready = |key| Blocker {
        key,
        ..blocker::because(words::MACHINE_NOT_READY, Some(machine))
    };
    if head.stamp.machine != machine {
        return (AssessOrigin::SnapshotUnavailable, vec![not_ready(None)]);
    }
    if head.stale {
        return (
            AssessOrigin::SnapshotUnavailable,
            vec![not_ready(Some(super::STALE_AFTER_MS))],
        );
    }
    let facts = &offer.facts;
    let need = &order.request;
    let ram_unavailable = head
        .load
        .ram
        .as_ref()
        .is_none_or(|r| r.total == 0 || r.free > r.total);
    let ram_ok = (waive_missing_ram && ram_unavailable)
        || enough(
            need.memory_mib,
            facts.memory_total_mib,
            head.load.ram.as_ref(),
        );
    let threads_ok = enough(
        need.threads.into(),
        facts.threads_total.into(),
        head.load.threads.as_ref(),
    );
    if !ram_ok || !threads_ok {
        let origin = if !ram_ok && ram_unavailable && threads_ok {
            AssessOrigin::SnapshotUnavailable
        } else {
            AssessOrigin::SnapshotFreshCapacity
        };
        return (origin, vec![not_ready(None)]);
    }
    (AssessOrigin::Fit, Vec::new())
}
