//! Integration test for `old-openings-fold-as-grants` (`done.sh` target: `openings_after_refold`).
//!
//! Proves all three MUST PROVE scenarios on real local vaults, real Engine routes
//! (`machine.set_name` / `fold/machine_entry.rs`), and non-admin ordinary holders (no new role
//! defaults):
//! 1. Settled true `machine.owner_open.set_name` in an old-format signed vault becomes ONE
//!    revocable Grant source (`LegacyVaultOpening`, never `SettingOpen`) for eligible ordinary
//!    holders (including future eligible holders), surviving reopen, read-only rebuild
//!    (`Folded::from_log`), replay onto two local stores, and close-versus-reopen; plus unrooted
//!    `Folded::from_rows` and later `Gate::root`.
//! 2. Live Owner-parented `setting.key.machine.owner_open.set_name` scoped to one actor translates
//!    to `machine.power.set_name` on that same `GrantId`, distinguishes her from her peer, honors
//!    expiry/narrowing, and ends in one `grant.take_back`.
//! 3. Replay of a rename depending on the old opening, followed by its removal (both via
//!    `grant.take_back` of the revocable source and via `setting.set(false)`) and an independent
//!    concurrent branch + concurrent stale rename across distinct receive orders: old name stands,
//!    current authority agrees bit-for-bit.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_checkin::classes::{REVERSIBLE_WORK, WIDEN_OTHERS_GRANT};
use core_checkin::{Author, Mode, ModeRow, ProofKind, Reply, Subject, Whom, mode_row_id};
use core_decls::grant::{EndChoice, GrantId, GrantKind, Holder, Reach, owner_open_key, powers};
use core_decls::people::Invited;
use core_decls::setting::{SlotValue, Value};
use core_gate::call::HandedValue;
use core_gate::call::invitee::accept_on_own_proof;
use core_gate::core_body::part_b::checkin::{
    ANSWER, AnswerArgs, ModeChange, OPEN_ASKS, OpenAskSeen, WRITE_MODE_ROW,
};
use core_gate::core_body::part_b::grant::{GIVE, TAKE_BACK};
use core_gate::core_body::part_b::machine::{NameArgs, REDEEM, SET_NAME, SHOW_LINK, ShowLinkArgs};
use core_gate::core_body::part_b::people::{ACCEPT, INVITE, InvitationArgs, InviteArgs};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::receive::exchange_until_quiet;
use core_gate::tick::TickBudget;
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, Receipt, Times};
use core_gate_read::fold;
use core_gate_read::folded::{FoldContext, Folded};
use core_grant::fold::{
    Give, Narrow, TakeBack, act_kinds as grant_kinds, payload as grant_payload,
};
use core_grant::judge::setting_key_power;
use core_grant::rows::{GrantRow, TABLE_GRANT, read_body, translated_grant_row_key};
use core_grant::{
    ActPowerContext, ActPowerDescriptor, ActPowerJudgement, ActPowerQuery, ActPowerRoute,
    ActPowerSource, AgentReach, Giver, GrantState, act_power_name,
};
use core_machine::acts::{KIND_NAME_SET, NameSet};
use core_machine::pairing::{ChallengeBoundPin, LinkAnswer};
use core_machine::rows::TABLE_DISPLAY_NAME;
use core_machine::{DeviceClass, DisplayName, MachineClass, MachineId};
use core_pack_api::{ActInput, PlaceFrom};
use core_people::{PersonId, PersonKind, Presented};
use core_replica::{Unit, encode};
use core_rows::scope::{Moment, Place};
use core_rows::store::{RowKey, View};
use core_scope::ParentChain;
use core_secret::{KeyHandle, Keystore, PublicKey};
use core_setting::SettingPlace;
use core_vault::{ActBody, ActId, SignedAct, Verdict, log};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::PathBuf;
use tempfile::TempDir;

