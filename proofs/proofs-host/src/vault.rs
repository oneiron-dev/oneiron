//! One machine with its vault opened through the base host, and the calls a test makes. Everything goes through
//! `Host::open`, `call` and `tick`.

use crate::{Authority, Machine, Service, Steered, decode, done, frame_of, holds, open};
use core_checkin::{
    AskId, Author, Mode, ModeRow, ModeRowId, ProofKind, Reply, Subject, Whom, classes, mode_row_id,
};
use core_gate::core_body::part_a::memory as memory_verbs;
use core_gate::core_body::part_a::scope as scope_verbs;
use core_gate::core_body::part_a::setting::{self as setting_verbs, SlotValue};
use core_gate::core_body::part_b::checkin::{self as checkin_verbs, AnswerArgs, ModeChange, OpenAskSeen};
use core_gate::core_body::part_b::people as people_verbs;
use core_gate::core_body::part_b::grant::GIVE;
use core_gate::core_body::part_b::machine::NAME_AGENT;
use core_gate::core_body::part_b::line as line_verbs;
use core_gate::open::Start;
use core_gate::opening::{OfferedAnswer, OpeningPreview};
use core_gate::words::SIGN_THIS_FIRST;
use core_gate::tables::keys::KEEP_WHAT_WAS_SENT;
use core_gate::tick::{TickBudget, TickReport};
use core_gate::types::{CallAnswer, CallId, CallReq, Clock, HeldId, Receipt, ReceiptEnd};
use core_grant::fold::Give;
use core_grant::{GrantId, GrantKind, HolderPerson, Reach};
use core_line::{LineId, LineSpec, Unit};
use core_machine::MachineId;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value as SettingValue;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey};
use core_pack_api::{ActInput, CompiledBody, Declaration, PortOperation};
use core_people::{PersonId, Presented};
use core_secret::{KeyHandle, Keystore};
use core_setting::SettingPlace;
use core_vault::SignedAct;
use host_node::outside::{Address, HttpPort, Network, NoPath, Reached, SharedPath};
use host_node::runner::{BoundedRunner, InProgramFence, Runner, RunnerBudget};
use host_node::{Host, Opening};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Packs, ports and overrides for one host. The default only opens the core offline.
#[derive(Clone)]
pub struct Build {
    pub compiled: Vec<Declaration>,
    pub bodies: Vec<Arc<dyn CompiledBody + Send + Sync>>,
    /// The default deadline is ten seconds and the response limit is one MiB.
    pub network: Network,
    /// Outside ports supplied at open, in place of the host's default for those names.
    pub outside:
        std::collections::BTreeMap<Name, Arc<dyn core_gate::effect::OutsidePort + Send + Sync>>,
    /// Trusted named-send issuer supplied at open (`Ports::named_issuer`).
    pub named_issuer: Option<Arc<dyn core_gate::host::named::Issuer + Send + Sync>>,
    /// Each open starts a fresh runner with these fences. An empty list disables the runner port.
    pub fences: Vec<(Name, Arc<dyn InProgramFence>)>,
    /// Opt in to raising the policy's signature line above format 1.
    pub line_raise_allowed: bool,
    /// What a test changes in every opening, last ([`Build::opening_with`]).
    pub prepare: Option<Arc<dyn Fn(&mut Opening) + Send + Sync>>,
}

impl Default for Build {
    fn default() -> Build {
        let network = Network {
            deadline: Duration::from_secs(10),
            largest_answer: 1 << 20,
            ..Network::reaching_nothing()
        };
        Build {
            compiled: Vec::new(),
            bodies: Vec::new(),
            fences: Vec::new(),
            network,
            outside: Default::default(),
            named_issuer: None,
            line_raise_allowed: false,
            prepare: None,
        }
    }
}

impl Build {
    pub fn with_pack(mut self, declaration: Declaration, body: impl CompiledBody + Send + Sync + 'static) -> Build {
        self.compiled.push(declaration);
        self.bodies.push(Arc::new(body));
        self
    }

    /// A bodyless pack can declare kinds and keys, never verbs, jobs or hooks.
    pub fn with_declaration(mut self, declaration: Declaration) -> Build {
        self.compiled.push(declaration);
        self
    }

    /// Repin today's bodies to earlier declarations for upgrade tests. This simulates old
    /// declarations and rows, not the behavior of older bodies.
    pub fn linked_before(&self, was: impl Fn(&mut Declaration)) -> Build {
        let mut before = self.clone();
        for declaration in &mut before.compiled {
            let now = declaration.pin();
            was(declaration);
            if declaration.pin() == now {
                continue;
            }
            for body in before.bodies.iter_mut().filter(|body| body.pin() == now) {
                *body = Arc::new(Steered::of_a_build(
                    declaration.pin(),
                    body.clone(),
                    Default::default(),
                ));
            }
        }
        before
    }

    /// Simulate an older build that must scan unindexed rows. Reopening with today's build indexes them.
    pub fn keeping_no_index(&self) -> Build {
        let mut before = self.clone();
        for body in &mut before.bodies {
            let pin = body.pin();
            *body = Arc::new(
                Steered::of_a_build(pin, body.clone(), Default::default()).keeping_no_index(),
            );
        }
        before
    }

    pub fn with_outside(
        mut self,
        port: Name,
        with: Arc<dyn core_gate::effect::OutsidePort + Send + Sync>,
    ) -> Build {
        self.outside.insert(port, with);
        self
    }

    pub fn opening_with(mut self, prepare: impl Fn(&mut Opening) + Send + Sync + 'static) -> Build {
        self.prepare = Some(Arc::new(prepare));
        self
    }

    /// Enable the host's opt-in for a signature line above format 1.
    pub fn allowing_line_raise(mut self) -> Build {
        self.line_raise_allowed = true;
        self
    }

    /// Each step is limited to 100,000 fuel and ten seconds. The guest can access only
    /// code, inputs and import answers supplied by the Gate.
    pub fn with_in_program_runner(mut self, fence: Name, interpreter: Arc<dyn InProgramFence>) -> Build {
        self.fences.push((fence, interpreter));
        self
    }

    /// QuickJS with a custom per-step fuel budget for `codemode.view`.
    pub fn with_javascript(self, fuel: u64) -> Build {
        let fence = core_pack_api::runner::FENCE_JS_IN_PROGRAM;
        self.with_in_program_runner(fence, crate::javascript::fence(fuel))
    }

