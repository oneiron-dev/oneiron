use super::run::*;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_machine::MachineId;
use core_rows::replica::CopyState;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Change, Committed, Stamp};
use core_store::{Snapshot, Store, WriteHandle};
use std::collections::BTreeSet;

const P: Purpose = Purpose::new("test.run");
pub(super) const LEASE: u64 = 100;

pub(super) fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}
pub(super) fn ma() -> MachineId {
    MachineId::of(&[b"machine a"])
}
pub(super) fn mb() -> MachineId {
    MachineId::of(&[b"machine b"])
}
pub(super) fn place() -> Place {
    Place::whole_world(id("world"))
}
pub(super) fn worker(machine: MachineId, boot: &str) -> Holder {
    Holder::worker(machine, id("worker"), id(boot))
}
pub(super) fn retaken() -> WorkKind {
    WorkKind::new(Name::new("test.sweep"))
        .may_be_taken_again()
        .tried_again_on(Name::new("test.flaky"))
}
pub(super) fn effect() -> WorkKind {
    WorkKind::new(Name::new("test.send"))
}
pub(super) fn new_work(name: &str, kind: WorkKind) -> NewWork {
    NewWork {
        work: WorkId::of(&[name.as_bytes()]),
        kind,
        place: place(),
        paid: false,
        named: BTreeSet::from([ma(), mb()]),
        root: None,
        started_under: StartedUnder { act: id("act"), grant: Some(id("grant")) },
        parent: None,
    }
}
pub(super) struct Bench {
    pub(super) store: Store,
    write: WriteHandle,
    pub(super) machine: MachineId,
    pub(super) copy: CopyState,
}

impl Bench {
    pub(super) fn new(machine: MachineId, copy: &str) -> Bench {
        let (store, write) = Store::open_in_memory();
        let copy = CopyState { storage: id(copy), joined: true };
        Bench { store, write, machine, copy }
    }
    pub(super) fn a() -> Bench {
        Bench::new(ma(), "copy a")
    }
    pub(super) fn view(&self) -> Snapshot {
        self.store.snapshot()
    }
    pub(super) fn here(&self, now: u64) -> Here {
        Here { machine: self.machine, copy: self.copy, now: Moment(now) }
    }
    pub(super) fn try_apply(&mut self, batch: Batch, now: u64) -> Result<Committed, Refusal> {
        let stamp = Stamp {
            who: id("gate"),
            when: Moment(now),
            basis: id("act"),
            machine: self.machine.0,
        };
        self.write.apply(Change::from_batch(batch, &stamp))
    }
    pub(super) fn apply(&mut self, batch: Result<Batch, Refusal>, now: u64) {
        self.try_apply(batch.expect("the move is allowed"), now)
            .expect("the batch lands");
    }
    pub(super) fn land<T>(&mut self, proposed: Result<(T, Batch), Refusal>, now: u64) -> T {
        let (outcome, batch) = proposed.expect("the move is allowed");
        self.apply(Ok(batch), now);
        outcome
    }
    pub(super) fn work(&self, work: WorkId) -> WorkRow {
        read_work(&self.view(), work).expect("the work row is here")
    }
    pub(super) fn tr(&self, try_id: TryId) -> TryRow {
        read_try(&self.view(), try_id).expect("the try is here")
    }
    pub(super) fn enqueue(&mut self, new: NewWork, now: u64) -> TryId {
        self.land(enqueue(&self.view(), &self.here(now), new, LEASE), now)
    }
    pub(super) fn claim(&mut self, try_id: TryId, holder: Holder, now: u64) {
        self.apply(claim(&self.view(), &self.here(now), try_id, holder, LEASE, None), now);
    }
    pub(super) fn start(&mut self, try_id: TryId, holder: Holder, now: u64) {
        let at = self.tr(try_id).reference();
        match start(&self.view(), &self.here(now), at, &holder, true, None)
            .expect("the start is allowed")
        {
            Started::Running(batch) => self.apply(Ok(batch), now),
            Started::Revoked(_) => panic!("the Grant is live in this test"),
        }
    }
}
