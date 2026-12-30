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
use core_gate::words::SIGN_THIS_FIRST;
use core_gate::tables::keys::KEEP_WHAT_WAS_SENT;
use core_gate::tick::{TickBudget, TickReport};
use core_gate::types::{CallAnswer, CallId, CallReq, HeldId, Receipt, ReceiptEnd};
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
use core_pack_api::{ActInput, CompiledBody, Declaration};
use core_people::{PersonId, Presented};
use core_secret::{KeyHandle, Keystore};
use core_setting::SettingPlace;
use core_vault::SignedAct;
use host_node::outside::{Address, Network, NoPath, Reached, SharedPath};
use host_node::runner::{BoundedRunner, InProgramFence, Runner, RunnerBudget};
use host_node::{Host, Opening};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// What a test's vault is opened with: the packs compiled into the build, and where the network leads. The
/// default is the core alone on a network that reaches nothing.
#[derive(Clone)]
pub struct Build {
    pub compiled: Vec<Declaration>,
    pub bodies: Vec<Arc<dyn CompiledBody + Send + Sync>>,
    /// Where each destination's name leads; one request may take 10 s and one answer 1 MiB unless a test says
    /// otherwise.
    pub network: Network,
    /// Outside ports supplied at open, in place of the host's default for those names.
    pub outside:
        std::collections::BTreeMap<Name, Arc<dyn core_gate::effect::OutsidePort + Send + Sync>>,
    /// Trusted named-send issuer supplied at open (`Ports::named_issuer`).
    pub named_issuer: Option<Arc<dyn core_gate::host::named::Issuer + Send + Sync>>,
    /// The interpreters of the base host's in-program runner (need G23), each under the name of its fence. Empty:
    /// the host hands the vault no runner, and every call of the runner port is refused.
    pub fences: Vec<(Name, Arc<dyn InProgramFence>)>,
    /// The gate on the raise of the policy's signature line (the base host's `Opening::line_raise_allowed`): false
    /// by default, as in the base host; on only in a test that asks for it ([`Build::allowing_line_raise`]).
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
    /// The same build with one more pack compiled in: its declaration and its body.
    pub fn with_pack(mut self, declaration: Declaration, body: impl CompiledBody + Send + Sync + 'static) -> Build {
        self.compiled.push(declaration);
        self.bodies.push(Arc::new(body));
        self
    }

    /// The same build with one more pack compiled in that has NO body (`BodyForm::None`): its declaration alone
    /// (need G194). The host is handed the declaration and no body for it; its kinds and keys come with the build.
    /// It can NOT add a verb, job or hook: a bodyless declaration that names one stops the build.
    pub fn with_declaration(mut self, declaration: Declaration) -> Build {
        self.compiled.push(declaration);
        self
    }

    /// The packs as an EARLIER program linked them: each declaration as `was` leaves it, and the body of every pack it
    /// changes under that declaration's pin. A vault opened with it, closed and opened with `self` goes the way of
    /// every vault whose program is replaced by a newer one. The bodies' code is today's: it can NOT show what an
    /// older body did.
    pub fn linked_before(&self, was: impl Fn(&mut Declaration)) -> Build {
        let mut before = self.clone();
        for declaration in &mut before.compiled {
            let now = declaration.pin();
            was(declaration);
            if declaration.pin() == now {
                continue;
            }
            for body in before.bodies.iter_mut().filter(|body| body.pin() == now) {
                *body = Arc::new(Steered::of_a_build(declaration.pin(), body.clone()));
            }
        }
        before
    }

    /// The same packs as a program before their indexes (`CompiledBody::row_indexes`): no body names one,
    /// so the Store keeps none and their reads scan. A vault opened with it keeps its rows as that program
    /// did, and opened again with `self` its Store files them as it opens.
    pub fn keeping_no_index(&self) -> Build {
        let mut before = self.clone();
        for body in &mut before.bodies {
            let pin = body.pin();
            *body = Arc::new(Steered::of_a_build(pin, body.clone()).keeping_no_index());
        }
        before
    }

    /// The same build with the outside port `port` filled by `with`, which is handed every request that leaves through
    /// it and says what became of each. No other port changes.
    pub fn with_outside(
        mut self,
        port: Name,
        with: Arc<dyn core_gate::effect::OutsidePort + Send + Sync>,
    ) -> Build {
        self.outside.insert(port, with);
        self
    }

    /// The same build whose openings `prepare` changes last: for a part of the host that installs itself in one.
    pub fn opening_with(mut self, prepare: impl Fn(&mut Opening) + Send + Sync + 'static) -> Build {
        self.prepare = Some(Arc::new(prepare));
        self
    }

    /// The same build with the raise of the policy's signature line above format 1 allowed: for the tests of the pin
    /// line and of the order machine, which build what the default build keeps closed.
    pub fn allowing_line_raise(mut self) -> Build {
        self.line_raise_allowed = true;
        self
    }

