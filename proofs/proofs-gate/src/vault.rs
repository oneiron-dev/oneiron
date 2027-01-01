//! A caller of Gate's public API. Copying a closed vault preserves its keys and initial IDs.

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
use core_pack_api::{ActInput, Declaration, PlaceFrom, VerbDecl};
use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
use core_people::{PersonId, PersonKind, Presented};
use core_project::moves::{Card, CardState, NewCard, birth_of, root_id};
use core_project::{ProjectId, SignedRevision, Slice};
use core_secret::{KeyHandle, Keystore};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Arc, LazyLock};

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

/// The core and test-client verbs keyed by name. The plots fixture only writes.
pub fn declared_verbs() -> BTreeMap<Name, (Name, VerbDecl)> {
    let core = core_gate::tables::core_decl().unwrap_or_else(|r| panic!("the core's own declaration: {r}"));
    [core, proofs_test_client::declaration()].into_iter().flat_map(|d| {
        d.verbs.into_iter().map(move |v| (v.name.clone(), (d.name.clone(), v)))
    }).collect()
}

fn packs() -> Vec<Declaration> {
    vec![proofs_test_client::declaration(), crate::plots::declaration()]
}

static PLACE_IN_INPUT: LazyLock<BTreeSet<Name>> = LazyLock::new(|| {
    declared_verbs().into_values()
        .filter_map(|(_, v)| (v.place == PlaceFrom::Input).then_some(v.name))
        .collect()
});

struct SameDraws;

impl FreshSource for SameDraws {
    fn draw(&self, usage: &[u8]) -> [u8; 32] {
        *Id::of(BENCH, &[b"drawn at open", usage]).as_bytes()
    }
}

/// The vault holds the Owner's key. A device signs with its own keystore.
#[derive(Clone, Copy, Debug)]
pub enum Who {
    Owner,
    Device(KeyHandle),
}

enum Signer<'a> {
    Owner,
    Device(&'a Keystore, KeyHandle),
}

impl Who {
    fn signer(self, devices: &Keystore) -> Signer<'_> {
        match self {
            Who::Owner => Signer::Owner,
            Who::Device(key) => Signer::Device(devices, key),
        }
    }
}

pub struct Vault {
    dir: tempfile::TempDir,
    gate: Option<Gate>,
    now: u64,
    since: u64,
    shared_calls: u64,
    own_calls: u64,
}

impl Vault {
    pub fn make() -> Vault {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let gate = open_in(dir.path(), at(1_000));
        let mut vault = Vault {
            dir, gate: Some(gate), now: 1_000, since: 0, shared_calls: 0, own_calls: 0,
        };
        for pack in packs() {
            done(vault.owner(&core_pack::verbs::INSTALL, pack.encode(), vault_place()));
            done(vault.owner(&core_pack::verbs::LIFT_HOLD, encode(&pack.name), vault_place()));
        }
        vault
    }

    /// A second vault with the same bytes: this one is closed, its two folders are copied, both are opened again.
    pub fn copy(&mut self) -> Vault {
        drop(self.gate.take());
        let dir = tempfile::tempdir().expect("a temporary folder");
        copy_folder(self.dir.path(), dir.path());
        self.gate = Some(open_in(self.dir.path(), at(self.now)));
        let gate = open_in(dir.path(), at(self.now));
        Vault {
            dir, gate: Some(gate),
            now: self.now, since: self.since, shared_calls: self.shared_calls, own_calls: self.own_calls,
        }
    }

    pub fn gate(&self) -> &Gate {
        self.gate.as_ref().expect("the vault is open")
    }

    fn advance(&mut self) -> Times {
        self.now += STEP_MS;
        self.since = 0;
        at(self.now)
    }

    pub(crate) fn owner(&mut self, verb: &Name, args: Vec<u8>, place: Place) -> CallAnswer {
        self.shared(Signer::Owner, verb, args, place)
    }

