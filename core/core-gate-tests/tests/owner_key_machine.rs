//! End-to-end Gate tests for Objective 20 row `owner-key-machine`:
//! `machine.set_name` gated through `CoreFacts::owner_access()` and independent fold validation
//! of `machine.name_set` via a separate verified decision (never loosening `signer_acts_as_owner`),
//! covering both `core_machine::fold_act` and `core_machine::MachineFold`, real risky Setting
//! `machine.owner_open.set_name` (default `false`), direct Owner Grants, Agent callers, sibling
//! keys, nested-call isolation, reopen from disk, peer fold, and preserved root / in-machine /
//! `DisplayName` checks.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_checkin::classes::{REVERSIBLE_WORK, WIDEN_OTHERS_GRANT};
use core_checkin::{Author, Mode, ModeRow, ProofKind, Reply, Subject, Whom, mode_row_id};
use core_decls::grant::{
    GrantId, GrantKind, Holder, Reach, owner_open_key, owner_open_setting_basis, powers, roles,
};
use core_decls::people::Invited;
use core_decls::setting::{CompareRule, PlaceKind, SetBy, SlotValue, Value, ValueType};
use core_gate::call::invitee::accept_on_own_proof;
use core_gate::call::{HandedValue, run as call_run};
use core_gate::commit::read_receipt;
use core_gate::core_body::part_b::checkin::{
    ANSWER, AnswerArgs, ModeChange, OPEN_ASKS, OpenAskSeen, WRITE_MODE_ROW,
};
use core_gate::core_body::part_b::grant::{GIVE, TAKE_BACK};
use core_gate::core_body::part_b::machine::{
    MachineArgs, MachineSeen, NAME_AGENT, NameArgs, READ, REDEEM, REMOVE, SET_NAME, SHOW_LINK,
    ShowLinkArgs,
};
use core_gate::core_body::part_b::people::{INVITE, InviteArgs};
use core_gate::core_body::part_b::words;
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::receive::exchange_until_quiet;
use core_gate::tick::TickBudget;
use core_gate::{CallAnswer, CallId, CallReq, Gate, Origin, Ports, Receipt, ReceiptEnd, Times};
use core_grant::fold::{Give, TakeBack};
use core_grant::judge::{is_owner_grant, setting_key_power};
use core_machine::acts::{
    AgentNamed, KIND_KEY_RECORD_PUBLISHED, KIND_NAME_SET, MachineFold, NameSet,
};
use core_machine::key_records::{KeyMaterial, KeyStated, Recipient, RecipientRole};
use core_machine::pairing::{ChallengeBoundPin, LinkAnswer};
use core_machine::rows::TABLE_DISPLAY_NAME;
use core_machine::{
    DeviceClass, DisplayName, Handed, MachineClass, MachineId, MachinePart, SignerProves, fold_act,
};
use core_pack_api::{ActInput, PlaceFrom};
use core_people::{PersonId, PersonKind, Presented, Rooting};
use core_replica::{Unit, encode};
use core_rows::act::FoldRule;
use core_rows::scope::{Moment, Place};
use core_rows::store::{RowKey, View};
use core_secret::{AlgorithmId, KeyHandle, Keystore, PublicKey};
use core_setting::{ACT_SET, ReadAt, SettingPlace, value_in_force};
use core_vault::{ActBody, ActId, Ancestry, SignedAct, Verdict, log};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::PathBuf;
use tempfile::TempDir;

