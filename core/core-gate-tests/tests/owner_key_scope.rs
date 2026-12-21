//! End-to-end Gate tests for Objective 20 row `owner-key-scope`:
//! verb-local `CoreFacts::owner_access()` across all ten Scope verbs, independent fold validation
//! of each signed Scope operation (`ACT_ROOM_LINKED`, `ACT_THREAD_STARTED`, `ACT_ROOM_LINE`,
//! `ACT_THREAD_LINE`) in `fold_scope`, thread privacy, member/Admin alternatives, place/history/
//! actor-kind/direct-signer-grade preservation, visible room set vs roster separation, contact
//! row persistence, nested call isolation, replay/reopen from disk, and unrooted mode.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_checkin::classes::{MEMBER_ADD, MEMBER_REMOVE, REVERSIBLE_WORK, WIDEN_OTHERS_GRANT};
use core_checkin::{Author, Mode, ModeRow, ProofKind, Reply, Subject, Whom, mode_row_id};
use core_decls::grant::{
    GrantId, GrantKind, Holder, Reach, owner_open_key, owner_open_setting_basis, pack_holder,
    powers, roles,
};
use core_decls::people::Invited;
use core_decls::setting::{CompareRule, PlaceKind, SetBy, SlotValue, Value, ValueType};
use core_gate::call::HandedValue;
use core_gate::call::invitee::accept_on_own_proof;
use core_gate::commit::read_receipt;
use core_gate::core_body::part_a::project::{CardProposal, PROPOSE, START, StartInput, Started};
use core_gate::core_body::part_a::scope::{
    ADD_TO_ROOM, ADD_TO_THREAD, ContactSights, GIVE_CONTACT_SCOPE, History, LINK_ROOM_PROJECT,
    LinkRoomProject, MAKE_ROOM, Nothing, READ_ROOMS, REMOVE_FROM_ROOM, REMOVE_FROM_THREAD, RoomAdd,
    RoomMember, RoomRole, SET_ROOM_ROLE, START_THREAD, ScopeRoom, ThreadAdd, ThreadMember,
    ThreadSeen,
};
use core_gate::core_body::part_b::checkin::{
    ANSWER, AnswerArgs, ModeChange, OPEN_ASKS, OpenAskSeen, WRITE_MODE_ROW,
};
use core_gate::core_body::part_b::grant::{GIVE, MAKE_OWNER, TAKE_BACK};
use core_gate::core_body::part_b::machine::NAME_AGENT;
use core_gate::core_body::part_b::people::{INVITE, InviteArgs};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::tick::TickBudget;
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, Receipt, ReceiptEnd, Times};
use core_grant::fold::{Give, TakeBack};
use core_grant::judge::{is_owner, is_owner_grant, setting_key_power};
use core_machine::MachineId;
use core_machine::acts::AgentNamed;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, InnerCall, Pin, PlaceFrom, READ_ROSTER, ScopeRoster, ScopeRosterQuery,
    Undo, VerbDecl, Version,
};
use core_people::{PersonId, PersonKind, Presented};
use core_project::moves::NewCard;
use core_project::{CardId, ProjectId, SignedRevision, Slice};
use core_replica::{Unit, encode};
use core_rows::scope::{Axis, Moment, Place, Window};
use core_rows::store::{RowKey, View};
use core_scope::acts::{
    ACT_ROOM_LINE, ACT_ROOM_LINKED, ACT_THREAD_LINE, ACT_THREAD_STARTED, head_payload, line_payload,
};
use core_scope::contact::ContactScope;
use core_scope::log::ChangeWhat;
use core_scope::room::{RoomRoster, RoomState, linked_project};
use core_scope::thread::{PrivateThread, ThreadState};
use core_scope::{
    Actor, ActorKind, Roster, Sight, TABLE_CONTACT, TABLE_ROOM, TABLE_THREAD, VaultStanding,
    roles as room_roles, words as scope_words,
};
use core_secret::{KeyHandle, Keystore, PublicKey};
use core_setting::{ReadAt, SettingPlace, value_in_force};
use core_vault::{ActBody, SignedAct, Verdict, log};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use tempfile::TempDir;

const PACK: Name = Name::new("scope_probe");
const VERB_NESTED_ROSTER: Name = Name::new("scope_probe.nested_roster");
const VERB_NESTED_ROOMS: Name = Name::new("scope_probe.nested_rooms");
const VERB_NESTED_CONTACT: Name = Name::new("scope_probe.nested_contact");
const VERB_NESTED_ADD_ROOM: Name = Name::new("scope_probe.nested_add_room");
const VERB_NESTED_LINK_ROOM: Name = Name::new("scope_probe.nested_link_room");
const VERB_NESTED_SET_ROLE: Name = Name::new("scope_probe.nested_set_role");
const VERB_NESTED_REMOVE_ROOM: Name = Name::new("scope_probe.nested_remove_room");
const VERB_NESTED_START_THREAD: Name = Name::new("scope_probe.nested_start_thread");
const VERB_NESTED_ADD_THREAD: Name = Name::new("scope_probe.nested_add_thread");
const VERB_NESTED_REMOVE_THREAD: Name = Name::new("scope_probe.nested_remove_thread");
const TEST_P: Purpose = Purpose::new("test.owner_key_scope");

const ALL_VERBS: [Name; 10] = [
    READ_ROSTER,
    READ_ROOMS,
    LINK_ROOM_PROJECT,
    ADD_TO_ROOM,
    SET_ROOM_ROLE,
    REMOVE_FROM_ROOM,
    START_THREAD,
    ADD_TO_THREAD,
    REMOVE_FROM_THREAD,
    GIVE_CONTACT_SCOPE,
];

fn id(label: &str) -> Id {
    Id::of(TEST_P, &[label.as_bytes()])
}

fn room_place(label: &str) -> Place {
    Place {
        relationship: Axis::One(id(label)),
        ..vault_place()
    }
}

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn key_of(verb: &Name) -> Name {
    owner_open_key(verb.as_str()).expect("valid scope owner_open key")
}

fn power_of(verb: &Name) -> Name {
    setting_key_power(&key_of(verb)).expect("valid setting.key power")
}

fn probe_decl() -> Declaration {
    let eff = Name::new("scope_probe.write");
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: eff.clone(),
        guarded: false,
    }];
    let placed_write = |verb, input, output, class| VerbDecl {
        place: PlaceFrom::Input,
        ..VerbDecl::write(
            verb,
            Name::new(input),
            Name::new(output),
            class,
            Undo::Unstated,
            std::slice::from_ref(&eff),
        )
    };
    d.verbs = vec![
        VerbDecl::read(
            VERB_NESTED_ROSTER,
            Name::new("scope_probe.roster_q"),
            Name::new("scope_probe.roster_o"),
        ),
        VerbDecl::read(
            VERB_NESTED_ROOMS,
            Name::new("scope_probe.nothing"),
            Name::new("scope_probe.rooms_o"),
        ),
        VerbDecl::write(
            VERB_NESTED_CONTACT,
            Name::new("scope_probe.contact_in"),
            Name::new("scope_probe.contact_out"),
            WIDEN_OTHERS_GRANT,
            Undo::Unstated,
            std::slice::from_ref(&eff),
        ),
        VerbDecl {
            place: PlaceFrom::Input,
            ..VerbDecl::write(
                VERB_NESTED_ADD_ROOM,
                Name::new("scope_probe.room_add_in"),
                Name::new("scope_probe.room_add_out"),
                MEMBER_ADD,
                Undo::Unstated,
                std::slice::from_ref(&eff),
            )
        },
        placed_write(
            VERB_NESTED_LINK_ROOM,
            "scope_probe.link_room_in",
            "scope_probe.link_room_out",
            REVERSIBLE_WORK,
        ),
        placed_write(
            VERB_NESTED_SET_ROLE,
            "scope_probe.set_role_in",
            "scope_probe.set_role_out",
            REVERSIBLE_WORK,
        ),
        placed_write(
            VERB_NESTED_REMOVE_ROOM,
            "scope_probe.remove_room_in",
            "scope_probe.remove_room_out",
            MEMBER_REMOVE,
        ),
        placed_write(
            VERB_NESTED_START_THREAD,
            "scope_probe.start_thread_in",
            "scope_probe.start_thread_out",
            REVERSIBLE_WORK,
        ),
        placed_write(
            VERB_NESTED_ADD_THREAD,
            "scope_probe.add_thread_in",
            "scope_probe.add_thread_out",
            MEMBER_ADD,
        ),
        placed_write(
            VERB_NESTED_REMOVE_THREAD,
            "scope_probe.remove_thread_in",
            "scope_probe.remove_thread_out",
            MEMBER_REMOVE,
        ),
    ];
    d
}

struct ProbeBody(Pin);

impl CompiledBody for ProbeBody {
    fn pin(&self) -> Pin {
        self.0.clone()
    }

    fn call(
        &self,
        name: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let target = if *name == VERB_NESTED_ROSTER {
            READ_ROSTER
        } else if *name == VERB_NESTED_ROOMS {
            READ_ROOMS
        } else if *name == VERB_NESTED_CONTACT {
            GIVE_CONTACT_SCOPE
        } else if *name == VERB_NESTED_ADD_ROOM {
            ADD_TO_ROOM
        } else if *name == VERB_NESTED_LINK_ROOM {
            LINK_ROOM_PROJECT
        } else if *name == VERB_NESTED_SET_ROLE {
            SET_ROOM_ROLE
        } else if *name == VERB_NESTED_REMOVE_ROOM {
            REMOVE_FROM_ROOM
        } else if *name == VERB_NESTED_START_THREAD {
            START_THREAD
        } else if *name == VERB_NESTED_ADD_THREAD {
            ADD_TO_THREAD
        } else if *name == VERB_NESTED_REMOVE_THREAD {
            REMOVE_FROM_THREAD
        } else {
            return Err(Refusal::new(
                Name::new("scope_probe.unknown"),
                "unknown probe verb",
            ));
        };
        match core.call_verb(&target, input) {
            InnerCall::Done(output) => Ok(Answer {
                output,
                ..Answer::default()
            }),
            InnerCall::Refused(r) => Err(r),
            other => panic!("unexpected nested reply for {target}: {other:?}"),
        }
    }