    /// Apply at the next shared moment, independently of this twin's private acts.
    pub fn act(&mut self, devices: &Keystore, who: Who, verb: &Name, args: Vec<u8>, place: Place) -> CallAnswer {
        self.shared(who.signer(devices), verb, args, place)
    }

    fn shared(&mut self, who: Signer<'_>, verb: &Name, args: Vec<u8>, place: Place) -> CallAnswer {
        let t = self.advance();
        self.shared_calls += 1;
        let call = CallId::of(&[b"twin vaults: an act of every twin", &self.shared_calls.to_le_bytes()]);
        self.call(who, call, verb, args, place, t)
    }

    /// Apply only here, between two shared acts.
    pub fn act_of_its_own(&mut self, devices: &Keystore, who: Who, verb: &Name, args: Vec<u8>, place: Place) -> CallAnswer {
        self.since += 1;
        assert!(self.since < STEP_MS, "more hidden acts between two shared acts than moments between them");
        self.own_calls += 1;
        let call = CallId::of(&[b"twin vaults: an act of this vault only", &self.own_calls.to_le_bytes()]);
        self.call(who.signer(devices), call, verb, args, place, at(self.now + self.since))
    }

    fn call(&mut self, who: Signer<'_>, call: CallId, verb: &Name, args: Vec<u8>, place: Place, t: Times) -> CallAnswer {
        let from_input = PLACE_IN_INPUT.contains(verb);
        let input = ActInput { place: from_input.then_some(place), args, ..ActInput::default() }.encode();
        let gate = self.gate.as_mut().expect("the vault is open");
        let presented = match who {
            Signer::Owner => gate.present_signing_key(call, t).expect("start A keeps the Owner's key on this machine"),
            Signer::Device(devices, key) => Presented::Key {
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
        let t = self.advance();
        self.gate.as_mut().expect("the vault is open").tick(t, TickBudget::default())
    }

    /// A person let in by the Owner, with a key on a device of their own and no Grant yet.
    pub fn let_in(&mut self, devices: &mut Keystore, label: &str) -> (PersonId, KeyHandle) {
        let invite = InviteArgs {
            kind: PersonKind::Human, label: label.into(), lasts: DAY_MS, by_link: false, asks_account: false,
        };
        let invited: Invited = done_as(self.owner(&people_verbs::INVITE, encode(&invite), vault_place()));
        done(self.owner(&people_verbs::ACCEPT, encode(&InvitationArgs { invitation: invited.invitation }), vault_place()));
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
        let answer = self.owner(&people_verbs::ENROL_KEY, encode(&enrol), vault_place());
        let CallAnswer::Held { .. } = answer else { panic!("an Owner's change of keys is held for his own confirm: {answer:?}") };
        let asks: Vec<checkin_verbs::OpenAskSeen> = done_as(self.owner(&checkin_verbs::OPEN_ASKS, encode(&()), vault_place()));
        let [ask] = asks.as_slice() else { panic!("one open ask, the enrolment's: {asks:?}") };
        let confirm = checkin_verbs::AnswerArgs { ask: ask.ask, reply: core_checkin::Reply::ApproveOnce, proof: core_checkin::ProofKind::ConfirmByHand, effect: ask.effect };
        done(self.owner(&checkin_verbs::ANSWER, encode(&confirm), vault_place()));
        let resumed = self.tick();
        assert!(resumed.receipts.iter().any(|r| r.verb == people_verbs::ENROL_KEY), "the tick resumed the enrolment: {:?}", resumed.refused);
        key
    }

    /// A line of credit the Owner opens at `place`, counted by this machine (the home). One act opens one line.
    pub fn open_line(&mut self, payer: PersonId, place: Place) -> LineId {
        done_as(self.owner(&line_verbs::OPEN, encode(&line_spec(payer, place)), vault_place()))
    }

    /// Rooted vaults require the Owner's device signature on the birth revision.
    pub fn start_project(&mut self, devices: &Keystore, key: &KeyHandle, owner: PersonId, name: &str, world: Id) -> ProjectId {
        start_project(devices, key, owner, name, world, |verb, args| {
            let output = done(self.owner(verb, args, vault_place())).0;
            Ok((output, Moment(self.now)))
        }).unwrap_or_else(|_| panic!("the Owner's device signs the birth"))
    }

    /// A Grant of the Owner's to one person: these powers, at this reach.
    pub fn give(&mut self, person: PersonId, powers: BTreeSet<Name>, reach: Reach) -> Receipt {
        let holder = Holder::person(person);
        let give = Give { holder, role: None, powers, reach, kind: GrantKind::Ordinary, line_maxima: BTreeMap::new(), widens: None };
        done(self.owner(&grant_verbs::GIVE, encode(&give), vault_place())).1
    }

    /// A standing mode row lets the fixture writer do reversible work without opening an ask.
    pub fn never_asks(&mut self, owner: PersonId, holder: Id) {
        let (about, whom, author) = (
            core_checkin::Subject::Class(core_checkin::classes::REVERSIBLE_WORK),
            core_checkin::Whom::Person(PersonId(holder)),
            core_checkin::Author::PolicyHolder(owner),
        );
        let row = core_checkin::ModeRow { id: core_checkin::mode_row_id(&about, &Reach::Vault, &whom, &author), about, at: Reach::Vault, whom, mode: core_checkin::Mode::NeverAsk, author };
        done(self.owner(&checkin_verbs::WRITE_MODE_ROW, encode(&checkin_verbs::ModeChange::Put(row)), vault_place()));
    }

    /// A line needs an explicit home even on a vault with a single machine.
    pub fn pick_this_machine_as_home(&mut self) {
        let seen: Vec<machine_verbs::MachineSeen> = done_as(self.owner(&machine_verbs::READ, Vec::new(), vault_place()));
        let pick = machine_verbs::MachineArgs { machine: seen.first().expect("the vault's one machine").machine };
        done(self.owner(&machine_verbs::PICK_HOME, encode(&pick), vault_place()));
    }

    /// Advance past the digest's daily cadence.
    pub fn tick_the_next_day(&mut self) -> TickReport {
        self.now += DAY_MS;
        self.tick()
    }
}

/// A birth must name the card at its proposal time, including for a private act.
pub(crate) fn start_project(
    devices: &Keystore, key: &KeyHandle, owner: PersonId, name: &str, world: Id,
    mut act: impl FnMut(&Name, Vec<u8>) -> Result<(Vec<u8>, Moment), String>,
) -> Result<ProjectId, String> {
    let proposed = NewCard {
        name: name.into(), goal: None, lead: None, board: vec![owner], members: Vec::new(),
        parents: vec![root_id(owner)], world, slice: Slice::default(),
    };
    let proposal = CardProposal { card: proposed, shown_to: owner };
    let (output, at) = act(&project_verbs::PROPOSE, encode(&proposal))?;
    let card = Card {
        card: decode(&output), shown_to: owner, proposer: owner, proposed: proposal.card,
        at, state: CardState::Open,
    };
    let signed = SignedRevision::sign(birth_of(&card), owner, devices, key)
        .ok_or("the Owner's device does not sign the birth")?;
    let start = StartInput { card: card.card, signed: Some(signed) };
    let (output, _) = act(&project_verbs::START, encode(&start))?;
    Ok(decode::<Started>(&output).project)
}

/// The form of `line.open` for a line of credit at `place`, with the home machine as its issuer.
pub fn line_spec(payer: PersonId, place: Place) -> LineSpec {
    LineSpec { payer: payer.0, unit: Unit::new(UnitClass::Credit, Name::new("proofs.credit")), place, issuer: None }
}

fn open_in(dir: &Path, t: Times) -> Gate {
    let keystore = Keystore::open(&dir.join("keys")).expect("the machine's keystore");
    OpenArgs::new(StoreAt::Folder(dir.join("vault")), keystore, t)
        .compiled(packs())
        .bodies(vec![Arc::new(proofs_test_client::body()), Arc::new(crate::plots::PlotsBody)])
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