const TEST_P: Purpose = Purpose::new("test.owner_key_machine");
const SETTING_SET: Name = Name::new("setting.set");

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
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
        let msg = gate.challenge_for(call, t).message();
        let signature = self
            .keys
            .sign(&self.key, core_people::proof::PURPOSE_CALLER_PROOF, &msg)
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
    fn open(start: Start) -> Self {
        let rooted = !matches!(start, Start::NoRootYet);
        let dir = TempDir::new().expect("tempdir");
        let store_dir = dir.path().join("vault");
        let keys_dir = dir.path().join("keys");
        let keystore = Keystore::open(&keys_dir).expect("keystore");
        let gate = Gate::open(OpenArgs {
            store: StoreAt::Folder(store_dir.clone()),
            keystore,
            compiled: vec![],
            bodies: vec![],
            ports: Ports::default(),
            start,
            first_person: "Nora".into(),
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
            clock: 2_000,
            rooted,
        };
        env.allow_reversible_work_without_ask();
        env
    }

    fn reopen(self) -> Self {
        let Self {
            _dir,
            store_dir,
            keys_dir,
            gate,
            owner_id,
            owner_grant,
            mut clock,
            rooted,
        } = self;
        drop(gate);
        clock += 100;
        let keystore = Keystore::open(&keys_dir).expect("keystore reopens");
        let gate = Gate::open(OpenArgs {
            store: StoreAt::Folder(store_dir.clone()),
            keystore,
            compiled: vec![],
            bodies: vec![],
            ports: Ports::default(),
            start: if rooted {
                Start::OwnersKey
            } else {
                Start::NoRootYet
            },
            first_person: "Nora".into(),
            times: at(clock),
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

    fn owner_call<A: Serialize>(&mut self, verb: Name, args: &A, place: Place) -> CallAnswer {
        let t = self.next_time();
        let call = CallId::of(&[verb.as_str().as_bytes(), &t.recording.0.to_le_bytes()]);
        let presented = self.owner_presented(call, t);
        let input = self.encoded_input(&verb, postcard::to_allocvec(args).expect("encodes"), place);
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

    fn owner_done<A: Serialize>(
        &mut self,
        verb: Name,
        args: &A,
        place: Place,
    ) -> (Vec<u8>, Receipt) {
        match self.owner_call(verb.clone(), args, place) {
            CallAnswer::Done { output, receipt } => (output, receipt),
            other => panic!("expected owner Done for {verb}, got {other:?}"),
        }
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
        let input = self.encoded_input(&verb, postcard::to_allocvec(args).expect("encodes"), place);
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
            assert!(!frames.is_empty(), "SIGN_THIS_FIRST must return frames");
            for frame in frames {
                if !signed.iter().any(|a| a.body == frame) {
                    let act = SignedAct::sign(frame, &who.keys, &who.key).expect("signs frame");
                    signed.push(act);
                }
            }
            self.gate.hand_signed_acts(call, signed.clone());
        }
        panic!("device_call exceeded signing rounds for {verb}");
    }

    fn allow_reversible_work_without_ask(&mut self) {
        for class in [REVERSIBLE_WORK, WIDEN_OTHERS_GRANT] {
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

    fn confirm_held(&mut self) {
        let (raw, _) = self.owner_done(OPEN_ASKS, &(), vault_place());
        let asks: Vec<OpenAskSeen> = postcard::from_bytes(&raw).expect("open asks decode");
        assert!(!asks.is_empty(), "expected open ask");
        for open in asks {
            let ans = AnswerArgs {
                ask: open.ask,
                reply: Reply::ApproveOnce,
                proof: ProofKind::HolderKey,
                effect: open.effect,
            };
            self.owner_done(ANSWER, &ans, open.place.unwrap_or_else(vault_place));
        }
        let t = self.next_time();
        let report = self.gate.tick(t, TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
    }

    fn owner_set_key(&mut self, key: Name, value: Value) {
        let slot = SlotValue {
            key,
            place: SettingPlace::Vault,
            value,
        };
        match self.owner_call(SETTING_SET, &slot, vault_place()) {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { .. } => self.confirm_held(),
            other => panic!("unexpected setting.set: {other:?}"),
        }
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
        assert_eq!(self.gate.folded.people.kind(&invited.person), Some(kind));
        if self.rooted && kind == PersonKind::Agent {
            let machine = MachineId(self.gate.machine());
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

    fn give(
        &mut self,
        holder: Holder,
        role: Option<Name>,
        powers_list: &[Name],
        kind: GrantKind,
    ) -> GrantId {
        let give = Give {
            holder,
            role,
            powers: powers_list.iter().cloned().collect(),
            reach: Reach::Vault,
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

    fn take_back(&mut self, grant: GrantId) {
        self.owner_done(TAKE_BACK, &TakeBack { grant }, vault_place());
    }

    fn pair_peer(&mut self) -> (TempDir, Gate, MachineId) {
        let peer_dir = TempDir::new().expect("peer tempdir");
        let mut peer = Gate::open(OpenArgs {
            store: StoreAt::Folder(peer_dir.path().join("vault")),
            keystore: Keystore::open(&peer_dir.path().join("keys")).expect("peer keys"),
            compiled: vec![],
            bodies: vec![],
            ports: Ports::default(),
            start: Start::Joining,
            first_person: "Nora".into(),
            times: self.next_time(),
        })
        .expect("peer gate opens");
        let link = ShowLinkArgs {
            reach: Reach::Vault,
            answer: Some(LinkAnswer {
                owner: self.owner_id,
                class: MachineClass::Work,
            }),
            temporary: None,
        };
        let (offered, _) = self.owner_done(SHOW_LINK, &link, vault_place());
        let pin: ChallengeBoundPin = postcard::from_bytes(&offered).expect("pin");
        let t = self.next_time();
        let reply = peer
            .answer_pairing_as(&pin, DeviceClass::Phone, t)
            .expect("peer answers pairing");
        let (redeemed, _) = self.owner_done(REDEEM, &reply, vault_place());
        let id: MachineId = postcard::from_bytes(&redeemed).expect("machine id");
        assert_eq!(MachineId(peer.machine()), id);
        (peer_dir, peer, id)
    }

    fn read_machines_as(&mut self, who: Option<&Device>) -> Vec<MachineSeen> {
        let ans = match who {
            None => self.owner_call(READ, &(), vault_place()),
            Some(dev) => self.device_call(dev, READ, &(), vault_place(), None),
        };
        match ans {
            CallAnswer::Done { output, .. } => postcard::from_bytes(&output).expect("machines"),
            other => panic!("expected machine.read Done, got {other:?}"),
        }
    }

    fn label_row(&self, machine: MachineId) -> Option<String> {
        let key = RowKey::by_id(TABLE_DISPLAY_NAME, machine.0);
        let row = self.gate.store.snapshot().get(&key)?;
        Some(row.read_in_form().expect("display name form"))
    }

    fn sign_raw(
        &mut self,
        keys: &Keystore,
        key: &KeyHandle,
        kind: Name,
        payload: Vec<u8>,
        parents: Vec<ActId>,
        actor: Option<Id>,
    ) -> SignedAct {
        let signer = keys.public(key).expect("signer pub");
        let vault = self.gate.folded.vault.vault().expect("vault id");
        let seq = log::signer_seq(&self.gate.store.snapshot(), &signer).map_or(0, |s| s.last) + 1;
        let mut parents = parents;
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
        SignedAct::sign(body, keys, key).expect("signs raw act")
    }

    fn receive_act(&mut self, act: SignedAct) -> Verdict {
        let id = act.id();
        let peer = MachineId(Id::of(TEST_P, &[b"peer"]));
        let t = self.next_time();
        self.gate.receive(peer, vec![encode(&Unit::Act(act))], t);
        log::verdict(&self.gate.store.snapshot(), &id).expect("received act has verdict")
    }
}

fn label_in(gate: &Gate, machine: MachineId) -> Option<String> {
    let key = RowKey::by_id(TABLE_DISPLAY_NAME, machine.0);
    let row = gate.store.snapshot().get(&key)?;
    Some(row.read_in_form().expect("display name form"))
}

fn seen_name(machines: &[MachineSeen], machine: MachineId) -> Option<String> {
    machines
        .iter()
        .find(|m| m.machine == machine)
        .and_then(|m| m.name.clone())
}

fn assert_closed_set_name(
    env: &mut Env,
    who: &Device,
    machine: MachineId,
    name: &str,
    expected_word: Name,
) {
    let before = env.gate.store.snapshot();
    let ans = env.device_call(
        who,
        SET_NAME,
        &NameArgs {
            machine,
            name: name.into(),
        },
        vault_place(),
        None,
    );
    match ans {
        CallAnswer::Refused { refusal, .. } => {
            assert_eq!(
                refusal.word, expected_word,
                "unexpected refusal: {refusal:?}"
            );
        }
        other => panic!("expected Refused({expected_word}), got {other:?}"),
    }
    let after = env.gate.store.snapshot();
    assert_eq!(
        log::acts(&after),
        log::acts(&before),
        "closed call must append no act"
    );
    assert_eq!(
        after.scan(&TABLE_DISPLAY_NAME, b""),
        before.scan(&TABLE_DISPLAY_NAME, b""),
        "closed call must not change display name rows"
    );
}

fn assert_name_set_receipt_and_act(
    env: &Env,
    receipt: &Receipt,
    expected_actor: PersonId,
    expected_signer: PublicKey,
    expected_machine: MachineId,
    expected_name: &str,
    expected_under: &[Id],
    forbidden_basis: &[Id],
) -> ActId {
    let snap = env.gate.store.snapshot();
    let stored = read_receipt(&snap, &receipt.id).expect("stored receipt exists");
    assert_eq!(stored.actor, Holder::person(expected_actor));
    assert_eq!(stored.verb, SET_NAME);
    assert_eq!(stored.end, ReceiptEnd::Applied);
    assert_eq!(stored.acts.len(), 1, "expected one machine.name_set act");
    let act_id = stored.acts[0];
    assert!(log::in_log(&snap, &act_id));
    assert_eq!(log::verdict(&snap, &act_id), Some(Verdict::Counted));
    let act = log::act(&snap, &act_id).expect("act in log");
    assert!(log::counts_in_log(&snap, &act));
    assert_eq!(act.body.kind, KIND_NAME_SET);
    assert_eq!(act.body.signer, expected_signer);
    assert_eq!(act.body.actor, None);
    let payload: NameSet = postcard::from_bytes(&act.body.payload).expect("NameSet decodes");
    assert_eq!(payload.machine, expected_machine);
    assert_eq!(
        payload.name,
        DisplayName::try_from(expected_name.to_string()).expect("valid")
    );
    assert_eq!(
        stored.under, receipt.under,
        "stored receipt under matches returned receipt"
    );
    assert_eq!(
        stored.under, expected_under,
        "stored receipt under matches expected authority basis"
    );
    for bad in forbidden_basis {
        assert!(
            !stored.under.contains(bad),
            "forbidden basis {bad:?} in {:?}",
            stored.under
        );
    }
    assert_eq!(
        env.gate.folded.machine.display_name(&expected_machine),
        Some(expected_name)
    );
    assert_eq!(
        env.label_row(expected_machine).as_deref(),
        Some(expected_name)
    );
    act_id
}

fn check_decl_and_defaults(env: &Env, key: &Name) {
    let decl = env
        .gate
        .tables
        .keys
        .get(key)
        .expect("machine.owner_open.set_name declared");
    assert_eq!(decl.value_type, ValueType::Bool);
    assert_eq!(decl.default, Value::Bool(false));
    assert_eq!(decl.strictest, Value::Bool(false));
    assert_eq!(decl.rule, CompareRule::FalseIsStricter);
    assert_eq!(decl.set_by, SetBy::Risky);
    assert_eq!(decl.places, [PlaceKind::Vault]);
    let snap = env.gate.store.snapshot();
    let in_force = value_in_force(&snap, &env.gate.tables.keys, key, &ReadAt::vault())
        .expect("key value in force");
    assert_eq!(in_force.value, Value::Bool(false));
}

fn check_direct_fold_entries(env: &Env, milo: &Device, target: MachineId) {
    let vault = env.gate.folded.vault.vault().expect("vault id");
    let valid_payload = postcard::to_allocvec(&NameSet {
        machine: target,
        name: DisplayName::try_from("DirectFold".to_string()).expect("valid display name"),
    })
    .expect("encodes");
    let invalid_name_payload = postcard::to_allocvec(&NameArgs {
        machine: target,
        name: " \t\n ".into(),
    })
    .expect("encodes");
    let unknown_machine = MachineId::of(&[b"not-in-vault"]);
    let unknown_payload = postcard::to_allocvec(&NameSet {
        machine: unknown_machine,
        name: DisplayName::try_from("Ghost".to_string()).expect("valid display name"),
    })
    .expect("encodes");

    let sign_milo = |payload: Vec<u8>, actor: Option<Id>, seq: u64| {
        let body = ActBody {
            vault: Some(vault),
            kind: KIND_NAME_SET,
            payload,
            signer: milo.pub_key(),
            seq,
            parents: vec![],
            at: Moment(50_000 + seq),
            actor,
        };
        SignedAct::sign(body, &milo.keys, &milo.key).expect("signs")
    };

    let valid_act = sign_milo(valid_payload.clone(), None, 101);
    let actor_act = sign_milo(valid_payload.clone(), Some(milo.id.0), 102);
    let bad_name_act = sign_milo(invalid_name_payload, None, 103);
    let unknown_act = sign_milo(unknown_payload, None, 104);

    let ancestry = Ancestry::new();
    let base_part: MachinePart = env.gate.folded.machine.clone();
    let rooting = env.gate.folded.rooting();

    // Default Handed::new (name_set_opened = false, signer_acts_as_owner = false):
    // BOTH fold entries refuse even when `folded.grant` holds grants.
    let closed_h = Handed {
        signer_key: Some(milo.pub_key()),
        ..Handed::new(
            rooting,
            &env.gate.folded.people,
            &env.gate.folded.grant,
            &ancestry,
        )
    };
    let mut p1 = base_part.clone();
    assert_eq!(
        fold_act(&mut p1, &valid_act, &closed_h).unwrap_err().word,
        core_machine::words::NOT_AN_OWNER
    );
    let mut p2 = base_part.clone();
    assert_eq!(
        MachineFold
            .fold_act(&mut p2, &valid_act.parts().expect("parts"), &closed_h)
            .unwrap_err()
            .word,
        core_machine::words::NOT_AN_OWNER
    );

    // Separate verified decision `name_set_opened = true` (with `signer_acts_as_owner = false`):
    // BOTH fold entries accept Milo's valid `machine.name_set`.
    let opened_h = Handed {
        signer_key: Some(milo.pub_key()),
        signer_proves: SignerProves::Person(milo.id),
        name_set_opened: true,
        ..Handed::new(
            rooting,
            &env.gate.folded.people,
            &env.gate.folded.grant,
            &ancestry,
        )
    };
    let mut p_signed = base_part.clone();
    fold_act(&mut p_signed, &valid_act, &opened_h).expect("fold_act accepts opened name_set");
    assert_eq!(p_signed.display_name(&target), Some("DirectFold"));

    let mut p_parts = base_part.clone();
    MachineFold
        .fold_act(&mut p_parts, &valid_act.parts().expect("parts"), &opened_h)
        .expect("MachineFold accepts opened name_set");
    assert_eq!(p_parts.display_name(&target), Some("DirectFold"));
    assert_eq!(p_signed, p_parts);

    // Preserved checks on BOTH fold entries:
    // 1. Missing or mismatched signer_key on MachineFold -> SIGNER_NOT_ALLOWED.
    let no_key_h = Handed {
        signer_key: None,
        ..opened_h
    };
    assert_eq!(
        MachineFold
            .fold_act(
                &mut base_part.clone(),
                &valid_act.parts().expect("parts"),
                &no_key_h
            )
            .unwrap_err()
            .word,
        core_machine::words::SIGNER_NOT_ALLOWED
    );

    // 2. Rooting::None -> NO_ROOT.
    let no_root_h = Handed {
        rooting: Rooting::None,
        ..opened_h
    };
    assert_eq!(
        fold_act(&mut base_part.clone(), &valid_act, &no_root_h)
            .unwrap_err()
            .word,
        core_machine::words::NO_ROOT
    );
    assert_eq!(
        MachineFold
            .fold_act(
                &mut base_part.clone(),
                &valid_act.parts().expect("parts"),
                &no_root_h
            )
            .unwrap_err()
            .word,
        core_machine::words::NO_ROOT
    );

    // 3. Unknown machine -> UNKNOWN_MACHINE.
    assert_eq!(
        fold_act(&mut base_part.clone(), &unknown_act, &opened_h)
            .unwrap_err()
            .word,
        core_machine::words::UNKNOWN_MACHINE
    );
    assert_eq!(
        MachineFold
            .fold_act(
                &mut base_part.clone(),
                &unknown_act.parts().expect("parts"),
                &opened_h
            )
            .unwrap_err()
            .word,
        core_machine::words::UNKNOWN_MACHINE
    );

    // 4. Invalid DisplayName -> PAYLOAD_UNREADABLE.
    assert_eq!(
        fold_act(&mut base_part.clone(), &bad_name_act, &opened_h)
            .unwrap_err()
            .word,
        core_machine::words::PAYLOAD_UNREADABLE
    );
    assert_eq!(
        MachineFold
            .fold_act(
                &mut base_part.clone(),
                &bad_name_act.parts().expect("parts"),
                &opened_h
            )
            .unwrap_err()
            .word,
        core_machine::words::PAYLOAD_UNREADABLE
    );

    // 5. Actor-bearing frame rejected in fold_act even when name_set_opened = true.
    assert_eq!(
        fold_act(&mut base_part.clone(), &actor_act, &opened_h)
            .unwrap_err()
            .word,
        core_machine::words::NOT_AN_OWNER
    );

    // 6. `name_set_opened = true` NEVER opens non-name_set Owner-only kinds (key records).
    let stated = KeyStated {
        vault,
        recipient: Recipient {
            role: RecipientRole::Escrow,
            id: Id::of(TEST_P, &[b"escrow-direct"]),
        },
        purpose: Name::new("test.escrow"),
        algorithm: AlgorithmId(0x0901),
        material: KeyMaterial::Bytes(vec![9u8; 32]),
        generation: 1,
    };
    let kr_body = ActBody {
        vault: Some(vault),
        kind: KIND_KEY_RECORD_PUBLISHED,
        payload: postcard::to_allocvec(&stated).expect("encodes"),
        signer: milo.pub_key(),
        seq: 105,
        parents: vec![],
        at: Moment(50_105),
        actor: None,
    };
    let kr_act = SignedAct::sign(kr_body, &milo.keys, &milo.key).expect("signs key record");
    let mut p_kr = base_part.clone();
    assert!(fold_act(&mut p_kr, &kr_act, &opened_h).is_err());
    assert!(p_kr.key_record(&stated.id()).is_none());
    let mut p_kr2 = base_part.clone();
    assert!(
        MachineFold
            .fold_act(&mut p_kr2, &kr_act.parts().expect("parts"), &opened_h)
            .is_err()
    );
    assert!(p_kr2.key_record(&stated.id()).is_none());
}

fn check_no_root_boundary() {
    let mut env = Env::open(Start::NoRootYet);
    let home = MachineId(env.gate.machine());
    let ans = env.owner_call(
        SET_NAME,
        &NameArgs {
            machine: home,
            name: "LocalOnly".into(),
        },
        vault_place(),
    );
    assert!(
        matches!(ans, CallAnswer::Refused { .. }),
        "NoRootYet must still refuse machine.set_name: {ans:?}"
    );
    assert_eq!(env.label_row(home), None);
}

#[test]
fn owner_key_machine() {
    let key = owner_open_key(SET_NAME.as_str()).expect("machine.owner_open.set_name");
    assert_eq!(key, Name::new("machine.owner_open.set_name"));
    let open_power = setting_key_power(&key).expect("setting.key.machine.owner_open.set_name");
    let setting_basis = owner_open_setting_basis(&key);

    let mut env = Env::open(Start::OwnersKey);
    check_decl_and_defaults(&env, &key);

    let home = MachineId(env.gate.machine());
    let (_peer_dir, mut peer, phone) = env.pair_peer();
    let owner_pub = env
        .gate
        .keystore
        .public(&env.gate.signing_key.expect("owner key"))
        .expect("owner pub");

    // 1. Owner direct -> original result & identity, no named Grant or Setting basis slot.
    let (_, owner_rcpt) = env.owner_done(
        SET_NAME,
        &NameArgs {
            machine: phone,
            name: "  Harbor  ".into(),
        },
        vault_place(),
    );
    assert_name_set_receipt_and_act(
        &env,
        &owner_rcpt,
        env.owner_id,
        owner_pub,
        phone,
        "Harbor",
        &[env.owner_grant.0],
        &[setting_basis],
    );
    assert_eq!(
        seen_name(&env.read_machines_as(None), phone).as_deref(),
        Some("Harbor")
    );

    // 2. Eligible non-Owner (Milo) with ordinary verb power `machine.set_name` + `memory.read`,
    //    no `K` -> closed (`OWNERS_ONLY`), no name act or display name change.
    let milo = env.invite_person("Milo", PersonKind::Human);
    let oren = env.invite_person("Oren", PersonKind::Human);
    let milo_ord = env.give(
        Holder::person(milo.id),
        Some(roles::ADMIN),
        &[SET_NAME, powers::READ],
        GrantKind::Ordinary,
    );
    let _oren_ord = env.give(
        Holder::person(oren.id),
        None,
        &[SET_NAME, powers::READ],
        GrantKind::Ordinary,
    );
    assert_closed_set_name(&mut env, &milo, phone, "ClosedTry", words::OWNERS_ONLY);
    assert_eq!(
        seen_name(&env.read_machines_as(Some(&milo)), phone).as_deref(),
        Some("Harbor")
    );

    // 3. Same actor (Milo) with separate direct Owner Grant naming
    //    `setting.key.machine.owner_open.set_name` -> succeeds, actual signer's `machine.name_set`
    //    counts, receipt records Milo, verb, and exact opening Grant id.
    let milo_open = env.give(
        Holder::person(milo.id),
        None,
        &[open_power.clone()],
        GrantKind::Ordinary,
    );
    let give_head_acts: Vec<_> = log::heads(&env.gate.store.snapshot())
        .into_iter()
        .filter_map(|id| log::act(&env.gate.store.snapshot(), &id))
        .collect();
    assert!(
        give_head_acts
            .iter()
            .any(|a| a.body.kind == core_grant::act_kinds::GIVE),
        "opening grant give must appear at log head"
    );

    let CallAnswer::Done {
        output: milo_out,
        receipt: milo_rcpt,
    } = env.device_call(
        &milo,
        SET_NAME,
        &NameArgs {
            machine: phone,
            name: "  Desk  ".into(),
        },
        vault_place(),
        None,
    )
    else {
        panic!("Milo with Named opening Grant must succeed");
    };
    assert!(milo_out.is_empty());
    assert!(!env.gate.folded.owners().contains(&milo.id));
    assert_name_set_receipt_and_act(
        &env,
        &milo_rcpt,
        milo.id,
        milo.pub_key(),
        phone,
        "Desk",
        &[milo_ord.0, milo_open.0],
        &[setting_basis],
    );
    assert_eq!(
        seen_name(&env.read_machines_as(Some(&milo)), phone).as_deref(),
        Some("Desk")
    );

    // Preserved DisplayName and in-machine checks even when opened.
    assert_closed_set_name(
        &mut env,
        &milo,
        MachineId::of(&[b"unknown-target"]),
        "Nowhere",
        words::MACHINE_NOT_IN,
    );
    assert_closed_set_name(&mut env, &milo, phone, " \t ", words::INPUT_UNREADABLE);
    assert_closed_set_name(
        &mut env,
        &milo,
        phone,
        &"x".repeat(65),
        words::INPUT_UNREADABLE,
    );
    assert_closed_set_name(&mut env, &milo, phone, "a\nb", words::INPUT_UNREADABLE);

    // 4. Distinct non-Owner attempting to grant `setting.key.machine.owner_open.set_name` ->
    //    closed; AND even if Milo (holding Admin + opening Grant) sub-delegates the power to
    //    Oren, strict Owner provenance keeps Oren closed (`OWNERS_ONLY`).
    let oren_give = env.give(
        Holder::person(oren.id),
        None,
        &[powers::GIVE],
        GrantKind::Ordinary,
    );
    let distinct_give = Give {
        holder: Holder::person(milo.id),
        role: None,
        powers: [open_power.clone()].into_iter().collect(),
        reach: Reach::Vault,
        kind: GrantKind::Ordinary,
        line_maxima: BTreeMap::new(),
        widens: None,
    };
    let distinct_give_ans = env.device_call(&oren, GIVE, &distinct_give, vault_place(), None);
    assert!(
        matches!(distinct_give_ans, CallAnswer::Refused { .. }),
        "distinct non-Owner without K must not grant setting.key.<K>: {distinct_give_ans:?}"
    );
    env.take_back(oren_give);

    let sub_give = Give {
        holder: Holder::person(oren.id),
        role: None,
        powers: [open_power.clone()].into_iter().collect(),
        reach: Reach::Vault,
        kind: GrantKind::Ordinary,
        line_maxima: BTreeMap::new(),
        widens: None,
    };
    let _sub_give_ans = env.device_call(&milo, GIVE, &sub_give, vault_place(), None);
    assert_closed_set_name(&mut env, &oren, phone, "OrenTry", words::OWNERS_ONLY);

    // Directness & nested-call isolation while Named opening Grant stands (`K = false`).
    let nested_t = env.next_time();
    let nested_call = CallId::of(&[b"nested-milo-set-name"]);
    let nested_input = env.encoded_input(
        &SET_NAME,
        postcard::to_allocvec(&NameArgs {
            machine: phone,
            name: "NestedBlocked".into(),
        })
        .expect("encodes"),
        vault_place(),
    );
    let nested_req = CallReq {
        call: nested_call,
        verb: SET_NAME,
        input: nested_input,
        presented: milo.present(&env.gate, nested_call, nested_t),
        for_whom: None,
        place: vault_place(),
    };
    let nested_origin = Origin::Nested {
        outer: CallId::of(&[b"outer-call"]),
        chain: vec![Holder::person(milo.id)],
        fills: None,
        in_fill: 0,
        audience: vec![],
        read: vec![],
        bound: vec![],
        carried: None,
    };
    let nested_before = env.gate.store.snapshot();
    let nested_ans = call_run(&mut env.gate, nested_req, nested_origin, nested_t);
    match nested_ans {
        CallAnswer::Refused { refusal, .. } => {
            assert_eq!(refusal.word, words::OWNERS_ONLY);
        }
        other => panic!("nested call with Named opening must refuse OWNERS_ONLY: {other:?}"),
    }
    let nested_after = env.gate.store.snapshot();
    assert_eq!(
        log::acts(&nested_after),
        log::acts(&nested_before),
        "nested closed call must append no act"
    );
    assert_eq!(
        nested_after.scan(&TABLE_DISPLAY_NAME, b""),
        nested_before.scan(&TABLE_DISPLAY_NAME, b""),
        "nested closed call must not change display name rows"
    );
    assert_eq!(env.label_row(phone).as_deref(), Some("Desk"));

    // Acting `for_whom` another holder never carries direct opening.
    let for_other_ans = env.device_call(
        &milo,
        SET_NAME,
        &NameArgs {
            machine: phone,
            name: "ForOther".into(),
        },
        vault_place(),
        Some(Holder::person(oren.id)),
    );
    assert!(
        matches!(for_other_ans, CallAnswer::Refused { .. }),
        "for_whom != actor must stay refused: {for_other_ans:?}"
    );
    assert_eq!(env.label_row(phone).as_deref(), Some("Desk"));

    // Kind-local fold isolation: while Milo holds Named opening Grant, a raw
    // `machine.key_record_published` signed by Milo counts for nothing (`signer_acts_as_owner`
    // is NOT loosened).
    let vault = env.gate.folded.vault.vault().expect("vault id");
    let rogue_stated = KeyStated {
        vault,
        recipient: Recipient {
            role: RecipientRole::Escrow,
            id: Id::of(TEST_P, &[b"escrow-gate"]),
        },
        purpose: Name::new("test.escrow"),
        algorithm: AlgorithmId(0x0901),
        material: KeyMaterial::Bytes(vec![7u8; 32]),
        generation: 1,
    };
    let heads_now = log::heads(&env.gate.store.snapshot());
    let rogue_kr = env.sign_raw(
        &milo.keys,
        &milo.key,
        KIND_KEY_RECORD_PUBLISHED,
        postcard::to_allocvec(&rogue_stated).expect("encodes"),
        heads_now.clone(),
        None,
    );
    assert_ne!(env.receive_act(rogue_kr), Verdict::Counted);
    assert!(
        env.gate
            .folded
            .machine
            .key_record(&rogue_stated.id())
            .is_none()
    );

    // Parent-ancestry enforcement: a raw `machine.name_set` by Cedar whose parents predate
    // `cedar_open`'s GIVE act counts for nothing even though `cedar_open` stands at the tip.
    let cedar = env.invite_person("Cedar", PersonKind::Human);
    let heads_before_cedar_open = log::heads(&env.gate.store.snapshot());
    let cedar_open = env.give(
        Holder::person(cedar.id),
        None,
        &[open_power.clone()],
        GrantKind::Ordinary,
    );
    let predating_act = env.sign_raw(
        &cedar.keys,
        &cedar.key,
        KIND_NAME_SET,
        postcard::to_allocvec(&NameSet {
            machine: phone,
            name: DisplayName::try_from("Predated".to_string()).expect("valid"),
        })
        .expect("encodes"),
        heads_before_cedar_open,
        None,
    );
    assert_eq!(
        env.receive_act(predating_act),
        Verdict::CountsForNothing(core_machine::words::NOT_AN_OWNER)
    );
    env.take_back(cedar_open);
    assert_eq!(env.label_row(phone).as_deref(), Some("Desk"));

    // Actor-bearing frame rejected in fold even while Named opening Grant stands.
    let actor_bearing = env.sign_raw(
        &milo.keys,
        &milo.key,
        KIND_NAME_SET,
        postcard::to_allocvec(&NameSet {
            machine: phone,
            name: DisplayName::try_from("ActorFrame".to_string()).expect("valid"),
        })
        .expect("encodes"),
        log::heads(&env.gate.store.snapshot()),
        Some(milo.id.0),
    );
    assert_eq!(
        env.receive_act(actor_bearing),
        Verdict::CountsForNothing(core_machine::words::NOT_AN_OWNER)
    );
    assert_eq!(env.label_row(phone).as_deref(), Some("Desk"));

    // Direct fold entry checks (`fold_act` and `MachineFold::fold_act` via `SignedAct::parts`).
    check_direct_fold_entries(&env, &milo, phone);

    // 5. Owner takes back Milo's opening Grant once -> fresh call closes while ordinary power
    //    still stands.
    env.take_back(milo_open);
    assert_closed_set_name(&mut env, &milo, phone, "AfterRevoke", words::OWNERS_ONLY);
    assert_eq!(env.label_row(phone).as_deref(), Some("Desk"));

    // Eligible Agent (named on this machine via `machine.name_agent`) with ordinary power +
    // direct Owner Grant naming `setting.key.machine.owner_open.set_name`.
    let relay = env.invite_person("Relay", PersonKind::Agent);
    let relay_ord = env.give(
        Holder::person(relay.id),
        None,
        &[SET_NAME, powers::READ],
        GrantKind::Ordinary,
    );
    assert_closed_set_name(&mut env, &relay, home, "AgentClosed", words::OWNERS_ONLY);
    let relay_open = env.give(
        Holder::person(relay.id),
        None,
        &[open_power.clone()],
        GrantKind::Ordinary,
    );
    let CallAnswer::Done {
        receipt: relay_rcpt,
        ..
    } = env.device_call(
        &relay,
        SET_NAME,
        &NameArgs {
            machine: home,
            name: "Studio".into(),
        },
        vault_place(),
        None,
    )
    else {
        panic!("eligible Agent with Named opening Grant must succeed");
    };
    assert_name_set_receipt_and_act(
        &env,
        &relay_rcpt,
        relay.id,
        relay.pub_key(),
        home,
        "Studio",
        &[relay_ord.0, relay_open.0],
        &[setting_basis],
    );
    env.take_back(relay_open);
    assert_closed_set_name(&mut env, &relay, home, "AgentRevoked", words::OWNERS_ONLY);

    // Sibling key separation: `vault.owner_open.receipts` and `machine.home_pick` never open
    // `machine.set_name` (neither via Grant nor via Setting = true).
    let sib_receipts_key = Name::new("vault.owner_open.receipts");
    let sib_receipts_power = setting_key_power(&sib_receipts_key).expect("receipts power");
    let sib_home_pick_power =
        setting_key_power(&Name::new("machine.home_pick")).expect("home_pick power");
    let sib_grant = env.give(
        Holder::person(milo.id),
        None,
        &[sib_receipts_power, sib_home_pick_power],
        GrantKind::Ordinary,
    );
    env.owner_set_key(sib_receipts_key.clone(), Value::Bool(true));
    assert_closed_set_name(&mut env, &milo, phone, "SiblingBlocked", words::OWNERS_ONLY);
    env.owner_set_key(sib_receipts_key, Value::Bool(false));
    env.take_back(sib_grant);

    // 6. Change One — Setting `machine.owner_open.set_name = true` opens the verb to any eligible
    //    caller with ordinary `machine.set_name` power (recording `owner_open_setting_basis`),
    //    and setting it back to `false` closes it again.
    let non_owner_set = env.device_call(
        &milo,
        SETTING_SET,
        &SlotValue {
            key: key.clone(),
            place: SettingPlace::Vault,
            value: Value::Bool(true),
        },
        vault_place(),
        None,
    );
    assert!(
        matches!(non_owner_set, CallAnswer::Refused { .. }),
        "non-Owner must not flip risky owner_open Setting: {non_owner_set:?}"
    );

    let heads_before_setting = log::heads(&env.gate.store.snapshot());
    env.owner_set_key(key.clone(), Value::Bool(true));
    let setting_head_acts: Vec<_> = log::heads(&env.gate.store.snapshot())
        .into_iter()
        .filter_map(|id| log::act(&env.gate.store.snapshot(), &id))
        .collect();
    assert!(
        setting_head_acts.iter().any(|a| a.body.kind == ACT_SET),
        "setting.set act must appear at log head"
    );

    // Caller WITHOUT ordinary `machine.set_name` power stays refused even when K = true.
    let tessa = env.invite_person("Tessa", PersonKind::Human);
    let tessa_ans = env.device_call(
        &tessa,
        SET_NAME,
        &NameArgs {
            machine: phone,
            name: "NoOrdPower".into(),
        },
        vault_place(),
        None,
    );
    assert!(
        matches!(tessa_ans, CallAnswer::Refused { .. }),
        "ordinary verb power still required when K = true: {tessa_ans:?}"
    );

    // Milo (ordinary power only, no opening Grant) succeeds under SettingOpen!
    let CallAnswer::Done {
        receipt: setting_rcpt,
        ..
    } = env.device_call(
        &milo,
        SET_NAME,
        &NameArgs {
            machine: phone,
            name: "Field".into(),
        },
        vault_place(),
        None,
    )
    else {
        panic!("Milo with ordinary power must succeed when K = true");
    };
    assert_name_set_receipt_and_act(
        &env,
        &setting_rcpt,
        milo.id,
        milo.pub_key(),
        phone,
        "Field",
        &[milo_ord.0, setting_basis],
        &[milo_open.0, env.owner_grant.0],
    );
    assert_eq!(
        seen_name(&env.read_machines_as(Some(&milo)), phone).as_deref(),
        Some("Field")
    );

    // Predating Setting = true still counts for nothing in fold.
    let predating_setting = env.sign_raw(
        &oren.keys,
        &oren.key,
        KIND_NAME_SET,
        postcard::to_allocvec(&NameSet {
            machine: phone,
            name: DisplayName::try_from("BeforeSetting".to_string()).expect("valid"),
        })
        .expect("encodes"),
        heads_before_setting,
        None,
    );
    assert_eq!(
        env.receive_act(predating_setting),
        Verdict::CountsForNothing(core_machine::words::NOT_AN_OWNER)
    );
    assert_eq!(env.label_row(phone).as_deref(), Some("Field"));

    // Setting K back to false closes it again while ordinary power still stands.
    env.owner_set_key(key.clone(), Value::Bool(false));
    assert_closed_set_name(&mut env, &milo, phone, "AfterClose", words::OWNERS_ONLY);
    assert_closed_set_name(&mut env, &oren, phone, "AfterClose2", words::OWNERS_ONLY);
    assert_eq!(env.label_row(phone).as_deref(), Some("Field"));
    assert_eq!(env.label_row(home).as_deref(), Some("Studio"));

    // 7. Reopen from disk + peer fold (`exchange_until_quiet`) AFTER Grant revocations and
    //    `K = false`: display names set by both Milo (SettingOpen & Named) and Relay (Agent Named)
    //    survive projection, reopen, and peer fold!
    let mut env = env.reopen();
    assert_eq!(env.label_row(phone).as_deref(), Some("Field"));
    assert_eq!(env.label_row(home).as_deref(), Some("Studio"));
    let reopened_seen = env.read_machines_as(None);
    assert_eq!(seen_name(&reopened_seen, phone).as_deref(), Some("Field"));
    assert_eq!(seen_name(&reopened_seen, home).as_deref(), Some("Studio"));

    let sync_t = env.next_time();
    let sync = exchange_until_quiet(&mut env.gate, &mut peer, sync_t, 8);
    assert!(sync.quiet, "peer sync must settle");
    assert_eq!(label_in(&peer, phone).as_deref(), Some("Field"));
    assert_eq!(label_in(&peer, home).as_deref(), Some("Studio"));
    assert_eq!(peer.folded.machine.display_name(&phone), Some("Field"));
    assert_eq!(peer.folded.machine.display_name(&home), Some("Studio"));

    // Removed machine cannot be renamed even when opened.
    env.owner_done(REMOVE, &MachineArgs { machine: phone }, vault_place());
    env.owner_set_key(key.clone(), Value::Bool(true));
    assert_closed_set_name(&mut env, &milo, phone, "Removed", words::MACHINE_NOT_IN);
    env.owner_set_key(key, Value::Bool(false));

    // Preserved NoRootYet refusal.
    check_no_root_boundary();
}