    /// The same build with the base host's in-program runner handed to the vault, `fence` among its interpreters:
    /// each open makes a NEW runner of them (a reopen ends every guest), a step bounded by 100,000 units of fuel and
    /// 10 s. It can NOT reach a row, a verb or a port: the Gate hands the runner code, input and import answers only.
    pub fn with_in_program_runner(mut self, fence: Name, interpreter: Arc<dyn InProgramFence>) -> Build {
        self.fences.push((fence, interpreter));
        self
    }

    /// The same build with Code Mode's JavaScript in this process ([`crate::javascript::fence`]), each step of a guest
    /// bounded by `fuel` units in place of the runner's 100,000: for a pack whose program runs through `codemode.view`.
    pub fn with_javascript(self, fuel: u64) -> Build {
        let fence = core_pack_api::runner::FENCE_JS_IN_PROGRAM;
        self.with_in_program_runner(fence, crate::javascript::fence(fuel))
    }

    /// The same build on a network that leads the destination `name` to the stand-in service on this machine's
    /// loopback. The host's table names no look-up path: a pack shapes its own look-up. A plain read
    /// reaches this socket only when the Owner's floor permits its address.
    pub fn reaching(mut self, name: &str, service: &Service) -> Build {
        let address = Address::Fixed(service.address());
        let row = Reached {
            address,
            look_up: None,
            over_tls: false,
            leaves_in_the_clear_beyond_this_machine: false,
        };
        self.network.leads_to.insert(name.to_string(), row);
        self
    }

    /// The same for a stand-in service started over TLS: the destination's row says `over_tls`, and the host
    /// trusts `authority` beside the roots built into it. The service's certificate is still checked against
    /// that root and against `name`.
    pub fn reaching_over_tls(mut self, name: &str, service: &Service, authority: &Authority) -> Build {
        let address = Address::Fixed(service.address());
        let row = Reached {
            address,
            look_up: None,
            over_tls: true,
            leaves_in_the_clear_beyond_this_machine: false,
        };
        self.network.leads_to.insert(name.to_string(), row);
        self.network.more_trusted_roots.push(authority.root());
        self
    }
}

/// One machine with its vault open: a ROOTED vault of a new machine (the kind a person really has), or the copy a
/// second machine holds of it after a pairing ([`Vault::pair_a_second_machine`]).
pub struct Vault {
    pub machine: Machine,
    /// What the vault is opened with. A change takes hold at the next [`Vault::reopen`].
    pub build: Build,
    pub(crate) joining: bool,
    /// True for a vault OUR HOST roots ([`Vault::open_hosted`]): its people sign in, and the Owner holds no key
    /// until he enrols one.
    pub(crate) hosted: bool,
    pub(crate) path: SharedPath,
    host: Option<Host>,
    /// The keys of the people other than the Owner, each on a device of their own. A device is no machine of the
    /// vault: the machines of one test share this value, so a person calls whichever machine they like.
    pub(crate) device: Arc<Mutex<Keystore>>,
    /// This machine's number among the machines of one test: it keeps the ids of their calls apart.
    pub(crate) number: u8,
    /// True once this vault paired its second machine: one vault of a test pairs once.
    pub(crate) paired: bool,
    /// The host's own table of sign-ins, as a hosted machine keeps one: the account each person without a key
    /// signs in to ([`crate::host_account`]). The Gate sees none of it: the host vouches from it.
    pub(crate) accounts: std::collections::BTreeMap<PersonId, Id>,
    calls: u64,
}

/// The device's keys ([`Vault::device_keys`]).
pub struct DeviceKeys(Arc<Mutex<Keystore>>);

impl DeviceKeys {
    /// The proof of `key` over the message of a call's challenge.
    pub fn proof(&self, key: &KeyHandle, challenge: &[u8]) -> Presented {
        let device = self.0.lock().expect("the device");
        Presented::Key { key: device.public(key).expect("a key of the device"), signature: device.sign(key, core_people::proof::PURPOSE_CALLER_PROOF, challenge).expect("the device's key signs") }
    }
}

impl Vault {
    /// A rooted vault on a new machine, opened through the base host with `build`. Nothing is installed yet.
    pub fn open(build: Build) -> Vault {
        Vault::on(Machine::new(), build, false, SharedPath::new(NoPath), Arc::new(Mutex::new(Keystore::in_memory())), 0)
    }

    /// A HOSTED vault on a new machine (card T23): our host's key roots it, the machine at its root signs people
    /// in, and the Owner is proved by his sign-in alone (every call with `who: None`) until he enrols a key.
    pub fn open_hosted(build: Build) -> Vault {
        let mut vault = Vault { hosted: true, ..Vault::closed(Machine::new(), build, false, SharedPath::new(NoPath), Arc::new(Mutex::new(Keystore::in_memory())), 0) };
        vault.reopen();
        vault
    }

    fn closed(machine: Machine, build: Build, joining: bool, path: SharedPath, device: Arc<Mutex<Keystore>>, number: u8) -> Vault {
        Vault { machine, build, joining, hosted: false, path, host: None, device, number, paired: false, accounts: Default::default(), calls: 0 }
    }

