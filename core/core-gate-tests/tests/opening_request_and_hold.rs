//! End-to-end integration test for row `opening-request-and-hold`:
//! wires `checkin.request_opening`, single-hold reservation (`gate.opening`), Owner answer
//! (`checkin.answer` on rooted, unrooted, and hosted vaults), and verified execution/resume
//! (`ApproveOnce` via `OwnerAccessBound::from_once` and `ApproveAlways` via live exact-`Give`
//! `OwnerAccess::Named`) on the real Gate.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_checkin::keys::OPENING_REASK_MS;
use core_checkin::mode::TABLE_MODE_ROW;
use core_checkin::{
    AskState, Author, Mode, ModeRow, ProofKind, Reply, Subject, Whom, WithdrawReason,
    classes::REVERSIBLE_WORK,
};
use core_decls::grant::{GrantId, GrantKind, Holder, Reach, owner_open_key, pack_holder, powers};
use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, SlotValue, Value};
use core_gate::call::invitee::accept_on_own_proof;
use core_gate::call::{
    HandedValue, deny_opening, opening_key, read_held, read_measurement, resume_held,
};
use core_gate::commit::{commit_at, find_call};
use core_gate::core_body::part_a::memory::{PUT_ENTITY, PutEntityInput};
use core_gate::core_body::part_a::pack::{LIST_VERBS, Nothing, VerbListed};
use core_gate::core_body::part_a::scope::MAKE_ROOM;
use core_gate::core_body::part_b::checkin::{
    ANSWER, AnswerArgs, ModeChange, OPEN_ASKS, OpenAskSeen, OpenSudoArgs, WITHDRAW, WithdrawArgs,
};
use core_gate::core_body::part_b::machine::ShowLinkArgs;
use core_gate::core_body::part_b::opening_request::{OpeningOutcome, words as req_words};
use core_gate::core_body::part_b::people::{InviteArgs, Invited, PutOutArgs};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::tick::TickBudget;
use core_gate::{
    ActHeader, CallAnswer, CallId, CallReq, CommitPlan, Gate, Origin, Ports, Receipt, ReceiptEnd,
    Times,
};
use core_gate_read::carry::{self, CarrySession};
use core_gate_read::judge::{judge_power, powers_at, prove_actor};
use core_gate_read::opening::{
    ENGINE_WARNING_KEY_ONLY, ENGINE_WARNING_WITH_ACT, OpeningBinding, OpeningChoice,
    OpeningPreview, OpeningRequest, OpeningSource, OpeningTarget, REQUEST_OPENING, engine_warning,
};
use core_grant::fold::{Give, TakeBack};
use core_grant::judge::{is_owner_grant, setting_key_power};
use core_machine::MachineClass;
use core_machine::acts::AgentNamed;
use core_machine::pairing::{ChallengeBoundPin, LinkAnswer};
use core_memory::{Mark, PresenceState, mark_key_of};
use core_pack_api::{
    ActContext, ActInput, Answer, Audience, BodyForm, CompiledBody, CoreCalls, Declaration,
    EffectDecl, HookOutcome, HookPoint, InnerCall, Pin, PlaceFrom, ShownTo, Undo, VerbDecl,
    Version,
};
use core_people::acts::PutOutHow;
use core_people::acts::{
    KeyClass, PURPOSE_KEY_POSSESSION, PURPOSE_KIT_SECOND, kit_add_second, kit_message,
    possession_message,
};
use core_people::keys::{enrol_key, set_recovery_root_keys};
use core_people::proof::PURPOSE_CALLER_PROOF;
use core_people::{PersonId, PersonKind, Presented};
use core_replica::{MarkUnit, Unit};
use core_rows::memory::TABLE_ENTITY;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, KindDecl, Row, RowKey, Shape, Stamp, View};
use core_run::{SpawnParent, TABLE_SPAWN, WorkId};
use core_secret::{KeyHandle, Keystore, PublicKey, Signature};
use core_setting::SettingPlace;
use core_vault::{ActBody, SignedAct, log};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use tempfile::TempDir;

const TEST_P: Purpose = Purpose::new("test.opening_request_and_hold");
const PACK: Name = Name::new("opening_probe");
const VERB_WRITE: Name = Name::new("opening_probe.write");
const VERB_WRITE_SECOND: Name = Name::new("opening_probe.write_second");
const VERB_WRITE_GUARDED: Name = Name::new("opening_probe.write_guarded");
const VERB_WRITE_INPUT_PLACE: Name = Name::new("opening_probe.write_input_place");
const VERB_WRITE_SHOWN: Name = Name::new("opening_probe.write_shown");
const VERB_READ: Name = Name::new("opening_probe.read");
const VERB_LIST_AS_PACK: Name = Name::new("opening_probe.list_as_pack");
const KIND_MARKER: Name = Name::new("opening_probe.marker");
const KIND_NOTE: Name = Name::new("opening_probe.note");
const EFFECT_MARK: Name = Name::new("opening_probe.mark");
const EFFECT_GUARDED: Name = Name::new("opening_probe.guarded");
const WORD_CLOSED: Name = Name::new("opening_probe.closed");
const WORD_FRAME: Name = Name::new("opening_probe.frame");
const GATE_OPENING_REQUIRED: Name = Name::new("gate.opening_required");
const GATE_CALL_ID_REUSED: Name = Name::new("gate.call_id_reused");
const GATE_ASK_DENIED: Name = Name::new("gate.ask_denied");
const GATE_OWNER_ACCESS_CHANGED: Name = Name::new("gate.owner_access_changed");
const GATE_ENVELOPE_CHANGED: Name = Name::new("gate.envelope_changed");
const TABLE_OPENING: Name = Name::new("gate.opening");

fn key_of(verb: &Name) -> Name {
    owner_open_key(verb.as_str()).expect("probe verb has owner_open key")
}

fn marker_key(tag: &str) -> RowKey {
    RowKey::new(KIND_MARKER, tag.as_bytes().to_vec())
}

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn frame<T: serde::Serialize>(args: &T) -> Vec<u8> {
    ActInput {
        args: postcard::to_allocvec(args).expect("args encode"),
        ..ActInput::default()
    }
    .encode()
}

fn frame_with_binds<T: serde::Serialize>(args: &T, binds: Vec<RowKey>) -> Vec<u8> {
    ActInput {
        args: postcard::to_allocvec(args).expect("args encode"),
        binds,
        ..ActInput::default()
    }
    .encode()
}

fn frame_with_place<T: serde::Serialize>(args: &T, place: Place) -> Vec<u8> {
    ActInput {
        args: postcard::to_allocvec(args).expect("args encode"),
        place: Some(place),
        ..ActInput::default()
    }
    .encode()
}

fn owner_open_decl(verb: &Name) -> KeyDecl {
    KeyDecl::new(
        key_of(verb),
        Value::Bool(false),
        Value::Bool(false),
        CompareRule::FalseIsStricter,
    )
    .at(&[PlaceKind::Vault])
    .risky()
}

fn probe_decl() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds
        .push(KindDecl::new(KIND_MARKER, KIND_MARKER, Shape::Table));
    d.kinds.push(KindDecl::new(
        KIND_NOTE,
        TABLE_ENTITY,
        Shape::Entity { document: None },
    ));
    d.named_by_callers.push(KIND_MARKER);
    d.effects.push(EffectDecl {
        name: EFFECT_MARK,
        guarded: false,
    });
    d.effects.push(EffectDecl {
        name: EFFECT_GUARDED,
        guarded: true,
    });
    d.words.error_words = vec![WORD_CLOSED, WORD_FRAME];
    let tag = Name::new("opening_probe.tag");
    let out = Name::new("opening_probe.out");
    let undo = Undo::ByVerb { verb: VERB_WRITE };
    let write_normal = |name: Name| {
        VerbDecl::write(
            name,
            tag.clone(),
            out.clone(),
            REVERSIBLE_WORK,
            undo.clone(),
            &[EFFECT_MARK],
        )
    };
    let write_guarded = VerbDecl::write(
        VERB_WRITE_GUARDED,
        tag.clone(),
        out.clone(),
        REVERSIBLE_WORK,
        undo.clone(),
        &[EFFECT_GUARDED],
    );
    let mut write_input_place = write_normal(VERB_WRITE_INPUT_PLACE);
    write_input_place.place = PlaceFrom::Input;
    let mut write_shown = write_normal(VERB_WRITE_SHOWN);
    write_shown.shows_to = ShownTo::Input {
        people: true,
        contacts: false,
    };
    d.verbs = vec![
        write_normal(VERB_WRITE),
        write_normal(VERB_WRITE_SECOND),
        write_guarded,
        write_input_place,
        write_shown,
        VerbDecl::read(VERB_READ, tag.clone(), out.clone()),
        VerbDecl::read(VERB_LIST_AS_PACK, tag, out),
    ];
    d.keys = [
        VERB_WRITE,
        VERB_WRITE_SECOND,
        VERB_WRITE_GUARDED,
        VERB_WRITE_INPUT_PLACE,
        VERB_WRITE_SHOWN,
        VERB_READ,
    ]
    .iter()
    .map(owner_open_decl)
    .collect();
    d
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct MarkerBody {
    tag: String,
    actor: Holder,
    place: Place,
}

struct ProbeBody {
    pin: Pin,
    write_runs: Arc<AtomicUsize>,
}

