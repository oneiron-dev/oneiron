//! One vault in a temporary folder, driven as a host drives it: `open`, `call` and `tick` of the Gate and nothing
//! below them. Its build is the core and the notes pack. A second vault with the same bytes is a copy of the two
//! folders (the Store's and the keystore's), opened again.

use core_gate::core_body::part_b::checkin as checkin_verbs;
use core_gate::core_body::part_a::project::{self as project_verbs, CardProposal, StartInput, Started};
use core_gate::core_body::part_b::grant as grant_verbs;
use core_gate::core_body::part_b::line as line_verbs;
use core_gate::core_body::part_b::machine as machine_verbs;
use core_gate::core_body::part_b::people::{self as people_verbs, EnrolKeyArgs, InvitationArgs, InviteArgs, Invited};
use core_gate::open::{FreshSource, OpenArgs, Start, StoreAt};
use core_gate::tick::{TickBudget, TickReport};
use core_gate::{CallAnswer, CallId, CallReq, Gate, Receipt, Times};
use core_grant::fold::Give;
use core_grant::{GrantKind, Reach};
use core_line::{LineId, LineSpec, Unit, UnitClass};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::{ActInput, CompiledBody, PlaceFrom, VerbDecl};
use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
use core_people::{PersonId, PersonKind, Presented};
use core_project::moves::{Card, CardState, NewCard, birth_of, root_id};
use core_project::{CardId, ProjectId, SignedRevision, Slice};
use core_secret::{KeyHandle, Keystore};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

const BENCH: Purpose = Purpose::new("proofs.gate.twin_vaults");

/// Milliseconds between two acts that every twin makes. A hidden act takes a moment of its own between two of
/// them, so the acts after it keep their moments.
const STEP_MS: u64 = 1_000;
/// The cadence of the notes pack's digest job.
const DAY_MS: u64 = 86_400_000;

/// An id of the bench: a world, a project, a key no row ever had.
pub fn id(name: &str) -> Id {
    Id::of(BENCH, &[name.as_bytes()])
}

/// The two clocks at one moment.
pub fn at(ms: u64) -> Times {
    Times { recording: Moment(ms), authority: Moment(ms) }
}

/// The place of the vault's own rows, where the core's people, Grant, pack and check-in verbs are called.
pub fn vault_place() -> Place {
    core_vault::log::log_place()
}

pub fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("a form of the bench encodes")
}

pub fn decode<T: DeserializeOwned>(bytes: &[u8]) -> T {
    postcard::from_bytes(bytes).unwrap_or_else(|e| panic!("the output reads as its form: {e}"))
}

/// The output and the receipt of an act that was applied.
pub fn done(answer: CallAnswer) -> (Vec<u8>, Receipt) {
    match answer {
        CallAnswer::Done { output, receipt } => (output, receipt),
        other => panic!("the act was not applied: {other:?}"),
    }
}

pub fn done_as<T: DeserializeOwned>(answer: CallAnswer) -> T {
    decode(&done(answer).0)
}

/// Every verb this build declares, by name, with the pack that declares it: the core's own declaration and the
/// notes pack's. Nothing here is a list kept by hand.
pub fn declared_verbs() -> BTreeMap<Name, (Name, VerbDecl)> {
    let core = core_gate::tables::core_decl().unwrap_or_else(|r| panic!("the core's own declaration: {r}"));
    let notes = proofs_test_client::declaration();
    let of = |owner: &Name, verbs: Vec<VerbDecl>| verbs.into_iter().map(|v| (v.name.clone(), (owner.clone(), v))).collect::<Vec<_>>();
    of(&core_pack::CORE, core.verbs).into_iter().chain(of(&proofs_test_client::PACK, notes.verbs)).collect()
}

/// The numbers a vault draws at `open`, the same in every copy and every run (the bench hands randomness in, as a
/// host does).
struct SameDraws;

impl FreshSource for SameDraws {
    fn draw(&self, usage: &[u8]) -> [u8; 32] {
        *Id::of(BENCH, &[b"drawn at open", usage]).as_bytes()
    }
}

/// Who calls. The Owner's key is in the vault's own keystore (start A); everyone else signs with a key of a
/// device outside the vault.
#[derive(Clone, Copy, Debug)]
pub enum Who {
    Owner,
    Device(KeyHandle),
}