    fn hook(
        &self,
        _name: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

struct Device {
    id: PersonId,
    keys: Keystore,
    key: KeyHandle,
}

impl Device {
    fn pub_key(&self) -> PublicKey {
        self.keys.public(&self.key).expect("device public key")
    }

    fn present(&self, gate: &Gate, call: CallId, t: Times) -> Presented {
        let message = gate.challenge_for(call, t).message();
        let signature = self
            .keys
            .sign(
                &self.key,
                core_people::proof::PURPOSE_CALLER_PROOF,
                &message,
            )
            .expect("device signs challenge");
        Presented::Key {
            key: self.pub_key(),
            signature,
        }
    }
}

struct Env {
    _dir: TempDir,
    store_dir: PathBuf,
    keys_dir: PathBuf,
    gate: Gate,
    owner_id: PersonId,
    owner_grant: GrantId,
    clock: u64,
    rooted: bool,
}

impl Env {
    fn open_with(start: Start) -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let store_dir = dir.path().join("store");
        let keys_dir = dir.path().join("keys");
        let decl = probe_decl();
        let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(ProbeBody(decl.pin()));
        let rooted = matches!(start, Start::OwnersKey);
        let keystore = Keystore::open(&keys_dir).expect("keystore opens");
        let gate = Gate::open(OpenArgs {
            store: StoreAt::Folder(store_dir.clone()),
            keystore,
            compiled: vec![decl.clone()],
            bodies: vec![body],
            ports: Ports::default(),
            start,
            first_person: "Cleo".into(),
            times: at(1_000),
        })
        .expect("gate opens");
        let owner_id = gate.first_person().expect("first person");
        let owner_grant = gate
            .folded
            .grant
            .standing_of(&Holder::person(owner_id))
            .into_iter()
            .find(|g| is_owner_grant(g))
            .expect("owner grant")
            .id;
        let mut env = Self {
            _dir: dir,
            store_dir,
            keys_dir,
            gate,
            owner_id,
            owner_grant,
            clock: 1_100,
            rooted,
        };
        env.owner_done_raw(Name::new("pack.install"), decl.encode(), vault_place());
        let report = env.tick();
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        env.allow_classes_for_everyone();
        env
    }

    fn reopen(mut self) -> Self {
        self.gate.keystore.save().expect("keystore saves");
        let t = self.next_time();
        let Self {
            _dir,
            store_dir,
            keys_dir,
            gate,
            owner_id,
            owner_grant,
            clock,
            rooted,
        } = self;
        drop(gate);
        let decl = probe_decl();
        let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(ProbeBody(decl.pin()));
        let keystore = Keystore::open(&keys_dir).expect("keystore reopens");
        let start = if rooted {
            Start::OwnersKey
        } else {
            Start::NoRootYet
        };
        let gate = Gate::open(OpenArgs {
            store: StoreAt::Folder(store_dir.clone()),
            keystore,
            compiled: vec![decl],
            bodies: vec![body],
            ports: Ports::default(),
            start,
            first_person: "Cleo".into(),
            times: t,
        })
        .expect("gate reopens");
        Self {
            _dir,
            store_dir,
            keys_dir,
            gate,
            owner_id,
            owner_grant,
            clock,
            rooted,
        }
    }

    fn next_time(&mut self) -> Times {
        self.clock += 100;
        at(self.clock)
    }

    fn tick(&mut self) -> core_gate::tick::TickReport {
        let t = self.next_time();
        self.gate.tick(t, TickBudget::default())
    }

    fn encoded_input(&self, verb: &Name, args: Vec<u8>, place: Place) -> Vec<u8> {
        let input_place = self
            .gate
            .tables
            .verbs
            .get(verb)
            .is_some_and(|v| v.decl.place == PlaceFrom::Input)
            .then_some(place);
        ActInput {
            args,
            place: input_place,
            ..ActInput::default()
        }
        .encode()
    }

    fn owner_presented(&self, call: CallId, t: Times) -> Presented {
        if self.rooted {
            self.gate
                .present_signing_key(call, t)
                .expect("owner signing key")
        } else {
            Presented::OneMachine
        }
    }

    fn owner_call_at(
        &mut self,
        label: &str,
        verb: Name,
        args: Vec<u8>,
        place: Place,
        t: Times,
    ) -> CallAnswer {
        let call = CallId::of(&[label.as_bytes(), verb.as_str().as_bytes()]);
        let presented = self.owner_presented(call, t);
        let input = self.encoded_input(&verb, args, place);
        self.gate.call(
            CallReq {
                call,
                verb,
                input,
                presented,
                for_whom: None,
                place,
            },
            t,
        )
    }

    fn owner_call<A: Serialize>(&mut self, verb: Name, args: &A, place: Place) -> CallAnswer {
        let t = self.next_time();
        let label = format!("owner-{verb}-{}", t.recording.0);
        let bytes = postcard::to_allocvec(args).expect("encodes");
        self.owner_call_at(&label, verb, bytes, place, t)
    }

    fn owner_done_raw(&mut self, verb: Name, args: Vec<u8>, place: Place) -> (Vec<u8>, Receipt) {
        let t = self.next_time();
        let label = format!("owner-{verb}-{}", t.recording.0);
        match self.owner_call_at(&label, verb.clone(), args, place, t) {
            CallAnswer::Done { output, receipt } => (output, receipt),
            other => panic!("expected owner Done for {verb}, got {other:?}"),
        }
    }

    fn owner_done<A: Serialize>(
        &mut self,
        verb: Name,
        args: &A,
        place: Place,
    ) -> (Vec<u8>, Receipt) {
        let bytes = postcard::to_allocvec(args).expect("encodes");
        self.owner_done_raw(verb, bytes, place)
    }

    fn device_call<A: Serialize>(
        &mut self,
        who: &Device,
        verb: Name,
        args: &A,
        place: Place,
        for_whom: Option<Holder>,
    ) -> CallAnswer {
        let t = self.next_time();
        let call = CallId::of(&[
            who.id.0.as_bytes(),
            verb.as_str().as_bytes(),
            &t.recording.0.to_le_bytes(),
        ]);
        let bytes = postcard::to_allocvec(args).expect("encodes");
        let input = self.encoded_input(&verb, bytes, place);
        let mut signed: Vec<SignedAct> = Vec::new();
        for _ in 0..8 {
            let req = CallReq {
                call,
                verb: verb.clone(),
                input: input.clone(),
                presented: who.present(&self.gate, call, t),
                for_whom,
                place,
            };
            let ans = self.gate.call(req.clone(), t);
            let CallAnswer::Refused { refusal, .. } = &ans else {
                return ans;
            };
            if refusal.word != core_gate::words::SIGN_THIS_FIRST {
                return ans;
            }
            let frames = self.gate.acts_to_sign(call, &req.presented, t);
            assert!(
                !frames.is_empty(),
                "SIGN_THIS_FIRST must expose frames for caller"
            );
            for frame in frames {
                if !signed.iter().any(|a| a.body == frame) {
                    let act =
                        SignedAct::sign(frame, &who.keys, &who.key).expect("device signs act");
                    signed.push(act);
                }
            }
            self.gate.hand_signed_acts(call, signed.clone());
        }
        panic!("device_call exceeded signing rounds for {verb}");
    }

    fn device_done<A: Serialize>(
        &mut self,
        who: &Device,
        verb: Name,
        args: &A,
        place: Place,
    ) -> (Vec<u8>, Receipt) {
        match self.device_call(who, verb.clone(), args, place, None) {
            CallAnswer::Done { output, receipt } => (output, receipt),
            other => panic!("expected device Done for {verb}, got {other:?}"),
        }
    }

    fn allow_classes_for_everyone(&mut self) {
        for class in [
            MEMBER_ADD,
            MEMBER_REMOVE,
            REVERSIBLE_WORK,
            WIDEN_OTHERS_GRANT,
        ] {
            let about = Subject::Class(class);
            let author = Author::PolicyHolder(self.owner_id);
            let row = ModeRow {
                id: mode_row_id(&about, &Reach::Vault, &Whom::Everyone, &author),
                about,
                at: Reach::Vault,
                whom: Whom::Everyone,
                mode: Mode::NeverAsk,
                author,
            };
            self.owner_done(WRITE_MODE_ROW, &ModeChange::Put(row), vault_place());
        }
    }

    fn confirm_held(&mut self, _held: core_gate::HeldId) {
        let (raw, _) = self.owner_done(OPEN_ASKS, &(), vault_place());
        let asks: Vec<OpenAskSeen> = postcard::from_bytes(&raw).expect("open asks decode");
        assert!(!asks.is_empty(), "expected an open ask for held call");
        for open in asks {
            let ans = AnswerArgs {
                ask: open.ask,
                reply: Reply::ApproveOnce,
                proof: ProofKind::HolderKey,
                effect: open.effect,
            };
            self.owner_done(ANSWER, &ans, open.place.unwrap_or_else(vault_place));
        }
        let report = self.tick();
        assert!(report.refused.is_empty(), "{:?}", report.refused);
    }

    fn invite_person(&mut self, label: &str, kind: PersonKind) -> Device {
        let invite = InviteArgs {
            kind,
            label: label.into(),
            lasts: 86_400_000,
            by_link: true,
            asks_account: false,
        };
        let (raw, _) = self.owner_done(INVITE, &invite, vault_place());
        let handed: HandedValue = postcard::from_bytes(&raw).expect("handed value");
        let invited: Invited = postcard::from_bytes(&handed.answer).expect("invited");
        let secret: [u8; 32] = handed.value.as_slice().try_into().expect("secret");
        let mut keys = Keystore::in_memory();
        let key = keys.generate();
        let t = self.next_time();
        let ans = accept_on_own_proof(
            &mut self.gate,
            &keys,
            &key,
            invited.invitation,
            secret,
            &format!("join-{label}"),
            vault_place(),
            t,
        )
        .expect("accepts invite");
        assert!(matches!(ans, CallAnswer::Done { .. }), "{ans:?}");
        if self.rooted && kind == PersonKind::Agent {
            let machine = self
                .gate
                .folded
                .machine
                .first_machine()
                .expect("home machine");
            self.owner_done(
                NAME_AGENT,
                &AgentNamed {
                    agent: invited.person,
                    machine,
                    moved_from: None,
                },
                vault_place(),
            );
        }
        Device {
            id: invited.person,
            keys,
            key,
        }
    }

    fn give_at(
        &mut self,
        holder: Holder,
        role: Option<Name>,
        powers_list: &[Name],
        reach: Reach,
        kind: GrantKind,
    ) -> GrantId {
        let give = Give {
            holder,
            role,
            powers: powers_list.iter().cloned().collect(),
            reach,
            kind,
            line_maxima: BTreeMap::new(),
            widens: None,
        };
        let (_, receipt) = self.owner_done(GIVE, &give, vault_place());
        match receipt.acts.first() {
            Some(act_id) => GrantId::of(&[&act_id.0.to_stored()]),
            None => GrantId::of(&[&receipt.call.0.to_stored()]),
        }
    }

    fn give(
        &mut self,
        holder: Holder,
        role: Option<Name>,
        powers_list: &[Name],
        kind: GrantKind,
    ) -> GrantId {
        self.give_at(holder, role, powers_list, Reach::Vault, kind)
    }

    fn take_back(&mut self, grant: GrantId) {
        self.owner_done(TAKE_BACK, &TakeBack { grant }, vault_place());
    }

    fn owner_set_key(&mut self, key: Name, value: Value) {
        let slot = SlotValue {
            key,
            place: SettingPlace::Vault,
            value,
        };
        match self.owner_call(Name::new("setting.set"), &slot, vault_place()) {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { held, .. } => self.confirm_held(held),
            other => panic!("unexpected setting.set: {other:?}"),
        }
    }

    fn make_owner(&mut self, person: PersonId) {
        match self.owner_call(MAKE_OWNER, &Holder::person(person), vault_place()) {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { held, .. } => self.confirm_held(held),
            other => panic!("unexpected make_owner: {other:?}"),
        }
    }

    fn read_key_in_force(&self, key: &Name) -> Value {
        let snap = self.gate.store.snapshot();
        value_in_force(&snap, &self.gate.tables.keys, key, &ReadAt::vault())
            .expect("key reads")
            .value
    }

    fn make_room_as(&mut self, maker: &Device, place: Place) -> Id {
        let (raw, _) = self.device_done(maker, MAKE_ROOM, &Nothing, place);
        decode(&raw)
    }

    fn make_project(&mut self, name: &str, lead: PersonId) -> ProjectId {
        let owner = self.owner_id;
        let root = core_project::read::root_project(&self.gate.store.snapshot())
            .expect("root project exists");
        let proposal = CardProposal {
            shown_to: owner,
            card: NewCard {
                name: name.into(),
                goal: None,
                lead: Some(lead),
                board: vec![owner],
                members: vec![lead],
                parents: vec![root],
                world: vault_place().world,
                slice: Slice::default(),
            },
        };
        let (raw_card, _) = self.owner_done(PROPOSE, &proposal, vault_place());
        let card: CardId = decode(&raw_card);
        let row = core_project::moves::card(&self.gate.store.snapshot(), card).expect("card row");
        let birth = core_project::moves::birth_of(&row);
        let key = self.gate.signing_key.expect("owner signing key");
        let signed = SignedRevision::sign(birth, owner, &self.gate.keystore, &key)
            .expect("owner signs birth");
        let input = StartInput {
            card,
            signed: Some(signed),
        };
        let (raw_started, _) = self.owner_done(START, &input, vault_place());
        let started: Started = decode(&raw_started);
        started.project
    }

    fn stored_room(&self, room: Id) -> RoomRoster {
        let snap = self.gate.store.snapshot();
        let row = snap
            .get(&RowKey::by_id(TABLE_ROOM, room))
            .expect("room row");
        RoomRoster::from_bytes(&row.body).expect("room decodes")
    }

    fn stored_thread(&self, thread: Id) -> PrivateThread {
        let snap = self.gate.store.snapshot();
        let row = snap
            .get(&RowKey::by_id(TABLE_THREAD, thread))
            .expect("thread row");
        PrivateThread::of_thread(&thread, &row.body).expect("thread decodes")
    }

    fn thread_rows(&self) -> BTreeMap<Vec<u8>, Vec<u8>> {
        self.gate
            .store
            .snapshot()
            .scan(&TABLE_THREAD, b"")
            .into_iter()
            .map(|(k, r)| (k, r.body))
            .collect()
    }

    fn stored_contact(&self, contact: Id) -> Option<ContactScope> {
        let snap = self.gate.store.snapshot();
        snap.get(&RowKey::by_id(TABLE_CONTACT, contact))
            .map(|row| ContactScope::from_bytes(&row.body).expect("contact decodes"))
    }

    fn receive_act(&mut self, act: SignedAct) -> Verdict {
        let id = act.id();
        let peer = MachineId(Id::of(TEST_P, &[b"peer"]));
        let t = self.next_time();
        self.gate.receive(peer, vec![encode(&Unit::Act(act))], t);
        log::verdict(&self.gate.store.snapshot(), &id).expect("received act has verdict")
    }

    fn sign_raw(
        &mut self,
        keys: &Keystore,
        key: &KeyHandle,
        kind: Name,
        payload: Vec<u8>,
        actor: Option<Id>,
    ) -> SignedAct {
        let signer = keys.public(key).expect("signer pub");
        let vault = self.gate.folded.vault.vault().expect("vault id");
        let seq = self.gate.folded.vault.seq_of(&signer).map_or(0, |(n, _)| n) + 1;
        let mut parents = log::heads(&self.gate.store.snapshot());
        parents.sort();
        let t = self.next_time();
        let body = ActBody {
            vault: Some(vault),
            kind,
            payload,
            signer,
            seq,
            parents,
            at: t.authority,
            actor,
        };
        SignedAct::sign(body, keys, key).expect("raw act signs")
    }
}

fn decode<T: DeserializeOwned>(bytes: &[u8]) -> T {
    postcard::from_bytes(bytes).expect("postcard decodes")
}

fn assert_stored_receipt(
    env: &Env,
    receipt: &Receipt,
    actor: PersonId,
    verb: &Name,
    expected_tail: Option<Id>,
    owner_only: bool,
) {
    let snap = env.gate.store.snapshot();
    let stored = read_receipt(&snap, &receipt.id).expect("stored receipt");
    assert_eq!(stored.id, receipt.id);
    assert_eq!(stored.call, receipt.call);
    assert_eq!(stored.verb, *verb);
    assert_eq!(stored.actor, Holder::person(actor));
    assert_eq!(stored.for_whom, Holder::person(actor));
    assert_eq!(stored.end, ReceiptEnd::Applied);
    assert_eq!(stored.under, receipt.under);
    if owner_only {
        assert_eq!(
            stored.under,
            vec![env.owner_grant.0],
            "Owner direct call must carry no named opening slot for {verb}"
        );
    } else if let Some(tail) = expected_tail {
        assert_eq!(
            stored.under.last(),
            Some(&tail),
            "opened call for {verb} must record opening basis {tail} in under {:?}",
            stored.under
        );
        assert!(
            !is_owner(actor, &env.gate.folded.grant, &env.gate.folded.people),
            "opening must never make caller an Owner"
        );
    } else {
        let setting_basis = owner_open_setting_basis(&key_of(verb));
        assert!(
            !stored.under.contains(&setting_basis),
            "ordinary path for {verb} must not record Setting opening basis"
        );
    }
}

fn assert_refused(answer: CallAnswer, expected: &Name, context: &str) {
    match answer {
        CallAnswer::Refused { refusal, .. } => {
            assert_eq!(refusal.word, *expected, "{context}: got {refusal:?}");
        }
        other => panic!("{context}: expected refusal {expected}, got {other:?}"),
    }
}

fn assert_signed_act(
    env: &Env,
    receipt: &Receipt,
    expected_kind: &Name,
    signer: &Device,
    context: &str,
) {
    assert_eq!(receipt.acts.len(), 1, "{context}: expected one signed act");
    let signed = log::act(&env.gate.store.snapshot(), &receipt.acts[0]).expect(context);
    assert_eq!(signed.body.kind, *expected_kind, "{context}");
    assert_eq!(signed.body.signer, signer.pub_key(), "{context}");
}

/// Checks declarations, defaults, and risky Setting rules across all 10 `scope.owner_open.*` keys.
fn check_setting_declarations(env: &mut Env, non_owner: &Device) {
    for verb in &ALL_VERBS {
        let key = key_of(verb);
        let decl = env
            .gate
            .tables
            .keys
            .get(&key)
            .unwrap_or_else(|| panic!("missing key decl for {key}"));
        assert_eq!(decl.value_type, ValueType::Bool, "{key}");
        assert_eq!(decl.default, Value::Bool(false), "{key}");
        assert_eq!(decl.strictest, Value::Bool(false), "{key}");
        assert_eq!(decl.rule, CompareRule::FalseIsStricter, "{key}");
        assert_eq!(decl.set_by, SetBy::Risky, "{key}");
        assert_eq!(decl.places, [PlaceKind::Vault], "{key}");
        assert_eq!(env.read_key_in_force(&key), Value::Bool(false), "{key}");
    }

    // Non-Owner cannot set a risky `scope.owner_open.*` key to true.
    let k = key_of(&READ_ROSTER);
    let slot = SlotValue {
        key: k.clone(),
        place: SettingPlace::Vault,
        value: Value::Bool(true),
    };
    let ans = env.device_call(
        non_owner,
        Name::new("setting.set"),
        &slot,
        vault_place(),
        None,
    );
    assert!(
        matches!(ans, CallAnswer::Refused { .. }),
        "non-owner setting risky key must be refused: {ans:?}"
    );
    assert_eq!(env.read_key_in_force(&k), Value::Bool(false));

    // Owner can loosen false -> true and tighten back to false.
    env.owner_set_key(k.clone(), Value::Bool(true));
    assert_eq!(env.read_key_in_force(&k), Value::Bool(true));
    env.owner_set_key(k.clone(), Value::Bool(false));
    assert_eq!(env.read_key_in_force(&k), Value::Bool(false));
}

/// Checks step 4 (distinct non-Owner attempting to grant `setting.key.<K>` stays closed) for `verb`.
fn check_non_owner_cannot_mint_opening(
    env: &mut Env,
    minter: &Device,
    recipient: &Device,
    verb: &Name,
    verify_closed: impl Fn(&mut Env, &Device),
) {
    let p = power_of(verb);
    let minter_open = env.give(
        Holder::person(minter.id),
        None,
        &[p.clone()],
        GrantKind::Ordinary,
    );
    let give = Give {
        holder: Holder::person(recipient.id),
        role: None,
        powers: [p].into_iter().collect(),
        reach: Reach::Vault,
        kind: GrantKind::Ordinary,
        line_maxima: BTreeMap::new(),
        widens: None,
    };
    let _ = env.device_call(minter, GIVE, &give, vault_place(), None);
    verify_closed(env, recipient);
    env.take_back(minter_open);
}

/// Table-driven 6-step public matrix for all 10 Scope verbs.
fn check_public_matrix(
    env: &mut Env,
    nora: &Device,
    tarek: &Device,
    lukas: &Device,
    hana: &Device,
    sora: &Device,
    iris: &Device,
    ronan: &Device,
) {
    // Baseline rooms, projects, and threads owned/made by Hana so Nora/Lukas are non-members.
    let p_read_in = room_place("matrix-read-member");
    let room_read_in = env.make_room_as(nora, p_read_in);
    let p_read_out = room_place("matrix-read-outside");
    let room_read_out = env.make_room_as(hana, p_read_out);
    let p_read_out_b = room_place("matrix-read-outside-b");
    let room_read_out_b = env.make_room_as(hana, p_read_out_b);

    let proj_a = env.make_project("Atlas", hana.id);
    let proj_b = env.make_project("Boreal", hana.id);
    let proj_c = env.make_project("Cinder", hana.id);

    for verb in ALL_VERBS {
        let key = key_of(&verb);
        let open_power = power_of(&verb);
        let setting_basis = owner_open_setting_basis(&key);

        if verb == READ_ROSTER {
            let q_out = ScopeRosterQuery {
                of: room_read_out,
                within: Window::ALWAYS,
                labels: false,
            };
            // 1. Owner direct.
            let (raw, rec) = env.owner_done(READ_ROSTER, &q_out, vault_place());
            let seen: Option<ScopeRoster> = decode(&raw);
            assert!(seen.is_some_and(|r| r.members.iter().any(|m| m.who == hana.id.0)));
            assert_stored_receipt(env, &rec, env.owner_id, &verb, None, true);

            // 2. Non-Owner closed (still reads own member room!).
            let (raw_in, rec_in) = env.device_done(
                nora,
                READ_ROSTER,
                &ScopeRosterQuery {
                    of: room_read_in,
                    within: Window::ALWAYS,
                    labels: false,
                },
                vault_place(),
            );
            assert!(decode::<Option<ScopeRoster>>(&raw_in).is_some());
            assert_stored_receipt(env, &rec_in, nora.id, &verb, None, false);

            let (raw_closed, _) = env.device_done(nora, READ_ROSTER, &q_out, vault_place());
            assert_eq!(decode::<Option<ScopeRoster>>(&raw_closed), None);

            // 3. Named Grant from Owner.
            let open_grant = env.give(
                Holder::person(nora.id),
                None,
                &[open_power.clone()],
                GrantKind::Ordinary,
            );
            let (raw_open, rec_open) = env.device_done(nora, READ_ROSTER, &q_out, vault_place());
            let seen_open: Option<ScopeRoster> = decode(&raw_open);
            assert_eq!(
                seen_open.expect("opened read_roster").members.len(),
                1,
                "sees Hana in outside room"
            );
            assert_stored_receipt(env, &rec_open, nora.id, &verb, Some(open_grant.0), false);

            // 4. Distinct non-Owner cannot mint opening.
            check_non_owner_cannot_mint_opening(env, tarek, lukas, &verb, |env, recip| {
                let (raw, _) = env.device_done(recip, READ_ROSTER, &q_out, vault_place());
                assert_eq!(decode::<Option<ScopeRoster>>(&raw), None);
            });

            // 5. Take back closes while ordinary power stands.
            env.take_back(open_grant);
            let (raw_after, _) = env.device_done(nora, READ_ROSTER, &q_out, vault_place());
            assert_eq!(decode::<Option<ScopeRoster>>(&raw_after), None);
            let (raw_own, _) = env.device_done(
                nora,
                READ_ROSTER,
                &ScopeRosterQuery {
                    of: room_read_in,
                    within: Window::ALWAYS,
                    labels: false,
                },
                vault_place(),
            );
            assert!(decode::<Option<ScopeRoster>>(&raw_own).is_some());

            // 6. Setting K = true opens with Setting basis; K = false closes again.
            env.owner_set_key(key.clone(), Value::Bool(true));
            let (raw_set, rec_set) = env.device_done(nora, READ_ROSTER, &q_out, vault_place());
            assert!(decode::<Option<ScopeRoster>>(&raw_set).is_some());
            assert_stored_receipt(env, &rec_set, nora.id, &verb, Some(setting_basis), false);
            env.owner_set_key(key, Value::Bool(false));
            let (raw_reclosed, _) = env.device_done(nora, READ_ROSTER, &q_out, vault_place());
            assert_eq!(decode::<Option<ScopeRoster>>(&raw_reclosed), None);
        } else if verb == READ_ROOMS {
            let list_of = |raw: &[u8]| -> Vec<ScopeRoom> { decode(raw) };

            // 1. Owner direct sees outside rooms with in_now == false.
            let (raw, rec) = env.owner_done(READ_ROOMS, &Nothing, vault_place());
            let owner_rooms = list_of(&raw);
            assert!(
                owner_rooms
                    .iter()
                    .any(|r| r.room == room_read_out && !r.in_now)
            );
            assert!(
                owner_rooms
                    .iter()
                    .any(|r| r.room == room_read_out_b && !r.in_now)
            );
            assert_stored_receipt(env, &rec, env.owner_id, &verb, None, true);

            // 2. Non-Owner closed sees own room only, no outside rooms.
            let (raw_closed, rec_closed) =
                env.device_done(nora, READ_ROOMS, &Nothing, vault_place());
            let closed_rooms = list_of(&raw_closed);
            assert!(
                closed_rooms
                    .iter()
                    .any(|r| r.room == room_read_in && r.in_now)
            );
            assert!(!closed_rooms.iter().any(|r| r.room == room_read_out));
            assert_stored_receipt(env, &rec_closed, nora.id, &verb, None, false);

            // 3. Named Grant opens read_rooms (outside rooms appear with in_now == false).
            let open_grant = env.give(
                Holder::person(nora.id),
                None,
                &[open_power.clone()],
                GrantKind::Ordinary,
            );
            let (raw_open, rec_open) = env.device_done(nora, READ_ROOMS, &Nothing, vault_place());
            let open_rooms = list_of(&raw_open);
            assert!(
                open_rooms
                    .iter()
                    .any(|r| r.room == room_read_in && r.in_now)
            );
            assert!(
                open_rooms
                    .iter()
                    .any(|r| r.room == room_read_out && !r.in_now)
            );
            assert!(
                open_rooms
                    .iter()
                    .any(|r| r.room == room_read_out_b && !r.in_now)
            );
            assert_stored_receipt(env, &rec_open, nora.id, &verb, Some(open_grant.0), false);

            // 4. Distinct non-Owner cannot mint opening.
            check_non_owner_cannot_mint_opening(env, tarek, lukas, &verb, |env, recip| {
                let (raw, _) = env.device_done(recip, READ_ROOMS, &Nothing, vault_place());
                assert!(!list_of(&raw).iter().any(|r| r.room == room_read_out));
            });

            // 5. Take back closes while ordinary power stands.
            env.take_back(open_grant);
            let (raw_after, _) = env.device_done(nora, READ_ROOMS, &Nothing, vault_place());
            let after_rooms = list_of(&raw_after);
            assert!(after_rooms.iter().any(|r| r.room == room_read_in));
            assert!(!after_rooms.iter().any(|r| r.room == room_read_out));

            // 6. Setting K = true opens with Setting basis; K = false closes again.
            env.owner_set_key(key.clone(), Value::Bool(true));
            let (raw_set, rec_set) = env.device_done(nora, READ_ROOMS, &Nothing, vault_place());
            assert!(
                list_of(&raw_set)
                    .iter()
                    .any(|r| r.room == room_read_out && !r.in_now)
            );
            assert_stored_receipt(env, &rec_set, nora.id, &verb, Some(setting_basis), false);
            env.owner_set_key(key, Value::Bool(false));
            let (raw_reclosed, _) = env.device_done(nora, READ_ROOMS, &Nothing, vault_place());
            assert!(
                !list_of(&raw_reclosed)
                    .iter()
                    .any(|r| r.room == room_read_out)
            );
        } else if verb == LINK_ROOM_PROJECT {
            let p_link = room_place("matrix-link-room");
            let room = env.make_room_as(hana, p_link);

            // 1. Owner direct.
            let pair_a = LinkRoomProject {
                room,
                project: proj_a.0,
            };
            let (raw, rec) = env.owner_done(LINK_ROOM_PROJECT, &pair_a, p_link);
            assert_eq!(decode::<LinkRoomProject>(&raw), pair_a);
            assert_eq!(
                linked_project(&env.gate.store.snapshot(), room),
                Some(proj_a.0)
            );
            assert_stored_receipt(env, &rec, env.owner_id, &verb, None, true);

            // 2. Non-Owner closed.
            let pair_b = LinkRoomProject {
                room,
                project: proj_b.0,
            };
            assert_refused(
                env.device_call(nora, LINK_ROOM_PROJECT, &pair_b, p_link, None),
                &core_gate::words::OPENING_REQUIRED,
                "closed link_room_project",
            );
            assert_eq!(
                linked_project(&env.gate.store.snapshot(), room),
                Some(proj_a.0)
            );

            // 3. Named Grant from Owner.
            let open_grant = env.give(
                Holder::person(nora.id),
                None,
                &[open_power.clone()],
                GrantKind::Ordinary,
            );
            let (raw_open, rec_open) = env.device_done(nora, LINK_ROOM_PROJECT, &pair_b, p_link);
            assert_eq!(decode::<LinkRoomProject>(&raw_open), pair_b);
            assert_eq!(
                linked_project(&env.gate.store.snapshot(), room),
                Some(proj_b.0)
            );
            assert_eq!(rec_open.acts.len(), 1);
            let signed = log::act(&env.gate.store.snapshot(), &rec_open.acts[0]).expect("link act");
            assert_eq!(signed.body.kind, ACT_ROOM_LINKED);
            assert_eq!(signed.body.signer, nora.pub_key());
            assert_stored_receipt(env, &rec_open, nora.id, &verb, Some(open_grant.0), false);

            // 4. Distinct non-Owner cannot mint opening.
            let pair_c = LinkRoomProject {
                room,
                project: proj_c.0,
            };
            check_non_owner_cannot_mint_opening(env, tarek, lukas, &verb, |env, recip| {
                assert_refused(
                    env.device_call(recip, LINK_ROOM_PROJECT, &pair_c, p_link, None),
                    &core_gate::words::OPENING_REQUIRED,
                    "non-owner minted link opening",
                );
            });

            // 5. Take back closes.
            env.take_back(open_grant);
            assert_refused(
                env.device_call(nora, LINK_ROOM_PROJECT, &pair_c, p_link, None),
                &core_gate::words::OPENING_REQUIRED,
                "revoked link opening",
            );
            assert_eq!(
                linked_project(&env.gate.store.snapshot(), room),
                Some(proj_b.0)
            );

            // 6. Setting K = true opens; K = false closes again.
            env.owner_set_key(key.clone(), Value::Bool(true));
            let (raw_set, rec_set) = env.device_done(nora, LINK_ROOM_PROJECT, &pair_c, p_link);
            assert_eq!(decode::<LinkRoomProject>(&raw_set), pair_c);
            assert_eq!(
                linked_project(&env.gate.store.snapshot(), room),
                Some(proj_c.0)
            );
            assert_signed_act(
                env,
                &rec_set,
                &ACT_ROOM_LINKED,
                nora,
                "setting link_room_project act",
            );
            assert_stored_receipt(env, &rec_set, nora.id, &verb, Some(setting_basis), false);
            env.owner_set_key(key, Value::Bool(false));
            assert_refused(
                env.device_call(nora, LINK_ROOM_PROJECT, &pair_a, p_link, None),
                &core_gate::words::OPENING_REQUIRED,
                "reclosed link opening",
            );
            assert_eq!(
                linked_project(&env.gate.store.snapshot(), room),
                Some(proj_c.0)
            );
        } else if verb == ADD_TO_ROOM {
            let p_add = room_place("matrix-add-room");
            let room = env.make_room_as(hana, p_add);

            // 1. Owner direct adds Sora.
            let add_sora = RoomAdd {
                room,
                who: sora.id.0,
                history: History::Full,
                role: None,
            };
            let (raw, rec) = env.owner_done(ADD_TO_ROOM, &add_sora, p_add);
            assert!(decode::<Roster>(&raw).member(&sora.id.0).is_some());
            assert_stored_receipt(env, &rec, env.owner_id, &verb, None, true);

            // 2. Non-Owner closed cannot add Iris.
            let add_iris = RoomAdd {
                room,
                who: iris.id.0,
                history: History::Full,
                role: None,
            };
            assert_refused(
                env.device_call(nora, ADD_TO_ROOM, &add_iris, p_add, None),
                &core_gate::words::OPENING_REQUIRED,
                "closed add_to_room",
            );
            assert_eq!(env.stored_room(room).state_of(&iris.id.0), RoomState::NotIn);

            // 3. Named Grant from Owner lets Nora add Iris (real mover = Nora).
            let open_grant = env.give(
                Holder::person(nora.id),
                None,
                &[open_power.clone()],
                GrantKind::Ordinary,
            );
            let (raw_open, rec_open) = env.device_done(nora, ADD_TO_ROOM, &add_iris, p_add);
            assert!(decode::<Roster>(&raw_open).member(&iris.id.0).is_some());
            let stored = env.stored_room(room);
            assert_eq!(stored.state_of(&iris.id.0), RoomState::In);
            assert!(
                stored
                    .log()
                    .lines()
                    .any(|l| l.by() == nora.id.0 && l.what().who() == iris.id.0)
            );
            assert_stored_receipt(env, &rec_open, nora.id, &verb, Some(open_grant.0), false);

            // 4. Distinct non-Owner cannot mint opening.
            let add_tarek = RoomAdd {
                room,
                who: tarek.id.0,
                history: History::FromNow,
                role: None,
            };
            check_non_owner_cannot_mint_opening(env, tarek, lukas, &verb, |env, recip| {
                assert_refused(
                    env.device_call(recip, ADD_TO_ROOM, &add_tarek, p_add, None),
                    &core_gate::words::OPENING_REQUIRED,
                    "non-owner minted add_to_room",
                );
            });

            // 5. Take back closes while ordinary power stands.
            env.take_back(open_grant);
            assert_refused(
                env.device_call(nora, ADD_TO_ROOM, &add_tarek, p_add, None),
                &core_gate::words::OPENING_REQUIRED,
                "revoked add_to_room",
            );
            assert_eq!(
                env.stored_room(room).state_of(&tarek.id.0),
                RoomState::NotIn
            );

            // 6. Setting K = true opens; K = false closes again.
            env.owner_set_key(key.clone(), Value::Bool(true));
            let (raw_set, rec_set) = env.device_done(nora, ADD_TO_ROOM, &add_tarek, p_add);
            assert!(decode::<Roster>(&raw_set).member(&tarek.id.0).is_some());
            let stored_set = env.stored_room(room);
            assert_eq!(stored_set.state_of(&tarek.id.0), RoomState::In);
            assert!(stored_set.log().lines().any(|l| {
                l.by() == nora.id.0
                    && matches!(l.what(), ChangeWhat::Add { who, .. } if *who == tarek.id.0)
            }));
            assert_signed_act(
                env,
                &rec_set,
                &ACT_ROOM_LINE,
                nora,
                "setting add_to_room act",
            );
            assert_stored_receipt(env, &rec_set, nora.id, &verb, Some(setting_basis), false);
            env.owner_set_key(key, Value::Bool(false));
            let add_lukas = RoomAdd {
                room,
                who: lukas.id.0,
                history: History::FromNow,
                role: None,
            };
            assert_refused(
                env.device_call(nora, ADD_TO_ROOM, &add_lukas, p_add, None),
                &core_gate::words::OPENING_REQUIRED,
                "reclosed add_to_room",
            );
            assert_eq!(
                env.stored_room(room).state_of(&lukas.id.0),
                RoomState::NotIn
            );
        } else if verb == SET_ROOM_ROLE {
            let p_role = room_place("matrix-set-role");
            let room = env.make_room_as(hana, p_role);
            for who in [sora.id.0, iris.id.0] {
                env.owner_done(
                    ADD_TO_ROOM,
                    &RoomAdd {
                        room,
                        who,
                        history: History::FromNow,
                        role: None,
                    },
                    p_role,
                );
            }

            // 1. Owner direct sets Sora to ADMIN.
            let set_sora = RoomRole {
                room,
                who: sora.id.0,
                role: room_roles::ADMIN,
            };
            let (_, rec) = env.owner_done(SET_ROOM_ROLE, &set_sora, p_role);
            assert_eq!(
                env.stored_room(room).role_of(&sora.id.0),
                Some(room_roles::ADMIN)
            );
            assert_stored_receipt(env, &rec, env.owner_id, &verb, None, true);

            // 2. Non-Owner closed refused.
            let set_iris = RoomRole {
                room,
                who: iris.id.0,
                role: room_roles::ADMIN,
            };
            assert_refused(
                env.device_call(nora, SET_ROOM_ROLE, &set_iris, p_role, None),
                &core_gate::words::OPENING_REQUIRED,
                "closed set_room_role",
            );
            assert_eq!(
                env.stored_room(room).role_of(&iris.id.0),
                Some(room_roles::MEMBER)
            );

            // 3. Named Grant lets Nora set Iris to ADMIN with real mover Nora.
            let open_grant = env.give(
                Holder::person(nora.id),
                None,
                &[open_power.clone()],
                GrantKind::Ordinary,
            );
            let (_, rec_open) = env.device_done(nora, SET_ROOM_ROLE, &set_iris, p_role);
            let stored = env.stored_room(room);
            assert_eq!(stored.role_of(&iris.id.0), Some(room_roles::ADMIN));
            assert!(
                stored
                    .log()
                    .lines()
                    .any(|l| l.by() == nora.id.0 && l.what().who() == iris.id.0)
            );
            assert_stored_receipt(env, &rec_open, nora.id, &verb, Some(open_grant.0), false);

            // 4. Distinct non-Owner cannot mint opening.
            let demote_iris = RoomRole {
                room,
                who: iris.id.0,
                role: room_roles::MEMBER,
            };
            check_non_owner_cannot_mint_opening(env, tarek, lukas, &verb, |env, recip| {
                assert_refused(
                    env.device_call(recip, SET_ROOM_ROLE, &demote_iris, p_role, None),
                    &core_gate::words::OPENING_REQUIRED,
                    "non-owner minted set_room_role",
                );
            });

            // 5. Take back closes.
            env.take_back(open_grant);
            assert_refused(
                env.device_call(nora, SET_ROOM_ROLE, &demote_iris, p_role, None),
                &core_gate::words::OPENING_REQUIRED,
                "revoked set_room_role",
            );
            assert_eq!(
                env.stored_room(room).role_of(&iris.id.0),
                Some(room_roles::ADMIN)
            );

            // 6. Setting K = true opens; K = false closes again.
            env.owner_set_key(key.clone(), Value::Bool(true));
            let (_, rec_set) = env.device_done(nora, SET_ROOM_ROLE, &demote_iris, p_role);
            let stored_set = env.stored_room(room);
            assert_eq!(stored_set.role_of(&iris.id.0), Some(room_roles::MEMBER));
            assert!(stored_set.log().lines().any(|l| {
                l.by() == nora.id.0
                    && *l.what()
                        == ChangeWhat::SetRole {
                            who: iris.id.0,
                            role: room_roles::MEMBER,
                        }
            }));
            assert_signed_act(
                env,
                &rec_set,
                &ACT_ROOM_LINE,
                nora,
                "setting set_room_role act",
            );
            assert_stored_receipt(env, &rec_set, nora.id, &verb, Some(setting_basis), false);
            env.owner_set_key(key, Value::Bool(false));
            assert_refused(
                env.device_call(nora, SET_ROOM_ROLE, &set_iris, p_role, None),
                &core_gate::words::OPENING_REQUIRED,
                "reclosed set_room_role",
            );
            assert_eq!(
                env.stored_room(room).role_of(&iris.id.0),
                Some(room_roles::MEMBER)
            );
        } else if verb == REMOVE_FROM_ROOM {
            let p_rem = room_place("matrix-remove-room");
            let room = env.make_room_as(hana, p_rem);
            for who in [sora.id.0, iris.id.0, tarek.id.0, ronan.id.0] {
                env.owner_done(
                    ADD_TO_ROOM,
                    &RoomAdd {
                        room,
                        who,
                        history: History::FromNow,
                        role: None,
                    },
                    p_rem,
                );
            }

            // 1. Owner direct removes Sora.
            let (_, rec) = env.owner_done(
                REMOVE_FROM_ROOM,
                &RoomMember {
                    room,
                    who: sora.id.0,
                },
                p_rem,
            );
            assert_eq!(env.stored_room(room).state_of(&sora.id.0), RoomState::Out);
            assert_stored_receipt(env, &rec, env.owner_id, &verb, None, true);

            // 2. Non-Owner closed refused.
            let rem_iris = RoomMember {
                room,
                who: iris.id.0,
            };
            assert_refused(
                env.device_call(nora, REMOVE_FROM_ROOM, &rem_iris, p_rem, None),
                &core_gate::words::OPENING_REQUIRED,
                "closed remove_from_room",
            );
            assert_eq!(env.stored_room(room).state_of(&iris.id.0), RoomState::In);

            // 3. Named Grant lets Nora remove Iris with real mover Nora.
            let open_grant = env.give(
                Holder::person(nora.id),
                None,
                &[open_power.clone()],
                GrantKind::Ordinary,
            );
            let (_, rec_open) = env.device_done(nora, REMOVE_FROM_ROOM, &rem_iris, p_rem);
            let stored = env.stored_room(room);
            assert_eq!(stored.state_of(&iris.id.0), RoomState::Out);
            assert!(
                stored
                    .log()
                    .lines()
                    .any(|l| l.by() == nora.id.0 && l.what().who() == iris.id.0)
            );
            assert_stored_receipt(env, &rec_open, nora.id, &verb, Some(open_grant.0), false);

            // 4. Distinct non-Owner cannot mint opening.
            let rem_tarek = RoomMember {
                room,
                who: tarek.id.0,
            };
            check_non_owner_cannot_mint_opening(env, tarek, lukas, &verb, |env, recip| {
                assert_refused(
                    env.device_call(recip, REMOVE_FROM_ROOM, &rem_tarek, p_rem, None),
                    &core_gate::words::OPENING_REQUIRED,
                    "non-owner minted remove_from_room",
                );
            });

            // 5. Take back closes.
            env.take_back(open_grant);
            assert_refused(
                env.device_call(nora, REMOVE_FROM_ROOM, &rem_tarek, p_rem, None),
                &core_gate::words::OPENING_REQUIRED,
                "revoked remove_from_room",
            );
            assert_eq!(env.stored_room(room).state_of(&tarek.id.0), RoomState::In);

            // 6. Setting K = true opens; K = false closes again.
            env.owner_set_key(key.clone(), Value::Bool(true));
            let (_, rec_set) = env.device_done(nora, REMOVE_FROM_ROOM, &rem_tarek, p_rem);
            let stored_set = env.stored_room(room);
            assert_eq!(stored_set.state_of(&tarek.id.0), RoomState::Out);
            assert!(stored_set.log().lines().any(|l| {
                l.by() == nora.id.0 && *l.what() == ChangeWhat::Remove { who: tarek.id.0 }
            }));
            assert_signed_act(
                env,
                &rec_set,
                &ACT_ROOM_LINE,
                nora,
                "setting remove_from_room act",
            );
            assert_stored_receipt(env, &rec_set, nora.id, &verb, Some(setting_basis), false);
            env.owner_set_key(key, Value::Bool(false));
            assert_refused(
                env.device_call(
                    nora,
                    REMOVE_FROM_ROOM,
                    &RoomMember {
                        room,
                        who: ronan.id.0,
                    },
                    p_rem,
                    None,
                ),
                &core_gate::words::OPENING_REQUIRED,
                "reclosed remove_from_room",
            );
            assert_eq!(env.stored_room(room).state_of(&ronan.id.0), RoomState::In);
        } else if verb == START_THREAD {
            let p_room = room_place("matrix-start-thread-room");
            let room = env.make_room_as(hana, p_room);

            // 1. Owner direct starts thread outside room.
            let tp_owner = room_place("matrix-thread-owner");
            let (raw, rec) = env.owner_done(START_THREAD, &room, tp_owner);
            let t_owner: Id = decode(&raw);
            assert_eq!(env.stored_thread(t_owner).starter(), env.owner_id.0);
            assert_stored_receipt(env, &rec, env.owner_id, &verb, None, true);

            // 2. Non-Owner closed refused.
            let tp_nora_closed = room_place("matrix-thread-nora-closed");
            let before_threads = env.thread_rows();
            assert_refused(
                env.device_call(nora, START_THREAD, &room, tp_nora_closed, None),
                &core_gate::words::OPENING_REQUIRED,
                "closed start_thread",
            );
            assert_eq!(
                env.thread_rows(),
                before_threads,
                "closed start_thread must not persist any thread row"
            );

            // 3. Named Grant lets Nora start thread (real starter = Nora).
            let open_grant = env.give(
                Holder::person(nora.id),
                None,
                &[open_power.clone()],
                GrantKind::Ordinary,
            );
            let tp_nora_open = room_place("matrix-thread-nora-open");
            let (raw_open, rec_open) = env.device_done(nora, START_THREAD, &room, tp_nora_open);
            let t_nora: Id = decode(&raw_open);
            let stored = env.stored_thread(t_nora);
            assert_eq!(stored.starter(), nora.id.0);
            assert_eq!(stored.room(), room);
            let signed =
                log::act(&env.gate.store.snapshot(), &rec_open.acts[0]).expect("start act");
            assert_eq!(signed.body.kind, ACT_THREAD_STARTED);
            assert_eq!(signed.body.signer, nora.pub_key());
            assert_stored_receipt(env, &rec_open, nora.id, &verb, Some(open_grant.0), false);

            // 4. Distinct non-Owner cannot mint opening.
            let tp_lukas = room_place("matrix-thread-lukas");
            check_non_owner_cannot_mint_opening(env, tarek, lukas, &verb, |env, recip| {
                let before_threads = env.thread_rows();
                assert_refused(
                    env.device_call(recip, START_THREAD, &room, tp_lukas, None),
                    &core_gate::words::OPENING_REQUIRED,
                    "non-owner minted start_thread",
                );
                assert_eq!(
                    env.thread_rows(),
                    before_threads,
                    "non-owner minted start_thread must not persist any thread row"
                );
            });

            // 5. Take back closes.
            env.take_back(open_grant);
            let tp_after = room_place("matrix-thread-nora-after");
            let before_threads = env.thread_rows();
            assert_refused(
                env.device_call(nora, START_THREAD, &room, tp_after, None),
                &core_gate::words::OPENING_REQUIRED,
                "revoked start_thread",
            );
            assert_eq!(
                env.thread_rows(),
                before_threads,
                "revoked start_thread must not persist any thread row"
            );

            // 6. Setting K = true opens; K = false closes again.
            env.owner_set_key(key.clone(), Value::Bool(true));
            let tp_set = room_place("matrix-thread-nora-setting");
            let (raw_set, rec_set) = env.device_done(nora, START_THREAD, &room, tp_set);
            let t_set: Id = decode(&raw_set);
            let stored_set = env.stored_thread(t_set);
            assert_eq!(stored_set.starter(), nora.id.0);
            assert_eq!(stored_set.room(), room);
            assert_signed_act(
                env,
                &rec_set,
                &ACT_THREAD_STARTED,
                nora,
                "setting start_thread act",
            );
            assert_stored_receipt(env, &rec_set, nora.id, &verb, Some(setting_basis), false);
            env.owner_set_key(key, Value::Bool(false));
            let tp_reclosed = room_place("matrix-thread-nora-reclosed");
            let before_threads = env.thread_rows();
            assert_refused(
                env.device_call(nora, START_THREAD, &room, tp_reclosed, None),
                &core_gate::words::OPENING_REQUIRED,
                "reclosed start_thread",
            );
            assert_eq!(
                env.thread_rows(),
                before_threads,
                "reclosed start_thread must not persist any thread row"
            );
        } else if verb == ADD_TO_THREAD {
            let p_room = room_place("matrix-add-thread-room");
            let room = env.make_room_as(hana, p_room);
            let tp = room_place("matrix-add-thread-tp");
            let (raw_t, _) = env.device_done(hana, START_THREAD, &room, tp);
            let thread: Id = decode(&raw_t);

            // 1. Owner direct adds Sora with Full history; sees FromOutside (thread privacy!).
            let add_sora = ThreadAdd {
                thread,
                who: sora.id.0,
                history: History::Full,
            };
            let (raw, rec) = env.owner_done(ADD_TO_THREAD, &add_sora, tp);
            assert!(matches!(
                decode::<ThreadSeen>(&raw),
                ThreadSeen::FromOutside { members: 2, .. }
            ));
            assert_stored_receipt(env, &rec, env.owner_id, &verb, None, true);

            // 2. Non-Owner closed refused.
            let add_iris = ThreadAdd {
                thread,
                who: iris.id.0,
                history: History::Full,
            };
            assert_refused(
                env.device_call(nora, ADD_TO_THREAD, &add_iris, tp, None),
                &core_gate::words::OPENING_REQUIRED,
                "closed add_to_thread",
            );
            assert_eq!(
                env.stored_thread(thread).state_of(&iris.id.0),
                ThreadState::NotIn
            );

            // 3. Named Grant lets Nora add Iris with Full history; returns FromOutside (never Roster!).
            let open_grant = env.give(
                Holder::person(nora.id),
                None,
                &[open_power.clone()],
                GrantKind::Ordinary,
            );
            let (raw_open, rec_open) = env.device_done(nora, ADD_TO_THREAD, &add_iris, tp);
            assert!(matches!(
                decode::<ThreadSeen>(&raw_open),
                ThreadSeen::FromOutside { members: 3, .. }
            ));
            let stored = env.stored_thread(thread);
            assert_eq!(stored.state_of(&iris.id.0), ThreadState::In);
            assert!(
                stored
                    .log()
                    .lines()
                    .any(|l| l.by() == nora.id.0 && l.what().who() == iris.id.0)
            );
            assert_stored_receipt(env, &rec_open, nora.id, &verb, Some(open_grant.0), false);

            // 4. Distinct non-Owner cannot mint opening.
            let add_tarek = ThreadAdd {
                thread,
                who: tarek.id.0,
                history: History::Full,
            };
            check_non_owner_cannot_mint_opening(env, tarek, lukas, &verb, |env, recip| {
                assert_refused(
                    env.device_call(recip, ADD_TO_THREAD, &add_tarek, tp, None),
                    &core_gate::words::OPENING_REQUIRED,
                    "non-owner minted add_to_thread",
                );
            });

            // 5. Take back closes.
            env.take_back(open_grant);
            assert_refused(
                env.device_call(nora, ADD_TO_THREAD, &add_tarek, tp, None),
                &core_gate::words::OPENING_REQUIRED,
                "revoked add_to_thread",
            );
            assert_eq!(
                env.stored_thread(thread).state_of(&tarek.id.0),
                ThreadState::NotIn
            );

            // 6. Setting K = true opens; K = false closes again.
            env.owner_set_key(key.clone(), Value::Bool(true));
            let (raw_set, rec_set) = env.device_done(nora, ADD_TO_THREAD, &add_tarek, tp);
            assert!(matches!(
                decode::<ThreadSeen>(&raw_set),
                ThreadSeen::FromOutside { members: 4, .. }
            ));
            let stored_set = env.stored_thread(thread);
            assert_eq!(stored_set.state_of(&tarek.id.0), ThreadState::In);
            assert!(stored_set.log().lines().any(|l| {
                l.by() == nora.id.0
                    && matches!(l.what(), ChangeWhat::Add { who, .. } if *who == tarek.id.0)
            }));
            assert_signed_act(
                env,
                &rec_set,
                &ACT_THREAD_LINE,
                nora,
                "setting add_to_thread act",
            );
            assert_stored_receipt(env, &rec_set, nora.id, &verb, Some(setting_basis), false);
            env.owner_set_key(key, Value::Bool(false));
            assert_refused(
                env.device_call(
                    nora,
                    ADD_TO_THREAD,
                    &ThreadAdd {
                        thread,
                        who: lukas.id.0,
                        history: History::FromNow,
                    },
                    tp,
                    None,
                ),
                &core_gate::words::OPENING_REQUIRED,
                "reclosed add_to_thread",
            );
            assert_eq!(
                env.stored_thread(thread).state_of(&lukas.id.0),
                ThreadState::NotIn
            );
        } else if verb == REMOVE_FROM_THREAD {
            let p_room = room_place("matrix-rem-thread-room");
            let room = env.make_room_as(hana, p_room);
            let tp = room_place("matrix-rem-thread-tp");
            let (raw_t, _) = env.device_done(hana, START_THREAD, &room, tp);
            let thread: Id = decode(&raw_t);
            for who in [sora.id.0, iris.id.0, tarek.id.0, ronan.id.0] {
                env.device_done(
                    hana,
                    ADD_TO_THREAD,
                    &ThreadAdd {
                        thread,
                        who,
                        history: History::FromNow,
                    },
                    tp,
                );
            }

            // 1. Owner direct removes Sora; returns FromOutside.
            let (raw, rec) = env.owner_done(
                REMOVE_FROM_THREAD,
                &ThreadMember {
                    thread,
                    who: sora.id.0,
                },
                tp,
            );
            assert!(matches!(
                decode::<ThreadSeen>(&raw),
                ThreadSeen::FromOutside { members: 4, .. }
            ));
            assert_stored_receipt(env, &rec, env.owner_id, &verb, None, true);

            // 2. Non-Owner closed refused.
            let rem_iris = ThreadMember {
                thread,
                who: iris.id.0,
            };
            assert_refused(
                env.device_call(nora, REMOVE_FROM_THREAD, &rem_iris, tp, None),
                &core_gate::words::OPENING_REQUIRED,
                "closed remove_from_thread",
            );
            assert_eq!(
                env.stored_thread(thread).state_of(&iris.id.0),
                ThreadState::In
            );

            // 3. Named Grant lets Nora remove Iris; returns FromOutside with real mover Nora.
            let open_grant = env.give(
                Holder::person(nora.id),
                None,
                &[open_power.clone()],
                GrantKind::Ordinary,
            );
            let (raw_open, rec_open) = env.device_done(nora, REMOVE_FROM_THREAD, &rem_iris, tp);
            assert!(matches!(
                decode::<ThreadSeen>(&raw_open),
                ThreadSeen::FromOutside { members: 3, .. }
            ));
            let stored = env.stored_thread(thread);
            assert_eq!(stored.state_of(&iris.id.0), ThreadState::Out);
            assert!(
                stored
                    .log()
                    .lines()
                    .any(|l| l.by() == nora.id.0 && l.what().who() == iris.id.0)
            );
            assert_stored_receipt(env, &rec_open, nora.id, &verb, Some(open_grant.0), false);

            // 4. Distinct non-Owner cannot mint opening.
            let rem_tarek = ThreadMember {
                thread,
                who: tarek.id.0,
            };
            check_non_owner_cannot_mint_opening(env, tarek, lukas, &verb, |env, recip| {
                assert_refused(
                    env.device_call(recip, REMOVE_FROM_THREAD, &rem_tarek, tp, None),
                    &core_gate::words::OPENING_REQUIRED,
                    "non-owner minted remove_from_thread",
                );
            });

            // 5. Take back closes.
            env.take_back(open_grant);
            assert_refused(
                env.device_call(nora, REMOVE_FROM_THREAD, &rem_tarek, tp, None),
                &core_gate::words::OPENING_REQUIRED,
                "revoked remove_from_thread",
            );
            assert_eq!(
                env.stored_thread(thread).state_of(&tarek.id.0),
                ThreadState::In
            );

            // 6. Setting K = true opens; K = false closes again.
            env.owner_set_key(key.clone(), Value::Bool(true));
            let (raw_set, rec_set) = env.device_done(nora, REMOVE_FROM_THREAD, &rem_tarek, tp);
            assert!(matches!(
                decode::<ThreadSeen>(&raw_set),
                ThreadSeen::FromOutside { members: 2, .. }
            ));
            let stored_set = env.stored_thread(thread);
            assert_eq!(stored_set.state_of(&tarek.id.0), ThreadState::Out);
            assert!(stored_set.log().lines().any(|l| {
                l.by() == nora.id.0 && *l.what() == ChangeWhat::Remove { who: tarek.id.0 }
            }));
            assert_signed_act(
                env,
                &rec_set,
                &ACT_THREAD_LINE,
                nora,
                "setting remove_from_thread act",
            );
            assert_stored_receipt(env, &rec_set, nora.id, &verb, Some(setting_basis), false);
            env.owner_set_key(key, Value::Bool(false));
            assert_refused(
                env.device_call(
                    nora,
                    REMOVE_FROM_THREAD,
                    &ThreadMember {
                        thread,
                        who: ronan.id.0,
                    },
                    tp,
                    None,
                ),
                &core_gate::words::OPENING_REQUIRED,
                "reclosed remove_from_thread",
            );
            assert_eq!(
                env.stored_thread(thread).state_of(&ronan.id.0),
                ThreadState::In
            );
        } else if verb == GIVE_CONTACT_SCOPE {
            let contact_id = id("matrix-contact");
            let sight_owner = vec![Sight {
                place: p_read_out,
                window: Window::ALWAYS,
                floor: 1,
            }];
            let sight_nora = vec![Sight {
                place: p_read_in,
                window: Window::ALWAYS,
                floor: 1,
            }];
            let sight_set = vec![Sight {
                place: p_read_out_b,
                window: Window::ALWAYS,
                floor: 1,
            }];

            // 1. Owner direct writes contact row (remains a row: no signed acts!).
            let args_owner = ContactSights {
                contact: contact_id,
                sights: sight_owner.clone(),
            };
            let (raw, rec) = env.owner_done(GIVE_CONTACT_SCOPE, &args_owner, vault_place());
            let given_owner: ContactScope = decode(&raw);
            assert_eq!(given_owner.by(), env.owner_id.0);
            assert!(rec.acts.is_empty(), "contact grant remains a row");
            assert_eq!(env.stored_contact(contact_id), Some(given_owner.clone()));
            assert_stored_receipt(env, &rec, env.owner_id, &verb, None, true);

            // 2. Non-Owner closed refused, contact row unchanged.
            let args_nora = ContactSights {
                contact: contact_id,
                sights: sight_nora.clone(),
            };
            assert_refused(
                env.device_call(nora, GIVE_CONTACT_SCOPE, &args_nora, vault_place(), None),
                &core_gate::words::OPENING_REQUIRED,
                "closed give_contact_scope",
            );
            assert_eq!(env.stored_contact(contact_id), Some(given_owner));

            // 3. Named Grant lets Nora write contact row with real giver Nora.
            let open_grant = env.give(
                Holder::person(nora.id),
                None,
                &[open_power.clone()],
                GrantKind::Ordinary,
            );
            let (raw_open, rec_open) =
                env.device_done(nora, GIVE_CONTACT_SCOPE, &args_nora, vault_place());
            let given_nora: ContactScope = decode(&raw_open);
            assert_eq!(given_nora.by(), nora.id.0);
            assert_eq!(given_nora.sights(), sight_nora.as_slice());
            assert!(rec_open.acts.is_empty(), "contact grant remains a row");
            assert_eq!(env.stored_contact(contact_id), Some(given_nora.clone()));
            assert_stored_receipt(env, &rec_open, nora.id, &verb, Some(open_grant.0), false);

            // 4. Distinct non-Owner cannot mint opening.
            let args_set = ContactSights {
                contact: contact_id,
                sights: sight_set.clone(),
            };
            check_non_owner_cannot_mint_opening(env, tarek, lukas, &verb, |env, recip| {
                assert_refused(
                    env.device_call(recip, GIVE_CONTACT_SCOPE, &args_set, vault_place(), None),
                    &core_gate::words::OPENING_REQUIRED,
                    "non-owner minted give_contact_scope",
                );
            });

            // 5. Take back closes.
            env.take_back(open_grant);
            assert_refused(
                env.device_call(nora, GIVE_CONTACT_SCOPE, &args_set, vault_place(), None),
                &core_gate::words::OPENING_REQUIRED,
                "revoked give_contact_scope",
            );
            assert_eq!(env.stored_contact(contact_id), Some(given_nora));

            // 6. Setting K = true opens; K = false closes again.
            env.owner_set_key(key.clone(), Value::Bool(true));
            let (raw_set, rec_set) =
                env.device_done(nora, GIVE_CONTACT_SCOPE, &args_set, vault_place());
            let given_set: ContactScope = decode(&raw_set);
            assert_eq!(given_set.by(), nora.id.0);
            assert!(rec_set.acts.is_empty(), "contact grant remains a row");
            assert_eq!(env.stored_contact(contact_id), Some(given_set.clone()));
            assert_stored_receipt(env, &rec_set, nora.id, &verb, Some(setting_basis), false);
            env.owner_set_key(key, Value::Bool(false));
            assert_refused(
                env.device_call(nora, GIVE_CONTACT_SCOPE, &args_owner, vault_place(), None),
                &core_gate::words::OPENING_REQUIRED,
                "reclosed give_contact_scope",
            );
            assert_eq!(env.stored_contact(contact_id), Some(given_set));
        }
    }
}

/// Checks sibling key separation, visible room set vs individual roster law (no visibility union),
/// and nested pack call isolation.
fn check_sibling_visibility_and_nested(env: &mut Env, nora: &Device, hana: &Device, iris: &Device) {
    let p_in = room_place("sib-nora-in");
    let r_in = env.make_room_as(nora, p_in);
    let p_out = room_place("sib-hana-out");
    let r_out = env.make_room_as(hana, p_out);
    let tp_out = room_place("sib-hana-thread");
    let (raw_t, _) = env.device_done(hana, START_THREAD, &r_out, tp_out);
    let thread_out: Id = decode(&raw_t);
    let proj = env.make_project("SiblingProj", hana.id);

    let read_rooms_ids = |env: &mut Env, who: &Device, place: Place| -> BTreeMap<Id, bool> {
        let (raw, _) = env.device_done(who, READ_ROOMS, &Nothing, place);
        decode::<Vec<ScopeRoom>>(&raw)
            .into_iter()
            .map(|r| (r.room, r.in_now))
            .collect()
    };
    let read_roster_opt =
        |env: &mut Env, who: &Device, of: Id, place: Place| -> Option<ScopeRoster> {
            let q = ScopeRosterQuery {
                of,
                within: Window::ALWAYS,
                labels: false,
            };
            let (raw, _) = env.device_done(who, READ_ROSTER, &q, place);
            decode(&raw)
        };

    // (a) Open ONLY read_roster: read_roster(r_out) is Some, read_rooms omits r_out (NOT a union!),
    // private thread stays None, and all write verbs stay closed.
    let g_roster = env.give(
        Holder::person(nora.id),
        None,
        &[power_of(&READ_ROSTER)],
        GrantKind::Ordinary,
    );
    assert!(read_roster_opt(env, nora, r_out, vault_place()).is_some());
    assert!(
        !read_rooms_ids(env, nora, vault_place()).contains_key(&r_out),
        "read_roster opening must NOT widen read_rooms (no visibility union)"
    );
    assert_eq!(
        read_roster_opt(env, nora, thread_out, vault_place()),
        None,
        "thread privacy holds under read_roster Grant"
    );
    assert_refused(
        env.device_call(
            nora,
            ADD_TO_ROOM,
            &RoomAdd {
                room: r_out,
                who: iris.id.0,
                history: History::FromNow,
                role: None,
            },
            p_out,
            None,
        ),
        &core_gate::words::OPENING_REQUIRED,
        "read_roster does not open add_to_room",
    );
    env.take_back(g_roster);

    // (b) Open ONLY read_rooms: read_rooms includes r_out (in_now: false), read_roster(r_out) is
    // None (NOT a union!), private thread never appears in read_rooms.
    let g_rooms = env.give(
        Holder::person(nora.id),
        None,
        &[power_of(&READ_ROOMS)],
        GrantKind::Ordinary,
    );
    let listed = read_rooms_ids(env, nora, vault_place());
    assert_eq!(listed.get(&r_in), Some(&true));
    assert_eq!(listed.get(&r_out), Some(&false));
    assert!(!listed.contains_key(&thread_out));
    assert_eq!(
        read_roster_opt(env, nora, r_out, vault_place()),
        None,
        "read_rooms opening must NOT widen read_roster (no visibility union)"
    );
    assert_refused(
        env.device_call(
            nora,
            LINK_ROOM_PROJECT,
            &LinkRoomProject {
                room: r_out,
                project: proj.0,
            },
            p_out,
            None,
        ),
        &core_gate::words::OPENING_REQUIRED,
        "read_rooms does not open link_room_project",
    );

    // (c) Open BOTH read_rooms and read_roster: visible room set matches individually visible
    // rosters at both vault_place and narrower room places.
    let g_roster2 = env.give(
        Holder::person(nora.id),
        None,
        &[power_of(&READ_ROSTER)],
        GrantKind::Ordinary,
    );
    for place in [vault_place(), p_out, p_in] {
        let listed_at = read_rooms_ids(env, nora, place);
        for &room in &[r_in, r_out] {
            let individual = read_roster_opt(env, nora, room, place);
            assert_eq!(
                listed_at.contains_key(&room),
                individual.is_some(),
                "visible room set must match individual roster visibility at {place:?}"
            );
            if let Some(roster) = individual {
                let in_now = roster
                    .members
                    .iter()
                    .any(|m| m.who == nora.id.0 && m.in_now);
                assert_eq!(listed_at.get(&room), Some(&in_now));
            }
        }
    }
    // Out-of-place check even when both are open.
    assert_eq!(read_roster_opt(env, nora, r_out, p_in), None);
    assert!(!read_rooms_ids(env, nora, p_in).contains_key(&r_out));

    // (d) Sibling separation among write verbs: open add_to_room alone -> all other 9 stay closed.
    env.take_back(g_rooms);
    env.take_back(g_roster2);
    let g_add_room = env.give(
        Holder::person(nora.id),
        None,
        &[power_of(&ADD_TO_ROOM)],
        GrantKind::Ordinary,
    );
    assert_eq!(read_roster_opt(env, nora, r_out, vault_place()), None);
    assert!(!read_rooms_ids(env, nora, vault_place()).contains_key(&r_out));
    assert_refused(
        env.device_call(
            nora,
            SET_ROOM_ROLE,
            &RoomRole {
                room: r_out,
                who: hana.id.0,
                role: room_roles::MEMBER,
            },
            p_out,
            None,
        ),
        &core_gate::words::OPENING_REQUIRED,
        "add_to_room does not open set_room_role",
    );
    assert_refused(
        env.device_call(
            nora,
            REMOVE_FROM_ROOM,
            &RoomMember {
                room: r_out,
                who: hana.id.0,
            },
            p_out,
            None,
        ),
        &core_gate::words::OPENING_REQUIRED,
        "add_to_room does not open remove_from_room",
    );
    assert_refused(
        env.device_call(nora, START_THREAD, &r_out, room_place("sib-t"), None),
        &core_gate::words::OPENING_REQUIRED,
        "add_to_room does not open start_thread",
    );
    assert_refused(
        env.device_call(
            nora,
            ADD_TO_THREAD,
            &ThreadAdd {
                thread: thread_out,
                who: iris.id.0,
                history: History::FromNow,
            },
            tp_out,
            None,
        ),
        &core_gate::words::OPENING_REQUIRED,
        "add_to_room does not open add_to_thread",
    );
    assert_refused(
        env.device_call(
            nora,
            REMOVE_FROM_THREAD,
            &ThreadMember {
                thread: thread_out,
                who: hana.id.0,
            },
            tp_out,
            None,
        ),
        &core_gate::words::OPENING_REQUIRED,
        "add_to_room does not open remove_from_thread",
    );
    assert_refused(
        env.device_call(
            nora,
            LINK_ROOM_PROJECT,
            &LinkRoomProject {
                room: r_out,
                project: proj.0,
            },
            p_out,
            None,
        ),
        &core_gate::words::OPENING_REQUIRED,
        "add_to_room does not open link_room_project",
    );
    assert_refused(
        env.device_call(
            nora,
            GIVE_CONTACT_SCOPE,
            &ContactSights {
                contact: id("sib-contact"),
                sights: Vec::new(),
            },
            vault_place(),
            None,
        ),
        &core_gate::words::OPENING_REQUIRED,
        "add_to_room does not open give_contact_scope",
    );
    env.take_back(g_add_room);

    // (e) Nested pack call isolation.
    env.give(
        pack_holder(&PACK),
        None,
        &[powers::READ, powers::WORK, powers::GIVE],
        GrantKind::Ordinary,
    );
    let g_nora_nested = env.give(
        Holder::person(nora.id),
        None,
        &[
            VERB_NESTED_ROSTER,
            VERB_NESTED_ROOMS,
            VERB_NESTED_CONTACT,
            VERB_NESTED_ADD_ROOM,
            VERB_NESTED_LINK_ROOM,
            VERB_NESTED_SET_ROLE,
            VERB_NESTED_REMOVE_ROOM,
            VERB_NESTED_START_THREAD,
            VERB_NESTED_ADD_THREAD,
            VERB_NESTED_REMOVE_THREAD,
            power_of(&READ_ROSTER),
            power_of(&READ_ROOMS),
            power_of(&GIVE_CONTACT_SCOPE),
            power_of(&ADD_TO_ROOM),
            power_of(&LINK_ROOM_PROJECT),
            power_of(&SET_ROOM_ROLE),
            power_of(&REMOVE_FROM_ROOM),
            power_of(&START_THREAD),
            power_of(&ADD_TO_THREAD),
            power_of(&REMOVE_FROM_THREAD),
        ],
        GrantKind::Ordinary,
    );
    let nested_room_before = env.stored_room(r_out).to_bytes();
    let nested_thread_before = env.stored_thread(thread_out).to_bytes();
    assert_eq!(linked_project(&env.gate.store.snapshot(), r_out), None);
    assert_eq!(
        env.stored_room(r_out).role_of(&hana.id.0),
        Some(room_roles::OWNER)
    );
    assert_eq!(env.stored_room(r_out).state_of(&hana.id.0), RoomState::In);
    assert_eq!(
        env.stored_room(r_out).state_of(&iris.id.0),
        RoomState::NotIn
    );
    assert_eq!(
        env.stored_thread(thread_out).state_of(&hana.id.0),
        ThreadState::In
    );
    assert_eq!(
        env.stored_thread(thread_out).state_of(&iris.id.0),
        ThreadState::NotIn
    );
    let q_out = ScopeRosterQuery {
        of: r_out,
        within: Window::ALWAYS,
        labels: false,
    };
    let q_in = ScopeRosterQuery {
        of: r_in,
        within: Window::ALWAYS,
        labels: false,
    };
    // While K = false, nested Owner and nested Named-Grant calls stay closed for privileged reads/writes.
    let (raw_owner_nested_roster, _) = env.owner_done(VERB_NESTED_ROSTER, &q_out, vault_place());
    assert_eq!(
        decode::<Option<ScopeRoster>>(&raw_owner_nested_roster),
        None,
        "nested Owner read_roster stays closed while K = false"
    );
    let (raw_owner_nested_rooms, _) = env.owner_done(VERB_NESTED_ROOMS, &Nothing, vault_place());
    assert!(
        !decode::<Vec<ScopeRoom>>(&raw_owner_nested_rooms)
            .iter()
            .any(|r| r.room == r_out),
        "nested Owner read_rooms stays closed while K = false"
    );
    assert_refused(
        env.owner_call(
            VERB_NESTED_CONTACT,
            &ContactSights {
                contact: id("nested-c"),
                sights: Vec::new(),
            },
            vault_place(),
        ),
        &scope_words::NOT_THE_OWNER,
        "nested Owner give_contact_scope stays closed",
    );
    let (raw_nora_nested_roster, _) =
        env.device_done(nora, VERB_NESTED_ROSTER, &q_out, vault_place());
    assert_eq!(
        decode::<Option<ScopeRoster>>(&raw_nora_nested_roster),
        None,
        "nested Named-Grant read_roster stays closed while K = false"
    );
    let (raw_nora_nested_rooms, _) =
        env.device_done(nora, VERB_NESTED_ROOMS, &Nothing, vault_place());
    let nora_nested_rooms: Vec<ScopeRoom> = decode(&raw_nora_nested_rooms);
    assert!(
        nora_nested_rooms.iter().any(|r| r.room == r_in && r.in_now),
        "ordinary member nested read_rooms still works"
    );
    assert!(
        !nora_nested_rooms.iter().any(|r| r.room == r_out),
        "nested Named-Grant read_rooms must not show outside room"
    );
    let (raw_nora_nested_in, _) = env.device_done(nora, VERB_NESTED_ROSTER, &q_in, vault_place());
    assert!(
        decode::<Option<ScopeRoster>>(&raw_nora_nested_in).is_some(),
        "ordinary member nested read_roster still works"
    );
    assert_refused(
        env.device_call(
            nora,
            VERB_NESTED_CONTACT,
            &ContactSights {
                contact: id("nested-c2"),
                sights: Vec::new(),
            },
            vault_place(),
            None,
        ),
        &scope_words::NOT_THE_OWNER,
        "nested Named-Grant give_contact_scope stays closed",
    );
    assert_refused(
        env.device_call(
            nora,
            VERB_NESTED_ADD_ROOM,
            &RoomAdd {
                room: r_out,
                who: iris.id.0,
                history: History::FromNow,
                role: None,
            },
            p_out,
            None,
        ),
        &scope_words::NOT_A_MEMBER,
        "nested Named-Grant add_to_room stays closed",
    );
    assert_eq!(
        env.stored_room(r_out).state_of(&iris.id.0),
        RoomState::NotIn
    );
    assert_eq!(env.stored_room(r_out).to_bytes(), nested_room_before);

    // All six remaining Scope write verbs stay closed nested for both Owner (Direct) and Nora
    // (Named Grant) and leave persisted target state unchanged.
    for (who_label, as_owner) in [("nested Owner", true), ("nested Named-Grant", false)] {
        let link_args = LinkRoomProject {
            room: r_out,
            project: proj.0,
        };
        let ans = if as_owner {
            env.owner_call(VERB_NESTED_LINK_ROOM, &link_args, p_out)
        } else {
            env.device_call(nora, VERB_NESTED_LINK_ROOM, &link_args, p_out, None)
        };
        assert_refused(
            ans,
            &scope_words::NOT_THE_OWNER,
            &format!("{who_label} link_room_project stays closed"),
        );
        assert_eq!(linked_project(&env.gate.store.snapshot(), r_out), None);

        let role_args = RoomRole {
            room: r_out,
            who: hana.id.0,
            role: room_roles::MEMBER,
        };
        let ans = if as_owner {
            env.owner_call(VERB_NESTED_SET_ROLE, &role_args, p_out)
        } else {
            env.device_call(nora, VERB_NESTED_SET_ROLE, &role_args, p_out, None)
        };
        assert_refused(
            ans,
            &scope_words::NOT_A_MEMBER,
            &format!("{who_label} set_room_role stays closed"),
        );
        assert_eq!(
            env.stored_room(r_out).role_of(&hana.id.0),
            Some(room_roles::OWNER)
        );
        assert_eq!(env.stored_room(r_out).to_bytes(), nested_room_before);

        let rem_room_args = RoomMember {
            room: r_out,
            who: hana.id.0,
        };
        let ans = if as_owner {
            env.owner_call(VERB_NESTED_REMOVE_ROOM, &rem_room_args, p_out)
        } else {
            env.device_call(nora, VERB_NESTED_REMOVE_ROOM, &rem_room_args, p_out, None)
        };
        assert_refused(
            ans,
            &scope_words::NOT_A_MEMBER,
            &format!("{who_label} remove_from_room stays closed"),
        );
        assert_eq!(env.stored_room(r_out).state_of(&hana.id.0), RoomState::In);
        assert_eq!(env.stored_room(r_out).to_bytes(), nested_room_before);

        let before_threads = env.thread_rows();
        let tp_nested = room_place(&format!("nested-start-thread-{who_label}"));
        let ans = if as_owner {
            env.owner_call(VERB_NESTED_START_THREAD, &r_out, tp_nested)
        } else {
            env.device_call(nora, VERB_NESTED_START_THREAD, &r_out, tp_nested, None)
        };
        assert_refused(
            ans,
            &scope_words::NOT_A_MEMBER,
            &format!("{who_label} start_thread stays closed"),
        );
        assert_eq!(env.thread_rows(), before_threads);

        let add_thread_args = ThreadAdd {
            thread: thread_out,
            who: iris.id.0,
            history: History::Full,
        };
        let ans = if as_owner {
            env.owner_call(VERB_NESTED_ADD_THREAD, &add_thread_args, tp_out)
        } else {
            env.device_call(nora, VERB_NESTED_ADD_THREAD, &add_thread_args, tp_out, None)
        };
        assert_refused(
            ans,
            &scope_words::NOT_A_MEMBER,
            &format!("{who_label} add_to_thread stays closed"),
        );
        assert_eq!(
            env.stored_thread(thread_out).state_of(&iris.id.0),
            ThreadState::NotIn
        );
        assert_eq!(
            env.stored_thread(thread_out).to_bytes(),
            nested_thread_before
        );

        let rem_thread_args = ThreadMember {
            thread: thread_out,
            who: hana.id.0,
        };
        let ans = if as_owner {
            env.owner_call(VERB_NESTED_REMOVE_THREAD, &rem_thread_args, tp_out)
        } else {
            env.device_call(
                nora,
                VERB_NESTED_REMOVE_THREAD,
                &rem_thread_args,
                tp_out,
                None,
            )
        };
        assert_refused(
            ans,
            &scope_words::NOT_A_MEMBER,
            &format!("{who_label} remove_from_thread stays closed"),
        );
        assert_eq!(
            env.stored_thread(thread_out).state_of(&hana.id.0),
            ThreadState::In
        );
        assert_eq!(
            env.stored_thread(thread_out).to_bytes(),
            nested_thread_before
        );
    }
    // Acting for another holder (`for_whom != actor`) never carries direct opening.
    let for_other = env.device_call(
        nora,
        READ_ROSTER,
        &q_out,
        vault_place(),
        Some(Holder::person(hana.id)),
    );
    if let CallAnswer::Done { output, .. } = for_other {
        assert_eq!(decode::<Option<ScopeRoster>>(&output), None);
    }

    // Under K = true (`SettingOpen`), nested read_roster / read_rooms open once ordinary powers stand.
    env.owner_set_key(key_of(&READ_ROSTER), Value::Bool(true));
    let (raw_nora_set_roster, _) = env.device_done(nora, VERB_NESTED_ROSTER, &q_out, vault_place());
    assert!(decode::<Option<ScopeRoster>>(&raw_nora_set_roster).is_some());
    // Still preserves thread privacy under SettingOpen!
    let (raw_nora_set_thread, _) = env.device_done(
        nora,
        VERB_NESTED_ROSTER,
        &ScopeRosterQuery {
            of: thread_out,
            within: Window::ALWAYS,
            labels: false,
        },
        vault_place(),
    );
    assert_eq!(decode::<Option<ScopeRoster>>(&raw_nora_set_thread), None);
    env.owner_set_key(key_of(&READ_ROSTER), Value::Bool(false));

    env.take_back(g_nora_nested);
}

/// Checks member/Admin alternatives, place & history rules, agent actor-kind rules, direct
/// signer-grade preservation for an Owner on a device key, place-scoped Grants, and raw fold/replay.
fn check_boundaries_and_replay(
    env: &mut Env,
    nora: &Device,
    hana: &Device,
    sora: &Device,
    iris: &Device,
) {
    // 1. Vault Admin alternative on private threads: FromNow & Remove succeed closed (no opening
    // slot); Full refused closed (`FULL_HISTORY_FROM_OUTSIDE`), then succeeds once opened!
    let admin = env.invite_person("Devon", PersonKind::Human);
    env.give(
        Holder::person(admin.id),
        Some(roles::ADMIN),
        &[powers::READ, powers::WORK],
        GrantKind::Ordinary,
    );
    let p_room = room_place("bound-admin-room");
    let room = env.make_room_as(hana, p_room);
    let tp = room_place("bound-admin-thread");
    let (raw_t, _) = env.device_done(hana, START_THREAD, &room, tp);
    let thread: Id = decode(&raw_t);

    let (raw_from_now, rec_admin) = env.device_done(
        &admin,
        ADD_TO_THREAD,
        &ThreadAdd {
            thread,
            who: sora.id.0,
            history: History::FromNow,
        },
        tp,
    );
    assert!(matches!(
        decode::<ThreadSeen>(&raw_from_now),
        ThreadSeen::FromOutside { members: 2, .. }
    ));
    assert_stored_receipt(env, &rec_admin, admin.id, &ADD_TO_THREAD, None, false);

    assert_refused(
        env.device_call(
            &admin,
            ADD_TO_THREAD,
            &ThreadAdd {
                thread,
                who: iris.id.0,
                history: History::Full,
            },
            tp,
            None,
        ),
        &core_gate::words::OPENING_REQUIRED,
        "Admin cannot hand Full history from outside while closed",
    );
    let g_admin_open = env.give(
        Holder::person(admin.id),
        None,
        &[power_of(&ADD_TO_THREAD)],
        GrantKind::Ordinary,
    );
    let (raw_full, rec_full) = env.device_done(
        &admin,
        ADD_TO_THREAD,
        &ThreadAdd {
            thread,
            who: iris.id.0,
            history: History::Full,
        },
        tp,
    );
    assert!(matches!(
        decode::<ThreadSeen>(&raw_full),
        ThreadSeen::FromOutside { members: 3, .. }
    ));
    assert_stored_receipt(
        env,
        &rec_full,
        admin.id,
        &ADD_TO_THREAD,
        Some(g_admin_open.0),
        false,
    );
    env.take_back(g_admin_open);

    // Admin still removes from thread closed with no opening slot.
    let (_, rec_rem) = env.device_done(
        &admin,
        REMOVE_FROM_THREAD,
        &ThreadMember {
            thread,
            who: sora.id.0,
        },
        tp,
    );
    assert_stored_receipt(env, &rec_rem, admin.id, &REMOVE_FROM_THREAD, None, false);

    // 2. Room member starting a thread records no opening slot even while start_thread is open.
    env.owner_set_key(key_of(&START_THREAD), Value::Bool(true));
    let tp_member = room_place("bound-member-thread");
    let (_, rec_member_start) = env.device_done(hana, START_THREAD, &room, tp_member);
    assert_stored_receipt(env, &rec_member_start, hana.id, &START_THREAD, None, false);
    // Thread place overlapping room place stays refused even while start_thread is open!
    let overlap_place = Place {
        facet: Axis::One(id("overlap")),
        ..p_room
    };
    assert_refused(
        env.device_call(nora, START_THREAD, &room, overlap_place, None),
        &scope_words::THREAD_PLACE_IN_ROOM,
        "thread place overlapping room stays refused when opened",
    );
    env.owner_set_key(key_of(&START_THREAD), Value::Bool(false));

    // 3. Place-scoped opening Grant (`Reach::At(p_a)`) opens room A live & on reopen, stays closed
    // for room B; and out-of-place calls stay refused (`gate.outside_the_place`).
    let p_a = room_place("bound-place-a");
    let p_b = room_place("bound-place-b");
    let room_a = env.make_room_as(hana, p_a);
    let room_b = env.make_room_as(hana, p_b);
    let g_place_a = env.give_at(
        Holder::person(nora.id),
        None,
        &[power_of(&ADD_TO_ROOM)],
        Reach::At(p_a),
        GrantKind::Ordinary,
    );
    let (_, rec_place_a) = env.device_done(
        nora,
        ADD_TO_ROOM,
        &RoomAdd {
            room: room_a,
            who: sora.id.0,
            history: History::FromNow,
            role: None,
        },
        p_a,
    );
    assert_stored_receipt(
        env,
        &rec_place_a,
        nora.id,
        &ADD_TO_ROOM,
        Some(g_place_a.0),
        false,
    );
    assert_eq!(env.stored_room(room_a).state_of(&sora.id.0), RoomState::In);
    assert_refused(
        env.device_call(
            nora,
            ADD_TO_ROOM,
            &RoomAdd {
                room: room_b,
                who: sora.id.0,
                history: History::FromNow,
                role: None,
            },
            p_b,
            None,
        ),
        &core_gate::words::OPENING_REQUIRED,
        "place-scoped Grant for room A must not open room B",
    );
    assert_refused(
        env.device_call(
            nora,
            ADD_TO_ROOM,
            &RoomAdd {
                room: room_a,
                who: iris.id.0,
                history: History::FromNow,
                role: None,
            },
            p_b,
            None,
        ),
        &Name::new("gate.outside_the_place"),
        "out-of-place add_to_room stays refused",
    );
    env.take_back(g_place_a);

    // 4. Direct signer-grade rule: second Owner `Mina` on a device key (not owner-grade!) can read
    // outside rooms via read_roster/read_rooms, but stays refused on signed writes & contact scope
    // BOTH when K = false AND when K = true.
    let mina = env.invite_person("Mina", PersonKind::Human);
    env.make_owner(mina.id);
    assert!(is_owner(
        mina.id,
        &env.gate.folded.grant,
        &env.gate.folded.people
    ));
    let (raw_mina_r, _) = env.device_done(
        &mina,
        READ_ROSTER,
        &ScopeRosterQuery {
            of: room_b,
            within: Window::ALWAYS,
            labels: false,
        },
        vault_place(),
    );
    assert!(
        decode::<Option<ScopeRoster>>(&raw_mina_r).is_some(),
        "Owner on device key still reads room rosters"
    );
    let proj_d = env.make_project("DirectGradeProj", hana.id);
    for setting_on in [false, true] {
        env.owner_set_key(key_of(&LINK_ROOM_PROJECT), Value::Bool(setting_on));
        env.owner_set_key(key_of(&ADD_TO_ROOM), Value::Bool(setting_on));
        env.owner_set_key(key_of(&GIVE_CONTACT_SCOPE), Value::Bool(setting_on));
        assert_refused(
            env.device_call(
                &mina,
                LINK_ROOM_PROJECT,
                &LinkRoomProject {
                    room: room_b,
                    project: proj_d.0,
                },
                p_b,
                None,
            ),
            &scope_words::NOT_THE_OWNER,
            "Owner on device key cannot link room",
        );
        assert_refused(
            env.device_call(
                &mina,
                ADD_TO_ROOM,
                &RoomAdd {
                    room: room_b,
                    who: iris.id.0,
                    history: History::FromNow,
                    role: None,
                },
                p_b,
                None,
            ),
            &scope_words::NOT_A_MEMBER,
            "Owner on device key cannot add_to_room from outside",
        );
        assert_refused(
            env.device_call(
                &mina,
                GIVE_CONTACT_SCOPE,
                &ContactSights {
                    contact: id("mina-device-contact"),
                    sights: Vec::new(),
                },
                vault_place(),
                None,
            ),
            &scope_words::NOT_THE_OWNER,
            "Owner on device key cannot give_contact_scope",
        );
    }
    // Also verify raw ACT_ROOM_LINKED signed by Mina's device key while K = true counts for nothing!
    env.owner_set_key(key_of(&LINK_ROOM_PROJECT), Value::Bool(true));
    let mina_raw_link = env.sign_raw(
        &mina.keys,
        &mina.key,
        ACT_ROOM_LINKED,
        head_payload(&LinkRoomProject {
            room: room_b,
            project: proj_d.0,
        }),
        None,
    );
    assert_eq!(
        env.receive_act(mina_raw_link),
        Verdict::CountsForNothing(scope_words::NOT_THE_OWNER),
        "raw link signed by Owner's device key stays refused on replay even when K = true"
    );
    env.owner_set_key(key_of(&LINK_ROOM_PROJECT), Value::Bool(false));
    env.owner_set_key(key_of(&ADD_TO_ROOM), Value::Bool(false));
    env.owner_set_key(key_of(&GIVE_CONTACT_SCOPE), Value::Bool(false));

    // Demote Mina so single-owner Setting confirmations stay fast below.
    let mina_owner_grant = env
        .gate
        .folded
        .grant
        .standing_of(&Holder::person(mina.id))
        .into_iter()
        .find(|g| is_owner_grant(g))
        .expect("mina owner grant")
        .id;
    env.take_back(mina_owner_grant);

    // 5. Agent actor-kind & Check-in rules.
    let scout = env.invite_person("Scout", PersonKind::Agent);
    env.give(
        Holder::person(scout.id),
        None,
        &[powers::READ, powers::WORK, powers::GIVE],
        GrantKind::Ordinary,
    );
    let g_scout_all = env.give(
        Holder::person(scout.id),
        None,
        &[
            power_of(&READ_ROSTER),
            power_of(&READ_ROOMS),
            power_of(&LINK_ROOM_PROJECT),
            power_of(&ADD_TO_ROOM),
            power_of(&SET_ROOM_ROLE),
            power_of(&REMOVE_FROM_ROOM),
            power_of(&START_THREAD),
            power_of(&ADD_TO_THREAD),
            power_of(&REMOVE_FROM_THREAD),
            power_of(&GIVE_CONTACT_SCOPE),
        ],
        GrantKind::Ordinary,
    );
    // Agent reads room & rooms.
    let (raw_sr, rec_sr) = env.device_done(
        &scout,
        READ_ROSTER,
        &ScopeRosterQuery {
            of: room_b,
            within: Window::ALWAYS,
            labels: false,
        },
        vault_place(),
    );
    assert!(decode::<Option<ScopeRoster>>(&raw_sr).is_some());
    assert_stored_receipt(
        env,
        &rec_sr,
        scout.id,
        &READ_ROSTER,
        Some(g_scout_all.0),
        false,
    );

    // Agent adds another human with FromNow; STILL cannot add itself (`AGENT_NEVER_JOINS_ALONE`)!
    let (_, rec_sadd) = env.device_done(
        &scout,
        ADD_TO_ROOM,
        &RoomAdd {
            room: room_b,
            who: iris.id.0,
            history: History::FromNow,
            role: None,
        },
        p_b,
    );
    assert_stored_receipt(
        env,
        &rec_sadd,
        scout.id,
        &ADD_TO_ROOM,
        Some(g_scout_all.0),
        false,
    );
    assert_eq!(env.stored_room(room_b).state_of(&iris.id.0), RoomState::In);
    assert_refused(
        env.device_call(
            &scout,
            ADD_TO_ROOM,
            &RoomAdd {
                room: room_b,
                who: scout.id.0,
                history: History::FromNow,
                role: None,
            },
            p_b,
            None,
        ),
        &scope_words::AGENT_NEVER_JOINS_ALONE,
        "agent still cannot add itself even when add_to_room is open",
    );
    // Agent adding with Full history still hits guarded `WORLD_WIDENING` Check-in hold / preflight.
    let full_agent = env.device_call(
        &scout,
        ADD_TO_ROOM,
        &RoomAdd {
            room: room_b,
            who: sora.id.0,
            history: History::Full,
            role: None,
        },
        p_b,
        None,
    );
    assert!(
        !matches!(full_agent, CallAnswer::Done { .. }),
        "agent add with Full history must not skip guarded WORLD_WIDENING check: {full_agent:?}"
    );
    // Agent sets role & removes from room.
    env.device_done(
        &scout,
        SET_ROOM_ROLE,
        &RoomRole {
            room: room_b,
            who: iris.id.0,
            role: room_roles::ADMIN,
        },
        p_b,
    );
    assert_eq!(
        env.stored_room(room_b).role_of(&iris.id.0),
        Some(room_roles::ADMIN)
    );
    env.device_done(
        &scout,
        REMOVE_FROM_ROOM,
        &RoomMember {
            room: room_b,
            who: iris.id.0,
        },
        p_b,
    );
    assert_eq!(env.stored_room(room_b).state_of(&iris.id.0), RoomState::Out);

    // Agent STILL refused `scope.link_room_project` BOTH live AND on raw replay (even with Grant + K = true)!
    env.owner_set_key(key_of(&LINK_ROOM_PROJECT), Value::Bool(true));
    assert_refused(
        env.device_call(
            &scout,
            LINK_ROOM_PROJECT,
            &LinkRoomProject {
                room: room_b,
                project: proj_d.0,
            },
            p_b,
            None,
        ),
        &scope_words::NOT_THE_OWNER,
        "agent cannot link_room_project live even when open",
    );
    let agent_raw_link = env.sign_raw(
        &scout.keys,
        &scout.key,
        ACT_ROOM_LINKED,
        head_payload(&LinkRoomProject {
            room: room_b,
            project: proj_d.0,
        }),
        None,
    );
    assert_eq!(
        env.receive_act(agent_raw_link),
        Verdict::CountsForNothing(scope_words::NOT_THE_OWNER),
        "Link requires a human also on replay (acts.rs:244)"
    );
    assert_eq!(linked_project(&env.gate.store.snapshot(), room_b), None);
    env.owner_set_key(key_of(&LINK_ROOM_PROJECT), Value::Bool(false));
    env.take_back(g_scout_all);

    // 6. Independent signed-act replay/fold checks: no upgrading all Mover actions!
    // Give Nora ONLY `scope.owner_open.add_to_room` and verify forged sibling acts count for nothing.
    let g_only_add = env.give(
        Holder::person(nora.id),
        None,
        &[power_of(&ADD_TO_ROOM)],
        GrantKind::Ordinary,
    );
    let nora_actor = Actor {
        who: nora.id.0,
        kind: ActorKind::Human,
    };
    let rb = env.stored_room(room_b);
    let forged_role = rb
        .set_role_by(
            &nora_actor,
            VaultStanding::Owner,
            hana.id.0,
            room_roles::MEMBER,
            Moment(env.clock + 50),
        )
        .expect("forged role line");
    let raw_role = env.sign_raw(
        &nora.keys,
        &nora.key,
        ACT_ROOM_LINE,
        line_payload(room_b, &forged_role.line),
        None,
    );
    assert_eq!(
        env.receive_act(raw_role),
        Verdict::CountsForNothing(scope_words::NOT_A_MEMBER),
        "add_to_room opening must not fold SetRole line"
    );

    let forged_remove = rb
        .remove_by(
            &nora_actor,
            VaultStanding::Owner,
            hana.id.0,
            Moment(env.clock + 50),
        )
        .expect("forged remove line");
    let raw_remove = env.sign_raw(
        &nora.keys,
        &nora.key,
        ACT_ROOM_LINE,
        line_payload(room_b, &forged_remove.line),
        None,
    );
    assert_eq!(
        env.receive_act(raw_remove),
        Verdict::CountsForNothing(scope_words::NOT_A_MEMBER),
        "add_to_room opening must not fold Remove line"
    );

    let forged_erase = rb.erase(hana.id.0, nora.id.0, Moment(env.clock + 50));
    let raw_erase = env.sign_raw(
        &nora.keys,
        &nora.key,
        ACT_ROOM_LINE,
        line_payload(room_b, &forged_erase.line),
        None,
    );
    assert_eq!(
        env.receive_act(raw_erase),
        Verdict::CountsForNothing(scope_words::ERASURE_UNPROVED),
        "add_to_room opening must not fold Erase line"
    );

    let raw_link = env.sign_raw(
        &nora.keys,
        &nora.key,
        ACT_ROOM_LINKED,
        head_payload(&LinkRoomProject {
            room: room_b,
            project: proj_d.0,
        }),
        None,
    );
    assert_eq!(
        env.receive_act(raw_link),
        Verdict::CountsForNothing(scope_words::NOT_THE_OWNER),
        "add_to_room opening must not fold ACT_ROOM_LINKED"
    );

    let forged_start = PrivateThread::start_in(
        &rb,
        room_place("forged-start-tp"),
        &nora_actor,
        VaultStanding::Owner,
        Moment(env.clock + 50),
    )
    .expect("forged start");
    let raw_start = env.sign_raw(
        &nora.keys,
        &nora.key,
        ACT_THREAD_STARTED,
        head_payload(&forged_start.roster),
        None,
    );
    assert_eq!(
        env.receive_act(raw_start),
        Verdict::CountsForNothing(scope_words::NOT_A_MEMBER),
        "add_to_room opening must not fold ACT_THREAD_STARTED"
    );
    env.take_back(g_only_add);

    // Revoked Grant: raw Add line signed by Nora after take-back counts for nothing.
    let rb_after = env.stored_room(room_b);
    let forged_add = rb_after
        .add_by(
            &nora_actor,
            VaultStanding::Owner,
            sora.id.0,
            History::FromNow,
            None,
            Moment(env.clock + 50),
        )
        .expect("forged add line");
    let raw_add_revoked = env.sign_raw(
        &nora.keys,
        &nora.key,
        ACT_ROOM_LINE,
        line_payload(room_b, &forged_add.line),
        None,
    );
    assert_eq!(
        env.receive_act(raw_add_revoked),
        Verdict::CountsForNothing(scope_words::NOT_A_MEMBER),
        "revoked add_to_room opening must not fold ACT_ROOM_LINE Add"
    );

    // Give Nora ONLY `scope.owner_open.add_to_thread` -> forged Remove on thread counts for nothing.
    let g_only_t_add = env.give(
        Holder::person(nora.id),
        None,
        &[power_of(&ADD_TO_THREAD)],
        GrantKind::Ordinary,
    );
    let th = env.stored_thread(thread);
    let forged_t_rem = th
        .remove_by(
            &nora_actor,
            VaultStanding::Owner,
            iris.id.0,
            Moment(env.clock + 50),
        )
        .expect("forged thread remove");
    let raw_t_rem = env.sign_raw(
        &nora.keys,
        &nora.key,
        ACT_THREAD_LINE,
        line_payload(thread, &forged_t_rem.line),
        None,
    );
    assert_eq!(
        env.receive_act(raw_t_rem),
        Verdict::CountsForNothing(scope_words::NOT_A_MEMBER),
        "add_to_thread opening must not fold Remove on thread"
    );
    env.take_back(g_only_t_add);

    // Actor-bearing act (`actor: Some(nora)`) stays refused even while K = true.
    env.owner_set_key(key_of(&ADD_TO_ROOM), Value::Bool(true));
    let actor_bearing = env.sign_raw(
        &nora.keys,
        &nora.key,
        ACT_ROOM_LINE,
        line_payload(room_b, &forged_add.line),
        Some(nora.id.0),
    );
    assert_eq!(
        env.receive_act(actor_bearing),
        Verdict::CountsForNothing(scope_words::NOT_A_MEMBER),
        "actor-bearing act must never inherit SettingOpen in fold_scope"
    );
    env.owner_set_key(key_of(&ADD_TO_ROOM), Value::Bool(false));
}

/// Checks one-machine (`Start::NoRootYet`) mode for reads, writes, contact row, and link refusal.
fn check_unrooted_mode() {
    let mut env = Env::open_with(Start::NoRootYet);
    let nora = env.invite_person("NoraLocal", PersonKind::Human);
    let hana = env.invite_person("HanaLocal", PersonKind::Human);
    let sora = env.invite_person("SoraLocal", PersonKind::Human);
    for who in [nora.id, hana.id] {
        env.give(
            Holder::person(who),
            None,
            &[powers::READ, powers::WORK, powers::GIVE],
            GrantKind::Ordinary,
        );
    }
    let p_out = room_place("local-out");
    let r_out = env.make_room_as(&hana, p_out);

    // Closed read_roster / add_to_room / give_contact_scope.
    let q = ScopeRosterQuery {
        of: r_out,
        within: Window::ALWAYS,
        labels: false,
    };
    let (raw_closed, _) = env.device_done(&nora, READ_ROSTER, &q, vault_place());
    assert_eq!(decode::<Option<ScopeRoster>>(&raw_closed), None);

    // Named Grant opens read_roster, add_to_room, and give_contact_scope in unrooted mode.
    let g = env.give(
        Holder::person(nora.id),
        None,
        &[
            power_of(&READ_ROSTER),
            power_of(&ADD_TO_ROOM),
            power_of(&GIVE_CONTACT_SCOPE),
            power_of(&LINK_ROOM_PROJECT),
        ],
        GrantKind::Ordinary,
    );
    let (raw_open, rec_open) = env.device_done(&nora, READ_ROSTER, &q, vault_place());
    assert!(decode::<Option<ScopeRoster>>(&raw_open).is_some());
    assert_stored_receipt(&env, &rec_open, nora.id, &READ_ROSTER, Some(g.0), false);

    let (_, rec_add) = env.device_done(
        &nora,
        ADD_TO_ROOM,
        &RoomAdd {
            room: r_out,
            who: sora.id.0,
            history: History::FromNow,
            role: None,
        },
        p_out,
    );
    assert_eq!(env.stored_room(r_out).state_of(&sora.id.0), RoomState::In);
    assert_stored_receipt(&env, &rec_add, nora.id, &ADD_TO_ROOM, Some(g.0), false);

    let contact = id("local-contact");
    let (_, rec_c) = env.device_done(
        &nora,
        GIVE_CONTACT_SCOPE,
        &ContactSights {
            contact,
            sights: Vec::new(),
        },
        vault_place(),
    );
    assert_eq!(
        env.stored_contact(contact).expect("contact").by(),
        nora.id.0
    );
    assert_stored_receipt(&env, &rec_c, nora.id, &GIVE_CONTACT_SCOPE, Some(g.0), false);

    // link_room_project stays refused in unrooted vault (same as Owner).
    assert_refused(
        env.device_call(
            &nora,
            LINK_ROOM_PROJECT,
            &LinkRoomProject {
                room: r_out,
                project: id("any-project"),
            },
            p_out,
            None,
        ),
        &scope_words::NOT_THE_OWNER,
        "link_room_project requires rooted vault",
    );
    env.take_back(g);

    // SettingOpen in unrooted mode.
    env.owner_set_key(key_of(&READ_ROOMS), Value::Bool(true));
    let (raw_rooms, rec_rooms) = env.device_done(&nora, READ_ROOMS, &Nothing, vault_place());
    assert!(
        decode::<Vec<ScopeRoom>>(&raw_rooms)
            .iter()
            .any(|r| r.room == r_out && !r.in_now)
    );
    assert_stored_receipt(
        &env,
        &rec_rooms,
        nora.id,
        &READ_ROOMS,
        Some(owner_open_setting_basis(&key_of(&READ_ROOMS))),
        false,
    );
}

#[test]
fn owner_key_scope() {
    let mut env = Env::open_with(Start::OwnersKey);
    let nora = env.invite_person("Nora", PersonKind::Human);
    let tarek = env.invite_person("Tarek", PersonKind::Human);
    let lukas = env.invite_person("Lukas", PersonKind::Human);
    let hana = env.invite_person("Hana", PersonKind::Human);
    let sora = env.invite_person("Sora", PersonKind::Human);
    let iris = env.invite_person("Iris", PersonKind::Human);

    for who in [nora.id, tarek.id, lukas.id, hana.id] {
        env.give(
            Holder::person(who),
            None,
            &[powers::READ, powers::WORK, powers::GIVE],
            GrantKind::Ordinary,
        );
    }

    // 0. All 10 risky Setting keys declared properly & risky rules enforced.
    check_setting_declarations(&mut env, &nora);

    // 1..6. Full public matrix across all 10 Scope verbs.
    let ronan = env.invite_person("Ronan", PersonKind::Human);
    check_public_matrix(&mut env, &nora, &tarek, &lukas, &hana, &sora, &iris, &ronan);

    // 7a. Sibling key separation, visible room set vs individual roster law, and nested isolation.
    check_sibling_visibility_and_nested(&mut env, &nora, &hana, &iris);

    // 7b. Member/Admin alternatives, place/history/actor-kind/direct-signer-grade, and raw fold.
    check_boundaries_and_replay(&mut env, &nora, &hana, &sora, &iris);

    // Snapshot every room, thread, link, and contact row, then reopen from disk to prove full
    // deterministic log refold preserves every opened signed act and contact row!
    let before_rooms: BTreeMap<Vec<u8>, Vec<u8>> = env
        .gate
        .store
        .snapshot()
        .scan(&TABLE_ROOM, b"")
        .into_iter()
        .map(|(k, r)| (k, r.body))
        .collect();
    let before_threads: BTreeMap<Vec<u8>, Vec<u8>> = env
        .gate
        .store
        .snapshot()
        .scan(&TABLE_THREAD, b"")
        .into_iter()
        .map(|(k, r)| (k, r.body))
        .collect();
    let before_links: BTreeMap<Vec<u8>, Vec<u8>> = env
        .gate
        .store
        .snapshot()
        .scan(&core_scope::TABLE_ROOM_PROJECT, b"")
        .into_iter()
        .map(|(k, r)| (k, r.body))
        .collect();
    let before_contacts: BTreeMap<Vec<u8>, Vec<u8>> = env
        .gate
        .store
        .snapshot()
        .scan(&TABLE_CONTACT, b"")
        .into_iter()
        .map(|(k, r)| (k, r.body))
        .collect();
    assert!(!before_rooms.is_empty());
    assert!(!before_threads.is_empty());
    assert!(!before_links.is_empty());
    assert!(!before_contacts.is_empty());

    env = env.reopen();
    let after_snap = env.gate.store.snapshot();
    let after_rooms: BTreeMap<Vec<u8>, Vec<u8>> = after_snap
        .scan(&TABLE_ROOM, b"")
        .into_iter()
        .map(|(k, r)| (k, r.body))
        .collect();
    let after_threads: BTreeMap<Vec<u8>, Vec<u8>> = after_snap
        .scan(&TABLE_THREAD, b"")
        .into_iter()
        .map(|(k, r)| (k, r.body))
        .collect();
    let after_links: BTreeMap<Vec<u8>, Vec<u8>> = after_snap
        .scan(&core_scope::TABLE_ROOM_PROJECT, b"")
        .into_iter()
        .map(|(k, r)| (k, r.body))
        .collect();
    let after_contacts: BTreeMap<Vec<u8>, Vec<u8>> = after_snap
        .scan(&TABLE_CONTACT, b"")
        .into_iter()
        .map(|(k, r)| (k, r.body))
        .collect();
    assert_eq!(
        after_rooms, before_rooms,
        "reopen refold preserves all rooms"
    );
    assert_eq!(
        after_threads, before_threads,
        "reopen refold preserves all private threads"
    );
    assert_eq!(
        after_links, before_links,
        "reopen refold preserves all room-project links"
    );
    assert_eq!(
        after_contacts, before_contacts,
        "reopen preserves all contact scope rows"
    );

    // 7c. Unrooted one-machine mode sanity check.
    check_unrooted_mode();
}
mod opening_signal {
    use super::*;
    use core_checkin::{TABLE_ASK, WORK_NOTICE};
    use core_decls::grant::OwnerAccess;
    use core_gate::CoreFacts;
    use core_gate::call::{closed_write, opening_key, read_held};
    use core_gate::core_body::part_a::memory::ERASE;
    use core_gate::core_body::part_b::people::{
        ACCEPT_INVITE, AcceptArgs, AcceptWith, LET_BACK_IN, LetBackInArgs, PUT_OUT, PutOutArgs,
    };
    use core_gate::kinds::{TABLE_HELD, TABLE_RUN_CUT_PENDING};
    use core_gate_read::types::OwnerAccessHandle;
    use core_line::TABLE_HOLD;
    use core_people::acts::PutOutHow;
    use core_scope::ScopeValue;
    use std::cell::{Cell, RefCell};