impl CompiledBody for ProbeBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let Ok(inp) = postcard::from_bytes::<ActInput>(input) else {
            return Err(Refusal::new(WORD_FRAME, "probe frame unreadable"));
        };
        if *name == VERB_LIST_AS_PACK {
            let inner = frame(&Nothing);
            return match core.call_verb(&LIST_VERBS, &inner) {
                InnerCall::Done(bytes) => Ok(Answer {
                    output: bytes,
                    ..Answer::default()
                }),
                InnerCall::Refused(r) => Err(r),
                other => panic!("unexpected list_as_pack inner result: {other:?}"),
            };
        }
        let tag: String = postcard::from_bytes(&inp.args).unwrap_or_default();
        let access = core.owner_access();
        if *name == VERB_READ {
            if access.is_open() {
                let count = view.scan(&KIND_MARKER, &[]).len();
                return Ok(Answer {
                    output: format!("owner-secret-count:{count}").into_bytes(),
                    ..Answer::default()
                });
            }
            return Ok(Answer::default());
        }
        if !access.is_open() {
            return Err(deny_opening(Refusal::new(
                WORD_CLOSED,
                "probe Owner branch is closed",
            )));
        }
        self.write_runs.fetch_add(1, Ordering::SeqCst);
        for key in &inp.binds {
            let _ = view.get(key);
        }
        let body = MarkerBody {
            tag: tag.clone(),
            actor: cx.actor,
            place: cx.place,
        };
        let row = Draft::of(marker_key(&tag), KIND_MARKER, cx.place, &body);
        Ok(Answer {
            output: format!("done:{tag}").into_bytes(),
            batch: Batch::new().put(row),
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

struct Device {
    id: PersonId,
    keys: Keystore,
    handle: KeyHandle,
}

impl Device {
    fn key(&self) -> PublicKey {
        self.keys.public(&self.handle).expect("device public key")
    }

    fn possession(&self, gate: &Gate, who: PersonId, class: KeyClass) -> Signature {
        let msg = possession_message(gate.folded.vault.vault(), who, self.key(), class);
        self.keys
            .sign(&self.handle, PURPOSE_KEY_POSSESSION, &msg)
            .expect("possession signs")
    }

    fn present(&self, gate: &Gate, call: CallId, t: Times) -> Presented {
        let ch = gate.challenge_for(call, t);
        let sig = self
            .keys
            .sign(&self.handle, PURPOSE_CALLER_PROOF, &ch.message())
            .expect("challenge signs");
        Presented::Key {
            key: self.key(),
            signature: sig,
        }
    }
}

struct Env {
    _dir: TempDir,
    store_dir: PathBuf,
    keys_dir: PathBuf,
    gate: Gate,
    owner: PersonId,
    owner_signing_key: Option<KeyHandle>,
    clock: u64,
    start_kind: StartKind,
    write_runs: Arc<AtomicUsize>,
}

#[derive(Clone, Copy)]
enum StartKind {
    Rooted,
    Unrooted,
    Hosted(Id),
}

impl Env {
    fn open(start_kind: StartKind) -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let store_dir = dir.path().join("vault");
        let keys_dir = dir.path().join("keys");
        let decl = probe_decl();
        let write_runs = Arc::new(AtomicUsize::new(0));
        let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(ProbeBody {
            pin: decl.pin(),
            write_runs: write_runs.clone(),
        });
        let keystore = Keystore::open(&keys_dir).expect("keystore opens");
        let start = match start_kind {
            StartKind::Rooted => Start::OwnersKey,
            StartKind::Unrooted => Start::NoRootYet,
            StartKind::Hosted(account) => Start::HostedFor { account },
        };
        let gate = Gate::open(OpenArgs {
            store: StoreAt::Folder(store_dir.clone()),
            keystore,
            compiled: vec![decl.clone()],
            bodies: vec![body],
            ports: Ports::default(),
            start,
            first_person: "Ann".into(),
            times: at(1_000),
        })
        .expect("gate opens");
        let owner = gate.first_person().expect("first person");
        let owner_signing_key = gate.signing_key;
        let mut env = Self {
            _dir: dir,
            store_dir,
            keys_dir,
            gate,
            owner,
            owner_signing_key,
            clock: 1_100,
            start_kind,
            write_runs,
        };
        if !matches!(start_kind, StartKind::Hosted(_)) {
            env.owner_done_raw(Name::new("pack.install"), decl.encode(), vault_place());
            let r = env.tick();
            assert!(r.refused.is_empty(), "{:?}", r.refused);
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
            owner_signing_key: _,
            clock,
            start_kind,
            write_runs,
        } = self;
        drop(gate);
        let decl = probe_decl();
        let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(ProbeBody {
            pin: decl.pin(),
            write_runs: write_runs.clone(),
        });
        let keystore = Keystore::open(&keys_dir).expect("keystore reopens");
        let start = match start_kind {
            StartKind::Rooted => Start::OwnersKey,
            StartKind::Unrooted => Start::NoRootYet,
            StartKind::Hosted(account) => Start::HostedFor { account },
        };
        let gate = Gate::open(OpenArgs {
            store: StoreAt::Folder(store_dir.clone()),
            keystore,
            compiled: vec![decl],
            bodies: vec![body],
            ports: Ports::default(),
            start,
            first_person: "Ann".into(),
            times: t,
        })
        .expect("gate reopens");
        let owner_signing_key = gate.signing_key;
        Self {
            _dir,
            store_dir,
            keys_dir,
            gate,
            owner,
            owner_signing_key,
            clock,
            start_kind,
            write_runs,
        }
    }

    fn next_time(&mut self) -> Times {
        self.clock += 100;
        at(self.clock)
    }

    fn advance_ms(&mut self, delta: u64) -> Times {
        self.clock += delta;
        at(self.clock)
    }

    fn tick(&mut self) -> core_gate::tick::TickReport {
        let t = self.next_time();
        self.gate.tick(t, TickBudget::default())
    }

    fn owner_present(&self, call: CallId, t: Times) -> Presented {
        match self.start_kind {
            StartKind::Rooted => self
                .gate
                .present_signing_key(call, t)
                .expect("owner signing key"),
            StartKind::Unrooted => Presented::OneMachine,
            StartKind::Hosted(acct) => {
                let ch = self.gate.challenge_for(call, t);
                self.gate
                    .vouch_for_sign_in(&ch, self.owner, acct)
                    .expect("hosted sign-in vouch")
            }
        }
    }

    fn owner_call_with_id(
        &mut self,
        call: CallId,
        verb: Name,
        input: Vec<u8>,
        for_whom: Option<Holder>,
        place: Place,
    ) -> CallAnswer {
        let t = self.next_time();
        let presented = self.owner_present(call, t);
        self.gate.call(
            CallReq {
                call,
                verb,
                input,
                presented,
                for_whom,
                place,
            },
            t,
        )
    }

    fn owner_call_raw(&mut self, verb: Name, args: Vec<u8>, place: Place) -> CallAnswer {
        let label = format!("owner-{verb}-{}", self.clock + 100);
        let call = CallId::of(&[label.as_bytes()]);
        let input = ActInput {
            args,
            ..ActInput::default()
        }
        .encode();
        self.owner_call_with_id(call, verb, input, None, place)
    }

    fn owner_done_raw(&mut self, verb: Name, args: Vec<u8>, place: Place) -> (Vec<u8>, Receipt) {
        match self.owner_call_raw(verb.clone(), args, place) {
            CallAnswer::Done { output, receipt } => (output, receipt),
            other => panic!("owner {verb} expected Done, got {other:?}"),
        }
    }

    fn owner_done<T: serde::Serialize>(
        &mut self,
        verb: Name,
        args: &T,
        place: Place,
    ) -> (Vec<u8>, Receipt) {
        let bytes = postcard::to_allocvec(args).expect("encodes");
        self.owner_done_raw(verb, bytes, place)
    }

    fn owner_confirmed_raw(&mut self, verb: Name, bytes: Vec<u8>, place: Place) {
        match self.owner_call_raw(verb.clone(), bytes, place) {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { .. } => self.confirm_one_ordinary_ask(),
            other => panic!("owner {verb} expected Done/Held, got {other:?}"),
        }
    }

    fn owner_confirmed<T: serde::Serialize>(&mut self, verb: Name, args: &T, place: Place) {
        let bytes = postcard::to_allocvec(args).expect("encodes");
        self.owner_confirmed_raw(verb, bytes, place);
    }

    fn open_asks_owner(&mut self) -> Vec<OpenAskSeen> {
        let (raw, _) = self.owner_done(OPEN_ASKS, &(), vault_place());
        postcard::from_bytes(&raw).expect("open asks decode")
    }

    fn open_asks_as(&mut self, dev: &Device) -> Vec<OpenAskSeen> {
        let call = CallId::of(&[b"open-asks", dev.id.0.as_bytes(), &self.clock.to_le_bytes()]);
        let ans = self.tell(
            dev,
            &CallReq {
                call,
                verb: OPEN_ASKS,
                input: frame(&()),
                presented: Presented::OneMachine,
                for_whom: None,
                place: vault_place(),
            },
        );
        match ans {
            CallAnswer::Done { output, .. } => postcard::from_bytes(&output).expect("open asks"),
            other => panic!("open_asks_as expected Done, got {other:?}"),
        }
    }

    fn confirm_one_ordinary_ask(&mut self) {
        let asks = self.open_asks_owner();
        let target = asks
            .iter()
            .find(|a| a.opening.is_none())
            .expect("one ordinary open ask");
        let proof = match self.start_kind {
            StartKind::Rooted => ProofKind::HolderKey,
            StartKind::Unrooted | StartKind::Hosted(_) => ProofKind::ConfirmByHand,
        };
        let answer = AnswerArgs {
            ask: target.ask,
            reply: Reply::ApproveOnce,
            proof,
            effect: target.effect,
        };
        self.owner_done(ANSWER, &answer, vault_place());
        let r = self.tick();
        assert!(r.refused.is_empty(), "{:?}", r.refused);
    }

    fn invite_unaccepted(&mut self, label: &str, kind: PersonKind) -> (Invited, [u8; 32]) {
        let invite = InviteArgs {
            kind,
            label: label.into(),
            lasts: 86_400_000,
            by_link: true,
            asks_account: false,
        };
        let (raw, _) = self.owner_done(Name::new("people.invite"), &invite, vault_place());
        let handed: HandedValue = postcard::from_bytes(&raw).expect("handed");
        let invited: Invited = postcard::from_bytes(&handed.answer).expect("invited");
        let secret: [u8; 32] = handed.value.as_slice().try_into().expect("secret");
        (invited, secret)
    }

    fn invite(&mut self, label: &str, kind: PersonKind) -> Device {
        let (invited, secret) = self.invite_unaccepted(label, kind);
        let mut keys = Keystore::in_memory();
        let handle = keys.generate();
        let t = self.next_time();
        let joined = accept_on_own_proof(
            &mut self.gate,
            &keys,
            &handle,
            invited.invitation,
            secret,
            &format!("join-{label}"),
            vault_place(),
            t,
        )
        .expect("invitee accepts");
        assert!(matches!(joined, CallAnswer::Done { .. }), "{joined:?}");
        Device {
            id: invited.person,
            keys,
            handle,
        }
    }

    fn give(&mut self, holder: Holder, powers: &[Name]) -> GrantId {
        let before: Vec<GrantId> = self
            .gate
            .folded
            .grant
            .standing_of(&holder)
            .into_iter()
            .map(|g| g.id)
            .collect();
        let give = Give {
            holder,
            role: None,
            powers: powers.iter().cloned().collect(),
            reach: Reach::Vault,
            kind: GrantKind::Ordinary,
            line_maxima: BTreeMap::new(),
            widens: None,
        };
        self.owner_done(Name::new("grant.give"), &give, vault_place());
        self.gate
            .folded
            .grant
            .standing_of(&holder)
            .into_iter()
            .find(|g| !before.contains(&g.id))
            .expect("new grant stands")
            .id
    }

    fn take_back(&mut self, grant: GrantId) {
        self.owner_confirmed(
            Name::new("grant.take_back"),
            &TakeBack { grant },
            vault_place(),
        );
    }

    fn make_owner(&mut self, person: PersonId) -> GrantId {
        self.owner_confirmed(
            Name::new("grant.make_owner"),
            &Holder::person(person),
            vault_place(),
        );
        self.gate
            .folded
            .grant
            .standing_of(&Holder::person(person))
            .into_iter()
            .find(|g| is_owner_grant(g))
            .expect("owner grant")
            .id
    }

    /// Enrols an owner-grade Device key for `existing` (generating the Device key directly inside
    /// `self.gate.keystore` so `gate.signing_key` can sign as this Owner when testing multi-Owner
    /// rooted `ApproveAlways`).
    fn enrol_owner_device_in_gate_keystore(&mut self, existing: &Device) -> (Device, KeyHandle) {
        let person = existing.id;
        let mut kit_root_keys = Keystore::in_memory();
        let kit_root_h = kit_root_keys.generate();
        let kit_root = Device {
            id: person,
            keys: kit_root_keys,
            handle: kit_root_h,
        };
        let mut kit_anchor_keys = Keystore::in_memory();
        let kit_anchor_h = kit_anchor_keys.generate();
        let kit_anchor = Device {
            id: person,
            keys: kit_anchor_keys,
            handle: kit_anchor_h,
        };
        let gate_handle = self.gate.keystore.generate();
        let dev_pub = self.gate.keystore.public(&gate_handle).expect("pub");
        let dev_poss_msg = possession_message(
            self.gate.folded.vault.vault(),
            person,
            dev_pub,
            KeyClass::Device,
        );
        let dev_poss = self
            .gate
            .keystore
            .sign(&gate_handle, PURPOSE_KEY_POSSESSION, &dev_poss_msg)
            .expect("dev possession signs");

        let t = self.next_time();
        let root_draft = set_recovery_root_keys(
            &self.gate.folded.people,
            person,
            kit_root.key(),
            Some(kit_anchor.key()),
            Some(kit_root.possession(&self.gate, person, KeyClass::RecoveryRoot)),
        )
        .expect("recovery root draft");
        let view = self.gate.store.snapshot();
        let mut parents = log::heads(&view);
        parents.sort();
        let seq_existing = log::signer_seq(&view, &existing.key()).map_or(1, |s| s.last + 1);
        let root_act = SignedAct::sign(
            ActBody {
                vault: self.gate.folded.vault.vault(),
                kind: root_draft.kind,
                payload: root_draft.payload,
                signer: existing.key(),
                seq: seq_existing,
                parents,
                at: t.authority,
                actor: None,
            },
            &existing.keys,
            &existing.handle,
        )
        .expect("sign recovery root");
        let enrol_draft = enrol_key(
            &self.gate.folded.people,
            person,
            dev_pub,
            KeyClass::Device,
            Some(dev_poss),
        )
        .expect("enrol draft");
        let mut enrol_body = ActBody {
            vault: self.gate.folded.vault.vault(),
            kind: enrol_draft.kind,
            payload: enrol_draft.payload,
            signer: kit_root.key(),
            seq: 1,
            parents: vec![root_act.id()],
            at: t.authority,
            actor: None,
        };
        let second = kit_anchor
            .keys
            .sign(
                &kit_anchor.handle,
                PURPOSE_KIT_SECOND,
                &kit_message(&enrol_body, &enrol_body.payload),
            )
            .expect("kit second signs");
        kit_add_second(&mut enrol_body, &second);
        let enrol_act = SignedAct::sign(enrol_body, &kit_root.keys, &kit_root.handle)
            .expect("kit root signs enrol");
        commit_at(
            &mut self.gate,
            CommitPlan {
                header: ActHeader {
                    call: CallId::of(&[b"enrol-owner-dev", person.0.as_bytes()]),
                    verb: Name::new("people.enrol_key"),
                    actor: Holder::person(person),
                    for_whom: Holder::person(person),
                    origin: Origin::Host,
                    place: vault_place(),
                    under: Vec::new(),
                    proved: None,
                },
                end: ReceiptEnd::Applied,
                word: None,
                batch: Batch::new(),
                arrived: Vec::new(),
                acts: vec![root_act, enrol_act],
                clear: Vec::new(),
                keep_answer: None,
            },
            t,
        )
        .expect("enrol owner device commits");
        let mut standalone = Keystore::in_memory();
        let placeholder_h = standalone.generate();
        (
            Device {
                id: person,
                keys: standalone,
                handle: placeholder_h,
            },
            gate_handle,
        )
    }

    fn present_gate_key(&self, handle: KeyHandle, call: CallId, t: Times) -> Presented {
        let ch = self.gate.challenge_for(call, t);
        let key = self.gate.keystore.public(&handle).expect("pub");
        let sig = self
            .gate
            .keystore
            .sign(&handle, PURPOSE_CALLER_PROOF, &ch.message())
            .expect("signs");
        Presented::Key {
            key,
            signature: sig,
        }
    }

    fn name_agent_here(&mut self, agent: PersonId) {
        let args = AgentNamed {
            agent,
            machine: core_machine::MachineId(self.gate.machine),
            moved_from: None,
        };
        self.owner_confirmed(Name::new("machine.name_agent"), &args, vault_place());
    }

    fn never_ask(&mut self, person: PersonId) {
        let whom = Whom::Person(person);
        let author = Author::PolicyHolder(self.owner);
        let about = Subject::Class(REVERSIBLE_WORK);
        let row = ModeRow {
            id: core_checkin::mode_row_id(&about, &Reach::Vault, &whom, &author),
            about,
            at: Reach::Vault,
            whom,
            mode: Mode::NeverAsk,
            author,
        };
        self.owner_done(
            Name::new("checkin.write_mode_row"),
            &ModeChange::Put(row),
            vault_place(),
        );
    }

    fn set_key(&mut self, key: Name, value: Value) {
        let slot = SlotValue {
            key,
            place: SettingPlace::Vault,
            value,
        };
        self.owner_confirmed(Name::new("setting.set"), &slot, vault_place());
    }

    fn tell(&mut self, who: &Device, req: &CallReq) -> CallAnswer {
        let t = self.next_time();
        let mut req = req.clone();
        req.presented = who.present(&self.gate, req.call, t);
        self.gate.call(req, t)
    }

    fn tell_with_gate_key(
        &mut self,
        handle: KeyHandle,
        req: &CallReq,
        signing_key: Option<KeyHandle>,
    ) -> CallAnswer {
        let prev = self.gate.signing_key;
        self.gate.signing_key = signing_key;
        let t = self.next_time();
        let mut req = req.clone();
        req.presented = self.present_gate_key(handle, req.call, t);
        let ans = self.gate.call(req, t);
        self.gate.signing_key = prev;
        ans
    }

    fn request_opening_req(
        &self,
        label: &str,
        key: Name,
        reason: &str,
        target: Option<OpeningTarget>,
        place: Place,
    ) -> CallReq {
        let req = OpeningRequest {
            key,
            requester_reason: reason.to_string(),
            target,
        };
        CallReq {
            call: CallId::of(&[b"req-open", label.as_bytes()]),
            verb: REQUEST_OPENING,
            input: frame(&req),
            presented: Presented::OneMachine,
            for_whom: None,
            place,
        }
    }

    fn write_req(&self, who: &Device, verb: Name, tag: &str, place: Place) -> CallReq {
        CallReq {
            call: CallId::of(&[
                b"write",
                who.id.0.as_bytes(),
                verb.as_str().as_bytes(),
                tag.as_bytes(),
            ]),
            verb,
            input: frame(&tag.to_string()),
            presented: Presented::OneMachine,
            for_whom: None,
            place,
        }
    }

    fn owner_answer_opening(
        &mut self,
        preview: &OpeningPreview,
        choice: OpeningChoice,
        proof: ProofKind,
    ) -> CallAnswer {
        let offered = preview
            .choices
            .iter()
            .find(|c| c.choice == choice && c.proof == proof)
            .expect("offered choice matches");
        let reply = match choice {
            OpeningChoice::ApproveOnce => Reply::ApproveOnce,
            OpeningChoice::ApproveAlways => Reply::ApproveAlways,
            OpeningChoice::Deny => Reply::Deny,
        };
        let (ask_row, _) =
            core_checkin::read_ask(&self.gate.store.snapshot(), preview.ask).expect("ask exists");
        let args = AnswerArgs {
            ask: preview.ask,
            reply,
            proof,
            effect: ask_row.act.effect,
        };
        self.owner_call_with_id(offered.call_id, ANSWER, frame(&args), None, preview.place)
    }

    fn pair_second_machine(&mut self) -> core_machine::MachineId {
        let mut peer = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: Keystore::in_memory(),
            compiled: Vec::new(),
            bodies: Vec::new(),
            ports: Ports::default(),
            start: Start::Joining,
            first_person: "Peer".into(),
            times: at(2_000),
        })
        .expect("joining peer opens");
        let link = ShowLinkArgs {
            reach: Reach::Vault,
            answer: Some(LinkAnswer {
                owner: self.owner,
                class: MachineClass::Yours,
            }),
            temporary: None,
        };
        let (raw_offer, _) = self.owner_done(Name::new("machine.show_link"), &link, vault_place());
        let offer: ChallengeBoundPin = postcard::from_bytes(&raw_offer).expect("offer");
        let t = self.next_time();
        let reply = peer
            .answer_pairing(&offer, t)
            .expect("peer answers pairing");
        let (raw_id, _) = self.owner_done(Name::new("machine.redeem"), &reply, vault_place());
        postcard::from_bytes(&raw_id).expect("machine id")
    }

    fn opening_table_contains_bytes(&self, needle: &[u8]) -> bool {
        self.gate
            .store
            .snapshot()
            .scan(&TABLE_OPENING, &[])
            .into_iter()
            .any(|(_, row)| row.body.windows(needle.len()).any(|w| w == needle))
    }

    fn held_table_contains_bytes(&self, needle: &[u8]) -> bool {
        self.gate
            .store
            .snapshot()
            .scan(&Name::new("gate.held"), &[])
            .into_iter()
            .any(|(_, row)| row.body.windows(needle.len()).any(|w| w == needle))
    }

    fn marker(&self, tag: &str) -> Option<MarkerBody> {
        self.gate
            .store
            .snapshot()
            .get(&marker_key(tag))
            .and_then(|r| r.read::<MarkerBody>())
    }
}

fn expect_refused(ans: CallAnswer, label: &str) -> (Refusal, Option<Receipt>) {
    match ans {
        CallAnswer::Refused { refusal, receipt } => (refusal, receipt),
        other => panic!("{label}: expected Refused, got {other:?}"),
    }
}

fn expect_held(ans: CallAnswer, label: &str) -> (core_gate::HeldId, Receipt) {
    match ans {
        CallAnswer::Held { held, receipt } => (held, receipt),
        other => panic!("{label}: expected Held, got {other:?}"),
    }
}

fn expect_done(ans: CallAnswer, label: &str) -> (Vec<u8>, Receipt) {
    match ans {
        CallAnswer::Done { output, receipt } => (output, receipt),
        other => panic!("{label}: expected Done, got {other:?}"),
    }
}

fn check_core_declaration_and_forms() {
    let core_verbs = core_gate::core_body::all();
    let req_verbs: Vec<_> = core_verbs
        .iter()
        .filter(|v| v.decl.name == REQUEST_OPENING)
        .collect();
    assert_eq!(
        req_verbs.len(),
        1,
        "checkin.request_opening registered once"
    );
    let req_decl = &req_verbs[0].decl;
    assert!(req_decl.is_write(), "checkin.request_opening is a write");
    assert_eq!(req_decl.power, REQUEST_OPENING);
    assert!(
        req_decl
            .effects
            .contains(&core_gate::core_body::part_b::effects::ASKS)
    );

    let answer_decl = &core_verbs
        .iter()
        .find(|v| v.decl.name == ANSWER)
        .expect("checkin.answer present")
        .decl;
    assert!(
        answer_decl
            .effects
            .contains(&core_gate::core_body::part_b::effects::ASKS)
    );
    assert!(
        answer_decl
            .effects
            .contains(&core_gate::core_body::part_b::effects::GRANTS)
    );
    assert!(
        !answer_decl
            .effects
            .contains(&core_checkin::effects::WORLD_WIDENING),
        "WORLD_WIDENING must stay conditional, not static on checkin.answer"
    );

    // Existing checkin verb relative order is preserved, with request_opening after existing ones.
    let pos = |n: Name| {
        core_verbs
            .iter()
            .position(|v| v.decl.name == n)
            .expect("core verb present")
    };
    assert!(pos(ANSWER) < pos(core_gate::core_body::part_b::checkin::LET_GO));
    assert!(pos(core_gate::core_body::part_b::checkin::LET_GO) < pos(WITHDRAW));
    assert!(pos(WITHDRAW) < pos(OPEN_ASKS));
    assert!(pos(OPEN_ASKS) < pos(REQUEST_OPENING));

    let core_decls: Vec<VerbDecl> = core_verbs.iter().map(|v| v.decl.clone()).collect();
    let decl = core_gate::tables::core_declaration(&core_decls);
    assert!(
        decl.verbs
            .iter()
            .any(|v| v.name == REQUEST_OPENING && v.power == REQUEST_OPENING)
    );
    for w in [
        req_words::OPENING_REQUEST_WAITS,
        req_words::OPENING_ASKED_TOO_SOON,
        req_words::OPENING_ALREADY_OPEN,
        req_words::OPENING_INVALID_TARGET,
        req_words::OPENING_KEY_INVALID,
        req_words::OPENING_CALLER_INELIGIBLE,
    ] {
        assert!(
            decl.words.error_words.contains(&w),
            "core declaration missing error word {w}"
        );
    }
}

