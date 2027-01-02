//! Each test gets an isolated vault behind the Gate. A device proves a person, and
//! [`OWNER`] uses the vault's original sign-in method. Unless a test specifies
//! otherwise, reversible work and widening someone else's grant need no check-in.
#![allow(dead_code)]

mod calls;
mod files;
mod law;
mod model_channels;
pub(crate) mod model_ids;
mod openings;
mod owner_keys;
mod packs;
mod pacts;
mod pages;
mod phone;
mod projects;
#[allow(unused_imports)]
pub use {
    calls::*, files::*, law::*, model_channels::*, openings::*, owner_keys::*, packs::*, pacts::*,
    pages::*, phone::*, projects::*,
};

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_checkin::classes::{REVERSIBLE_WORK, WIDEN_OTHERS_GRANT};
use core_checkin::{AskId, AskRow, Author, Mode, ProofKind, Reply, Subject, Whom};
use core_decls::grant::{GrantId, GrantKind, Holder, Reach, owner_open_key};
use core_decls::setting::{SlotValue, Value};
use core_gate::call::{HandedValue, HeldAct, read_held};
use core_gate::core_body::part_b::checkin::{
    ANSWER, AnswerArgs, ModeChange, OPEN_ASKS, OpenAskSeen, WRITE_MODE_ROW,
};
use core_gate::core_body::part_b::grant::{GIVE, MAKE_OWNER, TAKE_BACK};
use core_gate::core_body::part_b::machine::{
    NAME_AGENT, REDEEM, ResidenceArgs, SET_RESIDENCE, SHOW_LINK, ShowLinkArgs,
};
use core_gate::core_body::part_b::people::{
    ACCEPT, INVITE, InvitationArgs, InviteArgs, Invited, LET_BACK_IN, LetBackInArgs, PUT_OUT,
    PutOutArgs,
};
use core_gate::core_body::part_b::replica::EXPORT;
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::tick::{TickBudget, TickReport};
use core_gate::{CallAnswer, CallId, CallReq, Gate, HeldId, Ports, Receipt, Times};
use core_grant::fold::{Give, TakeBack};
use core_grant::judge::is_owner_grant;
use core_machine::acts::AgentNamed;
use core_machine::pairing::{ChallengeBoundPin, LinkAnswer};
use core_machine::{DeviceClass, MachineClass, MachineId, ResidenceLevel};
use core_pack_api::{
    ActInput, BodyForm, CompiledBody, Declaration, InnerCall, PlaceFrom, VerbDecl, Version,
};
use core_people::proof::{PURPOSE_CALLER_PROOF, Presented};
use core_people::{PersonId, PersonKind};
use core_replica::{Unit, encode as encode_unit};
use core_rows::scope::{Moment, Place};
use core_rows::store::View;
use core_secret::{KeyHandle, Keystore, PublicKey};
use core_setting::SettingPlace;
use core_store::Snapshot;
use core_vault::{ActBody, ActId, SignedAct, Verdict, log};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::cell::Cell;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use tempfile::TempDir;

/// The Owner, where a call names who makes it.
pub const OWNER: Option<&Device> = None;

pub fn id(label: &str) -> Id {
    Id::of(Purpose::new("test.laboratory"), &[label.as_bytes()])
}

pub fn world(label: &str) -> Place {
    Place::whole_world(id(label))
}

/// The two clocks at one moment.
pub fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

pub fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).unwrap()
}

pub fn plain_input(args: &impl Serialize) -> ActInput {
    ActInput {
        args: encode(args),
        ..ActInput::default()
    }
}

pub fn decode<T: DeserializeOwned>(bytes: &[u8]) -> T {
    postcard::from_bytes(bytes).unwrap()
}

#[track_caller]
pub fn done(answer: CallAnswer) -> (Vec<u8>, Receipt) {
    match answer {
        CallAnswer::Done { output, receipt } => (output, receipt),
        other => panic!("not done: {other:?}"),
    }
}

#[track_caller]
pub fn done_as<T: DeserializeOwned>(answer: CallAnswer) -> T {
    decode(&done(answer).0)
}

#[track_caller]
pub fn refused(answer: CallAnswer) -> Refusal {
    match answer {
        CallAnswer::Refused { refusal, .. } => refusal,
        other => panic!("not refused: {other:?}"),
    }
}

#[track_caller]
pub fn held(answer: CallAnswer) -> (HeldId, Receipt) {
    match answer {
        CallAnswer::Held { held, receipt } => (held, receipt),
        other => panic!("not held: {other:?}"),
    }
}

/// Whether this machine's fold counts an install of `pin`.
pub fn pinned(gate: &Gate, pin: &core_pack_api::Pin) -> bool {
    let pins = gate.folded.pins.get(&pin.name);
    pins.is_some_and(|hashes| hashes.contains(&pin.hash.0))
}

/// Whether any rung of the ask names this person.
pub fn on_a_rung(ask: &AskRow, person: PersonId) -> bool {
    ask.rungs.iter().any(|r| r.people.contains(&person))
}

/// The legacy Setting key name and canonical declared act power name (`x.power.y`) of `verb`.
pub fn opening_of(verb: &Name) -> (Name, Name) {
    let key = owner_open_key(verb.as_str()).unwrap();
    let power = core_pack_api::act_power_name(verb.as_str()).unwrap();
    (key, power)
}

/// A person's own device: the one key that proves and signs for them, outside the vault.
pub struct Device {
    pub person: PersonId,
    pub keys: Keystore,
    pub key: KeyHandle,
}

impl Device {
    pub fn new(person: PersonId) -> Device {
        let mut keys = Keystore::in_memory();
        let key = keys.generate();
        Device { person, keys, key }
    }

