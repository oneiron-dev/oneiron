//! The base host: the one program that carries calls to the Gate (the design, chapter 2, "Ports the core declares and
//! works without", and chapter 16).
//!
//! A host does five things and decides nothing: it opens a vault in a folder on disk ([`Host::open`]), carries a call
//! in and its answer out ([`Host::call`]), ticks with the time it reads ([`Host::tick`]), hands what arrived from
//! another machine to the Gate ([`Host::receive`]), and closes ([`Host::close`]). [`Host::run`] is the one loop over
//! the last three. Admission, intent and settlement stay the Gate's; no rule of a notion is here.
//!
//! Everything the engine reads from outside itself is a value handed in at open ([`Opening`]): the two folders, the
//! clock, the random numbers, the path between machines and the Gate's other ports. [`outside`] holds the values of
//! this machine. A server, MCP, a command line and the bindings are generated from the verbs' declarations and are
//! not in this crate.

pub mod outside;

use core_base::register::{Name, Refusal};
use core_gate::Gate;
use core_gate::open::{FreshSource, OpenArgs, Start, StoreAt};
use core_gate::receive::ReceiveReport;
use core_gate::tick::{TickBudget, TickReport};
use core_gate::types::{CallAnswer, CallId, CallReq, Clock, Ports, Times};
use core_machine::MachineId;
use core_machine::pairing::{ChallengeBoundPin, PairingAnswer};
use core_pack_api::{CompiledBody, Declaration};
use core_people::Challenge;
use core_replica::path::Port;
use core_rows::scope::{Moment, Place};
use core_secret::Keystore;
use outside::{NoPath, OsRandom, SharedPath, SystemClock};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// What a host is handed at open: where the vault is on this machine's disk, and every value through which the engine
/// reaches outside itself.
pub struct Opening {
    /// The Store's folder. One writer at a time: a second open is refused with the Store's word.
    pub data: PathBuf,
    /// The keystore's folder, outside the Store's folder and outside every backup.
    pub keys: PathBuf,
    /// How the vault starts, read only when the Store's folder is empty.
    pub start: Start,
    /// The name shown for the first person, read only when the Store's folder is empty.
    pub first_person: String,
    /// The packs compiled into this build: their declarations and their bodies.
    pub compiled: Vec<Declaration>,
    pub bodies: Vec<Arc<dyn CompiledBody + Send + Sync>>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub random: Arc<dyn FreshSource>,
    pub path: SharedPath,
    /// The Gate's other ports (the model that says sure or unsure, the notifier, the embedder, the outside requests by
    /// declared name), each with the Gate's working empty state. Its `clock` and `path` are set from the fields above.
    pub ports: Ports,
}

impl Opening {
    /// The base host on this machine: its clock, its random numbers, no path to another machine, no pack, and a vault
    /// whose Owner holds the key on this machine when the folder is empty.
    // TRIAL[host-1]: brief 05 (Secret's broker) builds the far side of a pack's declared outside request; until then no outside port is handed in, and the Gate itself reports a verb that needs one as not available here.
    pub fn on_this_machine(data: PathBuf, keys: PathBuf) -> Opening {
        Opening {
            data,
            keys,
            start: Start::OwnersKey,
            first_person: String::new(),
            compiled: Vec::new(),
            bodies: Vec::new(),
            clock: Arc::new(SystemClock),
            random: Arc::new(OsRandom),
            path: SharedPath::new(NoPath),
            ports: Ports::default(),
        }
    }
}

/// One open vault on this machine, and the values the host reads the world through.
pub struct Host {
    gate: Gate,
    clock: Arc<dyn Clock + Send + Sync>,
    path: SharedPath,
    /// The moment each challenge handed out was made for, until its call comes in.
    asked: BTreeMap<CallId, Times>,
}

/// What one turn of the loop did.
#[derive(Clone, Debug)]
pub struct Turn {
    pub received: Vec<(MachineId, ReceiveReport)>,
    pub tick: TickReport,
}

impl Host {
    /// Opens the vault in the folders given; on an empty folder, makes it.
    pub fn open(opening: Opening) -> Result<Host, Refusal> {
        let Opening { data, keys, start, first_person, compiled, bodies, clock, random, path, mut ports } = opening;
        let keystore = Keystore::open(&keys)?;
        ports.clock = Some(clock.clone());
        ports.path = Some(Box::new(path.clone()));
        let gate = OpenArgs::new(StoreAt::Folder(data), keystore, clock.now())
            .compiled(compiled)
            .bodies(bodies)
            .ports(ports)
            .start(start)
            .first_person(first_person)
            .fresh(random)
            .open()?;
        Ok(Host { gate, clock, path, asked: BTreeMap::new() })
    }