/// Matrix Item 1: `pack.list_verbs` marks `checkin.request_opening` `granted: true` for a member
/// agent with no Grant for it calling directly for itself at a valid place, and `granted: false`
/// for callers standing refuses (invitee, machine, pack, nested/carried call, `for_whom` another
/// person, removed person, unbound key), while `PowersAt::gives` and `judge_power` stay
/// Grants-only.
fn check_item_1_list_verbs_and_standing() {
    let mut env = Env::open(StartKind::Rooted);
    let agent = env.invite("AgentList", PersonKind::Agent);
    let agent_zero = env.invite("AgentZero", PersonKind::Agent);
    let removed = env.invite("AgentRemoved", PersonKind::Agent);
    let (unaccepted_inv, _) = env.invite_unaccepted("InviteePending", PersonKind::Agent);

    // Member agent holds ONLY `powers::READ` (no Grant for `checkin.request_opening`, not Owner).
    env.give(Holder::person(agent.id), &[powers::READ]);

    let list_req = CallReq {
        call: CallId::of(&[b"list-agent-direct"]),
        verb: LIST_VERBS,
        input: frame(&Nothing),
        presented: Presented::OneMachine,
        for_whom: None,
        place: vault_place(),
    };
    let (raw, _) = expect_done(env.tell(&agent, &list_req), "agent direct pack.list_verbs");
    let listed: Vec<VerbListed> = postcard::from_bytes(&raw).expect("VerbListed");
    let req_entry = listed
        .iter()
        .find(|v| v.name == REQUEST_OPENING)
        .expect("checkin.request_opening listed");
    assert!(
        req_entry.granted,
        "member agent direct self-call must see checkin.request_opening granted: true"
    );

    // `PowersAt::gives` and `judge_power` MUST remain Grants-only for `checkin.request_opening`.
    let t_check = env.next_time();
    let read = env.gate.read_state(t_check);
    let probe_call = CallId::of(&[b"judge-only-check"]);
    let probe_req = CallReq {
        call: probe_call,
        verb: REQUEST_OPENING,
        input: frame(&Nothing),
        presented: agent.present(&env.gate, probe_call, t_check),
        for_whom: None,
        place: vault_place(),
    };
    let ch = env.gate.challenge_for(probe_call, t_check);
    let proved = prove_actor(&read, &probe_req, &Origin::Host, &ch).expect("proves agent");
    let req_decl = &read.verbs.get(&REQUEST_OPENING).expect("verb").entry.decl;
    assert!(
        !powers_at(&read, &proved, &vault_place()).gives(req_decl),
        "PowersAt::gives must stay Grants-only"
    );
    assert_eq!(
        judge_power(&read, req_decl, &proved, None, &vault_place())
            .unwrap_err()
            .word,
        core_grant::words::MISSING_POWER,
        "judge_power must stay Grants-only"
    );

    // Agent with literally ZERO Grants can still file `checkin.request_opening` directly via Basis::Itself!
    let zero_req = env.request_opening_req(
        "zero-grant-key-only",
        key_of(&VERB_WRITE),
        "agent with zero grants asking for key",
        None,
        vault_place(),
    );
    let (_, _) = expect_held(
        env.tell(&agent_zero, &zero_req),
        "zero-grant request_opening",
    );

    // 1. `for_whom` another person -> `granted: false` even when both hold `REQUEST_OPENING`!
    env.give(Holder::person(agent.id), &[REQUEST_OPENING]);
    let (raw_fw, _) = expect_done(
        env.owner_call_with_id(
            CallId::of(&[b"list-for-whom"]),
            LIST_VERBS,
            frame(&Nothing),
            Some(Holder::person(agent.id)),
            vault_place(),
        ),
        "owner for_whom pack.list_verbs",
    );
    let listed_fw: Vec<VerbListed> = postcard::from_bytes(&raw_fw).expect("VerbListed");
    assert!(
        !listed_fw
            .iter()
            .find(|v| v.name == REQUEST_OPENING)
            .unwrap()
            .granted,
        "for_whom another person must see checkin.request_opening granted: false"
    );

    // 2. Pack caller -> `granted: false` even when pack holds `powers::READ` + `REQUEST_OPENING`!
    env.give(pack_holder(&PACK), &[powers::READ, REQUEST_OPENING]);
    let (raw_pack, _) = expect_done(
        env.owner_call_with_id(
            CallId::of(&[b"list-as-pack"]),
            VERB_LIST_AS_PACK,
            frame(&String::new()),
            None,
            vault_place(),
        ),
        "pack caller list_verbs",
    );
    let listed_pack: Vec<VerbListed> = postcard::from_bytes(&raw_pack).expect("VerbListed");
    assert!(
        !listed_pack
            .iter()
            .find(|v| v.name == REQUEST_OPENING)
            .unwrap()
            .granted,
        "pack caller must see checkin.request_opening granted: false"
    );

    // 3. Nested/carried call (`CarrySession { seat: None, .. }`) -> `granted: false` even with Grant!
    let t_carry_setup = env.next_time();
    let here_carry = core_run::Here {
        machine: core_machine::MachineId(env.gate.machine),
        copy: env.gate.copy,
        now: t_carry_setup.recording,
    };
    let carry_opened = CallId::of(&[b"carry-opened"]);
    let carry_work = WorkId(Id::of(TEST_P, &[b"carry-work"]));
    let new_work = core_run::NewWork {
        work: carry_work,
        kind: core_run::WorkKind::new(Name::new("test.forward_list")),
        place: vault_place(),
        paid: false,
        named: [here_carry.machine].into_iter().collect(),
        root: None,
        started_under: core_run::StartedUnder {
            act: carry_opened.0,
            grant: None,
        },
        parent: None,
    };
    let (_, carry_batch) =
        core_run::enqueue(&env.gate.store.snapshot(), &here_carry, new_work, 60_000)
            .expect("enqueue carry work");
    let carry_pin = env.gate.tables.pins.first().expect("pin").clone();
    let carry_session = CarrySession {
        id: carry::session_id(carry_work, carry_opened),
        caller: Holder::person(agent.id),
        sign_in_alone: false,
        bridge: carry_pin.name.clone(),
        pin: carry_pin,
        work: carry_work.0,
        opened_by: carry_opened.0,
        place: vault_place(),
        targets: vec![core_pack_api::VerbPattern::Exact(LIST_VERBS)],
        reads_only: true,
        opened: t_carry_setup.authority,
        seat: None,
    };
    let carry_draft = Draft::in_form(
        carry::session_key(carry_work),
        carry::KIND_CARRY_SESSION,
        vault_place(),
        &carry_session,
    )
    .expect("carry draft");
    commit_at(
        &mut env.gate,
        CommitPlan {
            header: ActHeader {
                call: CallId::of(&[b"seed-carry-session"]),
                verb: Name::new("test.seed_carry"),
                actor: Holder::person(agent.id),
                for_whom: Holder::person(agent.id),
                origin: Origin::Host,
                place: vault_place(),
                under: Vec::new(),
                proved: None,
            },
            end: ReceiptEnd::Applied,
            word: None,
            batch: carry_batch.put(carry_draft),
            arrived: Vec::new(),
            acts: Vec::new(),
            clear: Vec::new(),
            keep_answer: None,
        },
        t_carry_setup,
    )
    .expect("seed carry session commits");
    let t_carry = env.next_time();
    let carry_step = CallId::of(&[b"carry-step"]);
    let carry_req = CallReq {
        call: CallId::of(&[b"list-carried"]),
        verb: LIST_VERBS,
        input: frame(&Nothing),
        presented: Presented::OneMachine,
        for_whom: None,
        place: vault_place(),
    };
    let carry_origin = Origin::Nested {
        outer: carry_step,
        chain: vec![carry_session.caller],
        fills: None,
        in_fill: 0,
        audience: Vec::new(),
        bound: Vec::new(),
        read: Vec::new(),
        carried: Some(core_gate::CarriedBy {
            session: carry_session.id,
            bridge: carry_session.bridge,
            pin: carry_session.pin,
            step: carry_step,
            work: carry_work.0,
        }),
    };
    let (raw_carried, _) = expect_done(
        core_gate::call::run(&mut env.gate, carry_req, carry_origin, t_carry),
        "carried pack.list_verbs",
    );
    let listed_carried: Vec<VerbListed> = postcard::from_bytes(&raw_carried).expect("VerbListed");
    assert!(
        !listed_carried
            .iter()
            .find(|v| v.name == REQUEST_OPENING)
            .unwrap()
            .granted,
        "nested/carried caller must see checkin.request_opening granted: false"
    );

    // 4. Machine caller -> `granted: false` even when machine holds `powers::READ` + `REQUEST_OPENING`!
    let local_machine = core_machine::MachineId(env.gate.machine);
    env.give(
        Holder::machine(local_machine.0),
        &[powers::READ, REQUEST_OPENING],
    );
    let machine_pub = env
        .gate
        .folded
        .machine
        .record(&local_machine)
        .expect("local machine")
        .key;
    let machine_h = KeyHandle(machine_pub.id());
    let t_mach = env.next_time();
    let mach_call = CallId::of(&[b"list-machine"]);
    let mach_ch = env.gate.challenge_for(mach_call, t_mach);
    let mach_sig = env
        .gate
        .keystore
        .sign(&machine_h, PURPOSE_CALLER_PROOF, &mach_ch.message())
        .expect("machine key signs");
    let (raw_mach, _) = expect_done(
        env.gate.call(
            CallReq {
                call: mach_call,
                verb: LIST_VERBS,
                input: frame(&Nothing),
                presented: Presented::Key {
                    key: machine_pub,
                    signature: mach_sig,
                },
                for_whom: None,
                place: vault_place(),
            },
            t_mach,
        ),
        "machine pack.list_verbs",
    );
    let listed_mach: Vec<VerbListed> = postcard::from_bytes(&raw_mach).expect("VerbListed");
    assert!(
        !listed_mach
            .iter()
            .find(|v| v.name == REQUEST_OPENING)
            .unwrap()
            .granted,
        "machine caller must see checkin.request_opening granted: false"
    );

    // 5. Removed person (`people.put_out`) -> refused on both `pack.list_verbs` and `checkin.request_opening`.
    env.give(Holder::person(removed.id), &[powers::READ, REQUEST_OPENING]);
    env.owner_confirmed(
        Name::new("people.put_out"),
        &PutOutArgs {
            person: removed.id,
            how: PutOutHow::Remove,
        },
        vault_place(),
    );
    let _ = expect_refused(
        env.tell(
            &removed,
            &CallReq {
                call: CallId::of(&[b"list-removed"]),
                verb: LIST_VERBS,
                input: frame(&Nothing),
                presented: Presented::OneMachine,
                for_whom: None,
                place: vault_place(),
            },
        ),
        "removed person pack.list_verbs",
    );
    let _ = expect_refused(
        env.tell(
            &removed,
            &env.request_opening_req(
                "removed-req",
                key_of(&VERB_WRITE),
                "removed caller",
                None,
                vault_place(),
            ),
        ),
        "removed person checkin.request_opening",
    );

    // 6. Unaccepted invitee & unbound key -> refused on `pack.list_verbs` and `checkin.request_opening`.
    let mut stray_keys = Keystore::in_memory();
    let stray_h = stray_keys.generate();
    let stray = Device {
        id: unaccepted_inv.person,
        keys: stray_keys,
        handle: stray_h,
    };
    let _ = expect_refused(
        env.tell(
            &stray,
            &env.request_opening_req(
                "unbound-req",
                key_of(&VERB_WRITE),
                "unbound caller",
                None,
                vault_place(),
            ),
        ),
        "unbound/invitee key checkin.request_opening",
    );
}

/// Matrix Item 2: seam fixture direct write denied with `gate.opening_required` + `opening_key`,
/// then `checkin.request_opening` with attached write and own reason -> one held receipt, one
/// indexed ask shared by eligible Owners (not outsiders) whose preview carries exact with-act
/// fixed warning, unchanged target, `requester_reason` ONLY in `gate.opening` (not `HeldAct`),
/// no Grant; second new request while waiting returns `checkin.opening_request_waits`; identical
/// retell returns same hold; altered envelope under same `CallId` returns `gate.call_id_reused`.
fn check_item_2_refused_write_to_request_and_single_hold() {
    let mut env = Env::open(StartKind::Rooted);
    let owner2_pre = env.invite("BobOwner", PersonKind::Human);
    env.make_owner(owner2_pre.id);
    let (_, owner2_key) = env.enrol_owner_device_in_gate_keystore(&owner2_pre);
    let outsider = env.invite("DanOutsider", PersonKind::Human);
    env.give(Holder::person(outsider.id), &[powers::READ]);
    let agent = env.invite("EveAgent", PersonKind::Agent);
    env.give(
        Holder::person(agent.id),
        &[VERB_WRITE, VERB_WRITE_INPUT_PLACE],
    );
    env.name_agent_here(agent.id);
    env.never_ask(agent.id);

    // Direct write denied with `gate.opening_required` + `opening_key`, zero asks/grants/markers.
    let direct = env.write_req(&agent, VERB_WRITE, "direct-denied", vault_place());
    let (refusal, receipt) = expect_refused(env.tell(&agent, &direct), "direct closed write");
    assert!(receipt.is_some());
    assert_eq!(refusal.word, GATE_OPENING_REQUIRED);
    assert_eq!(
        opening_key(&refusal, &VERB_WRITE),
        Some(key_of(&VERB_WRITE))
    );
    assert!(env.marker("direct-denied").is_none());
    assert!(env.open_asks_owner().is_empty());

    // File `checkin.request_opening` with attached write and own reason.
    let reason = "needs opening for report-42";
    let target = OpeningTarget {
        verb: VERB_WRITE,
        frame: frame(&"attached-1".to_string()),
    };
    let req1 = env.request_opening_req(
        "item2-hold-1",
        key_of(&VERB_WRITE),
        reason,
        Some(target.clone()),
        vault_place(),
    );
    let (held1, receipt1) = expect_held(env.tell(&agent, &req1), "request_opening attached");
    assert!(env.marker("attached-1").is_none());
    assert!(env.gate.store.snapshot().scan(&KIND_MARKER, &[]).is_empty());
    assert_eq!(env.write_runs.load(Ordering::SeqCst), 0);
    assert_eq!(receipt1.end, ReceiptEnd::Held);
    assert_eq!(
        find_call(&env.gate.store.snapshot(), &req1.call)
            .expect("KeptCall")
            .end,
        ReceiptEnd::Held
    );
    assert!(
        env.opening_table_contains_bytes(reason.as_bytes()),
        "requester_reason stored in gate.opening"
    );
    assert!(
        !env.held_table_contains_bytes(reason.as_bytes()),
        "requester_reason must NEVER be duplicated in gate.held"
    );

    // One indexed ask shared across both eligible Owners, NOT visible to outsider.
    let asks_owner1 = env.open_asks_owner();
    assert_eq!(asks_owner1.len(), 1);
    let ask_seen = &asks_owner1[0];
    let preview = ask_seen.opening.as_ref().expect("opening preview present");
    assert_eq!(preview.warning, ENGINE_WARNING_WITH_ACT);
    assert_eq!(preview.warning, engine_warning(true));
    assert_eq!(preview.requester, agent.id);
    assert_eq!(preview.key, key_of(&VERB_WRITE));
    assert_eq!(preview.reach, Reach::Vault);
    assert_eq!(preview.requester_reason, reason);
    assert_eq!(
        preview.target.as_ref().expect("attached target").verb,
        VERB_WRITE
    );
    assert!(
        preview
            .choices
            .iter()
            .any(|c| c.choice == OpeningChoice::ApproveOnce)
    );
    assert!(
        preview
            .choices
            .iter()
            .any(|c| c.choice == OpeningChoice::ApproveAlways)
    );
    assert!(
        preview
            .choices
            .iter()
            .any(|c| c.choice == OpeningChoice::Deny)
    );

    // Second eligible Owner sees the SAME single ask.
    let (raw_o2, _) = expect_done(
        env.tell_with_gate_key(
            owner2_key,
            &CallReq {
                call: CallId::of(&[b"owner2-open-asks"]),
                verb: OPEN_ASKS,
                input: frame(&()),
                presented: Presented::OneMachine,
                for_whom: None,
                place: vault_place(),
            },
            env.owner_signing_key,
        ),
        "owner2 open_asks",
    );
    let asks_owner2: Vec<OpenAskSeen> = postcard::from_bytes(&raw_o2).expect("asks2");
    assert_eq!(asks_owner2.len(), 1);
    assert_eq!(asks_owner2[0].ask, ask_seen.ask);
    assert!(asks_owner2[0].opening.is_some());

    // Outsider sees NO opening ask.
    let asks_outsider = env.open_asks_as(&outsider);
    assert!(
        asks_outsider.is_empty(),
        "outsider must not see opening ask"
    );

    // Zero opening Grant created while waiting.
    let key_power = setting_key_power(&key_of(&VERB_WRITE)).unwrap();
    assert!(
        !env.gate
            .folded
            .grant
            .standing_of(&Holder::person(agent.id))
            .iter()
            .any(|g| g.powers.contains(&key_power))
    );

    // Second NEW request while waiting -> `checkin.opening_request_waits`.
    let req2 = env.request_opening_req(
        "item2-hold-2",
        key_of(&VERB_WRITE),
        "duplicate while waiting",
        Some(target.clone()),
        vault_place(),
    );
    let (ref_wait, _) = expect_refused(env.tell(&agent, &req2), "second request while waiting");
    assert_eq!(ref_wait.word, req_words::OPENING_REQUEST_WAITS);

    // Identical retell -> same `HeldId` and `Receipt`.
    let (held_retell, receipt_retell) = expect_held(env.tell(&agent, &req1), "identical retell");
    assert_eq!(held_retell, held1);
    assert_eq!(receipt_retell.id, receipt1.id);

    // Altered envelope under same `CallId` -> `gate.call_id_reused`.
    let mut altered = req1.clone();
    altered.input = frame(&OpeningRequest {
        key: key_of(&VERB_WRITE),
        requester_reason: "tampered reason".into(),
        target: Some(target),
    });
    let (ref_reused, _) = expect_refused(env.tell(&agent, &altered), "altered envelope same call");
    assert_eq!(ref_reused.word, GATE_CALL_ID_REUSED);

    // Invalid proposal rejections: borrowed identity, unknown key, read target, mismatched target,
    // missing ordinary target power, and invalid `frame.place`.
    let mut borrowed = env.request_opening_req(
        "item2-borrowed",
        key_of(&VERB_WRITE_SECOND),
        "borrowed",
        None,
        vault_place(),
    );
    borrowed.for_whom = Some(Holder::person(outsider.id));
    let _ = expect_refused(env.tell(&agent, &borrowed), "borrowed identity");

    let bad_key = env.request_opening_req(
        "item2-bad-key",
        Name::new("opening_probe.not_a_key"),
        "bad key",
        None,
        vault_place(),
    );
    let _ = expect_refused(env.tell(&agent, &bad_key), "unknown key");

    let read_target = env.request_opening_req(
        "item2-read-target",
        key_of(&VERB_READ),
        "read target",
        Some(OpeningTarget {
            verb: VERB_READ,
            frame: frame(&"r".to_string()),
        }),
        vault_place(),
    );
    let _ = expect_refused(
        env.tell(&agent, &read_target),
        "read verb as attached target",
    );

    let mismatched_target = env.request_opening_req(
        "item2-mismatch-target",
        key_of(&VERB_WRITE_SECOND),
        "wrong verb for key",
        Some(OpeningTarget {
            verb: VERB_WRITE,
            frame: frame(&"x".to_string()),
        }),
        vault_place(),
    );
    let _ = expect_refused(
        env.tell(&agent, &mismatched_target),
        "mismatched verb for key",
    );

    let no_power_agent = env.invite("FayNoPower", PersonKind::Agent);
    let no_power_attached = env.request_opening_req(
        "item2-no-power-attached",
        key_of(&VERB_WRITE),
        "no ordinary target power",
        Some(OpeningTarget {
            verb: VERB_WRITE,
            frame: frame(&"np".to_string()),
        }),
        vault_place(),
    );
    let _ = expect_refused(
        env.tell(&no_power_agent, &no_power_attached),
        "attached target without ordinary power",
    );

    // `frame.place` on `PlaceFrom::Input` verb is validated and carried as effective place.
    let valid_input_place = env.request_opening_req(
        "item2-input-place",
        key_of(&VERB_WRITE_INPUT_PLACE),
        "explicit vault frame place",
        Some(OpeningTarget {
            verb: VERB_WRITE_INPUT_PLACE,
            frame: frame_with_place(&"ip-1".to_string(), vault_place()),
        }),
        vault_place(),
    );
    let _ = expect_held(
        env.tell(&agent, &valid_input_place),
        "PlaceFrom::Input attached write at valid vault frame.place",
    );
}