    pub fn holder(&self) -> Holder {
        Holder::person(self.person)
    }

    pub fn public(&self) -> PublicKey {
        self.keys.public(&self.key).unwrap()
    }

    pub fn present(&self, gate: &Gate, call: CallId, t: Times) -> Presented {
        key_proof(&self.keys, &self.key, gate, call, t)
    }
}

pub(crate) fn key_proof(
    keys: &Keystore,
    key: &KeyHandle,
    gate: &Gate,
    call: CallId,
    t: Times,
) -> Presented {
    let message = gate.challenge_for(call, t).message();
    Presented::Key {
        key: keys.public(key).unwrap(),
        signature: keys.sign(key, PURPOSE_CALLER_PROOF, &message).unwrap(),
    }
}

// Each challenge and each requested act must be signed with the same external key.
fn signed_call(
    gate: &mut Gate,
    mut req: CallReq,
    t: Times,
    keys: &Keystore,
    key: &KeyHandle,
) -> CallAnswer {
    for _ in 0..8 {
        req.presented = key_proof(keys, key, gate, req.call, t);
        let answer = gate.call(req.clone(), t);
        if !matches!(&answer, CallAnswer::Refused { refusal, .. } if refusal.word == core_gate::words::SIGN_THIS_FIRST)
        {
            return answer;
        }
        let frames = gate.acts_to_sign(req.call, &req.presented, t);
        let signed = frames
            .into_iter()
            .map(|frame| SignedAct::sign(frame, keys, key).unwrap())
            .collect();
        gate.hand_signed_acts(req.call, signed);
    }
    panic!("the Gate asks for signatures without end")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rooting {
    /// In the Owner's key.
    Rooted,
    /// One machine, no root yet.
    Unrooted,
    /// In our host's key: the Owner signs in to an account and holds no key.
    Hosted,
}

/// A pack compiled into the vault's build: its declaration and its body.
#[derive(Clone)]
pub struct Pack(pub Declaration, pub Arc<dyn CompiledBody + Send + Sync>);

/// One vault on one machine.
pub struct Lab {
    pub gate: Gate,
    pub owner: PersonId,
    pub clock: u64,
    start: Rooting,
    packs: Vec<Pack>,
    /// What the host fills, made anew at each open.
    ports: Arc<dyn Fn() -> Ports>,
    dir: TempDir,
}

fn account() -> Id {
    id("the Owner's account")
}

pub(crate) fn in_folder(dir: &TempDir, t: Times) -> OpenArgs {
    let keys = Keystore::open(&dir.path().join("keys")).unwrap();
    OpenArgs::new(StoreAt::Folder(dir.path().join("vault")), keys, t)
}

fn compiled(args: OpenArgs, packs: &[Pack], omit: &[Name]) -> OpenArgs {
    args.compiled(packs.iter().map(|p| p.0.clone()).collect())
        .bodies(
            packs
                .iter()
                .filter(|p| !omit.contains(&p.0.name))
                .map(|p| p.1.clone())
                .collect(),
        )
}

pub(crate) fn open_in(
    dir: &TempDir,
    start: Rooting,
    packs: &[Pack],
    omit: &[Name],
    ports: Ports,
    t: Times,
) -> Gate {
    let start = match start {
        Rooting::Rooted => Start::OwnersKey,
        Rooting::Unrooted => Start::NoRootYet,
        Rooting::Hosted => Start::HostedFor { account: account() },
    };
    compiled(in_folder(dir, t), packs, omit)
        .ports(ports)
        .start(start)
        .first_person("Ann")
        .open()
        .unwrap()
}

/// A new folder with a vault in it that is rooted in an Owner's key. The rooting is near two seconds of signatures, so
/// a test program makes its first rooted vault once, its second once, and so on, and each test opens copies: two
/// vaults of one test are never the same vault.
fn rooted_folder() -> TempDir {
    static MADE: Mutex<Vec<Arc<OnceLock<TempDir>>>> = Mutex::new(Vec::new());
    thread_local!(static OPENED: Cell<usize> = const { Cell::new(0) });
    let nth = OPENED.replace(OPENED.get() + 1);
    let made = {
        let mut made = MADE.lock().unwrap();
        while made.len() <= nth {
            made.push(Arc::default());
        }
        made[nth].clone()
    };
    let first = made.get_or_init(|| {
        let dir = tempfile::tempdir().unwrap();
        open_in(&dir, Rooting::Rooted, &[], &[], Ports::default(), at(1_000));
        dir
    });
    let dir = tempfile::tempdir().unwrap();
    copy_folder(first.path(), dir.path());
    dir
}

pub(crate) fn copy_folder(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().map(Result::unwrap) {
        let to = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_folder(&entry.path(), &to);
        } else {
            std::fs::copy(entry.path(), to).unwrap();
        }
    }
}

impl Lab {
    pub fn rooted() -> Lab {
        Lab::open(Rooting::Rooted, vec![])
    }

    pub fn unrooted() -> Lab {
        Lab::open(Rooting::Unrooted, vec![])
    }

    pub fn hosted() -> Lab {
        Lab::open(Rooting::Hosted, vec![])
    }

    /// A vault of this start with these packs installed and in force.
    pub fn open(start: Rooting, packs: Vec<Pack>) -> Lab {
        Lab::open_on(start, packs, Arc::new(Ports::default))
    }

