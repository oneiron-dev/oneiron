//! The base host: the one program that carries calls to the Gate (the design, chapter 2, "Ports the core declares and
//! works without", and chapter 16).
//!
//! A host does five things and decides nothing: it opens a vault in a folder on disk ([`Host::open`]), carries a call
//! in and its answer out ([`Host::call`]), ticks with the time it reads ([`Host::tick`]), hands what arrived from
//! another machine to the Gate ([`Host::receive`]), and closes ([`Host::close`]). [`Host::run`] is the one loop over
//! the last three. Admission, intent and settlement stay the Gate's; no rule of a notion is here.
//!
//! Everything the engine reads from outside itself is a value handed in at open ([`Opening`]): the two folders, the
//! clock, the random numbers, the path between machines, the network and the Gate's other ports. [`outside`] holds
//! the values of this machine. A host whose network reaches a destination fills every port through which a declared
//! request leaves with its one HTTP port ([`outside::HttpPort`]), read from the declarations it is handed: no list
//! of ports is kept here. A host that reaches nothing fills none, and the Gate says "not available here" at the
//! call. A server, MCP, a command line and the bindings are generated from the verbs' declarations and are not in
//! this crate. [`child`] is the supervisor of the processes the host starts (an organ, a guest's runner), and
//! [`runner`] the runner of guests inside this program.

pub mod child;
pub mod door;
pub mod forms;
pub mod outside;
pub mod runner;

use core_base::register::{Name, Refusal};
use core_gate::Gate;
use core_gate::core_body::part_b::effects::OUTSIDE_USE;
use core_gate::effect::OutsidePort;
use core_gate::open::{FreshSource, OpenArgs, Start, StoreAt};
use core_gate::receive::ReceiveReport;
use core_gate::tick::{TickBudget, TickReport};
use core_gate::types::{CallAnswer, CallId, CallReq, Clock, Ports, Times};
use core_machine::MachineId;
use core_machine::pairing::{ChallengeBoundPin, PairingAnswer};
use core_pack_api::{CompiledBody, Declaration, PortOperation};
use core_people::Challenge;
use core_replica::path::Port;
use core_rows::scope::{Moment, Place};
use core_secret::Keystore;
use outside::{HttpPort, Network, NoPath, OsRandom, SharedPath, SteadyStd, SystemClock};
use std::collections::{BTreeMap, BTreeSet};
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
    /// The forms of the packs compiled into this build, one walk each (a pack's `forms::<Forms>`): the door reads a
    /// verb's arguments as JSON text through them. The core's forms are walked always.
    pub forms: Vec<forms::WalkForms>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub random: Arc<dyn FreshSource>,
    pub path: SharedPath,
    /// Where each destination's name leads on the network, who is asked for the addresses of a name that is
    /// resolved when a request leaves, and the two bounds of every request that leaves.
    pub network: Network,
    /// The Gate's other ports (the model that says sure or unsure, the notifier, the embedder, the sandbox a lend's
    /// bytes go to, the recipient of a reveal), each with the Gate's working empty state. Its `clock` and `path` are
    /// set from the fields above. An outside port handed in here under a declared name is kept; when `network`
    /// reaches at least one destination, every other declared port through which a request leaves is filled with
    /// the host's HTTP port over it. A steady clock handed in is kept; else it is this machine's.
    pub ports: Ports,
    /// The gate on the raise of the policy's signature line (`core_gate::open::OpenExtra::line_raise_allowed`): false
    /// in the base host, so no act here or from elsewhere raises the line above format 1 while the pins of a second
    /// key are not built.
    pub line_raise_allowed: bool,
}

impl Opening {
    /// The base host on this machine: its clock, its random numbers, no path to another machine, a network that
    /// reaches no destination, no sandbox, no pack, and a vault whose Owner holds the key on this machine when the
    /// folder is empty.
    pub fn on_this_machine(data: PathBuf, keys: PathBuf) -> Opening {
        Opening {
            data,
            keys,
            start: Start::OwnersKey,
            first_person: String::new(),
            compiled: Vec::new(),
            bodies: Vec::new(),
            forms: Vec::new(),
            clock: Arc::new(SystemClock),
            random: Arc::new(OsRandom),
            path: SharedPath::new(NoPath),
            network: Network::reaching_nothing(),
            ports: Ports::default(),
            line_raise_allowed: false,
        }
    }
}