    #[derive(Debug, PartialEq, Eq)]
    struct WaitCounts {
        asks: usize,
        held: usize,
        run_cut_pending: usize,
        line_holds: usize,
        notices: usize,
    }

    fn wait_counts(env: &Env) -> WaitCounts {
        let snap = env.gate.store.snapshot();
        WaitCounts {
            asks: snap.scan(&TABLE_ASK, b"").len(),
            held: snap.scan(&TABLE_HELD, b"").len(),
            run_cut_pending: snap.scan(&TABLE_RUN_CUT_PENDING, b"").len(),
            line_holds: snap.scan(&TABLE_HOLD, b"").len(),
            notices: snap.markers(&WORK_NOTICE).len(),
        }
    }

    fn assert_zero_wait_delta(before: &WaitCounts, after: &WaitCounts, ctx: &str) {
        assert_eq!(after.asks, before.asks, "{ctx}: zero AskRow");
        assert_eq!(after.held, before.held, "{ctx}: zero HeldAct");
        assert_eq!(
            after.run_cut_pending, before.run_cut_pending,
            "{ctx}: zero run_cut_pending"
        );
        assert_eq!(after.line_holds, before.line_holds, "{ctx}: zero line.hold");
        assert_eq!(after.notices, before.notices, "{ctx}: zero checkin.notice");
    }