/// One vault on one machine.
pub struct Vault {
    dir: tempfile::TempDir,
    gate: Option<Gate>,
    verbs: BTreeMap<Name, (Name, VerbDecl)>,
    /// The moment of the last act that every twin made.
    now: u64,
    /// The acts made since then that only this vault got.
    since: u64,
    shared_calls: u64,
    own_calls: u64,
}

impl Vault {
    /// A new vault of start A with the notes pack installed and active.
    pub fn make() -> Vault {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let gate = open_in(dir.path(), at(1_000));
        let mut vault = Vault { dir, gate: Some(gate), verbs: declared_verbs(), now: 1_000, since: 0, shared_calls: 0, own_calls: 0 };
        let no_device = Keystore::in_memory();
        done(vault.act(&no_device, Who::Owner, &core_pack::verbs::INSTALL, proofs_test_client::declaration().encode(), vault_place()));
        // A pack that carries code lands as a candidate; the Owner lifts its hold.
        done(vault.act(&no_device, Who::Owner, &core_pack::verbs::LIFT_HOLD, encode(&proofs_test_client::PACK), vault_place()));
        // The bench's own small pack, for a Setting at a row.
        done(vault.act(&no_device, Who::Owner, &core_pack::verbs::INSTALL, crate::plots::declaration().encode(), vault_place()));
        done(vault.act(&no_device, Who::Owner, &core_pack::verbs::LIFT_HOLD, encode(&crate::plots::PACK), vault_place()));
        vault
    }

    /// A second vault with the same bytes: this one is closed, its two folders are copied, both are opened again.
    pub fn copy(&mut self) -> Vault {
        drop(self.gate.take());
        let dir = tempfile::tempdir().expect("a temporary folder");
        copy_folder(self.dir.path(), dir.path());
        self.gate = Some(open_in(self.dir.path(), at(self.now)));
        let gate = open_in(dir.path(), at(self.now));
        Vault { dir, gate: Some(gate), verbs: self.verbs.clone(), now: self.now, since: self.since, shared_calls: self.shared_calls, own_calls: self.own_calls }
    }

    pub fn gate(&self) -> &Gate {
        self.gate.as_ref().expect("the vault is open")
    }

    /// One act that every twin makes, at the next shared moment.
    pub fn act(&mut self, devices: &Keystore, who: Who, verb: &Name, args: Vec<u8>, place: Place) -> CallAnswer {
        self.now += STEP_MS;
        self.since = 0;
        self.shared_calls += 1;
        let call = CallId::of(&[b"twin vaults: an act of every twin", &self.shared_calls.to_le_bytes()]);
        self.call(devices, who, call, verb, args, place, at(self.now))
    }

    /// One act that only this vault gets, at a moment of its own between two shared ones.
    pub fn act_of_its_own(&mut self, devices: &Keystore, who: Who, verb: &Name, args: Vec<u8>, place: Place) -> CallAnswer {
        self.since += 1;
        assert!(self.since < STEP_MS, "more hidden acts between two shared acts than moments between them");
        self.own_calls += 1;
        let call = CallId::of(&[b"twin vaults: an act of this vault only", &self.own_calls.to_le_bytes()]);
        self.call(devices, who, call, verb, args, place, at(self.now + self.since))
    }

    #[allow(clippy::too_many_arguments)]
    fn call(&mut self, devices: &Keystore, who: Who, call: CallId, verb: &Name, args: Vec<u8>, place: Place, t: Times) -> CallAnswer {
        // The place goes into the frame only for a verb whose declaration reads it from the input.
        let from_input = self.verbs.get(verb).is_some_and(|(_, decl)| decl.place == PlaceFrom::Input);
        let input = ActInput { place: from_input.then_some(place), args, ..ActInput::default() }.encode();
        let gate = self.gate.as_mut().expect("the vault is open");
        let presented = match who {
            Who::Owner => gate.present_signing_key(call, t).expect("start A keeps the Owner's key on this machine"),
            Who::Device(key) => Presented::Key {
                key: devices.public(&key).expect("a key of the device"),
                signature: devices
                    .sign(&key, core_people::proof::PURPOSE_CALLER_PROOF, &gate.challenge_for(call, t).message())
                    .expect("the device's key signs"),
            },
        };
        gate.call(CallReq { call, verb: verb.clone(), input, presented, for_whom: None, place }, t)
    }