/// Fills every declared port that has an operation which leaves the vault, and the core's own port of a login's use,
/// with `port`; a name the opener filled keeps the opener's value. The names are read from the declarations handed
/// in: no list of ports is kept by hand.
fn fill_leaving_ports(outside: &mut BTreeMap<Name, Arc<dyn OutsidePort + Send + Sync>>, compiled: &[Declaration], port: Arc<dyn OutsidePort + Send + Sync>) {
    let leaving = compiled.iter().flat_map(|d| &d.ports_offered).filter(|p| p.operations.iter().any(PortOperation::leaves_vault));
    for name in leaving.map(|p| p.name.clone()).chain([OUTSIDE_USE]) {
        outside.entry(name).or_insert_with(|| port.clone());
    }
}

/// One open vault on this machine, and the values the host reads the world through.
pub struct Host {
    gate: Gate,
    clock: Arc<dyn Clock + Send + Sync>,
    path: SharedPath,
    /// The moment each challenge handed out was made for, until its call comes in.
    asked: BTreeMap<CallId, Times>,
    /// The verbs whose place is read from their input (`PlaceFrom::Input`), from the core's declaration and the
    /// ones handed in: the door puts the call's place in such a call's frame, as the core's own calls do.
    place_from_input: BTreeSet<Name>,
    /// The forms the door reads a verb's arguments and output through, walked once at open.
    forms: forms::Forms,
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
        let Opening { data, keys, start, first_person, compiled, bodies, forms, clock, random, path, network, mut ports, line_raise_allowed } = opening;
        let keystore = Keystore::open(&keys)?;
        let core = core_gate::tables::core_decl()?;
        let place_from_input = core.verbs.iter().chain(compiled.iter().flat_map(|d| &d.verbs)).filter(|v| v.place == core_pack_api::PlaceFrom::Input).map(|v| v.name.clone()).collect();
        let forms = forms::Forms::of(&core, &compiled, &forms);
        ports.clock = Some(clock.clone());
        ports.path = Some(Box::new(path.clone()));
        ports.steady.get_or_insert_with(|| Arc::new(SteadyStd::started_now()));
        // A host that reaches no destination fills no leaving port: the Gate then refuses a verb that needs one at
        // the call ("not available here"), before anything is journalled.
        if !network.leads_to.is_empty() {
            fill_leaving_ports(&mut ports.outside, &compiled, Arc::new(HttpPort::new(network)));
        }
        let gate = OpenArgs::new(StoreAt::Folder(data), keystore, clock.now())
            .compiled(compiled)
            .bodies(bodies)
            .ports(ports)
            .start(start)
            .first_person(first_person)
            .fresh(random)
            .line_raise_allowed(line_raise_allowed)
            .open()?;
        Ok(Host { gate, clock, path, asked: BTreeMap::new(), place_from_input, forms })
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