    /// Like [`Lab::open`], except each pack is installed with a pre-row-2 `ACT_INSTALL` carrying
    /// only `InstallAct { pin }` (no role presets in the log) so its presets stand in this
    /// machine's local catalogue only.
    pub fn open_legacy(start: Rooting, packs: Vec<Pack>) -> Lab {
        let mut lab = Lab::bare(start, packs);
        for pack in lab.packs.clone() {
            lab = lab.install_legacy(&pack.0);
        }
        lab.without_routine_asks()
    }

    pub fn open_on(start: Rooting, packs: Vec<Pack>, ports: Arc<dyn Fn() -> Ports>) -> Lab {
        let mut lab = Lab::bare_on(start, packs, ports);
        for pack in lab.packs.clone() {
            lab.install(&pack.0);
        }
        lab.without_routine_asks()
    }

    pub(crate) fn without_routine_asks(mut self) -> Lab {
        for class in [REVERSIBLE_WORK, WIDEN_OTHERS_GRANT] {
            self.mode(Whom::Everyone, Subject::Class(class), Mode::NeverAsk);
        }
        self
    }

    /// The same as the build stands: nothing installed, every wait of the core's as it starts.
    pub fn bare(start: Rooting, packs: Vec<Pack>) -> Lab {
        Lab::bare_on(start, packs, Arc::new(Ports::default))
    }

    pub fn bare_on(start: Rooting, packs: Vec<Pack>, ports: Arc<dyn Fn() -> Ports>) -> Lab {
        let dir = match start {
            Rooting::Rooted => rooted_folder(),
            _ => tempfile::tempdir().unwrap(),
        };
        let gate = open_in(&dir, start, &packs, &[], ports(), at(1_500));
        let owner = gate.first_person().unwrap();
        Lab {
            gate,
            owner,
            clock: 2_000,
            start,
            packs,
            ports,
            dir,
        }
    }

    pub fn reopen(self) -> Lab {
        self.reload(&[])
    }

    pub fn reopen_with_ports(mut self, ports: Arc<dyn Fn() -> Ports>) -> Lab {
        self.ports = ports;
        self.reopen()
    }

    pub fn reopen_with(mut self, packs: Vec<Pack>) -> Lab {
        self.packs = packs;
        self.reopen()
    }

    /// Omitted bodies keep their declarations, so a call can report `BodyNotHere`.
    pub fn reopen_without_bodies(mut self, packs: Vec<Pack>, omit: &[Name]) -> Lab {
        self.packs = packs;
        self.reload(omit)
    }

    fn reload(mut self, omit: &[Name]) -> Lab {
        self.gate.keystore.save().unwrap();
        let t = self.next();
        drop(self.gate);
        self.gate = open_in(&self.dir, self.start, &self.packs, omit, (self.ports)(), t);
        self
    }

    /// The next moment, 100 ms on.
    pub fn next(&mut self) -> Times {
        self.later(100)
    }

    pub fn later(&mut self, ms: u64) -> Times {
        self.clock += ms;
        at(self.clock)
    }

    /// One tick, whatever it refuses.
    pub fn tick(&mut self) -> TickReport {
        let t = self.next();
        self.gate.tick(t, TickBudget::default())
    }

    #[track_caller]
    pub fn tick_ok(&mut self) -> TickReport {
        let report = self.tick();
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        report
    }

    /// Ticks until one writes nothing and leaves nothing to do, and waits for any compaction
    /// running beside the writer to finish and publish its files.
    #[track_caller]
    pub fn rest(&mut self) {
        for _ in 0..100 {
            let seq = self.gate.seq();
            let more = self.tick().more;
            self.gate.finish_compaction().unwrap();
            if !more && self.gate.seq() == seq {
                return;
            }
        }
        panic!("the vault does not come to rest");
    }

    pub fn rows(&self) -> Snapshot {
        self.gate.store.snapshot()
    }

    pub fn machine(&self) -> MachineId {
        MachineId(self.gate.machine())
    }

    /// How many asks, held acts and signed acts the vault keeps: what a refused call leaves as it was.
    pub fn footprint(&self) -> [usize; 3] {
        let rows = self.rows();
        [
            rows.scan(&core_checkin::TABLE_ASK, b"").len(),
            rows.scan(&core_gate::kinds::TABLE_HELD, b"").len(),
            log::acts(&rows).len(),
        ]
    }