    fn set_scope_modes(env: &mut Env, people: &[PersonId], mode: Mode) {
        for &who in people {
            let whom = Whom::Person(who);
            for class in [
                MEMBER_ADD,
                MEMBER_REMOVE,
                REVERSIBLE_WORK,
                WIDEN_OTHERS_GRANT,
            ] {
                let about = Subject::Class(class);
                let author = Author::PolicyHolder(env.owner_id);
                let row = ModeRow {
                    id: mode_row_id(&about, &Reach::Vault, &whom, &author),
                    about,
                    at: Reach::Vault,
                    whom: whom.clone(),
                    mode,
                    author,
                };
                env.owner_done(WRITE_MODE_ROW, &ModeChange::Put(row), vault_place());
            }
        }
    }

    fn assert_opening_required(
        env: &Env,
        ans: CallAnswer,
        verb: &Name,
        expected_actor: Holder,
        before_waits: &WaitCounts,
        ctx: &str,
    ) {
        let CallAnswer::Refused { refusal, receipt } = ans else {
            panic!("{ctx}: expected immediate Refused(gate.opening_required), got {ans:?}");
        };
        let expected_k = owner_open_key(verb.as_str()).expect("keyed scope write");
        assert_eq!(
            refusal.word,
            core_gate::words::OPENING_REQUIRED,
            "{ctx}: wrong refusal word: {refusal:?}"
        );
        assert_eq!(
            refusal.why,
            format!("An Owner opening is required for {expected_k}."),
            "{ctx}: wrong why"
        );
        assert_eq!(
            opening_key(&refusal, verb),
            Some(expected_k),
            "{ctx}: opening_key must return K"
        );
        let rec = receipt.expect("refused receipt must be recorded");
        let stored = read_receipt(&env.gate.store.snapshot(), &rec.id).expect("stored receipt");
        assert_eq!(stored, rec, "{ctx}: stored receipt matches");
        assert_eq!(rec.verb, *verb, "{ctx}: receipt verb");
        assert_eq!(rec.actor, expected_actor, "{ctx}: receipt actor");
        assert_eq!(
            rec.end,
            ReceiptEnd::Refused,
            "{ctx}: receipt end must be Refused"
        );
        assert_eq!(
            rec.word.as_ref(),
            Some(&core_gate::words::OPENING_REQUIRED),
            "{ctx}: receipt word must be gate.opening_required"
        );
        assert_zero_wait_delta(before_waits, &wait_counts(env), ctx);
    }

