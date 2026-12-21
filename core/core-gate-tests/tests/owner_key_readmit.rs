//! End-to-end Gate tests for Objective 20 row `owner-key-readmit`:
//! `people.let_back_in` gated through `CoreFacts::owner_access()` and independent fold validation
//! of `people.person_let_back_in` via `signer_owner_access` (and only this People kind), with
//! real risky Setting `people.owner_open.let_back_in` (default `false`), separate direct Owner
//! Grants, follow-on role `grant.give` rules, Agent callers, Owner kit path, replay/reopen from
//! disk, and one-machine mode.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_checkin::classes::{MEMBER_ADD, REVERSIBLE_WORK, WIDEN_OTHERS_GRANT};
use core_checkin::{
    Author, Mode, ModeRow, ProofKind, Reply, Subject, TABLE_ASK, WORK_NOTICE, Whom, mode_row_id,
};
use core_decls::grant::{
    EndChoice, GrantId, GrantKind, Holder, OwnerAccess, Reach, owner_open_key,
    owner_open_setting_basis, pack_holder, powers, roles,
};
use core_decls::people::Invited;
use core_decls::setting::{CompareRule, PlaceKind, SetBy, SlotValue, Value, ValueType};
use core_gate::call::{HandedValue, closed_write, invitee::accept_on_own_proof, opening_key};
use core_gate::commit::read_receipt;
use core_gate::core_body::part_b::checkin::{
    ANSWER, AnswerArgs, ModeChange, OPEN_ASKS, OpenAskSeen, WRITE_MODE_ROW,
};
use core_gate::core_body::part_b::grant::{GIVE, MAKE_OWNER, TAKE_BACK};
use core_gate::core_body::part_b::machine::NAME_AGENT;
use core_gate::core_body::part_b::people::{
    INVITE, InviteArgs, LET_BACK_IN, LetBackInArgs, PUT_OUT, PutOutArgs, READ, READ_OWN,
    RecoveryRootArgs, SET_RECOVERY_ROOT, WhoIsIn,
};
use core_gate::core_body::part_b::words::{
    ACTOR_NOT_A_PERSON, INPUT_UNREADABLE, OWNER_ROLE_OWN_VERB,
};
use core_gate::kinds::{TABLE_HELD, TABLE_RUN_CUT_PENDING};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::tick::TickBudget;
use core_gate::words::OPENING_REQUIRED;
use core_gate::{CallAnswer, CallId, CallReq, CoreFacts, Gate, Ports, Receipt, ReceiptEnd, Times};
use core_gate_read::types::OwnerAccessHandle;
use core_grant::fold::{Give, TakeBack};
use core_grant::judge::{is_owner, is_owner_grant, setting_key_power};
use core_grant::rows::TABLE_GRANT;
use core_grant::words::{GIVER_LACKS_POWER, MISSING_POWER};
use core_grant::{EndCause, GrantState};
use core_line::TABLE_HOLD;
use core_machine::MachineId;
use core_machine::acts::AgentNamed;
use core_pack_api::words::INPUT_FRAME;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, InnerCall, Pin, PlaceFrom, Undo, VerbDecl, Version,
};
use core_people::acts::{
    KIND_KEY_REMOVED, KIND_PERSON_LET_BACK_IN, KIND_PERSON_PUT_OUT, KeyClass, KeyRemoval,
    LetBackIn, PURPOSE_KEY_POSSESSION, PURPOSE_KIT_SECOND, PutOut, PutOutHow, kit_add_second,
    kit_message, possession_message,
};
use core_people::invitation::TABLE_INVITATION;
use core_people::person::read_person;
use core_people::words::{ALREADY_ON_ROSTER, NOT_AN_OWNER_KEY, PERSON_UNKNOWN};
use core_people::{PersonId, PersonKind, Presented, Standing};
use core_replica::{Unit, encode};
use core_rows::memory::TABLE_ENTITY;
use core_rows::scope::{Moment, Place, ScopeValue};
use core_rows::store::{Row, RowKey, View};
use core_secret::{KeyHandle, Keystore, PublicKey};
use core_setting::{ReadAt, SettingPlace, value_in_force};
use core_vault::{ActBody, ActId, SignedAct, Verdict, log};
use serde::Serialize;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use tempfile::TempDir;