/// Matrix Item 3: key-only request without target power -> exact key-only fixed warning,
/// `ApproveOnce` unavailable and refused, `ApproveAlways` grants only `setting.key.<K>` to
/// requester alone (never sets Setting `K = true`), completed outcome is `OpeningOutcome::KeyOpened`
/// with actual `GrantId` (no target bytes), target still cannot execute without ordinary power;
/// already-open key (Direct Owner, Setting `K = true` in force, or live Named Grant) refused
/// without probing target data. Also checks unrooted (`Start::NoRootYet`) vault path.
fn check_item_3_key_only_and_already_open() {
    let mut env = Env::open(StartKind::Rooted);
    let agent = env.invite("GusKeyOnly", PersonKind::Agent);
    let agent2 = env.invite("HalSecond", PersonKind::Agent);

    let req = env.request_opening_req(
        "item3-key-only",
        key_of(&VERB_WRITE),
        "please open key only",
        None,
        vault_place(),
    );
    let (_, _) = expect_held(env.tell(&agent, &req), "key-only request_opening");

    let asks = env.open_asks_owner();
    assert_eq!(asks.len(), 1);
    let preview = asks[0].opening.as_ref().expect("opening preview").clone();
    assert_eq!(preview.warning, ENGINE_WARNING_KEY_ONLY);
    assert_eq!(preview.warning, engine_warning(false));
    assert!(preview.target.is_none());
    assert!(
        !preview
            .choices
            .iter()
            .any(|c| c.choice == OpeningChoice::ApproveOnce),
        "ApproveOnce must NOT be offered for key-only"
    );
    assert!(
        preview
            .choices
            .iter()
            .any(|c| c.choice == OpeningChoice::ApproveAlways)
    );
    assert!(
        preview
            .choices
            .iter()
            .any(|c| c.choice == OpeningChoice::Deny)
    );

    // Attempting `ApproveOnce` on key-only is refused with zero settlement and zero Grant.
    let (ask_row, _) =
        core_checkin::read_ask(&env.gate.store.snapshot(), preview.ask).expect("ask");
    let once_try = env.owner_call_with_id(
        CallId::of(&[b"forged-once-on-key-only"]),
        ANSWER,
        frame(&AnswerArgs {
            ask: preview.ask,
            reply: Reply::ApproveOnce,
            proof: ProofKind::HolderKey,
            effect: ask_row.act.effect,
        }),
        None,
        vault_place(),
    );
    let _ = expect_refused(once_try, "ApproveOnce on key-only");

    // Owner answers `ApproveAlways`.
    let _ = expect_done(
        env.owner_answer_opening(&preview, OpeningChoice::ApproveAlways, ProofKind::HolderKey),
        "key-only ApproveAlways",
    );
    let key_power = setting_key_power(&key_of(&VERB_WRITE)).unwrap();
    let agent_grants: Vec<_> = env
        .gate
        .folded
        .grant
        .standing_of(&Holder::person(agent.id))
        .into_iter()
        .filter(|g| g.powers.contains(&key_power))
        .collect();
    assert_eq!(agent_grants.len(), 1, "one exact Grant given");
    assert_eq!(agent_grants[0].powers.len(), 1);
    assert_eq!(agent_grants[0].holder, Holder::person(agent.id));
    let grant_id = agent_grants[0].id;
    assert!(
        !env.gate
            .folded
            .grant
            .standing_of(&Holder::person(agent2.id))
            .iter()
            .any(|g| g.powers.contains(&key_power)),
        "other agent received no Grant"
    );
    // Setting `K` MUST remain `false` (never set `true`).
    let val = core_setting::value_in_force(
        &env.gate.store.snapshot(),
        &env.gate.tables.keys,
        &key_of(&VERB_WRITE),
        &core_setting::ReadAt::vault(),
    )
    .expect("setting reads")
    .value;
    assert_eq!(
        val,
        Value::Bool(false),
        "ApproveAlways never flips Setting K"
    );

    // Tick completes key-only proposal with `OpeningOutcome::KeyOpened` citing actual `GrantId`.
    let report = env.tick();
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    let (done_bytes, _) = expect_done(env.tell(&agent, &req), "key-only retell after completion");
    let outcome: OpeningOutcome = postcard::from_bytes(&done_bytes).expect("OpeningOutcome");
    assert_eq!(
        outcome,
        OpeningOutcome::KeyOpened {
            key: key_of(&VERB_WRITE),
            reach: Reach::Vault,
            grant: grant_id,
        }
    );
    assert!(env.gate.store.snapshot().scan(&KIND_MARKER, &[]).is_empty());

    // Agent STILL cannot execute target verb without ordinary power!
    let (ref_np, _) = expect_refused(
        env.tell(
            &agent,
            &env.write_req(&agent, VERB_WRITE, "still-no-power", vault_place()),
        ),
        "target without ordinary power",
    );
    assert_eq!(ref_np.word, core_grant::words::MISSING_POWER);

    // Already-open checks (Named Grant, Direct Owner, Setting K = true) all refused without probing.
    let (ref_named, _) = expect_refused(
        env.tell(
            &agent,
            &env.request_opening_req(
                "item3-already-named",
                key_of(&VERB_WRITE),
                "already has named grant",
                None,
                vault_place(),
            ),
        ),
        "already open via Named Grant",
    );
    assert_eq!(ref_named.word, req_words::OPENING_ALREADY_OPEN);

    let (ref_owner, _) = expect_refused(
        env.owner_call_with_id(
            CallId::of(&[b"item3-owner-already-open"]),
            REQUEST_OPENING,
            frame(&OpeningRequest {
                key: key_of(&VERB_WRITE),
                requester_reason: "owner already open".into(),
                target: None,
            }),
            None,
            vault_place(),
        ),
        "already open via Direct Owner",
    );
    assert_eq!(ref_owner.word, req_words::OPENING_ALREADY_OPEN);

    env.set_key(key_of(&VERB_WRITE_SECOND), Value::Bool(true));
    let (ref_setting, _) = expect_refused(
        env.tell(
            &agent2,
            &env.request_opening_req(
                "item3-already-setting",
                key_of(&VERB_WRITE_SECOND),
                "setting already true",
                None,
                vault_place(),
            ),
        ),
        "already open via Setting K == true",
    );
    assert_eq!(ref_setting.word, req_words::OPENING_ALREADY_OPEN);

    // Also verify `checkin.answer` works on an UNROOTED (`Start::NoRootYet`) vault (`rooted_only: false`).
    let mut unrooted = Env::open(StartKind::Unrooted);
    let u_agent = unrooted.invite("IvyUnrooted", PersonKind::Agent);
    let u_req = unrooted.request_opening_req(
        "unrooted-key-only",
        key_of(&VERB_WRITE),
        "unrooted key request",
        None,
        vault_place(),
    );
    let _ = expect_held(unrooted.tell(&u_agent, &u_req), "unrooted request_opening");
    let u_asks = unrooted.open_asks_owner();
    assert_eq!(u_asks.len(), 1);
    let u_preview = u_asks[0]
        .opening
        .as_ref()
        .expect("unrooted preview")
        .clone();
    let _ = expect_done(
        unrooted.owner_answer_opening(
            &u_preview,
            OpeningChoice::ApproveAlways,
            ProofKind::ConfirmByHand,
        ),
        "unrooted ApproveAlways",
    );
    let u_rep = unrooted.tick();
    assert!(u_rep.refused.is_empty(), "{:?}", u_rep.refused);
    let (u_out, _) = expect_done(unrooted.tell(&u_agent, &u_req), "unrooted key-only done");
    assert!(matches!(
        postcard::from_bytes::<OpeningOutcome>(&u_out).expect("outcome"),
        OpeningOutcome::KeyOpened { .. }
    ));
}