    fn device_call_with_id<A: Serialize>(
        env: &mut Env,
        who: &Device,
        call: CallId,
        verb: Name,
        args: &A,
        place: Place,
    ) -> CallAnswer {
        let bytes = postcard::to_allocvec(args).expect("encodes");
        let input = env.encoded_input(&verb, bytes, place);
        let t = env.next_time();
        let mut signed: Vec<SignedAct> = Vec::new();
        for _ in 0..8 {
            let req = CallReq {
                call,
                verb: verb.clone(),
                input: input.clone(),
                presented: who.present(&env.gate, call, t),
                for_whom: None,
                place,
            };
            let ans = env.gate.call(req.clone(), t);
            let CallAnswer::Refused { refusal, .. } = &ans else {
                return ans;
            };
            if refusal.word != core_gate::words::SIGN_THIS_FIRST {
                return ans;
            }
            let frames = env.gate.acts_to_sign(call, &req.presented, t);
            assert!(!frames.is_empty(), "SIGN_THIS_FIRST must expose frames");
            for frame in frames {
                if !signed.iter().any(|a| a.body == frame) {
                    let act = SignedAct::sign(frame, &who.keys, &who.key).expect("device signs");
                    signed.push(act);
                }
            }
            env.gate.hand_signed_acts(call, signed.clone());
        }
        panic!("device_call_with_id exceeded signing rounds for {verb}");
    }