const PACK: Name = Name::new("readmit_probe");
const VERB_NESTED_READMIT: Name = Name::new("readmit_probe.nested_let_back_in");
const TEST_P: Purpose = Purpose::new("test.owner_key_readmit");

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn probe_decl() -> Declaration {
    let eff = Name::new("readmit_probe.readmit");
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: eff.clone(),
        guarded: false,
    }];
    d.verbs = vec![VerbDecl::write(
        VERB_NESTED_READMIT,
        Name::new("readmit_probe.args"),
        Name::new("readmit_probe.nothing"),
        MEMBER_ADD,
        Undo::ByVerb { verb: PUT_OUT },
        &[eff],
    )];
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
        if *name == VERB_NESTED_READMIT {
            return match core.call_verb(&LET_BACK_IN, input) {
                InnerCall::Done(output) => Ok(Answer {
                    output,
                    ..Answer::default()
                }),
                InnerCall::Refused(r) => Err(r),
                other => panic!("unexpected nested reply: {other:?}"),
            };
        }
        Err(Refusal::new(
            Name::new("readmit_probe.unknown"),
            "unknown probe verb",
        ))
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
            first_person: "Nora".into(),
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

    fn allow_classes_for_everyone(&mut self) {
        for class in [MEMBER_ADD, REVERSIBLE_WORK, WIDEN_OTHERS_GRANT] {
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

    fn put_out(&mut self, person: PersonId) {
        let args = PutOutArgs {
            person,
            how: PutOutHow::Remove,
        };
        match self.owner_call(PUT_OUT, &args, vault_place()) {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { held, .. } => self.confirm_held(held),
            other => panic!("unexpected put_out: {other:?}"),
        }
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

fn assert_person_out(env: &Env, person: PersonId) {
    assert!(
        !env.gate.folded.people.is_in(&person),
        "expected person out"
    );
    if let Some(row) = read_person(&env.gate.store.snapshot(), &person) {
        assert_eq!(row.standing, Standing::Out);
    }
    assert!(
        env.gate
            .folded
            .grant
            .standing_of(&Holder::person(person))
            .is_empty(),
        "departed person must hold no standing Grant"
    );
}

fn assert_person_in_with_role(
    env: &Env,
    person: PersonId,
    expected_role: &Name,
    expected_kind: GrantKind,
    prior_ended: Option<GrantId>,
) {
    assert!(env.gate.folded.people.is_in(&person), "expected person in");
    let row = read_person(&env.gate.store.snapshot(), &person).expect("person row");
    assert_eq!(row.standing, Standing::In);
    let standing = env.gate.folded.grant.standing_of(&Holder::person(person));
    assert_eq!(
        standing.len(),
        1,
        "readmitted person must hold exactly one standing Grant"
    );
    assert_eq!(standing[0].role.as_ref(), Some(expected_role));
    assert!(standing[0].powers.is_empty());
    assert_eq!(standing[0].reach, Reach::Vault);
    assert_eq!(standing[0].kind, expected_kind);
    if let Some(old) = prior_ended {
        let (_, state) = env
            .gate
            .folded
            .grant
            .grant(&old)
            .expect("prior grant recorded");
        assert_eq!(state, GrantState::Ended);
        let ended = env
            .gate
            .folded
            .grant
            .end_of(&old)
            .expect("prior grant end recorded");
        assert_eq!(ended.cause, EndCause::HolderWentOut);
    }
}

fn assert_readmit_receipt_and_acts(
    env: &Env,
    receipt: &Receipt,
    expected_actor: PersonId,
    expected_signer: Option<PublicKey>,
    expected_under: Vec<Id>,
) -> Vec<ActId> {
    assert_eq!(receipt.end, ReceiptEnd::Applied);
    assert_eq!(receipt.actor, Holder::person(expected_actor));
    assert_eq!(receipt.for_whom, Holder::person(expected_actor));
    assert_eq!(receipt.verb, LET_BACK_IN);
    assert_eq!(receipt.under, expected_under);
    let snap = env.gate.store.snapshot();
    let stored = read_receipt(&snap, &receipt.id).expect("stored receipt");
    assert_eq!(&stored, receipt);
    if !env.rooted {
        return Vec::new();
    }
    assert_eq!(
        receipt.acts.len(),
        2,
        "rooted let_back_in must commit exactly two signed acts"
    );
    let mut kinds: BTreeSet<Name> = BTreeSet::new();
    for id in &receipt.acts {
        let act = log::act(&snap, id).expect("act in log");
        if let Some(pub_key) = expected_signer {
            assert_eq!(act.body.signer, pub_key, "act signed by caller own key");
        }
        assert_eq!(log::verdict(&snap, id), Some(Verdict::Counted));
        kinds.insert(act.body.kind);
    }
    assert_eq!(
        kinds,
        BTreeSet::from([KIND_PERSON_LET_BACK_IN, core_grant::act_kinds::GIVE])
    );
    receipt.acts.clone()
}

fn assert_closed_not_owner(ans: CallAnswer) {
    match ans {
        CallAnswer::Refused { refusal, .. } => {
            assert_eq!(
                refusal.word,
                core_people::words::NOT_AN_OWNER_KEY,
                "expected people.not_an_owner_key, got {refusal:?}"
            );
        }
        other => panic!("expected closed NOT_AN_OWNER_KEY refusal, got {other:?}"),
    }
}

const EXPECTED_OPENING_WHY: &str =
    "An Owner opening is required for people.owner_open.let_back_in.";

fn assert_closed_opening_required(ans: CallAnswer) -> (Refusal, Receipt) {
    let key = owner_open_key(LET_BACK_IN.as_str()).expect("owner_open key for people.let_back_in");
    match ans {
        CallAnswer::Refused { refusal, receipt } => {
            assert_eq!(
                refusal.word, OPENING_REQUIRED,
                "expected gate.opening_required, got {refusal:?}"
            );
            assert_eq!(refusal.why, EXPECTED_OPENING_WHY);
            assert_eq!(opening_key(&refusal, &LET_BACK_IN), Some(key));
            let receipt = receipt.expect("refused receipt recorded");
            assert_eq!(receipt.end, ReceiptEnd::Refused);
            assert_eq!(receipt.word, Some(OPENING_REQUIRED));
            assert!(receipt.acts.is_empty());
            (refusal, receipt)
        }
        other => panic!("expected closed gate.opening_required refusal, got {other:?}"),
    }
}

fn check_decl_and_key(env: &Env, key: &Name) {
    let decl = env
        .gate
        .tables
        .keys
        .get(key)
        .expect("owner_open key declared");
    assert_eq!(decl.value_type, ValueType::Bool);
    assert_eq!(decl.default, Value::Bool(false));
    assert_eq!(decl.strictest, Value::Bool(false));
    assert_eq!(decl.rule, CompareRule::FalseIsStricter);
    assert_eq!(decl.set_by, SetBy::Risky);
    assert_eq!(decl.places, vec![PlaceKind::Vault]);
    assert_eq!(env.read_key_in_force(key), Value::Bool(false));
    let verb = env
        .gate
        .tables
        .verbs
        .get(&LET_BACK_IN)
        .expect("people.let_back_in declared");
    assert_eq!(verb.decl.power, MAKE_OWNER);
}

fn check_nested_and_sibling_isolation(
    env: &mut Env,
    milo: &Device,
    oren: &Device,
    target: PersonId,
    open_power: &Name,
) {
    // 7a. Sibling key separation: Grant + Setting=true for sibling key never opens let_back_in.
    let sibling_key = owner_open_key("vault.receipts").expect("sibling key");
    let sibling_power = setting_key_power(&sibling_key).expect("sibling power");
    let sib_grant = env.give(
        Holder::person(milo.id),
        None,
        &[sibling_power],
        GrantKind::Ordinary,
    );
    env.owner_set_key(sibling_key.clone(), Value::Bool(true));
    assert_closed_opening_required(env.device_call(
        milo,
        LET_BACK_IN,
        &LetBackInArgs {
            person: target,
            role: roles::MEMBER,
        },
        vault_place(),
        None,
    ));
    assert_person_out(env, target);
    env.owner_set_key(sibling_key, Value::Bool(false));
    env.take_back(sib_grant);

    // 7b. Nested pack call isolation & for_whom isolation while K = false.
    env.give(
        pack_holder(&PACK),
        Some(roles::ADMIN),
        &[MAKE_OWNER, powers::ASSIGN_ROLE],
        GrantKind::Ordinary,
    );
    let milo_nested_verb = env.give(
        Holder::person(milo.id),
        None,
        &[VERB_NESTED_READMIT],
        GrantKind::Ordinary,
    );
    let milo_open_nested = env.give(
        Holder::person(milo.id),
        None,
        &[open_power.clone()],
        GrantKind::Ordinary,
    );
    let nested_args = LetBackInArgs {
        person: target,
        role: roles::MEMBER,
    };
    assert_closed_not_owner(env.owner_call(VERB_NESTED_READMIT, &nested_args, vault_place()));
    assert_person_out(env, target);
    assert_closed_not_owner(env.device_call(
        milo,
        VERB_NESTED_READMIT,
        &nested_args,
        vault_place(),
        None,
    ));
    assert_person_out(env, target);

    // Acting for another holder (`for_whom != actor`) never carries direct opening.
    let for_other = env.device_call(
        milo,
        LET_BACK_IN,
        &nested_args,
        vault_place(),
        Some(Holder::person(oren.id)),
    );
    assert!(
        matches!(for_other, CallAnswer::Refused { .. }),
        "{for_other:?}"
    );
    assert_person_out(env, target);

    env.take_back(milo_open_nested);
    env.take_back(milo_nested_verb);
}

fn check_follow_on_give_and_bounds(
    env: &mut Env,
    target: PersonId,
    open_power: &Name,
) -> Vec<ActId> {
    let sable = env.invite_person("Sable", PersonKind::Human);
    let _sable_no_assign = env.give(
        Holder::person(sable.id),
        Some(roles::MEMBER),
        &[MAKE_OWNER],
        GrantKind::Ordinary,
    );
    let _sable_open = env.give(
        Holder::person(sable.id),
        None,
        &[open_power.clone()],
        GrantKind::Ordinary,
    );

    // Lacks `grant.assign_role`: follow-on give fails and readmission rolls back atomically.
    let no_assign = env.device_call(
        &sable,
        LET_BACK_IN,
        &LetBackInArgs {
            person: target,
            role: roles::MEMBER,
        },
        vault_place(),
        None,
    );
    assert!(
        matches!(no_assign, CallAnswer::Refused { .. }),
        "{no_assign:?}"
    );
    assert_person_out(env, target);

    // With `assign_role` + MEMBER powers (still lacking ADMIN powers):
    // ADMIN and OWNER roles are refused; person stays out.
    env.give(
        Holder::person(sable.id),
        None,
        &[powers::ASSIGN_ROLE],
        GrantKind::Ordinary,
    );
    for too_wide in [roles::ADMIN, roles::OWNER] {
        let refused = env.device_call(
            &sable,
            LET_BACK_IN,
            &LetBackInArgs {
                person: target,
                role: too_wide,
            },
            vault_place(),
            None,
        );
        assert!(matches!(refused, CallAnswer::Refused { .. }), "{refused:?}");
        assert_person_out(env, target);
    }

    // Bounded (`OrdinaryEnding`) covering Grant caps the readmitted person's role Grant.
    let veda = env.invite_person("Veda", PersonKind::Human);
    let bound_at = Moment(env.clock + 50_000);
    let veda_ord = env.give(
        Holder::person(veda.id),
        Some(roles::MEMBER),
        &[MAKE_OWNER, powers::ASSIGN_ROLE],
        GrantKind::OrdinaryEnding {
            end: EndChoice::At(bound_at),
        },
    );
    let expired_open = env.give(
        Holder::person(veda.id),
        None,
        &[open_power.clone()],
        GrantKind::OrdinaryEnding {
            end: EndChoice::At(Moment(env.clock + 150)),
        },
    );
    let _ = env.next_time();
    assert_closed_opening_required(env.device_call(
        &veda,
        LET_BACK_IN,
        &LetBackInArgs {
            person: target,
            role: roles::MEMBER,
        },
        vault_place(),
        None,
    ));
    assert_person_out(env, target);
    env.take_back(expired_open);

    let veda_open = env.give(
        Holder::person(veda.id),
        None,
        &[open_power.clone()],
        GrantKind::Ordinary,
    );
    let CallAnswer::Done { output, receipt } = env.device_call(
        &veda,
        LET_BACK_IN,
        &LetBackInArgs {
            person: target,
            role: roles::MEMBER,
        },
        vault_place(),
        None,
    ) else {
        panic!("bounded readmit should succeed");
    };
    assert!(output.is_empty());
    let acts = assert_readmit_receipt_and_acts(
        env,
        &receipt,
        veda.id,
        Some(veda.pub_key()),
        vec![veda_ord.0, veda_open.0],
    );
    assert_person_in_with_role(
        env,
        target,
        &roles::MEMBER,
        GrantKind::OrdinaryEnding {
            end: EndChoice::At(bound_at),
        },
        None,
    );

    for bad_target in [target, PersonId::of(&[b"stranger-never-here"])] {
        let r = env.device_call(
            &veda,
            LET_BACK_IN,
            &LetBackInArgs {
                person: bad_target,
                role: roles::MEMBER,
            },
            vault_place(),
            None,
        );
        assert!(matches!(r, CallAnswer::Refused { .. }), "{r:?}");
    }
    acts
}

fn check_agent_caller(env: &mut Env, target: PersonId, open_power: &Name) -> Vec<ActId> {
    let relay = env.invite_person("Relay", PersonKind::Agent);
    let relay_ord = env.give(
        Holder::person(relay.id),
        Some(roles::MEMBER),
        &[MAKE_OWNER, powers::ASSIGN_ROLE],
        GrantKind::Ordinary,
    );
    assert_closed_opening_required(env.device_call(
        &relay,
        LET_BACK_IN,
        &LetBackInArgs {
            person: target,
            role: roles::MEMBER,
        },
        vault_place(),
        None,
    ));
    assert_person_out(env, target);

    let relay_open = env.give(
        Holder::person(relay.id),
        None,
        &[open_power.clone()],
        GrantKind::Ordinary,
    );
    let CallAnswer::Done { output, receipt } = env.device_call(
        &relay,
        LET_BACK_IN,
        &LetBackInArgs {
            person: target,
            role: roles::MEMBER,
        },
        vault_place(),
        None,
    ) else {
        panic!("eligible Agent with Named opening Grant should succeed");
    };
    assert!(output.is_empty());
    let acts = assert_readmit_receipt_and_acts(
        env,
        &receipt,
        relay.id,
        Some(relay.pub_key()),
        vec![relay_ord.0, relay_open.0],
    );
    assert_person_in_with_role(env, target, &roles::MEMBER, GrantKind::Ordinary, None);
    env.take_back(relay_open);
    acts
}

fn check_kit_and_fold_receive(
    env: &mut Env,
    milo: &Device,
    tessa: &Device,
    key: &Name,
    open_power: &Name,
) {
    // 1. Owner printed kit path stays open for KIND_PERSON_LET_BACK_IN while K = false.
    let mut kit_keys = Keystore::in_memory();
    let root_h = kit_keys.generate();
    let anchor_h = kit_keys.generate();
    let root_pub = kit_keys.public(&root_h).expect("root pub");
    let anchor_pub = kit_keys.public(&anchor_h).expect("anchor pub");
    let vault = env.gate.folded.vault.vault().expect("vault id");
    let poss_msg = possession_message(Some(vault), env.owner_id, root_pub, KeyClass::RecoveryRoot);
    let poss = kit_keys
        .sign(&root_h, PURPOSE_KEY_POSSESSION, &poss_msg)
        .expect("possession sig");
    let set_root = RecoveryRootArgs {
        person: env.owner_id,
        root: root_pub,
        anchor: anchor_pub,
        possession: Some(poss),
    };
    match env.owner_call(SET_RECOVERY_ROOT, &set_root, vault_place()) {
        CallAnswer::Done { .. } => {}
        CallAnswer::Held { held, .. } => env.confirm_held(held),
        other => panic!("unexpected set_recovery_root: {other:?}"),
    }

    env.put_out(tessa.id);
    assert_person_out(env, tessa.id);

    let payload = postcard::to_allocvec(&LetBackIn { person: tessa.id }).expect("encodes");
    let mut parents = log::heads(&env.gate.store.snapshot());
    parents.sort();
    let t = env.next_time();
    let mut body = ActBody {
        vault: Some(vault),
        kind: KIND_PERSON_LET_BACK_IN,
        payload,
        signer: root_pub,
        seq: 1,
        parents,
        at: t.authority,
        actor: None,
    };
    let second = kit_keys
        .sign(
            &anchor_h,
            PURPOSE_KIT_SECOND,
            &kit_message(&body, &body.payload),
        )
        .expect("kit second");
    kit_add_second(&mut body, &second);
    let kit_act = SignedAct::sign(body, &kit_keys, &root_h).expect("kit act");
    assert_eq!(
        env.receive_act(kit_act),
        Verdict::Counted,
        "Owner kit path must remain Counted"
    );
    assert!(env.gate.folded.people.is_in(&tessa.id));

    // 2. Direct receive of KIND_PERSON_LET_BACK_IN by Milo:
    //    - Closed -> CountsForNothing(people.not_an_owner_key)
    env.put_out(tessa.id);
    let closed_act = env.sign_raw(
        &milo.keys,
        &milo.key,
        KIND_PERSON_LET_BACK_IN,
        postcard::to_allocvec(&LetBackIn { person: tessa.id }).expect("encodes"),
        None,
    );
    assert_eq!(
        env.receive_act(closed_act),
        Verdict::CountsForNothing(core_people::words::NOT_AN_OWNER_KEY)
    );
    assert_person_out(env, tessa.id);

    //    - Actor-bearing frame even with Named Grant AND K = true -> CountsForNothing
    let milo_open = env.give(
        Holder::person(milo.id),
        None,
        &[open_power.clone()],
        GrantKind::Ordinary,
    );
    env.owner_set_key(key.clone(), Value::Bool(true));
    let actor_bearing = env.sign_raw(
        &milo.keys,
        &milo.key,
        KIND_PERSON_LET_BACK_IN,
        postcard::to_allocvec(&LetBackIn { person: tessa.id }).expect("encodes"),
        Some(milo.id.0),
    );
    assert_eq!(
        env.receive_act(actor_bearing),
        Verdict::CountsForNothing(core_people::words::NOT_AN_OWNER_KEY),
        "actor-bearing frame must stay rejected in fold"
    );
    assert_person_out(env, tessa.id);

    // 3. Only this People kind: Milo with REMOVE + Named Grant + K = true still cannot put out an
    //    Owner or remove an Owner's key.
    let owner2 = env.invite_person("Lina", PersonKind::Human);
    env.make_owner(owner2.id);
    assert!(is_owner(
        owner2.id,
        &env.gate.folded.grant,
        &env.gate.folded.people
    ));
    let owner2_grant = env
        .gate
        .folded
        .grant
        .standing_of(&Holder::person(owner2.id))
        .into_iter()
        .find(|g| is_owner_grant(g))
        .expect("owner2 grant")
        .id;
    let milo_remove = env.give(
        Holder::person(milo.id),
        None,
        &[powers::REMOVE],
        GrantKind::Ordinary,
    );
    let put_out_owner = env.sign_raw(
        &milo.keys,
        &milo.key,
        KIND_PERSON_PUT_OUT,
        postcard::to_allocvec(&PutOut {
            person: owner2.id,
            how: PutOutHow::Remove,
        })
        .expect("encodes"),
        None,
    );
    assert_eq!(
        env.receive_act(put_out_owner),
        Verdict::CountsForNothing(core_people::words::NOT_AN_OWNER_KEY),
        "let_back_in opening must never open put_out of an Owner"
    );
    assert!(env.gate.folded.people.is_in(&owner2.id));

    let rm_owner_key = env.sign_raw(
        &milo.keys,
        &milo.key,
        KIND_KEY_REMOVED,
        postcard::to_allocvec(&KeyRemoval {
            person: owner2.id,
            key: owner2.pub_key(),
        })
        .expect("encodes"),
        None,
    );
    assert_eq!(
        env.receive_act(rm_owner_key),
        Verdict::CountsForNothing(core_people::words::NOT_AN_OWNER_KEY),
        "let_back_in opening must never open removing an Owner key"
    );
    assert_eq!(
        env.gate.folded.people.person_of_key(&owner2.pub_key()),
        Some(owner2.id)
    );

    // 4. Former Owner's old owner-grade key still refused once demoted and closed.
    env.take_back(owner2_grant);
    assert!(!is_owner(
        owner2.id,
        &env.gate.folded.grant,
        &env.gate.folded.people
    ));
    env.owner_set_key(key.clone(), Value::Bool(false));
    env.take_back(milo_open);
    env.take_back(milo_remove);

    let former_act = env.sign_raw(
        &owner2.keys,
        &owner2.key,
        KIND_PERSON_LET_BACK_IN,
        postcard::to_allocvec(&LetBackIn { person: tessa.id }).expect("encodes"),
        None,
    );
    assert_eq!(
        env.receive_act(former_act),
        Verdict::CountsForNothing(core_people::words::NOT_AN_OWNER_KEY),
        "former Owner key must not readmit when closed"
    );
    assert_person_out(env, tessa.id);
}

fn check_one_machine_mode(key: &Name, open_power: &Name) {
    let mut env = Env::open_with(Start::NoRootYet);
    let milo = env.invite_person("MiloLocal", PersonKind::Human);
    let tessa = env.invite_person("TessaLocal", PersonKind::Human);
    let kira = env.invite_person("KiraLocal", PersonKind::Human);
    let bram = env.invite_person("BramLocal", PersonKind::Human);

    env.put_out(tessa.id);
    assert_person_out(&env, tessa.id);
    let (out, rec) = env.owner_done(
        LET_BACK_IN,
        &LetBackInArgs {
            person: tessa.id,
            role: roles::MEMBER,
        },
        vault_place(),
    );
    assert!(out.is_empty());
    assert_readmit_receipt_and_acts(&env, &rec, env.owner_id, None, vec![env.owner_grant.0]);
    assert_person_in_with_role(&env, tessa.id, &roles::MEMBER, GrantKind::Ordinary, None);

    let milo_ord = env.give(
        Holder::person(milo.id),
        Some(roles::ADMIN),
        &[MAKE_OWNER, powers::ASSIGN_ROLE],
        GrantKind::Ordinary,
    );
    env.put_out(kira.id);
    assert_closed_opening_required(env.device_call(
        &milo,
        LET_BACK_IN,
        &LetBackInArgs {
            person: kira.id,
            role: roles::MEMBER,
        },
        vault_place(),
        None,
    ));
    assert_person_out(&env, kira.id);

    let milo_open = env.give(
        Holder::person(milo.id),
        None,
        &[open_power.clone()],
        GrantKind::Ordinary,
    );
    let CallAnswer::Done { output, receipt } = env.device_call(
        &milo,
        LET_BACK_IN,
        &LetBackInArgs {
            person: kira.id,
            role: roles::MEMBER,
        },
        vault_place(),
        None,
    ) else {
        panic!("one-machine Named readmit should succeed");
    };
    assert!(output.is_empty());
    assert_readmit_receipt_and_acts(&env, &receipt, milo.id, None, vec![milo_ord.0, milo_open.0]);
    assert_person_in_with_role(&env, kira.id, &roles::MEMBER, GrantKind::Ordinary, None);
    env.take_back(milo_open);

    env.put_out(bram.id);
    env.owner_set_key(key.clone(), Value::Bool(true));
    let CallAnswer::Done { output, receipt } = env.device_call(
        &milo,
        LET_BACK_IN,
        &LetBackInArgs {
            person: bram.id,
            role: roles::GUEST,
        },
        vault_place(),
        None,
    ) else {
        panic!("one-machine SettingOpen readmit should succeed");
    };
    assert!(output.is_empty());
    assert_readmit_receipt_and_acts(
        &env,
        &receipt,
        milo.id,
        None,
        vec![milo_ord.0, owner_open_setting_basis(key)],
    );
    assert_person_in_with_role(&env, bram.id, &roles::GUEST, GrantKind::Ordinary, None);
}

#[test]
fn owner_key_readmit() {
    let key = owner_open_key(LET_BACK_IN.as_str()).expect("owner_open key for people.let_back_in");
    assert_eq!(key, Name::new("people.owner_open.let_back_in"));
    let open_power = setting_key_power(&key).expect("setting key power");

    let mut env = Env::open_with(Start::OwnersKey);
    check_decl_and_key(&env, &key);

    let milo = env.invite_person("Milo", PersonKind::Human);
    let tessa = env.invite_person("Tessa", PersonKind::Human);
    let kira = env.invite_person("Kira", PersonKind::Human);
    let oren = env.invite_person("Oren", PersonKind::Human);
    let bram = env.invite_person("Bram", PersonKind::Human);
    let mut counted_acts: Vec<ActId> = Vec::new();

    // 1. Owner direct -> original result, identity, no named Grant slot.
    let tessa_old_grant = env.give(
        Holder::person(tessa.id),
        Some(roles::MEMBER),
        &[],
        GrantKind::Ordinary,
    );
    env.put_out(tessa.id);
    assert_person_out(&env, tessa.id);
    let (owner_out, owner_rec) = env.owner_done(
        LET_BACK_IN,
        &LetBackInArgs {
            person: tessa.id,
            role: roles::MEMBER,
        },
        vault_place(),
    );
    assert!(owner_out.is_empty());
    counted_acts.extend(assert_readmit_receipt_and_acts(
        &env,
        &owner_rec,
        env.owner_id,
        None,
        vec![env.owner_grant.0],
    ));
    assert_person_in_with_role(
        &env,
        tessa.id,
        &roles::MEMBER,
        GrantKind::Ordinary,
        Some(tessa_old_grant),
    );
    let CallAnswer::Done {
        output: who_raw, ..
    } = env.device_call(&tessa, READ_OWN, &(), vault_place(), None)
    else {
        panic!("readmitted person own key must work again");
    };
    let own_id: PersonId = postcard::from_bytes(&who_raw).expect("own person id");
    assert_eq!(own_id, tessa.id);

    // 2. Eligible non-Owner with ordinary verb power explicitly from Owner, no K -> closed.
    let milo_ord = env.give(
        Holder::person(milo.id),
        Some(roles::ADMIN),
        &[MAKE_OWNER, powers::ASSIGN_ROLE],
        GrantKind::Ordinary,
    );
    let kira_old_grant = env.give(
        Holder::person(kira.id),
        Some(roles::MEMBER),
        &[],
        GrantKind::Ordinary,
    );
    env.put_out(kira.id);
    assert_person_out(&env, kira.id);
    assert_closed_opening_required(env.device_call(
        &milo,
        LET_BACK_IN,
        &LetBackInArgs {
            person: kira.id,
            role: roles::MEMBER,
        },
        vault_place(),
        None,
    ));
    assert_person_out(&env, kira.id);

    // 3. Same actor with separate direct Owner Grant naming setting.key.<K> -> succeeds.
    let milo_open = env.give(
        Holder::person(milo.id),
        None,
        &[open_power.clone()],
        GrantKind::Ordinary,
    );
    let CallAnswer::Done {
        output: named_out,
        receipt: named_rec,
    } = env.device_call(
        &milo,
        LET_BACK_IN,
        &LetBackInArgs {
            person: kira.id,
            role: roles::MEMBER,
        },
        vault_place(),
        None,
    )
    else {
        panic!("Named Grant readmit should succeed");
    };
    assert!(named_out.is_empty());
    counted_acts.extend(assert_readmit_receipt_and_acts(
        &env,
        &named_rec,
        milo.id,
        Some(milo.pub_key()),
        vec![milo_ord.0, milo_open.0],
    ));
    assert_person_in_with_role(
        &env,
        kira.id,
        &roles::MEMBER,
        GrantKind::Ordinary,
        Some(kira_old_grant),
    );
    assert!(
        !is_owner(milo.id, &env.gate.folded.grant, &env.gate.folded.people),
        "opening Grant must not make actor an Owner"
    );
    let (read_raw, _) = env.owner_done(READ, &(), vault_place());
    let who_in: WhoIsIn = postcard::from_bytes(&read_raw).expect("who_is_in");
    assert!(who_in.people.iter().any(|(p, _)| *p == kira.id));

    // 4. Distinct non-Owner attempting to grant setting.key.<K> -> closed.
    let oren_give = env.give(
        Holder::person(oren.id),
        None,
        &[powers::GIVE],
        GrantKind::Ordinary,
    );
    let oren_try = env.device_call(
        &oren,
        GIVE,
        &Give {
            holder: Holder::person(bram.id),
            role: None,
            powers: BTreeSet::from([open_power.clone()]),
            reach: Reach::Vault,
            kind: GrantKind::Ordinary,
            line_maxima: BTreeMap::new(),
            widens: None,
        },
        vault_place(),
        None,
    );
    assert!(
        matches!(oren_try, CallAnswer::Refused { .. }),
        "{oren_try:?}"
    );
    let oren_open = env.give(
        Holder::person(oren.id),
        None,
        &[open_power.clone()],
        GrantKind::Ordinary,
    );
    let _ = env.device_call(
        &oren,
        GIVE,
        &Give {
            holder: Holder::person(bram.id),
            role: None,
            powers: BTreeSet::from([open_power.clone()]),
            reach: Reach::Vault,
            kind: GrantKind::Ordinary,
            line_maxima: BTreeMap::new(),
            widens: None,
        },
        vault_place(),
        None,
    );
    let bram_ord = env.give(
        Holder::person(bram.id),
        Some(roles::MEMBER),
        &[MAKE_OWNER, powers::ASSIGN_ROLE],
        GrantKind::Ordinary,
    );
    env.put_out(tessa.id);
    assert_closed_opening_required(env.device_call(
        &bram,
        LET_BACK_IN,
        &LetBackInArgs {
            person: tessa.id,
            role: roles::MEMBER,
        },
        vault_place(),
        None,
    ));
    assert_person_out(&env, tessa.id);
    env.take_back(oren_open);
    env.take_back(oren_give);
    env.take_back(bram_ord);

    // 5. Owner takes back the opening Grant once -> fresh call closes while ordinary power stands,
    //    and stored receipt of the earlier call stays unchanged.
    env.take_back(milo_open);
    assert_eq!(
        read_receipt(&env.gate.store.snapshot(), &named_rec.id).as_ref(),
        Some(&named_rec),
        "stored receipt stays unchanged after take-back"
    );
    assert_eq!(
        env.gate.folded.grant.grant(&milo_ord).map(|(_, s)| s),
        Some(GrantState::Standing)
    );
    assert_closed_opening_required(env.device_call(
        &milo,
        LET_BACK_IN,
        &LetBackInArgs {
            person: tessa.id,
            role: roles::MEMBER,
        },
        vault_place(),
        None,
    ));
    assert_person_out(&env, tessa.id);

    // 6. Setting K = true (Change One) -> succeeds with Setting opening basis; K = false closes.
    env.owner_set_key(key.clone(), Value::Bool(true));
    assert_eq!(env.read_key_in_force(&key), Value::Bool(true));
    let CallAnswer::Done {
        output: setting_out,
        receipt: setting_rec,
    } = env.device_call(
        &milo,
        LET_BACK_IN,
        &LetBackInArgs {
            person: tessa.id,
            role: roles::MEMBER,
        },
        vault_place(),
        None,
    )
    else {
        panic!("SettingOpen readmit should succeed when K = true");
    };
    assert!(setting_out.is_empty());
    counted_acts.extend(assert_readmit_receipt_and_acts(
        &env,
        &setting_rec,
        milo.id,
        Some(milo.pub_key()),
        vec![milo_ord.0, owner_open_setting_basis(&key)],
    ));
    assert_person_in_with_role(&env, tessa.id, &roles::MEMBER, GrantKind::Ordinary, None);

    env.owner_set_key(key.clone(), Value::Bool(false));
    assert_eq!(env.read_key_in_force(&key), Value::Bool(false));
    env.put_out(bram.id);
    assert_closed_opening_required(env.device_call(
        &milo,
        LET_BACK_IN,
        &LetBackInArgs {
            person: bram.id,
            role: roles::MEMBER,
        },
        vault_place(),
        None,
    ));
    assert_person_out(&env, bram.id);

    // 7. Sibling separation, nested pack isolation, follow-on give bounds, Agent caller, Kit &
    //    direct fold/receive validation, reopen from disk, and one-machine mode.
    check_nested_and_sibling_isolation(&mut env, &milo, &oren, bram.id, &open_power);
    counted_acts.extend(check_follow_on_give_and_bounds(
        &mut env,
        bram.id,
        &open_power,
    ));

    let agent_target = env.invite_person("Dario", PersonKind::Human);
    env.put_out(agent_target.id);
    counted_acts.extend(check_agent_caller(&mut env, agent_target.id, &open_power));

    check_kit_and_fold_receive(&mut env, &milo, &tessa, &key, &open_power);

    // Reopen from disk after take-backs and K = false: every committed readmission stays Counted.
    let env = env.reopen();
    let snap = env.gate.store.snapshot();
    for id in &counted_acts {
        assert_eq!(
            log::verdict(&snap, id),
            Some(Verdict::Counted),
            "committed readmission act {id:?} must stay Counted on reopen"
        );
    }
    assert!(env.gate.folded.people.is_in(&kira.id));
    assert!(env.gate.folded.people.is_in(&bram.id));
    assert!(env.gate.folded.people.is_in(&agent_target.id));
    assert_eq!(
        read_receipt(&snap, &named_rec.id).as_ref(),
        Some(&named_rec)
    );
    assert_eq!(
        read_receipt(&snap, &setting_rec.id).as_ref(),
        Some(&setting_rec)
    );

    check_one_machine_mode(&key, &open_power);
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct WaitSnapshot {
    asks: usize,
    held: usize,
    run_cut_pending: usize,
    line_holds: usize,
    notices: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct DomainSnapshot {
    entities: Vec<(Vec<u8>, Row)>,
    grants: Vec<(Vec<u8>, Row)>,
    invitations: Vec<(Vec<u8>, Row)>,
    people_in: BTreeSet<PersonId>,
    heads: Vec<ActId>,
}

fn wait_snapshot(env: &Env) -> WaitSnapshot {
    let snap = env.gate.store.snapshot();
    WaitSnapshot {
        asks: snap.scan(&TABLE_ASK, b"").len(),
        held: snap.scan(&TABLE_HELD, b"").len(),
        run_cut_pending: snap.scan(&TABLE_RUN_CUT_PENDING, b"").len(),
        line_holds: snap.scan(&TABLE_HOLD, b"").len(),
        notices: snap.markers(&WORK_NOTICE).len(),
    }
}

fn domain_snapshot(env: &Env) -> DomainSnapshot {
    let snap = env.gate.store.snapshot();
    let mut heads = log::heads(&snap);
    heads.sort();
    DomainSnapshot {
        entities: snap.scan(&TABLE_ENTITY, b""),
        grants: snap.scan(&TABLE_GRANT, b""),
        invitations: snap.scan(&TABLE_INVITATION, b""),
        people_in: env.gate.folded.people.everyone_in().into_iter().collect(),
        heads,
    }
}

fn assert_zero_wait_delta(before: &WaitSnapshot, after: &WaitSnapshot, ctx: &str) {
    assert_eq!(after.asks, before.asks, "{ctx}: zero AskRow");
    assert_eq!(after.held, before.held, "{ctx}: zero HeldAct");
    assert_eq!(
        after.run_cut_pending, before.run_cut_pending,
        "{ctx}: zero run_cut_pending"
    );
    assert_eq!(after.line_holds, before.line_holds, "{ctx}: zero line.hold");
    assert_eq!(after.notices, before.notices, "{ctx}: zero checkin.notice");
}

fn assert_zero_domain_delta(before: &DomainSnapshot, after: &DomainSnapshot, ctx: &str) {
    assert_eq!(
        after.entities, before.entities,
        "{ctx}: zero entity mutation"
    );
    assert_eq!(after.grants, before.grants, "{ctx}: zero grant mutation");
    assert_eq!(
        after.invitations, before.invitations,
        "{ctx}: zero invite mutation"
    );
    assert_eq!(
        after.people_in, before.people_in,
        "{ctx}: zero roster mutation"
    );
    assert_eq!(after.heads, before.heads, "{ctx}: zero authority log acts");
}

impl Env {
    fn set_member_add_mode(&mut self, whom: Whom, mode: Mode) {
        let about = Subject::Class(MEMBER_ADD);
        let author = Author::PolicyHolder(self.owner_id);
        let row = ModeRow {
            id: mode_row_id(&about, &Reach::Vault, &whom, &author),
            about,
            at: Reach::Vault,
            whom,
            mode,
            author,
        };
        self.owner_done(WRITE_MODE_ROW, &ModeChange::Put(row), vault_place());
    }

    fn open_asks(&mut self) -> Vec<OpenAskSeen> {
        let (raw, _) = self.owner_done(OPEN_ASKS, &(), vault_place());
        postcard::from_bytes(&raw).expect("open asks decode")
    }

    fn deny_all_open_asks(&mut self) {
        let asks = self.open_asks();
        assert!(!asks.is_empty(), "expected an open ask to deny");
        for open in asks {
            let ans = AnswerArgs {
                ask: open.ask,
                reply: Reply::Deny,
                proof: ProofKind::HolderKey,
                effect: open.effect,
            };
            self.owner_done(ANSWER, &ans, open.place.unwrap_or_else(vault_place));
        }
        let _ = self.tick();
    }

    fn device_first_call_raw(
        &mut self,
        who: &Device,
        verb: Name,
        input: Vec<u8>,
        place: Place,
        for_whom: Option<Holder>,
    ) -> CallAnswer {
        let t = self.next_time();
        let call = CallId::of(&[
            b"first-call",
            who.id.0.as_bytes(),
            verb.as_str().as_bytes(),
            &t.recording.0.to_le_bytes(),
        ]);
        let req = CallReq {
            call,
            verb,
            input,
            presented: who.present(&self.gate, call, t),
            for_whom,
            place,
        };
        self.gate.call(req, t)
    }

    fn device_first_call<A: Serialize>(
        &mut self,
        who: &Device,
        verb: Name,
        args: &A,
        place: Place,
        for_whom: Option<Holder>,
    ) -> CallAnswer {
        let bytes = postcard::to_allocvec(args).expect("encodes");
        let input = self.encoded_input(&verb, bytes, place);
        self.device_first_call_raw(who, verb, input, place, for_whom)
    }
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

fn assert_refused_word_not_opening(ans: CallAnswer, expected: Name, verb: &Name, ctx: &str) {
    let CallAnswer::Refused { refusal, receipt } = ans else {
        panic!("{ctx}: expected Refused({expected}), got {ans:?}");
    };
    assert_eq!(refusal.word, expected, "{ctx}: got {refusal:?}");
    assert_ne!(
        refusal.word, OPENING_REQUIRED,
        "{ctx}: must never become gate.opening_required"
    );
    assert_eq!(opening_key(&refusal, verb), None, "{ctx}: no opening key");
    if let Some(rec) = receipt {
        assert_eq!(rec.end, ReceiptEnd::Refused, "{ctx}");
        assert_eq!(rec.word, Some(expected), "{ctx}");
        assert!(rec.acts.is_empty(), "{ctx}");
    }
}

fn check_closed_signal_targets(
    env: &mut Env,
    caller: &Device,
    removed: PersonId,
    absent: PersonId,
    ctx: &str,
) {
    let open_slot = owner_open_key(LET_BACK_IN.as_str()).expect("owner_open slot for let_back_in");
    let mut results = Vec::new();
    for (tag, target) in [("removed", removed), ("absent", absent)] {
        let label = format!("{ctx} ({tag})");
        let waits_before = wait_snapshot(env);
        let domain_before = domain_snapshot(env);
        let ans = env.device_first_call(
            caller,
            LET_BACK_IN,
            &LetBackInArgs {
                person: target,
                role: roles::MEMBER,
            },
            vault_place(),
            None,
        );
        let (refusal, receipt) = assert_closed_opening_required(ans);
        assert_eq!(receipt.verb, LET_BACK_IN, "{label}");
        assert_eq!(receipt.actor, Holder::person(caller.id), "{label}");
        assert_eq!(
            opening_key(&refusal, &LET_BACK_IN),
            Some(open_slot.clone()),
            "{label}"
        );
        assert_eq!(
            read_receipt(&env.gate.store.snapshot(), &receipt.id).as_ref(),
            Some(&receipt),
            "{label}: stored refused receipt"
        );
        assert_zero_wait_delta(&waits_before, &wait_snapshot(env), &label);
        assert_zero_domain_delta(&domain_before, &domain_snapshot(env), &label);
        assert!(env.open_asks().is_empty(), "{label}: no open asks");
        assert_person_out(env, removed);
        results.push((refusal, receipt));
    }
    assert_eq!(
        results[0].0, results[1].0,
        "{ctx}: removed vs absent target must yield identical public refusal"
    );
    assert_eq!(
        results[0].1.end, results[1].1.end,
        "{ctx}: identical receipt end"
    );
    assert_eq!(
        results[0].1.word, results[1].1.word,
        "{ctx}: identical receipt word"
    );
}

fn check_no_gate_bench(
    env: &Env,
    caller: PersonId,
    other: PersonId,
    removed: PersonId,
    absent: PersonId,
    present: PersonId,
    no_assign_caller: PersonId,
    member_only_caller: PersonId,
) {
    let verbs = core_gate::core_body::all();
    let verb = verbs
        .iter()
        .find(|v| v.decl.name == LET_BACK_IN)
        .expect("people.let_back_in core verb");
    let snap = env.gate.store.snapshot();
    let no_blobs = |_key: &RowKey| Vec::new();
    let no_children = |_key: &RowKey, _field: &str| Vec::new();
    let encode_args = |person: PersonId, role: Name| {
        ActInput {
            args: postcard::to_allocvec(&LetBackInArgs { person, role }).expect("encodes"),
            ..ActInput::default()
        }
        .encode()
    };
    let mut bench_settings = BTreeMap::new();
    bench_settings.insert(
        core_grant::KEY_ROLE_TABLE,
        env.read_key_in_force(&core_grant::KEY_ROLE_TABLE),
    );
    let make_cx = |actor: Holder, for_whom: Holder, tag: &[u8]| ActContext {
        actor,
        for_whom,
        place: vault_place(),
        settings: bench_settings.clone(),
        at: Moment(env.clock + 50),
        act: Id::of(TEST_P, &[b"bench", tag]),
        scope: ScopeValue::nothing(actor.id, Moment(env.clock + 50)),
    };

    // Default closure OwnerAccessHandle (no Gate): returns old family word and arms nothing.
    for (tag, target) in [("removed", removed), ("absent", absent)] {
        let cx = make_cx(
            Holder::person(caller),
            Holder::person(caller),
            tag.as_bytes(),
        );
        let input = encode_args(target, roles::MEMBER);
        let closed_fn = || OwnerAccess::Closed;
        let facts = CoreFacts {
            folded: &env.gate.folded,
            tables: &env.gate.tables,
            machine: env.gate.machine,
            copy: env.gate.copy,
            times: at(env.clock + 50),
            signer: None,
            large_bytes_of: &no_blobs,
            called_by: None,
            parent_fields: &[],
            children_in_vault: &no_children,
            owner_access_of: &closed_fn,
        };
        let err = (verb.run)(&cx, &snap, &input, &facts)
            .expect_err("no-Gate closed let_back_in must refuse");
        assert_eq!(err.word, NOT_AN_OWNER_KEY);
        assert_eq!(err.why, "a person is let back in only by an Owner");
        assert_eq!(opening_key(&err, &LET_BACK_IN), None);
        assert_eq!(
            closed_write(&verb.decl, OwnerAccess::Closed, &err),
            None,
            "default OwnerAccessHandle::deny_opening must arm nothing"
        );
    }

    let run_spy =
        |cx: &ActContext, input: &[u8], called_by: Option<&Name>, decision: OwnerAccess| {
            let spy = SpyOwnerAccess::new(decision);
            let facts = CoreFacts {
                folded: &env.gate.folded,
                tables: &env.gate.tables,
                machine: env.gate.machine,
                copy: env.gate.copy,
                times: at(env.clock + 50),
                signer: None,
                large_bytes_of: &no_blobs,
                called_by,
                parent_fields: &[],
                children_in_vault: &no_children,
                owner_access_of: &spy,
            };
            let res = (verb.run)(cx, &snap, input, &facts);
            (
                res,
                spy.checks.get(),
                spy.denials.get(),
                spy.last_denied.into_inner(),
            )
        };

    // Direct-self Closed: check == 1, deny_opening == 1, returns NOT_AN_OWNER_KEY verbatim.
    for (tag, target) in [("spy-removed", removed), ("spy-absent", absent)] {
        let cx = make_cx(
            Holder::person(caller),
            Holder::person(caller),
            tag.as_bytes(),
        );
        let input = encode_args(target, roles::MEMBER);
        let (res, checks, denials, last) = run_spy(&cx, &input, None, OwnerAccess::Closed);
        let err = res.expect_err("closed spy call refuses");
        assert_eq!(err.word, NOT_AN_OWNER_KEY);
        assert_eq!(err.why, "a person is let back in only by an Owner");
        assert_eq!((checks, denials), (1, 1));
        assert_eq!(last, Some(err));
    }

    // Bad args fail BEFORE owner_access() and never signal deny_opening.
    let caller_cx = make_cx(Holder::person(caller), Holder::person(caller), b"bad-args");
    let bad_input = ActInput {
        args: vec![0xff, 0xfe, 0xfd],
        ..ActInput::default()
    }
    .encode();
    let (res, checks, denials, _) = run_spy(&caller_cx, &bad_input, None, OwnerAccess::Closed);
    assert_eq!(res.unwrap_err().word, INPUT_UNREADABLE);
    assert_eq!((checks, denials), (0, 0));

    // Non-person actors fail at person_of(cx) BEFORE owner_access() and never signal deny_opening.
    let valid_input = encode_args(removed, roles::MEMBER);
    for actor in [Holder::machine(env.gate.machine), pack_holder(&PACK)] {
        let cx = make_cx(actor, actor, b"non-person");
        let (res, checks, denials, _) = run_spy(&cx, &valid_input, None, OwnerAccess::Closed);
        assert_eq!(res.unwrap_err().word, ACTOR_NOT_A_PERSON);
        assert_eq!((checks, denials), (0, 0));
    }

    // Nested pack call & acting-for-another under Closed keep NOT_AN_OWNER_KEY with 0 denials.
    let (res, _, denials, _) = run_spy(&caller_cx, &valid_input, Some(&PACK), OwnerAccess::Closed);
    assert_eq!(res.unwrap_err().word, NOT_AN_OWNER_KEY);
    assert_eq!(denials, 0);

    let for_other_cx = make_cx(Holder::person(caller), Holder::person(other), b"for-other");
    let (res, _, denials, _) = run_spy(&for_other_cx, &valid_input, None, OwnerAccess::Closed);
    assert_eq!(res.unwrap_err().word, NOT_AN_OWNER_KEY);
    assert_eq!(denials, 0);

    // Open branch errors keep their own refusal words and NEVER signal deny_opening.
    let owner_role_input = encode_args(removed, roles::OWNER);
    let (res, checks, denials, _) = run_spy(
        &caller_cx,
        &owner_role_input,
        None,
        OwnerAccess::SettingOpen,
    );
    assert_eq!(res.unwrap_err().word, OWNER_ROLE_OWN_VERB);
    assert_eq!((checks, denials), (1, 0));

    let absent_input = encode_args(absent, roles::MEMBER);
    let (res, checks, denials, _) =
        run_spy(&caller_cx, &absent_input, None, OwnerAccess::SettingOpen);
    assert_eq!(res.unwrap_err().word, PERSON_UNKNOWN);
    assert_eq!((checks, denials), (1, 0));

    let present_input = encode_args(present, roles::MEMBER);
    let (res, checks, denials, _) =
        run_spy(&caller_cx, &present_input, None, OwnerAccess::SettingOpen);
    assert_eq!(res.unwrap_err().word, ALREADY_ON_ROSTER);
    assert_eq!((checks, denials), (1, 0));

    if !env.rooted {
        let no_assign_cx = make_cx(
            Holder::person(no_assign_caller),
            Holder::person(no_assign_caller),
            b"no-assign",
        );
        let (res, checks, denials, _) =
            run_spy(&no_assign_cx, &valid_input, None, OwnerAccess::SettingOpen);
        assert_eq!(res.unwrap_err().word, GIVER_LACKS_POWER);
        assert_eq!((checks, denials), (1, 0));

        let member_cx = make_cx(
            Holder::person(member_only_caller),
            Holder::person(member_only_caller),
            b"member-only",
        );
        let admin_input = encode_args(removed, roles::ADMIN);
        let (res, checks, denials, _) =
            run_spy(&member_cx, &admin_input, None, OwnerAccess::SettingOpen);
        assert_eq!(res.unwrap_err().word, GIVER_LACKS_POWER);
        assert_eq!((checks, denials), (1, 0));
    }
}

#[test]
fn opening_signal_readmit() {
    let open_slot = owner_open_key(LET_BACK_IN.as_str()).expect("owner_open slot for let_back_in");
    assert_eq!(open_slot, Name::new("people.owner_open.let_back_in"));
    let open_power = setting_key_power(&open_slot).expect("setting power");
    let absent = PersonId::of(&[b"opening-signal-readmit-absent"]);

    // =========================================================================
    // A. Rooted vault (`Start::OwnersKey`)
    // =========================================================================
    let mut env = Env::open_with(Start::OwnersKey);
    let milo = env.invite_person("Milo", PersonKind::Human);
    let tessa = env.invite_person("Tessa", PersonKind::Human);
    let oren = env.invite_person("Oren", PersonKind::Human);
    let no_pow = env.invite_person("Jude", PersonKind::Human);
    let no_assign = env.invite_person("Cora", PersonKind::Human);
    let member_only = env.invite_person("Lark", PersonKind::Human);

    env.give(
        Holder::person(milo.id),
        Some(roles::ADMIN),
        &[MAKE_OWNER, powers::ASSIGN_ROLE, VERB_NESTED_READMIT],
        GrantKind::Ordinary,
    );
    env.give(
        Holder::person(oren.id),
        Some(roles::MEMBER),
        &[MAKE_OWNER, powers::ASSIGN_ROLE],
        GrantKind::Ordinary,
    );
    env.give(
        Holder::person(no_pow.id),
        Some(roles::MEMBER),
        &[powers::READ],
        GrantKind::Ordinary,
    );
    env.give(
        Holder::person(no_assign.id),
        Some(roles::MEMBER),
        &[MAKE_OWNER],
        GrantKind::Ordinary,
    );
    env.give(
        Holder::person(member_only.id),
        Some(roles::MEMBER),
        &[MAKE_OWNER, powers::ASSIGN_ROLE],
        GrantKind::Ordinary,
    );
    env.give(
        pack_holder(&PACK),
        Some(roles::ADMIN),
        &[MAKE_OWNER, powers::ASSIGN_ROLE],
        GrantKind::Ordinary,
    );
    env.put_out(tessa.id);
    assert_person_out(&env, tessa.id);

    // 1a. Closed eligible caller under AlwaysAsk: FIRST answer is Refused(gate.opening_required),
    //     NEVER Held, zero AskRow / HeldAct / checkin.notice, zero domain mutation, identical for
    //     removed vs absent target.
    env.set_member_add_mode(Whom::Everyone, Mode::AlwaysAsk);
    check_closed_signal_targets(&mut env, &milo, tessa.id, absent, "rooted always ask");

    // 1b. Closed eligible caller under Go (NeverAsk): identical public answer & zero mutation.
    env.set_member_add_mode(Whom::Everyone, Mode::NeverAsk);
    check_closed_signal_targets(&mut env, &milo, tessa.id, absent, "rooted go");

    // 2a. Independent refusal controls while K is closed.
    for (mode_name, mode) in [("AlwaysAsk", Mode::AlwaysAsk), ("Go", Mode::NeverAsk)] {
        env.set_member_add_mode(Whom::Everyone, mode);

        // Malformed ActInput frame keeps pack.input_frame.
        let waits_before = wait_snapshot(&env);
        let domain_before = domain_snapshot(&env);
        let bad_frame = env.device_first_call_raw(
            &milo,
            LET_BACK_IN,
            vec![0xff, 0x00, 0xfe, 0x01],
            vault_place(),
            None,
        );
        assert_refused_word_not_opening(
            bad_frame,
            INPUT_FRAME,
            &LET_BACK_IN,
            &format!("malformed-frame/{mode_name}"),
        );
        assert_zero_wait_delta(&waits_before, &wait_snapshot(&env), mode_name);
        assert_zero_domain_delta(&domain_before, &domain_snapshot(&env), mode_name);

        // Missing ordinary power keeps grant.missing_power.
        let waits_before = wait_snapshot(&env);
        let domain_before = domain_snapshot(&env);
        let missing = env.device_first_call(
            &no_pow,
            LET_BACK_IN,
            &LetBackInArgs {
                person: tessa.id,
                role: roles::MEMBER,
            },
            vault_place(),
            None,
        );
        assert_refused_word_not_opening(
            missing,
            MISSING_POWER,
            &LET_BACK_IN,
            &format!("missing-power/{mode_name}"),
        );
        assert_zero_wait_delta(&waits_before, &wait_snapshot(&env), mode_name);
        assert_zero_domain_delta(&domain_before, &domain_snapshot(&env), mode_name);
    }

    // Unreadable verb args inside a valid ActInput frame keep gate.verb_input_unreadable.
    env.set_member_add_mode(Whom::Everyone, Mode::NeverAsk);
    let waits_before = wait_snapshot(&env);
    let domain_before = domain_snapshot(&env);
    let bad_args = env.device_first_call_raw(
        &milo,
        LET_BACK_IN,
        ActInput {
            args: vec![0xff, 0xfe, 0xfd],
            ..ActInput::default()
        }
        .encode(),
        vault_place(),
        None,
    );
    assert_refused_word_not_opening(bad_args, INPUT_UNREADABLE, &LET_BACK_IN, "bad-verb-args");
    assert_zero_wait_delta(&waits_before, &wait_snapshot(&env), "bad-verb-args");
    assert_zero_domain_delta(&domain_before, &domain_snapshot(&env), "bad-verb-args");

    // Nested pack call and acting-for-another while K is closed keep NOT_AN_OWNER_KEY.
    let nested_args = LetBackInArgs {
        person: tessa.id,
        role: roles::MEMBER,
    };
    assert_refused_word_not_opening(
        env.owner_call(VERB_NESTED_READMIT, &nested_args, vault_place()),
        NOT_AN_OWNER_KEY,
        &VERB_NESTED_READMIT,
        "nested-owner-closed",
    );
    assert_refused_word_not_opening(
        env.device_first_call(
            &milo,
            VERB_NESTED_READMIT,
            &nested_args,
            vault_place(),
            None,
        ),
        NOT_AN_OWNER_KEY,
        &VERB_NESTED_READMIT,
        "nested-milo-closed",
    );
    assert_refused_word_not_opening(
        env.device_first_call(
            &milo,
            LET_BACK_IN,
            &nested_args,
            vault_place(),
            Some(Holder::person(oren.id)),
        ),
        NOT_AN_OWNER_KEY,
        &LET_BACK_IN,
        "for-other-closed",
    );
    assert_person_out(&env, tessa.id);

    // 2b. Independent refusal controls while K is open (both Named Grant and Setting K = true).
    let milo_open = env.give(
        Holder::person(milo.id),
        None,
        &[open_power.clone()],
        GrantKind::Ordinary,
    );
    let no_assign_open = env.give(
        Holder::person(no_assign.id),
        None,
        &[open_power.clone()],
        GrantKind::Ordinary,
    );
    let member_only_open = env.give(
        Holder::person(member_only.id),
        None,
        &[open_power.clone()],
        GrantKind::Ordinary,
    );

    for open_mode in ["named-grant", "setting-open"] {
        if open_mode == "setting-open" {
            env.take_back(milo_open);
            env.take_back(no_assign_open);
            env.take_back(member_only_open);
            env.owner_set_key(open_slot.clone(), Value::Bool(true));
        }

        // Disallowed Owner role keeps gate.owner_role_by_its_own_verb.
        assert_refused_word_not_opening(
            env.device_call(
                &milo,
                LET_BACK_IN,
                &LetBackInArgs {
                    person: tessa.id,
                    role: roles::OWNER,
                },
                vault_place(),
                None,
            ),
            OWNER_ROLE_OWN_VERB,
            &LET_BACK_IN,
            &format!("owner-role/{open_mode}"),
        );
        assert_person_out(&env, tessa.id);

        // Lacking grant.assign_role keeps grant.giver_lacks_power.
        assert_refused_word_not_opening(
            env.device_call(
                &no_assign,
                LET_BACK_IN,
                &LetBackInArgs {
                    person: tessa.id,
                    role: roles::MEMBER,
                },
                vault_place(),
                None,
            ),
            GIVER_LACKS_POWER,
            &LET_BACK_IN,
            &format!("no-assign-role/{open_mode}"),
        );
        assert_person_out(&env, tessa.id);

        // Lacking covering role powers (MEMBER asking for ADMIN) keeps grant.giver_lacks_power.
        assert_refused_word_not_opening(
            env.device_call(
                &member_only,
                LET_BACK_IN,
                &LetBackInArgs {
                    person: tessa.id,
                    role: roles::ADMIN,
                },
                vault_place(),
                None,
            ),
            GIVER_LACKS_POWER,
            &LET_BACK_IN,
            &format!("uncovered-role/{open_mode}"),
        );
        assert_person_out(&env, tessa.id);

        // Already-in and absent targets keep their own people.* refusal words.
        assert_refused_word_not_opening(
            env.device_call(
                &milo,
                LET_BACK_IN,
                &LetBackInArgs {
                    person: oren.id,
                    role: roles::MEMBER,
                },
                vault_place(),
                None,
            ),
            ALREADY_ON_ROSTER,
            &LET_BACK_IN,
            &format!("already-in/{open_mode}"),
        );
        assert_refused_word_not_opening(
            env.device_call(
                &milo,
                LET_BACK_IN,
                &LetBackInArgs {
                    person: absent,
                    role: roles::MEMBER,
                },
                vault_place(),
                None,
            ),
            PERSON_UNKNOWN,
            &LET_BACK_IN,
            &format!("absent/{open_mode}"),
        );
    }
    env.owner_set_key(open_slot.clone(), Value::Bool(false));

    // 3a. Opened caller under the SAME AlwaysAsk policy still waits (Held).
    env.set_member_add_mode(Whom::Everyone, Mode::AlwaysAsk);
    // Sanity control: Milo is closed again -> Refused(gate.opening_required) before any wait.
    check_closed_signal_targets(&mut env, &milo, tessa.id, absent, "rooted reclosed");

    // Named Grant opens Milo -> FIRST answer under AlwaysAsk is Held (creates Ask + HeldAct).
    let milo_open_wait = env.give(
        Holder::person(milo.id),
        None,
        &[open_power.clone()],
        GrantKind::Ordinary,
    );
    let waits_before = wait_snapshot(&env);
    let held_named = env.device_first_call(
        &milo,
        LET_BACK_IN,
        &LetBackInArgs {
            person: tessa.id,
            role: roles::MEMBER,
        },
        vault_place(),
        None,
    );
    assert!(
        matches!(held_named, CallAnswer::Held { .. }),
        "opened caller (Named) under AlwaysAsk must wait (Held), got {held_named:?}"
    );
    let waits_after = wait_snapshot(&env);
    assert_eq!(waits_after.asks, waits_before.asks + 1);
    assert_eq!(waits_after.held, waits_before.held + 1);
    assert_eq!(env.open_asks().len(), 1);
    env.deny_all_open_asks();
    assert_person_out(&env, tessa.id);
    env.take_back(milo_open_wait);

    // Setting K = true opens Milo -> FIRST answer under AlwaysAsk is Held.
    env.owner_set_key(open_slot.clone(), Value::Bool(true));
    let waits_before = wait_snapshot(&env);
    let held_setting = env.device_first_call(
        &milo,
        LET_BACK_IN,
        &LetBackInArgs {
            person: tessa.id,
            role: roles::MEMBER,
        },
        vault_place(),
        None,
    );
    assert!(
        matches!(held_setting, CallAnswer::Held { .. }),
        "opened caller (SettingOpen) under AlwaysAsk must wait (Held), got {held_setting:?}"
    );
    let waits_after = wait_snapshot(&env);
    assert_eq!(waits_after.asks, waits_before.asks + 1);
    assert_eq!(waits_after.held, waits_before.held + 1);
    env.deny_all_open_asks();
    assert_person_out(&env, tessa.id);
    env.owner_set_key(open_slot.clone(), Value::Bool(false));

    // 3b. No-Gate core body bench on rooted vault state.
    check_no_gate_bench(
        &env,
        milo.id,
        oren.id,
        tessa.id,
        absent,
        oren.id,
        no_assign.id,
        member_only.id,
    );

    // =========================================================================
    // B. One-machine vault (`Start::NoRootYet`)
    // =========================================================================
    let mut local = Env::open_with(Start::NoRootYet);
    let l_milo = local.invite_person("MiloLocal", PersonKind::Human);
    let l_tessa = local.invite_person("TessaLocal", PersonKind::Human);
    let l_oren = local.invite_person("OrenLocal", PersonKind::Human);
    let l_no_assign = local.invite_person("CoraLocal", PersonKind::Human);
    let l_member_only = local.invite_person("LarkLocal", PersonKind::Human);
    local.give(
        Holder::person(l_milo.id),
        Some(roles::ADMIN),
        &[MAKE_OWNER, powers::ASSIGN_ROLE],
        GrantKind::Ordinary,
    );
    local.give(
        Holder::person(l_no_assign.id),
        Some(roles::MEMBER),
        &[MAKE_OWNER],
        GrantKind::Ordinary,
    );
    local.give(
        Holder::person(l_member_only.id),
        Some(roles::MEMBER),
        &[MAKE_OWNER, powers::ASSIGN_ROLE],
        GrantKind::Ordinary,
    );
    local.put_out(l_tessa.id);
    assert_person_out(&local, l_tessa.id);

    local.set_member_add_mode(Whom::Everyone, Mode::AlwaysAsk);
    check_closed_signal_targets(&mut local, &l_milo, l_tessa.id, absent, "local always ask");

    local.set_member_add_mode(Whom::Everyone, Mode::NeverAsk);
    check_closed_signal_targets(&mut local, &l_milo, l_tessa.id, absent, "local go");

    // No-Gate core body bench on one-machine vault state (covers apply_on_one_machine checks).
    check_no_gate_bench(
        &local,
        l_milo.id,
        l_oren.id,
        l_tessa.id,
        absent,
        l_oren.id,
        l_no_assign.id,
        l_member_only.id,
    );

    // Opened caller under AlwaysAsk in one-machine mode waits (Held), then completes on approve.
    local.set_member_add_mode(Whom::Everyone, Mode::AlwaysAsk);
    local.owner_set_key(open_slot.clone(), Value::Bool(true));
    let held_local = local.device_first_call(
        &l_milo,
        LET_BACK_IN,
        &LetBackInArgs {
            person: l_tessa.id,
            role: roles::MEMBER,
        },
        vault_place(),
        None,
    );
    assert!(
        matches!(held_local, CallAnswer::Held { .. }),
        "one-machine opened caller under AlwaysAsk must wait (Held), got {held_local:?}"
    );
    let asks = local.open_asks();
    assert_eq!(asks.len(), 1);
    for open in asks {
        let ans = AnswerArgs {
            ask: open.ask,
            reply: Reply::ApproveOnce,
            proof: ProofKind::ConfirmByHand,
            effect: open.effect,
        };
        local.owner_done(ANSWER, &ans, open.place.unwrap_or_else(vault_place));
    }
    let report = local.tick();
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_person_in_with_role(
        &local,
        l_tessa.id,
        &roles::MEMBER,
        GrantKind::Ordinary,
        None,
    );
}
