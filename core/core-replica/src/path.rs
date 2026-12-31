//! The path between machines (DESIGN.md 3.13): a port with one driver in memory, for the tests
//! and for the base host; a retry is a due row of the Schedule, never a timer here; and the
//! prediction of what a machine at the predicted level will need, by Memory's graph walk called
//! directly.
//!
//! The core holds the rule for admitting a peer (the Gate's check of the peer's machine key, then
//! [`crate::receive`]) and the form of what travels ([`crate::unit`]). A driver moves bytes only.

use crate::words;
use core_base::fingerprint::{Id, Purpose};
use core_secret::{PublicKey, Signature};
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
// PORTED FROM crates/oneiron/src/sync/chunks.rs and chunks/ @ fc850abbb26 (FIX 8860, 8183, 145: an exchange of any size goes in parts, in order; a frame has a bound, an exchange never; RP1): a unit is one part, and a port takes any count of them in order. Its frames are the driver's. FIX 8864, 4937, 2897 and 4939 (a reply echoes its request; a large object's read judged per request; the lift mark; why an object's bytes stay on one machine) are of large objects, the Store's large bytes: they travel with the row that uses them (`crate::bytes`: a piece answers the very ask made, and the sender judges every ask by the row and the asking machine).
// PORTED FROM crates/oneiron/src/sync/peer_route.rs @ fc850abbb26 (FIX 4748: while the home is off, the vault's machines sync with each other and converge when it returns): a copy takes units from any machine its vault admits (`receive`, by the Grant) in any order (RP-2), so no peer route is special. Its timers, its probe of the home and its order of peers are the host driver's; "a peer gets state, never operations" is not this design (units travel; a machine behind an erase gets a fresh state, `behind::fresh_state_for`); "install a peer's copy only when it holds everything" is held by `behind::take_replacement`, which keeps this machine's writes for their writer; the receipt of a session is the Gate's (card T21).
pub trait Port {
    /// Sends encoded units from `from` to `to`, in order, of any count and any total size (RP1).
    /// Refused with [`words::PEER_UNREACHABLE`] when the peer cannot be reached now; nothing is
    /// sent then.
    fn send(&mut self, from: MachineId, to: MachineId, units: Vec<Vec<u8>>) -> Result<(), Refusal>;
    /// Takes every unit that has arrived for `at`, each with the machine that sent it, in the
    /// order they arrived.
    fn take(&mut self, at: MachineId) -> Vec<(MachineId, Vec<u8>)>;

    /// Takes a prefix of the arrivals on paths that support a byte budget.
    fn take_up_to(&mut self, at: MachineId, _max_bytes: usize) -> Vec<(MachineId, Vec<u8>)> {
        self.take(at)
    }

    /// Sends one piece. `Ok(false)` means the same key is already queued or streaming.
    fn send_bulk_keyed(
        &mut self,
        from: MachineId,
        to: MachineId,
        _key: [u8; 32],
        frame: Vec<u8>,
    ) -> Result<bool, Refusal> {
        self.send(from, to, vec![frame]).map(|()| true)
    }

    /// Whether preparing another piece for this key would duplicate a send.
    fn is_bulk_in_flight(&self, _to: MachineId, _key: [u8; 32]) -> bool {
        false
    }

    /// Whether the bulk lane has room now. This does not reserve the space.
    fn bulk_outbound_fits(&self, _to: MachineId, _frame_bytes: usize) -> bool {
        true
    }

    /// Bulk bytes received, including partial frames, or zero on a path without a counter.
    fn peer_bulk_bytes_in(&self, _from: MachineId) -> u64 {
        0
    }
}

/// The purpose a machine's own key signs under when it proves, at the door that is handed its units, that it is the
/// machine the Gate chose for them (finding F06 of the batch read of M1: the path names the peer by its machine id,
/// and a door, a forward or a stale mapping does not prove which vault's machine answers there).
pub const PURPOSE_PEER_PROOF: Purpose = Purpose::new("replica.peer_proof");

