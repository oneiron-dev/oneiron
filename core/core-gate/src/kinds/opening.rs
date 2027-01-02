//! One reservation per requester, opening key and judged reach on the deciding copy. A held core write is reserved by its
//! frozen request too, so two installs of two packs are two asks while the same call made again is one; at most
//! [`ASKS_WAITING_AT_ONCE`] such asks of one requester wait at a time.
//! The Gate commits these batches with the ask. Approval is evidence, not power.

use crate::{HeldId, ReceiptId};
use core_base::{Id, Purpose, register::Name};
use core_checkin::AskId;
use core_grant::{GrantId, Reach};
use core_people::PersonId;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, Expected, KindDecl, OverLive, Row, RowKey, Shape, View};
use serde::{Deserialize, Serialize};

const TABLE: Name = Name::new("gate.opening");
const SLOT: Purpose = Purpose::new("gate.opening.slot");
const CALL_SLOT: Purpose = Purpose::new("gate.opening.call_slot");

/// How many held core writes of one requester wait for an answer at a time: enough for a set of packs asked for
/// together, and an end to a requester that varies its arguments.
pub const ASKS_WAITING_AT_ONCE: usize = 8;

pub(super) fn declaration() -> KindDecl {
    let mut kind = KindDecl::new(TABLE, TABLE, Shape::Table)
        .stays_on_one_machine("an opening stays with its ask and held act on the deciding copy");
    kind.over_live = OverLive::NotImaged;
    kind
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Binding {
    pub requester: PersonId,
    pub key: Name,
    pub reach: Reach,
    pub ask: AskId,
    pub held: HeldId,
    pub request: Id,
    pub attached: bool,
}

impl Binding {
    /// A core write held under its own ordinary power, never an act power (`x.power.y`) and never a pack's verb.
    fn of_a_core_write(&self) -> bool {
        self.attached && core_gate_read::missing_power::is_power_of_a_held_core_write(&self.key)
    }

    fn slot(&self) -> Result<Id, Error> {
        if self.of_a_core_write() {
            let of = (self.requester, &self.key, self.reach, self.request);
            return Id::of_record(CALL_SLOT, &of).map_err(|_| Error::Damaged);
        }
        Id::of_record(SLOT, &(self.requester, &self.key, self.reach)).map_err(|_| Error::Damaged)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Occupied,
    /// The requester has [`ASKS_WAITING_AT_ONCE`] held core writes waiting already.
    TooManyWaiting,
    TooSoon,
    Mismatch,
    Decided,
    OnceNeedsAttached,
    Damaged,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Joined {
    pub reason: Option<String>,
    pub approval: Option<(ReceiptId, Option<GrantId>)>,
}

/// Read-only typed snapshot of a `gate.opening` row (never exposes free-text reason).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SlotSnapshot {
    Waiting(Binding),
    Denied(Binding, Moment),
    Approved(Binding),
    Released(Moment),
}

/// Inspects a stored `gate.opening` row without exposing any free-text reason.
pub(crate) fn inspect_slot(row: &Row) -> Option<SlotSnapshot> {
    if row.kind != TABLE {
        return None;
    }
    let slot: Slot = row.read_in_form().ok()?;
    Some(match slot {
        Slot::Held(binding, Stage::Waiting { .. }) => SlotSnapshot::Waiting(binding),
        Slot::Held(binding, Stage::Denied(at)) => SlotSnapshot::Denied(binding, at),
        Slot::Held(binding, Stage::Approved { .. }) => SlotSnapshot::Approved(binding),
        Slot::Released(at) => SlotSnapshot::Released(at),
    })
}

/// The Gate-local opening reservation table name.
pub(crate) const OPENING_TABLE: Name = TABLE;

#[derive(Serialize, Deserialize)]
enum Slot {
    Held(Binding, Stage),
    Released(Moment),
}

#[derive(Serialize, Deserialize)]
enum Stage {
    Waiting {
        reason: Option<String>,
        prior: Option<Moment>,
    },
    Denied(Moment),
    Approved {
        receipt: ReceiptId,
        grant: Option<GrantId>,
        prior: Option<Moment>,
    },
}

// Every replacement, including erasure, is conditional on the exact row read.
struct Entry {
    key: RowKey,
    row: Option<Row>,
}

impl Entry {
    fn get(view: &dyn View, id: Id) -> Self {
        let key = RowKey::by_id(TABLE, id);
        let row = view.get(&key);
        Self { key, row }
    }

    fn read(&self) -> Result<Option<Slot>, Error> {
        let Some(row) = &self.row else {
            return Ok(None);
        };
        if row.kind != TABLE {
            return Err(Error::Damaged);
        }
        row.read_in_form().map(Some).map_err(|_| Error::Damaged)
    }

    fn batch(&self) -> Batch {
        let expected = self
            .row
            .as_ref()
            .map_or(Expected::Absent, |row| Expected::Version(row.version()));
        Batch::new().expect(self.key.clone(), expected)
    }

    fn put(self, place: Place, value: &Slot) -> Result<Batch, Error> {
        let batch = self.batch();
        let draft = Draft::in_form(self.key, TABLE, place, value).map_err(|_| Error::Damaged)?;
        Ok(batch.put(draft))
    }

    fn delete(self) -> Batch {
        self.batch().delete(self.key)
    }

    fn clear(self, stage: Stage) -> Result<Batch, Error> {
        let denied = match stage {
            Stage::Denied(at) => Some(at),
            Stage::Waiting { prior, .. } | Stage::Approved { prior, .. } => prior,
        };
        match denied {
            Some(at) => self.put(crate::open::vault_place(), &Slot::Released(at)),
            None => Ok(self.delete()),
        }
    }
}

fn retry(at: Moment, now: Moment, reask_ms: Option<i64>) -> Result<(), Error> {
    let delay = reask_ms
        .and_then(|ms| u64::try_from(ms).ok())
        .ok_or(Error::TooSoon)?;
    let elapsed = now.0.checked_sub(at.0).ok_or(Error::TooSoon)?;
    if elapsed < delay {
        return Err(Error::TooSoon);
    }
    Ok(())
}

fn waiting_core_writes(view: &dyn View, requester: PersonId) -> usize {
    view.scan(&TABLE, &[])
        .into_iter()
        .filter_map(|(_, row)| inspect_slot(&row))
        .filter(|slot| {
            matches!(slot, SlotSnapshot::Waiting(of) if of.requester == requester && of.of_a_core_write())
        })
        .count()
}

pub fn reserve(
    view: &dyn View,
    binding: &Binding,
    place: Place,
    reason: Option<&str>,
    now: Moment,
    reask_ms: Option<i64>,
) -> Result<Batch, Error> {
    let entry = Entry::get(view, binding.slot()?);
    if entry.row.is_none()
        && binding.of_a_core_write()
        && waiting_core_writes(view, binding.requester) >= ASKS_WAITING_AT_ONCE
    {
        return Err(Error::TooManyWaiting);
    }
    let prior = match entry.read()? {
        None => None,
        Some(Slot::Held(..)) => return Err(Error::Occupied),
        Some(Slot::Released(at)) => {
            retry(at, now, reask_ms)?;
            Some(at)
        }
    };
    let stage = Stage::Waiting {
        reason: reason.map(str::to_owned),
        prior,
    };
    entry.put(place, &Slot::Held(binding.clone(), stage))
}

fn current(view: &dyn View, binding: &Binding) -> Result<(Entry, Stage), Error> {
    let entry = Entry::get(view, binding.slot()?);
    match entry.read()? {
        Some(Slot::Held(stored, stage)) if stored == *binding => Ok((entry, stage)),
        _ => Err(Error::Mismatch),
    }
}

pub fn join(view: &dyn View, binding: &Binding) -> Result<Joined, Error> {
    let (_, stage) = current(view, binding)?;
    let (reason, approval) = match stage {
        Stage::Waiting { reason, .. } => (reason, None),
        Stage::Denied(_) => (None, None),
        Stage::Approved { receipt, grant, .. } => (None, Some((receipt, grant))),
    };
    Ok(Joined { reason, approval })
}

fn decide(
    view: &dyn View,
    binding: &Binding,
    decision: impl FnOnce(Option<Moment>) -> Stage,
) -> Result<Batch, Error> {
    let (entry, stage) = current(view, binding)?;
    let Stage::Waiting { prior, .. } = stage else {
        return Err(Error::Decided);
    };
    let place = entry.row.as_ref().ok_or(Error::Mismatch)?.place;
    entry.put(place, &Slot::Held(binding.clone(), decision(prior)))
}

pub fn deny(view: &dyn View, binding: &Binding, now: Moment) -> Result<Batch, Error> {
    // A clock rollback between reservation and decision must not move the wait backwards.
    decide(view, binding, |prior| {
        Stage::Denied(now.max(prior.unwrap_or(now)))
    })
}

pub fn approve(
    view: &dyn View,
    binding: &Binding,
    receipt: ReceiptId,
    grant: Option<GrantId>,
) -> Result<Batch, Error> {
    if !binding.attached && grant.is_none() {
        return Err(Error::OnceNeedsAttached);
    }
    decide(view, binding, |prior| Stage::Approved {
        receipt,
        grant,
        prior,
    })
}

pub fn release(view: &dyn View, binding: &Binding) -> Result<Batch, Error> {
    let (entry, stage) = current(view, binding)?;
    entry.clear(stage)
}

fn erase_row(raw_key: Vec<u8>, row: Row, person: PersonId) -> Result<Option<Batch>, Error> {
    let id = Id::from_stored(&raw_key).ok_or(Error::Damaged)?;
    let entry = Entry {
        key: RowKey::by_id(TABLE, id),
        row: Some(row),
    };
    let Some(slot) = entry.read()? else {
        return Err(Error::Damaged);
    };
    let Slot::Held(binding, stage) = slot else {
        return Ok(None);
    };
    if binding.slot()? != id {
        return Err(Error::Damaged);
    }
    if binding.requester != person {
        return Ok(None);
    }
    entry.clear(stage).map(Some)
}

pub fn erase(view: &dyn View, person: PersonId) -> Result<Batch, Error> {
    let mut batch = Batch::new();
    for (raw_key, row) in view.scan(&TABLE, &[]) {
        if let Some(clear) = erase_row(raw_key, row, person)? {
            batch = batch.and(clear);
        }
    }
    Ok(batch)
}