    /// One tick at the next shared moment.
    pub fn tick(&mut self) -> TickReport {
        self.now += STEP_MS;
        self.since = 0;
        let t = at(self.now);
        self.gate.as_mut().expect("the vault is open").tick(t, TickBudget::default())
    }

    /// A person let in by the Owner, with a key on a device of their own and no Grant yet.
    pub fn let_in(&mut self, devices: &mut Keystore, label: &str) -> (PersonId, KeyHandle) {
        let invite = InviteArgs { kind: PersonKind::Human, label: label.into(), lasts: 86_400_000, by_link: false, asks_account: false };
        let invited: Invited = done_as(self.act(devices, Who::Owner, &people_verbs::INVITE, encode(&invite), vault_place()));
        done(self.act(devices, Who::Owner, &people_verbs::ACCEPT, encode(&InvitationArgs { invitation: invited.invitation }), vault_place()));
        (invited.person, self.enrol_device(devices, invited.person))
    }

    /// A key on a device of `person`'s own, outside the vault, enrolled by the Owner with the device's proof that
    /// it holds the key.
    pub fn enrol_device(&mut self, devices: &mut Keystore, person: PersonId) -> KeyHandle {
        let key = devices.generate();
        let public = devices.public(&key).expect("the device keeps the key it made");
        let vault = self.gate().open_report().expect("the vault reports how it stands").vault;
        let possession = devices
            .sign(&key, PURPOSE_KEY_POSSESSION, &possession_message(vault, person, public, KeyClass::Device))
            .expect("the device's key signs");
        let enrol = EnrolKeyArgs { person, key: public, class: KeyClass::Device, possession: Some(possession) };
        // Card T10: a change of keys is a guarded act; the Owner's own is held for his one confirm on his own proof.
        let answer = self.act(devices, Who::Owner, &people_verbs::ENROL_KEY, encode(&enrol), vault_place());
        let CallAnswer::Held { .. } = answer else { panic!("an Owner's change of keys is held for his own confirm: {answer:?}") };
        let asks: Vec<checkin_verbs::OpenAskSeen> = done_as(self.act(devices, Who::Owner, &checkin_verbs::OPEN_ASKS, encode(&()), vault_place()));
        let [ask] = asks.as_slice() else { panic!("one open ask, the enrolment's: {asks:?}") };
        let confirm = checkin_verbs::AnswerArgs { ask: ask.ask, reply: core_checkin::Reply::ApproveOnce, proof: core_checkin::ProofKind::ConfirmByHand, effect: ask.effect };
        done(self.act(devices, Who::Owner, &checkin_verbs::ANSWER, encode(&confirm), vault_place()));
        let resumed = self.tick();
        assert!(resumed.receipts.iter().any(|r| r.verb == people_verbs::ENROL_KEY), "the tick resumed the enrolment: {:?}", resumed.refused);
        key
    }

    /// A line of credit the Owner opens at `place`, counted by this machine (the home). One act opens one line.
    pub fn open_line(&mut self, payer: PersonId, place: Place) -> LineId {
        done_as(self.act(&Keystore::in_memory(), Who::Owner, &line_verbs::OPEN, encode(&line_spec(payer, place)), vault_place()))
    }

    /// A project the Owner starts in the root project, in `world`: the card, then its birth revision signed with
    /// `key`, a key of a device of the Owner's own (a rooted vault takes no unsigned birth).
    pub fn start_project(&mut self, devices: &Keystore, key: &KeyHandle, owner: PersonId, name: &str, world: Id) -> ProjectId {
        let new = NewCard { name: name.into(), goal: None, lead: None, board: vec![owner], members: Vec::new(), parents: vec![root_id(owner)], world, slice: Slice::default() };
        let proposal = CardProposal { card: new.clone(), shown_to: owner };
        let card: CardId = done_as(self.act(devices, Who::Owner, &project_verbs::PROPOSE, encode(&proposal), vault_place()));
        // The birth is made from the card alone; the card's moment is the moment of the act that proposed it.
        let card = Card { card, shown_to: owner, proposer: owner, proposed: new, at: Moment(self.now), state: CardState::Open };
        let signed = SignedRevision::sign(birth_of(&card), owner, devices, key).expect("the Owner's device signs the birth");
        let started: Started = done_as(self.act(devices, Who::Owner, &project_verbs::START, encode(&StartInput { card: card.card, signed: Some(signed) }), vault_place()));
        started.project
    }