/// The bytes the machine `to` signs with its own key to prove to `from` that it is `to`, for the fresh `nonce` that
/// `from` drew for this one hand-over.
pub fn peer_proof_message(from: MachineId, to: MachineId, nonce: &[u8]) -> Vec<u8> {
    [&from.0.to_stored()[..], &to.0.to_stored()[..], nonce].concat()
}

/// Whether `key` and `signature` prove the machine `to` to `from` for `nonce`: `to` is the id made from `key`
/// (`MachineId::of_key`: one key names one machine), and `key` signed [`peer_proof_message`] under
/// [`PURPOSE_PEER_PROOF`]. A driver checks it before a unit leaves for `to`.
pub fn peer_proved(from: MachineId, to: MachineId, nonce: &[u8], key: &PublicKey, signature: &Signature) -> bool {
    MachineId::of_key(key) == to && core_secret::verify(key, PURPOSE_PEER_PROOF, &peer_proof_message(from, to, nonce), signature)
}

/// The purpose a machine's own key signs under when it binds the transport identity it is reached by (an iroh
/// endpoint id, OF-535) to itself: a peer admits that endpoint for the machine only when this signature checks
/// against the machine's key in the vault's roster. No other signature of the machine's key binds an endpoint.
pub const PURPOSE_TRANSPORT_BINDING: Purpose = Purpose::new("replica.transport_binding");

/// The purpose of the one secret a machine derives from its own key for its transport identity (OF-535: "transport key
/// derived from the machine signing key, domain-separated"). The secret never leaves the host that derived it.
pub const PURPOSE_TRANSPORT_SECRET: Purpose = Purpose::new("replica.transport_secret");

/// The bytes the machine `machine` signs with its own key under [`PURPOSE_TRANSPORT_BINDING`] to say that the
/// transport endpoint `endpoint` (32 bytes: an iroh endpoint id) is its own.
pub fn transport_binding_message(machine: MachineId, endpoint: &[u8; 32]) -> Vec<u8> {
    [b"oneiron.transport_binding.v1".as_slice(), &machine.0.to_stored()[..], &endpoint[..]].concat()
}

/// Whether `key` and `signature` bind `endpoint` to `machine`: `machine` is the id made from `key` and `key` signed
/// [`transport_binding_message`] under [`PURPOSE_TRANSPORT_BINDING`]. Whether the machine stands in the vault is the
/// Gate's question, asked apart.
pub fn transport_binding_proved(machine: MachineId, endpoint: &[u8; 32], key: &PublicKey, signature: &Signature) -> bool {
    MachineId::of_key(key) == machine
        && core_secret::verify(key, PURPOSE_TRANSPORT_BINDING, &transport_binding_message(machine, endpoint), signature)
}

/// Domain-separated message that requesting machine `from` signs with its own key to authenticate
/// an on-demand `peer_read` request to machine `to` for the fresh one-shot `nonce` drawn by `to`
/// and the content hash `request_hash` of the encoded request.
pub fn peer_fetch_proof_message(
    from: MachineId,
    to: MachineId,
    nonce: &[u8],
    request_hash: &[u8; 32],
) -> Vec<u8> {
    [
        b"oneiron.peer_fetch.v1".as_slice(),
        &from.0.to_stored()[..],
        &to.0.to_stored()[..],
        nonce,
        &request_hash[..],
    ]
    .concat()
}

/// Verifies that `key` and `signature` prove the requesting machine `from` to `to` for one
/// `peer_read` request with `nonce` and `request_hash`.
pub fn peer_fetch_proved(
    from: MachineId,
    to: MachineId,
    nonce: &[u8],
    request_hash: &[u8; 32],
    key: &PublicKey,
    signature: &Signature,
) -> bool {
    MachineId::of_key(key) == from
        && core_secret::verify(
            key,
            PURPOSE_PEER_PROOF,
            &peer_fetch_proof_message(from, to, nonce, request_hash),
            signature,
        )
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