    fn approve_held_once(env: &mut Env, held: core_gate::HeldId) {
        let ask_id = {
            let snap = env.gate.store.snapshot();
            read_held(&snap, &held).expect("held act stored").0.ask
        };
        for _ in 0..8 {
            let (ask, _) =
                core_checkin::read_ask(&env.gate.store.snapshot(), ask_id).expect("ask row stored");
            let reached_owner = ask
                .rungs
                .iter()
                .take(ask.rung as usize + 1)
                .any(|r| r.people.contains(&env.owner_id));
            if reached_owner || ask.to == core_checkin::AskTo::OwnProof(env.owner_id) {
                let ans = AnswerArgs {
                    ask: ask.id,
                    reply: Reply::ApproveOnce,
                    proof: if env.rooted {
                        ProofKind::HolderKey
                    } else {
                        ProofKind::ConfirmByHand
                    },
                    effect: ask.act.effect,
                };
                env.owner_done(ANSWER, &ans, ask.act.place);
                return;
            }
            let next_ms = ask
                .rung_ends
                .expect("ask climbs to Owner rung")
                .0
                .saturating_add(10);
            env.clock = env.clock.max(next_ms);
            let _ = env.tick();
        }
        panic!("ask {ask_id:?} never reached Owner rung");
    }

    struct SpyOwnerAccess {
        decision: OwnerAccess,
        checks: Cell<usize>,
        denials: Cell<usize>,
        last_denied: RefCell<Option<Refusal>>,
    }

    impl SpyOwnerAccess {
        fn new(decision: OwnerAccess) -> Self {
            Self {
                decision,
                checks: Cell::new(0),
                denials: Cell::new(0),
                last_denied: RefCell::new(None),
            }
        }
    }

    impl OwnerAccessHandle for SpyOwnerAccess {
        fn check(&self) -> OwnerAccess {
            self.checks.set(self.checks.get() + 1);
            self.decision
        }

        fn deny_opening(&self, family: Refusal) -> Refusal {
            self.denials.set(self.denials.get() + 1);
            *self.last_denied.borrow_mut() = Some(family.clone());
            family
        }
    }

    fn check_all_eight_verbs_closed(
        env: &mut Env,
        clara: &Device,
        tessa: &Device,
        darius: &Device,
        vera: &Device,
        milo: &Device,
        theo: &Device,
        room_a: Id,
        p_room_a: Place,
        thread_a: Id,
        tp_a: Place,
        proj: ProjectId,
        darius_ord: GrantId,
    ) {
        for (mode_label, mode) in [("AlwaysAsk", Mode::AlwaysAsk), ("Go", Mode::NeverAsk)] {
            set_scope_modes(env, &[clara.id, tessa.id, darius.id, milo.id], mode);

            // 1. scope.link_room_project (both existing room and absent room: zero probe).
            for (tag, target_room) in [("real", room_a), ("absent", id("os-absent-room"))] {
                let before_waits = wait_counts(env);
                let ans = env.device_call(
                    clara,
                    LINK_ROOM_PROJECT,
                    &LinkRoomProject {
                        room: target_room,
                        project: proj.0,
                    },
                    p_room_a,
                    None,
                );
                assert_opening_required(
                    env,
                    ans,
                    &LINK_ROOM_PROJECT,
                    Holder::person(clara.id),
                    &before_waits,
                    &format!("{mode_label} link_room_project ({tag})"),
                );
                assert_eq!(linked_project(&env.gate.store.snapshot(), room_a), None);
            }

            // 2. scope.add_to_room: outsider (NOT_A_MEMBER) and in-room MEMBER naming ADMIN (ROLE_LACKS_POWER).
            let room_before = env.stored_room(room_a).to_bytes();
            let before_waits = wait_counts(env);
            let ans = env.device_call(
                clara,
                ADD_TO_ROOM,
                &RoomAdd {
                    room: room_a,
                    who: theo.id.0,
                    history: History::FromNow,
                    role: None,
                },
                p_room_a,
                None,
            );
            assert_opening_required(
                env,
                ans,
                &ADD_TO_ROOM,
                Holder::person(clara.id),
                &before_waits,
                &format!("{mode_label} add_to_room outsider"),
            );
            assert_eq!(env.stored_room(room_a).to_bytes(), room_before);

            let before_waits = wait_counts(env);
            let ans = env.device_call(
                tessa,
                ADD_TO_ROOM,
                &RoomAdd {
                    room: room_a,
                    who: theo.id.0,
                    history: History::FromNow,
                    role: Some(room_roles::ADMIN),
                },
                p_room_a,
                None,
            );
            assert_opening_required(
                env,
                ans,
                &ADD_TO_ROOM,
                Holder::person(tessa.id),
                &before_waits,
                &format!("{mode_label} add_to_room member lacks SetRole"),
            );
            assert_eq!(env.stored_room(room_a).to_bytes(), room_before);

            // 3. scope.set_room_role: outsider (NOT_A_MEMBER) and in-room MEMBER (ROLE_LACKS_POWER).
            for (who_label, mover) in [("outsider", clara), ("member", tessa)] {
                let before_waits = wait_counts(env);
                let ans = env.device_call(
                    mover,
                    SET_ROOM_ROLE,
                    &RoomRole {
                        room: room_a,
                        who: vera.id.0,
                        role: room_roles::ADMIN,
                    },
                    p_room_a,
                    None,
                );
                assert_opening_required(
                    env,
                    ans,
                    &SET_ROOM_ROLE,
                    Holder::person(mover.id),
                    &before_waits,
                    &format!("{mode_label} set_room_role ({who_label})"),
                );
                assert_eq!(env.stored_room(room_a).to_bytes(), room_before);
            }

            // 4. scope.remove_from_room: outsider (NOT_A_MEMBER) and measured in-room MEMBER lacking removal authority.
            for (who_label, mover) in [("outsider", clara), ("in-room-member", tessa)] {
                let before_waits = wait_counts(env);
                let ans = env.device_call(
                    mover,
                    REMOVE_FROM_ROOM,
                    &RoomMember {
                        room: room_a,
                        who: vera.id.0,
                    },
                    p_room_a,
                    None,
                );
                assert_opening_required(
                    env,
                    ans,
                    &REMOVE_FROM_ROOM,
                    Holder::person(mover.id),
                    &before_waits,
                    &format!("{mode_label} remove_from_room ({who_label})"),
                );
                assert_eq!(env.stored_room(room_a).state_of(&vera.id.0), RoomState::In);
                assert_eq!(env.stored_room(room_a).to_bytes(), room_before);
            }

            // 5. scope.start_thread: outsider (NOT_A_MEMBER).
            let threads_before = env.thread_rows();
            let before_waits = wait_counts(env);
            let ans = env.device_call(
                clara,
                START_THREAD,
                &room_a,
                room_place(&format!("os-start-closed-{mode_label}")),
                None,
            );
            assert_opening_required(
                env,
                ans,
                &START_THREAD,
                Holder::person(clara.id),
                &before_waits,
                &format!("{mode_label} start_thread outsider"),
            );
            assert_eq!(env.thread_rows(), threads_before);

            // 6. scope.add_to_thread: BOTH outsider (NOT_A_MEMBER) AND outside Admin History::Full (FULL_HISTORY_FROM_OUTSIDE).
            let thread_before = env.stored_thread(thread_a).to_bytes();
            let before_waits = wait_counts(env);
            let ans = env.device_call(
                clara,
                ADD_TO_THREAD,
                &ThreadAdd {
                    thread: thread_a,
                    who: theo.id.0,
                    history: History::FromNow,
                },
                tp_a,
                None,
            );
            assert_opening_required(
                env,
                ans,
                &ADD_TO_THREAD,
                Holder::person(clara.id),
                &before_waits,
                &format!("{mode_label} add_to_thread outsider"),
            );
            assert_eq!(env.stored_thread(thread_a).to_bytes(), thread_before);

            let before_waits = wait_counts(env);
            let ans = env.device_call(
                milo,
                ADD_TO_THREAD,
                &ThreadAdd {
                    thread: thread_a,
                    who: theo.id.0,
                    history: History::Full,
                },
                tp_a,
                None,
            );
            assert_opening_required(
                env,
                ans,
                &ADD_TO_THREAD,
                Holder::person(milo.id),
                &before_waits,
                &format!("{mode_label} add_to_thread outside-admin Full"),
            );
            assert_eq!(env.stored_thread(thread_a).to_bytes(), thread_before);

            // 7. scope.remove_from_thread: outsider (NOT_A_MEMBER).
            let before_waits = wait_counts(env);
            let ans = env.device_call(
                clara,
                REMOVE_FROM_THREAD,
                &ThreadMember {
                    thread: thread_a,
                    who: vera.id.0,
                },
                tp_a,
                None,
            );
            assert_opening_required(
                env,
                ans,
                &REMOVE_FROM_THREAD,
                Holder::person(clara.id),
                &before_waits,
                &format!("{mode_label} remove_from_thread outsider"),
            );
            assert_eq!(env.stored_thread(thread_a).to_bytes(), thread_before);

            // 8. scope.give_contact_scope: non-owner (NOT_THE_OWNER).
            let contact_id = id(&format!("os-contact-{mode_label}"));
            let before_waits = wait_counts(env);
            let ans = env.device_call(
                clara,
                GIVE_CONTACT_SCOPE,
                &ContactSights {
                    contact: contact_id,
                    sights: Vec::new(),
                },
                vault_place(),
                None,
            );
            assert_opening_required(
                env,
                ans,
                &GIVE_CONTACT_SCOPE,
                Holder::person(clara.id),
                &before_waits,
                &format!("{mode_label} give_contact_scope"),
            );
            assert!(env.stored_contact(contact_id).is_none());
        }

        // Measured scope.remove_from_room contrast under AlwaysAsk:
        // room Admin (`darius`) waits Held, approves once, removes `vera` once with NO extra opening basis!
        set_scope_modes(
            env,
            &[clara.id, tessa.id, darius.id, milo.id],
            Mode::AlwaysAsk,
        );
        let before_waits = wait_counts(env);
        let remove_call = CallId::of(&[b"os-admin-remove-vera"]);
        let rem_args = RoomMember {
            room: room_a,
            who: vera.id.0,
        };
        let held_ans = device_call_with_id(
            env,
            darius,
            remove_call,
            REMOVE_FROM_ROOM,
            &rem_args,
            p_room_a,
        );
        let CallAnswer::Held { held, receipt } = held_ans else {
            panic!("room Admin removing under AlwaysAsk must wait Held, got {held_ans:?}");
        };
        assert_eq!(receipt.end, ReceiptEnd::Held);
        assert!(read_held(&env.gate.store.snapshot(), &held).is_some());
        let after_hold = wait_counts(env);
        assert_eq!(after_hold.asks, before_waits.asks + 1);
        assert_eq!(after_hold.held, before_waits.held + 1);
        assert_eq!(
            env.stored_room(room_a).state_of(&vera.id.0),
            RoomState::In,
            "held removal has not applied before approval"
        );

        approve_held_once(env, held);
        let done_ans = device_call_with_id(
            env,
            darius,
            remove_call,
            REMOVE_FROM_ROOM,
            &rem_args,
            p_room_a,
        );
        let CallAnswer::Done {
            receipt: done_rec, ..
        } = done_ans
        else {
            panic!("approved room Admin removal must land Done, got {done_ans:?}");
        };
        assert_eq!(env.stored_room(room_a).state_of(&vera.id.0), RoomState::Out);
        assert_eq!(
            done_rec.under,
            vec![darius_ord.0],
            "room Admin removal uses ordinary Grant alone, with zero extra opening basis"
        );
        assert_stored_receipt(env, &done_rec, darius.id, &REMOVE_FROM_ROOM, None, false);

        // Restore `vera` into `room_a` under Go mode for subsequent checks.
        set_scope_modes(
            env,
            &[clara.id, tessa.id, darius.id, milo.id],
            Mode::NeverAsk,
        );
        env.owner_done(
            ADD_TO_ROOM,
            &RoomAdd {
                room: room_a,
                who: vera.id.0,
                history: History::FromNow,
                role: None,
            },
            p_room_a,
        );
    }