    /// Routes `name` to loopback. The Owner's floor still decides whether a plain read can reach it.
    pub fn reaching(self, name: &str, service: &Service) -> Build {
        self.route(name, service, None)
    }

    /// Trust this additional TLS root while still checking the certificate against `name`.
    pub fn reaching_over_tls(self, name: &str, service: &Service, authority: &Authority) -> Build {
        self.route(name, service, Some(authority))
    }

    fn route(mut self, name: &str, service: &Service, tls: Option<&Authority>) -> Build {
        let row = Reached {
            address: Address::Fixed(service.address()),
            look_up: None,
            over_tls: tls.is_some(),
            leaves_in_the_clear_beyond_this_machine: false,
        };
        self.network.leads_to.insert(name.to_string(), row);
        if let Some(authority) = tls {
            self.network.more_trusted_roots.push(authority.root());
        }
        self
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Origin {
    Rooted,
    Hosted,
    Joining,
}

/// A rooted vault, a hosted account, or a joining copy (see [`Vault::pair_a_second_machine`]).
pub struct Vault {
    pub machine: Machine,
    /// What the vault is opened with. A change takes hold at the next [`Vault::reopen`].
    pub build: Build,
    pub(crate) origin: Origin,
    pub(crate) path: SharedPath,
    host: Option<Host>,
    /// Paired machines share a device so one key can prove calls on either machine.
    pub(crate) device: Arc<Mutex<Keystore>>,
    pub(crate) number: u8,
    pub(crate) paired: bool,
    /// The host vouches for signed-in people with these accounts. The Gate never reads the table.
    pub(crate) accounts: std::collections::BTreeMap<PersonId, Id>,
    calls: u64,
}

pub struct DeviceKeys(Arc<Mutex<Keystore>>);

impl DeviceKeys {
    pub fn proof(&self, key: &KeyHandle, challenge: &[u8]) -> Presented {
        let device = self.0.lock().expect("the device");
        Presented::Key { key: device.public(key).expect("a key of the device"), signature: device.sign(key, core_people::proof::PURPOSE_CALLER_PROOF, challenge).expect("the device's key signs") }
    }
}

impl Vault {
    /// A rooted vault on a new machine, opened through the base host with `build`. Nothing is installed yet.
    pub fn open(build: Build) -> Vault {
        Self::first(build, Origin::Rooted)
    }

    /// The host roots the vault. Its Owner signs in without enrolling a device key.
    pub fn open_hosted(build: Build) -> Vault {
        Self::first(build, Origin::Hosted)
    }

    fn first(build: Build, origin: Origin) -> Vault {
        Self::on(
            Machine::new(),
            build,
            origin,
            SharedPath::new(NoPath),
            Arc::new(Mutex::new(Keystore::in_memory())),
            0,
        )
    }

    pub(crate) fn joining_copy(&self, path: SharedPath, number: u8) -> Vault {
        Self::on(
            Machine::beside(&self.machine),
            self.build.clone(),
            Origin::Joining,
            path,
            self.device.clone(),
            number,
        )
    }

    fn on(
        machine: Machine,
        build: Build,
        origin: Origin,
        path: SharedPath,
        device: Arc<Mutex<Keystore>>,
        number: u8,
    ) -> Vault {
        let mut vault = Vault {
            machine,
            build,
            origin,
            path,
            host: None,
            device,
            number,
            paired: false,
            accounts: Default::default(),
            calls: 0,
        };
        vault.reopen();
        vault
    }

    pub fn reopen(&mut self) {
        self.close();
        let Build {
            compiled,
            bodies,
            network,
            outside,
            named_issuer,
            fences,
            line_raise_allowed,
            prepare,
        } = self.build.clone();
        let start = match self.origin {
            Origin::Joining => Start::Joining,
            Origin::Hosted => Start::HostedFor {
                account: Id::of(
                    Purpose::new("proofs.host_sign_up"),
                    &[b"the Owner's account"],
                ),
            },
            Origin::Rooted => Start::OwnersKey,
        };
        let mut opening = Opening { compiled, bodies, network, start, line_raise_allowed, path: self.path.clone(), ..self.machine.opening() };
        opening.ports.outside.extend(outside);
        opening.ports.named_issuer = named_issuer;
        if !fences.is_empty() {
            let runner = Runner::new(fences).unwrap_or_else(|refusal| panic!("the runner takes the interpreters: {refusal}"));
            let budget = RunnerBudget { fuel: 100_000, step: Duration::from_secs(10), setting: Name::new("proofs.runner_step_budget") };
            opening.ports.runner = Some(Box::new(BoundedRunner { runner, budget }));
        }
        if let Some(prepare) = prepare {
            prepare(&mut opening);
        }
        self.host = Some(open(opening));
    }

    pub fn close(&mut self) {
        if let Some(host) = self.host.take() {
            host.close();
        }
    }

    pub fn close_durably(&mut self) {
        if let Some(host) = self.host.take() {
            host.close_durably().expect("the vault closes durably");
        }
    }

    pub fn host(&mut self) -> &mut Host {
        self.host.as_mut().expect("the vault is open")
    }

    pub fn now(&self) -> u64 {
        self.machine.now()
    }

    /// Advance ten milliseconds and ask the Gate to report a page's tiers to the mover.
    pub fn ask_tier_of(
        &mut self,
        asked: &core_pack_api::tier_of::Asked,
        mover: &mut dyn core_gate::tier_of::Mover,
    ) -> Result<usize, Refusal> {
        self.machine.later(10);
        self.host().ask_tier_of(asked, mover)
    }

    /// Last use by an act, or `None` when the Store does not keep this thing.
    pub fn last_use_of(&mut self, thing: &RowKey) -> Option<core_pack_api::rows::scope::Moment> {
        self.host().gate().last_use_of(thing)
    }

    /// The next moment (10 ms on) and the next call's id: every act of a test is later than the one before.
    fn step(&mut self) -> CallId {
        self.machine.later(10);
        self.calls += 1;
        CallId::of(&[b"proofs host call", &[self.number], &self.calls.to_le_bytes()])
    }

    pub(crate) fn with_closed_keys<T>(
        &mut self,
        work: impl FnOnce(&mut Vault, Keystore) -> T,
    ) -> T {
        self.close();
        let result = crate::with_keys(&self.machine.keys(), |keys| work(self, keys));
        self.reopen();
        result
    }

    /// The Gate on this machine's folders, with the build's packs and the ports through which
    /// their requests leave, filled as the host fills them. The host must be closed.
    fn raw_gate(&self, keys: Keystore) -> core_gate::Gate {
        use core_gate::open::{OpenArgs, StoreAt};

        let build = &self.build;
        let mut ports = core_gate::host::Ports {
            outside: build.outside.clone(),
            ..Default::default()
        };
        if !build.network.leads_to.is_empty() {
            let http = Arc::new(HttpPort::new(build.network.clone()));
            for port in build.compiled.iter().flat_map(|pack| &pack.ports_offered) {
                if port.operations.iter().any(PortOperation::leaves_vault) {
                    let filled = ports.outside.entry(port.name.clone());
                    filled.or_insert_with(|| http.clone());
                }
            }
        }
        let (data, opened) = (self.machine.data(), self.machine.clock.now());
        OpenArgs::new(StoreAt::Folder(data), keys, opened)
            .start(Start::OwnersKey)
            .compiled(build.compiled.clone())
            .bodies(build.bodies.clone())
            .ports(ports)
            .open()
            .expect("open the vault's Gate")
    }

    /// Lend the Gate itself at the machine's present moment, to hold, pay and close a metered
    /// act as a host does. The host only lends it immutably, so it is closed meanwhile.
    pub fn with_gate<T>(
        &mut self,
        act: impl FnOnce(&mut core_gate::Gate, core_gate::Times) -> T,
    ) -> T {
        self.with_closed_keys(|vault, keys| {
            let mut gate = vault.raw_gate(keys);
            act(&mut gate, vault.machine.clock.now())
        })
    }

    /// Bind the first machine's Owner (`None`) or a device for a subscription. The host only
    /// lends the Gate immutably, so close it while reading subscriptions on its folders.
    pub fn with_subscriber<T>(
        &mut self,
        who: Option<&KeyHandle>,
        read: impl FnOnce(&mut core_gate::Gate, &core_gate::call::BoundKey, core_gate::Times) -> T,
    ) -> T {
        assert!(self.origin == Origin::Rooted);
        self.with_closed_keys(|vault, keys| {
            let mut gate = vault.raw_gate(keys);
            // A handshake must be newer than the last open.
            let call = vault.step();
            let times = vault.machine.clock.now();
            let proof = match who {
                Some(key) => vault
                    .device_keys()
                    .proof(key, &gate.challenge_for(call, times).message()),
                None => gate.present_signing_key(call, times).expect("Owner's key"),
            };
            let bound = gate.bind_key(call, &proof, times).expect("bind the caller");
            read(&mut gate, &bound, times)
        })
    }

    /// `None` uses the first machine's Owner key, a paired machine's own key, or the hosted
    /// Owner's sign-in. Pass a device key to call as another person.
    pub fn call(&mut self, who: Option<KeyHandle>, verb: Name, frame: ActInput, place: Place) -> CallAnswer {
        let call = self.step();
        self.dispatch_call(who, call, verb, frame, place)
    }

    /// One telling, 10 ms on, of an act with caller-chosen `call` id (for retelling a held or completed call).
    pub fn call_with_id(&mut self, who: Option<KeyHandle>, call: CallId, verb: Name, frame: ActInput, place: Place) -> CallAnswer {
        self.machine.later(10);
        self.dispatch_call(who, call, verb, frame, place)
    }

    fn dispatch_call(&mut self, who: Option<KeyHandle>, call: CallId, verb: Name, frame: ActInput, place: Place) -> CallAnswer {
        match who {
            Some(key) => self.tell(call, &key, verb, frame.encode(), place),
            None if self.origin == Origin::Hosted => {
                let owner = self
                    .host()
                    .gate()
                    .first_person()
                    .expect("a hosted vault has its first person");
                self.tell_signed_in(call, self.account_of(owner), owner, verb, frame, place)
            }
            None => self.host().call_with_this_machines_key(call, verb, frame.encode(), place).expect("this machine keeps a key it signs with"),
        }
    }

    fn tell(&mut self, call: CallId, key: &KeyHandle, verb: Name, input: Vec<u8>, place: Place) -> CallAnswer {
        let presented = self.proof_of(call, key);
        self.host().call(CallReq { call, verb, input, presented, for_whom: None, place })
    }

    /// The proof of `key` on the device for the call `call`: its signature over a challenge the host makes for it now.
    pub fn proof_of(&mut self, call: CallId, key: &KeyHandle) -> Presented {
        let challenge = self.host().challenge(call);
        self.device_keys().proof(key, &challenge.message())
    }

    /// The device's signer for a host that issues its own challenges.
    pub fn signer(&self, key: KeyHandle) -> impl Fn(&core_people::Challenge) -> Presented + use<> {
        let keys = self.device_keys();
        move |challenge| keys.proof(&key, &challenge.message())
    }

    /// Sign only the acts the Gate returned for this device on `gate.sign_this_first`, then
    /// retell the same call. A signature grants no power and lifts no hold.
    pub fn call_signed<T: Serialize>(&mut self, key: &KeyHandle, verb: Name, args: &T, place: Place) -> CallAnswer {
        self.call_frame_signed(Some(*key), verb, frame_of(args), place)
    }

    /// [`Vault::call_signed`] with a whole frame, or the Owner's call (`None`).
    pub fn call_frame_signed(&mut self, who: Option<KeyHandle>, verb: Name, frame: ActInput, place: Place) -> CallAnswer {
        let Some(key) = &who else { return self.call(None, verb, frame, place) };
        let call = self.step();
        self.tell_signed(call, key, verb, frame, place)
    }

    fn tell_signed(&mut self, call: CallId, key: &KeyHandle, verb: Name, frame: ActInput, place: Place) -> CallAnswer {
        let input = frame.encode();
        for _round in 0..8 {
            let answer = self.tell(call, key, verb.clone(), input.clone(), place);
            // The frames are read as the device key's own (the readout is the asking seat's alone).
            let proof = self.proof_of(call, key);
            let frames = self.host().acts_to_sign(call, &proof);
            if frames.is_empty() || !matches!(&answer, CallAnswer::Refused { refusal, receipt: None } if refusal.word == SIGN_THIS_FIRST) {
                return answer;
            }
            let device = self.device.lock().expect("the device");
            let signed = frames.into_iter().map(|frame| SignedAct::sign(frame, &device, key).expect("the device keeps the key the Gate asks to sign with")).collect();
            drop(device);
            self.host().gate().hand_signed_acts(call, signed);
        }
        panic!("the Gate asks the device to sign one act a round, and the call ends within eight rounds")
    }

    /// One call under an id the test names: told again with the same `name` it is the same call.
    pub fn call_named(&mut self, name: &str, key: &KeyHandle, verb: Name, frame: ActInput, place: Place) -> CallAnswer {
        self.tell(CallId::of(&[name.as_bytes()]), key, verb, frame.encode(), place)
    }

    /// Like [`Vault::call_named`], signing any acts the Gate asks of `key`'s device ("sign this first").
    pub fn call_named_signed(
        &mut self,
        name: &str,
        key: &KeyHandle,
        verb: Name,
        frame: ActInput,
        place: Place,
    ) -> CallAnswer {
        self.tell_signed(CallId::of(&[name.as_bytes()]), key, verb, frame, place)
    }

    pub fn device_keys(&self) -> DeviceKeys {
        DeviceKeys(self.device.clone())
    }

    /// Use the machine key even on the first machine, whose default signer is the Owner.
    pub fn as_the_machine<T: Serialize>(&mut self, verb: Name, args: &T, place: Place) -> CallAnswer {
        let call = self.step();
        let message = self.host().challenge(call).message();
        let key = self.host().gate().peer_signer().expect("the machine has a key of its own").public();
        let keys = Keystore::read(&self.machine.keys()).expect("the machine's keystore reads");
        let signer = keys.signer_for(&KeyHandle(key.id()), core_people::proof::PURPOSE_CALLER_PROOF).expect("the machine's key signs its calls");
        let presented = Presented::Key { key, signature: signer.sign(&message) };
        self.host().call(CallReq { call, verb, input: frame_of(args).encode(), presented, for_whom: None, place })
    }

    /// The Owner makes a room at `place` and adds `people`, who see all of it.
    pub fn make_room(&mut self, place: Place, people: &[PersonId]) -> Id {
        let room = self.owner_at(scope_verbs::MAKE_ROOM, &scope_verbs::Nothing, place);
        for who in people {
            self.add_to_room(place, room, *who);
        }
        room
    }

    pub fn add_to_room(&mut self, place: Place, room: Id, who: PersonId) {
        let add = scope_verbs::RoomAdd { room, who: who.0, history: scope_verbs::History::Full, role: None };
        let frame = crate::openings::at(place, &add);
        done(self.owner_frame(scope_verbs::ADD_TO_ROOM, frame, place), &scope_verbs::ADD_TO_ROOM);
    }

    /// The host vouches for `person` with its account table. No device key participates.
    pub fn call_signed_in(&mut self, person: PersonId, verb: Name, frame: ActInput, place: Place) -> CallAnswer {
        self.call_signed_in_to(self.account_of(person), person, verb, frame, place)
    }

    fn account_of(&self, person: PersonId) -> Id {
        self.accounts
            .get(&person)
            .copied()
            .unwrap_or_else(|| crate::host_account("an account the host keeps for nobody"))
    }

    /// [`Vault::call_signed_in`] with the account named: the host vouches that `person` signed in to `account`.
    pub fn call_signed_in_to(&mut self, account: Id, person: PersonId, verb: Name, frame: ActInput, place: Place) -> CallAnswer {
        let call = self.step();
        self.tell_signed_in(call, account, person, verb, frame, place)
    }

    fn tell_signed_in(
        &mut self,
        call: CallId,
        account: Id,
        person: PersonId,
        verb: Name,
        frame: ActInput,
        place: Place,
    ) -> CallAnswer {
        let challenge = self.host().challenge(call);
        let presented = self.host().gate().vouch_for_sign_in(&challenge, person, account).expect("our host's key is kept on the hosted machine");
        self.host().call(CallReq { call, verb, input: frame.encode(), presented, for_whom: None, place })
    }

    pub fn signed_in_to<T: Serialize>(&mut self, account: Id, person: PersonId, verb: Name, args: &T, place: Place) -> CallAnswer {
        self.call_signed_in_to(account, person, verb, frame_of(args), place)
    }

    /// Accept an invitation by sign-in. The host vouches for `vouched`, and the invitee
    /// claims `named`. Tests can vary the two accounts independently.
    pub fn accept_signed_in(&mut self, invitation: core_people::InvitationId, secret: [u8; 32], person: PersonId, vouched: Id, named: Id) -> CallAnswer {
        let (call, place) = (self.step(), core_vault::log::log_place());
        let challenge = self.host().challenge(call);
        let presented = self.host().gate().vouch_for_invitee_sign_in(&challenge, &invitation, person, vouched).expect("our host's key is kept on the hosted machine");
        let args = people_verbs::AcceptArgs { invitation, secret, with: people_verbs::AcceptWith::Account { subject: named } };
        self.host().call(CallReq { call, verb: people_verbs::ACCEPT_INVITE, input: frame_of(&args).encode(), presented, for_whom: None, place })
    }

    pub fn signed_in<T: Serialize>(&mut self, person: PersonId, verb: Name, args: &T, place: Place) -> CallAnswer {
        self.call_signed_in(person, verb, frame_of(args), place)
    }

    pub fn owner_frame(&mut self, verb: Name, frame: ActInput, place: Place) -> CallAnswer {
        self.call(None, verb, frame, place)
    }

    /// On a paired machine this proves the machine itself (see [`Vault::as_this_machine`]).
    pub fn owner_answer<T: Serialize>(&mut self, verb: Name, args: &T, place: Place) -> CallAnswer {
        self.owner_frame(verb, frame_of(args), place)
    }

    /// A call of the Owner that is done: its output, read as its form.
    pub fn owner<T: Serialize, O: DeserializeOwned>(&mut self, verb: Name, args: &T, place: Place) -> O {
        self.done_by(None, verb, args, place)
    }

    pub fn public_key_of(&self, key: &KeyHandle) -> core_secret::PublicKey {
        self.device.lock().expect("the device").public(key).expect("a key of the device")
    }

    pub fn call_as<T: Serialize>(&mut self, key: &KeyHandle, verb: Name, args: &T, place: Place) -> CallAnswer {
        self.call(Some(*key), verb, frame_of(args), place)
    }

    /// A call that is done, by the Owner (`None`) or a person on the device: its output, read as its form.
    pub fn done_by<T: Serialize, O: DeserializeOwned>(&mut self, who: Option<KeyHandle>, verb: Name, args: &T, place: Place) -> O {
        decode(&done(self.call(who, verb.clone(), frame_of(args), place), &verb).0)
    }

    /// One tick `ms` after now; no act of it may be refused.
    pub fn tick_after(&mut self, ms: u64) -> TickReport {
        self.machine.later(ms);
        let report = self.host().tick(TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        report
    }

    /// Ticks a second apart until one lands nothing and nothing is owed, at most `n`: the receipts of all of
    /// them. No act of them may be refused.
    pub fn ticks(&mut self, n: usize) -> Vec<Receipt> {
        let (receipts, refused) = self.ticks_and_refusals(n);
        assert!(refused.is_empty(), "{refused:?}");
        receipts
    }

    pub fn ticks_and_refusals(&mut self, n: usize) -> (Vec<Receipt>, Vec<Refusal>) {
        let (mut receipts, mut refused) = (Vec::new(), Vec::new());
        for report in self.tick_reports(n) {
            receipts.extend(report.receipts);
            refused.extend(report.refused);
        }
        (receipts, refused)
    }

    pub fn tick_reports(&mut self, n: usize) -> Vec<TickReport> {
        let mut reports = Vec::new();
        for _ in 0..n {
            self.machine.later(1_000);
            let report = self.host().tick(TickBudget::default());
            let quiet = report.receipts.is_empty() && report.drained == 0 && !report.more;
            reports.push(report);
            if quiet && !self.host().gate().owes_work() {
                break;
            }
        }
        reports
    }

    /// Install through the Gate and tick once for the pack test and initial Grant.
    pub fn install(&mut self, declaration: &Declaration) -> TickReport {
        let installed = self.owner_frame(core_pack::verbs::INSTALL, ActInput { args: declaration.encode(), ..ActInput::default() }, core_vault::log::log_place());
        done(installed, &core_pack::verbs::INSTALL);
        // Default to an immediate wake. Debounce tests set their own interval.
        let debounce = Name::new("talk.wake.debounce_ms");
        if declaration.keys.iter().any(|key| key.name == debounce) {
            self.put_setting(debounce, SettingValue::Int(0));
        }
        self.tick_after(100)
    }

    /// Remove and tick once. The pack's rows keep their declaration while they remain on disk.
    pub fn remove_pack(&mut self, pack: &Name) -> TickReport {
        let (remove, place) = (core_pack::verbs::REMOVE, core_vault::log::log_place());
        let removed = self.owner_answer(remove.clone(), pack, place);
        self.done_or_confirmed(removed, &remove);
        self.tick_after(100)
    }

    pub fn open_asks(&mut self) -> Vec<OpenAskSeen> {
        self.owner(checkin_verbs::OPEN_ASKS, &(), core_vault::log::log_place())
    }

    /// Read the asks whose ladder reached this person at a place their Grant reaches.
    pub fn open_asks_at(&mut self, key: &KeyHandle, place: Place) -> Vec<OpenAskSeen> {
        self.done_by(Some(*key), checkin_verbs::OPEN_ASKS, &(), place)
    }

    fn answer_as(&mut self, who: Option<KeyHandle>, ask: &OpenAskSeen) {
        done(self.reply_to(who, ask, Reply::ApproveOnce), &checkin_verbs::ANSWER);
    }

    pub fn answer_ask_with(&mut self, ask: &OpenAskSeen, reply: Reply) -> CallAnswer {
        self.reply_to(None, ask, reply)
    }

    pub(crate) fn offered<'a>(
        &self,
        preview: &'a OpeningPreview,
        reply: Reply,
    ) -> Option<&'a OfferedAnswer> {
        let preferred = match self.origin {
            Origin::Hosted => ProofKind::ConfirmByHand,
            Origin::Rooted | Origin::Joining => ProofKind::HolderKey,
        };
        preview
            .choices
            .iter()
            .filter(|offer| offer.choice == reply)
            .min_by_key(|offer| offer.proof != preferred)
    }

    /// A missing-power ask binds each reply to its offered call id and the original place.
    fn reply_to(&mut self, who: Option<KeyHandle>, ask: &OpenAskSeen, reply: Reply) -> CallAnswer {
        let offered = ask.opening.as_ref().and_then(|asked| {
            let offer = self.offered(asked, reply)?;
            Some((offer.call_id, offer.proof, asked.place))
        });
        let proof = offered.map_or(ProofKind::ConfirmByHand, |(_, p, _)| p);
        let args = AnswerArgs {
            ask: ask.ask,
            reply,
            proof,
            effect: ask.effect,
        };
        let (verb, frame) = (checkin_verbs::ANSWER, frame_of(&args));
        let Some((call, _, place)) = offered else {
            return self.call_frame_signed(who, verb, frame, core_vault::log::log_place());
        };
        match &who {
            Some(key) => {
                self.machine.later(10);
                self.tell_signed(call, key, verb, frame, place)
            }
            None => self.call_with_id(None, call, verb, frame, place),
        }
    }

    /// The Owner confirms his one open ask. No tick.
    pub fn answer_the_one_open_ask(&mut self) {
        let asks = self.open_asks();
        let [ask] = asks.as_slice() else { panic!("one open ask, the held act's: {asks:?}") };
        self.answer_as(None, ask);
    }

    /// Confirm the one ask that reached this person's device at `place`, without ticking.
    pub fn answer_the_one_open_ask_at(&mut self, key: &KeyHandle, place: Place) {
        let asks = self.open_asks_at(key, place);
        let [ask] = asks.as_slice() else {
            panic!("one open ask that reached this person, the held act's: {asks:?}")
        };
        let yes = AnswerArgs {
            ask: ask.ask,
            reply: Reply::ApproveOnce,
            proof: ProofKind::ConfirmByHand,
            effect: ask.effect,
        };
        done(self.call_signed(key, checkin_verbs::ANSWER, &yes, place), &checkin_verbs::ANSWER);
    }

    /// The Owner says no to his one open ask: the held act ends, and nothing of it is done. No tick.
    pub fn refuse_the_one_open_ask(&mut self) {
        let asks = self.open_asks();
        let [ask] = asks.as_slice() else { panic!("one open ask, the held act's: {asks:?}") };
        let no = AnswerArgs {
            ask: ask.ask,
            reply: Reply::Deny,
            proof: ProofKind::ConfirmByHand,
            effect: ask.effect,
        };
        let place = core_vault::log::log_place();
        done(self.owner_answer(checkin_verbs::ANSWER, &no, place), &checkin_verbs::ANSWER);
    }

    pub fn confirm_the_one_open_ask(&mut self) -> Vec<Receipt> {
        self.answer_the_one_open_ask();
        self.ticks(8)
    }

    /// Confirm all open asks and tick until they settle, including refusals in the result.
    pub fn confirm_every_open_ask(&mut self) -> (Vec<Receipt>, Vec<Refusal>) {
        for ask in self.open_asks() {
            self.answer_as(None, &ask);
        }
        self.ticks_and_refusals(8)
    }

    /// The Owner confirms the open ask of THIS held act, whatever else is open. No tick.
    pub fn answer_the_ask_of(&mut self, held: HeldId) {
        self.answer_the_ask_as(None, held);
    }

    /// The same by another Owner's key (`None`: the first Owner's): nobody answers an ask his own act opened.
    pub fn answer_the_ask_as(&mut self, who: Option<KeyHandle>, held: HeldId) {
        let asks: Vec<OpenAskSeen> = self.done_by(who, checkin_verbs::OPEN_ASKS, &(), core_vault::log::log_place());
        // An ask's id is made from the held act and the effect it asks about (`core_checkin::ask::ask_id`).
        let of_the_held_act = |ask: &&OpenAskSeen| ask.ask == AskId::of(&[&held.0.to_stored(), &ask.effect.to_stored()]);
        let Some(ask) = asks.iter().find(of_the_held_act) else { panic!("no open ask of the held act {held:?}: {asks:?}") };
        self.answer_as(who, ask);
    }

    /// Confirm only this held act and require exactly one applied receipt for the same call.
    pub fn done_or_confirmed(&mut self, answer: CallAnswer, verb: &Name) {
        match answer {
            CallAnswer::Done { receipt, .. } => assert_eq!(&receipt.verb, verb, "the act that is done is the {verb} that was asked for"),
            CallAnswer::Held { held, receipt } => {
                assert_eq!(&receipt.verb, verb, "the act that is held is the {verb} that was asked for");
                self.answer_the_ask_of(held);
                let receipts = self.ticks(8);
                assert_eq!(receipts.iter().filter(|r| r.call == receipt.call && r.end == ReceiptEnd::Applied).count(), 1, "the held {verb} is applied once after the Owner's confirm: {receipts:?}");
            }
            other => panic!("the Owner's {verb} is done or held for his confirm: {other:?}"),
        }
    }

    /// Read the proved actor. The roster is sorted by id, so a member can appear first.
    pub fn owner_person(&mut self) -> PersonId {
        let (_, receipt) = done(self.owner_answer(people_verbs::READ, &(), core_vault::log::log_place()), &people_verbs::READ);
        receipt.actor.as_person().expect("the key this machine signs with is the Owner's: his call is proved as a person's")
    }

    /// Override the machine and pack defaults. A person's own reversible work already starts unheld.
    pub fn never_ask_for_reversible_work(&mut self) {
        self.never_ask_for(classes::REVERSIBLE_WORK);
    }

    pub fn never_ask_for(&mut self, class: Name) {
        self.class_row(class, Whom::Everyone, Mode::NeverAsk);
    }

    /// Require approval even for this person's reversible work. The returned id revokes the rule.
    pub fn always_ask_for_reversible_work_of(&mut self, person: impl Into<Id>) -> ModeRowId {
        self.always_ask_for(classes::REVERSIBLE_WORK, person)
    }

    pub fn always_ask_for(&mut self, class: Name, person: impl Into<Id>) -> ModeRowId {
        self.class_row(class, Whom::Person(PersonId(person.into())), Mode::AlwaysAsk)
    }

    pub fn always_ask_for_effect(&mut self, effect: Name) -> ModeRowId {
        self.mode_row_about(Subject::Effect(effect), Whom::Everyone, Mode::AlwaysAsk)
    }

    pub fn always_ask_for_effect_of(&mut self, effect: Name, person: impl Into<Id>) -> ModeRowId {
        self.mode_row_about(Subject::Effect(effect), Whom::Person(PersonId(person.into())), Mode::AlwaysAsk)
    }

    pub fn take_back_mode_row(&mut self, row: ModeRowId) {
        self.change_mode_row(&ModeChange::Clear(row));
    }

    pub fn class_row(&mut self, class: Name, whom: Whom, mode: Mode) -> ModeRowId {
        self.mode_row_about(Subject::Class(class), whom, mode)
    }

    fn mode_row_about(&mut self, about: Subject, whom: Whom, mode: Mode) -> ModeRowId {
        let author = Author::PolicyHolder(self.owner_person());
        let id = mode_row_id(&about, &Reach::Vault, &whom, &author);
        let row = ModeRow { id, about, at: Reach::Vault, whom, mode, author };
        self.change_mode_row(&ModeChange::Put(row));
        id
    }

    fn change_mode_row(&mut self, change: &ModeChange) {
        let verb = checkin_verbs::WRITE_MODE_ROW;
        let written = self.owner_answer(verb, change, core_vault::log::log_place());
        self.done_or_confirmed(written, &checkin_verbs::WRITE_MODE_ROW);
    }

    pub fn give(&mut self, holder: Holder, role: Option<Name>, powers: &[Name], reach: Reach) {
        self.grant(holder, role, powers, reach);
    }

    pub fn give_of_kind(&mut self, holder: Holder, role: Option<Name>, powers: &[Name], reach: Reach, kind: GrantKind) -> GrantId {
        self.give_of_kind_with_line_maxima(holder, role, powers, reach, kind, Default::default())
    }

    pub fn give_with_line_maxima(
        &mut self,
        holder: Holder,
        role: Option<Name>,
        powers: &[Name],
        reach: Reach,
        line_maxima: std::collections::BTreeMap<Id, u64>,
    ) -> GrantId {
        self.give_of_kind_with_line_maxima(holder, role, powers, reach, GrantKind::Ordinary, line_maxima)
    }

    fn give_of_kind_with_line_maxima(
        &mut self,
        holder: Holder,
        role: Option<Name>,
        powers: &[Name],
        reach: Reach,
        kind: GrantKind,
        line_maxima: std::collections::BTreeMap<Id, u64>,
    ) -> GrantId {
        let mut give = Give::new(holder, role, powers.iter().cloned().collect(), reach, kind);
        give.line_maxima = line_maxima;
        let given = self.owner_answer(GIVE, &give, core_vault::log::log_place());
        let (_, receipt) = self.settled(given).unwrap_or_else(|(refusal, _)| panic!("the Owner gives: {refusal}"));
        let [act] = receipt.acts.as_slice() else { panic!("one signed act: {receipt:?}") };
        GrantId::of(&[&act.0.to_stored()])
    }

    pub fn name_agent(&mut self, person: PersonId) {
        let machine = self.host().gate().machine();
        self.name_agent_on(person, machine);
    }

    pub fn name_agent_on(&mut self, person: PersonId, machine: Id) {
        let named = self.owner_answer(NAME_AGENT, &(person, machine, None::<Id>), core_vault::log::log_place());
        self.done_or_confirmed(named, &NAME_AGENT);
    }

    /// Accept the upgrade with the new body already present in this build.
    pub fn accept_upgrade(&mut self, declaration: &Declaration) {
        let already = core_pack::read_row(&self.host().gate().store_snapshot(), &declaration.name)
            .expect("read installed pack before upgrade")
            .is_some_and(|(_, row)| row.pin_in_force() == Some(declaration.pin()));
        if already {
            return;
        }
        const ACCEPT: Name = Name::new("pack.accept_upgrade");
        let taken = self.owner_frame(ACCEPT, ActInput { args: declaration.encode(), ..ActInput::default() }, core_vault::log::log_place());
        self.done_or_confirmed(taken, &ACCEPT);
    }

    /// Confirm the erase without ticking. Use [`Vault::erase`] to resume it.
    pub fn erase_confirmed(&mut self, key: &RowKey, place: Place) {
        let before: Vec<_> = self.open_asks().into_iter().map(|ask| ask.ask).collect();
        let frame = crate::openings::at(place, key);
        let CallAnswer::Held { receipt, .. } = self.owner_frame(memory_verbs::ERASE, frame, place) else { panic!("an Owner's erase is held for his own confirm") };
        assert_eq!((&receipt.verb, receipt.end), (&memory_verbs::ERASE, ReceiptEnd::Held), "the held receipt is the erase's");
        let asks = self.open_asks();
        let opened: Vec<&OpenAskSeen> = asks.iter().filter(|ask| !before.contains(&ask.ask)).collect();
        let [ask] = opened.as_slice() else { panic!("the erase opened one ask: {asks:?}") };
        self.answer_as(None, ask);
    }

    /// The Owner erases one row at `place`: held for his confirm, then taken on by the ticks; their receipts.
    pub fn erase(&mut self, key: &RowKey, place: Place) -> Vec<Receipt> {
        self.erase_confirmed(key, place);
        self.ticks(8)
    }

    pub fn keep_record(&mut self, text: &str, place: Place) -> RowKey {
        let put = memory_verbs::PutRecordInput {
            kind: Name::new("memory.record"),
            text: text.to_owned(),
            fields: Default::default(),
            source: core_pack_api::rows::memory::Source::UserStated,
            level: core_pack_api::rows::scope::level::PRIVATE,
            written_from: Vec::new(),
            origin: Vec::new(),
            occurred: None,
        };
        self.owner_at(memory_verbs::PUT_RECORD, &put, place)
    }

    pub fn set(&mut self, who: Option<KeyHandle>, key: Name, value: SettingValue) -> CallAnswer {
        let slot = SlotValue { key, place: SettingPlace::Vault, value };
        self.call(who, setting_verbs::SET, frame_of(&slot), core_vault::log::log_place())
    }

    /// The Owner puts a Setting in force at the vault, with his confirm where it needs one.
    pub fn put_setting(&mut self, key: Name, value: SettingValue) {
        self.put_setting_at(key, SettingPlace::Vault, value);
    }

    pub fn put_setting_at(&mut self, key: Name, at: SettingPlace, value: SettingValue) {
        let answer = self.set_signed_at(None, key, at, value);
        self.done_or_confirmed(answer, &setting_verbs::SET);
    }

    pub fn clear_setting(&mut self, key: Name) {
        let slot = setting_verbs::Slot { key, place: SettingPlace::Vault };
        let answer = self.owner_answer(setting_verbs::CLEAR, &slot, core_vault::log::log_place());
        self.done_or_confirmed(answer, &setting_verbs::CLEAR);
    }

    /// Narrow existing rows to named readers in the closed store; leave the vault open again.
    pub fn hold_rows(&mut self, keys: &[RowKey], readers: core_pack_api::rows::readers::Readers) {
        use core_pack_api::rows::store::{Change, Op, View};
        self.close();
        {
            let (store, mut writer) = self.machine.closed_store_with_writer();
            let snap = store.snapshot();
            let ops = keys
                .iter()
                .map(|key| {
                    let mut row = snap.get(key).expect("standing row to hold");
                    row.readers = Some(readers.clone());
                    Op::Put { key: key.clone(), row }
                })
                .collect();
            writer.apply(Change { expects: Vec::new(), ops }).expect("hold rows");
        }
        self.reopen();
    }

    /// Give a standing pack Grant the provenance of an install of `hash` (Card T13).
    pub fn bind_grant_to_hash(
        &mut self,
        pack: &Name,
        hash: core_pack::ContentHash,
        grant: GrantId,
    ) {
        use core_pack_api::rows::store::{Batch, Change, Draft, Expected};
        self.close();
        {
            let (store, mut writer) = self.machine.closed_store_with_writer();
            let (row, _) = core_pack::read_row(&store.snapshot(), pack).unwrap().unwrap();
            let key = core_pack::row_key(pack);
            let put = Batch::new()
                .expect(key.clone(), Expected::Version(row.version()))
                .put(Draft::new(key, core_pack::KIND_CATALOGUE, row.place, row.body.clone()));
            let batch = core_pack::grant_came_with(put, pack, hash, grant.0);
            writer.apply(Change::from_batch(batch, &row.stamp)).expect("bind Grant to hash");
        }
        self.reopen();
    }

    pub fn rows_and_reopen(&mut self) -> Vec<(RowKey, Row)> {
        let rows = self.stored_rows();
        self.reopen();
        rows
    }

    /// How many owed markers of `work` stand in the closed store, then reopens the vault.
    pub fn markers_and_reopen(&mut self, work: &Name) -> usize {
        self.close();
        let count = self.machine.closed_store().markers(work).len();
        self.reopen();
        count
    }

    /// Sign as the Owner (`None`) or the named device. The Gate still judges the Grant.
    pub fn set_signed(&mut self, who: Option<KeyHandle>, key: Name, value: SettingValue) -> CallAnswer {
        self.set_signed_at(who, key, SettingPlace::Vault, value)
    }

    pub fn set_signed_at(
        &mut self,
        who: Option<KeyHandle>,
        key: Name,
        at: SettingPlace,
        value: SettingValue,
    ) -> CallAnswer {
        let slot = SlotValue { key, place: at, value };
        self.call_frame_signed(who, setting_verbs::SET, frame_of(&slot), core_vault::log::log_place())
    }

    /// Open an uncapped line issued by this machine.
    pub fn open_line(&mut self, payer: PersonId, unit: Unit, place: Place) -> LineId {
        let issuer = Some(MachineId(self.host().gate().machine()));
        self.owner(line_verbs::OPEN, &LineSpec { payer: payer.0, unit, place, issuer }, core_vault::log::log_place())
    }

    pub fn open_line_with_cap(&mut self, payer: PersonId, unit: Unit, place: Place, cap: i64) -> LineId {
        let line = self.open_line(payer, unit, place);
        self.put_setting_at(core_line::KEY_CAP, core_line::cap_place(&line), SettingValue::Int(cap));
        line
    }

    /// Keep the request and answer of a settled intent. By default only its status survives.
    pub fn keep_what_was_sent(&mut self) {
        done(self.set(None, KEEP_WHAT_WAS_SENT, SettingValue::Bool(true)), &setting_verbs::SET);
    }

    /// Close the vault to scan every stored row. No verb exposes them all.
    pub fn stored_rows(&mut self) -> Vec<(RowKey, Row)> {
        self.close();
        self.machine.stored_rows()
    }

    /// The rows of one table as they are stored, each read as its form, after a close.
    pub fn rows_of<T: DeserializeOwned>(&mut self, table: &Name) -> Vec<T> {
        self.stored_rows().into_iter().filter(|(key, _)| &key.table == table).filter_map(|(_, row)| row.read::<T>()).collect()
    }

    /// The tables whose rows hold `value` in a body or a key, after a close: empty is "no row holds it".
    pub fn tables_holding(&mut self, value: &[u8]) -> Vec<String> {
        self.stored_rows().into_iter().filter(|(key, row)| holds(&row.body, value) || holds(&key.key, value)).map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect()
    }

    /// Rebuilds the folded authority state read-only from the persisted log and evaluates
    /// `Folded::act_power_at` directly for `(verb, holder, place)` on this machine.
    pub fn act_power_judgement(
        &mut self,
        verb: &Name,
        holder: Holder,
        place: Place,
    ) -> core_grant::ActPowerJudgement {
        use core_gate::folded::{FoldContext, Folded};
        use core_grant::{
            ActPowerContext, ActPowerJudgement, ActPowerQuery, ActPowerRoute, AgentReach,
        };
        use core_pack_api::rows::replica::CopyState;

        let times = self.machine.clock.now();
        let snapshot = self.host().gate().store_snapshot();
        let machine = self.host().gate().machine();
        let core = core_gate::tables::core_decl().expect("core declaration");
        let tables = core_gate::tables::build_tables(&core, &self.build.compiled, &snapshot)
            .expect("tables");
        let copy = CopyState {
            storage: machine,
            joined: true,
        };
        let fold_cx = FoldContext {
            tables: &tables,
            times,
            machine,
            copy: &copy,
        };
        let folded = Folded::from_log(&snapshot, &fold_cx).expect("fold from log");
        let Some(desc) = folded.act_power_descriptor(&tables, verb) else {
            return ActPowerJudgement::Missing(Refusal::new(
                core_grant::words::MISSING_POWER,
                format!("{verb} is not an active registered act power"),
            ));
        };
        let chain = core_gate::core_body::part_b::act_switch::parent_chain_at(&snapshot, &place)
            .expect("parent chain");
        let machine_reach = match holder.as_person() {
            Some(p) => match core_machine::agent_reach(
                &folded.machine,
                &folded.people,
                &folded.rooting(),
                core_machine::agent_reach_default(&folded.setting),
                &p,
                Some(MachineId(machine)),
            ) {
                core_machine::AgentReach::Acts => AgentReach::Acts,
                core_machine::AgentReach::Proposes => AgentReach::Proposes,
            },
            None => AgentReach::Acts,
        };
        let pause_key = core_pack_api::decls::grant::keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS;
        let pause_after = if tables.keys.get(&pause_key).is_some() {
            let at = core_setting::ReadAt {
                chain: chain.clone(),
                ..core_setting::ReadAt::vault()
            };
            core_setting::value_in_force(&snapshot, &tables.keys, &pause_key, &at)
                .map(|v| v.value)
                .unwrap_or(SettingValue::Int(0))
        } else {
            SettingValue::Absent
        };
        let last_use = |id: &GrantId| core_grant::access::last_use_of(&snapshot, id);
        let reach = Reach::At(place);
        let query = ActPowerQuery {
            descriptor: &desc,
            holder,
            reach: &reach,
            chain: &chain,
            route: ActPowerRoute::Direct {
                direct_owner_eligible: true,
                machine_reach,
                run_grants: None,
            },
            context: ActPowerContext::Live {
                authority_now: times.authority,
                recording_now: times.recording,
                pause_after: &pause_after,
                last_use_of: &last_use,
            },
            role_presets: None,
        };
        folded.act_power_at(&query)
    }

    /// Snapshot of every stored Setting row (across all Setting tables, with version and body)
    /// and every Setting signed act in the authority log, for proving a write touched no Setting.
    pub fn setting_history_snapshot(
        &mut self,
    ) -> (Vec<(RowKey, Id, Vec<u8>)>, Vec<core_vault::ActId>) {
        use core_pack_api::rows::store::View;

        let snapshot = self.host().gate().store_snapshot();
        let tables = [
            core_setting::TABLE_VALUE,
            core_setting::TABLE_DEFAULT,
            core_setting::TABLE_ACCEPTED,
            core_setting::TABLE_MARK,
            core_setting::TABLE_CHANGE,
            core_setting::TABLE_FIT,
            core_setting::TABLE_PROPOSED,
        ];
        let mut rows = Vec::new();
        for table in tables {
            for (raw_key, row) in snapshot.scan(&table, b"") {
                rows.push((RowKey::new(table.clone(), raw_key), row.version(), row.body));
            }
        }
        rows.sort_by(|a, b| a.0.cmp(&b.0));
        let mut acts: Vec<core_vault::ActId> = core_vault::log::acts(&snapshot)
            .into_iter()
            .filter(|act| core_setting::ACT_KINDS.contains(&act.body.kind))
            .map(|act| act.id())
            .collect();
        acts.sort();
        (rows, acts)
    }
}