/// Matrix Item 4: invalid answer controls — self, fork, non-Owner with `checkin.answer` power,
/// demoted Owner, altered call name, altered effect, stale sudo, failed device signing,
/// multi-machine `ApproveOnce` -> zero settlement and zero Grant; valid Owner still answers cleanly.
/// Also confirms agent-Owner `ApproveAlways` hits affected-party world-widening check.
fn check_item_4_invalid_answer_controls() {
    let mut env = Env::open(StartKind::Rooted);
    let agent = env.invite("ReqAgent4", PersonKind::Agent);
    let fork = env.invite("ForkAgent4", PersonKind::Agent);
    let non_owner = env.invite("NonOwner4", PersonKind::Human);
    let demoted_pre = env.invite("DemotedOwner4", PersonKind::Human);
    let agent_owner_pre = env.invite("AgentOwner4", PersonKind::Agent);

    // Give self (`agent`) ordinary `powers::ANSWER` too so its self-answer attempt passes
    // `judge_power` and reaches `opening::answer` (`checkin.own_ask`).
    env.give(Holder::person(agent.id), &[VERB_WRITE, powers::ANSWER]);
    env.name_agent_here(agent.id);
    env.never_ask(agent.id);
    // Give non-Owner explicit `checkin.answer` power (must still be refused!).
    env.give(
        Holder::person(non_owner.id),
        &[powers::ANSWER, powers::READ],
    );
    // Promote fork to Owner + enrol owner-grade device key (must STILL be refused by CK-2!).
    env.make_owner(fork.id);
    let (_, fork_key) = env.enrol_owner_device_in_gate_keystore(&fork);
    // Promote demoted_pre to Owner + enrol owner-grade key, then demote via `grant.take_back`,
    // and grant ordinary `powers::ANSWER` so its attempt passes `judge_power` and reaches
    // `core_body::opening::decide`!
    let demoted_owner_grant = env.make_owner(demoted_pre.id);
    let (_, demoted_key) = env.enrol_owner_device_in_gate_keystore(&demoted_pre);
    env.take_back(demoted_owner_grant);
    env.give(Holder::person(demoted_pre.id), &[powers::ANSWER]);
    // Promote agent_owner_pre to Agent Owner + enrol owner-grade key (for world-widening check).
    env.make_owner(agent_owner_pre.id);
    env.name_agent_here(agent_owner_pre.id);
    let (_, agent_owner_key) = env.enrol_owner_device_in_gate_keystore(&agent_owner_pre);

    // Seed trusted Run lineage in `TABLE_SPAWN`: `fork` spawned from `agent`!
    let spawn_row = SpawnParent {
        agent: fork.id.0,
        parent: agent.id.0,
        work: WorkId(Id::of(TEST_P, &[b"work-spawn-4"])),
    };
    let t_spawn = env.next_time();
    commit_at(
        &mut env.gate,
        CommitPlan {
            header: ActHeader {
                call: CallId::of(&[b"seed-spawn-4"]),
                verb: Name::new("test.seed_spawn"),
                actor: Holder::person(env.owner),
                for_whom: Holder::person(env.owner),
                origin: Origin::Host,
                place: vault_place(),
                under: Vec::new(),
                proved: None,
            },
            end: ReceiptEnd::Applied,
            word: None,
            batch: Batch::new().put(
                Draft::in_form(
                    RowKey::by_id(TABLE_SPAWN, fork.id.0),
                    TABLE_SPAWN,
                    vault_place(),
                    &spawn_row,
                )
                .expect("spawn draft"),
            ),
            arrived: Vec::new(),
            acts: Vec::new(),
            clear: Vec::new(),
            keep_answer: None,
        },
        t_spawn,
    )
    .expect("spawn row commits");

    // Agent files attached opening request.
    let req = env.request_opening_req(
        "item4-ask",
        key_of(&VERB_WRITE),
        "test invalid answer controls",
        Some(OpeningTarget {
            verb: VERB_WRITE,
            frame: frame(&"item4-ok".to_string()),
        }),
        vault_place(),
    );
    let _ = expect_held(env.tell(&agent, &req), "item4 request_opening");

    let asks = env.open_asks_owner();
    assert_eq!(asks.len(), 1);
    let preview = asks[0].opening.as_ref().expect("preview").clone();
    let (ask_row, _) =
        core_checkin::read_ask(&env.gate.store.snapshot(), preview.ask).expect("ask");
    let key_power = setting_key_power(&key_of(&VERB_WRITE)).unwrap();

    let assert_still_waiting = |env: &Env, label: &str| {
        let (a, _) = core_checkin::read_ask(&env.gate.store.snapshot(), preview.ask).expect("ask");
        assert!(
            a.state.is_waiting() && a.settlement.is_none(),
            "{label}: ask must remain waiting with no settlement"
        );
        assert!(
            !env.gate
                .folded
                .grant
                .standing_of(&Holder::person(agent.id))
                .iter()
                .any(|g| g.powers.contains(&key_power)),
            "{label}: zero opening Grant"
        );
    };

    let once_offered = preview
        .choices
        .iter()
        .find(|c| c.choice == OpeningChoice::ApproveOnce && c.proof == ProofKind::HolderKey)
        .expect("ApproveOnce offered");
    let always_offered = preview
        .choices
        .iter()
        .find(|c| c.choice == OpeningChoice::ApproveAlways && c.proof == ProofKind::HolderKey)
        .expect("ApproveAlways offered");

    let item4_request = OpeningRequest {
        key: key_of(&VERB_WRITE),
        requester_reason: "test invalid answer controls".into(),
        target: Some(OpeningTarget {
            verb: VERB_WRITE,
            frame: frame(&"item4-ok".to_string()),
        }),
    };
    let item4_vault = env.gate.folded.vault.vault();
    let item4_machine = env.gate.machine;
    let binding_for = |owner: PersonId, owner_kind: PersonKind| OpeningBinding {
        vault: item4_vault,
        machine: item4_machine,
        ask: preview.ask,
        owner,
        owner_kind,
        requester: agent.id,
        fork: ask_row.fork,
        place: vault_place(),
        reach: Reach::Vault,
        source: OpeningSource::Direct,
        proposal: req.call,
        request: item4_request.clone(),
        effect: Some(ask_row.act.effect),
        named: Vec::new(),
    };
    let owner_bound_call_id = CallId::of(&[binding_for(env.owner, PersonKind::Human)
        .call_name(OpeningChoice::ApproveOnce, ProofKind::HolderKey)
        .as_bytes()]);
    assert_eq!(
        owner_bound_call_id, once_offered.call_id,
        "caller-bound OpeningBinding helper must match Gate offered call_id"
    );

    // 1. Self tries to answer with `powers::ANSWER` and its own `OpeningBinding` call_id ->
    //    reaches `opening::answer` and is refused with `checkin.own_ask`!
    let self_call_id = CallId::of(&[binding_for(agent.id, PersonKind::Agent)
        .call_name(OpeningChoice::ApproveOnce, ProofKind::HolderKey)
        .as_bytes()]);
    let (ref_self, _) = expect_refused(
        env.tell(
            &agent,
            &CallReq {
                call: self_call_id,
                verb: ANSWER,
                input: frame(&AnswerArgs {
                    ask: preview.ask,
                    reply: Reply::ApproveOnce,
                    proof: ProofKind::HolderKey,
                    effect: ask_row.act.effect,
                }),
                presented: Presented::OneMachine,
                for_whom: None,
                place: vault_place(),
            },
        ),
        "self answer",
    );
    assert_eq!(ref_self.word, core_checkin::words::OWN_ASK);
    assert_still_waiting(&env, "self");

    // 2. Fork (even though promoted to live Owner!) tries to answer -> refused (`checkin.own_ask`)!
    let (ref_fork, _) = expect_refused(
        env.tell_with_gate_key(
            fork_key,
            &CallReq {
                call: once_offered.call_id,
                verb: ANSWER,
                input: frame(&AnswerArgs {
                    ask: preview.ask,
                    reply: Reply::ApproveOnce,
                    proof: ProofKind::HolderKey,
                    effect: ask_row.act.effect,
                }),
                presented: Presented::OneMachine,
                for_whom: None,
                place: vault_place(),
            },
            Some(fork_key),
        ),
        "fork Owner answer",
    );
    assert_eq!(ref_fork.word, core_checkin::words::OWN_ASK);
    assert_still_waiting(&env, "fork");

    // 3. Non-Owner WITH `checkin.answer` power and its own `OpeningBinding` call_id ->
    //    reaches `core_body::opening::decide` live-Owner `proved_owner` check (`people.not_owner_grade`)!
    let non_owner_call_id = CallId::of(&[binding_for(non_owner.id, PersonKind::Human)
        .call_name(OpeningChoice::ApproveOnce, ProofKind::ConfirmByHand)
        .as_bytes()]);
    let (ref_non_owner, _) = expect_refused(
        env.tell(
            &non_owner,
            &CallReq {
                call: non_owner_call_id,
                verb: ANSWER,
                input: frame(&AnswerArgs {
                    ask: preview.ask,
                    reply: Reply::ApproveOnce,
                    proof: ProofKind::ConfirmByHand,
                    effect: ask_row.act.effect,
                }),
                presented: Presented::OneMachine,
                for_whom: None,
                place: vault_place(),
            },
        ),
        "non-Owner with checkin.answer power",
    );
    assert_eq!(ref_non_owner.word, core_people::words::NOT_OWNER_GRADE);
    assert_still_waiting(&env, "non-owner");

    // 4. Demoted Owner WITH ordinary `checkin.answer` power and its own `OpeningBinding` call_id ->
    //    reaches `core_body::opening::decide` live-Owner `proved_owner` check (`people.not_owner_grade`)!
    let demoted_call_id = CallId::of(&[binding_for(demoted_pre.id, PersonKind::Human)
        .call_name(OpeningChoice::ApproveOnce, ProofKind::HolderKey)
        .as_bytes()]);
    let (ref_demoted, _) = expect_refused(
        env.tell_with_gate_key(
            demoted_key,
            &CallReq {
                call: demoted_call_id,
                verb: ANSWER,
                input: frame(&AnswerArgs {
                    ask: preview.ask,
                    reply: Reply::ApproveOnce,
                    proof: ProofKind::HolderKey,
                    effect: ask_row.act.effect,
                }),
                presented: Presented::OneMachine,
                for_whom: None,
                place: vault_place(),
            },
            Some(demoted_key),
        ),
        "demoted Owner answer",
    );
    assert_eq!(ref_demoted.word, core_people::words::NOT_OWNER_GRADE);
    assert_still_waiting(&env, "demoted owner");

    // 5. Altered call name (`CallId`) by valid Owner -> refused!
    let _ = expect_refused(
        env.owner_call_with_id(
            CallId::of(&[b"altered-call-name"]),
            ANSWER,
            frame(&AnswerArgs {
                ask: preview.ask,
                reply: Reply::ApproveOnce,
                proof: ProofKind::HolderKey,
                effect: ask_row.act.effect,
            }),
            None,
            vault_place(),
        ),
        "altered call name",
    );
    assert_still_waiting(&env, "altered call name");

    // 6. Altered effect by valid Owner -> refused!
    let _ = expect_refused(
        env.owner_call_with_id(
            once_offered.call_id,
            ANSWER,
            frame(&AnswerArgs {
                ask: preview.ask,
                reply: Reply::ApproveOnce,
                proof: ProofKind::HolderKey,
                effect: Id::of(TEST_P, &[b"wrong-effect"]),
            }),
            None,
            vault_place(),
        ),
        "altered effect",
    );
    assert_still_waiting(&env, "altered effect");

    // 7. Failed device signing (`gate.signing_key = None`) on rooted `ApproveAlways` -> refused
    //    with `gate.no_key_here`, zero settlement, zero Grant, and valid Owner can still answer!
    let saved_signing = env.gate.signing_key;
    env.gate.signing_key = None;
    let t_nosign = env.next_time();
    let pres_nosign = env.present_gate_key(
        saved_signing.expect("owner key"),
        always_offered.call_id,
        t_nosign,
    );
    let nosign_ans = env.gate.call(
        CallReq {
            call: always_offered.call_id,
            verb: ANSWER,
            input: frame(&AnswerArgs {
                ask: preview.ask,
                reply: Reply::ApproveAlways,
                proof: ProofKind::HolderKey,
                effect: ask_row.act.effect,
            }),
            presented: pres_nosign,
            for_whom: None,
            place: vault_place(),
        },
        t_nosign,
    );
    env.gate.signing_key = saved_signing;
    let (ref_nosign, _) = expect_refused(nosign_ans, "failed device signing");
    assert_eq!(ref_nosign.word, core_gate::words::NO_KEY_HERE);
    assert_still_waiting(&env, "failed device signing");

    // 8. Agent-Owner `ApproveAlways` hits world-widening affected-party check (Held, NOT applied!).
    let (raw_ao_asks, _) = expect_done(
        env.tell_with_gate_key(
            agent_owner_key,
            &CallReq {
                call: CallId::of(&[b"agent-owner-open-asks"]),
                verb: OPEN_ASKS,
                input: frame(&()),
                presented: Presented::OneMachine,
                for_whom: None,
                place: vault_place(),
            },
            Some(agent_owner_key),
        ),
        "agent-owner open_asks",
    );
    let ao_asks: Vec<OpenAskSeen> = postcard::from_bytes(&raw_ao_asks).expect("ao asks");
    let ao_preview = ao_asks
        .iter()
        .find(|a| a.ask == preview.ask)
        .and_then(|a| a.opening.as_ref())
        .expect("agent-owner sees opening preview");
    let ao_always = ao_preview
        .choices
        .iter()
        .find(|c| c.choice == OpeningChoice::ApproveAlways && c.proof == ProofKind::HolderKey)
        .expect("agent-owner ApproveAlways choice");
    let ao_ans = env.tell_with_gate_key(
        agent_owner_key,
        &CallReq {
            call: ao_always.call_id,
            verb: ANSWER,
            input: frame(&AnswerArgs {
                ask: preview.ask,
                reply: Reply::ApproveAlways,
                proof: ProofKind::HolderKey,
                effect: ask_row.act.effect,
            }),
            presented: Presented::OneMachine,
            for_whom: None,
            place: vault_place(),
        },
        Some(agent_owner_key),
    );
    assert!(
        matches!(ao_ans, CallAnswer::Held { .. }),
        "agent-Owner ApproveAlways must be held by world-widening affected-party Check-in: {ao_ans:?}"
    );
    assert_still_waiting(&env, "agent-owner world-widening hold");

    // Valid Human Owner STILL answers cleanly afterwards!
    let _ = expect_done(
        env.owner_answer_opening(&preview, OpeningChoice::ApproveAlways, ProofKind::HolderKey),
        "valid Owner answers cleanly after all invalid controls",
    );
    let rep = env.tick();
    assert!(rep.refused.is_empty(), "{:?}", rep.refused);
    assert!(env.marker("item4-ok").is_some());

    // 9. Stale sudo on hosted vault (`Start::HostedFor`): open sudo, advance past idle timeout,
    //    verify stale sudo is refused with zero settlement, then fresh sudo answers cleanly!
    let acct = Id::of(TEST_P, &[b"hosted-owner-acct"]);
    let mut hosted = Env::open(StartKind::Hosted(acct));
    // Install probe pack with active sudo.
    let open_fresh_sudo = |h: &mut Env, label: &str| {
        let t_s = h.next_time();
        let login = h
            .gate
            .attest_fresh_login(h.owner, t_s.authority)
            .expect("fresh login");
        let call = CallId::of(&[b"sudo", label.as_bytes()]);
        let pres = h.owner_present(call, t_s);
        let ans = h.gate.call(
            CallReq {
                call,
                verb: Name::new("checkin.open_sudo"),
                input: frame(&OpenSudoArgs {
                    by: ProofKind::FreshLogin,
                    login: Some(login),
                }),
                presented: pres,
                for_whom: None,
                place: vault_place(),
            },
            t_s,
        );
        expect_done(ans, "open_sudo");
    };
    open_fresh_sudo(&mut hosted, "install");
    hosted.owner_confirmed_raw(
        Name::new("pack.install"),
        probe_decl().encode(),
        vault_place(),
    );
    let _ = hosted.tick();
    let h_agent = hosted.invite("HostedAgent", PersonKind::Agent);
    let h_req = hosted.request_opening_req(
        "hosted-req",
        key_of(&VERB_WRITE),
        "hosted stale sudo check",
        None,
        vault_place(),
    );
    let _ = expect_held(hosted.tell(&h_agent, &h_req), "hosted request_opening");
    let h_asks = hosted.open_asks_owner();
    let h_preview = h_asks[0].opening.as_ref().expect("hosted preview").clone();

    // Advance clock 2 hours so sudo lapses (stale sudo)!
    hosted.advance_ms(2 * 60 * 60 * 1_000);
    let stale_ans = hosted.owner_answer_opening(
        &h_preview,
        OpeningChoice::ApproveAlways,
        ProofKind::ConfirmByHand,
    );
    let _ = expect_refused(stale_ans, "stale sudo opening answer");
    let (h_ask_after, _) =
        core_checkin::read_ask(&hosted.gate.store.snapshot(), h_preview.ask).expect("ask");
    assert!(
        h_ask_after.state.is_waiting() && h_ask_after.settlement.is_none(),
        "stale sudo must not settle"
    );
    // Open fresh sudo and answer cleanly with the EXACT same bound call_name!
    open_fresh_sudo(&mut hosted, "answer-now");
    let _ = expect_done(
        hosted.owner_answer_opening(
            &h_preview,
            OpeningChoice::ApproveAlways,
            ProofKind::ConfirmByHand,
        ),
        "fresh sudo opening answer",
    );

    // 10. Multi-machine vault: `ApproveOnce` is neither offered nor accepted!
    let mut multi = Env::open(StartKind::Rooted);
    let _peer = multi.pair_second_machine();
    let m_agent = multi.invite("MultiAgent", PersonKind::Agent);
    multi.give(Holder::person(m_agent.id), &[VERB_WRITE]);
    multi.name_agent_here(m_agent.id);
    multi.never_ask(m_agent.id);
    let m_req = multi.request_opening_req(
        "multi-req",
        key_of(&VERB_WRITE),
        "multi machine attached write",
        Some(OpeningTarget {
            verb: VERB_WRITE,
            frame: frame(&"multi-1".to_string()),
        }),
        vault_place(),
    );
    let _ = expect_held(multi.tell(&m_agent, &m_req), "multi request_opening");
    let m_asks = multi.open_asks_owner();
    let m_preview = m_asks[0].opening.as_ref().expect("multi preview").clone();
    assert!(
        !m_preview
            .choices
            .iter()
            .any(|c| c.choice == OpeningChoice::ApproveOnce),
        "multi-machine vault must not offer ApproveOnce"
    );
    let (m_ask_row, _) =
        core_checkin::read_ask(&multi.gate.store.snapshot(), m_preview.ask).expect("ask");
    let _ = expect_refused(
        multi.owner_call_with_id(
            CallId::of(&[b"forged-multi-once"]),
            ANSWER,
            frame(&AnswerArgs {
                ask: m_preview.ask,
                reply: Reply::ApproveOnce,
                proof: ProofKind::HolderKey,
                effect: m_ask_row.act.effect,
            }),
            None,
            vault_place(),
        ),
        "multi-machine ApproveOnce refused",
    );
}

