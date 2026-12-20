//! End-to-end Gate tests for the Owner-only default key and single `owner_access()` decision seam.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_checkin::{Author, Mode, ModeRow, Reply, Subject, Whom, classes::REVERSIBLE_WORK};
use core_decls::grant::{
    EndChoice, GrantId, GrantKind, Holder, OwnerAccess, Reach, owner_open_key,
    owner_open_setting_basis, pack_holder, powers,
};
use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, SetBy, SlotValue, Value, ValueType};
use core_gate::call::{HandedValue, invitee::accept_on_own_proof};
use core_gate::commit::{commit_at, find_call};
use core_gate::core_body::part_a::memory::OWNER_ACCESS as VERB_MEMORY_OWNER_ACCESS;
use core_gate::core_body::part_b::{
    checkin::{AnswerArgs, ModeChange, OpenAskSeen},
    grant_pact_scoped::PACT_SCOPED,
    people::{InviteArgs, Invited},
    vault::{RECEIPTS as VERB_VAULT_RECEIPTS, ReceiptsAsk, ReceiptsPage},
};
use core_gate::kinds::{KIND_CALL, TABLE_CALL};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::tables::owner_open::CORE_OWNER_OPEN_VERBS;
use core_gate::tick::TickBudget;
use core_gate::{
    ActHeader, CallAnswer, CallId, CallReq, CommitPlan, Gate, Origin, Ports, Receipt, ReceiptEnd,
    Times,
};
use core_grant::fold::{Give, TakeBack};
use core_grant::judge::setting_key_power;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, Version,
};
use core_people::{HowProved, PersonId, PersonKind, Presented};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, Expected, KindDecl, RowKey, Shape, View};
use core_secret::{KeyHandle, Keystore};
use core_setting::SettingPlace;
use core_vault::SignedAct;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