    /// Brings the Owner's own archive (`files`, as `replica.export` gave them) into this machine's empty copy, one
    /// opened to join later (`Start::Joining`): the Gate's own door (`Gate::bring_in_archive`), passed through.
    /// `presented` is the Owner's key over the challenge THIS host made for `call` ([`Host::challenge`]), and the
    /// bring-in runs at that challenge's moment. The host judges nothing: the Gate refuses a copy that holds a vault,
    /// a proof that is no key's signature over this copy's challenge, and an archive that is not that Owner's.
    pub fn bring_in_archive(&mut self, files: BTreeMap<String, Vec<u8>>, call: CallId, presented: &core_people::Presented) -> Result<core_replica::copies::BringInReport, Refusal> {
        let times = self.asked.remove(&call).unwrap_or_else(|| self.clock.now());
        self.gate.bring_in_archive(files, call, presented, times)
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
    /// order they arrived. This entry has no way to the sending machine: a row that names large bytes this machine
    /// lacks waits (`ReceiveReport::waiting`), nothing of it written, until [`Host::receive_asking`] takes it.
    pub fn receive(&mut self) -> Vec<(MachineId, ReceiveReport)> {
        let arrived = self.arrived();
        arrived.into_iter().map(|(from, units)| (from, self.gate.receive(from, units, self.clock.now()))).collect()
    }

    /// [`Host::receive`], with the way to the sending machine for the large bytes its rows name: `ask` carries one
    /// encoded ask to the machine named and gives back that machine's encoded piece ([`Host::piece_for`] there). A
    /// row then lands with its bytes in one commit or not at all; the Gate checks every piece, the carrier moves
    /// bytes only.
    pub fn receive_asking(&mut self, ask: &mut dyn FnMut(MachineId, &[u8]) -> Result<Vec<u8>, Refusal>) -> Vec<(MachineId, ReceiveReport)> {
        let arrived = self.arrived();
        arrived.into_iter().map(|(from, units)| (from, self.gate.receive_asking(from, units, self.clock.now(), &mut |bytes| ask(from, bytes)))).collect()
    }

    /// This machine's answer to one encoded ask of `peer` for a piece of the large bytes of a row: the Gate judges
    /// it on what this machine sends that peer now. The caller has proved `peer`, as for the machine it sends units to.
    pub fn piece_for(&self, peer: MachineId, ask: &[u8]) -> Result<Vec<u8>, Refusal> {
        self.gate.piece_for(peer, ask, self.clock.now())
    }

    /// What has arrived for this machine, as runs of units of one sender in the order they arrived.
    fn arrived(&mut self) -> Vec<(MachineId, Vec<Vec<u8>>)> {
        let mut runs: Vec<(MachineId, Vec<Vec<u8>>)> = Vec::new();
        for (from, unit) in self.path.take(self.machine()) {
            match runs.last_mut() {
                Some((last, units)) if *last == from => units.push(unit),
                _ => runs.push((from, vec![unit])),
            }
        }
        runs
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

    /// The forms the door reads arguments and outputs through.
    pub fn forms(&self) -> &forms::Forms {
        &self.forms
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

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::{PortDecl, Reach, Version};

    fn port(name: &'static str, reaches: &[Reach]) -> PortDecl {
        let operation = |reach: &Reach| PortOperation { name: Name::new("p.op"), reach: *reach, request: Name::new("p.in"), answer: Name::new("p.out"), look_up: false, safe_to_repeat: false, awaited: false };
        PortDecl { name: Name::new(name), input: Name::new("p.in"), output: Name::new("p.out"), operations: reaches.iter().map(operation).collect() }
    }

    /// The door of the host's ports: a declared port is filled when one of its operations leaves the vault, a port
    /// that works inside the vault is not, the core's own port of a login's use is, and a name the opener filled
    /// keeps the opener's value.
    #[test]
    fn the_ports_that_leave_the_vault_are_filled_from_the_declarations() {
        let mut pack = Declaration::new(Name::new("p"), Version::new(1, 0, 0));
        pack.ports_offered = vec![port("p.wire", &[Reach::Inside, Reach::EffectOutside]), port("p.reads", &[Reach::ReadOutside]), port("p.inside", &[Reach::Inside]), port("p.whole", &[])];
        let mine: Arc<dyn OutsidePort + Send + Sync> = Arc::new(HttpPort::new(Network::reaching_nothing()));
        let hosts: Arc<dyn OutsidePort + Send + Sync> = Arc::new(HttpPort::new(Network::reaching_nothing()));
        let mut outside = BTreeMap::from([(Name::new("p.reads"), mine.clone())]);
        fill_leaving_ports(&mut outside, &[pack], hosts.clone());
        assert_eq!(outside.keys().map(Name::as_str).collect::<Vec<_>>(), ["p.reads", "p.wire", OUTSIDE_USE.as_str()]);
        assert!(Arc::ptr_eq(&outside[&Name::new("p.reads")], &mine) && Arc::ptr_eq(&outside[&Name::new("p.wire")], &hosts));
    }
}