/// Matrix Item 5: `ApproveOnce` on single-machine attached write — concurrent/raced resumes,
/// restart/reopen, repeat of original `CallId`, and fresh requested act -> exactly one effect
/// under original requester (never Owner impersonation), spent ask, zero standing Grant, repeat
/// returns end only, fresh request asks anew. Also checks independent Check-in wait is never
/// bypassed and `Cover` never propagates.
fn check_item_5_approve_once_single_machine() {
    let mut env = Env::open(StartKind::Rooted);
    let agent = env.invite("OnceAgent", PersonKind::Agent);
    env.give(Holder::person(agent.id), &[VERB_WRITE, VERB_WRITE_GUARDED]);
    env.name_agent_here(agent.id);
    env.never_ask(agent.id);

    let req = env.request_opening_req(
        "item5-once-1",
        key_of(&VERB_WRITE),
        "single-shot write",
        Some(OpeningTarget {
            verb: VERB_WRITE,
            frame: frame(&"once-1".to_string()),
        }),
        vault_place(),
    );
    let (held, _) = expect_held(env.tell(&agent, &req), "item5 request_opening");
    let asks = env.open_asks_owner();
    let preview = asks[0].opening.as_ref().expect("preview").clone();

    let _ = expect_done(
        env.owner_answer_opening(&preview, OpeningChoice::ApproveOnce, ProofKind::HolderKey),
        "item5 ApproveOnce",
    );

    // Zero standing Grant for `KEY_WRITE`!
    let key_power = setting_key_power(&key_of(&VERB_WRITE)).unwrap();
    assert!(
        !env.gate
            .folded
            .grant
            .standing_of(&Holder::person(agent.id))
            .iter()
            .any(|g| g.powers.contains(&key_power)),
        "ApproveOnce creates zero Grant"
    );

    // Raced/concurrent resumes: call `resume_held` twice back-to-back AND `tick`!
    let runs_before = env.write_runs.load(Ordering::SeqCst);
    let t1 = env.next_time();
    let first = resume_held(&mut env.gate, held, t1);
    let (out1, rec1) = expect_done(first, "first resume_held lands");
    assert_eq!(
        rec1.actor,
        Holder::person(agent.id),
        "executed under original requester, never Owner"
    );
    assert_eq!(rec1.for_whom, Holder::person(agent.id));
    let decoded1: OpeningOutcome = postcard::from_bytes(&out1).expect("OpeningOutcome");
    assert_eq!(
        decoded1,
        OpeningOutcome::TargetDone {
            verb: VERB_WRITE,
            output_form: Name::new("opening_probe.out"),
            output: b"done:once-1".to_vec(),
            grant: None,
        }
    );

    let t2 = env.next_time();
    let second = resume_held(&mut env.gate, held, t2);
    let _ = expect_refused(second, "second raced resume_held must not re-execute");
    let rep = env.tick();
    assert!(
        rep.refused
            .iter()
            .all(|r| r.word == core_gate::words::HELD_ACT_GONE),
        "tick after manual resume_held clears leftover marker cleanly: {:?}",
        rep.refused
    );

    // Strictly ONE execution, marker attributed to original requester, AskState::Spent, zero Grant,
    // reservation scrubbed.
    assert_eq!(
        env.write_runs.load(Ordering::SeqCst) - runs_before,
        1,
        "exactly one execution"
    );
    let m = env.marker("once-1").expect("marker written");
    assert_eq!(m.actor, Holder::person(agent.id));
    let (ask_spent, _) =
        core_checkin::read_ask(&env.gate.store.snapshot(), preview.ask).expect("ask");
    assert_eq!(ask_spent.state, AskState::Spent);
    assert!(!env.opening_table_contains_bytes(b"single-shot write"));
    assert!(
        !env.gate
            .folded
            .grant
            .standing_of(&Holder::person(agent.id))
            .iter()
            .any(|g| g.powers.contains(&key_power))
    );

    // Restart / reopen from `StoreAt::Folder`!
    let mut env = env.reopen();
    // Repeat of original `CallId` returns terminal end ONLY (`output.is_empty()`), zero re-run.
    let (rep_out, rep_rec) = expect_done(env.tell(&agent, &req), "repeat after reopen");
    assert!(
        rep_out.is_empty(),
        "ApproveOnce repeat must return terminal end only (no kept answer bytes)"
    );
    assert_eq!(rep_rec.id, rec1.id);
    assert_eq!(
        env.write_runs.load(Ordering::SeqCst) - runs_before,
        1,
        "repeat after reopen must not re-execute"
    );

    // Direct fresh write is still denied (`gate.opening_required`), and fresh request asks anew!
    let (ref_direct, _) = expect_refused(
        env.tell(
            &agent,
            &env.write_req(&agent, VERB_WRITE, "once-2", vault_place()),
        ),
        "direct write after ApproveOnce",
    );
    assert_eq!(ref_direct.word, GATE_OPENING_REQUIRED);
    let fresh_req = env.request_opening_req(
        "item5-once-2",
        key_of(&VERB_WRITE),
        "second single-shot request",
        Some(OpeningTarget {
            verb: VERB_WRITE,
            frame: frame(&"once-2".to_string()),
        }),
        vault_place(),
    );
    let _ = expect_held(env.tell(&agent, &fresh_req), "fresh request asks anew");

    // Independent Check-in prerequisite (`AlwaysAsk` mode row on `EFFECT_GUARDED`): when the
    // Owner's `HolderKey` opening yes would settle that ordinary Check-in ask immediately as a
    // `Go` (Owner on rung 0, proof accepted, no quorum/window), the attached act executes once.
    {
        let whom = Whom::Person(agent.id);
        let author = Author::PolicyHolder(env.owner);
        let about = Subject::Effect(EFFECT_GUARDED);
        let row = ModeRow {
            id: core_checkin::mode_row_id(&about, &Reach::Vault, &whom, &author),
            about,
            at: Reach::Vault,
            whom,
            mode: Mode::AlwaysAsk,
            author,
        };
        env.owner_done(
            Name::new("checkin.write_mode_row"),
            &ModeChange::Put(row),
            vault_place(),
        );
    }
    let runs_before_guarded = env.write_runs.load(Ordering::SeqCst);
    let guarded_req = env.request_opening_req(
        "item5-guarded",
        key_of(&VERB_WRITE_GUARDED),
        "guarded independent wait",
        Some(OpeningTarget {
            verb: VERB_WRITE_GUARDED,
            frame: frame(&"guarded-1".to_string()),
        }),
        vault_place(),
    );
    let (held_g, _) = expect_held(env.tell(&agent, &guarded_req), "guarded request_opening");
    let g_preview = env
        .open_asks_owner()
        .into_iter()
        .find(|a| {
            a.opening
                .as_ref()
                .is_some_and(|p| p.key == key_of(&VERB_WRITE_GUARDED))
        })
        .and_then(|a| a.opening)
        .expect("guarded preview");
    let _ = expect_done(
        env.owner_answer_opening(&g_preview, OpeningChoice::ApproveOnce, ProofKind::HolderKey),
        "guarded ApproveOnce",
    );
    let t_g = env.next_time();
    let _ = expect_done(
        resume_held(&mut env.gate, held_g, t_g),
        "ordinary wait settled immediately by Owner's opening yes runs attached act once",
    );
    assert_eq!(
        env.write_runs.load(Ordering::SeqCst) - runs_before_guarded,
        1,
        "guarded attached act executes once"
    );
    let m_g = env
        .marker("guarded-1")
        .expect("guarded marker written once");
    assert_eq!(m_g.actor, Holder::person(agent.id));
    let t_g2 = env.next_time();
    let _ = expect_refused(
        resume_held(&mut env.gate, held_g, t_g2),
        "second resume of guarded held act must not re-execute",
    );
    assert_eq!(
        env.write_runs.load(Ordering::SeqCst) - runs_before_guarded,
        1,
        "no second execution of guarded attached act"
    );

    // When the ordinary Check-in wait CANNOT be settled immediately by the Owner's opening answer
    // (a non-Owner power holder with NeverAsk stands on rung 0 ahead of Owners, so the Owner is
    // not reached on the initial rung), resume MUST still refuse `checkin.other_act` and write
    // nothing.
    let helper = env.invite("GuardedHolder", PersonKind::Human);
    env.give(Holder::person(helper.id), &[VERB_WRITE_GUARDED]);
    env.never_ask(helper.id);
    let unsettled_req = env.request_opening_req(
        "item5-guarded-unsettled",
        key_of(&VERB_WRITE_GUARDED),
        "guarded wait whose initial rung does not reach Owner",
        Some(OpeningTarget {
            verb: VERB_WRITE_GUARDED,
            frame: frame(&"guarded-unsettled".to_string()),
        }),
        vault_place(),
    );
    let (held_u, _) = expect_held(
        env.tell(&agent, &unsettled_req),
        "unsettled guarded request_opening",
    );
    let u_preview = env
        .open_asks_owner()
        .into_iter()
        .find(|a| {
            a.opening
                .as_ref()
                .is_some_and(|p| p.key == key_of(&VERB_WRITE_GUARDED))
        })
        .and_then(|a| a.opening)
        .expect("unsettled guarded preview");
    let _ = expect_done(
        env.owner_answer_opening(&u_preview, OpeningChoice::ApproveOnce, ProofKind::HolderKey),
        "unsettled guarded ApproveOnce",
    );
    let t_u = env.next_time();
    let (ref_u, _) = expect_refused(
        resume_held(&mut env.gate, held_u, t_u),
        "ordinary wait not reached by Owner on initial rung must refuse OTHER_ACT",
    );
    assert_eq!(ref_u.word, core_checkin::words::OTHER_ACT);
    assert!(env.marker("guarded-unsettled").is_none());
}

/// Matrix Item 6: `ApproveAlways` followed by two new actions and one `grant.take_back` ->
/// one real `Give` (no mode row, Setting `K` unchanged), subsequent actions execute without
/// opening prompt citing the exact `GrantId` in `Receipt.under`, take-back closes the edge,
/// ordinary power stays intact.
fn check_item_6_approve_always_and_take_back() {
    let mut env = Env::open(StartKind::Rooted);
    let agent = env.invite("AlwaysAgent", PersonKind::Agent);
    let ordinary_grant = env.give(Holder::person(agent.id), &[VERB_WRITE]);
    env.name_agent_here(agent.id);
    env.never_ask(agent.id);

    let mode_rows_before = env.gate.store.snapshot().scan(&TABLE_MODE_ROW, &[]).len();

    let req = env.request_opening_req(
        "item6-always-0",
        key_of(&VERB_WRITE),
        "ongoing write access",
        Some(OpeningTarget {
            verb: VERB_WRITE,
            frame: frame(&"always-0".to_string()),
        }),
        vault_place(),
    );
    let _ = expect_held(env.tell(&agent, &req), "item6 request_opening");
    let preview = env.open_asks_owner()[0].opening.clone().expect("preview");

    let _ = expect_done(
        env.owner_answer_opening(&preview, OpeningChoice::ApproveAlways, ProofKind::HolderKey),
        "item6 ApproveAlways",
    );

    // One real Give, zero new mode rows, Setting K still false!
    assert_eq!(
        env.gate.store.snapshot().scan(&TABLE_MODE_ROW, &[]).len(),
        mode_rows_before,
        "ApproveAlways adds no TABLE_MODE_ROW"
    );
    let val = core_setting::value_in_force(
        &env.gate.store.snapshot(),
        &env.gate.tables.keys,
        &key_of(&VERB_WRITE),
        &core_setting::ReadAt::vault(),
    )
    .expect("setting")
    .value;
    assert_eq!(val, Value::Bool(false), "Setting K unchanged");

    let key_power = setting_key_power(&key_of(&VERB_WRITE)).unwrap();
    let opening_grant = env
        .gate
        .folded
        .grant
        .standing_of(&Holder::person(agent.id))
        .into_iter()
        .find(|g| g.powers.contains(&key_power))
        .expect("opening Grant stands")
        .id;

    let rep = env.tick();
    assert!(rep.refused.is_empty(), "{:?}", rep.refused);
    assert!(env.marker("always-0").is_some());
    let (retell_bytes, retell_rec) =
        expect_done(env.tell(&agent, &req), "item6 retell after completion");
    assert!(
        retell_rec.under.contains(&opening_grant.0),
        "resumed attached write Receipt.under must cite exact GrantId"
    );
    assert_eq!(
        postcard::from_bytes::<OpeningOutcome>(&retell_bytes).expect("outcome"),
        OpeningOutcome::TargetDone {
            verb: VERB_WRITE,
            output_form: Name::new("opening_probe.out"),
            output: b"done:always-0".to_vec(),
            grant: Some(opening_grant),
        }
    );

    // Two new direct actions execute WITHOUT opening prompt, citing exact `GrantId` in `Receipt.under`!
    for tag in ["always-1", "always-2"] {
        let (_, rec) = expect_done(
            env.tell(
                &agent,
                &env.write_req(&agent, VERB_WRITE, tag, vault_place()),
            ),
            tag,
        );
        assert!(env.marker(tag).is_some());
        assert!(
            rec.under.contains(&opening_grant.0),
            "{tag}: Receipt.under must cite exact GrantId"
        );
        assert!(env.open_asks_owner().is_empty());
    }

    // One `grant.take_back` closes the opening edge; ordinary power stays intact!
    env.take_back(opening_grant);
    let (ref_after, _) = expect_refused(
        env.tell(
            &agent,
            &env.write_req(&agent, VERB_WRITE, "always-3", vault_place()),
        ),
        "direct write after take_back",
    );
    assert_eq!(
        ref_after.word, GATE_OPENING_REQUIRED,
        "take_back closes edge (and ordinary power still reaches opening_required, not missing_power)"
    );
    assert!(env.marker("always-3").is_none());
    assert!(
        env.gate
            .folded
            .grant
            .standing_of(&Holder::person(agent.id))
            .iter()
            .any(|g| g.id == ordinary_grant),
        "ordinary target power stays intact"
    );
    // Repeat of original `always-0` CallId now withholds kept answer after take-back!
    let (withheld_out, _) = expect_done(env.tell(&agent, &req), "repeat after take-back");
    assert!(
        withheld_out.is_empty(),
        "kept answer withheld once opening Grant is taken back"
    );

    check_item_6_sc17_repeat_rejudgement();
}

/// SC17 regression check for repeats of applied attached `ApproveAlways` `checkin.request_opening`
/// calls: revoking ordinary target power `G_ord` while `G_open` (or Setting `K = true`) remains in
/// force must withhold the kept answer (both when `measurement.served` is empty and non-empty), and
/// non-empty `measurement.served` rows must be re-checked through today's judged view of the target
/// verb (`receipt.verb`), withholding whenever a served row is no longer visible.
fn check_item_6_sc17_repeat_rejudgement() {
    // --- A. Empty `measurement.served`: revoking `G_ord` while `G_open` and Setting `K = true`
    //     remain in force must withhold the kept `OpeningOutcome::TargetDone` answer. ---
    {
        let mut env = Env::open(StartKind::Rooted);
        let agent = env.invite("Sc17EmptyAgent", PersonKind::Agent);
        let ordinary_grant = env.give(Holder::person(agent.id), &[VERB_WRITE]);
        env.name_agent_here(agent.id);
        env.never_ask(agent.id);

        let req = env.request_opening_req(
            "item6-sc17-empty",
            key_of(&VERB_WRITE),
            "sc17 empty served ordinary grant revocation",
            Some(OpeningTarget {
                verb: VERB_WRITE,
                frame: frame(&"sc17-empty".to_string()),
            }),
            vault_place(),
        );
        let _ = expect_held(env.tell(&agent, &req), "sc17 empty request_opening");
        let preview = env.open_asks_owner()[0].opening.clone().expect("preview");
        let _ = expect_done(
            env.owner_answer_opening(&preview, OpeningChoice::ApproveAlways, ProofKind::HolderKey),
            "sc17 empty ApproveAlways",
        );
        let key_power = setting_key_power(&key_of(&VERB_WRITE)).unwrap();
        let opening_grant = env
            .gate
            .folded
            .grant
            .standing_of(&Holder::person(agent.id))
            .into_iter()
            .find(|g| g.powers.contains(&key_power))
            .expect("opening Grant stands")
            .id;

        let rep = env.tick();
        assert!(rep.refused.is_empty(), "{:?}", rep.refused);
        assert!(
            read_measurement(&env.gate.store.snapshot(), &req.call)
                .is_none_or(|m| m.served.is_empty()),
            "expected empty measurement.served for plain write"
        );
        let (first_repeat, _) =
            expect_done(env.tell(&agent, &req), "sc17 empty repeat while standing");
        assert_eq!(
            postcard::from_bytes::<OpeningOutcome>(&first_repeat).expect("outcome"),
            OpeningOutcome::TargetDone {
                verb: VERB_WRITE,
                output_form: Name::new("opening_probe.out"),
                output: b"done:sc17-empty".to_vec(),
                grant: Some(opening_grant),
            }
        );

        // Matching direct `opening_probe.write` control under the same Grants.
        let direct_req = env.write_req(&agent, VERB_WRITE, "sc17-direct-empty", vault_place());
        let (direct_first, _) = expect_done(env.tell(&agent, &direct_req), "sc17 direct write");
        assert_eq!(direct_first, b"done:sc17-direct-empty");
        let (direct_repeat_ok, _) = expect_done(
            env.tell(&agent, &direct_req),
            "sc17 direct repeat while standing",
        );
        assert_eq!(direct_repeat_ok, b"done:sc17-direct-empty");

        // Take back `G_ord` while `G_open` STILL stands -> both direct and attached repeats withhold!
        env.take_back(ordinary_grant);
        assert!(
            env.gate
                .folded
                .grant
                .standing_of(&Holder::person(agent.id))
                .iter()
                .any(|g| g.id == opening_grant),
            "G_open must remain in force"
        );
        let (direct_withheld, _) = expect_done(
            env.tell(&agent, &direct_req),
            "sc17 direct repeat after G_ord take_back",
        );
        assert!(
            direct_withheld.is_empty(),
            "direct repeat must withhold after ordinary Grant revocation"
        );
        let (attached_withheld, _) = expect_done(
            env.tell(&agent, &req),
            "sc17 attached repeat after G_ord take_back",
        );
        assert!(
            attached_withheld.is_empty(),
            "attached request_opening repeat must withhold after ordinary Grant revocation while G_open stands"
        );

        // Even with Setting `K = true` in force, missing `G_ord` MUST still withhold!
        env.set_key(key_of(&VERB_WRITE), Value::Bool(true));
        let (attached_withheld_setting, _) = expect_done(
            env.tell(&agent, &req),
            "sc17 attached repeat after G_ord take_back with K = true",
        );
        assert!(
            attached_withheld_setting.is_empty(),
            "attached request_opening repeat must withhold after ordinary Grant revocation even when K = true"
        );
    }

    // --- B1. Non-empty `measurement.served`: revoking `G_ord` while `G_open` and `powers::READ`
    //     remain in force must withhold the kept answer. ---
    {
        let mut env = Env::open(StartKind::Rooted);
        let (raw_entity_key, _) = expect_done(
            env.owner_call_with_id(
                CallId::of(&[b"put-entity-sc17-served-ord"]),
                PUT_ENTITY,
                frame_with_place(
                    &PutEntityInput {
                        kind: KIND_NOTE,
                        origin: b"sc17-served-ord".to_vec(),
                        label: "sc17 served ord note".into(),
                        fields: BTreeMap::new(),
                        level: 0,
                        written_from: Vec::new(),
                    },
                    vault_place(),
                ),
                None,
                vault_place(),
            ),
            "put entity sc17-served-ord",
        );
        let entity_key: RowKey = postcard::from_bytes(&raw_entity_key).expect("RowKey");

        let agent = env.invite("Sc17ServedOrdAgent", PersonKind::Agent);
        let ordinary_grant = env.give(Holder::person(agent.id), &[VERB_WRITE]);
        let read_grant = env.give(Holder::person(agent.id), &[powers::READ]);
        env.name_agent_here(agent.id);
        env.never_ask(agent.id);

        let req = env.request_opening_req(
            "item6-sc17-served-ord",
            key_of(&VERB_WRITE),
            "sc17 served ordinary grant revocation",
            Some(OpeningTarget {
                verb: VERB_WRITE,
                frame: frame_with_binds(&"sc17-served-ord".to_string(), vec![entity_key.clone()]),
            }),
            vault_place(),
        );
        let _ = expect_held(env.tell(&agent, &req), "sc17 served ord request_opening");
        let preview = env.open_asks_owner()[0].opening.clone().expect("preview");
        let _ = expect_done(
            env.owner_answer_opening(&preview, OpeningChoice::ApproveAlways, ProofKind::HolderKey),
            "sc17 served ord ApproveAlways",
        );
        let key_power = setting_key_power(&key_of(&VERB_WRITE)).unwrap();
        let opening_grant = env
            .gate
            .folded
            .grant
            .standing_of(&Holder::person(agent.id))
            .into_iter()
            .find(|g| g.powers.contains(&key_power))
            .expect("opening Grant stands")
            .id;

        let rep = env.tick();
        assert!(rep.refused.is_empty(), "{:?}", rep.refused);
        let meas = read_measurement(&env.gate.store.snapshot(), &req.call)
            .expect("measurement row recorded");
        assert!(
            !meas.served.is_empty() && meas.served.contains(&entity_key),
            "attached write must record served Memory row, got {:?}",
            meas.served
        );
        let (repeat_ok, _) = expect_done(
            env.tell(&agent, &req),
            "sc17 served ord repeat while standing",
        );
        assert_eq!(
            postcard::from_bytes::<OpeningOutcome>(&repeat_ok).expect("outcome"),
            OpeningOutcome::TargetDone {
                verb: VERB_WRITE,
                output_form: Name::new("opening_probe.out"),
                output: b"done:sc17-served-ord".to_vec(),
                grant: Some(opening_grant),
            }
        );

        // Take back `G_ord` while `G_open` and `powers::READ` remain in force -> MUST withhold!
        env.take_back(ordinary_grant);
        assert!(
            env.gate
                .folded
                .grant
                .standing_of(&Holder::person(agent.id))
                .iter()
                .any(|g| g.id == opening_grant && g.id != read_grant)
        );
        let (withheld_out, _) = expect_done(
            env.tell(&agent, &req),
            "sc17 served ord repeat after G_ord take_back",
        );
        assert!(
            withheld_out.is_empty(),
            "non-empty served repeat must withhold when ordinary Grant is revoked"
        );
    }

    // --- B2. Non-empty `measurement.served`: target verb (`ShownTo::Input`) narrows view to the
    //     target audience; revoking audience sight OR erasing the served row while `G_ord` and
    //     `G_open` remain in force MUST withhold the kept answer! ---
    {
        let mut env = Env::open(StartKind::Rooted);
        let (raw_entity_key, _) = expect_done(
            env.owner_call_with_id(
                CallId::of(&[b"put-entity-sc17-served-vis"]),
                PUT_ENTITY,
                frame_with_place(
                    &PutEntityInput {
                        kind: KIND_NOTE,
                        origin: b"sc17-served-vis".to_vec(),
                        label: "sc17 served vis note".into(),
                        fields: BTreeMap::new(),
                        level: 0,
                        written_from: Vec::new(),
                    },
                    vault_place(),
                ),
                None,
                vault_place(),
            ),
            "put entity sc17-served-vis",
        );
        let entity_key: RowKey = postcard::from_bytes(&raw_entity_key).expect("RowKey");

        let agent = env.invite("Sc17ServedVisAgent", PersonKind::Agent);
        let audience_viewer = env.invite("Sc17AudienceViewer", PersonKind::Human);
        let _ordinary_grant = env.give(Holder::person(agent.id), &[VERB_WRITE_SHOWN]);
        let _agent_read = env.give(Holder::person(agent.id), &[powers::READ]);
        let audience_read = env.give(Holder::person(audience_viewer.id), &[powers::READ]);
        env.name_agent_here(agent.id);
        env.never_ask(agent.id);

        let target_frame = ActInput {
            args: postcard::to_allocvec(&"sc17-served-vis".to_string()).expect("args encode"),
            binds: vec![entity_key.clone()],
            audience: vec![Audience::Person(audience_viewer.id.0)],
            ..ActInput::default()
        }
        .encode();
        let req = env.request_opening_req(
            "item6-sc17-served-vis",
            key_of(&VERB_WRITE_SHOWN),
            "sc17 served row visibility under target verb view",
            Some(OpeningTarget {
                verb: VERB_WRITE_SHOWN,
                frame: target_frame,
            }),
            vault_place(),
        );
        let _ = expect_held(env.tell(&agent, &req), "sc17 served vis request_opening");
        let preview = env.open_asks_owner()[0].opening.clone().expect("preview");
        let _ = expect_done(
            env.owner_answer_opening(&preview, OpeningChoice::ApproveAlways, ProofKind::HolderKey),
            "sc17 served vis ApproveAlways",
        );
        let key_power = setting_key_power(&key_of(&VERB_WRITE_SHOWN)).unwrap();
        let opening_grant = env
            .gate
            .folded
            .grant
            .standing_of(&Holder::person(agent.id))
            .into_iter()
            .find(|g| g.powers.contains(&key_power))
            .expect("opening Grant stands")
            .id;

        let rep = env.tick();
        assert!(rep.refused.is_empty(), "{:?}", rep.refused);
        let meas = read_measurement(&env.gate.store.snapshot(), &req.call)
            .expect("measurement row recorded");
        assert!(
            !meas.served.is_empty() && meas.served.contains(&entity_key),
            "attached write_shown must record served Memory row, got {:?}",
            meas.served
        );
        let (repeat_ok, _) = expect_done(
            env.tell(&agent, &req),
            "sc17 served vis repeat while visible",
        );
        assert_eq!(
            postcard::from_bytes::<OpeningOutcome>(&repeat_ok).expect("outcome"),
            OpeningOutcome::TargetDone {
                verb: VERB_WRITE_SHOWN,
                output_form: Name::new("opening_probe.out"),
                output: b"done:sc17-served-vis".to_vec(),
                grant: Some(opening_grant),
            }
        );

        // Revoke audience viewer's `powers::READ` while caller's `G_ord`, `G_open`, and
        // `powers::READ` ALL remain in force -> target verb's narrowed view hides `entity_key`, so
        // repeat MUST withhold!
        env.take_back(audience_read);
        let (withheld_audience, _) = expect_done(
            env.tell(&agent, &req),
            "sc17 served vis repeat after audience loses read sight",
        );
        assert!(
            withheld_audience.is_empty(),
            "repeat must re-check served rows through target verb's audience-narrowed view"
        );

        // Restore audience read sight -> repeat answers again; then erase served row -> withheld!
        env.give(Holder::person(audience_viewer.id), &[powers::READ]);
        let (repeat_restored, _) = expect_done(
            env.tell(&agent, &req),
            "sc17 served vis repeat after audience sight restored",
        );
        assert!(!repeat_restored.is_empty());

        match env.owner_call_with_id(
            CallId::of(&[b"erase-sc17-served-vis"]),
            Name::new("memory.erase"),
            frame_with_place(&entity_key, vault_place()),
            None,
            vault_place(),
        ) {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { .. } => env.confirm_one_ordinary_ask(),
            other => panic!("memory.erase expected Done/Held, got {other:?}"),
        }
        let (withheld_erased, _) = expect_done(
            env.tell(&agent, &req),
            "sc17 served vis repeat after served row erased",
        );
        assert!(
            withheld_erased.is_empty(),
            "repeat must withhold once a served row is erased"
        );
    }
}