    /// The challenge a caller's key signs for the call `call`. The clock is read once, here, and the moment is kept
    /// for that call: the proof and the call carry the same moment.
    // TRIAL[host-4]: the Gate keeps nothing between a host's two steps (the mark gate-g6-1 of `core-gate`), so the host keeps the moment of each challenge until its call comes in; brief 22 (the Gate's entries) moves this behind `call`.
    pub fn challenge(&mut self, call: CallId) -> Challenge {
        let times = self.clock.now();
        self.asked.insert(call, times);
        self.gate.challenge_for(call, times)
    }

    /// Carries one call in and its answer out: at the moment its challenge was made for, or now when none was asked.
    pub fn call(&mut self, req: CallReq) -> CallAnswer {
        let times = self.asked.remove(&req.call).unwrap_or_else(|| self.clock.now());
        self.gate.call(req, times)
    }

    /// One call proved by the key this machine signs with (the Owner's key on the Owner's own machine). `None`: this
    /// machine keeps no such key.
    // TRIAL[host-5]: `open` makes the Owner's key inside the keystore the host handed over and gives no handle back (the mark gate-j1-12 of `core-gate`), so only the Gate can sign with it; brief 22 says how a host holds the caller's key.
    pub fn call_with_this_machines_key(&mut self, call: CallId, verb: Name, input: Vec<u8>, place: Place) -> Option<CallAnswer> {
        let times = self.clock.now();
        let presented = self.gate.present_signing_key(call, times)?;
        Some(self.gate.call(CallReq { call, verb, input, presented, for_whom: None, place }, times))
    }

    /// The joining machine's side of a pairing: the offer shown on a machine of the vault is carried in, this machine's
    /// answer is carried out, to be redeemed there.
    // TRIAL[host-6]: the pairing's answer is a door of the Gate beside its four entries (`Gate::answer_pairing`), and without it no second machine ever holds the vault; brief 22 says whether it becomes a verb of `call` or stays a door.
    pub fn answer_pairing(&mut self, offer: &ChallengeBoundPin) -> Result<PairingAnswer, Refusal> {
        self.gate.answer_pairing(offer, self.clock.now())
    }

    /// One tick at the time the host reads.
    pub fn tick(&mut self, budget: TickBudget) -> TickReport {
        self.gate.tick(self.clock.now(), budget)
    }

    /// Hands what has arrived for this machine to the Gate: one `receive` for each run of units of one sender, in the
    /// order they arrived.
    pub fn receive(&mut self) -> Vec<(MachineId, ReceiveReport)> {
        let mut runs: Vec<(MachineId, Vec<Vec<u8>>)> = Vec::new();
        for (from, unit) in self.path.take(self.machine()) {
            match runs.last_mut() {
                Some((last, units)) if *last == from => units.push(unit),
                _ => runs.push((from, vec![unit])),
            }
        }
        runs.into_iter().map(|(from, units)| (from, self.gate.receive(from, units, self.clock.now()))).collect()
    }

    /// Sends `peer` what the Gate says this machine may send it now; gives the number of units sent.
    pub fn send_to(&mut self, peer: MachineId) -> Result<usize, Refusal> {
        let units = self.gate.units_for(peer, self.clock.now());
        let sent = units.len();
        self.path.send(self.machine(), peer, units).map(|()| sent)
    }

    /// One turn of the loop: what arrived is handed in, then one tick.
    pub fn turn(&mut self, budget: TickBudget) -> Turn {
        Turn { received: self.receive(), tick: self.tick(budget) }
    }

    /// The one loop: a turn, then a sleep until the next moment something is due (never longer than `longest_sleep`),
    /// for as long as `go_on` says so after each turn. No sleep while the tick's budget ran out or the Gate says that
    /// work is owed at once (`Gate::owes_work`): a host that drives calls itself turns again after a call the same way.
    pub fn run(&mut self, budget: TickBudget, longest_sleep: Duration, mut go_on: impl FnMut(&Turn) -> bool) {
        loop {
            let turn = self.turn(budget);
            if !go_on(&turn) {
                return;
            }
            if !turn.tick.more && !self.gate.owes_work() {
                std::thread::sleep(self.until(turn.tick.next_wake).min(longest_sleep));
            }
        }
    }

    /// Closes the vault: the Store's writer lock and the keystore's lock are let go, and another process may open the
    /// folders.
    pub fn close(self) {}

    /// The open Gate, to read from: its commit number, its report of the open, this machine's id.
    pub fn gate(&self) -> &Gate {
        &self.gate
    }

    fn machine(&self) -> MachineId {
        MachineId(self.gate.machine())
    }

    /// How long from now until `wake`, on the clock the tick judges what is due by (the authority clock); with nothing
    /// due, as long as can be said.
    fn until(&self, wake: Option<Moment>) -> Duration {
        wake.map_or(Duration::MAX, |wake| Duration::from_millis(wake.0.saturating_sub(self.clock.now().authority.0)))
    }
}
