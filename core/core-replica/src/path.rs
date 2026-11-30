//! The path between machines (DESIGN.md 3.13): a port with one driver in memory, for the tests
//! and for the base host; a retry is a due row of the Schedule, never a timer here; and the
//! prediction of what a machine at the predicted level will need, by Memory's graph walk called
//! directly.
//!
//! The core holds the rule for admitting a peer (the Gate's check of the peer's machine key, then
//! [`crate::receive`]) and the form of what travels ([`crate::unit`]). A driver moves bytes only.

use crate::words;
use core_base::fingerprint::Id;
use core_machine::MachineId;
use core_memory::index::graph_walk;
use core_rows::memory::{EntityId, TABLE_ENTITY};
use core_memory::parts_of;
use core_base::register::{Name, Refusal};
use core_decls::schedule::{JobDecl, When};
use core_schedule::{Arming, InForce, arm_retry};
use core_scope::ScopeValue;
use core_rows::store::{Batch, RowKey, View};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// The port between machines: send encoded units to a peer, take the units that arrived. A host
/// fills it (the mesh, a web socket, a relay); a library with no host opens no socket.
// CHOICE[C39]: the peer checks, the form of what travels and the port are core; one working driver ships in the smallest host.
pub trait Port {
    /// Sends encoded units from `from` to `to`, in order. Refused with
    /// [`words::PEER_UNREACHABLE`] when the peer cannot be reached now; nothing is sent then.
    fn send(&mut self, from: MachineId, to: MachineId, units: Vec<Vec<u8>>) -> Result<(), Refusal>;
    /// Takes every unit that has arrived for `at`, each with the machine that sent it, in the
    /// order they arrived.
    fn take(&mut self, at: MachineId) -> Vec<(MachineId, Vec<u8>)>;
}

/// The driver in memory: one queue per machine, in one process. Starts nothing; whoever holds it
/// moves the bytes when it calls `send` and `take`.
#[derive(Debug, Default)]
pub struct MemoryPort {
    queues: BTreeMap<MachineId, VecDeque<(MachineId, Vec<u8>)>>,
    unreachable: BTreeSet<MachineId>,
}

impl MemoryPort {
    pub fn new() -> MemoryPort {
        MemoryPort::default()
    }
    /// The machine can no longer be reached (a laptop shut, a link down).
    pub fn cut(&mut self, machine: MachineId) {
        self.unreachable.insert(machine);
    }
    /// The machine can be reached again.
    pub fn mend(&mut self, machine: MachineId) {
        self.unreachable.remove(&machine);
    }
    pub fn waiting_for(&self, machine: MachineId) -> usize {
        self.queues.get(&machine).map_or(0, VecDeque::len)
    }
}

impl Port for MemoryPort {
    fn send(&mut self, from: MachineId, to: MachineId, units: Vec<Vec<u8>>) -> Result<(), Refusal> {
        if self.unreachable.contains(&to) || self.unreachable.contains(&from) {
            return Err(Refusal::new(words::PEER_UNREACHABLE, format!("the machine {to} cannot be reached now")));
        }
        let q = self.queues.entry(to).or_default();
        q.extend(units.into_iter().map(|u| (from, u)));
        Ok(())
    }
    fn take(&mut self, at: MachineId) -> Vec<(MachineId, Vec<u8>)> {
        self.queues.get_mut(&at).map(|q| q.drain(..).collect()).unwrap_or_default()
    }
}

/// The job of an exchange tried again: a one-time deadline per peer.
pub const JOB_RETRY_EXCHANGE: Name = Name::new("replica.retry_exchange");

/// The declaration of [`JOB_RETRY_EXCHANGE`]. "May be taken again" (step 3, 1.14: a kind may
/// declare it "when it does nothing outside the vault"; gate-j2-1): a firing sends this machine's
/// units to one peer, a machine of the vault, through the port, and writes nothing else. A
/// firing that is lost between its claim and its end and fired again sends the same units once
/// more, and the peer takes a unit in twice as once (RP-2: "the same update applied twice ...
/// give the same rows"); what leaves goes to no one outside the vault's machines. So a next try
/// needs no person.
// CHOICE[C12]: a job wanted once in the vault starts on the home machine and must allow automatic takeover; this one runs on every machine, and may be taken again by RP-2.
pub fn retry_exchange_job() -> JobDecl {
    JobDecl::new(JOB_RETRY_EXCHANGE, When::Deadline).may_be_taken_again()
}

/// Replica's jobs, for the Gate's table of jobs: each declares "may be taken again" itself (third
/// pass), so the tick need not lay it over them.
pub fn jobs() -> Vec<JobDecl> {
    vec![retry_exchange_job()]
}

/// An exchange with `peer` that could not be made is tried again: a due row of the Schedule, with
/// the reason and the count of tries ("The Replica asks the Schedule to retry ... a retry is a due
/// row", step 2, 4.4). Asked again before it ran, it stays one row.
pub fn retry_exchange(view: &dyn View, peer: MachineId, reason: Name, in_force: &InForce, arming: &Arming) -> Result<Batch, Refusal> {
    arm_retry(view, &retry_exchange_job(), Some(peer.0), reason, in_force, arming)
}

/// The predicted level (CROSS-ARCH-0024 `#predicted-level`): the entities the graph walk from
/// `seeds` weighs heaviest, at most `most` of them, with their parts (claims, edges, document
/// edits), over what `scope` (what the machine may hold) admits. It changes what a machine holds,
/// never where a world may live or who may read it.
// CHOICE[C74]: Replica calls Memory's walk directly; the port for the predictor is dropped.
// OPEN[S1-Q2]: under answer B the graph walk leaves the core and this prediction with it.
pub fn predict(view: &dyn View, scope: &ScopeValue, seeds: &[Id], steps: u32, most: usize) -> BTreeSet<RowKey> {
    let mut out = BTreeSet::new();
    for (node, _) in graph_walk(view, scope, seeds, steps).into_iter().take(most) {
        let key = RowKey::by_id(TABLE_ENTITY, EntityId(node).0);
        out.extend(parts_of(view, &key));
        out.insert(key);
    }
    out
}