/// Matrix Item 7: `Deny` then tick, reopen, and retell -> `gate.ask_denied` on original `CallId`
/// forever with zero effect; active `OPENING_REASK_MS` cooldown returns
/// `checkin.opening_asked_too_soon` naming the next-ask moment in its sentence, applies only to
/// `(requester, K, reach)`, reflects updated Setting at authority time (including `0`), and
/// expiry never auto-grants.
fn check_item_7_deny_and_cooldown() {
    let mut env = Env::open(StartKind::Rooted);
    let agent = env.invite("DenyAgentA", PersonKind::Agent);
    let agent_b = env.invite("DenyAgentB", PersonKind::Agent);
    env.give(Holder::person(agent.id), &[VERB_WRITE, VERB_WRITE_SECOND]);
    env.give(Holder::person(agent_b.id), &[VERB_WRITE]);
    env.name_agent_here(agent.id);
    env.name_agent_here(agent_b.id);
    env.never_ask(agent.id);
    env.never_ask(agent_b.id);

    // Create two distinct real non-vault canonical places (rooms in distinct worlds) for `reach`
    // cooldown isolation checks.
    let place_a = Place::whole_world(Id::of(TEST_P, &[b"item7-world-a"]));
    let place_b = Place::whole_world(Id::of(TEST_P, &[b"item7-world-b"]));
    assert_ne!(place_a, vault_place());
    assert_ne!(place_b, vault_place());
    assert_ne!(place_a, place_b);
    let _ = expect_done(
        env.owner_call_with_id(
            CallId::of(&[b"item7-make-room-a"]),
            MAKE_ROOM,
            frame_with_place(&Nothing, place_a),
            None,
            place_a,
        ),
        "make room place_a",
    );
    let _ = expect_done(
        env.owner_call_with_id(
            CallId::of(&[b"item7-make-room-b"]),
            MAKE_ROOM,
            frame_with_place(&Nothing, place_b),
            None,
            place_b,
        ),
        "make room place_b",
    );

    // Set `OPENING_REASK_MS` = 10_000 ms.
    env.set_key(OPENING_REASK_MS, Value::Int(10_000));

    let req = env.request_opening_req(
        "item7-deny-1",
        key_of(&VERB_WRITE),
        "please deny me",
        Some(OpeningTarget {
            verb: VERB_WRITE,
            frame: frame(&"denied-1".to_string()),
        }),
        vault_place(),
    );
    let _ = expect_held(env.tell(&agent, &req), "item7 request_opening");
    let preview = env.open_asks_owner()[0].opening.clone().expect("preview");

    // Owner denies at `t_deny`.
    let _ = expect_done(
        env.owner_answer_opening(&preview, OpeningChoice::Deny, ProofKind::HolderKey),
        "item7 Deny",
    );
    let t_deny = env.clock;
    let rep = env.tick();
    assert!(rep.refused.is_empty(), "{:?}", rep.refused);
    assert!(env.marker("denied-1").is_none());
    assert!(!env.opening_table_contains_bytes(b"please deny me"));

    // Reopen from folder and retell original `CallId` -> `gate.ask_denied` forever, zero effect!
    let mut env = env.reopen();
    let (ref_retell, rec_retell) = expect_refused(env.tell(&agent, &req), "retell after Deny");
    assert!(rec_retell.is_some());
    assert_eq!(ref_retell.word, GATE_ASK_DENIED);
    assert!(env.marker("denied-1").is_none());

    // Active cooldown (< t_deny + 10_000) -> `checkin.opening_asked_too_soon` naming exact next moment!
    let too_soon_req = env.request_opening_req(
        "item7-too-soon",
        key_of(&VERB_WRITE),
        "asking too soon",
        None,
        vault_place(),
    );
    let (ref_soon, _) = expect_refused(env.tell(&agent, &too_soon_req), "too soon reask");
    assert_eq!(ref_soon.word, req_words::OPENING_ASKED_TOO_SOON);
    let expected_moment = format!("Moment({})", t_deny + 10_000);
    assert!(
        ref_soon.why.contains(&expected_moment),
        "Refusal.why must name earliest next-ask moment {expected_moment}, got: {}",
        ref_soon.why
    );

    // Cooldown applies ONLY to `(requester, K, reach)`:
    // - different key `VERB_WRITE_SECOND` for same requester SUCCEEDS;
    // - different requester `agent_b` for same key `VERB_WRITE` SUCCEEDS.
    let diff_key_req = env.request_opening_req(
        "item7-diff-key",
        key_of(&VERB_WRITE_SECOND),
        "different key during cooldown",
        None,
        vault_place(),
    );
    let _ = expect_held(env.tell(&agent, &diff_key_req), "different key allowed");
    let diff_req_req = env.request_opening_req(
        "item7-diff-requester",
        key_of(&VERB_WRITE),
        "different requester during cooldown",
        None,
        vault_place(),
    );
    let _ = expect_held(
        env.tell(&agent_b, &diff_req_req),
        "different requester allowed",
    );

    // - different narrow reach `place_a` for SAME requester and SAME key SUCCEEDS with
    //   `preview.reach == Reach::At(place_a)` (never silently promoted to `Reach::Vault`).
    let reach_a_req = env.request_opening_req(
        "item7-reach-a",
        key_of(&VERB_WRITE),
        "narrow place a during vault cooldown",
        None,
        place_a,
    );
    let _ = expect_held(
        env.tell(&agent, &reach_a_req),
        "narrow place_a allowed during vault cooldown",
    );
    let preview_a = env
        .open_asks_owner()
        .into_iter()
        .find_map(|a| {
            a.opening.filter(|p| {
                p.requester == agent.id && p.key == key_of(&VERB_WRITE) && p.place == place_a
            })
        })
        .expect("narrow place_a ask preview");
    assert_eq!(preview_a.reach, Reach::At(place_a));

    // Denying `place_a` puts `(agent, K, Reach::At(place_a))` on cooldown while a distinct narrow
    // place `place_b` for the SAME requester and SAME key STILL SUCCEEDS!
    let _ = expect_done(
        env.owner_answer_opening(&preview_a, OpeningChoice::Deny, ProofKind::HolderKey),
        "item7 Deny place_a",
    );
    let rep_a = env.tick();
    assert!(rep_a.refused.is_empty(), "{:?}", rep_a.refused);

    let reach_a_too_soon = env.request_opening_req(
        "item7-reach-a-too-soon",
        key_of(&VERB_WRITE),
        "asking place_a too soon",
        None,
        place_a,
    );
    let (ref_a_soon, _) = expect_refused(
        env.tell(&agent, &reach_a_too_soon),
        "narrow place_a cooldown active",
    );
    assert_eq!(ref_a_soon.word, req_words::OPENING_ASKED_TOO_SOON);

    let reach_b_req = env.request_opening_req(
        "item7-reach-b",
        key_of(&VERB_WRITE),
        "narrow place b during place_a cooldown",
        None,
        place_b,
    );
    let _ = expect_held(
        env.tell(&agent, &reach_b_req),
        "narrow place_b allowed during place_a cooldown",
    );
    let preview_b = env
        .open_asks_owner()
        .into_iter()
        .find_map(|a| {
            a.opening.filter(|p| {
                p.requester == agent.id && p.key == key_of(&VERB_WRITE) && p.place == place_b
            })
        })
        .expect("narrow place_b ask preview");
    assert_eq!(preview_b.reach, Reach::At(place_b));
    let _ = expect_done(
        env.owner_answer_opening(&preview_b, OpeningChoice::Deny, ProofKind::HolderKey),
        "close narrow place_b ask before zero-cooldown vault check",
    );
    let rep_b = env.tick();
    assert!(rep_b.refused.is_empty(), "{:?}", rep_b.refused);

    // Updating `OPENING_REASK_MS` to `0` at authority time immediately lifts cooldown!
    env.set_key(OPENING_REASK_MS, Value::Int(0));
    let zero_cd_req = env.request_opening_req(
        "item7-zero-cd",
        key_of(&VERB_WRITE),
        "cooldown lifted by 0",
        None,
        vault_place(),
    );
    let _ = expect_held(env.tell(&agent, &zero_cd_req), "zero cooldown accepted");

    // Deny again with `OPENING_REASK_MS = 5_000`, advance past expiry, tick -> NEVER auto-grants!
    let p2 = env
        .open_asks_owner()
        .into_iter()
        .find(|a| {
            a.opening
                .as_ref()
                .is_some_and(|p| p.requester == agent.id && p.key == key_of(&VERB_WRITE))
        })
        .and_then(|a| a.opening)
        .expect("second ask preview");
    env.set_key(OPENING_REASK_MS, Value::Int(5_000));
    let _ = expect_done(
        env.owner_answer_opening(&p2, OpeningChoice::Deny, ProofKind::HolderKey),
        "second Deny",
    );
    let _ = env.tick();
    env.advance_ms(6_000);
    let rep_exp = env.tick();
    assert!(rep_exp.refused.is_empty(), "{:?}", rep_exp.refused);
    let key_power = setting_key_power(&key_of(&VERB_WRITE)).unwrap();
    assert!(
        !env.gate
            .folded
            .grant
            .standing_of(&Holder::person(agent.id))
            .iter()
            .any(|g| g.powers.contains(&key_power)),
        "cooldown expiry must NEVER auto-grant"
    );
    assert!(env.marker("denied-1").is_none());
    // Original denied `CallId` STILL returns `gate.ask_denied` even after cooldown expiry!
    let (ref_still_denied, _) = expect_refused(
        env.tell(&agent, &req),
        "original denied CallId after expiry",
    );
    assert_eq!(ref_still_denied.word, GATE_ASK_DENIED);
    // Fresh request after cooldown expiry IS accepted!
    let after_exp_req = env.request_opening_req(
        "item7-after-expiry",
        key_of(&VERB_WRITE),
        "fresh request after expiry",
        None,
        vault_place(),
    );
    let _ = expect_held(
        env.tell(&agent, &after_exp_req),
        "fresh request after cooldown expiry",
    );
}