    pub(crate) fn on(machine: Machine, build: Build, joining: bool, path: SharedPath, device: Arc<Mutex<Keystore>>, number: u8) -> Vault {
        let mut vault = Vault::closed(machine, build, joining, path, device, number);
        vault.reopen();
        vault
    }

    /// Closes the vault if it is open and opens its folders again with the build as it stands.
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
        let start = match (self.joining, self.hosted) {
            (true, _) => core_gate::open::Start::Joining,
            (false, true) => core_gate::open::Start::HostedFor { account: Id::of(Purpose::new("proofs.host_sign_up"), &[b"the Owner's account"]) },
            (false, false) => core_gate::open::Start::OwnersKey,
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

    /// The open host.
    pub fn host(&mut self) -> &mut Host {
        self.host.as_mut().expect("the vault is open")
    }

    pub fn now(&self) -> u64 {
        self.machine.now()
    }

    /// Objective 52, 10 ms on: the core asks its port `store.tier_of` of the page `asked` and tells `mover` what it
    /// was told (`Host::ask_tier_of`): how many things the mover was told of, or why nothing moves.
    pub fn ask_tier_of(
        &mut self,
        asked: &core_pack_api::tier_of::Asked,
        mover: &mut dyn core_gate::tier_of::Mover,
    ) -> Result<usize, Refusal> {
        self.machine.later(10);
        self.host().ask_tier_of(asked, mover)
    }

    /// Objective 52: when `thing` was last used by an act that was handed it or wrote it, as the core keeps it
    /// (`Gate::last_use_of`); `None` for a thing the Store does not keep.
    pub fn last_use_of(&mut self, thing: &RowKey) -> Option<core_pack_api::rows::scope::Moment> {
        self.host().gate().last_use_of(thing)
    }

    /// The next moment (10 ms on) and the next call's id: every act of a test is later than the one before.
    fn step(&mut self) -> CallId {
        self.machine.later(10);
        self.calls += 1;
        CallId::of(&[b"proofs host call", &[self.number], &self.calls.to_le_bytes()])
    }

    // -----------------------------------------------------------------------------------------
    // Calls
    // -----------------------------------------------------------------------------------------

    /// Run subscription reads as a bound device (None: the Owner) on the first machine.
    /// The host only lends its Gate for immutable reads. As for signing a project birth,
    /// close it while using the machine's own folders, then give it back the vault.
    pub fn with_subscriber<T>(
        &mut self,
        who: Option<&KeyHandle>,
        read: impl FnOnce(&mut core_gate::Gate, &core_gate::call::BoundKey, core_gate::Times) -> T,
    ) -> T {
        use core_gate::open::{OpenArgs, Start, StoreAt};
        use core_gate::types::Clock;

        assert!(!self.joining && !self.hosted);
        self.close();
        let answer = {
            let _guard = crate::NO_STARTED_PROCESS_RUNS.read().unwrap_or_else(|e| e.into_inner());
            let keys = crate::keystore_again(&self.machine.keys());
            let opened = self.machine.clock.now();
            let mut gate = OpenArgs::new(StoreAt::Folder(self.machine.data()), keys, opened)
                .start(Start::OwnersKey)
                .compiled(self.build.compiled.clone())
                .bodies(self.build.bodies.clone())
                .open()
                .expect("open the subscription's Gate");
            // A handshake must be newer than the last open.
            let call = self.step();
            let times = self.machine.clock.now();
            let proof = match who {
                Some(key) => self
                    .device_keys()
                    .proof(key, &gate.challenge_for(call, times).message()),
                None => gate.present_signing_key(call, times).expect("Owner's key"),
            };
            let bound = gate.bind_key(call, &proof, times).expect("bind the caller");
            read(&mut gate, &bound, times)
        };
        self.reopen();
        answer
    }

    /// One call, the Gate's answer as it is. `who` is `None` for the key this machine signs with (the Owner's on
    /// the vault's first machine, the machine's own on a paired one; on a hosted vault the Owner's sign-in), or the
    /// key of a person on the device ([`Vault::let_in`]).
    pub fn call(&mut self, who: Option<KeyHandle>, verb: Name, frame: ActInput, place: Place) -> CallAnswer {
        if who.is_none() && self.hosted {
            let owner = self.host().gate().first_person().expect("a hosted vault has its first person");
            return self.call_signed_in(owner, verb, frame, place);
        }
        let call = self.step();
        self.dispatch_call(who, call, verb, frame, place)
    }

    /// One telling, 10 ms on, of an act with caller-chosen `call` id (for retelling a held or completed call).
    pub fn call_with_id(&mut self, who: Option<KeyHandle>, call: CallId, verb: Name, frame: ActInput, place: Place) -> CallAnswer {
        self.machine.later(10);
        if who.is_none() && self.hosted {
            let owner = self
                .host()
                .gate()
                .first_person()
                .expect("a hosted vault has its first person");
            let account = self.accounts.get(&owner).copied().unwrap_or_else(|| {
                crate::host_account("an account the host keeps for nobody")
            });
            let challenge = self.host().challenge(call);
            let presented = self
                .host()
                .gate()
                .vouch_for_sign_in(&challenge, owner, account)
                .expect("our host's key is kept on the hosted machine");
            return self.host().call(CallReq {
                call,
                verb,
                input: frame.encode(),
                presented,
                for_whom: None,
                place,
            });
        }
        self.dispatch_call(who, call, verb, frame, place)
    }

    /// One telling of the call `call` at the moment its caller has made: it does NOT move the clock.
    fn dispatch_call(&mut self, who: Option<KeyHandle>, call: CallId, verb: Name, frame: ActInput, place: Place) -> CallAnswer {
        match who {
            Some(key) => self.tell(call, &key, verb, frame.encode(), place),
            None => self.host().call_with_this_machines_key(call, verb, frame.encode(), place).expect("this machine keeps a key it signs with"),
        }
    }

    /// One telling of the call `call`, proved by `key` on the device over a challenge made for it now.
    fn tell(&mut self, call: CallId, key: &KeyHandle, verb: Name, input: Vec<u8>, place: Place) -> CallAnswer {
        let presented = self.proof_of(call, key);
        self.host().call(CallReq { call, verb, input, presented, for_whom: None, place })
    }

    /// The proof of `key` on the device for the call `call`: its signature over a challenge the host makes for it now.
    pub fn proof_of(&mut self, call: CallId, key: &KeyHandle) -> Presented {
        let challenge = self.host().challenge(call);
        self.device_keys().proof(key, &challenge.message())
    }

    /// What the device of `key` answers a challenge with, for a function of the host that makes the call by itself
    /// and asks the caller to prove it.
    pub fn signer(&self, key: KeyHandle) -> impl Fn(&core_people::Challenge) -> Presented + use<> {
        let keys = self.device_keys();
        move |challenge| keys.proof(&key, &challenge.message())
    }

    /// One call of the person whose key is on the device, whose device SIGNS the acts the Gate asks of it ("sign
    /// this first", card T23): each frame the Gate kept under this call's id is signed as it stands
    /// (`core_vault::SignedAct::sign`), handed in, and the SAME call is told again, until the Gate answers
    /// otherwise. The Gate's answer as it is: done, held, or its refusal. It proves that the person's own key signed
    /// their own act; it does NOT make the act allowed (the Gate judges that), signs nothing the Gate did not ask
    /// for, gives no Grant and lifts no hold.
    pub fn call_signed<T: Serialize>(&mut self, key: &KeyHandle, verb: Name, args: &T, place: Place) -> CallAnswer {
        self.call_frame_signed(Some(*key), verb, frame_of(args), place)
    }

    /// [`Vault::call_signed`] with a whole frame, or the Owner's call (`None`).
    pub fn call_frame_signed(&mut self, who: Option<KeyHandle>, verb: Name, frame: ActInput, place: Place) -> CallAnswer {
        let Some(key) = &who else { return self.call(None, verb, frame, place) };
        let call = self.step();
        self.tell_signed(call, key, verb, frame, place)
    }

    /// The call `call` told and signed as [`Vault::call_signed`] says.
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

    /// The keys on the device, for a test that holds the vault's Gate itself, without a host.
    pub fn device_keys(&self) -> DeviceKeys {
        DeviceKeys(self.device.clone())
    }

    /// One call the machine proves with its OWN key, also on the first machine, which signs its calls with the
    /// Owner's ([`Vault::as_this_machine`]): its actor is the machine.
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

    /// The Owner adds a person to a room; they see all of it.
    pub fn add_to_room(&mut self, place: Place, room: Id, who: PersonId) {
        let add = scope_verbs::RoomAdd { room, who: who.0, history: scope_verbs::History::Full, role: None };
        let frame = ActInput { place: Some(place), ..frame_of(&add) };
        done(self.owner_frame(scope_verbs::ADD_TO_ROOM, frame, place), &scope_verbs::ADD_TO_ROOM);
    }

    /// One call of a person who SIGNED IN at this hosted machine and presents no key (card T23): our host vouches
    /// for the sign-in to the account its own table keeps for that person, and the Gate's answer comes back as it
    /// is.
    pub fn call_signed_in(&mut self, person: PersonId, verb: Name, frame: ActInput, place: Place) -> CallAnswer {
        let account = self.accounts.get(&person).copied().unwrap_or_else(|| crate::host_account("an account the host keeps for nobody"));
        self.call_signed_in_to(account, person, verb, frame, place)
    }

    /// [`Vault::call_signed_in`] with the account named: the host vouches that `person` signed in to `account`.
    pub fn call_signed_in_to(&mut self, account: Id, person: PersonId, verb: Name, frame: ActInput, place: Place) -> CallAnswer {
        let call = self.step();
        let challenge = self.host().challenge(call);
        let presented = self.host().gate().vouch_for_sign_in(&challenge, person, account).expect("our host's key is kept on the hosted machine");
        self.host().call(CallReq { call, verb, input: frame.encode(), presented, for_whom: None, place })
    }

    /// [`Vault::call_signed_in_to`] with the verb's arguments.
    pub fn signed_in_to<T: Serialize>(&mut self, account: Id, person: PersonId, verb: Name, args: &T, place: Place) -> CallAnswer {
        self.call_signed_in_to(account, person, verb, frame_of(args), place)
    }

    /// The accept of an invitee who signed in at this hosted machine and holds no key (card T23): our host vouches
    /// that the invited `person` signed in to `vouched` for this invitation, and the accept's arguments name the
    /// account `named`. The two are the same account when the host is honest with itself.
    pub fn accept_signed_in(&mut self, invitation: core_people::InvitationId, secret: [u8; 32], person: PersonId, vouched: Id, named: Id) -> CallAnswer {
        let (call, place) = (self.step(), core_vault::log::log_place());
        let challenge = self.host().challenge(call);
        let presented = self.host().gate().vouch_for_invitee_sign_in(&challenge, &invitation, person, vouched).expect("our host's key is kept on the hosted machine");
        let args = people_verbs::AcceptArgs { invitation, secret, with: people_verbs::AcceptWith::Account { subject: named } };
        self.host().call(CallReq { call, verb: people_verbs::ACCEPT_INVITE, input: frame_of(&args).encode(), presented, for_whom: None, place })
    }

    /// The same with the verb's arguments.
    pub fn signed_in<T: Serialize>(&mut self, person: PersonId, verb: Name, args: &T, place: Place) -> CallAnswer {
        self.call_signed_in(person, verb, frame_of(args), place)
    }

    /// One call of the Owner with a whole frame: the Gate's answer as it is.
    pub fn owner_frame(&mut self, verb: Name, frame: ActInput, place: Place) -> CallAnswer {
        self.call(None, verb, frame, place)
    }

    /// One call of the Owner with the verb's arguments: the Gate's answer as it is. On a paired machine the key
    /// that proves it is the machine's own, and a test reads better with [`Vault::as_this_machine`].
    pub fn owner_answer<T: Serialize>(&mut self, verb: Name, args: &T, place: Place) -> CallAnswer {
        self.owner_frame(verb, frame_of(args), place)
    }

    /// A call of the Owner that is done: its output, read as its form.
    pub fn owner<T: Serialize, O: DeserializeOwned>(&mut self, verb: Name, args: &T, place: Place) -> O {
        decode(&done(self.owner_answer(verb.clone(), args, place), &verb).0)
    }

    /// The public half of a key on the device ([`Vault::let_in`]): what a call that names that key is handed.
    pub fn public_key_of(&self, key: &KeyHandle) -> core_secret::PublicKey {
        self.device.lock().expect("the device").public(key).expect("a key of the device")
    }

    /// One call of the person whose key is on the device: the Gate's answer as it is.
    pub fn call_as<T: Serialize>(&mut self, key: &KeyHandle, verb: Name, args: &T, place: Place) -> CallAnswer {
        self.call(Some(*key), verb, frame_of(args), place)
    }

    /// A call that is done, by the Owner (`None`) or a person on the device: its output, read as its form.
    pub fn done_by<T: Serialize, O: DeserializeOwned>(&mut self, who: Option<KeyHandle>, verb: Name, args: &T, place: Place) -> O {
        decode(&done(self.call(who, verb.clone(), frame_of(args), place), &verb).0)
    }

    // -----------------------------------------------------------------------------------------
    // Ticks
    // -----------------------------------------------------------------------------------------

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

    /// The same ticks, with what they refused.
    pub fn ticks_and_refusals(&mut self, n: usize) -> (Vec<Receipt>, Vec<Refusal>) {
        let (mut receipts, mut refused) = (Vec::new(), Vec::new());
        for report in self.tick_reports(n) {
            receipts.extend(report.receipts);
            refused.extend(report.refused);
        }
        (receipts, refused)
    }

    /// The same ticks, the whole report of each.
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

    // -----------------------------------------------------------------------------------------
    // The Owner's acts with the core's own verbs
    // -----------------------------------------------------------------------------------------

    /// The Owner installs a pack with the core's own verb; one tick runs its test and brings it into force with
    /// its own Grant. Nothing by hand: no Grant given, no hold lifted.
    pub fn install(&mut self, declaration: &Declaration) -> TickReport {
        let installed = self.owner_frame(core_pack::verbs::INSTALL, ActInput { args: declaration.encode(), ..ActInput::default() }, core_vault::log::log_place());
        done(installed, &core_pack::verbs::INSTALL);
        // A talk that settles a burst of turns (`talk.wake.debounce_ms`) would hold each wake of a test a few seconds:
        // the laboratory's vault wakes at a room's first turn, and a test of the debounce sets it again.
        let debounce = Name::new("talk.wake.debounce_ms");
        if declaration.keys.iter().any(|key| key.name == debounce) {
            self.put_setting(debounce, SettingValue::Int(0));
        }
        self.tick_after(100)
    }

    /// The Owner takes the pack `pack` out of force with the core's own verb (`pack.remove`), with his confirm where
    /// it needs one; one tick builds the table of verbs again, without its verbs. Its rows stay, and its declaration
    /// while rows of its kinds remain.
    pub fn remove_pack(&mut self, pack: &Name) -> TickReport {
        let (remove, place) = (core_pack::verbs::REMOVE, core_vault::log::log_place());
        let removed = self.owner_answer(remove.clone(), pack, place);
        self.done_or_confirmed(removed, &remove);
        self.tick_after(100)
    }

    /// The Owner's open asks.
    pub fn open_asks(&mut self) -> Vec<OpenAskSeen> {
        self.owner(checkin_verbs::OPEN_ASKS, &(), core_vault::log::log_place())
    }

    /// Another person's open asks, read by their key at `place`, a place their Grant reaches: each ask whose ladder
    /// has reached them, as the Owner's are his.
    pub fn open_asks_at(&mut self, key: &KeyHandle, place: Place) -> Vec<OpenAskSeen> {
        self.done_by(Some(*key), checkin_verbs::OPEN_ASKS, &(), place)
    }

    /// The Owner confirms one open ask by hand, over its exact effect.
    fn answer(&mut self, ask: &OpenAskSeen) {
        self.answer_as(None, ask);
    }

    /// The same by another person's key (`None`: the Owner's): their device signs the once-yes the Gate asks of it.
    fn answer_as(&mut self, who: Option<KeyHandle>, ask: &OpenAskSeen) {
        done(self.reply_to(who, ask, Reply::ApproveOnce), &checkin_verbs::ANSWER);
    }

    /// The Owner answers `ask` with `reply` (ApproveOnce, Deny, etc.) over its exact effect.
    pub fn answer_ask_with(&mut self, ask: &OpenAskSeen, reply: Reply) -> CallAnswer {
        self.reply_to(None, ask, reply)
    }

    /// One answer to `ask` by hand, over its exact effect. An ask for a power that its asker lacks takes one call
    /// alone for each reply: the one it offers (`OpenAskSeen::opening`), made at the place it was asked from.
    fn reply_to(&mut self, who: Option<KeyHandle>, ask: &OpenAskSeen, reply: Reply) -> CallAnswer {
        let preferred = if self.hosted {
            ProofKind::ConfirmByHand
        } else {
            ProofKind::HolderKey
        };
        let offered = ask.opening.as_ref().and_then(|asked| {
            let offer = asked
                .choices
                .iter()
                .find(|offer| offer.choice == reply && offer.proof == preferred)
                .or_else(|| asked.choices.iter().find(|offer| offer.choice == reply))?;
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
        self.answer(ask);
    }

    /// Another person confirms the one open ask that has reached them ([`Vault::open_asks_at`]), over its exact
    /// effect, by their key at `place`: their device signs the once-yes the Gate asks of it. No tick.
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

    /// The confirm, and the ticks that resume the held act: their receipts.
    pub fn confirm_the_one_open_ask(&mut self) -> Vec<Receipt> {
        self.answer_the_one_open_ask();
        self.ticks(8)
    }

    /// The Owner confirms every ask that is open, none when none is, and the ticks that resume what was held: their
    /// receipts and what they refused.
    pub fn confirm_every_open_ask(&mut self) -> (Vec<Receipt>, Vec<Refusal>) {
        for ask in self.open_asks() {
            self.answer(&ask);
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

    /// An act of the Owner's with `verb` that is done at once, or held for his own confirm and then confirmed:
    /// the ask that is answered is the one of THIS held act, and THIS call came back applied, once, in the ticks
    /// after the confirm. An answer of another verb fails the test.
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

    /// The Owner's own id: the proved actor of a call this machine signs with the Owner's key, read from that call's
    /// receipt. Not the first entry of the roster, which is in the order of the ids: a member may come before him.
    pub fn owner_person(&mut self) -> PersonId {
        let (_, receipt) = done(self.owner_answer(people_verbs::READ, &(), core_vault::log::log_place()), &people_verbs::READ);
        receipt.actor.as_person().expect("the key this machine signs with is the Owner's: his call is proved as a person's")
    }

    /// The Owner writes his row at the vault "reversible work never asks", for everyone, with the core's own
    /// verb. It takes the place of the start a machine or another pack has: "always ask". (A person's own reversible
    /// work starts at "never ask" with no row, whatever their role.)
    pub fn never_ask_for_reversible_work(&mut self) {
        self.never_ask_for(classes::REVERSIBLE_WORK);
    }

    /// The same row for another class of acts (`core_checkin::classes`).
    pub fn never_ask_for(&mut self, class: Name) {
        self.class_row(class, Whom::Everyone, Mode::NeverAsk);
    }

    /// The Owner writes his row at the vault "always ask before this person's reversible work": the one row that
    /// makes a person with no role wait for an ask. Takes the person's id as `Holder::person` does, and gives the
    /// row's id, by which he takes it back.
    pub fn always_ask_for_reversible_work_of(&mut self, person: impl Into<Id>) -> ModeRowId {
        self.always_ask_for(classes::REVERSIBLE_WORK, person)
    }

    /// The same row for another class of acts of this person's.
    pub fn always_ask_for(&mut self, class: Name, person: impl Into<Id>) -> ModeRowId {
        self.class_row(class, Whom::Person(PersonId(person.into())), Mode::AlwaysAsk)
    }

    /// The Owner writes his row at the vault "always ask before an act with this effect", for everyone.
    pub fn always_ask_for_effect(&mut self, effect: Name) -> ModeRowId {
        self.mode_row_about(Subject::Effect(effect), Whom::Everyone, Mode::AlwaysAsk)
    }

    /// The same row for this person or pack alone.
    pub fn always_ask_for_effect_of(&mut self, effect: Name, person: impl Into<Id>) -> ModeRowId {
        self.mode_row_about(Subject::Effect(effect), Whom::Person(PersonId(person.into())), Mode::AlwaysAsk)
    }

    /// The Owner takes back a mode row of his.
    pub fn take_back_mode_row(&mut self, row: ModeRowId) {
        self.change_mode_row(&ModeChange::Clear(row));
    }

    /// The Owner's row at the vault for one class of acts.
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

    /// The Owner gives `holder` a Grant with the core's own verb: a role, powers by name, a reach.
    pub fn give(&mut self, holder: Holder, role: Option<Name>, powers: &[Name], reach: Reach) {
        self.give_of_kind(holder, role, powers, reach, GrantKind::Ordinary);
    }

    /// The same for a Grant of any kind (a Delegate's, one that ends): the Grant's id.
    pub fn give_of_kind(&mut self, holder: Holder, role: Option<Name>, powers: &[Name], reach: Reach, kind: GrantKind) -> GrantId {
        self.give_of_kind_with_line_maxima(holder, role, powers, reach, kind, Default::default())
    }

    /// The Owner gives `holder` a Grant naming per-line spend maxima.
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

    /// The Owner names the agent `person` on this machine: from then on what it does here is an agent's own work.
    pub fn name_agent(&mut self, person: PersonId) {
        let machine = self.host().gate().machine();
        self.name_agent_on(person, machine);
    }

    /// The same for another machine of the vault: that one knows it once the two exchanged.
    pub fn name_agent_on(&mut self, person: PersonId, machine: Id) {
        let named = self.owner_answer(NAME_AGENT, &(person, machine, None::<Id>), core_vault::log::log_place());
        self.done_or_confirmed(named, &NAME_AGENT);
    }

    /// The Owner takes up another version of an installed pack; the build that is open holds its body.
    /// When a non-widening compiled pack upgrade already landed automatically at open at this exact
    /// pin, nothing remains to accept.
    pub fn accept_upgrade(&mut self, declaration: &Declaration) {
        let already = core_pack::read_row(&self.host().gate().store_snapshot(), &declaration.name)
            .ok()
            .flatten()
            .is_some_and(|(_, row)| row.pin_in_force() == Some(declaration.pin()));
        if already {
            return;
        }
        const ACCEPT: Name = Name::new("pack.accept_upgrade");
        let taken = self.owner_frame(ACCEPT, ActInput { args: declaration.encode(), ..ActInput::default() }, core_vault::log::log_place());
        self.done_or_confirmed(taken, &ACCEPT);
    }

    /// The Owner asks for the erase of one row at `place` with the core's own verb and confirms it (the ask his
    /// erase opened, whatever else is open). No tick: the erase is taken on by the ticks that follow.
    pub fn erase_confirmed(&mut self, key: &RowKey, place: Place) {
        let before: Vec<_> = self.open_asks().into_iter().map(|ask| ask.ask).collect();
        let frame = ActInput { place: Some(place), args: postcard::to_allocvec(key).expect("plain data"), ..ActInput::default() };
        let CallAnswer::Held { receipt, .. } = self.owner_frame(memory_verbs::ERASE, frame, place) else { panic!("an Owner's erase is held for his own confirm") };
        assert_eq!((&receipt.verb, receipt.end), (&memory_verbs::ERASE, ReceiptEnd::Held), "the held receipt is the erase's");
        let asks = self.open_asks();
        let opened: Vec<&OpenAskSeen> = asks.iter().filter(|ask| !before.contains(&ask.ask)).collect();
        let [ask] = opened.as_slice() else { panic!("the erase opened one ask: {asks:?}") };
        self.answer(ask);
    }

    /// The Owner erases one row at `place`: held for his confirm, then taken on by the ticks; their receipts.
    pub fn erase(&mut self, key: &RowKey, place: Place) -> Vec<Receipt> {
        self.erase_confirmed(key, place);
        self.ticks(8)
    }

    /// The Owner keeps `text` as a `memory.record` at `place` with the core's own verb: the key of its row.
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
        let args = postcard::to_allocvec(&put).expect("plain data");
        let frame = ActInput { place: Some(place), args, ..ActInput::default() };
        let answer = self.owner_frame(memory_verbs::PUT_RECORD, frame, place);
        decode(&done(answer, &memory_verbs::PUT_RECORD).0)
    }

    /// A Setting set at the vault with the core's own verb, by the Owner (`None`) or a person on the device: the
    /// Gate's answer as it is.
    pub fn set(&mut self, who: Option<KeyHandle>, key: Name, value: SettingValue) -> CallAnswer {
        let slot = SlotValue { key, place: SettingPlace::Vault, value };
        self.call(who, setting_verbs::SET, frame_of(&slot), core_vault::log::log_place())
    }

    /// The Owner puts a Setting in force at the vault, with his confirm where it needs one.
    pub fn put_setting(&mut self, key: Name, value: SettingValue) {
        self.put_setting_at(key, SettingPlace::Vault, value);
    }

    /// The same at the place `at`.
    pub fn put_setting_at(&mut self, key: Name, at: SettingPlace, value: SettingValue) {
        let answer = self.set_signed_at(None, key, at, value);
        self.done_or_confirmed(answer, &setting_verbs::SET);
    }

    /// The Owner clears a Setting of his at the vault.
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

    /// Every row as stored, and the vault open again.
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

    /// A Setting set at the vault with the core's own verb, SIGNED by whoever sets it: the Owner (`None`, whose key
    /// this machine keeps and signs with) or a person whose device signs their own `setting.set`
    /// ([`Vault::call_signed`]). The Gate's answer as it is: done, held for an ask, or its refusal, e.g.
    /// `setting.risky_needs_owner` for a risky key changed by one who is no Owner and holds no Grant of his that
    /// names it ([`setting_key_power`](crate::setting_key_power) is the power such a Grant names). It proves who
    /// signed the change; NOT what a pack reads of it, nor that another machine holds it.
    pub fn set_signed(&mut self, who: Option<KeyHandle>, key: Name, value: SettingValue) -> CallAnswer {
        let slot = SlotValue { key, place: SettingPlace::Vault, value };
        match who {
            None => self.call(None, setting_verbs::SET, frame_of(&slot), core_vault::log::log_place()),
            Some(person) => self.call_signed(&person, setting_verbs::SET, &slot, core_vault::log::log_place()),
        }
    }

    /// A line the Owner opens for `payer` at `place` with the core's own verb (`line.open`, counted by this machine,
    /// which the spec names as its issuer), and the cap he switches on at it: the Setting `line.cap` at the line's
    /// own item, set with `setting.set` (card T28). A paid act whose hold on the line is larger than the room left
    /// under `cap` is then refused by the Gate. It does NOT prove that a pack's act takes its hold on this line: the
    /// act's quote must name `payer` and `unit`. Nothing by hand: no row written, no hold placed.
    /// Opens a Line with NO `line.cap` set (`Cap::Uncapped`).
    pub fn open_line(&mut self, payer: PersonId, unit: Unit, place: Place) -> LineId {
        let issuer = Some(MachineId(self.host().gate().machine()));
        self.owner(line_verbs::OPEN, &LineSpec { payer: payer.0, unit, place, issuer }, core_vault::log::log_place())
    }

    pub fn open_line_with_cap(&mut self, payer: PersonId, unit: Unit, place: Place, cap: i64) -> LineId {
        let issuer = Some(MachineId(self.host().gate().machine()));
        let line: LineId = self.owner(line_verbs::OPEN, &LineSpec { payer: payer.0, unit, place, issuer }, core_vault::log::log_place());
        let cap = SlotValue { key: core_line::KEY_CAP, place: core_line::cap_place(&line), value: SettingValue::Int(cap) };
        let set = self.owner_answer(setting_verbs::SET, &cap, core_vault::log::log_place());
        self.done_or_confirmed(set, &setting_verbs::SET);
        line
    }

    /// The Owner switches on the normal Setting "keep what was sent": an intent then keeps its request and the far
    /// side's answer after its outcome is told (off, the default, it keeps the status alone).
    pub fn keep_what_was_sent(&mut self) {
        done(self.set(None, KEEP_WHAT_WAS_SENT, SettingValue::Bool(true)), &setting_verbs::SET);
    }

    // -----------------------------------------------------------------------------------------
    // The scan of every stored row
    // -----------------------------------------------------------------------------------------

    /// Every row of the vault as it is stored, read with the machine's keystore after a close (no verb shows every
    /// row). The vault stays closed until [`Vault::reopen`].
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
        use core_pack_api::rows::scope::Moment;

        let now = Moment(self.now());
        let times = core_gate::types::Times {
            recording: now,
            authority: now,
        };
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