    pub fn call<'a, T: Serialize>(
        &mut self,
        who: impl Into<Option<&'a Device>>,
        verb: Name,
        args: &T,
    ) -> CallAnswer {
        self.call_at(who, verb, args, vault_place())
    }

    pub fn call_at<'a, T: Serialize>(
        &mut self,
        who: impl Into<Option<&'a Device>>,
        verb: Name,
        args: &T,
        place: Place,
    ) -> CallAnswer {
        let req = self.request_at(verb, args, place);
        self.tell(who, &req)
    }

    pub fn request_at(&mut self, verb: Name, args: &impl Serialize, place: Place) -> CallReq {
        let frame = self.frame(&verb, encode(args), place);
        self.request(verb, frame, place)
    }

    /// A call's frame around the verb's arguments, with the place in it where the verb reads it from there.
    pub fn frame(&self, verb: &Name, args: Vec<u8>, place: Place) -> Vec<u8> {
        frame_on(&self.gate, verb, args, place)
    }

    /// A call with an id of its own that is not told yet ([`Lab::tell`] proves it and tells it, again and again).
    pub fn request(&mut self, verb: Name, input: Vec<u8>, place: Place) -> CallReq {
        let t = self.next();
        CallReq {
            call: CallId::of(&[b"laboratory", &t.recording.0.to_le_bytes()]),
            verb,
            input,
            presented: Presented::OneMachine,
            for_whom: None,
            place,
        }
    }

    /// One telling of a call: proved now, and each act the Gate asks the device to sign first is signed.
    pub fn tell<'a>(&mut self, who: impl Into<Option<&'a Device>>, req: &CallReq) -> CallAnswer {
        let t = self.next();
        if let Some(device) = who.into() {
            return signed_call(&mut self.gate, req.clone(), t, &device.keys, &device.key);
        }
        let mut req = req.clone();
        req.presented = self.proof(OWNER, req.call, t);
        self.gate.call(req, t)
    }

    /// The proof of who calls: the device's key, or the Owner's way of this start.
    pub fn proof(&self, who: Option<&Device>, call: CallId, t: Times) -> Presented {
        match (who, self.start) {
            (Some(device), _) => device.present(&self.gate, call, t),
            (None, Rooting::Unrooted) => Presented::OneMachine,
            (None, Rooting::Hosted) => {
                let challenge = self.gate.challenge_for(call, t);
                self.gate
                    .vouch_for_sign_in(&challenge, self.owner, account())
                    .unwrap()
            }
            (None, Rooting::Rooted) => self.gate.present_signing_key(call, t).unwrap(),
        }
    }

    #[track_caller]
    pub fn read<'a, A: Serialize, O: DeserializeOwned>(
        &mut self,
        who: impl Into<Option<&'a Device>>,
        verb: Name,
        args: &A,
    ) -> O {
        self.read_at(who, verb, args, vault_place())
    }

    #[track_caller]
    pub fn read_at<'a, A: Serialize, O: DeserializeOwned>(
        &mut self,
        who: impl Into<Option<&'a Device>>,
        verb: Name,
        args: &A,
        place: Place,
    ) -> O {
        done_as(self.call_at(who, verb, args, place))
    }

    /// An act of the Owner's, done at once or held and confirmed by him: its receipt.
    #[track_caller]
    pub fn owner<T: Serialize>(&mut self, verb: Name, args: &T) -> Receipt {
        let answer = self.call(OWNER, verb, args);
        self.settled(answer)
    }

    /// The receipt of an act that is done, or held and then confirmed by the Owner.
    #[track_caller]
    pub fn settled(&mut self, answer: CallAnswer) -> Receipt {
        self.settled_by(OWNER, answer)
    }

    #[track_caller]
    pub(crate) fn settled_by<'a>(
        &mut self,
        who: impl Into<Option<&'a Device>>,
        answer: CallAnswer,
    ) -> Receipt {
        let CallAnswer::Held { held, receipt } = answer else {
            return done(answer).1;
        };
        done(self.answer(who, held, Reply::ApproveOnce));
        self.tick_ok()
            .receipts
            .into_iter()
            .find(|r| r.call == receipt.call)
            .expect("the approved call resumed")
    }

    pub fn asks<'a>(&mut self, who: impl Into<Option<&'a Device>>) -> Vec<OpenAskSeen> {
        self.read(who, OPEN_ASKS, &())
    }

    #[track_caller]
    pub fn pending(&self, held: HeldId) -> HeldAct {
        read_held(&self.rows(), &held).expect("held act").0
    }

    #[track_caller]
    pub fn ask_of(&self, held: HeldId) -> AskRow {
        self.ask_row(self.pending(held).ask)
    }

    #[track_caller]
    pub fn ask_row(&self, ask: AskId) -> AskRow {
        core_checkin::read_ask(&self.rows(), ask)
            .expect("ask row")
            .0
    }

    #[track_caller]
    pub fn assert_ladder(
        &self,
        waits: HeldId,
        expected: &[(core_checkin::RungKind, Vec<PersonId>)],
    ) -> AskRow {
        let ask = self.ask_of(waits);
        let rungs: Vec<_> = ask
            .rungs
            .iter()
            .map(|r| (r.kind, r.people.clone()))
            .collect();
        assert_eq!(rungs, expected);
        ask
    }

    fn answer_args(&self, ask: AskId, reply: Reply, effect: Id) -> AnswerArgs {
        let proof = match self.start {
            Rooting::Rooted => ProofKind::HolderKey,
            _ => ProofKind::ConfirmByHand,
        };
        AnswerArgs {
            ask,
            reply,
            proof,
            effect,
        }
    }

    pub fn answer<'a>(
        &mut self,
        who: impl Into<Option<&'a Device>>,
        held: HeldId,
        reply: Reply,
    ) -> CallAnswer {
        let act = self.pending(held);
        let args = self.answer_args(act.ask, reply, act.effect);
        self.call_at(who, ANSWER, &args, act.place)
    }

    /// The Owner's standing row: whether what `about` names asks first when `whom` does it.
    pub fn mode(&mut self, whom: Whom, about: Subject, mode: Mode) {
        let author = Author::PolicyHolder(self.owner);
        let row = mode_row(about, Reach::Vault, whom, mode, author);
        self.owner(WRITE_MODE_ROW, &ModeChange::Put(row));
    }

    /// Every reversible work of this person waits for an ask, or none does.
    pub fn asks_first(&mut self, person: PersonId, asks: bool) {
        let mode = if asks {
            Mode::AlwaysAsk
        } else {
            Mode::NeverAsk
        };
        self.owner(WRITE_MODE_ROW, &work_policy(self.owner, person, mode));
    }

    /// A person let in by a link, with a device, and a Grant of the Owner's with these powers when there are any.
    pub fn let_in(&mut self, label: &str, powers: &[Name]) -> Device {
        self.let_in_as(label, PersonKind::Human, powers)
    }

    /// A person let in the same way who also holds the member role.
    pub fn let_in_member(&mut self, label: &str, powers: &[Name]) -> Device {
        let device = self.let_in(label, powers);
        self.give_role(device.holder(), core_decls::grant::roles::MEMBER);
        device
    }

    /// An agent let in with these powers and NOT named on any machine, in a vault whose agents act only where a
    /// machine is named for them ([`Lab::agents_act_only_where_named`]), so its writes propose.
    pub fn let_in_unnamed_agent(&mut self, label: &str, powers: &[Name]) -> Device {
        if self.start != Rooting::Unrooted {
            self.agents_act_only_where_named();
        }
        self.let_in_as(label, PersonKind::Agent, powers)
    }

    /// The vault's agents act only on a machine named for them (GR-8 as it stood before the default
    /// `any_admitted_machine`): the Owner sets `machine.agent_reach_default` to `named_only`, and pairs a second
    /// machine of his while this one is the only machine in the vault (one machine counts as named for every agent).
    pub fn agents_act_only_where_named(&mut self) {
        let named_only = core_machine::AgentReachDefault::NamedOnly;
        if core_machine::agent_reach_default(&self.gate.folded.setting) != named_only {
            let word = Value::Text(named_only.setting().into());
            self.set(core_machine::KEY_AGENT_REACH_DEFAULT, word);
        }
        if self.gate.folded.machine.is_only_machine_in(&self.machine()) {
            drop(self.pair());
        }
    }

    /// The same for an agent, named on this machine when the vault has a root.
    pub fn let_in_agent(&mut self, label: &str, powers: &[Name]) -> Device {
        let m = self.machine();
        self.let_in_agent_on(label, powers, m)
    }

    /// An agent let in with these powers and named on `machine` when the vault has a root.
    pub fn let_in_agent_on(&mut self, label: &str, powers: &[Name], machine: MachineId) -> Device {
        let device = self.let_in_as(label, PersonKind::Agent, powers);
        if self.start != Rooting::Unrooted {
            let named = AgentNamed {
                agent: device.person,
                machine,
                moved_from: None,
            };
            self.owner(NAME_AGENT, &named);
        }
        device
    }

    fn let_in_as(&mut self, label: &str, kind: PersonKind, powers: &[Name]) -> Device {
        let (invited, secret) = self.invite(label, kind);
        let device = self.join(label, &invited, secret);
        if !powers.is_empty() {
            self.give(device.holder(), powers);
        }
        device
    }

    pub fn invite(&mut self, label: &str, kind: PersonKind) -> (Invited, [u8; 32]) {
        let args = invitation(label, kind, true, 86_400_000);
        from_link(self.read(OWNER, INVITE, &args))
    }

    /// The inviter accepts on behalf of a person without a device.
    #[track_caller]
    pub fn bring(&mut self, who: &Device, kind: PersonKind, label: &str) -> PersonId {
        let args = invitation(label, kind, false, 86_400_000);
        let invited: Invited = self.read(who, INVITE, &args);
        let invitation = invited.invitation;
        done(self.call(who, ACCEPT, &InvitationArgs { invitation }));
        invited.person
    }

    pub(crate) fn put_out(&mut self, person: PersonId) {
        let how = core_people::acts::PutOutHow::Remove;
        self.owner(PUT_OUT, &PutOutArgs { person, how });
    }

    pub(crate) fn let_back_in_as_member(&mut self, person: PersonId) {
        let role = core_decls::grant::roles::MEMBER;
        self.owner(LET_BACK_IN, &LetBackInArgs { person, role });
    }

    /// The Owner's Grant of these powers over the whole vault.
    pub fn give(&mut self, holder: Holder, powers: &[Name]) -> GrantId {
        let give = grant_of(holder, powers);
        let receipt = self.owner(GIVE, &give);
        granted(&receipt)
    }

    pub fn take_back(&mut self, grant: GrantId) {
        self.owner(TAKE_BACK, &TakeBack { grant });
    }

    /// The Owner's Grant that names the key of `verb` for this person.
    pub fn open_to(&mut self, who: &Device, verb: &Name) -> GrantId {
        self.give(who.holder(), &[opening_of(verb).1])
    }

    pub fn set(&mut self, key: Name, value: Value) {
        let slot = SlotValue {
            key,
            place: SettingPlace::Vault,
            value,
        };
        self.owner(Name::new("setting.set"), &slot);
    }

    /// The Owner opens or closes `verb`'s declared act power on `role` via `grant.set_power`.
    pub fn set_role_power(&mut self, verb: &Name, role: Name, place: Place, give: bool) {
        use core_gate::core_body::part_b::act_switch::{
            DesiredPower, SET_POWER, SetPowerArgs, SwitchTarget, WHO_MAY, WhoMayAnswer, WhoMayArgs,
        };
        let reach = if place == vault_place() {
            Reach::Vault
        } else {
            Reach::At(place)
        };
        let who: WhoMayAnswer = self.read_at(
            OWNER,
            WHO_MAY,
            &WhoMayArgs {
                verb: Some(verb.clone()),
            },
            place,
        );
        let observed = who
            .acts
            .iter()
            .find(|a| a.verb == *verb)
            .and_then(|a| a.roles.iter().find(|r| r.role == role))
            .map(|r| vec![r.switch.source_ref.clone()])
            .unwrap_or_default();
        let args = SetPowerArgs {
            verb: verb.clone(),
            target: SwitchTarget::Role(role),
            reach,
            desired: if give {
                DesiredPower::On
            } else {
                DesiredPower::Off
            },
            observed,
        };
        done(self.call_at(OWNER, SET_POWER, &args, place));
    }

    pub fn deny_ask(&mut self, ask: AskId) {
        let opening = self
            .openings_asked(OWNER)
            .into_iter()
            .find(|p| p.ask == ask);
        let answer = match opening {
            Some(preview) => self.choose(OWNER, &preview, Reply::Deny),
            None => {
                let row = self.ask_row(ask);
                let args = self.answer_args(ask, Reply::Deny, row.act.effect);
                self.call_at(OWNER, ANSWER, &args, row.act.place)
            }
        };
        done(answer);
        self.tick();
    }

    pub fn give_role(&mut self, holder: Holder, role: Name) -> GrantId {
        let mut g = grant_of(holder, &[]);
        g.role = Some(role);
        granted(&self.owner(GIVE, &g))
    }

    /// Assert that `answer` is `CallAnswer::Held` for `verb`'s missing act power, then deny and clear cooldown.
    #[track_caller]
    pub fn assert_held_for_power(&mut self, answer: CallAnswer, verb: &Name) {
        let (h, _) = held(answer);
        let ask = self.ask_of(h);
        let power = opening_of(verb).1;
        assert_eq!(ask.missing_power(), Some(&power), "{verb}");
        self.deny_ask(ask.id);
        self.clock += 86_400_001;
    }

    /// An ordinary core write waits for its declared power; deny it without advancing the clock.
    #[track_caller]
    pub fn assert_asks_an_owner(&mut self, answer: CallAnswer, verb: &Name) {
        let (h, _) = held(answer);
        let ask = self.ask_of(h);
        let all = core_gate::core_body::all();
        let entry = all.iter().find(|v| v.decl.name == *verb).unwrap();
        assert_eq!(ask.missing_power(), Some(&entry.decl.power), "{verb}");
        self.deny_ask(ask.id);
    }

    #[track_caller]
    pub fn assert_needs_power<T: Serialize>(&mut self, who: &Device, verb: Name, args: &T) {
        let answer = self.call(who, verb.clone(), args);
        self.assert_held_for_power(answer, &verb);
    }

    /// The Owner opens `verb` to everyone in `roles::MEMBER` via `grant.set_power`.
    pub fn open_to_all(&mut self, verb: &Name, open: bool) {
        self.set_role_power(verb, core_decls::grant::roles::MEMBER, vault_place(), open);
    }

    pub fn make_owner(&mut self, who: &Device) {
        self.owner(MAKE_OWNER, &who.holder());
    }

    /// The Owner's own first Grant.
    pub fn owner_grant(&self) -> GrantId {
        self.owner_grant_of(Holder::person(self.owner))
    }

    pub fn owner_grant_of(&self, who: Holder) -> GrantId {
        let standing = self.gate.folded.grant.standing_of(&who);
        standing.into_iter().find(|g| is_owner_grant(g)).unwrap().id
    }

    fn request_install(&mut self, declaration: &Declaration) -> CallAnswer {
        let frame = ActInput {
            args: declaration.encode(),
            ..ActInput::default()
        }
        .encode();
        let req = self.request(core_pack::verbs::INSTALL, frame, vault_place());
        self.tell(OWNER, &req)
    }

    pub fn install(&mut self, declaration: &Declaration) {
        let answer = self.request_install(declaration);
        self.settled(answer);
        self.tick_ok();
    }

    /// Leaves any `pack.rebuild_verb_table` marker for the caller's tick.
    pub fn install_without_tick(&mut self, declaration: &Declaration) {
        done(self.request_install(declaration));
    }

    /// Installs `declaration` into this machine's catalogue proved by a pre-row-2 Owner-signed
    /// `ACT_INSTALL` carrying ONLY `InstallAct { pin }` (no role presets), then reopens so the
    /// pack's verbs and local presets stand in force while the log carries no presets for it.
    pub fn install_legacy(mut self, declaration: &Declaration) -> Lab {
        let (_, batch) =
            core_pack::install_given(&self.rows(), declaration, false, vault_place()).unwrap();
        let install_id = self.owner_signs(
            core_pack::ACT_INSTALL,
            &core_pack::InstallAct {
                pin: declaration.pin(),
            },
        );
        let folder = self.store_folder();
        let (_, file_key) = self.gate.keystore.file_key_for_folder(&folder).unwrap();
        let t = self.next();
        let stamp = core_rows::store::Stamp {
            who: self.owner.0,
            when: t.recording,
            basis: install_id.0,
            machine: self.gate.machine,
        };
        self.gate.keystore.save().unwrap();
        drop(self.gate);
        {
            let (_store, mut writer) =
                core_store::Store::open(&folder, Arc::new(file_key), core_gate::open::FORMAT_STAMP)
                    .unwrap();
            writer
                .apply(core_rows::store::Change::from_batch(batch, &stamp))
                .unwrap();
        }
        self.gate = open_in(&self.dir, self.start, &self.packs, &[], (self.ports)(), t);
        self
    }

    /// An act signed by a device outside every verb, on these parents and its own last act (`None`: on what the
    /// vault holds now).
    pub fn sign(
        &mut self,
        who: &Device,
        kind: Name,
        payload: Vec<u8>,
        parents: Option<Vec<ActId>>,
    ) -> SignedAct {
        let rows = self.rows();
        let own_last = log::signer_seq(&rows, &who.public());
        let mut parents = match parents {
            Some(known) => known.into_iter().chain(own_last.map(|s| s.act)).collect(),
            None => log::heads(&rows),
        };
        parents.sort();
        parents.dedup();
        let body = ActBody {
            vault: self.gate.folded.vault.vault(),
            kind,
            payload,
            signer: who.public(),
            seq: own_last.map_or(1, |s| s.last + 1),
            parents,
            at: self.next().authority,
            actor: None,
        };
        SignedAct::sign(body, &who.keys, &who.key).unwrap()
    }

    /// The act as another machine hands it over, and what the fold said of it.
    pub fn receive(&mut self, act: SignedAct) -> Verdict {
        let (act_id, t) = (act.id(), self.next());
        let from = MachineId(id("another machine"));
        self.gate
            .receive(from, vec![encode_unit(&Unit::Act(act))], t);
        log::verdict(&self.rows(), &act_id).unwrap()
    }

    pub fn pair_shallow(&mut self, reach: Reach, ports: Ports) -> Gate {
        let peer = joining_in_memory(self.next(), &self.packs, ports);
        self.pair_gate(peer, reach, DeviceClass::Phone)
    }

    /// Pairing does not exchange rows.
    pub fn pair(&mut self) -> Gate {
        let peer = joining(self.next());
        self.pair_gate(peer, Reach::Vault, DeviceClass::Phone)
    }

    pub fn pair_in_full(&mut self) -> Gate {
        self.pair_in_full_with_packs(&[])
    }

    pub(crate) fn joined_peer(&mut self) -> Gate {
        let mut peer = self.pair_in_full();
        self.exchange(&mut peer);
        peer
    }

    /// Delivers this machine's outgoing units to `peer` with every `Unit::Catalogue` stripped
    /// (authority log and core rows arrive, BEFORE any pack catalogue row arrives).
    pub fn sync_without_catalogues(&mut self, peer: &mut Gate) {
        let t = self.next();
        let peer_id = MachineId(peer.machine());
        let units: Vec<Vec<u8>> = self
            .gate
            .units_for(peer_id, t)
            .into_iter()
            .filter(|bytes| !matches!(core_replica::decode(bytes), Ok(Unit::Catalogue(_))))
            .collect();
        let t = self.next();
        peer.receive(self.machine(), units, t);
        assert!(
            peer.store
                .snapshot()
                .scan(&core_pack::TABLE_CATALOGUE, b"")
                .is_empty(),
            "peer must hold no pack.catalogue rows before catalogues arrive"
        );
    }

    pub fn pair_in_full_with_packs(&mut self, packs: &[Pack]) -> Gate {
        let peer = joining_in_memory(self.next(), packs, Ports::default());
        self.full_copy(peer)
    }

    pub fn pair_in_full_with_ports(&mut self, ports: Ports) -> Gate {
        let peer = joining_in_memory(self.next(), &self.packs, ports);
        self.full_copy(peer)
    }

    pub fn pair_in_full_in_folder(&mut self, dir: &TempDir, packs: &[Pack]) -> Gate {
        let peer = reopen_peer_in_folder(dir, packs, self.next());
        self.full_copy(peer)
    }

    fn full_copy(&mut self, peer: Gate) -> Gate {
        let peer = self.pair_gate(peer, Reach::Vault, DeviceClass::Phone);
        self.set_residence(&peer, ResidenceLevel::FullCopy);
        peer
    }

    fn set_residence(&mut self, peer: &Gate, level: ResidenceLevel) {
        let machine = MachineId(peer.machine());
        self.owner(SET_RESIDENCE, &ResidenceArgs { machine, level });
    }

    fn pair_gate(&mut self, mut peer: Gate, reach: Reach, class: DeviceClass) -> Gate {
        let link = ShowLinkArgs {
            reach,
            answer: Some(LinkAnswer {
                owner: self.owner,
                class: MachineClass::Yours,
            }),
            temporary: None,
        };
        let pin: ChallengeBoundPin = self.read(OWNER, SHOW_LINK, &link);
        let t = self.next();
        let reply = peer.answer_pairing_as(&pin, class, t).unwrap();
        self.owner(REDEEM, &reply);
        peer
    }

    /// Calls `verb` on a paired peer `Gate` as `who` (or the Owner when `None`), signing acts if asked.
    pub fn call_on_peer_at<'a, T: Serialize>(
        &mut self,
        peer: &mut Gate,
        who: impl Into<Option<&'a Device>>,
        verb: Name,
        args: &T,
        place: Place,
    ) -> CallAnswer {
        let who = who.into();
        let t = self.next();
        let call = CallId::of(&[
            b"peer-call",
            &self.clock.to_le_bytes(),
            verb.as_str().as_bytes(),
        ]);
        let input = frame_on(peer, &verb, encode(args), place);
        let mut req = CallReq {
            call,
            verb,
            input,
            place,
            for_whom: None,
            presented: Presented::OneMachine,
        };
        if let Some(device) = who {
            return signed_call(peer, req, t, &device.keys, &device.key);
        }
        match self.start {
            Rooting::Rooted => {
                let key = self.gate.signing_key.unwrap();
                signed_call(peer, req, t, &self.gate.keystore, &key)
            }
            Rooting::Unrooted => peer.call(req, t),
            Rooting::Hosted => {
                let challenge = peer.challenge_for(call, t);
                req.presented = peer
                    .vouch_for_sign_in(&challenge, self.owner, account())
                    .unwrap();
                peer.call(req, t)
            }
        }
    }

    /// A second machine of the Owner's in its own folder, paired with a full copy and carrying
    /// `self.packs`, so it can be closed and reopened with another build (`reopen_with`).
    pub fn pair_in_folder(&mut self) -> Lab {
        self.pair_in_folder_with_reach(Reach::Vault, ResidenceLevel::FullCopy)
    }

    /// A second machine of the Owner's in its own folder, paired with `reach` and `level` and
    /// carrying `self.packs`, so it can be compacted, unpacked, closed and reopened.
    pub fn pair_in_folder_with_reach(&mut self, reach: Reach, level: ResidenceLevel) -> Lab {
        let dir = tempfile::tempdir().unwrap();
        let args = compiled(in_folder(&dir, self.next()), &self.packs, &[]);
        let peer = args
            .ports((self.ports)())
            .start(Start::Joining)
            .open()
            .unwrap();
        let mut peer = self.pair_gate(peer, reach, DeviceClass::Computer);
        self.set_residence(&peer, level);
        self.exchange(&mut peer);
        Lab {
            gate: peer,
            owner: self.owner,
            clock: self.clock,
            start: Rooting::Unrooted,
            packs: self.packs.clone(),
            ports: self.ports.clone(),
            dir,
        }
    }

    /// The Owner's archive of this vault, brought into the empty copy of a new machine.
    pub fn restored(&mut self) -> Gate {
        let files = self.read(OWNER, EXPORT, &());
        self.bring_into_empty(files, Ports::default()).unwrap()
    }

    /// Bring an export into a new machine with its own host ports.
    pub fn bring_into_empty(
        &mut self,
        files: std::collections::BTreeMap<String, Vec<u8>>,
        ports: Ports,
    ) -> Result<Gate, Refusal> {
        let (call, t) = (CallId::of(&[b"bring the archive in"]), self.next());
        let mut copy = OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), t)
            .ports(ports)
            .start(Start::Joining)
            .open()?;
        let (keys, key) = (&self.gate.keystore, self.gate.signing_key.unwrap());
        let proof = key_proof(keys, &key, &copy, call, t);
        copy.bring_in_archive(files, call, &proof, t)?;
        Ok(copy)
    }
}