/// Matrix Item 8: silence/let-go, withdrawal/cancellation, Owner loss before resume, changed
/// named/bound row projection before resume, take-back before resume (no fallback to `Once`),
/// erased requester (local `memory.erase` and remote `Gate::receive` scrub of `requester_reason`),
/// and twin closed reads answering identical empty bytes with no implicit prompt.
fn check_item_8_close_paths_erasure_and_twin_reads() {
    // --- 8a. Silence / let-go ---
    {
        let mut env = Env::open(StartKind::Rooted);
        let agent = env.invite("SilenceAgent", PersonKind::Agent);
        env.give(Holder::person(agent.id), &[VERB_WRITE]);
        env.name_agent_here(agent.id);
        env.never_ask(agent.id);
        let reason = "secret-silence-reason-777";
        let req = env.request_opening_req(
            "item8-silence",
            key_of(&VERB_WRITE),
            reason,
            Some(OpeningTarget {
                verb: VERB_WRITE,
                frame: frame(&"silence-1".to_string()),
            }),
            vault_place(),
        );
        let (held, _) = expect_held(env.tell(&agent, &req), "silence request");
        assert!(env.opening_table_contains_bytes(reason.as_bytes()));
        let ask_id = read_held(&env.gate.store.snapshot(), &held)
            .expect("held")
            .0
            .ask;

        // Silence: advancing 30 days + ticks must NEVER auto-approve, go ahead, grant, or execute.
        env.advance_ms(30 * 24 * 60 * 60 * 1_000);
        let _ = env.tick();
        let _ = env.tick();
        let (ask_silent, ask_row_raw) =
            core_checkin::read_ask(&env.gate.store.snapshot(), ask_id).expect("ask");
        assert!(
            ask_silent.state.is_waiting(),
            "silence on opening ask must hold, never go ahead: {:?}",
            ask_silent.state
        );
        assert!(env.marker("silence-1").is_none());

        // Let-go: once a cutoff arrives and `checkin.let_go` closes the ask as `AskState::LetGo`,
        // `gate.opening` scrubs `requester_reason` and tick drops the held act with zero effect.
        let mut with_cutoff = ask_silent;
        with_cutoff.cutoff = Some(Moment(env.clock));
        let t_cut = env.next_time();
        commit_at(
            &mut env.gate,
            CommitPlan {
                header: ActHeader {
                    call: CallId::of(&[b"set-letgo-cutoff"]),
                    verb: Name::new("test.set_cutoff"),
                    actor: Holder::person(env.owner),
                    for_whom: Holder::person(env.owner),
                    origin: Origin::Host,
                    place: vault_place(),
                    under: Vec::new(),
                    proved: None,
                },
                end: ReceiptEnd::Applied,
                word: None,
                batch: Batch::new()
                    .expect(
                        core_checkin::ask_key(ask_id),
                        core_rows::store::Expected::Version(ask_row_raw.version()),
                    )
                    .put(Draft::of(
                        core_checkin::ask_key(ask_id),
                        core_checkin::KIND_ASK,
                        vault_place(),
                        &with_cutoff,
                    )),
                arrived: Vec::new(),
                acts: Vec::new(),
                clear: Vec::new(),
                keep_answer: None,
            },
            t_cut,
        )
        .expect("cutoff commits");
        let _ = expect_done(
            env.owner_call_with_id(
                CallId::of(&[b"letgo-opening-ask"]),
                core_gate::core_body::part_b::checkin::LET_GO,
                frame(&core_gate::core_body::part_b::checkin::AskArgs { ask: ask_id }),
                None,
                vault_place(),
            ),
            "checkin.let_go",
        );
        assert!(
            !env.opening_table_contains_bytes(reason.as_bytes()),
            "let-go immediately scrubs requester_reason from gate.opening"
        );
        let _ = env.tick();
        let (ask_after, _) =
            core_checkin::read_ask(&env.gate.store.snapshot(), ask_id).expect("ask");
        assert_eq!(ask_after.state, AskState::LetGo, "let-go closes as LetGo");
        assert!(read_held(&env.gate.store.snapshot(), &held).is_none());
        assert!(env.marker("silence-1").is_none());
    }

    // --- 8b. Withdrawal / cancellation ---
    {
        let mut env = Env::open(StartKind::Rooted);
        let agent = env.invite("WithdrawAgent", PersonKind::Agent);
        env.give(Holder::person(agent.id), &[VERB_WRITE]);
        env.name_agent_here(agent.id);
        env.never_ask(agent.id);
        let reason = "secret-withdraw-reason-666";
        let req = env.request_opening_req(
            "item8-withdraw",
            key_of(&VERB_WRITE),
            reason,
            Some(OpeningTarget {
                verb: VERB_WRITE,
                frame: frame(&"withdraw-1".to_string()),
            }),
            vault_place(),
        );
        let (held, _) = expect_held(env.tell(&agent, &req), "withdraw request");
        assert!(env.opening_table_contains_bytes(reason.as_bytes()));
        let ask_id = read_held(&env.gate.store.snapshot(), &held)
            .expect("held")
            .0
            .ask;

        let _ = expect_done(
            env.owner_call_with_id(
                CallId::of(&[b"withdraw-ask"]),
                WITHDRAW,
                frame(&WithdrawArgs {
                    ask: ask_id,
                    why: WithdrawReason::RunCancelled,
                }),
                None,
                vault_place(),
            ),
            "checkin.withdraw",
        );
        let _ = env.tick();
        let (ask_after, _) =
            core_checkin::read_ask(&env.gate.store.snapshot(), ask_id).expect("ask");
        assert_eq!(ask_after.state, AskState::Withdrawn);
        assert!(read_held(&env.gate.store.snapshot(), &held).is_none());
        assert!(env.marker("withdraw-1").is_none());
        assert!(
            !env.opening_table_contains_bytes(reason.as_bytes()),
            "withdrawal scrubs requester_reason from gate.opening"
        );
    }

    // --- 8c. Owner loss before resume (ApproveOnce & ApproveAlways) ---
    {
        let mut env = Env::open(StartKind::Rooted);
        let owner2_pre = env.invite("BobDemote", PersonKind::Human);
        let owner2_grant = env.make_owner(owner2_pre.id);
        let (_, owner2_key) = env.enrol_owner_device_in_gate_keystore(&owner2_pre);
        let agent = env.invite("OwnerLossAgent", PersonKind::Agent);
        env.give(Holder::person(agent.id), &[VERB_WRITE]);
        env.name_agent_here(agent.id);
        env.never_ask(agent.id);

        let req = env.request_opening_req(
            "item8-owner-loss",
            key_of(&VERB_WRITE),
            "owner will be demoted",
            Some(OpeningTarget {
                verb: VERB_WRITE,
                frame: frame(&"owner-loss-1".to_string()),
            }),
            vault_place(),
        );
        let (held, _) = expect_held(env.tell(&agent, &req), "owner loss request");
        let (raw_asks, _) = expect_done(
            env.tell_with_gate_key(
                owner2_key,
                &CallReq {
                    call: CallId::of(&[b"owner2-asks-loss"]),
                    verb: OPEN_ASKS,
                    input: frame(&()),
                    presented: Presented::OneMachine,
                    for_whom: None,
                    place: vault_place(),
                },
                Some(owner2_key),
            ),
            "owner2 open_asks",
        );
        let o2_asks: Vec<OpenAskSeen> = postcard::from_bytes(&raw_asks).expect("asks");
        let o2_preview = o2_asks[0].opening.as_ref().expect("preview");
        let o2_once = o2_preview
            .choices
            .iter()
            .find(|c| c.choice == OpeningChoice::ApproveOnce && c.proof == ProofKind::HolderKey)
            .expect("ApproveOnce");
        let (ask_row, _) =
            core_checkin::read_ask(&env.gate.store.snapshot(), o2_preview.ask).expect("ask");
        let _ = expect_done(
            env.tell_with_gate_key(
                owner2_key,
                &CallReq {
                    call: o2_once.call_id,
                    verb: ANSWER,
                    input: frame(&AnswerArgs {
                        ask: o2_preview.ask,
                        reply: Reply::ApproveOnce,
                        proof: ProofKind::HolderKey,
                        effect: ask_row.act.effect,
                    }),
                    presented: Presented::OneMachine,
                    for_whom: None,
                    place: vault_place(),
                },
                Some(owner2_key),
            ),
            "owner2 approves once",
        );

        // BEFORE resume/tick, Owner1 demotes Owner2!
        env.take_back(owner2_grant);
        let t_res = env.next_time();
        let (ref_loss, _) = expect_refused(
            resume_held(&mut env.gate, held, t_res),
            "resume after approving Owner lost standing",
        );
        assert_eq!(ref_loss.word, GATE_OWNER_ACCESS_CHANGED);
        assert!(env.marker("owner-loss-1").is_none());
        assert!(read_held(&env.gate.store.snapshot(), &held).is_none());
    }

    // --- 8d. Changed named / bound row projection before resume ---
    {
        let mut env = Env::open(StartKind::Rooted);
        let agent = env.invite("BoundRowAgent", PersonKind::Agent);
        env.give(Holder::person(agent.id), &[VERB_WRITE, powers::READ]);
        env.name_agent_here(agent.id);
        env.never_ask(agent.id);

        // Create a real bound row that the agent can read.
        let _ = expect_done(
            env.owner_call_with_id(
                CallId::of(&[b"seed-bound-row-v1"]),
                VERB_WRITE,
                frame(&"bound-seed".to_string()),
                None,
                vault_place(),
            ),
            "seed bound row v1",
        );
        let bound_key = marker_key("bound-seed");

        let req = env.request_opening_req(
            "item8-bound-row",
            key_of(&VERB_WRITE),
            "bound to row v1",
            Some(OpeningTarget {
                verb: VERB_WRITE,
                frame: frame_with_binds(&"bound-exec".to_string(), vec![bound_key.clone()]),
            }),
            vault_place(),
        );
        let (held, _) = expect_held(env.tell(&agent, &req), "bound row request");
        let preview = env.open_asks_owner()[0].opening.clone().expect("preview");
        let _ = expect_done(
            env.owner_answer_opening(&preview, OpeningChoice::ApproveOnce, ProofKind::HolderKey),
            "bound row ApproveOnce",
        );

        // BEFORE resume/tick, mutate the bound row so its version changes!
        let _ = expect_done(
            env.owner_call_with_id(
                CallId::of(&[b"seed-bound-row-v2"]),
                VERB_WRITE,
                frame(&"bound-seed".to_string()),
                None,
                vault_place(),
            ),
            "mutate bound row to v2",
        );

        let t_res = env.next_time();
        let (ref_changed, _) = expect_refused(
            resume_held(&mut env.gate, held, t_res),
            "resume after bound row changed",
        );
        assert_eq!(ref_changed.word, GATE_ENVELOPE_CHANGED);
        assert!(env.marker("bound-exec").is_none());
        assert!(read_held(&env.gate.store.snapshot(), &held).is_none());
    }

    // --- 8e. Take-back before resume (MUST NOT fall back to Once!) ---
    {
        let mut env = Env::open(StartKind::Rooted);
        let agent = env.invite("TakeBackResumeAgent", PersonKind::Agent);
        env.give(Holder::person(agent.id), &[VERB_WRITE]);
        env.name_agent_here(agent.id);
        env.never_ask(agent.id);

        let req = env.request_opening_req(
            "item8-tb-before-resume",
            key_of(&VERB_WRITE),
            "will be taken back before resume",
            Some(OpeningTarget {
                verb: VERB_WRITE,
                frame: frame(&"tb-resume-1".to_string()),
            }),
            vault_place(),
        );
        let (held, _) = expect_held(env.tell(&agent, &req), "tb before resume request");
        let preview = env.open_asks_owner()[0].opening.clone().expect("preview");
        let _ = expect_done(
            env.owner_answer_opening(&preview, OpeningChoice::ApproveAlways, ProofKind::HolderKey),
            "ApproveAlways before take-back",
        );
        let key_power = setting_key_power(&key_of(&VERB_WRITE)).unwrap();
        let opening_grant = env
            .gate
            .folded
            .grant
            .standing_of(&Holder::person(agent.id))
            .into_iter()
            .find(|g| g.powers.contains(&key_power))
            .expect("opening grant")
            .id;

        // Take back the Grant BEFORE resume/tick!
        env.take_back(opening_grant);
        let t_res = env.next_time();
        let (ref_tb, _) = expect_refused(
            resume_held(&mut env.gate, held, t_res),
            "take-back before resume must refuse, never fall back to Once",
        );
        assert_eq!(ref_tb.word, GATE_OWNER_ACCESS_CHANGED);
        assert!(env.marker("tb-resume-1").is_none());
        assert!(read_held(&env.gate.store.snapshot(), &held).is_none());
    }

    // --- 8f. Erased requester: local `memory.erase` AND remote `Gate::receive` scrub ---
    {
        let mut env = Env::open(StartKind::Rooted);
        let local_agent = env.invite("EraseLocal", PersonKind::Agent);
        let remote_agent = env.invite("EraseRemote", PersonKind::Agent);

        // Local erase scrub of `requester_reason` in `gate.opening`:
        let local_reason = "erase-local-secret-reason-999";
        let req_local = env.request_opening_req(
            "item8-erase-local",
            key_of(&VERB_WRITE),
            local_reason,
            None,
            vault_place(),
        );
        let _ = expect_held(env.tell(&local_agent, &req_local), "local erase request");
        assert!(env.opening_table_contains_bytes(local_reason.as_bytes()));
        let local_entity = RowKey::by_id(TABLE_ENTITY, local_agent.id.0);
        match env.owner_call_with_id(
            CallId::of(&[b"erase-local-agent"]),
            Name::new("memory.erase"),
            frame_with_place(&local_entity, vault_place()),
            None,
            vault_place(),
        ) {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { .. } => env.confirm_one_ordinary_ask(),
            other => panic!("memory.erase expected Done/Held, got {other:?}"),
        }
        assert!(
            !env.opening_table_contains_bytes(local_reason.as_bytes()),
            "local memory.erase must scrub requester_reason from gate.opening"
        );

        // Remote `Gate::receive` with `Unit::EraseMark` scrub of `requester_reason` in `gate.opening`:
        let peer_id = env.pair_second_machine();
        let remote_reason = "erase-remote-secret-reason-888";
        let req_remote = env.request_opening_req(
            "item8-erase-remote",
            key_of(&VERB_WRITE),
            remote_reason,
            None,
            vault_place(),
        );
        let _ = expect_held(env.tell(&remote_agent, &req_remote), "remote erase request");
        assert!(env.opening_table_contains_bytes(remote_reason.as_bytes()));

        let remote_entity = RowKey::by_id(TABLE_ENTITY, remote_agent.id.0);
        let t_rx = env.next_time();
        let mark = Mark::Erased {
            at: t_rx.recording,
            case: remote_entity.clone(),
            stage: PresenceState::ErasedCompleteOnMachine,
            detail: None,
            kind: Some(core_people::person::KIND_PERSON),
        };
        let mark_key = mark_key_of(&remote_entity);
        let mark_row = Row::new(
            core_memory::shapes::KIND_ERASE_MARK,
            vault_place(),
            Stamp {
                who: env.owner.0,
                when: t_rx.recording,
                basis: Id::of(TEST_P, &[b"remote-erase-basis"]),
                machine: peer_id.0,
            },
            postcard::to_allocvec(&mark).expect("mark encodes"),
        );
        let unit = Unit::EraseMark(MarkUnit::new(mark_key, mark_row));
        let unit_bytes = core_replica::encode(&unit);
        let rx_report = env.gate.receive(peer_id, vec![unit_bytes], t_rx);
        assert!(
            rx_report.refused.is_empty() && rx_report.taken >= 1,
            "remote EraseMark receive: {rx_report:?}"
        );
        assert!(
            !env.opening_table_contains_bytes(remote_reason.as_bytes()),
            "remote Gate::receive EraseMark must scrub requester_reason from gate.opening"
        );
    }

    // --- 8g. Twin closed reads answering identical empty bytes with no implicit prompt ---
    {
        let mut twin_a = Env::open(StartKind::Rooted);
        let mut twin_b = Env::open(StartKind::Rooted);
        let agent_a = twin_a.invite("TwinAgent", PersonKind::Agent);
        let agent_b = twin_b.invite("TwinAgent", PersonKind::Agent);
        twin_a.give(Holder::person(agent_a.id), &[VERB_READ]);
        twin_b.give(Holder::person(agent_b.id), &[VERB_READ]);

        // Populate sensitive owner-only data ONLY in `twin_b`.
        let _ = expect_done(
            twin_b.owner_call_with_id(
                CallId::of(&[b"twin-b-secret-1"]),
                VERB_WRITE,
                frame(&"secret-1".to_string()),
                None,
                vault_place(),
            ),
            "twin_b secret write 1",
        );
        let _ = expect_done(
            twin_b.owner_call_with_id(
                CallId::of(&[b"twin-b-secret-2"]),
                VERB_WRITE,
                frame(&"secret-2".to_string()),
                None,
                vault_place(),
            ),
            "twin_b secret write 2",
        );

        let (out_a, _) = expect_done(
            twin_a.tell(
                &agent_a,
                &CallReq {
                    call: CallId::of(&[b"twin-read"]),
                    verb: VERB_READ,
                    input: frame(&"q".to_string()),
                    presented: Presented::OneMachine,
                    for_whom: None,
                    place: vault_place(),
                },
            ),
            "twin_a closed read",
        );
        let (out_b, _) = expect_done(
            twin_b.tell(
                &agent_b,
                &CallReq {
                    call: CallId::of(&[b"twin-read"]),
                    verb: VERB_READ,
                    input: frame(&"q".to_string()),
                    presented: Presented::OneMachine,
                    for_whom: None,
                    place: vault_place(),
                },
            ),
            "twin_b closed read",
        );
        assert!(out_a.is_empty() && out_b.is_empty());
        assert_eq!(
            out_a, out_b,
            "twin closed reads answer identical empty bytes"
        );
        assert!(twin_a.open_asks_owner().is_empty());
        assert!(twin_b.open_asks_owner().is_empty());
        assert!(
            twin_a
                .gate
                .store
                .snapshot()
                .scan(&TABLE_OPENING, &[])
                .is_empty()
        );
        assert!(
            twin_b
                .gate
                .store
                .snapshot()
                .scan(&TABLE_OPENING, &[])
                .is_empty()
        );
    }
}

#[test]
fn opening_request_and_hold() {
    check_core_declaration_and_forms();
    check_item_1_list_verbs_and_standing();
    check_item_2_refused_write_to_request_and_single_hold();
    check_item_3_key_only_and_already_open();
    check_item_4_invalid_answer_controls();
    check_item_5_approve_once_single_machine();
    check_item_6_approve_always_and_take_back();
    check_item_7_deny_and_cooldown();
    check_item_8_close_paths_erasure_and_twin_reads();
}