const PACK: Name = Name::new("owner_probe");
const VERB_READ: Name = Name::new("owner_probe.read");
const VERB_WRITE: Name = Name::new("owner_probe.write");
const VERB_PING: Name = Name::new("owner_probe.ping");
const VERB_NESTED: Name = Name::new("owner_probe.nested");
const VERB_REVOKE_MID: Name = Name::new("owner_probe.revoke_mid");
const VERB_CHECK_MADE: Name = Name::new("owner_probe.check_made");
const VERB_PLAIN_WRITE: Name = Name::new("owner_probe.plain_write");
const KIND_MARKER: Name = Name::new("owner_probe.marker");
const EFFECT_MARK: Name = Name::new("owner_probe.mark");
const WORD_CLOSED: Name = Name::new("owner_probe.closed");
const TEST_P: Purpose = Purpose::new("test.owner_key_basis");

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct ReadOut {
    first: OwnerAccess,
    second: OwnerAccess,
    secret: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WriteArgs {
    tag: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WriteOut {
    first: OwnerAccess,
    second: OwnerAccess,
    tag: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct CheckMadeArgs {
    tag: String,
    version: Id,
}

fn marker_key(tag: &str) -> RowKey {
    RowKey::new(KIND_MARKER, tag.as_bytes().to_vec())
}

fn fixture_decl() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds
        .push(KindDecl::new(KIND_MARKER, KIND_MARKER, Shape::Table));
    d.effects.push(EffectDecl {
        name: EFFECT_MARK,
        guarded: false,
    });
    d.words.error_words.push(WORD_CLOSED);
    d.verbs = vec![
        VerbDecl::read(
            VERB_READ,
            Name::new("owner_probe.unit"),
            Name::new("owner_probe.read_out"),
        ),
        VerbDecl::read(
            VERB_PING,
            Name::new("owner_probe.unit"),
            Name::new("owner_probe.unit"),
        ),
        VerbDecl::read(
            VERB_NESTED,
            Name::new("owner_probe.unit"),
            Name::new("owner_probe.read_out"),
        ),
        VerbDecl::read(
            VERB_CHECK_MADE,
            Name::new("owner_probe.check_made"),
            Name::new("owner_probe.bool"),
        ),
        VerbDecl::write(
            VERB_WRITE,
            Name::new("owner_probe.write_args"),
            Name::new("owner_probe.write_out"),
            REVERSIBLE_WORK,
            Undo::ByVerb { verb: VERB_WRITE },
            &[EFFECT_MARK],
        ),
        VerbDecl::write(
            VERB_REVOKE_MID,
            Name::new("owner_probe.grant_id"),
            Name::new("owner_probe.unit"),
            REVERSIBLE_WORK,
            Undo::ByVerb { verb: VERB_WRITE },
            &[EFFECT_MARK],
        ),
        VerbDecl::write(
            VERB_PLAIN_WRITE,
            Name::new("owner_probe.write_args"),
            Name::new("owner_probe.unit"),
            REVERSIBLE_WORK,
            Undo::ByVerb { verb: VERB_WRITE },
            &[EFFECT_MARK],
        ),
    ];
    d.jobs.push(core_decls::schedule::JobDecl::new(
        VERB_READ,
        core_decls::schedule::When::Deadline,
    ));
    d.keys = [VERB_READ, VERB_WRITE, VERB_REVOKE_MID]
        .into_iter()
        .map(|v| {
            let key = owner_open_key(v.as_str()).expect("fixture owner_open key");
            KeyDecl::new(
                key,
                Value::Bool(false),
                Value::Bool(false),
                CompareRule::FalseIsStricter,
            )
            .at(&[PlaceKind::Vault])
            .risky()
        })
        .collect();
    d
}

struct FixtureBody(Pin);

impl CompiledBody for FixtureBody {
    fn pin(&self) -> Pin {
        self.0.clone()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let frame: ActInput = postcard::from_bytes(input).expect("frame decodes");
        if *name == VERB_PING {
            return Ok(Answer::default());
        }
        if *name == VERB_READ {
            let first = core.owner_access();
            let second = core.owner_access();
            let secret = first.is_open().then(|| "vault-owner-secret".to_string());
            let out = ReadOut {
                first,
                second,
                secret,
            };
            return Ok(Answer {
                output: postcard::to_allocvec(&out).expect("encodes"),
                ..Answer::default()
            });
        }
        if *name == VERB_WRITE {
            let args: WriteArgs = postcard::from_bytes(&frame.args).expect("write args");
            let first = core.owner_access();
            let second = core.owner_access();
            if !first.is_open() {
                return Err(Refusal::new(WORD_CLOSED, "Owner access is closed"));
            }
            let row = Draft::of(marker_key(&args.tag), KIND_MARKER, cx.place, &args.tag);
            let out = WriteOut {
                first,
                second,
                tag: args.tag,
            };
            return Ok(Answer {
                output: postcard::to_allocvec(&out).expect("encodes"),
                batch: Batch::new().put(row),
                ..Answer::default()
            });
        }
        if *name == VERB_NESTED {
            let empty = ActInput::default().encode();
            match core.call_verb(&VERB_READ, &empty) {
                InnerCall::Done(output) => {
                    return Ok(Answer {
                        output,
                        ..Answer::default()
                    });
                }
                InnerCall::Refused(r) => return Err(r),
                other => panic!("unexpected nested reply: {other:?}"),
            }
        }
        if *name == VERB_REVOKE_MID {
            let grant: GrantId = postcard::from_bytes(&frame.args).expect("grant id");
            let first = core.owner_access();
            if !first.is_open() {
                return Err(Refusal::new(WORD_CLOSED, "Owner access is closed"));
            }
            let take_back = ActInput {
                args: postcard::to_allocvec(&TakeBack { grant }).expect("take back"),
                ..ActInput::default()
            }
            .encode();
            match core.call_verb(&Name::new("grant.take_back"), &take_back) {
                InnerCall::Done(_) => {}
                InnerCall::Refused(r) => return Err(r),
                other => panic!("unexpected revoke reply: {other:?}"),
            }
            let row = Draft::of(
                marker_key("revoked-mid"),
                KIND_MARKER,
                cx.place,
                &"should-not-commit".to_string(),
            );
            return Ok(Answer {
                batch: Batch::new().put(row),
                ..Answer::default()
            });
        }
        if *name == VERB_PLAIN_WRITE {
            let args: WriteArgs = postcard::from_bytes(&frame.args).expect("write args");
            let row = Draft::of(marker_key(&args.tag), KIND_MARKER, cx.place, &args.tag);
            return Ok(Answer {
                batch: Batch::new().put(row),
                ..Answer::default()
            });
        }
        if *name == VERB_CHECK_MADE {
            let args: CheckMadeArgs = postcard::from_bytes(&frame.args).expect("check args");
            let yes = core.version_made_by_owner_access(view, &marker_key(&args.tag), args.version);
            return Ok(Answer {
                output: postcard::to_allocvec(&yes).expect("encodes"),
                ..Answer::default()
            });
        }
        Err(Refusal::new(WORD_CLOSED, "unknown fixture verb"))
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

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn world(label: &str) -> Place {
    Place::whole_world(Id::of(TEST_P, &[label.as_bytes()]))
}

struct Device {
    id: PersonId,
    keys: Keystore,
    key: KeyHandle,
}

impl Device {
    fn present(&self, gate: &Gate, call: CallId, t: Times) -> Presented {
        let message = gate.challenge_for(call, t).message();
        let pub_key = self.keys.public(&self.key).expect("public key");
        let signature = self
            .keys
            .sign(
                &self.key,
                core_people::proof::PURPOSE_CALLER_PROOF,
                &message,
            )
            .expect("signs challenge");
        Presented::Key {
            key: pub_key,
            signature,
        }
    }
}

struct Env {
    gate: Gate,
    owner_id: PersonId,
    clock: u64,
}

impl Env {
    fn new() -> Self {
        Self::open(Start::OwnersKey)
    }

    fn new_unrooted() -> Self {
        Self::open(Start::NoRootYet)
    }

    fn open(start: Start) -> Self {
        let decl = fixture_decl();
        let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(FixtureBody(decl.pin()));
        let gate = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: Keystore::in_memory(),
            compiled: vec![decl.clone()],
            bodies: vec![body],
            ports: Ports::default(),
            start,
            first_person: "Ann".into(),
            times: at(1_000),
        })
        .expect("gate opens");
        let owner_id = gate.first_person().expect("first person");
        let mut env = Self {
            gate,
            owner_id,
            clock: 1_100,
        };
        env.owner_done_raw(Name::new("pack.install"), decl.encode(), vault_place());
        let report = env.tick();
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        env
    }

    fn next_time(&mut self) -> Times {
        self.clock += 100;
        at(self.clock)
    }

    fn tick(&mut self) -> core_gate::tick::TickReport {
        let t = self.next_time();
        self.gate.tick(t, TickBudget::default())
    }

    fn req(
        &self,
        label: &str,
        verb: Name,
        args: Vec<u8>,
        place: Place,
        for_whom: Option<Holder>,
    ) -> CallReq {
        CallReq {
            call: CallId::of(&[label.as_bytes(), verb.as_str().as_bytes()]),
            verb,
            input: ActInput {
                args,
                ..ActInput::default()
            }
            .encode(),
            presented: Presented::OneMachine,
            for_whom,
            place,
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
        let mut req = self.req(label, verb, args, place, None);
        req.presented = self
            .gate
            .present_signing_key(req.call, t)
            .unwrap_or(Presented::OneMachine);
        self.gate.call(req, t)
    }

    fn owner_done_raw(&mut self, verb: Name, args: Vec<u8>, place: Place) -> (Vec<u8>, Receipt) {
        let t = self.next_time();
        let label = format!("owner-{}-{}", verb, t.recording.0);
        let ans = self.owner_call_at(&label, verb, args, place, t);
        match ans {
            CallAnswer::Done { output, receipt } => (output, receipt),
            other => panic!("expected owner Done, got {other:?}"),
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

    fn device_call_with_id(
        &mut self,
        who: &Device,
        call: CallId,
        verb: Name,
        args: Vec<u8>,
        place: Place,
        for_whom: Option<Holder>,
        t: Times,
    ) -> CallAnswer {
        let mut req = CallReq {
            call,
            verb,
            input: ActInput {
                args,
                ..ActInput::default()
            }
            .encode(),
            presented: who.present(&self.gate, call, t),
            for_whom,
            place,
        };
        let first = self.gate.call(req.clone(), t);
        if let CallAnswer::Refused { refusal, .. } = &first
            && refusal.word == core_gate::words::SIGN_THIS_FIRST
        {
            let frames = self.gate.acts_to_sign(call, &req.presented, t);
            let signed: Vec<SignedAct> = frames
                .into_iter()
                .map(|frame| SignedAct::sign(frame, &who.keys, &who.key).expect("device signs"))
                .collect();
            self.gate.hand_signed_acts(call, signed);
            req.presented = who.present(&self.gate, call, t);
            return self.gate.call(req, t);
        }
        first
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
        self.device_call_with_id(who, call, verb, bytes, place, for_whom, t)
    }

    fn invite_person(&mut self, label: &str, kind: PersonKind) -> Device {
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
        .expect("accepts");
        assert!(matches!(ans, CallAnswer::Done { .. }), "{ans:?}");
        Device {
            id: invited.person,
            keys,
            key,
        }
    }

    fn give(
        &mut self,
        giver: Option<&Device>,
        holder: Holder,
        powers_list: &[Name],
        reach: Reach,
        kind: GrantKind,
    ) -> GrantId {
        let give = Give {
            holder,
            role: None,
            powers: powers_list.iter().cloned().collect(),
            reach,
            kind,
            line_maxima: BTreeMap::new(),
            widens: None,
        };
        let (_, receipt) = match giver {
            None => self.owner_done(Name::new("grant.give"), &give, vault_place()),
            Some(dev) => {
                let t = self.next_time();
                let call = CallId::of(&[
                    dev.id.0.as_bytes(),
                    b"grant.give",
                    &t.recording.0.to_le_bytes(),
                ]);
                let bytes = postcard::to_allocvec(&give).expect("encodes");
                match self.device_call_with_id(
                    dev,
                    call,
                    Name::new("grant.give"),
                    bytes.clone(),
                    vault_place(),
                    None,
                    t,
                ) {
                    CallAnswer::Done { output, receipt } => (output, receipt),
                    CallAnswer::Held { .. } => {
                        self.approve_one_open_ask_no_tick();
                        let t2 = self.next_time();
                        let done = match self.device_call_with_id(
                            dev,
                            call,
                            Name::new("grant.give"),
                            bytes,
                            vault_place(),
                            None,
                            t2,
                        ) {
                            CallAnswer::Done { output, receipt } => (output, receipt),
                            other => panic!("expected resumed grant.give Done, got {other:?}"),
                        };
                        let _ = self.tick();
                        done
                    }
                    other => panic!("expected grant.give Done or Held, got {other:?}"),
                }
            }
        };
        match receipt.acts.first() {
            Some(act_id) => GrantId::of(&[&act_id.0.to_stored()]),
            None => GrantId::of(&[&receipt.call.0.to_stored()]),
        }
    }

    fn take_back(&mut self, grant: GrantId) {
        self.owner_done(
            Name::new("grant.take_back"),
            &TakeBack { grant },
            vault_place(),
        );
    }

    fn set_mode(&mut self, person: PersonId, mode: Mode) {
        let whom = Whom::Person(person);
        let author = Author::PolicyHolder(self.owner_id);
        let about = Subject::Class(REVERSIBLE_WORK);
        let row = ModeRow {
            id: core_checkin::mode_row_id(&about, &Reach::Vault, &whom, &author),
            about,
            at: Reach::Vault,
            whom,
            mode,
            author,
        };
        self.owner_done(
            Name::new("checkin.write_mode_row"),
            &ModeChange::Put(row),
            vault_place(),
        );
    }

    fn approve_one_open_ask_no_tick(&mut self) {
        let (raw, _) = self.owner_done(Name::new("checkin.open_asks"), &(), vault_place());
        let asks: Vec<OpenAskSeen> = postcard::from_bytes(&raw).expect("open asks");
        assert_eq!(asks.len(), 1, "expected one open ask, got {asks:?}");
        let ans = AnswerArgs {
            ask: asks[0].ask,
            reply: Reply::ApproveOnce,
            proof: core_checkin::ProofKind::HolderKey,
            effect: asks[0].effect,
        };
        self.owner_done(Name::new("checkin.answer"), &ans, vault_place());
    }

    fn confirm_one_open_ask(&mut self) {
        self.approve_one_open_ask_no_tick();
        let report = self.tick();
        assert!(report.refused.is_empty(), "{:?}", report.refused);
    }

    fn make_owner(&mut self, person: PersonId) -> GrantId {
        let t = self.next_time();
        let label = format!("make-owner-{}", t.recording.0);
        let args = postcard::to_allocvec(&Holder::person(person)).expect("encodes");
        match self.owner_call_at(
            &label,
            Name::new("grant.make_owner"),
            args,
            vault_place(),
            t,
        ) {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { .. } => self.confirm_one_open_ask(),
            other => panic!("unexpected make_owner: {other:?}"),
        }
        self.gate
            .folded
            .grant
            .standing_of(&Holder::person(person))
            .into_iter()
            .find(|g| core_grant::judge::is_owner_grant(g))
            .expect("new owner grant")
            .id
    }

    fn owner_set_key(&mut self, key: Name, value: Value) {
        let slot = SlotValue {
            key,
            place: SettingPlace::Vault,
            value,
        };
        let t = self.next_time();
        let label = format!("set-{}", t.recording.0);
        let args = postcard::to_allocvec(&slot).expect("encodes");
        match self.owner_call_at(&label, Name::new("setting.set"), args, vault_place(), t) {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { .. } => self.confirm_one_open_ask(),
            other => panic!("unexpected setting.set: {other:?}"),
        }
    }
}

fn check_1_catalogue_and_zero_guard_delta(env: &Env) {
    assert_eq!(core_checkin::GuardedEffect::ALL.len(), 9);
    let core = core_gate::tables::core_decl().expect("core decl");
    let guarded_count = core.effects.iter().filter(|e| e.guarded).count();
    assert_eq!(guarded_count, 9, "zero guard delta");
    assert_eq!(CORE_OWNER_OPEN_VERBS.len(), 21);

    let expected_21 = [
        "vault.receipts",
        "memory.owner_access",
        "checkin.erase_entries",
        "grant.resume",
        "pack.accept_upgrade",
        "machine.set_name",
        "people.let_back_in",
        "scope.read_roster",
        "scope.read_rooms",
        "scope.link_room_project",
        "scope.add_to_room",
        "scope.set_room_role",
        "scope.remove_from_room",
        "scope.start_thread",
        "scope.add_to_thread",
        "scope.remove_from_thread",
        "scope.give_contact_scope",
        "grant.hosted_guests",
        "grant.pact_scoped",
        "grant.pact_disconnect",
        "grant.pact_resign",
    ];
    for verb in expected_21 {
        let key = owner_open_key(verb).expect("valid owner_open key");
        let decl = env
            .gate
            .tables
            .keys
            .get(&key)
            .unwrap_or_else(|| panic!("missing core key {key}"));
        assert_eq!(decl.value_type, ValueType::Bool, "{key}");
        assert_eq!(decl.default, Value::Bool(false), "{key}");
        assert_eq!(decl.strictest, Value::Bool(false), "{key}");
        assert_eq!(decl.rule, CompareRule::FalseIsStricter, "{key}");
        assert_eq!(decl.set_by, SetBy::Risky, "{key}");
        assert_eq!(decl.places, vec![PlaceKind::Vault], "{key}");
    }
    assert!(
        env.gate
            .verbs
            .get(&Name::new("grant.hosted_guests"))
            .is_some(),
        "grant.hosted_guests is registered at the Gate"
    );
    let roles_map = core_grant::default_role_table();
    let Value::Map(entries) = roles_map else {
        panic!("role table is a map");
    };
    assert!(!entries.is_empty(), "default role table must be non-empty");
    let mut inspected_entries = 0usize;
    let mut inspected_powers = 0usize;
    for (role, powers_val) in &entries {
        let Value::List(list) = powers_val else {
            panic!("role {role} powers must be a Value::List, got {powers_val:?}");
        };
        inspected_entries += 1;
        for item in list {
            let Value::Name(p) = item else {
                panic!("role {role} power item must be a Value::Name, got {item:?}");
            };
            inspected_powers += 1;
            assert!(
                !p.as_str().contains("owner_open"),
                "no role preset opens an owner_open key: {p}"
            );
        }
    }
    assert!(
        inspected_entries > 0,
        "must inspect at least one role entry"
    );
    assert!(inspected_powers > 0, "must inspect at least one role power");
}

#[test]
fn owner_key_basis() {
    let mut env = Env::new();
    let world_a = world("world-a");
    let world_b = world("world-b");

    // 1. All 21 declared core keys + zero guard delta.
    check_1_catalogue_and_zero_guard_delta(&env);

    let owner_grant = env
        .gate
        .folded
        .grant
        .standing_of(&Holder::person(env.owner_id))
        .into_iter()
        .find(|g| core_grant::judge::is_owner_grant(g))
        .expect("ann owner grant")
        .id;

    // 2. Direct Owner read/write: no extra basis slot; nested Owner call stays Closed.
    let (raw_r, rec_r) = env.owner_done(VERB_READ, &(), world_a);
    let out_r: ReadOut = postcard::from_bytes(&raw_r).expect("read out");
    assert_eq!(out_r.first, OwnerAccess::Direct);
    assert_eq!(out_r.second, OwnerAccess::Direct);
    assert_eq!(out_r.secret.as_deref(), Some("vault-owner-secret"));
    assert_eq!(
        rec_r.under,
        vec![owner_grant.0],
        "Direct Owner adds no extra basis slot"
    );

    let (raw_w, rec_w) = env.owner_done(
        VERB_WRITE,
        &WriteArgs {
            tag: "direct-1".into(),
        },
        world_a,
    );
    let out_w: WriteOut = postcard::from_bytes(&raw_w).expect("write out");
    assert_eq!(out_w.first, OwnerAccess::Direct);
    assert_eq!(out_w.second, OwnerAccess::Direct);
    assert_eq!(
        rec_w.under,
        vec![owner_grant.0],
        "Direct Owner write adds no extra basis slot"
    );
    let direct_row = env
        .gate
        .store
        .snapshot()
        .get(&marker_key("direct-1"))
        .expect("direct marker row written");
    let (raw_yes, _) = env.owner_done(
        VERB_CHECK_MADE,
        &CheckMadeArgs {
            tag: "direct-1".into(),
            version: direct_row.version(),
        },
        world_a,
    );
    assert!(postcard::from_bytes::<bool>(&raw_yes).expect("bool"));
    let (raw_stale, _) = env.owner_done(
        VERB_CHECK_MADE,
        &CheckMadeArgs {
            tag: "direct-1".into(),
            version: Id::of(TEST_P, &[b"wrong-version"]),
        },
        world_a,
    );
    assert!(!postcard::from_bytes::<bool>(&raw_stale).expect("bool"));

    // Nested call started by Owner stays Closed.
    let pack_grant = env.give(
        None,
        pack_holder(&PACK),
        &[VERB_READ, powers::TAKE_BACK],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let (raw_nested, _) = env.owner_done(VERB_NESTED, &(), world_a);
    let out_nested: ReadOut = postcard::from_bytes(&raw_nested).expect("nested read out");
    assert_eq!(out_nested.first, OwnerAccess::Closed);
    assert_eq!(out_nested.secret, None);

    // Ordinary member Bob without opening -> Closed (empty read / refused write, no marker row).
    let bob = env.invite_person("Bob", PersonKind::Human);
    env.set_mode(bob.id, Mode::NeverAsk);
    let bob_ord = env.give(
        None,
        Holder::person(bob.id),
        &[
            VERB_READ,
            VERB_WRITE,
            VERB_PLAIN_WRITE,
            VERB_CHECK_MADE,
            VERB_REVOKE_MID,
            powers::TAKE_BACK,
            powers::READ,
            Name::new("setting.set"),
            VERB_VAULT_RECEIPTS,
            VERB_MEMORY_OWNER_ACCESS,
            PACT_SCOPED,
        ],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let CallAnswer::Done { output, receipt } = env.device_call(&bob, VERB_READ, &(), world_a, None)
    else {
        panic!("bob read should answer Done");
    };
    let bob_closed_read: ReadOut = postcard::from_bytes(&output).expect("read out");
    assert_eq!(bob_closed_read.first, OwnerAccess::Closed);
    assert_eq!(bob_closed_read.secret, None);
    assert_eq!(receipt.under, vec![bob_ord.0]);

    let bob_closed_write = env.device_call(
        &bob,
        VERB_WRITE,
        &WriteArgs {
            tag: "closed-write".into(),
        },
        world_a,
        None,
    );
    match bob_closed_write {
        CallAnswer::Refused { refusal, receipt } => {
            assert_eq!(refusal.word, WORD_CLOSED);
            assert_eq!(receipt.expect("refusal receipt").under, vec![bob_ord.0]);
        }
        other => panic!("expected Closed write refusal, got {other:?}"),
    }
    assert!(
        env.gate
            .store
            .snapshot()
            .get(&marker_key("closed-write"))
            .is_none(),
        "no marker row on refused write"
    );

    // The key is a real risky Setting key: with `setting.set` and no Grant of the Owner's that names it, Bob's change
    // is refused by the one rule every risky key has.
    let bob_unnamed = env.device_call(
        &bob,
        Name::new("setting.set"),
        &SlotValue {
            key: owner_open_key(VERB_READ.as_str()).expect("read key"),
            place: SettingPlace::Vault,
            value: Value::Bool(true),
        },
        vault_place(),
        None,
    );
    match bob_unnamed {
        CallAnswer::Refused { refusal, .. } => {
            assert_eq!(refusal.word, core_setting::words::RISKY_NEEDS_OWNER);
        }
        other => panic!("a risky key no Grant of the Owner's names is refused: {other:?}"),
    }

    // 3. Named Owner Grant: provenance, coalescing, least id, demotion, take-back, expiry, pause, reach.
    let read_key = owner_open_key(VERB_READ.as_str()).expect("read key");
    let write_key = owner_open_key(VERB_WRITE.as_str()).expect("write key");
    let revoke_mid_key = owner_open_key(VERB_REVOKE_MID.as_str()).expect("revoke_mid key");
    let read_open_power = setting_key_power(&read_key).expect("read open power");
    let write_open_power = setting_key_power(&write_key).expect("write open power");
    let revoke_mid_power = setting_key_power(&revoke_mid_key).expect("revoke_mid open power");

    // Bare key does NOT open.
    env.give(
        None,
        Holder::person(bob.id),
        &[read_key.clone()],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let CallAnswer::Done { output, .. } = env.device_call(&bob, VERB_READ, &(), world_a, None)
    else {
        panic!("bob read");
    };
    assert_eq!(
        postcard::from_bytes::<ReadOut>(&output).expect("out").first,
        OwnerAccess::Closed,
        "bare key must stay Closed"
    );

    // Non-Owner give & pre-promotion give stay Closed even AFTER giver is promoted to Owner.
    let carol = env.invite_person("Carol", PersonKind::Human);
    env.set_mode(carol.id, Mode::NeverAsk);
    env.give(
        None,
        Holder::person(carol.id),
        &[
            powers::GIVE,
            read_open_power.clone(),
            write_open_power.clone(),
        ],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    env.give(
        Some(&carol),
        Holder::person(bob.id),
        &[read_open_power.clone(), write_open_power.clone()],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let CallAnswer::Done { output, .. } = env.device_call(&bob, VERB_READ, &(), world_a, None)
    else {
        panic!("bob read");
    };
    assert_eq!(
        postcard::from_bytes::<ReadOut>(&output).expect("out").first,
        OwnerAccess::Closed,
        "non-Owner give stays Closed"
    );
    let carol_owner = env.make_owner(carol.id);
    let CallAnswer::Done { output, .. } = env.device_call(&bob, VERB_READ, &(), world_a, None)
    else {
        panic!("bob read");
    };
    assert_eq!(
        postcard::from_bytes::<ReadOut>(&output).expect("out").first,
        OwnerAccess::Closed,
        "pre-promotion give stays Closed even after Carol becomes Owner"
    );

    // Carol (as live Owner) gives Bob an opening Grant at world_a.
    let g_carol = env.give(
        Some(&carol),
        Holder::person(bob.id),
        &[read_open_power.clone(), write_open_power.clone()],
        Reach::At(world_a),
        GrantKind::Ordinary,
    );

    // Acting for another person (`for_whom != self`) stays Closed even with Named Grant.
    let CallAnswer::Done { output, .. } = env.device_call(
        &bob,
        VERB_READ,
        &(),
        world_a,
        Some(Holder::person(env.owner_id)),
    ) else {
        panic!("bob for_whom ann read");
    };
    assert_eq!(
        postcard::from_bytes::<ReadOut>(&output).expect("out").first,
        OwnerAccess::Closed,
        "for_whom != self stays Closed"
    );

    // Named read: two checks coalesce to one trailing opening Grant slot after ordinary basis.
    let CallAnswer::Done { output, receipt } = env.device_call(&bob, VERB_READ, &(), world_a, None)
    else {
        panic!("bob named read");
    };
    let out: ReadOut = postcard::from_bytes(&output).expect("read out");
    assert_eq!(
        out.first,
        OwnerAccess::Named {
            grant: g_carol,
            giver: carol.id,
        }
    );
    assert_eq!(out.second, out.first);
    assert_eq!(out.secret.as_deref(), Some("vault-owner-secret"));
    assert_eq!(receipt.actor, Holder::person(bob.id));
    assert_eq!(receipt.for_whom, Holder::person(bob.id));
    assert_eq!(receipt.verb, VERB_READ);
    assert!(receipt.proved.is_some());
    assert_eq!(
        receipt.under,
        vec![bob_ord.0, g_carol.0],
        "single trailing opening Grant slot after ordinary basis"
    );

    // Named write (no-sources kept answer): succeeds, marker row written, single trailing slot.
    let named_write_call = CallId::of(&[b"bob-named-write-1"]);
    let named_write_args = postcard::to_allocvec(&WriteArgs {
        tag: "named-1".into(),
    })
    .expect("args");
    let t_nw = env.next_time();
    let CallAnswer::Done {
        output: nw_out_bytes,
        receipt: nw_rec,
    } = env.device_call_with_id(
        &bob,
        named_write_call,
        VERB_WRITE,
        named_write_args.clone(),
        world_a,
        None,
        t_nw,
    )
    else {
        panic!("bob named write");
    };
    let nw_out: WriteOut = postcard::from_bytes(&nw_out_bytes).expect("write out");
    assert_eq!(
        nw_out.first,
        OwnerAccess::Named {
            grant: g_carol,
            giver: carol.id,
        }
    );
    assert_eq!(nw_out.second, nw_out.first);
    assert_eq!(nw_rec.under, vec![bob_ord.0, g_carol.0]);
    let named_row = env
        .gate
        .store
        .snapshot()
        .get(&marker_key("named-1"))
        .expect("named marker row written");
    let (raw_named_yes, _) = env.owner_done(
        VERB_CHECK_MADE,
        &CheckMadeArgs {
            tag: "named-1".into(),
            version: named_row.version(),
        },
        world_a,
    );
    assert!(
        postcard::from_bytes::<bool>(&raw_named_yes).expect("bool"),
        "version_made_by_owner_access is true for Named-opened row version"
    );

    // Repeat of no-sources kept answer while opening still stands returns kept bytes.
    let t_rep1 = env.next_time();
    let CallAnswer::Done { output: rep1, .. } = env.device_call_with_id(
        &bob,
        named_write_call,
        VERB_WRITE,
        named_write_args.clone(),
        world_a,
        None,
        t_rep1,
    ) else {
        panic!("repeat while open");
    };
    assert_eq!(
        rep1, nw_out_bytes,
        "kept answer served while opening stands"
    );

    // Exact parity with every risky Setting key (no second rule): under a live Owner's Grant that names the key,
    // Bob's change goes as it would for any risky key; set back to `false`, the key closes again.
    let read_key_in_force = |env: &Env| {
        core_setting::value_in_force(
            &env.gate.store.snapshot(),
            &env.gate.tables.keys,
            &read_key,
            &core_setting::ReadAt::vault(),
        )
        .expect("the key is read")
        .value
    };
    for value in [true, false] {
        let answer = env.device_call(
            &bob,
            Name::new("setting.set"),
            &SlotValue {
                key: read_key.clone(),
                place: SettingPlace::Vault,
                value: Value::Bool(value),
            },
            vault_place(),
            None,
        );
        assert!(
            matches!(answer, CallAnswer::Done { .. }),
            "a risky key changes under the Owner's Grant that names it: {answer:?}"
        );
        assert_eq!(read_key_in_force(&env), Value::Bool(value));
    }

    // Coinciding Grant id (ordinary + opening in one Grant): single trailing slot, touched once.
    let dave = env.invite_person("Dave", PersonKind::Human);
    let dave_grant = env.give(
        None,
        Holder::person(dave.id),
        &[VERB_READ, read_open_power.clone()],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let CallAnswer::Done { output, receipt } =
        env.device_call(&dave, VERB_READ, &(), world_a, None)
    else {
        panic!("dave read");
    };
    assert_eq!(
        postcard::from_bytes::<ReadOut>(&output).expect("out").first,
        OwnerAccess::Named {
            grant: dave_grant,
            giver: env.owner_id,
        }
    );
    assert_eq!(
        receipt.under,
        vec![dave_grant.0, dave_grant.0],
        "trailing opening slot recorded even when ordinary and opening Grant ids coincide"
    );

    // Out of reach closes fresh calls while ordinary power stands.
    let CallAnswer::Done { output, .. } = env.device_call(&bob, VERB_READ, &(), world_b, None)
    else {
        panic!("bob world_b read");
    };
    assert_eq!(
        postcard::from_bytes::<ReadOut>(&output).expect("out").first,
        OwnerAccess::Closed,
        "out-of-reach call stays Closed while ordinary power stands"
    );

    // Second eligible Grant from Ann -> least eligible Grant id selected.
    let g_ann = env.give(
        None,
        Holder::person(bob.id),
        &[read_open_power.clone()],
        Reach::At(world_a),
        GrantKind::Ordinary,
    );
    let (least_grant, least_giver) = if g_carol < g_ann {
        (g_carol, carol.id)
    } else {
        (g_ann, env.owner_id)
    };
    let CallAnswer::Done { output, receipt } = env.device_call(&bob, VERB_READ, &(), world_a, None)
    else {
        panic!("bob least id read");
    };
    assert_eq!(
        postcard::from_bytes::<ReadOut>(&output).expect("out").first,
        OwnerAccess::Named {
            grant: least_grant,
            giver: least_giver,
        }
    );
    assert_eq!(receipt.under, vec![bob_ord.0, least_grant.0]);

    // Take-back of g_ann leaves g_carol; demoting Carol immediately closes g_carol AND withholds kept answer.
    env.take_back(g_ann);
    env.take_back(carol_owner);
    let CallAnswer::Done { output, .. } = env.device_call(&bob, VERB_READ, &(), world_a, None)
    else {
        panic!("bob after demotion");
    };
    assert_eq!(
        postcard::from_bytes::<ReadOut>(&output).expect("out").first,
        OwnerAccess::Closed,
        "demoted Owner's Grant closes immediately"
    );
    let t_rep2 = env.next_time();
    let CallAnswer::Done { output: rep2, .. } = env.device_call_with_id(
        &bob,
        named_write_call,
        VERB_WRITE,
        named_write_args,
        world_a,
        None,
        t_rep2,
    ) else {
        panic!("repeat after opening closed");
    };
    assert!(
        rep2.is_empty(),
        "no-sources kept answer must be withheld once opening closes"
    );

    // Take-back closes immediately while ordinary power stands.
    let g_tb = env.give(
        None,
        Holder::person(bob.id),
        &[read_open_power.clone()],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let CallAnswer::Done { output, .. } = env.device_call(&bob, VERB_READ, &(), world_a, None)
    else {
        panic!("bob before take_back");
    };
    assert!(
        postcard::from_bytes::<ReadOut>(&output)
            .expect("out")
            .first
            .is_open()
    );
    env.take_back(g_tb);
    let CallAnswer::Done { output, .. } = env.device_call(&bob, VERB_READ, &(), world_a, None)
    else {
        panic!("bob after take_back");
    };
    assert_eq!(
        postcard::from_bytes::<ReadOut>(&output).expect("out").first,
        OwnerAccess::Closed
    );

    // Expiry closes fresh calls while ordinary power stands.
    let exp_at = env.clock + 1_000;
    env.give(
        None,
        Holder::person(bob.id),
        &[read_open_power.clone()],
        Reach::Vault,
        GrantKind::OrdinaryEnding {
            end: EndChoice::At(Moment(exp_at)),
        },
    );
    let CallAnswer::Done { output, .. } = env.device_call(&bob, VERB_READ, &(), world_a, None)
    else {
        panic!("bob before expiry");
    };
    assert!(
        postcard::from_bytes::<ReadOut>(&output)
            .expect("out")
            .first
            .is_open()
    );
    env.clock = exp_at + 100;
    let CallAnswer::Done { output, .. } = env.device_call(&bob, VERB_READ, &(), world_a, None)
    else {
        panic!("bob after expiry");
    };
    assert_eq!(
        postcard::from_bytes::<ReadOut>(&output).expect("out").first,
        OwnerAccess::Closed,
        "expired Grant closes while ordinary power stands"
    );

    // Commit revalidation: revoking the opening Grant mid-body refuses with gate.owner_access_changed.
    {
        let mut unrooted = Env::new_unrooted();
        unrooted.give(
            None,
            pack_holder(&PACK),
            &[powers::TAKE_BACK],
            Reach::Vault,
            GrantKind::Ordinary,
        );
        let erin = unrooted.invite_person("Erin", PersonKind::Human);
        unrooted.set_mode(erin.id, Mode::NeverAsk);
        unrooted.give(
            None,
            Holder::person(erin.id),
            &[VERB_REVOKE_MID, powers::TAKE_BACK],
            Reach::Vault,
            GrantKind::Ordinary,
        );
        let g_rev = unrooted.give(
            None,
            Holder::person(erin.id),
            &[revoke_mid_power],
            Reach::Vault,
            GrantKind::Ordinary,
        );
        match unrooted.device_call(&erin, VERB_REVOKE_MID, &g_rev, world_a, None) {
            CallAnswer::Refused { refusal, .. } => {
                assert_eq!(refusal.word, core_gate::call::words::OWNER_ACCESS_CHANGED);
            }
            other => panic!("expected gate.owner_access_changed, got {other:?}"),
        }
        assert!(
            unrooted
                .gate
                .store
                .snapshot()
                .get(&marker_key("revoked-mid"))
                .is_none(),
            "no marker row commits on owner_access_changed"
        );
    }

    // Held act re-evaluated on resume for its original proved caller (Bob, not Ann).
    env.set_mode(bob.id, Mode::AlwaysAsk);
    let g_held = env.give(
        None,
        Holder::person(bob.id),
        &[write_open_power.clone()],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let held_ok = env.device_call(
        &bob,
        VERB_WRITE,
        &WriteArgs {
            tag: "held-ok".into(),
        },
        world_a,
        None,
    );
    assert!(matches!(held_ok, CallAnswer::Held { .. }), "{held_ok:?}");
    env.confirm_one_open_ask();
    assert!(
        env.gate
            .store
            .snapshot()
            .get(&marker_key("held-ok"))
            .is_some(),
        "held act resumes and commits while Bob's Named opening still stands"
    );
    let held_revoked = env.device_call(
        &bob,
        VERB_WRITE,
        &WriteArgs {
            tag: "held-closed".into(),
        },
        world_a,
        None,
    );
    assert!(
        matches!(held_revoked, CallAnswer::Held { .. }),
        "{held_revoked:?}"
    );
    env.take_back(g_held);
    env.approve_one_open_ask_no_tick();
    let report = env.tick();
    assert!(
        report.refused.iter().any(|r| r.word == WORD_CLOSED),
        "held act must refuse with owner_probe.closed on resume, got {:?}",
        report.refused
    );
    assert!(
        env.gate
            .store
            .snapshot()
            .get(&marker_key("held-closed"))
            .is_none(),
        "held act closed on resume once original caller's opening ended"
    );
    env.set_mode(bob.id, Mode::NeverAsk);

    // Pause (agent): paused opening Grant closes while ordinary power stands; grant.resume reopens.
    let day = core_decls::schedule::DAY_MS;
    env.owner_set_key(
        core_decls::grant::keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS,
        Value::Int((3 * day) as i64),
    );
    let ava = env.invite_person("Ava", PersonKind::Agent);
    let _ava_ord = env.give(
        None,
        Holder::person(ava.id),
        &[VERB_READ, VERB_PING],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let ava_open = env.give(
        None,
        Holder::person(ava.id),
        &[read_open_power.clone()],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let t0 = env.clock;
    let CallAnswer::Done { output, .. } = env.device_call(&ava, VERB_READ, &(), world_a, None)
    else {
        panic!("ava read before pause");
    };
    assert_eq!(
        postcard::from_bytes::<ReadOut>(&output).expect("out").first,
        OwnerAccess::Named {
            grant: ava_open,
            giver: env.owner_id,
        }
    );
    env.clock = t0 + 2 * day;
    assert!(matches!(
        env.device_call(&ava, VERB_PING, &(), world_a, None),
        CallAnswer::Done { .. }
    ));
    env.clock = t0 + 3 * day + 5_000;
    let CallAnswer::Done { output, .. } = env.device_call(&ava, VERB_READ, &(), world_a, None)
    else {
        panic!("ava read while paused");
    };
    assert_eq!(
        postcard::from_bytes::<ReadOut>(&output).expect("out").first,
        OwnerAccess::Closed,
        "paused agent opening Grant closes while ordinary power stands"
    );
    env.owner_done(Name::new("grant.resume"), &ava_open, vault_place());
    let CallAnswer::Done { output, .. } = env.device_call(&ava, VERB_READ, &(), world_a, None)
    else {
        panic!("ava read after resume");
    };
    assert_eq!(
        postcard::from_bytes::<ReadOut>(&output).expect("out").first,
        OwnerAccess::Named {
            grant: ava_open,
            giver: env.owner_id,
        }
    );

    // 4. Setting-open (`true`) by Owner opens read/write with Setting-opened receipt basis; `false` closes.
    env.owner_set_key(read_key.clone(), Value::Bool(true));
    env.owner_set_key(write_key.clone(), Value::Bool(true));

    let CallAnswer::Done { output, receipt } = env.device_call(&bob, VERB_READ, &(), world_a, None)
    else {
        panic!("bob setting-open read");
    };
    let sr: ReadOut = postcard::from_bytes(&output).expect("read out");
    assert_eq!(sr.first, OwnerAccess::SettingOpen);
    assert_eq!(sr.second, OwnerAccess::SettingOpen);
    assert_eq!(sr.secret.as_deref(), Some("vault-owner-secret"));
    assert_eq!(
        receipt.under,
        vec![bob_ord.0, owner_open_setting_basis(&read_key)],
        "SettingOpen records single Setting-opened basis slot"
    );

    let set_write_call = CallId::of(&[b"bob-setting-write-1"]);
    let set_write_args = postcard::to_allocvec(&WriteArgs {
        tag: "setting-1".into(),
    })
    .expect("args");
    let t_sw = env.next_time();
    let CallAnswer::Done {
        output: sw_bytes,
        receipt: sw_rec,
    } = env.device_call_with_id(
        &bob,
        set_write_call,
        VERB_WRITE,
        set_write_args.clone(),
        world_a,
        None,
        t_sw,
    )
    else {
        panic!("bob setting-open write");
    };
    let sw_out: WriteOut = postcard::from_bytes(&sw_bytes).expect("write out");
    assert_eq!(sw_out.first, OwnerAccess::SettingOpen);
    assert_eq!(sw_out.second, OwnerAccess::SettingOpen);
    assert_eq!(
        sw_rec.under,
        vec![bob_ord.0, owner_open_setting_basis(&write_key)]
    );
    let setting_row = env
        .gate
        .store
        .snapshot()
        .get(&marker_key("setting-1"))
        .expect("setting-open marker row");
    let (raw_set_yes, _) = env.owner_done(
        VERB_CHECK_MADE,
        &CheckMadeArgs {
            tag: "setting-1".into(),
            version: setting_row.version(),
        },
        world_a,
    );
    assert!(postcard::from_bytes::<bool>(&raw_set_yes).expect("bool"));

    // Pack job (`Origin::Job` -> `ProvedActor::Pack`) stays Closed even when Setting key is true!
    env.owner_done(Name::new("grant.resume"), &pack_grant, vault_place());
    let t_job = env.next_time();
    let job_req = CallReq {
        call: CallId::of(&[b"pack-job-read-under-setting-open"]),
        verb: VERB_READ,
        input: ActInput::default().encode(),
        presented: Presented::OneMachine,
        for_whom: None,
        place: world_a,
    };
    let job_origin = core_gate::Origin::Job {
        pack: PACK,
        job: VERB_READ,
        work: Id::of(TEST_P, &[b"job-work"]),
    };
    let CallAnswer::Done {
        output: job_out, ..
    } = core_gate::call::run(&mut env.gate, job_req, job_origin, t_job)
    else {
        panic!("pack job read");
    };
    assert_eq!(
        postcard::from_bytes::<ReadOut>(&job_out)
            .expect("out")
            .first,
        OwnerAccess::Closed,
        "pack job stays Closed even when SettingOpen is true"
    );

    // Ordinary non-opened write row returns false from version_made_by_owner_access.
    assert!(matches!(
        env.device_call(
            &bob,
            VERB_PLAIN_WRITE,
            &WriteArgs {
                tag: "bob-plain".into(),
            },
            world_a,
            None,
        ),
        CallAnswer::Done { .. }
    ));
    let plain_row = env
        .gate
        .store
        .snapshot()
        .get(&marker_key("bob-plain"))
        .expect("bob plain marker");
    let (raw_plain_no, _) = env.owner_done(
        VERB_CHECK_MADE,
        &CheckMadeArgs {
            tag: "bob-plain".into(),
            version: plain_row.version(),
        },
        world_a,
    );
    assert!(
        !postcard::from_bytes::<bool>(&raw_plain_no).expect("bool"),
        "ordinary non-owner-opened write returns false from version_made_by_owner_access"
    );

    // Owner still gets Direct (no extra slot) even when Setting key is true.
    let (raw_owner_r, rec_owner_r) = env.owner_done(VERB_READ, &(), world_a);
    assert_eq!(
        postcard::from_bytes::<ReadOut>(&raw_owner_r)
            .expect("out")
            .first,
        OwnerAccess::Direct
    );
    assert_eq!(rec_owner_r.under, vec![owner_grant.0]);

    // Flipping back to false closes again while ordinary power stands, and withholds kept answer.
    env.owner_set_key(read_key, Value::Bool(false));
    env.owner_set_key(write_key, Value::Bool(false));
    let CallAnswer::Done { output, receipt } = env.device_call(&bob, VERB_READ, &(), world_a, None)
    else {
        panic!("bob read after close");
    };
    assert_eq!(
        postcard::from_bytes::<ReadOut>(&output).expect("out").first,
        OwnerAccess::Closed
    );
    assert_eq!(receipt.under, vec![bob_ord.0]);
    assert!(matches!(
        env.device_call(
            &bob,
            VERB_WRITE,
            &WriteArgs {
                tag: "after-close".into(),
            },
            world_a,
            None,
        ),
        CallAnswer::Refused { refusal, .. } if refusal.word == WORD_CLOSED
    ));
    assert!(
        env.gate
            .store
            .snapshot()
            .get(&marker_key("after-close"))
            .is_none()
    );
    let t_sw_rep = env.next_time();
    let CallAnswer::Done { output: sw_rep, .. } = env.device_call_with_id(
        &bob,
        set_write_call,
        VERB_WRITE,
        set_write_args,
        world_a,
        None,
        t_sw_rep,
    ) else {
        panic!("repeat after setting closed");
    };
    assert!(
        sw_rep.is_empty(),
        "kept answer from SettingOpen withheld once key is set back to false"
    );

    // 5. Unconverted whole-Owner reads keep unchanged response bytes (direct & closed),
    // even if their core owner_open keys are set true or granted.
    let receipts_ask = ReceiptsAsk {
        from: Moment(0),
        to: Moment(u64::MAX),
        after: None,
    };
    let (owner_receipts_before, _) =
        env.owner_done(VERB_VAULT_RECEIPTS, &receipts_ask, vault_place());
    let owner_page: ReceiptsPage =
        postcard::from_bytes(&owner_receipts_before).expect("owner receipts page");
    assert!(!owner_page.receipts.is_empty(), "Owner sees receipts");

    let CallAnswer::Done {
        output: bob_receipts_before,
        ..
    } = env.device_call(
        &bob,
        VERB_VAULT_RECEIPTS,
        &receipts_ask,
        vault_place(),
        None,
    )
    else {
        panic!("bob vault.receipts");
    };
    let bob_page: ReceiptsPage =
        postcard::from_bytes(&bob_receipts_before).expect("bob empty page");
    assert!(bob_page.receipts.is_empty());

    let CallAnswer::Done {
        output: bob_oa_before,
        ..
    } = env.device_call(
        &bob,
        VERB_MEMORY_OWNER_ACCESS,
        &None::<RowKey>,
        vault_place(),
        None,
    )
    else {
        panic!("bob memory.owner_access");
    };
    assert_eq!(
        bob_oa_before,
        postcard::to_allocvec(&Vec::<core_rows::memory::OwnerAccess>::new()).expect("empty")
    );

    let pact_id = core_grant::PactId::of(&[b"no-pact"]);
    let CallAnswer::Done {
        output: bob_pact_before,
        ..
    } = env.device_call(&bob, PACT_SCOPED, &pact_id, vault_place(), None)
    else {
        panic!("bob grant.pact_scoped");
    };

    let vr_key = owner_open_key("vault.receipts").expect("vr key");
    let moa_key = owner_open_key("memory.owner_access").expect("moa key");
    let ps_key = owner_open_key("grant.pact_scoped").expect("ps key");
    env.give(
        None,
        Holder::person(bob.id),
        &[
            setting_key_power(&vr_key).expect("p"),
            setting_key_power(&moa_key).expect("p"),
            setting_key_power(&ps_key).expect("p"),
        ],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    env.owner_set_key(vr_key, Value::Bool(true));
    env.owner_set_key(moa_key, Value::Bool(true));
    env.owner_set_key(ps_key, Value::Bool(true));

    let CallAnswer::Done {
        output: bob_receipts_after,
        ..
    } = env.device_call(
        &bob,
        VERB_VAULT_RECEIPTS,
        &receipts_ask,
        vault_place(),
        None,
    )
    else {
        panic!("bob vault.receipts after");
    };
    let bob_page_after: ReceiptsPage =
        postcard::from_bytes(&bob_receipts_after).expect("bob receipts page after opening");
    assert!(
        !bob_page_after.receipts.is_empty()
            && bob_page_after.receipts.len() >= owner_page.receipts.len(),
        "converted vault.receipts opens for bob under owner_open grant/setting"
    );

    let CallAnswer::Done {
        output: bob_oa_after,
        ..
    } = env.device_call(
        &bob,
        VERB_MEMORY_OWNER_ACCESS,
        &None::<RowKey>,
        vault_place(),
        None,
    )
    else {
        panic!("bob memory.owner_access after");
    };
    assert_eq!(bob_oa_after, bob_oa_before);

    let CallAnswer::Done {
        output: bob_pact_after,
        ..
    } = env.device_call(&bob, PACT_SCOPED, &pact_id, vault_place(), None)
    else {
        panic!("bob grant.pact_scoped after");
    };
    assert_eq!(bob_pact_after, bob_pact_before);
}

impl Env {
    fn check_made(&mut self, tag: &str, version: Id, place: Place) -> bool {
        let (raw, _) = self.owner_done(
            VERB_CHECK_MADE,
            &CheckMadeArgs {
                tag: tag.into(),
                version,
            },
            place,
        );
        postcard::from_bytes::<bool>(&raw).expect("check_made bool")
    }

    /// Commits a synthetic applied receipt for `verb` with an exact `under` basis list writing a
    /// marker row `tag`, then points an existing `KeptCall` at that receipt so both
    /// `version_made_by_owner_access` and `kept_opening_stands` can be exercised directly.
    fn commit_marker_and_rebind_kept(
        &mut self,
        actor: PersonId,
        verb: Name,
        place: Place,
        under: Vec<Id>,
        tag: &str,
        kept_call: CallId,
    ) -> (Receipt, Id) {
        let t1 = self.next_time();
        let synthetic_call =
            CallId::of(&[b"synthetic", tag.as_bytes(), &t1.recording.0.to_le_bytes()]);
        let marker = Draft::of(marker_key(tag), KIND_MARKER, place, &tag.to_string());
        let done = commit_at(
            &mut self.gate,
            CommitPlan {
                header: ActHeader {
                    call: synthetic_call,
                    verb: verb.clone(),
                    actor: Holder::person(actor),
                    for_whom: Holder::person(actor),
                    place,
                    under,
                    origin: Origin::Host,
                    proved: Some(HowProved::OwnKey),
                },
                end: ReceiptEnd::Applied,
                word: None,
                batch: Batch::new().put(marker),
                arrived: Vec::new(),
                acts: Vec::new(),
                clear: Vec::new(),
                keep_answer: None,
            },
            t1,
        )
        .expect("synthetic marker commit");
        let marker_version = self
            .gate
            .store
            .snapshot()
            .get(&marker_key(tag))
            .expect("marker row present")
            .version();

        let call_row_key = RowKey::by_id(TABLE_CALL, kept_call.0);
        let snap = self.gate.store.snapshot();
        let stored_call = snap.get(&call_row_key).expect("kept call row");
        let mut kept = find_call(&snap, &kept_call).expect("kept call decodes");
        kept.receipt = done.receipt.id;
        let rebind_batch = Batch::new()
            .expect(
                call_row_key.clone(),
                Expected::Version(stored_call.version()),
            )
            .put(Draft::of(call_row_key, KIND_CALL, stored_call.place, &kept));
        let t2 = self.next_time();
        commit_at(
            &mut self.gate,
            CommitPlan {
                header: ActHeader {
                    call: CallId::of(&[
                        b"rebind-call",
                        tag.as_bytes(),
                        &t2.recording.0.to_le_bytes(),
                    ]),
                    verb,
                    actor: Holder::person(self.owner_id),
                    for_whom: Holder::person(self.owner_id),
                    place,
                    under: Vec::new(),
                    origin: Origin::Host,
                    proved: Some(HowProved::OwnKey),
                },
                end: ReceiptEnd::Applied,
                word: None,
                batch: rebind_batch,
                arrived: Vec::new(),
                acts: Vec::new(),
                clear: Vec::new(),
                keep_answer: None,
            },
            t2,
        )
        .expect("rebind kept call");
        (done.receipt, marker_version)
    }
}

#[test]
fn non_grant_ordinary_basis_with_named_grant_len_1() {
    let mut env = Env::new();
    let world_a = world("ng-world-a");
    let bob = env.invite_person("Bob", PersonKind::Human);
    let carol = env.invite_person("Carol", PersonKind::Human);
    env.set_mode(bob.id, Mode::NeverAsk);
    env.set_mode(carol.id, Mode::NeverAsk);

    let write_open_key = owner_open_key(VERB_WRITE.as_str()).expect("write open key");
    let write_open_power = setting_key_power(&write_open_key).expect("write open power");
    env.give(
        None,
        Holder::person(bob.id),
        &[VERB_WRITE],
        Reach::Vault,
        GrantKind::Ordinary,
    );

    // Part 1: non-Grant ordinary basis + Named Grant (under.len() == 1), then revoke Named Grant.
    let g_ann = env.give(
        None,
        Holder::person(bob.id),
        &[write_open_power.clone()],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let call_revoke = CallId::of(&[b"ng-revoke-call"]);
    let args_revoke = postcard::to_allocvec(&WriteArgs {
        tag: "ng-revoke-orig".into(),
    })
    .expect("args");
    let t_orig = env.next_time();
    let CallAnswer::Done {
        output: kept_revoke,
        ..
    } = env.device_call_with_id(
        &bob,
        call_revoke,
        VERB_WRITE,
        args_revoke.clone(),
        world_a,
        None,
        t_orig,
    )
    else {
        panic!("bob initial named write");
    };
    assert!(!kept_revoke.is_empty());

    let (rec_revoke, ver_revoke) = env.commit_marker_and_rebind_kept(
        bob.id,
        VERB_WRITE,
        world_a,
        vec![g_ann.0],
        "ng-revoke",
        call_revoke,
    );
    assert_eq!(rec_revoke.under, vec![g_ann.0]);
    assert_eq!(rec_revoke.under.len(), 1);
    assert!(
        env.check_made("ng-revoke", ver_revoke, world_a),
        "non-Grant ordinary basis + Named Grant (len 1) must report true"
    );

    let t_rep1 = env.next_time();
    let CallAnswer::Done { output: rep1, .. } = env.device_call_with_id(
        &bob,
        call_revoke,
        VERB_WRITE,
        args_revoke.clone(),
        world_a,
        None,
        t_rep1,
    ) else {
        panic!("repeat while g_ann live");
    };
    assert_eq!(
        rep1, kept_revoke,
        "retained answer served while Named Grant still stands"
    );

    env.take_back(g_ann);
    let t_rep2 = env.next_time();
    let CallAnswer::Done { output: rep2, .. } = env.device_call_with_id(
        &bob,
        call_revoke,
        VERB_WRITE,
        args_revoke,
        world_a,
        None,
        t_rep2,
    ) else {
        panic!("repeat after g_ann revoked");
    };
    assert!(
        rep2.is_empty(),
        "revoking Named Grant must withhold retained answer even when receipt.under.len() == 1"
    );
    assert!(
        env.check_made("ng-revoke", ver_revoke, world_a),
        "version_made_by_owner_access stays true after Named Grant is revoked"
    );

    // Part 2: non-Grant ordinary basis + Named Grant (under.len() == 1), then demote Owner giver.
    let carol_owner = env.make_owner(carol.id);
    let g_carol = env.give(
        Some(&carol),
        Holder::person(bob.id),
        &[write_open_power],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let call_demote = CallId::of(&[b"ng-demote-call"]);
    let args_demote = postcard::to_allocvec(&WriteArgs {
        tag: "ng-demote-orig".into(),
    })
    .expect("args");
    let t_orig2 = env.next_time();
    let CallAnswer::Done {
        output: kept_demote,
        ..
    } = env.device_call_with_id(
        &bob,
        call_demote,
        VERB_WRITE,
        args_demote.clone(),
        world_a,
        None,
        t_orig2,
    )
    else {
        panic!("bob initial carol-named write");
    };
    assert!(!kept_demote.is_empty());

    let (rec_demote, ver_demote) = env.commit_marker_and_rebind_kept(
        bob.id,
        VERB_WRITE,
        world_a,
        vec![g_carol.0],
        "ng-demote",
        call_demote,
    );
    assert_eq!(rec_demote.under, vec![g_carol.0]);
    assert!(
        env.check_made("ng-demote", ver_demote, world_a),
        "non-Grant ordinary basis + Carol Named Grant (len 1) must return true"
    );

    env.take_back(carol_owner);
    let t_rep3 = env.next_time();
    let CallAnswer::Done { output: rep3, .. } = env.device_call_with_id(
        &bob,
        call_demote,
        VERB_WRITE,
        args_demote,
        world_a,
        None,
        t_rep3,
    ) else {
        panic!("repeat after carol demoted");
    };
    assert!(
        rep3.is_empty(),
        "demoting Owner giver must withhold retained answer even when receipt.under.len() == 1"
    );
    assert!(
        env.check_made("ng-demote", ver_demote, world_a),
        "version_made_by_owner_access stays true after Owner giver is demoted"
    );
}

#[test]
fn two_ordinary_grants_without_owner_opening_not_treated_as_owner_access() {
    let mut env = Env::new();
    let world_a = world("ord2-world-a");
    let bob = env.invite_person("Bob", PersonKind::Human);
    let carol = env.invite_person("Carol", PersonKind::Human);
    env.set_mode(bob.id, Mode::NeverAsk);
    env.set_mode(carol.id, Mode::NeverAsk);

    let write_open_key = owner_open_key(VERB_WRITE.as_str()).expect("write open key");
    let write_open_power = setting_key_power(&write_open_key).expect("write open power");
    let g_ord_1 = env.give(
        None,
        Holder::person(bob.id),
        &[VERB_WRITE],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let g_ord_2 = env.give(
        None,
        Holder::person(bob.id),
        &[VERB_READ],
        Reach::Vault,
        GrantKind::Ordinary,
    );

    // Pre-promotion Grant carrying setting.key.<K> from non-Owner Carol must NOT count.
    env.give(
        None,
        Holder::person(carol.id),
        &[powers::GIVE, write_open_power.clone()],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let g_non_owner_key = env.give(
        Some(&carol),
        Holder::person(bob.id),
        &[write_open_power],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let _carol_owner = env.make_owner(carol.id);

    // Briefly open Setting key so Bob can record a real KeptCall for VERB_WRITE, then close it.
    env.owner_set_key(write_open_key.clone(), Value::Bool(true));
    let call_two_ord = CallId::of(&[b"two-ord-grants-call"]);
    let args_two_ord = postcard::to_allocvec(&WriteArgs {
        tag: "two-ord-orig".into(),
    })
    .expect("args");
    let t_orig = env.next_time();
    let CallAnswer::Done {
        output: kept_bytes, ..
    } = env.device_call_with_id(
        &bob,
        call_two_ord,
        VERB_WRITE,
        args_two_ord.clone(),
        world_a,
        None,
        t_orig,
    )
    else {
        panic!("bob seed write");
    };
    assert!(!kept_bytes.is_empty());
    env.owner_set_key(write_open_key, Value::Bool(false));

    // Rebind to a receipt carrying 2 ordinary Grants (no Owner opening).
    let (rec_two_ord, ver_two_ord) = env.commit_marker_and_rebind_kept(
        bob.id,
        VERB_WRITE,
        world_a,
        vec![g_ord_1.0, g_ord_2.0],
        "two-ord-grants",
        call_two_ord,
    );
    assert_eq!(rec_two_ord.under, vec![g_ord_1.0, g_ord_2.0]);
    assert!(
        !env.check_made("two-ord-grants", ver_two_ord, world_a),
        "2+ ordinary Grants without Owner opening must return version_made_by_owner_access == false"
    );

    let t_rep = env.next_time();
    let CallAnswer::Done { output: rep, .. } = env.device_call_with_id(
        &bob,
        call_two_ord,
        VERB_WRITE,
        args_two_ord.clone(),
        world_a,
        None,
        t_rep,
    ) else {
        panic!("repeat of non-Owner 2-grant call");
    };
    assert_eq!(
        rep, kept_bytes,
        "retained non-Owner kept answer with 2+ ordinary Grants must NOT be wrongly withheld"
    );

    // Pre-promotion non-Owner Grant carrying setting.key.<K> in under.last() returns false.
    let (rec_non_owner, ver_non_owner) = env.commit_marker_and_rebind_kept(
        bob.id,
        VERB_WRITE,
        world_a,
        vec![g_ord_1.0, g_non_owner_key.0],
        "non-owner-key-grant",
        call_two_ord,
    );
    assert_eq!(rec_non_owner.under, vec![g_ord_1.0, g_non_owner_key.0]);
    assert!(
        !env.check_made("non-owner-key-grant", ver_non_owner, world_a),
        "non-Owner Grant carrying setting.key.<K> must return false even after giver promotion"
    );
    let t_rep2 = env.next_time();
    let CallAnswer::Done { output: rep2, .. } = env.device_call_with_id(
        &bob,
        call_two_ord,
        VERB_WRITE,
        args_two_ord,
        world_a,
        None,
        t_rep2,
    ) else {
        panic!("repeat of non-Owner-provenance call");
    };
    assert_eq!(
        rep2, kept_bytes,
        "retained answer for non-Owner-provenance Grant must NOT be withheld"
    );
}

#[test]
fn owner_calling_non_owner_open_verb_returns_false_from_version_made_by_owner_access() {
    let mut env = Env::new();
    let world_a = world("owner-plain-world");

    let (_, plain_rec) = env.owner_done(
        VERB_PLAIN_WRITE,
        &WriteArgs {
            tag: "owner-plain".into(),
        },
        world_a,
    );
    assert_eq!(plain_rec.verb, VERB_PLAIN_WRITE);
    let plain_ver = env
        .gate
        .store
        .snapshot()
        .get(&marker_key("owner-plain"))
        .expect("owner plain marker")
        .version();
    assert!(
        !env.check_made("owner-plain", plain_ver, world_a),
        "Owner calling non-owner_open verb must return version_made_by_owner_access == false"
    );

    // Positive control: Owner calling a verb with a declared valid owner_open key returns true.
    env.owner_done(
        VERB_WRITE,
        &WriteArgs {
            tag: "owner-opened".into(),
        },
        world_a,
    );
    let opened_ver = env
        .gate
        .store
        .snapshot()
        .get(&marker_key("owner-opened"))
        .expect("owner opened marker")
        .version();
    assert!(
        env.check_made("owner-opened", opened_ver, world_a),
        "Owner calling owner_open-keyed verb returns version_made_by_owner_access == true"
    );
}