/// The empty copy of another machine, which joins a vault later.
fn joining(t: Times) -> Gate {
    joining_in_memory(t, &[], Ports::default())
}

fn joining_in_memory(t: Times, packs: &[Pack], ports: Ports) -> Gate {
    let args = OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), t);
    compiled(args, packs, &[])
        .ports(ports)
        .start(Start::Joining)
        .open()
        .unwrap()
}

pub fn reopen_peer_in_folder(dir: &TempDir, packs: &[Pack], t: Times) -> Gate {
    compiled(in_folder(dir, t), packs, &[])
        .start(Start::Joining)
        .open()
        .unwrap()
}

/// [`Lab::frame`] on any machine's Gate.
pub fn frame_on(gate: &Gate, verb: &Name, args: Vec<u8>, place: Place) -> Vec<u8> {
    let declared = gate.tables.verbs.get(verb);
    let from_input = declared.is_some_and(|v| v.decl.place == PlaceFrom::Input);
    let place = from_input.then_some(place);
    ActInput {
        args,
        place,
        ..ActInput::default()
    }
    .encode()
}

pub fn invitation(label: &str, kind: PersonKind, by_link: bool, lasts: u64) -> InviteArgs {
    InviteArgs {
        kind,
        label: label.into(),
        lasts,
        by_link,
        asks_account: false,
    }
}

