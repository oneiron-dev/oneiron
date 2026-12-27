//! Proves signed seat slot replacement and undo through a pack call in a rooted vault:
//! - A non-Owner carrier with ordinary scoped power uses a pack call to replace one role's offer
//!   list in `model.roles` at the observed slot heads.
//! - The signed `setting.set` act names those observed slot heads, is signed by the carrier's own
//!   key (never the Owner's), and folds under that carrier's own authority.
//! - Reading the new revision, undoing against it, and reopening the persisted vault restores the
//!   exact previous slot — including absence when inherited from a wider place, explicit `{}` vs
//!   absent distinction, and preserving other roles merged in the same slot.
//! - Signing stays strictly specific to `setting.seat_slot`: nested `setting.set` / `setting.clear`
//!   still fail with `gate.no_key_here`, stale/duplicate heads fail with `gate.stale`, and place
//!   and authority boundaries hold.

use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_checkin::{ProofKind as CheckinProofKind, Reply, classes};
use core_decls::grant::{Give, GrantKind, Holder, Reach, powers};
use core_decls::setting::{
    CompareRule, KEY_MODEL_ROLES, KeyDecl, PlaceKind, SeatSlotChange, SeatSlotDone,
    SeatSlotPrevious, SeatSlotWrite, SetBy, SettingPlace, Slot, SlotRevision, SlotStanding,
    SlotValue, Source, VERB_READ_SLOT, VERB_SEAT_SLOT, Value, ValueInForce,
};
use core_gate::call::read_held;
use core_gate::core_body::part_a::project as project_verbs;
use core_gate::core_body::part_a::setting::{self as setting_verbs, MarkMove};
use core_gate::core_body::part_b::{
    checkin as checkin_verbs, grant as grant_verbs, people as people_verbs,
};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::tick::TickBudget;
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, Receipt, Times};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    GrantAsked, HookOutcome, HookPoint, InnerCall, Pin, PlaceFrom, Undo, VerbDecl, Version,
};
use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
use core_people::{PersonId, PersonKind, Presented};
use core_project::moves::NewCard;
use core_project::{CardId, ProjectId, SignedRevision, Slice};
use core_rows::scope::{Moment, Place};
use core_rows::store::View;
use core_secret::{KeyHandle, Keystore, PublicKey};
use core_setting::{ACT_SET, SettingActPayload, SlotId, SlotWrite};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use tempfile::TempDir;

const PACK_MODEL: Name = Name::new("model");
const PACK_TRAIN: Name = Name::new("train");

const VERB_MODEL_PING: Name = Name::new("model.ping");
const VERB_TRAIN_READ: Name = Name::new("train.seat_read");
const VERB_TRAIN_REPLACE: Name = Name::new("train.seat_replace");
const VERB_TRAIN_UNDO: Name = Name::new("train.seat_undo");
const VERB_TRAIN_RAW_SET: Name = Name::new("train.raw_set");
const VERB_TRAIN_RAW_CLEAR: Name = Name::new("train.raw_clear");

const EFFECT_SEAT: Name = Name::new("train.seat_effect");
const WORD_BAD_INPUT: Name = Name::new("train.bad_input");