    fn check_independent_controls(
        env: &mut Env,
        clara: &Device,
        bram: &Device,
        milo: &Device,
        theo: &Device,
        room_a: Id,
        p_room_a: Place,
        thread_a: Id,
        tp_a: Place,
        proj: ProjectId,
    ) {
        set_scope_modes(env, &[clara.id, bram.id, milo.id], Mode::NeverAsk);

        // Agent controls while K is closed: link_room_project -> NOT_THE_OWNER; self-add -> AGENT_NEVER_JOINS_ALONE.
        let scout = env.invite_person("Scout", PersonKind::Agent);
        env.give(
            Holder::person(scout.id),
            None,
            &[powers::READ, powers::WORK, powers::GIVE],
            GrantKind::Ordinary,
        );
        assert_refused(
            env.device_call(
                &scout,
                LINK_ROOM_PROJECT,
                &LinkRoomProject {
                    room: room_a,
                    project: proj.0,
                },
                p_room_a,
                None,
            ),
            &scope_words::NOT_THE_OWNER,
            "agent link_room_project keeps NOT_THE_OWNER while closed",
        );
        assert_refused(
            env.device_call(
                &scout,
                ADD_TO_ROOM,
                &RoomAdd {
                    room: room_a,
                    who: scout.id.0,
                    history: History::FromNow,
                    role: None,
                },
                p_room_a,
                None,
            ),
            &scope_words::AGENT_NEVER_JOINS_ALONE,
            "agent self-add keeps AGENT_NEVER_JOINS_ALONE while closed",
        );

        // Authorized mover (`bram`, room owner) hitting UNKNOWN_ROLE / erased target / target state errors.
        let bogus_role = Name::new("scope.role.nonexistent");
        assert_refused(
            env.device_call(
                bram,
                ADD_TO_ROOM,
                &RoomAdd {
                    room: room_a,
                    who: theo.id.0,
                    history: History::FromNow,
                    role: Some(bogus_role.clone()),
                },
                p_room_a,
                None,
            ),
            &scope_words::UNKNOWN_ROLE,
            "authorized add_to_room with unknown role keeps UNKNOWN_ROLE",
        );
        assert_refused(
            env.device_call(
                bram,
                SET_ROOM_ROLE,
                &RoomRole {
                    room: room_a,
                    who: bram.id.0,
                    role: bogus_role,
                },
                p_room_a,
                None,
            ),
            &scope_words::UNKNOWN_ROLE,
            "authorized set_room_role with unknown role keeps UNKNOWN_ROLE",
        );
        let rem_absent = env.device_call(
            bram,
            REMOVE_FROM_ROOM,
            &RoomMember {
                room: room_a,
                who: theo.id.0,
            },
            p_room_a,
            None,
        );
        match rem_absent {
            CallAnswer::Refused { refusal, .. } => {
                assert_ne!(
                    refusal.word,
                    core_gate::words::OPENING_REQUIRED,
                    "authorized remove_from_room on non-member must keep lifecycle refusal"
                );
                assert_eq!(opening_key(&refusal, &REMOVE_FROM_ROOM), None);
            }
            other => panic!("expected lifecycle Refused, got {other:?}"),
        }

        // Missing & off-place rooms keep NO_SUCH_ROSTER / OUTSIDE_THE_PLACE.
        let missing_room = id("os-missing-room");
        let wrong_place = room_place("os-wrong-place");
        let no_such = Name::new("gate.no_such_roster");
        let outside_place = Name::new("gate.outside_the_place");
        for (verb_label, ans, expected) in [
            (
                "add_to_room missing",
                env.device_call(
                    clara,
                    ADD_TO_ROOM,
                    &RoomAdd {
                        room: missing_room,
                        who: theo.id.0,
                        history: History::FromNow,
                        role: None,
                    },
                    p_room_a,
                    None,
                ),
                &no_such,
            ),
            (
                "add_to_room off-place",
                env.device_call(
                    clara,
                    ADD_TO_ROOM,
                    &RoomAdd {
                        room: room_a,
                        who: theo.id.0,
                        history: History::FromNow,
                        role: None,
                    },
                    wrong_place,
                    None,
                ),
                &outside_place,
            ),
            (
                "set_room_role missing",
                env.device_call(
                    clara,
                    SET_ROOM_ROLE,
                    &RoomRole {
                        room: missing_room,
                        who: theo.id.0,
                        role: room_roles::MEMBER,
                    },
                    p_room_a,
                    None,
                ),
                &no_such,
            ),
            (
                "set_room_role off-place",
                env.device_call(
                    clara,
                    SET_ROOM_ROLE,
                    &RoomRole {
                        room: room_a,
                        who: bram.id.0,
                        role: room_roles::MEMBER,
                    },
                    wrong_place,
                    None,
                ),
                &outside_place,
            ),
            (
                "remove_from_room missing",
                env.device_call(
                    clara,
                    REMOVE_FROM_ROOM,
                    &RoomMember {
                        room: missing_room,
                        who: theo.id.0,
                    },
                    p_room_a,
                    None,
                ),
                &no_such,
            ),
            (
                "remove_from_room off-place",
                env.device_call(
                    clara,
                    REMOVE_FROM_ROOM,
                    &RoomMember {
                        room: room_a,
                        who: bram.id.0,
                    },
                    wrong_place,
                    None,
                ),
                &outside_place,
            ),
            (
                "start_thread missing room",
                env.device_call(clara, START_THREAD, &missing_room, wrong_place, None),
                &no_such,
            ),
            (
                "add_to_thread missing",
                env.device_call(
                    clara,
                    ADD_TO_THREAD,
                    &ThreadAdd {
                        thread: id("os-missing-thread"),
                        who: theo.id.0,
                        history: History::FromNow,
                    },
                    tp_a,
                    None,
                ),
                &no_such,
            ),
            (
                "add_to_thread off-place",
                env.device_call(
                    clara,
                    ADD_TO_THREAD,
                    &ThreadAdd {
                        thread: thread_a,
                        who: theo.id.0,
                        history: History::FromNow,
                    },
                    wrong_place,
                    None,
                ),
                &outside_place,
            ),
            (
                "remove_from_thread missing",
                env.device_call(
                    clara,
                    REMOVE_FROM_THREAD,
                    &ThreadMember {
                        thread: id("os-missing-thread"),
                        who: theo.id.0,
                    },
                    tp_a,
                    None,
                ),
                &no_such,
            ),
            (
                "remove_from_thread off-place",
                env.device_call(
                    clara,
                    REMOVE_FROM_THREAD,
                    &ThreadMember {
                        thread: thread_a,
                        who: bram.id.0,
                    },
                    wrong_place,
                    None,
                ),
                &outside_place,
            ),
        ] {
            assert_refused(ans, expected, verb_label);
        }

        // In-room starter with bad thread place keeps THREAD_PLACE_IN_ROOM.
        let overlap = Place {
            facet: Axis::One(id("os-overlap")),
            ..p_room_a
        };
        assert_refused(
            env.device_call(bram, START_THREAD, &room_a, overlap, None),
            &scope_words::THREAD_PLACE_IN_ROOM,
            "in-room starter with overlapping place keeps THREAD_PLACE_IN_ROOM",
        );

        // Lawful outside vault Admin (`milo`, K closed): FromNow add & remove work under Go AND wait Held under AlwaysAsk!
        let (_, rec_admin_add) = env.device_done(
            milo,
            ADD_TO_THREAD,
            &ThreadAdd {
                thread: thread_a,
                who: theo.id.0,
                history: History::FromNow,
            },
            tp_a,
        );
        assert_stored_receipt(env, &rec_admin_add, milo.id, &ADD_TO_THREAD, None, false);

        let (_, rec_admin_rem) = env.device_done(
            milo,
            REMOVE_FROM_THREAD,
            &ThreadMember {
                thread: thread_a,
                who: theo.id.0,
            },
            tp_a,
        );
        assert_stored_receipt(
            env,
            &rec_admin_rem,
            milo.id,
            &REMOVE_FROM_THREAD,
            None,
            false,
        );

        set_scope_modes(env, &[milo.id], Mode::AlwaysAsk);
        let held_admin_add = env.device_call(
            milo,
            ADD_TO_THREAD,
            &ThreadAdd {
                thread: thread_a,
                who: theo.id.0,
                history: History::FromNow,
            },
            tp_a,
            None,
        );
        assert!(
            matches!(held_admin_add, CallAnswer::Held { .. }),
            "outside Admin FromNow add under AlwaysAsk stays Held, got {held_admin_add:?}"
        );
        let held_admin_rem = env.device_call(
            milo,
            REMOVE_FROM_THREAD,
            &ThreadMember {
                thread: thread_a,
                who: bram.id.0,
            },
            tp_a,
            None,
        );
        assert!(
            matches!(held_admin_rem, CallAnswer::Held { .. }),
            "outside Admin remove_from_thread under AlwaysAsk stays Held, got {held_admin_rem:?}"
        );
        set_scope_modes(env, &[milo.id], Mode::NeverAsk);

        // In-thread member target errors keep their own refusal (never gate.opening_required).
        let already_in = env.device_call(
            bram,
            ADD_TO_THREAD,
            &ThreadAdd {
                thread: thread_a,
                who: bram.id.0,
                history: History::FromNow,
            },
            tp_a,
            None,
        );
        match already_in {
            CallAnswer::Refused { refusal, .. } => {
                assert_ne!(refusal.word, core_gate::words::OPENING_REQUIRED);
            }
            other => panic!("expected Refused for already-in thread target, got {other:?}"),
        }
        let not_in_thread = env.device_call(
            bram,
            REMOVE_FROM_THREAD,
            &ThreadMember {
                thread: thread_a,
                who: theo.id.0,
            },
            tp_a,
            None,
        );
        match not_in_thread {
            CallAnswer::Refused { refusal, .. } => {
                assert_ne!(refusal.word, core_gate::words::OPENING_REQUIRED);
            }
            other => panic!("expected Refused for not-in thread target, got {other:?}"),
        }
        // In-thread member removing themselves triggers `write_thread` readback NOT_A_MEMBER — must NEVER bind!
        let tp_self = room_place("os-self-remove-thread");
        let (raw_ts, _) = env.device_done(bram, START_THREAD, &room_a, tp_self);
        let self_thread: Id = decode(&raw_ts);
        assert_refused(
            env.device_call(
                bram,
                REMOVE_FROM_THREAD,
                &ThreadMember {
                    thread: self_thread,
                    who: bram.id.0,
                },
                tp_self,
                None,
            ),
            &scope_words::NOT_A_MEMBER,
            "in-thread member self-remove readback must keep NOT_A_MEMBER (never bind)",
        );

        // Put-out + let-back-in path (`add_let_back_in_checked` in room and thread).
        let kael = env.invite_person("Kael", PersonKind::Human);
        env.device_done(
            bram,
            ADD_TO_ROOM,
            &RoomAdd {
                room: room_a,
                who: kael.id.0,
                history: History::FromNow,
                role: None,
            },
            p_room_a,
        );
        env.device_done(
            bram,
            ADD_TO_THREAD,
            &ThreadAdd {
                thread: thread_a,
                who: kael.id.0,
                history: History::FromNow,
            },
            tp_a,
        );
        env.device_done(
            bram,
            REMOVE_FROM_ROOM,
            &RoomMember {
                room: room_a,
                who: kael.id.0,
            },
            p_room_a,
        );
        env.device_done(
            bram,
            REMOVE_FROM_THREAD,
            &ThreadMember {
                thread: thread_a,
                who: kael.id.0,
            },
            tp_a,
        );
        env.owner_done(
            PUT_OUT,
            &PutOutArgs {
                person: kael.id,
                how: PutOutHow::Remove,
            },
            vault_place(),
        );
        // Let Kael back in: unauthorized closed caller hits `add_let_back_in_checked` -> gate.opening_required;
        // authorized mover succeeds!
        env.owner_done(
            LET_BACK_IN,
            &LetBackInArgs {
                person: kael.id,
                role: roles::MEMBER,
            },
            vault_place(),
        );
        let before_waits = wait_counts(env);
        let ans = env.device_call(
            clara,
            ADD_TO_ROOM,
            &RoomAdd {
                room: room_a,
                who: kael.id.0,
                history: History::FromNow,
                role: None,
            },
            p_room_a,
            None,
        );
        assert_opening_required(
            env,
            ans,
            &ADD_TO_ROOM,
            Holder::person(clara.id),
            &before_waits,
            "closed outsider add_let_back_in room",
        );
        let before_waits = wait_counts(env);
        let ans = env.device_call(
            clara,
            ADD_TO_THREAD,
            &ThreadAdd {
                thread: thread_a,
                who: kael.id.0,
                history: History::FromNow,
            },
            tp_a,
            None,
        );
        assert_opening_required(
            env,
            ans,
            &ADD_TO_THREAD,
            Holder::person(clara.id),
            &before_waits,
            "closed outsider add_let_back_in thread",
        );
        env.device_done(
            bram,
            ADD_TO_ROOM,
            &RoomAdd {
                room: room_a,
                who: kael.id.0,
                history: History::FromNow,
                role: None,
            },
            p_room_a,
        );
        env.device_done(
            bram,
            ADD_TO_THREAD,
            &ThreadAdd {
                thread: thread_a,
                who: kael.id.0,
                history: History::FromNow,
            },
            tp_a,
        );
    }

    fn check_unrooted_and_hosted_sign_in_controls() {
        // 1. Unrooted vault: link_room_project keeps NOT_THE_OWNER; eligible closed writes signal opening_required.
        let mut unrooted = Env::open_with(Start::NoRootYet);
        let rina = unrooted.invite_person("RinaLocal", PersonKind::Human);
        let lars = unrooted.invite_person("LarsLocal", PersonKind::Human);
        for who in [rina.id, lars.id] {
            unrooted.give(
                Holder::person(who),
                None,
                &[powers::READ, powers::WORK, powers::GIVE],
                GrantKind::Ordinary,
            );
        }
        let p_loc = room_place("os-unrooted-room");
        let r_loc = unrooted.make_room_as(&lars, p_loc);
        assert_refused(
            unrooted.device_call(
                &rina,
                LINK_ROOM_PROJECT,
                &LinkRoomProject {
                    room: r_loc,
                    project: id("os-unrooted-proj"),
                },
                p_loc,
                None,
            ),
            &scope_words::NOT_THE_OWNER,
            "unrooted link_room_project keeps NOT_THE_OWNER",
        );
        let before_w = wait_counts(&unrooted);
        let ans_c = unrooted.device_call(
            &rina,
            GIVE_CONTACT_SCOPE,
            &ContactSights {
                contact: id("os-unrooted-c"),
                sights: Vec::new(),
            },
            vault_place(),
            None,
        );
        assert_opening_required(
            &unrooted,
            ans_c,
            &GIVE_CONTACT_SCOPE,
            Holder::person(rina.id),
            &before_w,
            "unrooted give_contact_scope eligible closed",
        );
        let before_w = wait_counts(&unrooted);
        let ans_a = unrooted.device_call(
            &rina,
            ADD_TO_ROOM,
            &RoomAdd {
                room: r_loc,
                who: rina.id.0,
                history: History::FromNow,
                role: None,
            },
            p_loc,
            None,
        );
        assert_opening_required(
            &unrooted,
            ans_a,
            &ADD_TO_ROOM,
            Holder::person(rina.id),
            &before_w,
            "unrooted add_to_room eligible closed",
        );

        // Erased target in room & thread keeps PERSON_ERASED for authorized mover while closed.
        let erased_who = unrooted.invite_person("ErasedLocal", PersonKind::Human);
        let tp_loc = room_place("os-unrooted-thread");
        let (raw_tl, _) = unrooted.device_done(&lars, START_THREAD, &r_loc, tp_loc);
        let t_loc: Id = decode(&raw_tl);
        unrooted.device_done(
            &lars,
            ADD_TO_ROOM,
            &RoomAdd {
                room: r_loc,
                who: erased_who.id.0,
                history: History::FromNow,
                role: None,
            },
            p_loc,
        );
        unrooted.device_done(
            &lars,
            ADD_TO_THREAD,
            &ThreadAdd {
                thread: t_loc,
                who: erased_who.id.0,
                history: History::FromNow,
            },
            tp_loc,
        );
        match unrooted.owner_call(
            ERASE,
            &RowKey::by_id(core_rows::memory::TABLE_ENTITY, erased_who.id.0),
            vault_place(),
        ) {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { held, .. } => {
                approve_held_once(&mut unrooted, held);
                let report = unrooted.tick();
                assert!(report.refused.is_empty(), "{:?}", report.refused);
            }
            other => panic!("expected Done or Held for unrooted erase, got {other:?}"),
        }
        assert_refused(
            unrooted.device_call(
                &lars,
                ADD_TO_ROOM,
                &RoomAdd {
                    room: r_loc,
                    who: erased_who.id.0,
                    history: History::FromNow,
                    role: None,
                },
                p_loc,
                None,
            ),
            &scope_words::PERSON_ERASED,
            "authorized add_to_room of erased target keeps PERSON_ERASED",
        );
        assert_refused(
            unrooted.device_call(
                &lars,
                ADD_TO_THREAD,
                &ThreadAdd {
                    thread: t_loc,
                    who: erased_who.id.0,
                    history: History::FromNow,
                },
                tp_loc,
                None,
            ),
            &scope_words::PERSON_ERASED,
            "authorized add_to_thread of erased target keeps PERSON_ERASED",
        );

        // 2. Hosted vault with sign-in-only proof: NEVER eligible closed on ANY of the 8 verbs!
        let owner_acct = id("os-hosted-owner-acct");
        let mut gate = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: Keystore::in_memory(),
            compiled: Vec::new(),
            bodies: Vec::new(),
            ports: Ports::default(),
            start: Start::HostedFor {
                account: owner_acct,
            },
            first_person: "HostedOwner".into(),
            times: at(1_000),
        })
        .expect("hosted gate opens");
        let owner_id = gate.folded.people.first_person().expect("first person");
        let mut ms = 1_100u64;
        let encode_for = |gate: &Gate, verb: &Name, args: Vec<u8>, place: Place| {
            let needs_place = matches!(
                gate.tables.verbs.get(verb).map(|v| v.decl.place),
                Some(PlaceFrom::Input)
            );
            ActInput {
                args,
                place: needs_place.then_some(place),
                ..ActInput::default()
            }
            .encode()
        };
        let call_signed_in = |gate: &mut Gate,
                              ms: &mut u64,
                              person: PersonId,
                              acct: Id,
                              verb: Name,
                              args: Vec<u8>,
                              place: Place|
         -> CallAnswer {
            *ms += 10;
            let t = at(*ms);
            let call = CallId::of(&[
                person.0.as_bytes(),
                verb.as_str().as_bytes(),
                &ms.to_le_bytes(),
            ]);
            let presented = gate
                .vouch_for_sign_in(&gate.challenge_for(call, t), person, acct)
                .expect("host vouches");
            let input = encode_for(gate, &verb, args, place);
            gate.call(
                CallReq {
                    call,
                    verb,
                    input,
                    presented,
                    for_whom: None,
                    place,
                },
                t,
            )
        };

        // Allow classes so calls reach bodies cleanly.
        for class in [
            MEMBER_ADD,
            MEMBER_REMOVE,
            REVERSIBLE_WORK,
            WIDEN_OTHERS_GRANT,
        ] {
            let about = Subject::Class(class);
            let author = Author::PolicyHolder(owner_id);
            let row = ModeRow {
                id: mode_row_id(&about, &Reach::Vault, &Whom::Everyone, &author),
                about,
                at: Reach::Vault,
                whom: Whom::Everyone,
                mode: Mode::NeverAsk,
                author,
            };
            let ans = call_signed_in(
                &mut gate,
                &mut ms,
                owner_id,
                owner_acct,
                WRITE_MODE_ROW,
                postcard::to_allocvec(&ModeChange::Put(row)).unwrap(),
                vault_place(),
            );
            assert!(matches!(ans, CallAnswer::Done { .. }), "{ans:?}");
        }