pub fn from_link(handed: HandedValue) -> (Invited, [u8; 32]) {
    let secret = handed
        .value
        .as_slice()
        .try_into()
        .expect("32-byte link secret");
    (decode(&handed.answer), secret)
}

/// The form of a Grant of these powers over the whole vault.
pub fn grant_of(holder: Holder, powers: &[Name]) -> Give {
    let powers = powers.iter().cloned().collect();
    Give::new(holder, None, powers, Reach::Vault, GrantKind::Ordinary)
}

/// The Grant an applied `grant.give` made, by its receipt.
pub fn granted(receipt: &Receipt) -> GrantId {
    match receipt.acts.first() {
        Some(act) => GrantId::of(&[&act.0.to_stored()]),
        None => GrantId::of(&[&receipt.call.0.to_stored()]),
    }
}

// ---- the probe pack ----

pub const PROBE: Name = Name::new("probe");
/// Calls the verb it is handed, as the pack, and answers what came back ([`relayed`], [`Inner`]).
pub const RELAY: Name = Name::new("probe.relay");

/// What a call through [`RELAY`] was handed back.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Inner {
    Done(Vec<u8>),
    Refused(Name),
    Other,
}

pub fn probe() -> Pack {
    relaying(PROBE, &[RELAY])
}

/// A pack named `name` whose every verb does what [`RELAY`] does, each under a power of its own.
pub fn relaying(name: Name, verbs: &[Name]) -> Pack {
    let form = Name::parse(&format!("{name}.form")).unwrap();
    let mut d = Declaration::new(name, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.verbs = verbs
        .iter()
        .map(|verb| VerbDecl::read(verb.clone(), form.clone(), form.clone()))
        .collect();
    pack_with_select_power(
        d,
        |run| {
            let (verb, frame): (String, Vec<u8>) = run.args();
            let inner = match run.core.call_verb(&Name::parse(&verb).unwrap(), &frame) {
                InnerCall::Done(output) => Inner::Done(output),
                InnerCall::Refused(refusal) => Inner::Refused(refusal.word),
                _ => Inner::Other,
            };
            Ok(says(&inner))
        },
        |_, _, _, _, _| Ok(core_pack_api::PowerRequirement::act_power()),
    )
}

impl Lab {
    /// `verb` called by the probe pack for this person: what the pack was handed back. The person holds [`RELAY`],
    /// the pack ([`core_decls::grant::pack_holder`] of [`PROBE`]) and the person the verb's own power.
    pub fn through_a_pack<'a, T: Serialize>(
        &mut self,
        who: impl Into<Option<&'a Device>>,
        verb: Name,
        args: &T,
    ) -> Inner {
        let frame = self.frame(&verb, encode(args), vault_place());
        self.read(who, RELAY, &(verb.as_str().to_string(), frame))
    }
}