#[derive(Clone, Debug, Serialize, Deserialize)]
struct TrainReadArgs {
    place: SettingPlace,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct TrainReplaceArgs {
    place: SettingPlace,
    role: String,
    offers: Vec<String>,
    /// When `None`, the pack body reads the live revision first via `setting.read_slot`.
    /// When `Some`, the pack body passes these exact observed heads (for stale/duplicate testing).
    observed_heads: Option<Vec<Id>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct TrainUndoArgs {
    place: SettingPlace,
    role: String,
    seen: Vec<Id>,
    previous: SeatSlotPrevious,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct TrainRawSetArgs {
    place: SettingPlace,
    value: Value,
}

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn frame(args: &impl Serialize) -> Vec<u8> {
    ActInput {
        args: postcard::to_allocvec(args).expect("args encode"),
        ..ActInput::default()
    }
    .encode()
}

fn model_decl() -> Declaration {
    let mut d = Declaration::new(PACK_MODEL, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.verbs.push(VerbDecl::read(
        VERB_MODEL_PING,
        Name::new("model.ping_in"),
        Name::new("model.ping_out"),
    ));
    // Exact `model.roles` declaration shape from `pack-model-routing`.
    let empty = Value::Map(BTreeMap::new());
    d.keys.push(
        KeyDecl::new(
            KEY_MODEL_ROLES,
            empty.clone(),
            empty,
            CompareRule::NotComparable,
        )
        .at(&[
            PlaceKind::Vault,
            PlaceKind::Project,
            PlaceKind::Person,
            PlaceKind::Machine,
        ]),
    );
    d
}

fn train_decl() -> Declaration {
    let mut d = Declaration::new(PACK_TRAIN, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.effects.push(EffectDecl {
        name: EFFECT_SEAT,
        guarded: false,
    });
    d.words.error_words = vec![WORD_BAD_INPUT];
    d.verbs.push(VerbDecl::read(
        VERB_TRAIN_READ,
        Name::new("train.seat_read_in"),
        Name::new("train.seat_read_out"),
    ));
    d.verbs.push(VerbDecl::write(
        VERB_TRAIN_REPLACE,
        Name::new("train.seat_replace_in"),
        Name::new("train.seat_replace_out"),
        classes::REVERSIBLE_WORK,
        Undo::ByVerb {
            verb: VERB_TRAIN_UNDO,
        },
        &[EFFECT_SEAT],
    ));
    d.verbs.push(VerbDecl::write(
        VERB_TRAIN_UNDO,
        Name::new("train.seat_undo_in"),
        Name::new("train.seat_undo_out"),
        classes::REVERSIBLE_WORK,
        Undo::ByVerb {
            verb: VERB_TRAIN_REPLACE,
        },
        &[EFFECT_SEAT],
    ));
    d.verbs.push(VerbDecl::write(
        VERB_TRAIN_RAW_SET,
        Name::new("train.raw_set_in"),
        Name::new("train.raw_set_out"),
        classes::REVERSIBLE_WORK,
        Undo::ByVerb {
            verb: VERB_TRAIN_RAW_CLEAR,
        },
        &[EFFECT_SEAT],
    ));
    d.verbs.push(VerbDecl::write(
        VERB_TRAIN_RAW_CLEAR,
        Name::new("train.raw_clear_in"),
        Name::new("train.raw_clear_out"),
        classes::REVERSIBLE_WORK,
        Undo::ByVerb {
            verb: VERB_TRAIN_RAW_SET,
        },
        &[EFFECT_SEAT],
    ));
    d.grant_asked = GrantAsked {
        powers: [setting_verbs::SET, powers::READ].into_iter().collect(),
    };
    d
}

struct ModelBody {
    pin: Pin,
}

impl CompiledBody for ModelBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(
        &self,
        _name: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _input: &[u8],
        _core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        Ok(Answer::default())
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

struct TrainBody {
    pin: Pin,
}

impl CompiledBody for TrainBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(
        &self,
        name: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let inp: ActInput = postcard::from_bytes(input)
            .map_err(|_| Refusal::new(WORD_BAD_INPUT, "train input frame unreadable"))?;
        let decode_err = || Refusal::new(WORD_BAD_INPUT, "train args unreadable");
        if *name == VERB_TRAIN_READ {
            let a: TrainReadArgs = postcard::from_bytes(&inp.args).map_err(|_| decode_err())?;
            let inner = frame(&Slot {
                key: KEY_MODEL_ROLES,
                place: a.place,
            });
            return match core.call_verb(&VERB_READ_SLOT, &inner) {
                InnerCall::Done(bytes) => Ok(Answer {
                    output: bytes,
                    ..Answer::default()
                }),
                InnerCall::Refused(r) => Err(r),
                other => panic!("unexpected setting.read_slot answer: {other:?}"),
            };
        }
        if *name == VERB_TRAIN_REPLACE {
            let a: TrainReplaceArgs = postcard::from_bytes(&inp.args).map_err(|_| decode_err())?;
            let seen = match a.observed_heads {
                Some(heads) => heads,
                None => {
                    let read_in = frame(&Slot {
                        key: KEY_MODEL_ROLES,
                        place: a.place,
                    });
                    let bytes = match core.call_verb(&VERB_READ_SLOT, &read_in) {
                        InnerCall::Done(bytes) => bytes,
                        InnerCall::Refused(r) => return Err(r),
                        other => panic!("unexpected setting.read_slot answer: {other:?}"),
                    };
                    let rev: SlotRevision =
                        postcard::from_bytes(&bytes).expect("slot revision decodes");
                    rev.heads
                }
            };
            let req = SeatSlotWrite {
                place: a.place,
                role: a.role,
                seen,
                change: SeatSlotChange::Replace(a.offers),
            };
            return match core.call_verb(&VERB_SEAT_SLOT, &frame(&req)) {
                InnerCall::Done(bytes) => Ok(Answer {
                    output: bytes,
                    ..Answer::default()
                }),
                InnerCall::Refused(r) => Err(r),
                other => panic!("unexpected setting.seat_slot answer: {other:?}"),
            };
        }
        if *name == VERB_TRAIN_UNDO {
            let a: TrainUndoArgs = postcard::from_bytes(&inp.args).map_err(|_| decode_err())?;
            let req = SeatSlotWrite {
                place: a.place,
                role: a.role,
                seen: a.seen,
                change: SeatSlotChange::Restore(a.previous),
            };
            return match core.call_verb(&VERB_SEAT_SLOT, &frame(&req)) {
                InnerCall::Done(bytes) => Ok(Answer {
                    output: bytes,
                    ..Answer::default()
                }),
                InnerCall::Refused(r) => Err(r),
                other => panic!("unexpected setting.seat_slot answer: {other:?}"),
            };
        }
        if *name == VERB_TRAIN_RAW_SET {
            let a: TrainRawSetArgs = postcard::from_bytes(&inp.args).map_err(|_| decode_err())?;
            let req = SlotValue {
                key: KEY_MODEL_ROLES,
                place: a.place,
                value: a.value,
            };
            return match core.call_verb(&setting_verbs::SET, &frame(&req)) {
                InnerCall::Done(bytes) => Ok(Answer {
                    output: bytes,
                    ..Answer::default()
                }),
                InnerCall::Refused(r) => Err(r),
                other => panic!("unexpected setting.set answer: {other:?}"),
            };
        }
        if *name == VERB_TRAIN_RAW_CLEAR {
            let a: TrainReadArgs = postcard::from_bytes(&inp.args).map_err(|_| decode_err())?;
            let req = Slot {
                key: KEY_MODEL_ROLES,
                place: a.place,
            };
            return match core.call_verb(&setting_verbs::CLEAR, &frame(&req)) {
                InnerCall::Done(bytes) => Ok(Answer {
                    output: bytes,
                    ..Answer::default()
                }),
                InnerCall::Refused(r) => Err(r),
                other => panic!("unexpected setting.clear answer: {other:?}"),
            };
        }
        Err(Refusal::new(WORD_BAD_INPUT, format!("unknown verb {name}")))
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

struct Env {
    _dir: TempDir,
    store_dir: PathBuf,
    keys_dir: PathBuf,
    gate: Gate,
    owner: PersonId,
    owner_key: KeyHandle,
    owner_pub: PublicKey,
    clock: u64,
    seq: u64,
}

struct LocalCarrier {
    person: PersonId,
    key: KeyHandle,
    public: PublicKey,
}

struct RemoteCarrier {
    person: PersonId,
    device: Keystore,
    key: KeyHandle,
}

impl Env {
    fn open() -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let store_dir = dir.path().join("vault");
        let keys_dir = dir.path().join("keys");
        let m_decl = model_decl();
        let t_decl = train_decl();
        let m_body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(ModelBody { pin: m_decl.pin() });
        let t_body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(TrainBody { pin: t_decl.pin() });
        let keystore = Keystore::open(&keys_dir).expect("keystore opens");
        let gate = Gate::open(OpenArgs {
            store: StoreAt::Folder(store_dir.clone()),
            keystore,
            compiled: vec![m_decl.clone(), t_decl.clone()],
            bodies: vec![m_body, t_body],
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Alice".into(),
            times: at(1_000),
        })
        .expect("rooted gate opens");
        let owner = gate.folded.people.first_person().expect("first person");
        let owner_key = gate.signing_key.expect("owner signing key");
        let owner_pub = gate.keystore.public(&owner_key).expect("owner public key");
        let mut env = Self {
            _dir: dir,
            store_dir,
            keys_dir,
            gate,
            owner,
            owner_key,
            owner_pub,
            clock: 1_100,
            seq: 1,
        };
        // Install both compiled packs and tick them into force.
        for decl in [m_decl, t_decl] {
            let verb = Name::new("pack.install");
            let input = env.frame_for(&verb, decl.encode(), vault_place());
            env.owner_call_raw(verb, input, vault_place());
            let r = env.tick();
            assert!(
                r.refused.is_empty(),
                "install tick refused: {:?}",
                r.refused
            );
        }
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
            owner,
            owner_key,
            owner_pub,
            clock,
            seq,
        } = self;
        drop(gate);
        let m_decl = model_decl();
        let t_decl = train_decl();
        let m_body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(ModelBody { pin: m_decl.pin() });
        let t_body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(TrainBody { pin: t_decl.pin() });
        let keystore = Keystore::open(&keys_dir).expect("keystore reopens");
        let gate = Gate::open(OpenArgs {
            store: StoreAt::Folder(store_dir.clone()),
            keystore,
            compiled: vec![m_decl, t_decl],
            bodies: vec![m_body, t_body],
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Alice".into(),
            times: t,
        })
        .expect("rooted gate reopens");
        assert!(gate.folded.rooted, "reopened vault stays rooted");
        Self {
            _dir,
            store_dir,
            keys_dir,
            gate,
            owner,
            owner_key,
            owner_pub,
            clock,
            seq,
        }
    }

    fn next_time(&mut self) -> Times {
        self.clock += 10;
        at(self.clock)
    }

    fn next_call(&mut self, tag: &str) -> CallId {
        self.seq += 1;
        CallId::of(&[tag.as_bytes(), &self.seq.to_le_bytes()])
    }

    fn tick(&mut self) -> core_gate::tick::TickReport {
        let t = self.next_time();
        self.gate.tick(t, TickBudget::default())
    }

    fn frame_for(&self, verb: &Name, args: Vec<u8>, place: Place) -> Vec<u8> {
        let from = self
            .gate
            .tables
            .verbs
            .get(verb)
            .expect("verb in table")
            .decl
            .place;
        ActInput {
            place: (from == PlaceFrom::Input).then_some(place),
            args,
            ..ActInput::default()
        }
        .encode()
    }

    fn call_with_keystore(
        &mut self,
        tag: &str,
        ks: Option<&Keystore>,
        key: KeyHandle,
        verb: Name,
        input: Vec<u8>,
        place: Place,
    ) -> CallAnswer {
        let call = self.next_call(tag);
        let t = self.next_time();
        let message = self.gate.challenge_for(call, t).message();
        let purpose = core_people::proof::PURPOSE_CALLER_PROOF;
        let presented = match ks {
            Some(device) => Presented::Key {
                key: device.public(&key).expect("device public key"),
                signature: device.sign(&key, purpose, &message).expect("device sign"),
            },
            None => Presented::Key {
                key: self.gate.keystore.public(&key).expect("local public key"),
                signature: self
                    .gate
                    .keystore
                    .sign(&key, purpose, &message)
                    .expect("local sign"),
            },
        };
        let req = CallReq {
            call,
            verb,
            input,
            presented,
            for_whom: None,
            place,
        };
        self.gate.call(req, t)
    }

    fn owner_call_raw(&mut self, verb: Name, input: Vec<u8>, place: Place) -> (Vec<u8>, Receipt) {
        let key = self.owner_key;
        let tag = verb.as_str().to_string();
        match self.call_with_keystore(&tag, None, key, verb, input, place) {
            CallAnswer::Done { output, receipt } => (output, receipt),
            other => panic!("expected owner Done, got {other:?}"),
        }
    }

    fn owner_apply_or_approve<A: Serialize>(&mut self, verb: Name, args: &A, place: Place) {
        let input = self.frame_for(
            &verb,
            postcard::to_allocvec(args).expect("args encode"),
            place,
        );
        let key = self.owner_key;
        let tag = verb.as_str().to_string();
        match self.call_with_keystore(&tag, None, key, verb, input, place) {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { held, .. } => {
                let (row, _) = read_held(&self.gate.store.snapshot(), &held).expect("held row");
                let yes = checkin_verbs::AnswerArgs {
                    ask: row.ask,
                    effect: row.effect,
                    reply: Reply::ApproveOnce,
                    proof: CheckinProofKind::HolderKey,
                };
                let ans_in = self.frame_for(
                    &checkin_verbs::ANSWER,
                    postcard::to_allocvec(&yes).expect("yes encode"),
                    vault_place(),
                );
                self.owner_call_raw(checkin_verbs::ANSWER, ans_in, vault_place());
                let rep = self.tick();
                assert!(
                    rep.refused.is_empty(),
                    "approved held tick refused: {:?}",
                    rep.refused
                );
            }
            other => panic!("expected owner Done or Held, got {other:?}"),
        }
    }

    fn owner_done<A: Serialize, R: serde::de::DeserializeOwned>(
        &mut self,
        verb: Name,
        args: &A,
        place: Place,
    ) -> (R, Receipt) {
        let input = self.frame_for(
            &verb,
            postcard::to_allocvec(args).expect("args encode"),
            place,
        );
        let (out, receipt) = self.owner_call_raw(verb, input, place);
        (postcard::from_bytes(&out).expect("output decodes"), receipt)
    }

    fn call_local<A: Serialize>(
        &mut self,
        who: &LocalCarrier,
        tag: &str,
        verb: Name,
        args: &A,
        place: Place,
    ) -> CallAnswer {
        let input = self.frame_for(
            &verb,
            postcard::to_allocvec(args).expect("args encode"),
            place,
        );
        self.call_with_keystore(tag, None, who.key, verb, input, place)
    }

    fn call_remote<A: Serialize>(
        &mut self,
        who: &RemoteCarrier,
        tag: &str,
        verb: Name,
        args: &A,
        place: Place,
    ) -> CallAnswer {
        let input = self.frame_for(
            &verb,
            postcard::to_allocvec(args).expect("args encode"),
            place,
        );
        self.call_with_keystore(tag, Some(&who.device), who.key, verb, input, place)
    }

    fn enrol_local_carrier(&mut self, label: &str) -> LocalCarrier {
        let invite = people_verbs::InviteArgs {
            kind: PersonKind::Human,
            label: label.into(),
            lasts: 1_000_000,
            by_link: false,
            asks_account: false,
        };
        let (invited, _): (people_verbs::Invited, _) =
            self.owner_done(people_verbs::INVITE, &invite, vault_place());
        let _: (PersonId, _) = self.owner_done(
            people_verbs::ACCEPT,
            &people_verbs::InvitationArgs {
                invitation: invited.invitation,
            },
            vault_place(),
        );
        let key = self.gate.keystore.generate();
        let public = self.gate.keystore.public(&key).expect("carrier pubkey");
        let msg = possession_message(
            self.gate.folded.vault.vault(),
            invited.person,
            public,
            KeyClass::Device,
        );
        let possession = self
            .gate
            .keystore
            .sign(&key, PURPOSE_KEY_POSSESSION, &msg)
            .expect("possession sig");
        let enrol = people_verbs::EnrolKeyArgs {
            person: invited.person,
            key: public,
            class: KeyClass::Device,
            possession: Some(possession),
        };
        self.owner_apply_or_approve(people_verbs::ENROL_KEY, &enrol, vault_place());
        self.gate.keystore.save().expect("keystore saves");
        assert!(
            !self.gate.is_owner_person(invited.person.0),
            "carrier must not be an Owner"
        );
        LocalCarrier {
            person: invited.person,
            key,
            public,
        }
    }

    fn enrol_remote_carrier(&mut self, label: &str) -> RemoteCarrier {
        let invite = people_verbs::InviteArgs {
            kind: PersonKind::Human,
            label: label.into(),
            lasts: 1_000_000,
            by_link: false,
            asks_account: false,
        };
        let (invited, _): (people_verbs::Invited, _) =
            self.owner_done(people_verbs::INVITE, &invite, vault_place());
        let _: (PersonId, _) = self.owner_done(
            people_verbs::ACCEPT,
            &people_verbs::InvitationArgs {
                invitation: invited.invitation,
            },
            vault_place(),
        );
        let mut device = Keystore::in_memory();
        let key = device.generate();
        let public = device.public(&key).expect("remote pubkey");
        let msg = possession_message(
            self.gate.folded.vault.vault(),
            invited.person,
            public,
            KeyClass::Device,
        );
        let possession = device
            .sign(&key, PURPOSE_KEY_POSSESSION, &msg)
            .expect("possession sig");
        let enrol = people_verbs::EnrolKeyArgs {
            person: invited.person,
            key: public,
            class: KeyClass::Device,
            possession: Some(possession),
        };
        self.owner_apply_or_approve(people_verbs::ENROL_KEY, &enrol, vault_place());
        RemoteCarrier {
            person: invited.person,
            device,
            key,
        }
    }

    fn give(&mut self, holder: Holder, powers: &[Name], reach: Reach) {
        let g = Give {
            holder,
            role: None,
            powers: powers.iter().cloned().collect(),
            reach,
            kind: GrantKind::Ordinary,
            line_maxima: BTreeMap::new(),
            widens: None,
        };
        self.owner_apply_or_approve(grant_verbs::GIVE, &g, vault_place());
    }

    fn read_in_force(&mut self, who: &LocalCarrier, place: Place) -> ValueInForce {
        let ans = self.call_local(
            who,
            "read model.roles",
            setting_verbs::READ,
            &KEY_MODEL_ROLES,
            place,
        );
        let CallAnswer::Done { output, .. } = ans else {
            panic!("expected setting.read Done, got {ans:?}");
        };
        postcard::from_bytes(&output).expect("ValueInForce decodes")
    }

    fn start_project(&mut self, name: &str) -> (ProjectId, Place) {
        let root =
            core_project::read::root_project(&self.gate.store.snapshot()).expect("root project");
        let card = NewCard {
            name: name.into(),
            goal: None,
            lead: Some(self.owner),
            board: vec![self.owner],
            members: vec![self.owner],
            parents: vec![root],
            world: vault_place().world,
            slice: Slice::default(),
        };
        let proposal = project_verbs::CardProposal {
            card,
            shown_to: self.owner,
        };
        let (card_id, _): (CardId, _) =
            self.owner_done(project_verbs::PROPOSE, &proposal, vault_place());
        let row = core_project::moves::card(&self.gate.store.snapshot(), card_id).expect("card");
        let birth = core_project::moves::birth_of(&row);
        let signed = SignedRevision::sign(birth, self.owner, &self.gate.keystore, &self.owner_key)
            .expect("signed birth");
        let start = project_verbs::StartInput {
            card: card_id,
            signed: Some(signed),
        };
        let (started, _): (project_verbs::Started, _) =
            self.owner_done(project_verbs::START, &start, vault_place());
        let place = core_project::read::history(&self.gate.store.snapshot(), started.project)
            .into_iter()
            .next()
            .expect("started project revision")
            .body
            .place;
        (started.project, place)
    }

    fn train_read(
        &mut self,
        who: &LocalCarrier,
        slot_place: SettingPlace,
        call_place: Place,
    ) -> SlotRevision {
        let ans = self.call_local(
            who,
            "train.seat_read",
            VERB_TRAIN_READ,
            &TrainReadArgs { place: slot_place },
            call_place,
        );
        let CallAnswer::Done { output, .. } = ans else {
            panic!("expected train.seat_read Done, got {ans:?}");
        };
        postcard::from_bytes(&output).expect("SlotRevision decodes")
    }
}

fn expect_done<T: serde::de::DeserializeOwned>(ans: CallAnswer) -> (T, Receipt) {
    match ans {
        CallAnswer::Done { output, receipt } => (
            postcard::from_bytes(&output).expect("output decodes"),
            receipt,
        ),
        other => panic!("expected Done, got {other:?}"),
    }
}

fn expect_refused(ans: CallAnswer) -> Name {
    match ans {
        CallAnswer::Refused { refusal, .. } => refusal.word,
        other => panic!("expected Refused, got {other:?}"),
    }
}

fn map_of(entries: &[(&str, &[&str])]) -> Value {
    Value::Map(
        entries
            .iter()
            .map(|(role, offers)| {
                (
                    (*role).to_string(),
                    Value::List(
                        offers
                            .iter()
                            .map(|o| Value::Text((*o).to_string()))
                            .collect(),
                    ),
                )
            })
            .collect(),
    )
}

#[test]
fn signed_seat_slot() {
    let mut env = Env::open();
    assert!(env.gate.folded.rooted, "vault is rooted");

    let (project_id, project_place) = env.start_project("train-lab");
    let project_slot = SettingPlace::Project(project_id.0);

    // Owner seeds the Vault slot of `model.roles`; the root project slot stays absent (inherited).
    let vault_initial = map_of(&[("chat", &["vault-chat-v1"]), ("code", &["vault-code-v1"])]);
    let (_, vault_seed_receipt): (setting_verbs::Change, _) = env.owner_done(
        setting_verbs::SET,
        &SlotValue {
            key: KEY_MODEL_ROLES,
            place: SettingPlace::Vault,
            value: vault_initial.clone(),
        },
        vault_place(),
    );
    assert_eq!(vault_seed_receipt.acts.len(), 1);
    let vault_head_0 = vault_seed_receipt.acts[0].0;

    // Enrol a non-Owner carrier (`bob`) with ordinary scoped powers (no Owner role, no risky-key
    // Grant): vault-level `setting.set` for Setting's fold authority, and pack verbs scoped
    // strictly to `project_place` for the first scenario.
    let bob = env.enrol_local_carrier("Bob");
    let bob_holder = Holder::person(bob.person);
    env.give(
        bob_holder,
        &[setting_verbs::SET, powers::READ],
        Reach::Vault,
    );
    env.give(
        bob_holder,
        &[
            VERB_TRAIN_READ,
            VERB_TRAIN_REPLACE,
            VERB_TRAIN_UNDO,
            VERB_TRAIN_RAW_SET,
            VERB_TRAIN_RAW_CLEAR,
        ],
        Reach::At(project_place),
    );
    assert_ne!(bob.public, env.owner_pub);
    assert!(!env.gate.is_owner_person(bob.person.0));
    assert_eq!(
        env.gate
            .signing_key
            .and_then(|k| env.gate.keystore.public(&k)),
        Some(env.owner_pub),
        "Gate's default signing key stays the Owner's"
    );

    // =========================================================================
    // 1. Inherited absence at Project slot -> replace one role via pack call ->
    //    verify signed act names observed heads & folds under carrier's authority ->
    //    read new revision -> reject stale heads -> undo against new revision ->
    //    reopen from disk -> exact previous absence (inherited from Vault) is back.
    // =========================================================================
    let before_in_force = env.read_in_force(&bob, project_place);
    assert_eq!(before_in_force.value, vault_initial);
    assert_eq!(before_in_force.source, Source::Row(SettingPlace::Vault));

    let rev0 = env.train_read(&bob, project_slot, project_place);
    assert_eq!(rev0.value, None);
    assert_eq!(rev0.standing, SlotStanding::Empty);
    assert!(rev0.heads.is_empty());

    let (replaced, _) = expect_done::<SeatSlotDone>(env.call_local(
        &bob,
        "replace chat at inherited project slot",
        VERB_TRAIN_REPLACE,
        &TrainReplaceArgs {
            place: project_slot,
            role: "chat".into(),
            offers: vec!["trained-chat-v2".into()],
            observed_heads: None,
        },
        project_place,
    ));
    assert!(replaced.signed);
    assert_eq!(replaced.place, project_slot);
    assert_eq!(replaced.role, "chat");
    assert_eq!(replaced.previous, SeatSlotPrevious::SlotAbsent);
    assert_eq!(replaced.heads.len(), 1);
    let act1_id = replaced.heads[0];

    // Inspect the signed act in the vault log: signed by carrier's own key, naming observed heads `[]`.
    let act1 = core_vault::log::act(&env.gate.store.snapshot(), &core_vault::ActId(act1_id))
        .expect("signed seat replace act is in the log");
    assert_eq!(act1.body.kind, ACT_SET);
    assert_eq!(act1.body.signer, bob.public, "signed by carrier's own key");
    assert_ne!(act1.body.signer, env.owner_pub, "not signed by Owner's key");
    assert_eq!(
        act1.body.actor, None,
        "carrier signed directly, not impersonated"
    );
    let payload1 = SettingActPayload::decode(&act1.body.payload).expect("SettingActPayload");
    assert_eq!(
        payload1.writes,
        vec![SlotWrite::set(
            KEY_MODEL_ROLES,
            project_slot,
            &map_of(&[("chat", &["trained-chat-v2"])]),
            Vec::new(),
        )]
    );

    // Folded state and live read reflect the carrier's settled project slot; Vault is untouched.
    let after_replace = env.read_in_force(&bob, project_place);
    assert_eq!(
        after_replace.value,
        map_of(&[("chat", &["trained-chat-v2"])])
    );
    assert_eq!(after_replace.source, Source::Row(project_slot));
    assert_eq!(after_replace.standing, SlotStanding::Settled);
    assert_eq!(env.read_in_force(&bob, vault_place()).value, vault_initial);

    // Read the new revision through the pack call.
    let rev1 = env.train_read(&bob, project_slot, project_place);
    assert_eq!(rev1.value, Some(map_of(&[("chat", &["trained-chat-v2"])])));
    assert_eq!(rev1.standing, SlotStanding::Settled);
    assert_eq!(rev1.heads, vec![act1_id]);
    assert_eq!(
        env.gate.folded.setting.heads(&SlotId {
            key: KEY_MODEL_ROLES,
            place: project_slot,
        }),
        vec![act1_id]
    );

    // Stale and duplicate observed heads are refused with `gate.stale` and write nothing.
    let log_heads_before_stale = core_vault::log::heads(&env.gate.store.snapshot());
    assert_eq!(
        expect_refused(env.call_local(
            &bob,
            "undo with stale empty heads",
            VERB_TRAIN_UNDO,
            &TrainUndoArgs {
                place: project_slot,
                role: "chat".into(),
                seen: Vec::new(),
                previous: SeatSlotPrevious::SlotAbsent,
            },
            project_place,
        )),
        core_gate::words::STALE
    );
    assert_eq!(
        expect_refused(env.call_local(
            &bob,
            "undo with duplicate heads",
            VERB_TRAIN_UNDO,
            &TrainUndoArgs {
                place: project_slot,
                role: "chat".into(),
                seen: vec![act1_id, act1_id],
                previous: SeatSlotPrevious::SlotAbsent,
            },
            project_place,
        )),
        core_gate::words::STALE
    );
    assert_eq!(
        core_vault::log::heads(&env.gate.store.snapshot()),
        log_heads_before_stale,
        "stale seat calls append no signed act"
    );

    // Undo against the new revision (`rev1.heads`) restoring exact absence.
    let (undone, _) = expect_done::<SeatSlotDone>(env.call_local(
        &bob,
        "undo chat back to inherited absence",
        VERB_TRAIN_UNDO,
        &TrainUndoArgs {
            place: project_slot,
            role: "chat".into(),
            seen: rev1.heads.clone(),
            previous: replaced.previous.clone(),
        },
        project_place,
    ));
    assert!(undone.signed);
    assert_eq!(
        undone.previous,
        SeatSlotPrevious::Offers(vec![Value::Text("trained-chat-v2".into())])
    );
    assert_eq!(undone.heads.len(), 1);
    let act2_id = undone.heads[0];

    let act2 = core_vault::log::act(&env.gate.store.snapshot(), &core_vault::ActId(act2_id))
        .expect("signed seat undo act is in the log");
    assert_eq!(act2.body.signer, bob.public);
    assert_eq!(act2.body.actor, None);
    let payload2 = SettingActPayload::decode(&act2.body.payload).expect("SettingActPayload");
    assert_eq!(
        payload2.writes,
        vec![SlotWrite::clear(
            KEY_MODEL_ROLES,
            project_slot,
            vec![act1_id]
        )]
    );

    // Reopen from disk and confirm the exact previous absence (inherited from Vault) is back.
    let mut env = env.reopen();
    assert!(
        env.gate
            .store
            .snapshot()
            .get(&core_setting::value_row_key(
                &KEY_MODEL_ROLES,
                &project_slot
            ))
            .is_none(),
        "reopened project slot row must be absent"
    );
    let rev2 = env.train_read(&bob, project_slot, project_place);
    assert_eq!(rev2.value, None);
    assert_eq!(rev2.standing, SlotStanding::Settled);
    assert_eq!(rev2.heads, vec![act2_id]);

    let reopened_in_force = env.read_in_force(&bob, project_place);
    assert_eq!(reopened_in_force.value, vault_initial);
    assert_eq!(reopened_in_force.source, Source::Row(SettingPlace::Vault));

    // After a Clear, empty `seen: []` is stale; only `[act2_id]` is valid.
    assert_eq!(
        expect_refused(env.call_local(
            &bob,
            "replace with stale empty seen after clear",
            VERB_TRAIN_REPLACE,
            &TrainReplaceArgs {
                place: project_slot,
                role: "chat".into(),
                offers: vec!["stale-attempt".into()],
                observed_heads: Some(Vec::new()),
            },
            project_place,
        )),
        core_gate::words::STALE
    );

    // While `bob`'s pack verbs are scoped to `project_place`, calling `train.seat_replace` at
    // `vault_place()` is refused with `grant.missing_power`.
    assert_eq!(
        expect_refused(env.call_local(
            &bob,
            "project-scoped carrier refused at vault place",
            VERB_TRAIN_REPLACE,
            &TrainReplaceArgs {
                place: SettingPlace::Vault,
                role: "chat".into(),
                offers: vec!["out-of-scope".into()],
                observed_heads: Some(vec![vault_head_0]),
            },
            vault_place(),
        )),
        core_grant::words::MISSING_POWER
    );

    // =========================================================================
    // 2. Populated multi-role Vault slot -> replace ONLY `chat` (preserving `code`) ->
    //    read new revision -> undo against it -> reopen -> exact previous slot is back.
    // =========================================================================
    env.give(
        bob_holder,
        &[
            VERB_TRAIN_READ,
            VERB_TRAIN_REPLACE,
            VERB_TRAIN_UNDO,
            VERB_TRAIN_RAW_SET,
            VERB_TRAIN_RAW_CLEAR,
        ],
        Reach::Vault,
    );
    let v_rev0 = env.train_read(&bob, SettingPlace::Vault, vault_place());
    assert_eq!(v_rev0.value, Some(vault_initial.clone()));
    assert_eq!(v_rev0.heads, vec![vault_head_0]);

    let (v_replaced, _) = expect_done::<SeatSlotDone>(env.call_local(
        &bob,
        "replace chat in populated vault slot",
        VERB_TRAIN_REPLACE,
        &TrainReplaceArgs {
            place: SettingPlace::Vault,
            role: "chat".into(),
            offers: vec!["vault-chat-v2".into(), "vault-chat-fallback".into()],
            observed_heads: None,
        },
        vault_place(),
    ));
    assert_eq!(
        v_replaced.previous,
        SeatSlotPrevious::Offers(vec![Value::Text("vault-chat-v1".into())])
    );
    let v_act1_id = v_replaced.heads[0];
    let v_act1 = core_vault::log::act(&env.gate.store.snapshot(), &core_vault::ActId(v_act1_id))
        .expect("vault replace act");
    assert_eq!(v_act1.body.signer, bob.public);
    let v_payload1 = SettingActPayload::decode(&v_act1.body.payload).expect("payload");
    let expected_merged = map_of(&[
        ("chat", &["vault-chat-v2", "vault-chat-fallback"]),
        ("code", &["vault-code-v1"]),
    ]);
    assert_eq!(
        v_payload1.writes,
        vec![SlotWrite::set(
            KEY_MODEL_ROLES,
            SettingPlace::Vault,
            &expected_merged,
            vec![vault_head_0],
        )]
    );

    let v_rev1 = env.train_read(&bob, SettingPlace::Vault, vault_place());
    assert_eq!(v_rev1.value, Some(expected_merged));
    assert_eq!(v_rev1.heads, vec![v_act1_id]);

    let (v_undone, _) = expect_done::<SeatSlotDone>(env.call_local(
        &bob,
        "undo chat in vault slot",
        VERB_TRAIN_UNDO,
        &TrainUndoArgs {
            place: SettingPlace::Vault,
            role: "chat".into(),
            seen: v_rev1.heads.clone(),
            previous: v_replaced.previous.clone(),
        },
        vault_place(),
    ));
    let v_act2_id = v_undone.heads[0];

    let mut env = env.reopen();
    let v_rev2 = env.train_read(&bob, SettingPlace::Vault, vault_place());
    assert_eq!(v_rev2.value, Some(vault_initial.clone()));
    assert_eq!(v_rev2.heads, vec![v_act2_id]);
    assert_eq!(env.read_in_force(&bob, vault_place()).value, vault_initial);

    // =========================================================================
    // 3. Explicit empty map `{}` (`RoleAbsent`) stays explicit after undo, not cleared;
    //    and `SlotAbsent` undo preserves another role added concurrently before clearing.
    // =========================================================================
    let (chat_again, _) = expect_done::<SeatSlotDone>(env.call_local(
        &bob,
        "replace chat on cleared project slot",
        VERB_TRAIN_REPLACE,
        &TrainReplaceArgs {
            place: project_slot,
            role: "chat".into(),
            offers: vec!["concurrent-chat".into()],
            observed_heads: None,
        },
        project_place,
    ));
    assert_eq!(chat_again.previous, SeatSlotPrevious::SlotAbsent);
    let (code_added, _) = expect_done::<SeatSlotDone>(env.call_local(
        &bob,
        "add code alongside chat on project slot",
        VERB_TRAIN_REPLACE,
        &TrainReplaceArgs {
            place: project_slot,
            role: "code".into(),
            offers: vec!["concurrent-code".into()],
            observed_heads: None,
        },
        project_place,
    ));
    assert_eq!(code_added.previous, SeatSlotPrevious::RoleAbsent);
    let rev_both = env.train_read(&bob, project_slot, project_place);
    assert_eq!(
        rev_both.value,
        Some(map_of(&[
            ("chat", &["concurrent-chat"]),
            ("code", &["concurrent-code"]),
        ]))
    );
    // Undoing `chat` with `SlotAbsent` removes only `chat` and preserves `code`.
    let (undo_chat_only, _) = expect_done::<SeatSlotDone>(env.call_local(
        &bob,
        "undo chat with SlotAbsent while code stands",
        VERB_TRAIN_UNDO,
        &TrainUndoArgs {
            place: project_slot,
            role: "chat".into(),
            seen: rev_both.heads,
            previous: SeatSlotPrevious::SlotAbsent,
        },
        project_place,
    ));
    let rev_code_only = env.train_read(&bob, project_slot, project_place);
    assert_eq!(
        rev_code_only.value,
        Some(map_of(&[("code", &["concurrent-code"])]))
    );
    assert_eq!(rev_code_only.heads, undo_chat_only.heads);
    // Now undoing `code` with `SlotAbsent` empties the map and clears the slot back to absent.
    let (undo_last_role, _) = expect_done::<SeatSlotDone>(env.call_local(
        &bob,
        "undo last remaining role back to absent",
        VERB_TRAIN_UNDO,
        &TrainUndoArgs {
            place: project_slot,
            role: "code".into(),
            seen: rev_code_only.heads,
            previous: SeatSlotPrevious::SlotAbsent,
        },
        project_place,
    ));
    let act2_id = undo_last_role.heads[0];
    let rev_cleared_again = env.train_read(&bob, project_slot, project_place);
    assert_eq!(rev_cleared_again.value, None);
    assert_eq!(rev_cleared_again.heads, vec![act2_id]);

    let person_slot = SettingPlace::Person(bob.person.0);
    // Seed an explicit empty map `{}` at bob's person slot via direct `setting.seat_slot` Restore(RoleAbsent).
    let (seed_empty, _) = expect_done::<SeatSlotDone>(env.call_local(
        &bob,
        "bob seeds explicit empty map at person slot",
        VERB_SEAT_SLOT,
        &SeatSlotWrite {
            place: person_slot,
            role: "chat".into(),
            seen: Vec::new(),
            change: SeatSlotChange::Restore(SeatSlotPrevious::RoleAbsent),
        },
        vault_place(),
    ));
    assert!(seed_empty.signed);

    let (p_replaced, _) = expect_done::<SeatSlotDone>(env.call_local(
        &bob,
        "replace chat on explicit empty person slot",
        VERB_TRAIN_REPLACE,
        &TrainReplaceArgs {
            place: person_slot,
            role: "chat".into(),
            offers: vec!["person-chat".into()],
            observed_heads: None,
        },
        vault_place(),
    ));
    assert_eq!(p_replaced.previous, SeatSlotPrevious::RoleAbsent);
    let p_rev1 = env.train_read(&bob, person_slot, vault_place());
    let (_, _) = expect_done::<SeatSlotDone>(env.call_local(
        &bob,
        "undo chat back to explicit empty map",
        VERB_TRAIN_UNDO,
        &TrainUndoArgs {
            place: person_slot,
            role: "chat".into(),
            seen: p_rev1.heads,
            previous: SeatSlotPrevious::RoleAbsent,
        },
        vault_place(),
    ));
    let mut env = env.reopen();
    let p_after = env.read_in_force(&bob, vault_place());
    assert_eq!(p_after.value, Value::Map(BTreeMap::new()));
    assert_eq!(
        p_after.source,
        Source::Row(person_slot),
        "RoleAbsent keeps explicit empty slot rather than clearing to Vault"
    );

    // =========================================================================
    // 4. Signing path stays strictly specific to `setting.seat_slot` and enforces
    //    place, key-presence, scoped-power, and risky-mark boundaries.
    // =========================================================================
    // Ordinary nested `setting.set` and `setting.clear` still fail with `gate.no_key_here`.
    assert_eq!(
        expect_refused(env.call_local(
            &bob,
            "nested raw setting.set fails",
            VERB_TRAIN_RAW_SET,
            &TrainRawSetArgs {
                place: project_slot,
                value: map_of(&[("chat", &["raw-should-fail"])]),
            },
            project_place,
        )),
        core_gate::words::NO_KEY_HERE
    );
    assert_eq!(
        expect_refused(env.call_local(
            &bob,
            "nested raw setting.clear fails",
            VERB_TRAIN_RAW_CLEAR,
            &TrainReadArgs {
                place: project_slot
            },
            project_place,
        )),
        core_gate::words::NO_KEY_HERE
    );

    // Place mismatch: trying to write Vault slot from project-scoped call is refused.
    assert_eq!(
        expect_refused(env.call_local(
            &bob,
            "vault slot from project call refused",
            VERB_TRAIN_REPLACE,
            &TrainReplaceArgs {
                place: SettingPlace::Vault,
                role: "chat".into(),
                offers: vec!["wrong-place".into()],
                observed_heads: Some(vec![v_act2_id]),
            },
            project_place,
        )),
        core_gate::core_body::part_a::words::OUTSIDE_THE_PLACE
    );

    // Carrier with NO `setting.set` power is refused.
    let carol = env.enrol_local_carrier("Carol");
    env.give(
        Holder::person(carol.person),
        &[powers::READ, VERB_TRAIN_REPLACE],
        Reach::Vault,
    );
    assert_eq!(
        expect_refused(env.call_local(
            &carol,
            "carol lacks setting.set",
            VERB_TRAIN_REPLACE,
            &TrainReplaceArgs {
                place: project_slot,
                role: "chat".into(),
                offers: vec!["no-power".into()],
                observed_heads: Some(vec![act2_id]),
            },
            project_place,
        )),
        core_grant::words::MISSING_POWER
    );

    // Carrier with ONLY project-scoped `setting.set` (not vault-level, so fold would only count as Proposal)
    // is refused before signing rather than leaving a dead Pending proposal act.
    let dave = env.enrol_local_carrier("Dave");
    env.give(
        Holder::person(dave.person),
        &[powers::READ, VERB_TRAIN_REPLACE, setting_verbs::SET],
        Reach::At(project_place),
    );
    let heads_before_dave = core_vault::log::heads(&env.gate.store.snapshot());
    assert_eq!(
        expect_refused(env.call_local(
            &dave,
            "dave lacks vault setting.set for fold",
            VERB_TRAIN_REPLACE,
            &TrainReplaceArgs {
                place: project_slot,
                role: "chat".into(),
                offers: vec!["no-vault-fold-power".into()],
                observed_heads: Some(vec![act2_id]),
            },
            project_place,
        )),
        core_grant::words::MISSING_POWER
    );
    assert_eq!(
        core_vault::log::heads(&env.gate.store.snapshot()),
        heads_before_dave,
        "refused fold-authority call appends no signed act"
    );

    // Carrier whose key is NOT kept in this Gate's keystore is refused `gate.no_key_here`
    // (never silently signed by the Owner's key or another carrier's key).
    let eve = env.enrol_remote_carrier("Eve");
    env.give(
        Holder::person(eve.person),
        &[powers::READ, VERB_TRAIN_REPLACE, setting_verbs::SET],
        Reach::Vault,
    );
    assert_eq!(
        expect_refused(env.call_remote(
            &eve,
            "eve has no local key on gate",
            VERB_TRAIN_REPLACE,
            &TrainReplaceArgs {
                place: project_slot,
                role: "chat".into(),
                offers: vec!["no-local-key".into()],
                observed_heads: Some(vec![act2_id]),
            },
            project_place,
        )),
        core_gate::words::NO_KEY_HERE
    );

    // If Owner moves `model.roles` to Risky, ordinary carrier `bob` is refused `setting.risky_needs_owner`.
    env.owner_apply_or_approve(
        setting_verbs::MOVE_MARK,
        &MarkMove {
            key: KEY_MODEL_ROLES,
            to: SetBy::Risky,
        },
        vault_place(),
    );
    assert_eq!(
        expect_refused(env.call_local(
            &bob,
            "bob refused after owner marks model.roles risky",
            VERB_TRAIN_REPLACE,
            &TrainReplaceArgs {
                place: project_slot,
                role: "chat".into(),
                offers: vec!["risky-blocked".into()],
                observed_heads: Some(vec![act2_id]),
            },
            project_place,
        )),
        core_setting::words::RISKY_NEEDS_OWNER
    );
    assert_eq!(
        expect_refused(env.call_local(
            &bob,
            "bob refused risky even with stale heads",
            VERB_TRAIN_REPLACE,
            &TrainReplaceArgs {
                place: project_slot,
                role: "chat".into(),
                offers: vec!["risky-stale-probe".into()],
                observed_heads: Some(Vec::new()),
            },
            project_place,
        )),
        core_setting::words::RISKY_NEEDS_OWNER
    );
}

#[test]
fn signed_seat_slot_honors_active_limits_before_signing() {
    use core_base::fingerprint::Purpose;
    use core_grant::{Change as Edit, ChangeSet, GrantId, Limit, LimitKind};

    const LIMIT_PURPOSE: Purpose = Purpose::new("test.signed_seat_slot_limits");

    let mut env = Env::open();
    let (proj_a, place_a) = env.start_project("seat-limit-a");
    let (proj_b, place_b) = env.start_project("seat-limit-b");
    let slot_a = SettingPlace::Project(proj_a.0);
    let slot_b = SettingPlace::Project(proj_b.0);
    let key_power = core_grant::judge::setting_key_power(&KEY_MODEL_ROLES)
        .expect("setting.key.model.roles parses");

    // Enrol a second Owner with an owner-grade key (via their own recovery kit, matching
    // `laboratory/owner_keys.rs::owner_device`) so Owner Limits never hit last-owner lockout.
    let owner2 = {
        use core_people::acts::{PURPOSE_KIT_SECOND, kit_add_second, kit_message};
        use core_people::keys::{enrol_key, set_recovery_root_keys};
        use core_vault::{ActBody, SignedAct};

        let base = env.enrol_local_carrier("Owner2");
        env.owner_apply_or_approve(
            grant_verbs::MAKE_OWNER,
            &Holder::person(base.person),
            vault_place(),
        );
        let who = base.person;
        let vault = env.gate.folded.vault.vault();
        let peer = core_machine::MachineId(Id::of(LIMIT_PURPOSE, &[b"peer"]));
        let receive = |env: &mut Env, act: SignedAct| {
            let act_id = act.id();
            let t = env.next_time();
            env.gate.receive(
                peer,
                vec![core_replica::encode(&core_replica::Unit::Act(act))],
                t,
            );
            assert_eq!(
                core_vault::log::verdict(&env.gate.store.snapshot(), &act_id),
                Some(core_vault::log::Verdict::Counted),
                "kit act must fold as Counted"
            );
        };

        let mut root_ks = Keystore::in_memory();
        let root_key = root_ks.generate();
        let root_pub = root_ks.public(&root_key).expect("root pub");
        let mut anchor_ks = Keystore::in_memory();
        let anchor_key = anchor_ks.generate();
        let anchor_pub = anchor_ks.public(&anchor_key).expect("anchor pub");
        let root_poss = root_ks
            .sign(
                &root_key,
                PURPOSE_KEY_POSSESSION,
                &possession_message(vault, who, root_pub, KeyClass::RecoveryRoot),
            )
            .expect("root possession");
        let kit = set_recovery_root_keys(
            &env.gate.folded.people,
            who,
            root_pub,
            Some(anchor_pub),
            Some(root_poss),
        )
        .expect("kit draft");
        let snap = env.gate.store.snapshot();
        let mut parents = core_vault::log::heads(&snap);
        parents.sort();
        let seq = core_vault::log::signer_seq(&snap, &base.public).map_or(1, |s| s.last + 1);
        let kit_act = SignedAct::sign(
            ActBody {
                vault,
                kind: kit.kind,
                payload: kit.payload,
                signer: base.public,
                seq,
                parents,
                at: env.next_time().recording,
                actor: None,
            },
            &env.gate.keystore,
            &base.key,
        )
        .expect("sign kit");
        receive(&mut env, kit_act);

        let key = env.gate.keystore.generate();
        let public = env.gate.keystore.public(&key).expect("owner2 pubkey");
        let dev_poss = env
            .gate
            .keystore
            .sign(
                &key,
                PURPOSE_KEY_POSSESSION,
                &possession_message(vault, who, public, KeyClass::Device),
            )
            .expect("owner2 possession");
        let enrol = enrol_key(
            &env.gate.folded.people,
            who,
            public,
            KeyClass::Device,
            Some(dev_poss),
        )
        .expect("enrol draft");
        let snap = env.gate.store.snapshot();
        let mut parents = core_vault::log::heads(&snap);
        parents.sort();
        let mut body = ActBody {
            vault,
            kind: enrol.kind,
            payload: enrol.payload,
            signer: root_pub,
            seq: 1,
            parents,
            at: env.next_time().recording,
            actor: None,
        };
        let message = kit_message(&body, &body.payload);
        let second = anchor_ks
            .sign(&anchor_key, PURPOSE_KIT_SECOND, &message)
            .expect("anchor second");
        kit_add_second(&mut body, &second);
        let enrol_act = SignedAct::sign(body, &root_ks, &root_key).expect("sign enrol");
        receive(&mut env, enrol_act);

        env.gate.keystore.save().expect("keystore saves");
        assert!(env.gate.is_owner_person(who.0));
        assert!(
            env.gate
                .folded
                .people
                .key_record(&public)
                .is_some_and(|r| r.owner_grade),
            "owner2 key must be owner-grade"
        );
        LocalCarrier {
            person: who,
            key,
            public,
        }
    };

    // Bob: non-Owner carrier with ordinary vault `setting.set` Grant (for normal `model.roles`).
    let bob = env.enrol_local_carrier("BobLimit");
    env.give(
        Holder::person(bob.person),
        &[
            powers::READ,
            VERB_TRAIN_READ,
            VERB_TRAIN_REPLACE,
            setting_verbs::SET,
        ],
        Reach::Vault,
    );

    // Carol: non-Owner carrier with vault Owner-Grant naming `setting.key.model.roles` + `setting.set`
    // (for risky `model.roles`). Also grant `PACK_TRAIN` the key power so carried nested calls pass.
    let carol = env.enrol_local_carrier("CarolLimit");
    env.give(
        Holder::person(carol.person),
        &[
            powers::READ,
            VERB_TRAIN_READ,
            VERB_TRAIN_REPLACE,
            setting_verbs::SET,
            key_power.clone(),
        ],
        Reach::Vault,
    );
    env.give(
        core_decls::grant::pack_holder(&PACK_TRAIN),
        &[key_power.clone()],
        Reach::Vault,
    );

    let owner_grant_id = |env: &Env| -> GrantId {
        env.gate
            .folded
            .grant
            .standing_of(&Holder::person(env.owner))
            .into_iter()
            .find(|g| core_grant::judge::is_owner_grant(g))
            .expect("owner grant")
            .id
    };

    let mut issue_seq = 0u64;
    let mut release_seq = 0u64;
    let mut issue_limit = |env: &mut Env, subject: Holder, reach: Reach, kind: LimitKind| -> Id {
        issue_seq += 1;
        let change_set_id = Id::of(LIMIT_PURPOSE, &[b"limit", &issue_seq.to_le_bytes()]);
        let set = ChangeSet {
            change_set_id,
            authored_under: Some(owner_grant_id(env)),
            change: Edit::Block(Limit {
                subject,
                reach,
                kind,
                expires: None,
            }),
        };
        env.owner_apply_or_approve(grant_verbs::BLOCK, &set, vault_place());
        env.gate
            .folded
            .grant
            .limits(subject)
            .find(|l| l.change_set_id == change_set_id)
            .expect("issued limit folded")
            .id
    };
    let mut release_limit = |env: &mut Env, limit: Id| {
        release_seq += 1;
        let change_set_id = Id::of(LIMIT_PURPOSE, &[b"release", &release_seq.to_le_bytes()]);
        let set = ChangeSet {
            change_set_id,
            authored_under: Some(owner_grant_id(env)),
            change: Edit::ReleaseLimit(limit),
        };
        env.owner_apply_or_approve(grant_verbs::RELEASE, &set, vault_place());
    };

    let mut offer_seq = 0u64;
    let mut next_offer = |prefix: &str| -> String {
        offer_seq += 1;
        format!("{prefix}-{offer_seq}")
    };

    // Helper: direct `setting.seat_slot` call by a LocalCarrier (approving a Held check-in when
    // expected to succeed on a risky key as Owner).
    let direct_seat_call = |env: &mut Env,
                            who: &LocalCarrier,
                            tag: &str,
                            slot: SettingPlace,
                            call_place: Place,
                            seen: Vec<Id>,
                            offer: String|
     -> CallAnswer {
        env.call_local(
            who,
            tag,
            VERB_SEAT_SLOT,
            &SeatSlotWrite {
                place: slot,
                role: "chat".into(),
                seen,
                change: SeatSlotChange::Replace(vec![offer]),
            },
            call_place,
        )
    };
    let assert_slot_settled_with_offer =
        |env: &mut Env,
         reader: &LocalCarrier,
         slot: SettingPlace,
         call_place: Place,
         expected_offer: &str| {
            let in_force = env.read_in_force(reader, call_place);
            assert_eq!(
                in_force.source,
                Source::Row(slot),
                "expected slot {slot:?} in force after {expected_offer}"
            );
            assert_eq!(
                in_force.standing,
                SlotStanding::Settled,
                "expected settled slot {slot:?} after {expected_offer}"
            );
            assert_eq!(
                in_force.value,
                map_of(&[("chat", &[expected_offer])]),
                "expected settled chat offer {expected_offer} at {slot:?}"
            );
        };

    let expect_direct_landed = |env: &mut Env,
                                who: &LocalCarrier,
                                tag: &str,
                                slot: SettingPlace,
                                call_place: Place,
                                seen: Vec<Id>,
                                offer: String| {
        let heads_before = core_vault::log::heads(&env.gate.store.snapshot());
        match direct_seat_call(env, who, tag, slot, call_place, seen, offer.clone()) {
            CallAnswer::Done { output, .. } => {
                let done: SeatSlotDone = postcard::from_bytes(&output).expect("SeatSlotDone");
                assert!(done.signed);
                assert_slot_settled_with_offer(env, who, slot, call_place, &offer);
            }
            CallAnswer::Held { held, .. } => {
                let (row, _) = read_held(&env.gate.store.snapshot(), &held).expect("held row");
                let yes = checkin_verbs::AnswerArgs {
                    ask: row.ask,
                    effect: row.effect,
                    reply: Reply::ApproveOnce,
                    proof: CheckinProofKind::HolderKey,
                };
                let ans = env.call_local(
                    who,
                    "approve seat",
                    checkin_verbs::ANSWER,
                    &yes,
                    vault_place(),
                );
                assert!(
                    matches!(ans, CallAnswer::Done { .. }),
                    "approve failed: {ans:?}"
                );
                let rep = env.tick();
                assert!(
                    rep.refused.is_empty(),
                    "held tick refused: {:?}",
                    rep.refused
                );
                assert_slot_settled_with_offer(env, who, slot, call_place, &offer);
            }
            other => panic!("expected Done or Held for {tag}, got {other:?}"),
        }
        assert_ne!(
            core_vault::log::heads(&env.gate.store.snapshot()),
            heads_before,
            "landed direct seat_slot must advance log heads"
        );
    };

    // Baseline: Bob writes both projects under normal `model.roles`.
    let norm_a0 = next_offer("norm-a");
    let (done_a0, _) = expect_done::<SeatSlotDone>(env.call_local(
        &bob,
        "baseline normal a",
        VERB_TRAIN_REPLACE,
        &TrainReplaceArgs {
            place: slot_a,
            role: "chat".into(),
            offers: vec![norm_a0.clone()],
            observed_heads: None,
        },
        place_a,
    ));
    assert!(done_a0.signed);
    assert_slot_settled_with_offer(&mut env, &bob, slot_a, place_a, &norm_a0);

    let norm_b0 = next_offer("norm-b");
    let (done_b0, _) = expect_done::<SeatSlotDone>(env.call_local(
        &bob,
        "baseline normal b",
        VERB_TRAIN_REPLACE,
        &TrainReplaceArgs {
            place: slot_b,
            role: "chat".into(),
            offers: vec![norm_b0.clone()],
            observed_heads: None,
        },
        place_b,
    ));
    assert!(done_b0.signed);
    assert_slot_settled_with_offer(&mut env, &bob, slot_b, place_b, &norm_b0);

    // =========================================================================
    // 1. Normal `model.roles`: Deny, Restrict(ACT_SET), and Restrict(setting.key.model.roles)
    //    at `place_a` and `Vault` refuse BEFORE signing (zero new log heads), leave `proj_b`
    //    writable under `place_a`-scoped Limits, and restore authority cleanly on release.
    // =========================================================================
    let limit_kinds: [(&str, LimitKind); 3] = [
        ("deny", LimitKind::Deny),
        (
            "restrict_set",
            LimitKind::Restrict {
                removes: [ACT_SET].into(),
            },
        ),
        (
            "restrict_key",
            LimitKind::Restrict {
                removes: [key_power.clone()].into(),
            },
        ),
    ];

    for (reach_label, reach, check_b_open) in [
        ("project_a", Reach::At(place_a), true),
        ("vault", Reach::Vault, false),
    ] {
        for (kind_label, kind) in &limit_kinds {
            let lim = issue_limit(&mut env, Holder::person(bob.person), reach, kind.clone());
            let heads_before = core_vault::log::heads(&env.gate.store.snapshot());
            let refused = expect_refused(env.call_local(
                &bob,
                &format!("normal bob blocked {reach_label} {kind_label}"),
                VERB_TRAIN_REPLACE,
                &TrainReplaceArgs {
                    place: slot_a,
                    role: "chat".into(),
                    offers: vec![next_offer("blocked")],
                    observed_heads: Some(env.gate.folded.setting.heads(&SlotId {
                        key: KEY_MODEL_ROLES,
                        place: slot_a,
                    })),
                },
                place_a,
            ));
            assert_eq!(
                refused,
                core_grant::words::MISSING_POWER,
                "normal bob {reach_label}/{kind_label} must refuse MISSING_POWER"
            );
            assert_eq!(
                core_vault::log::heads(&env.gate.store.snapshot()),
                heads_before,
                "normal bob {reach_label}/{kind_label} must append zero log heads"
            );

            if check_b_open {
                let offer_b = next_offer("unaffected-b");
                let (done_b, _) = expect_done::<SeatSlotDone>(env.call_local(
                    &bob,
                    &format!("normal bob unaffected b {kind_label}"),
                    VERB_TRAIN_REPLACE,
                    &TrainReplaceArgs {
                        place: slot_b,
                        role: "chat".into(),
                        offers: vec![offer_b.clone()],
                        observed_heads: None,
                    },
                    place_b,
                ));
                assert!(done_b.signed);
                assert_slot_settled_with_offer(&mut env, &bob, slot_b, place_b, &offer_b);
            }

            release_limit(&mut env, lim);
            let offer_a = next_offer("restored-a");
            let (restored, _) = expect_done::<SeatSlotDone>(env.call_local(
                &bob,
                &format!("normal bob restored {reach_label} {kind_label}"),
                VERB_TRAIN_REPLACE,
                &TrainReplaceArgs {
                    place: slot_a,
                    role: "chat".into(),
                    offers: vec![offer_a.clone()],
                    observed_heads: None,
                },
                place_a,
            ));
            assert!(restored.signed);
            assert_slot_settled_with_offer(&mut env, &bob, slot_a, place_a, &offer_a);
        }
    }

    // Normal `model.roles` direct call by Owner2 under `Restrict { removes: [setting.key.model.roles] }`
    // reaches `seat::run::verify_folding_authority` and refuses `MISSING_POWER` before signing.
    let lim_o2_norm = issue_limit(
        &mut env,
        Holder::person(owner2.person),
        Reach::At(place_a),
        LimitKind::Restrict {
            removes: [key_power.clone()].into(),
        },
    );
    let heads_before_o2_norm = core_vault::log::heads(&env.gate.store.snapshot());
    let seen_a = env.gate.folded.setting.heads(&SlotId {
        key: KEY_MODEL_ROLES,
        place: slot_a,
    });
    assert_eq!(
        expect_refused(direct_seat_call(
            &mut env,
            &owner2,
            "normal owner2 key-limited a",
            slot_a,
            place_a,
            seen_a,
            next_offer("o2-norm-blocked"),
        )),
        core_grant::words::MISSING_POWER
    );
    assert_eq!(
        core_vault::log::heads(&env.gate.store.snapshot()),
        heads_before_o2_norm,
        "suppressed normal owner2 appends zero log heads"
    );
    let seen_b = env.gate.folded.setting.heads(&SlotId {
        key: KEY_MODEL_ROLES,
        place: slot_b,
    });
    expect_direct_landed(
        &mut env,
        &owner2,
        "normal owner2 unaffected b",
        slot_b,
        place_b,
        seen_b,
        next_offer("o2-norm-b"),
    );
    release_limit(&mut env, lim_o2_norm);
    let seen_a = env.gate.folded.setting.heads(&SlotId {
        key: KEY_MODEL_ROLES,
        place: slot_a,
    });
    expect_direct_landed(
        &mut env,
        &owner2,
        "normal owner2 restored a",
        slot_a,
        place_a,
        seen_a,
        next_offer("o2-norm-restored"),
    );

    // =========================================================================
    // 2. Risky `model.roles`: move mark to `SetBy::Risky`, then verify Limits
    //    on both Carol (Risky Owner-Grant holder via nested `train.seat_replace`)
    //    and Owner2 (direct `setting.seat_slot`) refuse BEFORE signing, preserve
    //    risky-before-stale ordering, leave `proj_b` writable, and restore on release.
    // =========================================================================
    env.owner_apply_or_approve(
        setting_verbs::MOVE_MARK,
        &MarkMove {
            key: KEY_MODEL_ROLES,
            to: SetBy::Risky,
        },
        vault_place(),
    );

    // Baseline: Carol writes `slot_a` cleanly under her vault Owner-Grant.
    let carol_base = next_offer("risky-carol-0");
    let (carol_ok, _) = expect_done::<SeatSlotDone>(env.call_local(
        &carol,
        "risky carol baseline",
        VERB_TRAIN_REPLACE,
        &TrainReplaceArgs {
            place: slot_a,
            role: "chat".into(),
            offers: vec![carol_base.clone()],
            observed_heads: None,
        },
        place_a,
    ));
    assert!(carol_ok.signed);
    assert_slot_settled_with_offer(&mut env, &carol, slot_a, place_a, &carol_base);

    for (reach_label, reach, check_b_open) in [
        ("project_a", Reach::At(place_a), true),
        ("vault", Reach::Vault, false),
    ] {
        // (a) Per-key Limit `Restrict { removes: [setting.key.model.roles] }` refuses
        //     `RISKY_NEEDS_OWNER` for both Carol (nested) and Owner2 (direct), even with stale heads.
        for (who_label, is_carol) in [("carol", true), ("owner2", false)] {
            let subject = if is_carol {
                Holder::person(carol.person)
            } else {
                Holder::person(owner2.person)
            };
            let lim = issue_limit(
                &mut env,
                subject,
                reach,
                LimitKind::Restrict {
                    removes: [key_power.clone()].into(),
                },
            );
            let heads_before = core_vault::log::heads(&env.gate.store.snapshot());
            let fresh_seen = env.gate.folded.setting.heads(&SlotId {
                key: KEY_MODEL_ROLES,
                place: slot_a,
            });
            for (seen_label, seen) in [("fresh", fresh_seen), ("stale", Vec::new())] {
                let ans = if is_carol {
                    env.call_local(
                        &carol,
                        &format!("risky carol key-limited {reach_label} {seen_label}"),
                        VERB_TRAIN_REPLACE,
                        &TrainReplaceArgs {
                            place: slot_a,
                            role: "chat".into(),
                            offers: vec![next_offer("risky-blocked")],
                            observed_heads: Some(seen),
                        },
                        place_a,
                    )
                } else {
                    direct_seat_call(
                        &mut env,
                        &owner2,
                        &format!("risky owner2 key-limited {reach_label} {seen_label}"),
                        slot_a,
                        place_a,
                        seen,
                        next_offer("risky-blocked"),
                    )
                };
                assert_eq!(
                    expect_refused(ans),
                    core_setting::words::RISKY_NEEDS_OWNER,
                    "risky {who_label} {reach_label}/{seen_label} must refuse RISKY_NEEDS_OWNER"
                );
            }
            assert_eq!(
                core_vault::log::heads(&env.gate.store.snapshot()),
                heads_before,
                "risky {who_label} {reach_label} key-limit must append zero log heads"
            );

            if check_b_open {
                if is_carol {
                    let offer_b = next_offer("risky-b");
                    let (done_b, _) = expect_done::<SeatSlotDone>(env.call_local(
                        &carol,
                        "risky carol unaffected b",
                        VERB_TRAIN_REPLACE,
                        &TrainReplaceArgs {
                            place: slot_b,
                            role: "chat".into(),
                            offers: vec![offer_b.clone()],
                            observed_heads: None,
                        },
                        place_b,
                    ));
                    assert!(done_b.signed);
                    assert_slot_settled_with_offer(&mut env, &carol, slot_b, place_b, &offer_b);
                } else {
                    let seen_b = env.gate.folded.setting.heads(&SlotId {
                        key: KEY_MODEL_ROLES,
                        place: slot_b,
                    });
                    expect_direct_landed(
                        &mut env,
                        &owner2,
                        "risky owner2 unaffected b",
                        slot_b,
                        place_b,
                        seen_b,
                        next_offer("risky-o2-b"),
                    );
                }
            }

            release_limit(&mut env, lim);
            if is_carol {
                let offer_a = next_offer("risky-carol-restored");
                let (restored, _) = expect_done::<SeatSlotDone>(env.call_local(
                    &carol,
                    &format!("risky carol restored {reach_label}"),
                    VERB_TRAIN_REPLACE,
                    &TrainReplaceArgs {
                        place: slot_a,
                        role: "chat".into(),
                        offers: vec![offer_a.clone()],
                        observed_heads: None,
                    },
                    place_a,
                ));
                assert!(restored.signed);
                assert_slot_settled_with_offer(&mut env, &carol, slot_a, place_a, &offer_a);
            } else {
                let seen_a = env.gate.folded.setting.heads(&SlotId {
                    key: KEY_MODEL_ROLES,
                    place: slot_a,
                });
                expect_direct_landed(
                    &mut env,
                    &owner2,
                    &format!("risky owner2 restored {reach_label}"),
                    slot_a,
                    place_a,
                    seen_a,
                    next_offer("risky-o2-restored"),
                );
            }
        }

        // (b) `setting.seat_slot` declares `power: SET` (`core/core-gate-bodies/src/core_body/setting.rs:147`),
        //     so `Deny` and `Restrict { removes: [ACT_SET] }` at `Reach::At(place_a)` or `Reach::Vault`
        //     lawfully stop both Carol and Owner2 at Gate admission (`core/core-gate/src/call.rs:2057`)
        //     with `MISSING_POWER` before `seat::run` (zero new log heads). Defense-in-depth enforcement
        //     inside `seat::run::verify_folding_authority` under these same Limits is proved directly by
        //     `core/core-gate/src/call/hands/seat.rs` (`verify_folding_authority_enforces_limits_directly`).
        for (who_label, is_carol) in [("carol", true), ("owner2", false)] {
            let subject = if is_carol {
                Holder::person(carol.person)
            } else {
                Holder::person(owner2.person)
            };
            for (kind_label, kind) in [
                ("deny", LimitKind::Deny),
                (
                    "restrict_set",
                    LimitKind::Restrict {
                        removes: [ACT_SET].into(),
                    },
                ),
            ] {
                let lim = issue_limit(&mut env, subject, reach, kind);
                let heads_before = core_vault::log::heads(&env.gate.store.snapshot());
                let seen_a = env.gate.folded.setting.heads(&SlotId {
                    key: KEY_MODEL_ROLES,
                    place: slot_a,
                });
                let ans = if is_carol {
                    env.call_local(
                        &carol,
                        &format!("risky carol {reach_label} {kind_label}"),
                        VERB_TRAIN_REPLACE,
                        &TrainReplaceArgs {
                            place: slot_a,
                            role: "chat".into(),
                            offers: vec![next_offer("risky-carol-blocked")],
                            observed_heads: Some(seen_a),
                        },
                        place_a,
                    )
                } else {
                    direct_seat_call(
                        &mut env,
                        &owner2,
                        &format!("risky owner2 {reach_label} {kind_label}"),
                        slot_a,
                        place_a,
                        seen_a,
                        next_offer("risky-o2-blocked"),
                    )
                };
                let refused = expect_refused(ans);
                assert_eq!(
                    refused,
                    core_grant::words::MISSING_POWER,
                    "risky {who_label} {reach_label}/{kind_label} must refuse MISSING_POWER at Gate admission"
                );
                assert_eq!(
                    core_vault::log::heads(&env.gate.store.snapshot()),
                    heads_before,
                    "risky {who_label} {reach_label}/{kind_label} must append zero log heads"
                );
                if check_b_open {
                    if is_carol {
                        let offer_b = next_offer("risky-carol-b");
                        let (done_b, _) = expect_done::<SeatSlotDone>(env.call_local(
                            &carol,
                            &format!("risky carol unaffected b {kind_label}"),
                            VERB_TRAIN_REPLACE,
                            &TrainReplaceArgs {
                                place: slot_b,
                                role: "chat".into(),
                                offers: vec![offer_b.clone()],
                                observed_heads: None,
                            },
                            place_b,
                        ));
                        assert!(done_b.signed);
                        assert_slot_settled_with_offer(&mut env, &carol, slot_b, place_b, &offer_b);
                    } else {
                        let seen_b = env.gate.folded.setting.heads(&SlotId {
                            key: KEY_MODEL_ROLES,
                            place: slot_b,
                        });
                        expect_direct_landed(
                            &mut env,
                            &owner2,
                            &format!("risky owner2 unaffected b {kind_label}"),
                            slot_b,
                            place_b,
                            seen_b,
                            next_offer("risky-o2-b"),
                        );
                    }
                }
                release_limit(&mut env, lim);
                if is_carol {
                    let offer_a = next_offer("risky-carol-restored");
                    let (restored, _) = expect_done::<SeatSlotDone>(env.call_local(
                        &carol,
                        &format!("risky carol restored {reach_label} {kind_label}"),
                        VERB_TRAIN_REPLACE,
                        &TrainReplaceArgs {
                            place: slot_a,
                            role: "chat".into(),
                            offers: vec![offer_a.clone()],
                            observed_heads: None,
                        },
                        place_a,
                    ));
                    assert!(restored.signed);
                    assert_slot_settled_with_offer(&mut env, &carol, slot_a, place_a, &offer_a);
                } else {
                    let seen_a = env.gate.folded.setting.heads(&SlotId {
                        key: KEY_MODEL_ROLES,
                        place: slot_a,
                    });
                    expect_direct_landed(
                        &mut env,
                        &owner2,
                        &format!("risky owner2 restored {reach_label} {kind_label}"),
                        slot_a,
                        place_a,
                        seen_a,
                        next_offer("risky-o2-restored"),
                    );
                }
            }
        }
    }
}