const TEST_P: Purpose = Purpose::new("test.openings_after_refold");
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
            first_person: "Owner".into(),
            times: at(1_000),
        })
        .expect("gate opens");
        let owner_id = gate.first_person().expect("first person");
        let mut env = Self {
            _dir: dir,
            store_dir,
            keys_dir,
            gate,
            owner_id,
            clock: 2_000,
            rooted,
        };
        env.allow_work_without_ask();
        env
    }

    fn reopen(self) -> Self {
        let Self {
            _dir,
            store_dir,
            keys_dir,
            gate,
            owner_id,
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
            first_person: "Owner".into(),
            times: at(clock),
        })
        .expect("gate reopens");
        Self {
            _dir,
            store_dir,
            keys_dir,
            gate,
            owner_id,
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
                for_whom: None,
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

    fn allow_work_without_ask(&mut self) {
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
        if self.rooted {
            let slot = core_setting::SlotId {
                key: key.clone(),
                place: SettingPlace::Vault,
            };
            let seen = self.gate.folded.setting.heads(&slot);
            let payload = core_setting::SettingActPayload {
                writes: vec![core_setting::SlotWrite::set(
                    key,
                    SettingPlace::Vault,
                    &value,
                    seen,
                )],
            }
            .encode();
            let owner_key = self.gate.signing_key.expect("owner signing key");
            let owner_pub = self.gate.keystore.public(&owner_key).expect("owner pub");
            let vault = self.gate.folded.vault.vault().expect("vault id");
            let seq =
                log::signer_seq(&self.gate.store.snapshot(), &owner_pub).map_or(0, |s| s.last) + 1;
            let mut parents = log::heads(&self.gate.store.snapshot());
            parents.sort();
            let body = ActBody {
                vault: Some(vault),
                kind: core_setting::ACT_SET,
                payload,
                signer: owner_pub,
                seq,
                parents,
                at: self.next_time().authority,
                actor: None,
            };
            let act = SignedAct::sign(body, &self.gate.keystore, &owner_key).expect("signs act");
            assert_eq!(self.receive_act(act), Verdict::Counted);
        } else {
            let row = core_setting::ValueRow {
                key: key.clone(),
                place: SettingPlace::Vault,
                value: core_setting::RowValue::Set(value),
                standing: core_decls::setting::SlotStanding::Settled,
            };
            let row_key = core_setting::value_row_key(&key, &SettingPlace::Vault);
            let batch = core_rows::store::Batch::new().put(core_rows::store::Draft::of(
                row_key,
                core_setting::KIND_VALUE,
                vault_place(),
                &row,
            ));
            let t = self.next_time();
            let call = CallId::of(&[b"legacy-unrooted-set", &t.recording.0.to_le_bytes()]);
            let owner = Holder::person(self.gate.folded.people.first_person().expect("first"));
            let plan = core_gate::open::plan_of(
                call,
                SETTING_SET,
                owner,
                core_gate::Origin::Host,
                core_gate::ReceiptEnd::Applied,
                batch,
            );
            core_gate::commit::commit_at(&mut self.gate, plan, t).expect("unrooted legacy row");
            let read = self.gate.read_state(t);
            self.gate.folded = std::sync::Arc::new(
                Folded::from_rows(&read.snapshot, &FoldContext::of(&read)).expect("from_rows"),
            );
        }
    }

    fn invite_human(&mut self, label: &str) -> Device {
        let invite = InviteArgs {
            kind: PersonKind::Human,
            label: label.into(),
            lasts: 86_400_000,
            by_link: self.rooted,
            asks_account: false,
        };
        let (raw, _) = self.owner_done(INVITE, &invite, vault_place());
        let mut keys = Keystore::in_memory();
        let key = keys.generate();
        if !self.rooted {
            let invited: Invited = postcard::from_bytes(&raw).expect("invited");
            self.owner_done(
                ACCEPT,
                &InvitationArgs {
                    invitation: invited.invitation,
                },
                vault_place(),
            );
            return Device {
                id: invited.person,
                keys,
                key,
            };
        }
        let handed: HandedValue = postcard::from_bytes(&raw).expect("handed value");
        let invited: Invited = postcard::from_bytes(&handed.answer).expect("invited");
        let secret: [u8; 32] = handed.value.as_slice().try_into().expect("secret");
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
        Device {
            id: invited.person,
            keys,
            key,
        }
    }

    fn give(&mut self, holder: Holder, powers_list: &[Name], kind: GrantKind) -> GrantId {
        let give = Give {
            holder,
            role: None,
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
            first_person: "Owner".into(),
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

    fn sign_raw(
        &mut self,
        keys: &Keystore,
        key: &KeyHandle,
        kind: Name,
        payload: Vec<u8>,
        mut parents: Vec<ActId>,
    ) -> SignedAct {
        let signer = keys.public(key).expect("signer pub");
        let vault = self.gate.folded.vault.vault().expect("vault id");
        let seq = log::signer_seq(&self.gate.store.snapshot(), &signer).map_or(0, |s| s.last) + 1;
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
            actor: None,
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

fn check_act_power_live(
    gate: &Gate,
    desc: &ActPowerDescriptor,
    person: PersonId,
    now_ms: u64,
) -> ActPowerJudgement {
    let pause = Value::Absent;
    let query = ActPowerQuery {
        descriptor: desc,
        holder: Holder::person(person),
        reach: &Reach::Vault,
        chain: &ParentChain::default(),
        route: ActPowerRoute::Direct {
            direct_owner_eligible: true,
            machine_reach: AgentReach::Acts,
            run_grants: None,
        },
        context: ActPowerContext::Live {
            authority_now: Moment(now_ms),
            recording_now: Moment(now_ms),
            pause_after: &pause,
            last_use_of: &|_| None,
        },
        role_presets: Some(gate.verbs.role_presets()),
    };
    gate.folded.act_power_at(&query)
}

fn make_pairing_pin(env: &mut Env) -> ChallengeBoundPin {
    let link = ShowLinkArgs {
        reach: Reach::Vault,
        answer: Some(LinkAnswer {
            owner: env.owner_id,
            class: MachineClass::Work,
        }),
        temporary: None,
    };
    let (offered, _) = env.owner_done(SHOW_LINK, &link, vault_place());
    postcard::from_bytes(&offered).expect("pairing pin")
}

fn open_joining_store(pin: &ChallengeBoundPin, clock: u64) -> (TempDir, Gate) {
    let dir = TempDir::new().expect("joining tempdir");
    let mut gate = Gate::open(OpenArgs {
        store: StoreAt::Folder(dir.path().join("vault")),
        keystore: Keystore::open(&dir.path().join("keys")).expect("joining keys"),
        compiled: vec![],
        bodies: vec![],
        ports: Ports::default(),
        start: Start::Joining,
        first_person: "Owner".into(),
        times: at(clock),
    })
    .expect("joining gate opens");
    gate.answer_pairing_as(pin, DeviceClass::Phone, at(clock + 1))
        .expect("joining store pins vault id");
    (dir, gate)
}

fn replay_acts_into_joining(
    pin: &ChallengeBoundPin,
    acts: &[SignedAct],
    clock: u64,
) -> (TempDir, Gate) {
    let (dir, mut gate) = open_joining_store(pin, clock);
    let from = MachineId(Id::of(TEST_P, &[b"replay-peer"]));
    let mut t = clock;
    for act in acts {
        t += 10;
        let report = gate.receive(from, vec![encode(&Unit::Act(act.clone()))], at(t));
        assert!(
            report.refused.is_empty(),
            "replay receive refused: {:?}",
            report.refused
        );
    }
    (dir, gate)
}

fn prove_legacy_settled_true_and_reopen_and_close() {
    let key = owner_open_key(SET_NAME.as_str()).expect("machine.owner_open.set_name");
    let branch_power = act_power_name(SET_NAME.as_str()).expect("machine.power.set_name");

    let mut env = Env::open(Start::OwnersKey);
    let (_peer_dir, mut peer_a, phone) = env.pair_peer();

    // Non-admin ordinary holders: explicit `machine.set_name` ONLY (no role, no new role default).
    let maya = env.invite_human("Maya");
    let noah = env.invite_human("Noah");
    let tessa = env.invite_human("TessaNoOrd");
    let maya_ord = env.give(Holder::person(maya.id), &[SET_NAME], GrantKind::Ordinary);
    let noah_ord = env.give(Holder::person(noah.id), &[SET_NAME], GrantKind::Ordinary);

    // Verify descriptor feed from in-force declarations exposes `machine.set_name` with empty defaults.
    let desc = env
        .gate
        .folded
        .act_power_descriptor(&env.gate.tables, &SET_NAME)
        .expect("active descriptor for machine.set_name");
    assert_eq!(desc.branch_power(), &branch_power);
    assert_eq!(desc.ordinary_power(), &SET_NAME);
    assert_eq!(desc.legacy_key(), Some(&key));
    assert!(
        desc.role_defaults()
            .contains(&core_decls::grant::roles::ADMIN)
    );
    assert!(
        desc.role_defaults()
            .contains(&core_decls::grant::roles::DEPUTY)
    );
    assert!(
        !desc
            .role_defaults()
            .contains(&core_decls::grant::roles::MEMBER)
    );

    // Before legacy opening: both non-admin holders are denied.
    assert!(!check_act_power_live(&env.gate, &desc, maya.id, 5_000).is_allowed());
    assert!(!check_act_power_live(&env.gate, &desc, noah.id, 5_000).is_allowed());

    // Legacy vault data: Owner sets `machine.owner_open.set_name = true` via old `setting.set`.
    env.owner_set_key(key.clone(), Value::Bool(true));

    // Check effective Grant result itself (NOT SettingOpen!): both Maya and Noah get Allowed under
    // the EXACT SAME revocable Grant source id; Tessa without ordinary power stays Missing.
    let maya_j = check_act_power_live(&env.gate, &desc, maya.id, 5_000);
    let noah_j = check_act_power_live(&env.gate, &desc, noah.id, 5_000);
    assert!(!check_act_power_live(&env.gate, &desc, tessa.id, 5_000).is_allowed());

    let (source_id, source_ids) = match maya_j.allowed().and_then(|a| a.primary()) {
        Some(ActPowerSource::LegacyVaultOpening {
            grant,
            giver,
            reach,
            legacy_key,
            source_ids,
            ordinary_grants,
        }) => {
            assert_eq!(*giver, Giver::Person(env.owner_id));
            assert_eq!(*reach, Reach::Vault);
            assert_eq!(legacy_key, &key);
            assert!(!source_ids.is_empty());
            assert_eq!(ordinary_grants, &vec![maya_ord]);
            (*grant, source_ids.clone())
        }
        other => panic!("expected LegacyVaultOpening source for Maya, got {other:?}"),
    };
    match noah_j.allowed().and_then(|a| a.primary()) {
        Some(ActPowerSource::LegacyVaultOpening {
            grant,
            ordinary_grants,
            ..
        }) => {
            assert_eq!(
                *grant, source_id,
                "both holders must share the same revocable Grant source id"
            );
            assert_eq!(ordinary_grants, &vec![noah_ord]);
        }
        other => panic!("expected LegacyVaultOpening source for Noah, got {other:?}"),
    }

    // Materialized projection row was written in the same commit as the Setting write!
    let legacy_row_key = RowKey::by_id(TABLE_GRANT, source_id.0);
    let legacy_row = env
        .gate
        .store
        .snapshot()
        .get(&legacy_row_key)
        .expect("LegacyOpening row projected into TABLE_GRANT");
    assert!(matches!(
        read_body::<GrantRow>(&legacy_row),
        Some(GrantRow::LegacyOpening(g)) if g.id == source_id && g.state == GrantState::Standing
    ));

    // Future eligible holder added AFTER the old Setting write also qualifies under the same source!
    let liam = env.invite_human("LiamFuture");
    let _liam_ord = env.give(Holder::person(liam.id), &[SET_NAME], GrantKind::Ordinary);
    assert_eq!(
        check_act_power_live(&env.gate, &desc, liam.id, 6_000)
            .allowed()
            .and_then(|a| a.primary())
            .map(ActPowerSource::grant_id),
        Some(source_id)
    );

    // Both Maya and Noah rename the machine through the real `machine.set_name` path!
    assert!(matches!(
        env.device_call(
            &maya,
            SET_NAME,
            &NameArgs {
                machine: phone,
                name: "Harbor".into(),
            },
            vault_place(),
        ),
        CallAnswer::Done { .. }
    ));
    assert_eq!(label_in(&env.gate, phone).as_deref(), Some("Harbor"));

    assert!(matches!(
        env.device_call(
            &noah,
            SET_NAME,
            &NameArgs {
                machine: phone,
                name: "Lighthouse".into(),
            },
            vault_place(),
        ),
        CallAnswer::Done { .. }
    ));
    assert_eq!(label_in(&env.gate, phone).as_deref(), Some("Lighthouse"));

    // Read-only `Folded::from_log` derives the exact same source id and Grant judgement.
    {
        let t = env.next_time();
        let read = env.gate.read_state(t);
        let ro = Folded::from_log(&read.snapshot, &FoldContext::of(&read)).expect("from_log");
        assert_eq!(
            ro.grant
                .legacy_opening(&source_id)
                .map(|(g, s)| (&g.source_ids, s)),
            Some((&source_ids, GrantState::Standing))
        );
    }

    // Reopen from disk and verify source id, Grant state, and rename effect survive.
    let mut env = env.reopen();
    assert_eq!(label_in(&env.gate, phone).as_deref(), Some("Lighthouse"));
    assert_eq!(
        check_act_power_live(&env.gate, &desc, maya.id, 10_000)
            .allowed()
            .and_then(|a| a.primary())
            .map(ActPowerSource::grant_id),
        Some(source_id)
    );
    assert_eq!(
        check_act_power_live(&env.gate, &desc, noah.id, 10_000)
            .allowed()
            .and_then(|a| a.primary())
            .map(ActPowerSource::grant_id),
        Some(source_id)
    );

    // Replay on TWO separate local stores (Store A via real peer exchange, Store B via fresh
    // joining store receiving the signed log directly) and compare source ids and effects!
    let sync_t = env.next_time();
    let ex = exchange_until_quiet(&mut env.gate, &mut peer_a, sync_t, 8);
    assert!(ex.quiet, "peer A sync must settle");

    let ordered_acts: Vec<SignedAct> = env
        .gate
        .folded
        .order()
        .iter()
        .filter_map(|id| log::act(&env.gate.store.snapshot(), id))
        .collect();
    let pin_b = make_pairing_pin(&mut env);
    let (_peer_b_dir, peer_b) = replay_acts_into_joining(&pin_b, &ordered_acts, 20_000);

    for (label, peer_gate) in [("store_a", &peer_a), ("store_b", &peer_b)] {
        assert_eq!(
            peer_gate.folded.machine.display_name(&phone),
            Some("Lighthouse"),
            "{label}: display_name matches"
        );
        assert_eq!(
            label_in(peer_gate, phone).as_deref(),
            Some("Lighthouse"),
            "{label}: display_name row matches"
        );
        let pm = check_act_power_live(peer_gate, &desc, maya.id, 25_000);
        let pn = check_act_power_live(peer_gate, &desc, noah.id, 25_000);
        assert_eq!(
            pm.allowed()
                .and_then(|a| a.primary())
                .map(ActPowerSource::grant_id),
            Some(source_id),
            "{label}: Maya source id matches"
        );
        assert_eq!(
            pn.allowed()
                .and_then(|a| a.primary())
                .map(ActPowerSource::grant_id),
            Some(source_id),
            "{label}: Noah source id matches"
        );
    }

    // Close-versus-reopen: Owner revokes `source_id` via `grant.take_back` WITHOUT changing the
    // old Setting key; source is consumed and cannot spring back on reopen or replay!
    env.take_back(source_id);
    assert_eq!(
        env.gate
            .folded
            .grant
            .legacy_opening(&source_id)
            .map(|(_, s)| s),
        Some(GrantState::Ended)
    );
    assert!(!check_act_power_live(&env.gate, &desc, maya.id, 30_000).is_allowed());
    assert!(!check_act_power_live(&env.gate, &desc, noah.id, 30_000).is_allowed());
    assert!(!check_act_power_live(&env.gate, &desc, liam.id, 30_000).is_allowed());
    assert!(matches!(
        env.device_call(
            &maya,
            SET_NAME,
            &NameArgs {
                machine: phone,
                name: "AfterTakeBack".into(),
            },
            vault_place(),
        ),
        CallAnswer::Held { .. }
    ));

    // Reopen from disk: consumed source MUST NOT spring back!
    let mut env = env.reopen();
    assert_eq!(
        env.gate
            .folded
            .grant
            .legacy_opening(&source_id)
            .map(|(_, s)| s),
        Some(GrantState::Ended)
    );
    assert!(!check_act_power_live(&env.gate, &desc, maya.id, 35_000).is_allowed());
    assert!(matches!(
        env.device_call(
            &noah,
            SET_NAME,
            &NameArgs {
                machine: phone,
                name: "StillClosed".into(),
            },
            vault_place(),
        ),
        CallAnswer::Held { .. }
    ));
    assert_eq!(label_in(&env.gate, phone).as_deref(), Some("Lighthouse"));

    // Unrooted (`Folded::from_rows`) + reopen + later rooting (`Gate::root`):
    // (a) Standing settled true carries across reopen and rooting into a rooted LegacyOpeningGrant.
    let mut unrooted = Env::open(Start::NoRootYet);
    let u_holder = unrooted.invite_human("UnrootedHolder");
    let _u_ord = unrooted.give(
        Holder::person(u_holder.id),
        &[SET_NAME],
        GrantKind::Ordinary,
    );
    unrooted.owner_set_key(key.clone(), Value::Bool(true));
    let u_desc = unrooted
        .gate
        .folded
        .act_power_descriptor(&unrooted.gate.tables, &SET_NAME)
        .expect("unrooted descriptor");
    let u_src = check_act_power_live(&unrooted.gate, &u_desc, u_holder.id, 10_000)
        .allowed()
        .and_then(|a| a.primary())
        .map(ActPowerSource::grant_id)
        .expect("from_rows derives standing legacy opening");
    let mut unrooted = unrooted.reopen();
    assert_eq!(
        check_act_power_live(&unrooted.gate, &u_desc, u_holder.id, 15_000)
            .allowed()
            .and_then(|a| a.primary())
            .map(ActPowerSource::grant_id),
        Some(u_src)
    );
    let root_t = unrooted.next_time();
    unrooted
        .gate
        .root(Start::OwnersKey, root_t)
        .expect("later rooting succeeds");
    unrooted.rooted = true;
    assert!(
        unrooted
            .gate
            .folded
            .grant
            .legacy_opening_for_verb(&SET_NAME)
            .is_some(),
        "standing unrooted legacy opening translates on later rooting"
    );

    // (b) Closed unrooted legacy opening stays closed across reopen AND later rooting!
    let mut unrooted_closed = Env::open(Start::NoRootYet);
    let uc_holder = unrooted_closed.invite_human("UnrootedClosedHolder");
    let _uc_ord = unrooted_closed.give(
        Holder::person(uc_holder.id),
        &[SET_NAME],
        GrantKind::Ordinary,
    );
    unrooted_closed.owner_set_key(key, Value::Bool(true));
    let uc_src = check_act_power_live(&unrooted_closed.gate, &u_desc, uc_holder.id, 10_000)
        .allowed()
        .and_then(|a| a.primary())
        .map(ActPowerSource::grant_id)
        .expect("unrooted opening stands");
    unrooted_closed.take_back(uc_src);
    let mut unrooted_closed = unrooted_closed.reopen();
    assert!(
        !check_act_power_live(&unrooted_closed.gate, &u_desc, uc_holder.id, 15_000).is_allowed()
    );
    let root_t2 = unrooted_closed.next_time();
    unrooted_closed
        .gate
        .root(Start::OwnersKey, root_t2)
        .expect("rooting after close succeeds");
    unrooted_closed.rooted = true;
    assert!(
        unrooted_closed
            .gate
            .folded
            .grant
            .legacy_opening_for_verb(&SET_NAME)
            .is_none(),
        "closed unrooted opening must NOT spring back after later rooting"
    );
}

fn prove_owner_parented_setting_key_grant_and_one_take_back() {
    let key = owner_open_key(SET_NAME.as_str()).expect("machine.owner_open.set_name");
    let sk_power = setting_key_power(&key).expect("setting.key.machine.owner_open.set_name");
    let branch_power = act_power_name(SET_NAME.as_str()).expect("machine.power.set_name");

    let mut env = Env::open(Start::OwnersKey);
    let (_peer_dir, _peer, phone) = env.pair_peer();
    let clara = env.invite_human("Clara");
    let diego = env.invite_human("Diego");
    let clara_ord = env.give(Holder::person(clara.id), &[SET_NAME], GrantKind::Ordinary);
    let _diego_ord = env.give(Holder::person(diego.id), &[SET_NAME], GrantKind::Ordinary);

    // Import live Owner-parented `setting.key.machine.owner_open.set_name` scoped to Clara alone.
    let clara_open = env.give(
        Holder::person(clara.id),
        &[sk_power.clone()],
        GrantKind::Ordinary,
    );

    // Reopen from disk to ensure translation is derived deterministically on load.
    let mut env = env.reopen();
    let desc = env
        .gate
        .folded
        .act_power_descriptor(&env.gate.tables, &SET_NAME)
        .expect("descriptor");

    // Materialized TranslatedGrant row exists for `clara_open` in `TABLE_GRANT`.
    let tr_row = env
        .gate
        .store
        .snapshot()
        .get(&translated_grant_row_key(clara_open))
        .expect("TranslatedGrant row projected in TABLE_GRANT");
    assert!(matches!(
        read_body::<GrantRow>(&tr_row),
        Some(GrantRow::TranslatedGrant { grant, ref powers })
            if grant == clara_open && powers.contains_key(&branch_power)
    ));

    // Clara is authorized under the EXACT SAME GrantId `clara_open`; Diego is NOT!
    let clara_j = check_act_power_live(&env.gate, &desc, clara.id, 10_000);
    match clara_j.allowed().and_then(|a| a.primary()) {
        Some(ActPowerSource::Explicit {
            grant,
            giver,
            reach,
            translated_from,
            base_power_grant,
            proposal_only,
        }) => {
            assert_eq!(*grant, clara_open, "same Grant id preserved");
            assert_eq!(*giver, Giver::Person(env.owner_id));
            assert_eq!(*reach, Reach::Vault);
            assert_eq!(translated_from.as_ref(), Some(&key));
            assert_eq!(*base_power_grant, Some(clara_ord));
            assert!(!proposal_only);
        }
        other => panic!("expected translated Explicit Grant source for Clara, got {other:?}"),
    }
    assert!(
        !check_act_power_live(&env.gate, &desc, diego.id, 10_000).is_allowed(),
        "scoped Grant for Clara must not authorize peer Diego"
    );

    // Clara renames machine via real `machine.set_name`; Diego is refused!
    assert!(matches!(
        env.device_call(
            &clara,
            SET_NAME,
            &NameArgs {
                machine: phone,
                name: "Beacon".into(),
            },
            vault_place(),
        ),
        CallAnswer::Done { .. }
    ));
    assert_eq!(label_in(&env.gate, phone).as_deref(), Some("Beacon"));
    assert!(matches!(
        env.device_call(
            &diego,
            SET_NAME,
            &NameArgs {
                machine: phone,
                name: "DiegoDenied".into(),
            },
            vault_place(),
        ),
        CallAnswer::Held { .. }
    ));

    // One take-back on `clara_open` ends it completely!
    env.take_back(clara_open);
    assert!(!check_act_power_live(&env.gate, &desc, clara.id, 15_000).is_allowed());
    assert!(matches!(
        env.device_call(
            &clara,
            SET_NAME,
            &NameArgs {
                machine: phone,
                name: "ClaraAfterRevoke".into(),
            },
            vault_place(),
        ),
        CallAnswer::Held { .. }
    ));

    // Expired and narrowed Owner-parented `setting.key.*` Grants are denied too.
    let exp_grant = env.give(
        Holder::person(diego.id),
        &[sk_power.clone()],
        GrantKind::OrdinaryEnding {
            end: EndChoice::At(Moment(50_000)),
        },
    );
    assert_eq!(
        check_act_power_live(&env.gate, &desc, diego.id, 49_999)
            .allowed()
            .and_then(|a| a.primary())
            .map(ActPowerSource::grant_id),
        Some(exp_grant)
    );
    assert!(!check_act_power_live(&env.gate, &desc, diego.id, 50_000).is_allowed());

    // Narrowing `setting.key.<K>` translates to removing `machine.power.set_name` too!
    let narrow_act = {
        let owner_key = env.gate.signing_key.expect("owner key");
        let owner_pub = env.gate.keystore.public(&owner_key).unwrap();
        let vault = env.gate.folded.vault.vault().unwrap();
        let seq = log::signer_seq(&env.gate.store.snapshot(), &owner_pub).map_or(0, |s| s.last) + 1;
        let mut parents = log::heads(&env.gate.store.snapshot());
        parents.sort();
        let body = ActBody {
            vault: Some(vault),
            kind: grant_kinds::NARROW,
            payload: grant_payload(&Narrow {
                grant: exp_grant,
                at: Reach::Vault,
                removes: [sk_power].into(),
                lower_maxima: BTreeMap::new(),
            }),
            signer: owner_pub,
            seq,
            parents,
            at: env.next_time().authority,
            actor: None,
        };
        SignedAct::sign(body, &env.gate.keystore, &owner_key).unwrap()
    };
    assert_eq!(env.receive_act(narrow_act), Verdict::Proved);
    assert!(!check_act_power_live(&env.gate, &desc, diego.id, 49_000).is_allowed());

    // Reopen from disk keeps all revocations & narrowings intact.
    let env = env.reopen();
    assert!(!check_act_power_live(&env.gate, &desc, clara.id, 49_000).is_allowed());
    assert!(!check_act_power_live(&env.gate, &desc, diego.id, 49_000).is_allowed());
    assert_eq!(label_in(&env.gate, phone).as_deref(), Some("Beacon"));
}

fn prove_replay_in_different_receive_orders() {
    let key = owner_open_key(SET_NAME.as_str()).expect("machine.owner_open.set_name");

    // (A) Removal via `grant.take_back` of the revocable legacy opening source + independent branch
    //     + concurrent stale rename across 4 distinct causal receive orders!
    let mut env = Env::open(Start::OwnersKey);
    let (_peer_dir, _peer, phone) = env.pair_peer();
    let maya = env.invite_human("MayaOrder");
    let noah = env.invite_human("NoahOrder");
    let eli = env.invite_human("EliIndep");
    let tessa = env.invite_human("TessaTarget");
    let _maya_ord = env.give(Holder::person(maya.id), &[SET_NAME], GrantKind::Ordinary);
    let _noah_ord = env.give(Holder::person(noah.id), &[SET_NAME], GrantKind::Ordinary);
    let _eli_give = env.give(
        Holder::person(eli.id),
        &[powers::GIVE, powers::READ],
        GrantKind::Ordinary,
    );

    // Owner enables legacy `machine.owner_open.set_name = true`.
    env.owner_set_key(key.clone(), Value::Bool(true));
    let desc = env
        .gate
        .folded
        .act_power_descriptor(&env.gate.tables, &SET_NAME)
        .expect("descriptor");
    let source_id = check_act_power_live(&env.gate, &desc, maya.id, 10_000)
        .allowed()
        .and_then(|a| a.primary())
        .map(ActPowerSource::grant_id)
        .expect("legacy opening source");
    let prefix_order: Vec<ActId> = env.gate.folded.order().to_vec();
    let prefix_acts: Vec<SignedAct> = prefix_order
        .iter()
        .filter_map(|id| log::act(&env.gate.store.snapshot(), id))
        .collect();
    let heads_at_open = log::heads(&env.gate.store.snapshot());

    // 1. Maya performs real rename `R1` ("Granite") depending on the old opening.
    let r1_rcpt = match env.device_call(
        &maya,
        SET_NAME,
        &NameArgs {
            machine: phone,
            name: "Granite".into(),
        },
        vault_place(),
    ) {
        CallAnswer::Done { receipt, .. } => receipt,
        other => panic!("expected Maya rename Done, got {other:?}"),
    };
    let r1_act = log::act(&env.gate.store.snapshot(), &r1_rcpt.acts[0]).expect("R1 act");
    assert_eq!(label_in(&env.gate, phone).as_deref(), Some("Granite"));

    // 2. Owner removes the opening via `grant.take_back(source_id)` AFTER `R1`.
    let (_, tb_rcpt) = env.owner_done(TAKE_BACK, &TakeBack { grant: source_id }, vault_place());
    let tb_act = log::act(&env.gate.store.snapshot(), &tb_rcpt.acts[0]).expect("TB act");

    // 3. Independent branch `B_indep` (Eli giving `memory.read` to Tessa, branching from `heads_at_open`).
    let b_indep = env.sign_raw(
        &eli.keys,
        &eli.key,
        grant_kinds::GIVE,
        grant_payload(&Give::new(
            Holder::person(tessa.id),
            None,
            [powers::READ].into(),
            Reach::Vault,
            GrantKind::Ordinary,
        )),
        heads_at_open.clone(),
    );
    let b_indep_grant = GrantId::of(&[&b_indep.id().0.to_stored()]);

    // 4. Concurrent stale rename `R_conc` by Noah (branching from `heads_at_open`, unseen by `TB`).
    let r_conc = env.sign_raw(
        &noah.keys,
        &noah.key,
        KIND_NAME_SET,
        postcard::to_allocvec(&NameSet {
            machine: phone,
            name: DisplayName::try_from("StaleFork".to_string()).unwrap(),
        })
        .unwrap(),
        heads_at_open,
    );

    let tail_orders: Vec<[SignedAct; 4]> = vec![
        [
            r1_act.clone(),
            tb_act.clone(),
            b_indep.clone(),
            r_conc.clone(),
        ],
        [
            b_indep.clone(),
            r1_act.clone(),
            r_conc.clone(),
            tb_act.clone(),
        ],
        [
            r_conc.clone(),
            r1_act.clone(),
            tb_act.clone(),
            b_indep.clone(),
        ],
        [
            r1_act.clone(),
            r_conc.clone(),
            b_indep.clone(),
            tb_act.clone(),
        ],
    ];

    let pin_replay = make_pairing_pin(&mut env);
    let mut grants_seen = Vec::new();
    for (idx, tail) in tail_orders.iter().enumerate() {
        let mut all = prefix_acts.clone();
        all.extend(tail.iter().cloned());
        let (_dir, store) =
            replay_acts_into_joining(&pin_replay, &all, 40_000 + idx as u64 * 1_000);

        // Old name ("Granite") stands!
        assert_eq!(
            store.folded.machine.display_name(&phone),
            Some("Granite"),
            "order {idx}: old rename depending on old opening must stand"
        );
        assert_eq!(
            label_in(&store, phone).as_deref(),
            Some("Granite"),
            "order {idx}: display name row must be Granite"
        );
        // Concurrent rename reached by proved take-back counts for nothing!
        assert!(
            matches!(
                log::verdict(&store.store.snapshot(), &r_conc.id()),
                Some(Verdict::CountsForNothing(_))
            ),
            "order {idx}: concurrent rename unseen by take-back must not count"
        );
        // Independent branch counted!
        assert!(
            store
                .folded
                .grant
                .standing_of(&Holder::person(tessa.id))
                .iter()
                .any(|g| g.id == b_indep_grant),
            "order {idx}: independent branch grant must stand"
        );
        // Current authority agrees: source is Ended and both Maya and Noah are Missing!
        assert_eq!(
            store
                .folded
                .grant
                .legacy_opening(&source_id)
                .map(|(_, s)| s),
            Some(GrantState::Ended),
            "order {idx}: legacy source must be Ended"
        );
        assert!(
            !check_act_power_live(&store, &desc, maya.id, 60_000).is_allowed(),
            "order {idx}: Maya must now be denied"
        );
        assert!(
            !check_act_power_live(&store, &desc, noah.id, 60_000).is_allowed(),
            "order {idx}: Noah must now be denied"
        );
        // Also exercise explicit late `fold::refold` and verify identical result!
        let refold_step = fold::refold(&store.read_state(at(65_000)), 0).expect("late refold");
        assert_eq!(
            refold_step.next.grant, store.folded.grant,
            "order {idx}: late refold agrees"
        );
        assert_eq!(
            refold_step.next.machine.display_name(&phone),
            Some("Granite"),
            "order {idx}: late refold keeps Granite"
        );
        grants_seen.push(store.folded.grant.clone());
    }
    for pair in grants_seen.windows(2) {
        assert_eq!(
            pair[0], pair[1],
            "current Grant authority must agree bit-for-bit across all receive orders"
        );
    }

    // (B) Also prove removal via legacy `setting.set(machine.owner_open.set_name, false)` +
    //     independent branch in different receive orders!
    let mut env2 = Env::open(Start::OwnersKey);
    let (_peer_dir2, _peer2, phone2) = env2.pair_peer();
    let m2 = env2.invite_human("MayaS2");
    let e2 = env2.invite_human("EliS2");
    let t2 = env2.invite_human("TessaS2");
    let _ = env2.give(Holder::person(m2.id), &[SET_NAME], GrantKind::Ordinary);
    let _ = env2.give(
        Holder::person(e2.id),
        &[powers::GIVE, powers::READ],
        GrantKind::Ordinary,
    );
    env2.owner_set_key(key.clone(), Value::Bool(true));
    let prefix2: Vec<SignedAct> = env2
        .gate
        .folded
        .order()
        .iter()
        .filter_map(|id| log::act(&env2.gate.store.snapshot(), id))
        .collect();
    let heads2 = log::heads(&env2.gate.store.snapshot());
    let r1_2_rcpt = match env2.device_call(
        &m2,
        SET_NAME,
        &NameArgs {
            machine: phone2,
            name: "Basalt".into(),
        },
        vault_place(),
    ) {
        CallAnswer::Done { receipt, .. } => receipt,
        other => panic!("expected rename Done: {other:?}"),
    };
    let r1_2 = log::act(&env2.gate.store.snapshot(), &r1_2_rcpt.acts[0]).unwrap();
    env2.owner_set_key(key, Value::Bool(false));
    let s2_id = *env2.gate.folded.order().last().unwrap();
    let s2_act = log::act(&env2.gate.store.snapshot(), &s2_id).unwrap();
    let b2 = env2.sign_raw(
        &e2.keys,
        &e2.key,
        grant_kinds::GIVE,
        grant_payload(&Give::new(
            Holder::person(t2.id),
            None,
            [powers::READ].into(),
            Reach::Vault,
            GrantKind::Ordinary,
        )),
        heads2,
    );

    let pin_replay2 = make_pairing_pin(&mut env2);
    let mut grants2 = Vec::new();
    for tail in [
        [r1_2.clone(), s2_act.clone(), b2.clone()],
        [b2.clone(), r1_2.clone(), s2_act.clone()],
        [r1_2, b2, s2_act],
    ] {
        let mut all = prefix2.clone();
        all.extend(tail);
        let (_dir, store) = replay_acts_into_joining(&pin_replay2, &all, 80_000);
        assert_eq!(store.folded.machine.display_name(&phone2), Some("Basalt"));
        assert!(!check_act_power_live(&store, &desc, m2.id, 90_000).is_allowed());
        assert!(
            store
                .folded
                .grant
                .legacy_opening_for_verb(&SET_NAME)
                .is_none()
        );
        grants2.push(store.folded.grant.clone());
    }
    assert_eq!(grants2[0], grants2[1]);
    assert_eq!(grants2[1], grants2[2]);
}

#[test]
fn openings_after_refold() {
    prove_legacy_settled_true_and_reopen_and_close();
    prove_owner_parented_setting_key_grant_and_one_take_back();
    prove_replay_in_different_receive_orders();
}