    /// A Grant of the Owner's to one person: these powers, at this reach.
    pub fn give(&mut self, person: PersonId, powers: BTreeSet<Name>, reach: Reach) -> Receipt {
        self.give_to(Holder::person(person), powers, reach)
    }

    fn give_to(&mut self, holder: Holder, powers: BTreeSet<Name>, reach: Reach) -> Receipt {
        let give = Give { holder, role: None, powers, reach, kind: GrantKind::Ordinary, line_maxima: BTreeMap::new(), widens: None };
        done(self.act(&Keystore::in_memory(), Who::Owner, &grant_verbs::GIVE, encode(&give), vault_place())).1
    }

    /// The Owner's mode row by which the reversible work of one holder never asks. Without it a machine's or a pack's
    /// is held for an ask; a person's own is not. `owner` is the Owner's own id, as a receipt of his names it.
    pub fn never_asks(&mut self, owner: PersonId, holder: Id) {
        let (about, whom, author) = (
            core_checkin::Subject::Class(core_checkin::classes::REVERSIBLE_WORK),
            core_checkin::Whom::Person(PersonId(holder)),
            core_checkin::Author::PolicyHolder(owner),
        );
        let row = core_checkin::ModeRow { id: core_checkin::mode_row_id(&about, &Reach::Vault, &whom, &author), about, at: Reach::Vault, whom, mode: core_checkin::Mode::NeverAsk, author };
        done(self.act(&Keystore::in_memory(), Who::Owner, &checkin_verbs::WRITE_MODE_ROW, encode(&checkin_verbs::ModeChange::Put(row)), vault_place()));
    }

    /// The Owner picks this machine as the vault's home. A line that names no issuer is counted by the home, and
    /// `line.open` reads only a home that was picked: the machine that made the vault is the home for a job wanted
    /// once (card T26), not yet for a line's issuer.
    pub fn pick_this_machine_as_home(&mut self) {
        let no_device = Keystore::in_memory();
        let seen: Vec<machine_verbs::MachineSeen> = done_as(self.act(&no_device, Who::Owner, &machine_verbs::READ, Vec::new(), vault_place()));
        let pick = machine_verbs::MachineArgs { machine: seen.first().expect("the vault's one machine").machine };
        done(self.act(&no_device, Who::Owner, &machine_verbs::PICK_HOME, encode(&pick), vault_place()));
    }

    /// One tick a day after the last shared moment: a job with a daily cadence is due again. The notes pack's job
    /// fires at the first tick after the install, as the pack under the Grant that came with the install, and asks
    /// nobody (card T13); it counts the notes written since at its next firing.
    pub fn tick_the_next_day(&mut self) -> TickReport {
        self.now += DAY_MS;
        self.tick()
    }
}

/// The form of `line.open` for a line of credit at `place`, with the home machine as its issuer.
pub fn line_spec(payer: PersonId, place: Place) -> LineSpec {
    LineSpec { payer: payer.0, unit: Unit::new(UnitClass::Credit, Name::new("proofs.credit")), place, issuer: None }
}

fn open_in(dir: &Path, t: Times) -> Gate {
    let keystore = Keystore::open(&dir.join("keys")).expect("the machine's keystore");
    let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(proofs_test_client::body());
    OpenArgs::new(StoreAt::Folder(dir.join("vault")), keystore, t)
        .compiled(vec![proofs_test_client::declaration(), crate::plots::declaration()])
        .bodies(vec![body, Arc::new(crate::plots::PlotsBody)])
        .start(Start::OwnersKey)
        .first_person("fixture-owner")
        .fresh(Arc::new(SameDraws))
        .open()
        .unwrap_or_else(|r| panic!("the vault opens: {r}"))
}

fn copy_folder(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("the copy's folder");
    for entry in std::fs::read_dir(from).expect("a folder of the vault") {
        let entry = entry.expect("an entry of the folder");
        let target = to.join(entry.file_name());
        if entry.file_type().expect("the entry's type").is_dir() {
            copy_folder(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).expect("a file of the vault is copied");
        }
    }
}
