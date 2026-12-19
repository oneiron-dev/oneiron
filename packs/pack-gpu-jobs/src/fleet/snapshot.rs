//! Machine evidence. None of these fields are appended to the positional scalar offer.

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
#[derive(Serialize, Deserialize, Clone, Debug)]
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

impl Stamp {
    pub(super) fn follows(&self, previous: &Stamp) -> bool {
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
pub fn assess(
    snapshot: Option<&Snapshot>,
    pin: &WorkloadPin,
    order: &OrderRow,
    machine: Id,
    offer: &OfferRow,
    now: Moment,
    window_ms: u64,
) -> Vec<Blocker> {
    let not_ready = |key| Blocker {
        key,
        ..blocker::because(words::MACHINE_NOT_READY, Some(machine))
    };
    if fit::window_passed(offer.seen_at, now, window_ms) {
        return vec![not_ready(Some(keys::OFFER_STALE_AFTER_MS))];
    }
    // Keep every scalar reason, including capability failures that cannot clear
    // by waiting. A transient measurement can veto only an otherwise usable offer.
    let blocked = fit::fit(order, pin, machine, offer, now);
    if !blocked.is_empty() {
        return blocked;
    }
    if let Some(head) = snapshot {
        if head.stamp.machine != machine {
            return vec![not_ready(None)];
        }
        if head.stale {
            return vec![not_ready(Some(super::STALE_AFTER_MS))];
        }
        let facts = &offer.facts;
        let need = &order.request;
        if !enough(
            need.memory_mib,
            facts.memory_total_mib,
            head.load.ram.as_ref(),
        ) || !enough(
            need.threads.into(),
            facts.threads_total.into(),
            head.load.threads.as_ref(),
        ) {
            return vec![not_ready(None)];
        }
    }
    blocked
}