        // Invite Mia with asks_account: true (sign-in-only member) and give ordinary powers.
        let invite = InviteArgs {
            kind: PersonKind::Human,
            label: "MiaSignIn".into(),
            lasts: 86_400_000,
            by_link: true,
            asks_account: true,
        };
        let CallAnswer::Done { output, .. } = call_signed_in(
            &mut gate,
            &mut ms,
            owner_id,
            owner_acct,
            INVITE,
            postcard::to_allocvec(&invite).unwrap(),
            vault_place(),
        ) else {
            panic!("owner invite must succeed");
        };
        let handed: HandedValue = postcard::from_bytes(&output).unwrap();
        let invited: Invited = postcard::from_bytes(&handed.answer).unwrap();
        let secret: [u8; 32] = handed.value.as_slice().try_into().unwrap();
        let mia = invited.person;
        let mia_acct = id("os-hosted-mia-acct");
        ms += 10;
        let accept_call = CallId::of(&[b"mia-accept"]);
        let accept_presented = gate
            .vouch_for_invitee_sign_in(
                &gate.challenge_for(accept_call, at(ms)),
                &invited.invitation,
                mia,
                mia_acct,
            )
            .expect("host vouches invitee");
        let accept = AcceptArgs {
            invitation: invited.invitation,
            secret,
            with: AcceptWith::Account { subject: mia_acct },
        };
        let ans = gate.call(
            CallReq {
                call: accept_call,
                verb: ACCEPT_INVITE,
                input: ActInput {
                    args: postcard::to_allocvec(&accept).unwrap(),
                    ..ActInput::default()
                }
                .encode(),
                presented: accept_presented,
                for_whom: None,
                place: vault_place(),
            },
            at(ms),
        );
        assert!(matches!(ans, CallAnswer::Done { .. }), "{ans:?}");
        let give = Give {
            holder: Holder::person(mia),
            role: None,
            powers: [powers::READ, powers::WORK, powers::GIVE]
                .into_iter()
                .collect(),
            reach: Reach::Vault,
            kind: GrantKind::Ordinary,
            line_maxima: BTreeMap::new(),
            widens: None,
        };
        let ans = call_signed_in(
            &mut gate,
            &mut ms,
            owner_id,
            owner_acct,
            GIVE,
            postcard::to_allocvec(&give).unwrap(),
            vault_place(),
        );
        assert!(matches!(ans, CallAnswer::Done { .. }), "{ans:?}");

        // Owner creates a room and thread for Mia to hit while signed in.
        let p_host = room_place("os-hosted-room");
        let CallAnswer::Done { output, .. } = call_signed_in(
            &mut gate,
            &mut ms,
            owner_id,
            owner_acct,
            MAKE_ROOM,
            postcard::to_allocvec(&Nothing).unwrap(),
            p_host,
        ) else {
            panic!("owner make_room");
        };
        let host_room: Id = decode(&output);
        let tp_host = room_place("os-hosted-thread");
        let CallAnswer::Done { output, .. } = call_signed_in(
            &mut gate,
            &mut ms,
            owner_id,
            owner_acct,
            START_THREAD,
            postcard::to_allocvec(&host_room).unwrap(),
            tp_host,
        ) else {
            panic!("owner start_thread");
        };
        let host_thread: Id = decode(&output);

        // Mia (sign-in-only proof) MUST keep old family words on ALL 8 verbs (never gate.opening_required).
        assert_refused(
            call_signed_in(
                &mut gate,
                &mut ms,
                mia,
                mia_acct,
                LINK_ROOM_PROJECT,
                postcard::to_allocvec(&LinkRoomProject {
                    room: host_room,
                    project: id("os-hosted-proj"),
                })
                .unwrap(),
                p_host,
            ),
            &scope_words::NOT_THE_OWNER,
            "sign-in-only link_room_project keeps NOT_THE_OWNER",
        );
        assert_refused(
            call_signed_in(
                &mut gate,
                &mut ms,
                mia,
                mia_acct,
                GIVE_CONTACT_SCOPE,
                postcard::to_allocvec(&ContactSights {
                    contact: id("os-hosted-contact"),
                    sights: Vec::new(),
                })
                .unwrap(),
                vault_place(),
            ),
            &scope_words::NOT_THE_OWNER,
            "sign-in-only give_contact_scope keeps NOT_THE_OWNER",
        );
        assert_refused(
            call_signed_in(
                &mut gate,
                &mut ms,
                mia,
                mia_acct,
                ADD_TO_ROOM,
                postcard::to_allocvec(&RoomAdd {
                    room: host_room,
                    who: mia.0,
                    history: History::FromNow,
                    role: None,
                })
                .unwrap(),
                p_host,
            ),
            &scope_words::NOT_A_MEMBER,
            "sign-in-only add_to_room keeps NOT_A_MEMBER",
        );
        assert_refused(
            call_signed_in(
                &mut gate,
                &mut ms,
                mia,
                mia_acct,
                SET_ROOM_ROLE,
                postcard::to_allocvec(&RoomRole {
                    room: host_room,
                    who: owner_id.0,
                    role: room_roles::MEMBER,
                })
                .unwrap(),
                p_host,
            ),
            &scope_words::NOT_A_MEMBER,
            "sign-in-only set_room_role keeps NOT_A_MEMBER",
        );
        assert_refused(
            call_signed_in(
                &mut gate,
                &mut ms,
                mia,
                mia_acct,
                REMOVE_FROM_ROOM,
                postcard::to_allocvec(&RoomMember {
                    room: host_room,
                    who: owner_id.0,
                })
                .unwrap(),
                p_host,
            ),
            &scope_words::NOT_A_MEMBER,
            "sign-in-only remove_from_room keeps NOT_A_MEMBER",
        );
        assert_refused(
            call_signed_in(
                &mut gate,
                &mut ms,
                mia,
                mia_acct,
                START_THREAD,
                postcard::to_allocvec(&host_room).unwrap(),
                room_place("os-hosted-mia-thread"),
            ),
            &scope_words::NOT_A_MEMBER,
            "sign-in-only start_thread keeps NOT_A_MEMBER",
        );
        assert_refused(
            call_signed_in(
                &mut gate,
                &mut ms,
                mia,
                mia_acct,
                ADD_TO_THREAD,
                postcard::to_allocvec(&ThreadAdd {
                    thread: host_thread,
                    who: mia.0,
                    history: History::FromNow,
                })
                .unwrap(),
                tp_host,
            ),
            &scope_words::NOT_A_MEMBER,
            "sign-in-only add_to_thread keeps NOT_A_MEMBER",
        );
        assert_refused(
            call_signed_in(
                &mut gate,
                &mut ms,
                mia,
                mia_acct,
                REMOVE_FROM_THREAD,
                postcard::to_allocvec(&ThreadMember {
                    thread: host_thread,
                    who: owner_id.0,
                })
                .unwrap(),
                tp_host,
            ),
            &scope_words::NOT_A_MEMBER,
            "sign-in-only remove_from_thread keeps NOT_A_MEMBER",
        );

        // Give Mia vault Admin role while still sign-in-only: History::Full keeps FULL_HISTORY_FROM_OUTSIDE!
        let give_admin = Give {
            holder: Holder::person(mia),
            role: Some(roles::ADMIN),
            powers: [powers::READ, powers::WORK].into_iter().collect(),
            reach: Reach::Vault,
            kind: GrantKind::Ordinary,
            line_maxima: BTreeMap::new(),
            widens: None,
        };
        let ans = call_signed_in(
            &mut gate,
            &mut ms,
            owner_id,
            owner_acct,
            GIVE,
            postcard::to_allocvec(&give_admin).unwrap(),
            vault_place(),
        );
        assert!(matches!(ans, CallAnswer::Done { .. }), "{ans:?}");
        assert_refused(
            call_signed_in(
                &mut gate,
                &mut ms,
                mia,
                mia_acct,
                ADD_TO_THREAD,
                postcard::to_allocvec(&ThreadAdd {
                    thread: host_thread,
                    who: mia.0,
                    history: History::Full,
                })
                .unwrap(),
                tp_host,
            ),
            &scope_words::FULL_HISTORY_FROM_OUTSIDE,
            "sign-in-only vault Admin add_to_thread Full keeps FULL_HISTORY_FROM_OUTSIDE",
        );
    }

    fn check_opened_caller_waits_under_always_ask(
        env: &mut Env,
        clara: &Device,
        vera: &Device,
        theo: &Device,
        room_a: Id,
        p_room_a: Place,
        thread_a: Id,
        tp_a: Place,
        proj: ProjectId,
    ) {
        set_scope_modes(env, &[clara.id], Mode::NeverAsk);
        let open_grant = env.give(
            Holder::person(clara.id),
            None,
            &[
                power_of(&LINK_ROOM_PROJECT),
                power_of(&ADD_TO_ROOM),
                power_of(&SET_ROOM_ROLE),
                power_of(&REMOVE_FROM_ROOM),
                power_of(&START_THREAD),
                power_of(&ADD_TO_THREAD),
                power_of(&REMOVE_FROM_THREAD),
                power_of(&GIVE_CONTACT_SCOPE),
            ],
            GrantKind::Ordinary,
        );
        set_scope_modes(env, &[clara.id], Mode::AlwaysAsk);

        let assert_held = |env: &Env, ans: CallAnswer, before: &WaitCounts, label: &str| {
            let CallAnswer::Held { held, receipt } = ans else {
                panic!("opened caller under AlwaysAsk must wait Held for {label}, got {ans:?}");
            };
            assert_eq!(receipt.end, ReceiptEnd::Held, "{label}: receipt end");
            assert!(
                read_held(&env.gate.store.snapshot(), &held).is_some(),
                "{label}: HeldAct stored"
            );
            let after = wait_counts(env);
            assert_eq!(after.asks, before.asks + 1, "{label}: +1 AskRow");
            assert_eq!(after.held, before.held + 1, "{label}: +1 HeldAct");
        };

        let before = wait_counts(env);
        let ans = env.device_call(
            clara,
            LINK_ROOM_PROJECT,
            &LinkRoomProject {
                room: room_a,
                project: proj.0,
            },
            p_room_a,
            None,
        );
        assert_held(env, ans, &before, "link_room_project");

        let before = wait_counts(env);
        let ans = env.device_call(
            clara,
            ADD_TO_ROOM,
            &RoomAdd {
                room: room_a,
                who: theo.id.0,
                history: History::FromNow,
                role: None,
            },
            p_room_a,
            None,
        );
        assert_held(env, ans, &before, "add_to_room");

        let before = wait_counts(env);
        let ans = env.device_call(
            clara,
            SET_ROOM_ROLE,
            &RoomRole {
                room: room_a,
                who: vera.id.0,
                role: room_roles::ADMIN,
            },
            p_room_a,
            None,
        );
        assert_held(env, ans, &before, "set_room_role");

        let before = wait_counts(env);
        let ans = env.device_call(
            clara,
            REMOVE_FROM_ROOM,
            &RoomMember {
                room: room_a,
                who: vera.id.0,
            },
            p_room_a,
            None,
        );
        assert_held(env, ans, &before, "remove_from_room");

        let before = wait_counts(env);
        let ans = env.device_call(
            clara,
            START_THREAD,
            &room_a,
            room_place("os-open-held-thread"),
            None,
        );
        assert_held(env, ans, &before, "start_thread");

        let before = wait_counts(env);
        let ans = env.device_call(
            clara,
            ADD_TO_THREAD,
            &ThreadAdd {
                thread: thread_a,
                who: theo.id.0,
                history: History::FromNow,
            },
            tp_a,
            None,
        );
        assert_held(env, ans, &before, "add_to_thread");

        let before = wait_counts(env);
        let ans = env.device_call(
            clara,
            REMOVE_FROM_THREAD,
            &ThreadMember {
                thread: thread_a,
                who: vera.id.0,
            },
            tp_a,
            None,
        );
        assert_held(env, ans, &before, "remove_from_thread");

        let before = wait_counts(env);
        let ans = env.device_call(
            clara,
            GIVE_CONTACT_SCOPE,
            &ContactSights {
                contact: id("os-open-held-contact"),
                sights: Vec::new(),
            },
            vault_place(),
            None,
        );
        assert_held(env, ans, &before, "give_contact_scope");

        set_scope_modes(env, &[clara.id], Mode::NeverAsk);
        env.take_back(open_grant);
    }

    fn check_no_gate_bench(
        env: &Env,
        clara: &Device,
        bram: &Device,
        tessa: &Device,
        vera: &Device,
        milo: &Device,
        theo: &Device,
        room_a: Id,
        p_room_a: Place,
        thread_a: Id,
        tp_a: Place,
        proj: ProjectId,
    ) {
        let verbs = core_gate::core_body::all();
        let find_verb = |name: &Name| {
            verbs
                .iter()
                .find(|v| v.decl.name == *name)
                .expect("core scope verb registered")
        };
        let snap = env.gate.store.snapshot();
        let no_blobs = |_: &RowKey| Vec::new();
        let no_children = |_: &RowKey, _: &str| Vec::new();
        let moment = Moment(env.clock + 500);
        let encode_for = |verb: &Name, bytes: Vec<u8>, place: Place| {
            let needs_place = matches!(
                env.gate.tables.verbs.get(verb).map(|v| v.decl.place),
                Some(PlaceFrom::Input)
            );
            ActInput {
                args: bytes,
                place: needs_place.then_some(place),
                ..ActInput::default()
            }
            .encode()
        };
        let run_bench = |verb_name: &Name,
                         who: PersonId,
                         signer: Option<PublicKey>,
                         place: Place,
                         args_bytes: Vec<u8>,
                         decision: OwnerAccess|
         -> (Refusal, SpyOwnerAccess) {
            let v = find_verb(verb_name);
            let spy = SpyOwnerAccess::new(decision);
            let cx = ActContext {
                actor: Holder::person(who),
                for_whom: Holder::person(who),
                place,
                settings: BTreeMap::new(),
                at: moment,
                act: Id::of(TEST_P, &[b"no-gate-bench", verb_name.as_str().as_bytes()]),
                scope: ScopeValue::nothing(who.0, moment),
            };
            let input = encode_for(verb_name, args_bytes, place);
            let facts = CoreFacts {
                folded: &env.gate.folded,
                tables: &env.gate.tables,
                machine: env.gate.machine(),
                copy: env.gate.copy,
                times: at(moment.0),
                signer,
                large_bytes_of: &no_blobs,
                called_by: None,
                parent_fields: &[],
                children_in_vault: &no_children,
                owner_access_of: &spy,
            };
            let err = (v.run)(&cx, &snap, &input, &facts)
                .expect_err("bench call must refuse with family word");
            assert_eq!(opening_key(&err, verb_name), None);
            assert_eq!(closed_write(&v.decl, decision, &err), None);
            (err, spy)
        };

        let cases: Vec<(Name, &Device, Place, Vec<u8>, Name)> = vec![
            (
                LINK_ROOM_PROJECT,
                clara,
                p_room_a,
                postcard::to_allocvec(&LinkRoomProject {
                    room: room_a,
                    project: proj.0,
                })
                .unwrap(),
                scope_words::NOT_THE_OWNER,
            ),
            (
                ADD_TO_ROOM,
                clara,
                p_room_a,
                postcard::to_allocvec(&RoomAdd {
                    room: room_a,
                    who: theo.id.0,
                    history: History::FromNow,
                    role: None,
                })
                .unwrap(),
                scope_words::NOT_A_MEMBER,
            ),
            (
                SET_ROOM_ROLE,
                tessa,
                p_room_a,
                postcard::to_allocvec(&RoomRole {
                    room: room_a,
                    who: vera.id.0,
                    role: room_roles::ADMIN,
                })
                .unwrap(),
                scope_words::ROLE_LACKS_POWER,
            ),
            (
                REMOVE_FROM_ROOM,
                tessa,
                p_room_a,
                postcard::to_allocvec(&RoomMember {
                    room: room_a,
                    who: vera.id.0,
                })
                .unwrap(),
                scope_words::ROLE_LACKS_POWER,
            ),
            (
                START_THREAD,
                clara,
                room_place("os-bench-thread"),
                postcard::to_allocvec(&room_a).unwrap(),
                scope_words::NOT_A_MEMBER,
            ),
            (
                ADD_TO_THREAD,
                clara,
                tp_a,
                postcard::to_allocvec(&ThreadAdd {
                    thread: thread_a,
                    who: theo.id.0,
                    history: History::FromNow,
                })
                .unwrap(),
                scope_words::NOT_A_MEMBER,
            ),
            (
                ADD_TO_THREAD,
                milo,
                tp_a,
                postcard::to_allocvec(&ThreadAdd {
                    thread: thread_a,
                    who: theo.id.0,
                    history: History::Full,
                })
                .unwrap(),
                scope_words::FULL_HISTORY_FROM_OUTSIDE,
            ),
            (
                REMOVE_FROM_THREAD,
                clara,
                tp_a,
                postcard::to_allocvec(&ThreadMember {
                    thread: thread_a,
                    who: vera.id.0,
                })
                .unwrap(),
                scope_words::NOT_A_MEMBER,
            ),
            (
                GIVE_CONTACT_SCOPE,
                clara,
                vault_place(),
                postcard::to_allocvec(&ContactSights {
                    contact: id("os-bench-contact"),
                    sights: Vec::new(),
                })
                .unwrap(),
                scope_words::NOT_THE_OWNER,
            ),
        ];

        for (verb, caller, place, bytes, expected_word) in &cases {
            // Eligible Closed on no-Gate bench returns old family word verbatim and arms nothing.
            let (err, spy) = run_bench(
                verb,
                caller.id,
                Some(caller.pub_key()),
                *place,
                bytes.clone(),
                OwnerAccess::Closed,
            );
            assert_eq!(err.word, *expected_word, "no-Gate Closed {verb}");
            assert_eq!(spy.checks.get(), 1, "no-Gate Closed check count {verb}");
            assert_eq!(spy.denials.get(), 1, "no-Gate Closed denial count {verb}");
            assert_eq!(*spy.last_denied.borrow(), Some(err));

            // Missing signer (`None`) on rooted vault never calls owner_access() or deny_opening().
            let (err_no_signer, spy_no_signer) = run_bench(
                verb,
                caller.id,
                None,
                *place,
                bytes.clone(),
                OwnerAccess::Closed,
            );
            assert_eq!(
                err_no_signer.word, *expected_word,
                "no-Gate missing signer {verb}"
            );
            assert_eq!(spy_no_signer.checks.get(), 0);
            assert_eq!(spy_no_signer.denials.get(), 0);

            // Direct OwnerAccess failing `can_direct` (device key, not owner-grade) NEVER signals deny_opening.
            let (err_direct, spy_direct) = run_bench(
                verb,
                caller.id,
                Some(caller.pub_key()),
                *place,
                bytes.clone(),
                OwnerAccess::Direct,
            );
            assert_eq!(
                err_direct.word, *expected_word,
                "no-Gate Direct non-owner-grade {verb}"
            );
            assert_eq!(spy_direct.checks.get(), 1);
            assert_eq!(spy_direct.denials.get(), 0);
        }

        // In-room member starting a thread with overlapping place skips owner_access() entirely.
        let overlap = Place {
            facet: Axis::One(id("os-bench-overlap")),
            ..p_room_a
        };
        let (err_overlap, spy_overlap) = run_bench(
            &START_THREAD,
            bram.id,
            Some(bram.pub_key()),
            overlap,
            postcard::to_allocvec(&room_a).unwrap(),
            OwnerAccess::Closed,
        );
        assert_eq!(err_overlap.word, scope_words::THREAD_PLACE_IN_ROOM);
        assert_eq!(spy_overlap.checks.get(), 0);
        assert_eq!(spy_overlap.denials.get(), 0);
    }

    pub(super) fn run() {
        let mut env = Env::open_with(Start::OwnersKey);
        let clara = env.invite_person("Clara", PersonKind::Human);
        let bram = env.invite_person("Bram", PersonKind::Human);
        let tessa = env.invite_person("Tessa", PersonKind::Human);
        let darius = env.invite_person("Darius", PersonKind::Human);
        let vera = env.invite_person("Vera", PersonKind::Human);
        let milo = env.invite_person("Milo", PersonKind::Human);
        let theo = env.invite_person("Theo", PersonKind::Human);

        let mut ord_grants = BTreeMap::new();
        for who in [clara.id, bram.id, tessa.id, darius.id, vera.id, theo.id] {
            let g = env.give(
                Holder::person(who),
                None,
                &[powers::READ, powers::WORK, powers::GIVE],
                GrantKind::Ordinary,
            );
            ord_grants.insert(who, g);
        }
        env.give(
            Holder::person(milo.id),
            Some(roles::ADMIN),
            &[powers::READ, powers::WORK, powers::GIVE],
            GrantKind::Ordinary,
        );
        let darius_ord = ord_grants[&darius.id];

        let p_room_a = room_place("os-room-a");
        let room_a = env.make_room_as(&bram, p_room_a);
        // Add Tessa (MEMBER), Darius (ADMIN), Vera (MEMBER) to room_a.
        env.device_done(
            &bram,
            ADD_TO_ROOM,
            &RoomAdd {
                room: room_a,
                who: tessa.id.0,
                history: History::FromNow,
                role: None,
            },
            p_room_a,
        );
        env.device_done(
            &bram,
            ADD_TO_ROOM,
            &RoomAdd {
                room: room_a,
                who: darius.id.0,
                history: History::FromNow,
                role: Some(room_roles::ADMIN),
            },
            p_room_a,
        );
        env.device_done(
            &bram,
            ADD_TO_ROOM,
            &RoomAdd {
                room: room_a,
                who: vera.id.0,
                history: History::FromNow,
                role: None,
            },
            p_room_a,
        );

        let tp_a = room_place("os-thread-a");
        let (raw_t, _) = env.device_done(&bram, START_THREAD, &room_a, tp_a);
        let thread_a: Id = decode(&raw_t);
        env.device_done(
            &bram,
            ADD_TO_THREAD,
            &ThreadAdd {
                thread: thread_a,
                who: vera.id.0,
                history: History::FromNow,
            },
            tp_a,
        );
        let proj = env.make_project("OpeningSignalProj", bram.id);

        check_all_eight_verbs_closed(
            &mut env, &clara, &tessa, &darius, &vera, &milo, &theo, room_a, p_room_a, thread_a,
            tp_a, proj, darius_ord,
        );
        check_independent_controls(
            &mut env, &clara, &bram, &milo, &theo, room_a, p_room_a, thread_a, tp_a, proj,
        );
        check_unrooted_and_hosted_sign_in_controls();
        check_opened_caller_waits_under_always_ask(
            &mut env, &clara, &vera, &theo, room_a, p_room_a, thread_a, tp_a, proj,
        );
        check_no_gate_bench(
            &env, &clara, &bram, &tessa, &vera, &milo, &theo, room_a, p_room_a, thread_a, tp_a,
            proj,
        );
    }
}

#[test]
fn opening_signal_scope() {
    opening_signal::run();
}
