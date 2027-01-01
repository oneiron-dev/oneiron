//! The values through which the engine reaches outside itself. Each is made here, in the host, and handed to the Gate at
//! open: this file and its modules under `outside/` are the only place of the workspace that reads a clock or a random
//! number, and the only one that opens a socket, asks a resolver for a name, makes a TLS session or runs a program on
//! this machine.

mod beside;
pub mod cache;
pub mod confine;
#[cfg(any(target_os = "macos", test))]
mod darwin_proc_info;
#[cfg(target_os = "macos")]
pub(crate) use darwin_proc_info::unix_listener;
pub(crate) mod door_path;
pub mod home_embedder;
#[cfg(feature = "iroh")]
pub mod iroh;
#[cfg(not(feature = "iroh"))]
#[path = "outside/iroh_off.rs"]
pub mod iroh;
mod http;
pub mod job_journal;
pub mod local_scope;
pub mod machine_switch;
mod native_stop;
pub mod paired_job;
pub mod peaks;
pub mod pool;
pub mod pool_worker;
mod process;
pub mod rented;
pub mod retire;
mod step_inputs;
pub(crate) mod websocket;
pub mod weights;

pub use beside::Beside;
pub use confine::Confine;
pub use door_path::{DoorPath, Given, NetworkPeer, PeerTarget, give};
#[doc(hidden)]
pub use door_path::pump_lab;
pub use http::{ACT_HEADER, Address, CERTIFICATE_REFUSED, HttpPort, NAME_NOT_RESOLVED, NO_TLS_SESSION, Network, Reached, Resolver};
pub use process::{ProcessPort, Speakers};

use core_base::register::Refusal;
use core_gate::open::FreshSource;
use core_gate::types::{Clock, SteadyClock, Times};
use core_machine::MachineId;
use core_replica::path::Port;
use core_rows::scope::Moment;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// This machine's clock.
// TRIAL[host-3]: the design keeps two clocks (chapter 3, "two clocks": the recording clock and the authority clock) and does not say where a host reads the second; both are this machine's one wall clock here. Brief 22 (the Gate's entries) says what the authority clock is.
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Times {
        let since_epoch = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let now = Moment(u64::try_from(since_epoch.as_millis()).unwrap_or(u64::MAX));
        Times { recording: now, authority: now }
    }
}

/// This machine's steady clock: it measures a step from the moment the host opened, and never goes back.
pub struct SteadyStd(Instant);

impl SteadyStd {
    pub fn started_now() -> SteadyStd {
        SteadyStd(Instant::now())
    }
}

impl SteadyClock for SteadyStd {
    fn micros(&self) -> u64 {
        u64::try_from(self.0.elapsed().as_micros()).unwrap_or(u64::MAX)
    }
}

/// The operating system's random numbers.
pub struct OsRandom;

impl FreshSource for OsRandom {
    fn draw(&self, _usage: &[u8]) -> [u8; 32] {
        let mut bytes = [0u8; 32];
        getrandom::getrandom(&mut bytes).expect("the operating system gives random bytes");
        bytes
    }
}

/// The path of a host that reaches no other machine: a send is refused with Replica's word, and nothing arrives.
// TRIAL[host-2]: brief 16 (Replica's path port) builds the driver between machines; until then the base host is handed this path, which says with Replica's own word that it reaches nobody.
pub struct NoPath;

impl Port for NoPath {
    fn send(&mut self, _from: MachineId, to: MachineId, _units: Vec<Vec<u8>>) -> Result<(), Refusal> {
        Err(Refusal::new(core_replica::words::PEER_UNREACHABLE, format!("this host has no path to the machine {to}")))
    }
    fn take(&mut self, _at: MachineId) -> Vec<(MachineId, Vec<u8>)> {
        Vec::new()
    }
}

/// A path that admits peers by the vault's live machine roster: the host hands it the Gate at the start of every turn
/// (`Host::follow_roster`), and it judges each peer it knows by the Gate's word on that machine (standing, key) and
/// cuts the ones that fell out. The Gate still judges every unit that arrives: a path's admission is no authority.
pub trait FollowsRoster: Send {
    /// Judges the path's peers by the Gate; gives back the machines a link to came up since the last follow, which
    /// the host meets and hands what they are owed from the start.
    fn follow(&self, gate: &core_gate::Gate) -> Vec<MachineId>;
}

/// One path held twice: the Gate sends through it at `tick`, the host takes from it what arrived and hands that to
/// `receive`. Two hosts of one process that share a driver in memory hold the same path.
#[derive(Clone)]
pub struct SharedPath(Arc<Mutex<dyn Port + Send>>);

impl SharedPath {
    pub fn new(port: impl Port + Send + 'static) -> SharedPath {
        SharedPath(Arc::new(Mutex::new(port)))
    }
    fn port(&self) -> MutexGuard<'_, dyn Port + Send + 'static> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Port for SharedPath {
    fn send(&mut self, from: MachineId, to: MachineId, units: Vec<Vec<u8>>) -> Result<(), Refusal> {
        self.port().send(from, to, units)
    }
    fn take(&mut self, at: MachineId) -> Vec<(MachineId, Vec<u8>)> {
        self.port().take(at)
    }
    fn take_up_to(&mut self, at: MachineId, max_bytes: usize) -> Vec<(MachineId, Vec<u8>)> {
        self.port().take_up_to(at, max_bytes)
    }
    fn send_bulk_keyed(
        &mut self,
        from: MachineId,
        to: MachineId,
        key: [u8; 32],
        frame: Vec<u8>,
    ) -> Result<bool, Refusal> {
        self.port().send_bulk_keyed(from, to, key, frame)
    }
    fn is_bulk_in_flight(&self, to: MachineId, key: [u8; 32]) -> bool {
        self.port().is_bulk_in_flight(to, key)
    }
    fn bulk_outbound_fits(&self, to: MachineId, frame_bytes: usize) -> bool {
        self.port().bulk_outbound_fits(to, frame_bytes)
    }
    fn peer_bulk_bytes_in(&self, from: MachineId) -> u64 {
        self.port().peer_bulk_bytes_in(from)
    }
}

#[cfg(test)]
fn post(
    act: core_base::Id,
    destination: &str,
    path: &str,
    payload: Vec<u8>,
) -> core_gate::effect::WireRequest {
    core_gate::effect::WireRequest {
        act,
        number: 0,
        destination: destination.into(),
        method: "POST".into(),
        path: path.into(),
        query: vec![],
        headers: vec![],
        header: None,
        payload,
        is_look_up: false,
        within_ms: None,
    }
}
