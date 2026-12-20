//! End-to-end Gate tests for Objective 20 row `owner-key-resume`:
//! opening `grant.resume` via `CoreFacts::owner_access()` and risky Setting key
//! `grant.owner_open.resume` (Direct, Named Owner Grant, SettingOpen, Closed), while
//! requiring a live opening separate from a paused target, forbidding self-authority
//! restoration, preserving Grant content and ends, and enforcing sibling key separation,
//! nested call isolation, held revocation, and reopen persistence.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_checkin::{
    Author, Mode, ModeRow, ProofKind, Reply, Subject, Whom,
    classes::{REVERSIBLE_WORK, WIDEN_OTHERS_GRANT},
};
use core_decls::grant::{
    EndChoice, GrantId, GrantKind, Holder, OwnerAccess, Reach,
    keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS, owner_open_key, owner_open_setting_basis,
    pack_holder, powers,
};
use core_decls::setting::{
    CompareRule, PlaceKind, SetBy, SlotValue, Value, ValueInForce, ValueType,
};
use core_gate::call::{HandedValue, invitee::accept_on_own_proof};
use core_gate::commit::read_receipt;
use core_gate::core_body::part_b::{
    checkin::{AnswerArgs, ModeChange, OpenAskSeen},
    grant::{RESUME, Shown},
    grant_hosted_guests::HOSTED_GUESTS,
    machine::NAME_AGENT,
    people::{InviteArgs, Invited},
};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::tick::TickBudget;
use core_gate::{CallAnswer, CallId, CallReq, Gate, Origin, Ports, Receipt, ReceiptEnd, Times};
use core_grant::access::last_use_of;
use core_grant::fold::{Give, TakeBack};
use core_grant::judge::{
    OwnerAccessIn, is_owner, is_owner_grant, owner_access, owners, setting_key_power,
};
use core_grant::{GrantState, RoleTable, default_role_table};
use core_machine::{MachineId, acts::AgentNamed};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, Version,
};
use core_people::{PersonId, PersonKind, Presented};
use core_rows::scope::{Moment, Place};
use core_rows::store::View;
use core_scope::ParentChain;
use core_secret::{KeyHandle, Keystore};
use core_setting::SettingPlace;
use core_vault::SignedAct;
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::Arc;

const PACK: Name = Name::new("resume_probe");
const VERB_PING: Name = Name::new("resume_probe.ping");
const VERB_NESTED_RESUME: Name = Name::new("resume_probe.nested_resume");
const EFFECT_PROBE: Name = Name::new("resume_probe.touch");
const WORD_UNKNOWN: Name = Name::new("resume_probe.unknown");
const TEST_P: Purpose = Purpose::new("test.owner_key_resume");
const DAY_MS: u64 = core_decls::schedule::DAY_MS;
const PAUSE_MS: u64 = 3 * DAY_MS;

fn resume_key() -> Name {
    owner_open_key(RESUME.as_str()).expect("grant.owner_open.resume key")
}

fn resume_open_power() -> Name {
    setting_key_power(&resume_key()).expect("setting.key.grant.owner_open.resume")
}

fn sibling_key() -> Name {
    owner_open_key(HOSTED_GUESTS.as_str()).expect("grant.owner_open.hosted_guests key")
}

fn sibling_open_power() -> Name {
    setting_key_power(&sibling_key()).expect("setting.key.grant.owner_open.hosted_guests")
}

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn unknown_grant_id(tag: &[u8]) -> GrantId {
    GrantId::of(&[b"unknown-grant", tag])
}

fn probe_decl() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.effects.push(EffectDecl {
        name: EFFECT_PROBE,
        guarded: false,
    });
    d.words.error_words.push(WORD_UNKNOWN);
    d.verbs = vec![
        VerbDecl::read(
            VERB_PING,
            Name::new("resume_probe.unit"),
            Name::new("resume_probe.pong"),
        ),
        VerbDecl::write(
            VERB_NESTED_RESUME,
            Name::new("resume_probe.grant_id"),
            Name::new("resume_probe.unit"),
            REVERSIBLE_WORK,
            Undo::OneWay,
            &[EFFECT_PROBE],
        ),
    ];
    d.jobs.push(core_decls::schedule::JobDecl::new(
        VERB_PING,
        core_decls::schedule::When::Deadline,
    ));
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
        let frame: ActInput = postcard::from_bytes(input).expect("frame decodes");
        if *name == VERB_PING {
            return Ok(Answer {
                output: b"pong".to_vec(),
                ..Answer::default()
            });
        }
        if *name == VERB_NESTED_RESUME {
            let inner = ActInput {
                args: frame.args,
                ..ActInput::default()
            }
            .encode();
            return match core.call_verb(&RESUME, &inner) {
                InnerCall::Done(output) => Ok(Answer {
                    output,
                    ..Answer::default()
                }),
                InnerCall::Refused(refusal) => Err(refusal),
                other => panic!("unexpected nested grant.resume answer: {other:?}"),
            };
        }
        Err(Refusal::new(WORD_UNKNOWN, "unknown probe verb"))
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
    dir: tempfile::TempDir,
    gate: Gate,
    owner_id: PersonId,
    owner_grant: GrantId,
    clock: u64,
}

impl Env {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let decl = probe_decl();
        let gate = Self::open_in(&dir, &decl, 1_000);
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
            dir,
            gate,
            owner_id,
            owner_grant,
            clock: 1_100,
        };
        env.owner_done_raw(Name::new("pack.install"), decl.encode(), vault_place());
        let report = env.tick();
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        env.owner_set_key(
            AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS,
            Value::Int(PAUSE_MS as i64),
        );
        env
    }

    fn open_in(dir: &tempfile::TempDir, decl: &Declaration, ms: u64) -> Gate {
        let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(ProbeBody(decl.pin()));
        let keys = dir.path().join("keys");
        Gate::open(OpenArgs {
            store: StoreAt::Folder(dir.path().join("vault")),
            keystore: Keystore::open(&keys).expect("keystore opens"),
            compiled: vec![decl.clone()],
            bodies: vec![body],
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Nora".into(),
            times: at(ms),
        })
        .unwrap_or_else(|r| panic!("Gate::open failed: {r}"))
    }

    fn reopen(&mut self) {
        self.clock += 100;
        let decl = probe_decl();
        let placeholder = tempfile::tempdir().expect("placeholder");
        let old = std::mem::replace(
            &mut self.gate,
            Self::open_in(&placeholder, &decl, self.clock),
        );
        drop(old);
        self.gate = Self::open_in(&self.dir, &decl, self.clock);
    }

    fn next_time(&mut self) -> Times {
        self.clock += 100;
        at(self.clock)
    }

    fn advance_ms(&mut self, delta: u64) {
        self.clock += delta;
    }

    fn tick(&mut self) -> core_gate::tick::TickReport {
        let t = self.next_time();
        self.gate.tick(t, TickBudget::default())
    }

    fn req(
        &self,
        call: CallId,
        verb: Name,
        args: Vec<u8>,
        place: Place,
        for_whom: Option<Holder>,
        presented: Presented,
    ) -> CallReq {
        CallReq {
            call,
            verb,
            input: ActInput {
                args,
                ..ActInput::default()
            }
            .encode(),
            presented,
            for_whom,
            place,
        }
    }

    fn owner_call_raw(
        &mut self,
        verb: Name,
        args: Vec<u8>,
        place: Place,
        for_whom: Option<Holder>,
    ) -> (Times, CallAnswer) {
        let t = self.next_time();
        let call = CallId::of(&[
            b"owner",
            verb.as_str().as_bytes(),
            &t.recording.0.to_le_bytes(),
        ]);
        let presented = self
            .gate
            .present_signing_key(call, t)
            .unwrap_or(Presented::OneMachine);
        let req = self.req(call, verb, args, place, for_whom, presented);
        (t, self.gate.call(req, t))
    }

    fn owner_call<A: Serialize>(
        &mut self,
        verb: Name,
        args: &A,
        place: Place,
    ) -> (Times, CallAnswer) {
        let bytes = postcard::to_allocvec(args).expect("encodes");
        self.owner_call_raw(verb, bytes, place, None)
    }

    fn owner_done_raw(&mut self, verb: Name, args: Vec<u8>, place: Place) -> (Vec<u8>, Receipt) {
        let (_, ans) = self.owner_call_raw(verb.clone(), args, place, None);
        expect_done(ans, verb.as_str())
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
        let presented = who.present(&self.gate, call, t);
        let mut req = self.req(call, verb, args, place, for_whom, presented);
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
    ) -> (Times, CallId, CallAnswer) {
        let t = self.next_time();
        let call = CallId::of(&[
            who.id.0.as_bytes(),
            verb.as_str().as_bytes(),
            &t.recording.0.to_le_bytes(),
        ]);
        let bytes = postcard::to_allocvec(args).expect("encodes");
        let ans = self.device_call_with_id(who, call, verb, bytes, place, for_whom, t);
        (t, call, ans)
    }

    fn pack_job_ping(&mut self, tag: &str) -> CallAnswer {
        let t = self.next_time();
        let req = CallReq {
            call: CallId::of(&[b"pack-job", tag.as_bytes(), &t.recording.0.to_le_bytes()]),
            verb: VERB_PING,
            input: ActInput::default().encode(),
            presented: Presented::OneMachine,
            for_whom: None,
            place: vault_place(),
        };
        let origin = Origin::Job {
            pack: PACK,
            job: VERB_PING,
            work: Id::of(TEST_P, &[b"job-work", tag.as_bytes()]),
        };
        core_gate::call::run(&mut self.gate, req, origin, t)
    }

    fn invite_person(&mut self, label: &str, kind: PersonKind) -> Device {
        let invite = InviteArgs {
            kind,
            label: label.into(),
            lasts: DAY_MS,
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

    fn name_agent_here(&mut self, agent: PersonId) {
        let args = AgentNamed {
            agent,
            machine: MachineId(self.gate.machine()),
            moved_from: None,
        };
        let (_, ans) = self.owner_call(NAME_AGENT, &args, vault_place());
        match ans {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { .. } => self.confirm_one_open_ask(),
            other => panic!("unexpected machine.name_agent: {other:?}"),
        }
    }

    fn set_class_mode(&mut self, person: PersonId, class: Name, mode: Mode) {
        let whom = Whom::Person(person);
        let author = Author::PolicyHolder(self.owner_id);
        let about = Subject::Class(class);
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

    fn set_reversible_mode(&mut self, person: PersonId, mode: Mode) {
        self.set_class_mode(person, REVERSIBLE_WORK, mode);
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
        let receipt = match giver {
            None => {
                self.owner_done(Name::new("grant.give"), &give, vault_place())
                    .1
            }
            Some(dev) => self.device_give(dev, &give),
        };
        match receipt.acts.first() {
            Some(act_id) => GrantId::of(&[&act_id.0.to_stored()]),
            None => GrantId::of(&[&receipt.call.0.to_stored()]),
        }
    }

    fn device_give(&mut self, dev: &Device, give: &Give) -> Receipt {
        let bytes = postcard::to_allocvec(give).expect("encodes");
        let t = self.next_time();
        let call = CallId::of(&[
            dev.id.0.as_bytes(),
            b"grant.give",
            &t.recording.0.to_le_bytes(),
        ]);
        match self.device_call_with_id(
            dev,
            call,
            Name::new("grant.give"),
            bytes.clone(),
            vault_place(),
            None,
            t,
        ) {
            CallAnswer::Done { receipt, .. } => receipt,
            CallAnswer::Held { .. } => {
                self.approve_one_open_ask_no_tick();
                let t2 = self.next_time();
                let receipt = match self.device_call_with_id(
                    dev,
                    call,
                    Name::new("grant.give"),
                    bytes,
                    vault_place(),
                    None,
                    t2,
                ) {
                    CallAnswer::Done { receipt, .. } => receipt,
                    other => panic!("expected resumed grant.give Done, got {other:?}"),
                };
                let _ = self.tick();
                receipt
            }
            other => panic!("expected grant.give Done or Held, got {other:?}"),
        }
    }

    fn take_back(&mut self, grant: GrantId) {
        self.owner_done(
            Name::new("grant.take_back"),
            &TakeBack { grant },
            vault_place(),
        );
    }

    fn owner_set_key(&mut self, key: Name, value: Value) {
        let slot = SlotValue {
            key,
            place: SettingPlace::Vault,
            value,
        };
        let (_, ans) = self.owner_call(Name::new("setting.set"), &slot, vault_place());
        match ans {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { .. } => self.confirm_one_open_ask(),
            other => panic!("unexpected setting.set: {other:?}"),
        }
    }

    fn setting_read(&mut self, key: &Name) -> ValueInForce {
        let (raw, _) = self.owner_done(Name::new("setting.read"), key, vault_place());
        postcard::from_bytes(&raw).expect("setting.read decodes ValueInForce")
    }

    fn grant_show_owner(&mut self) -> Shown {
        let (raw, _) = self.owner_done(Name::new("grant.show"), &(), vault_place());
        postcard::from_bytes(&raw).expect("grant.show decodes Shown")
    }

    fn grant_show_device(&mut self, who: &Device) -> Shown {
        let (_, _, ans) = self.device_call(who, Name::new("grant.show"), &(), vault_place(), None);
        let (raw, _) = expect_done(ans, "device grant.show");
        postcard::from_bytes(&raw).expect("grant.show decodes Shown")
    }

    fn last_use(&self, grant: GrantId) -> Option<Moment> {
        last_use_of(&self.gate.store.snapshot(), &grant)
    }

    fn stored_receipt(&self, id: core_gate::ReceiptId) -> Receipt {
        read_receipt(&self.gate.store.snapshot(), &id).expect("stored receipt readable")
    }

    fn approve_one_open_ask_no_tick(&mut self) {
        let (raw, _) = self.owner_done(Name::new("checkin.open_asks"), &(), vault_place());
        let asks: Vec<OpenAskSeen> = postcard::from_bytes(&raw).expect("open asks");
        assert_eq!(asks.len(), 1, "expected one open ask, got {asks:?}");
        let ans = AnswerArgs {
            ask: asks[0].ask,
            reply: Reply::ApproveOnce,
            proof: ProofKind::HolderKey,
            effect: asks[0].effect,
        };
        self.owner_done(Name::new("checkin.answer"), &ans, vault_place());
    }

    fn confirm_one_open_ask(&mut self) {
        self.approve_one_open_ask_no_tick();
        let report = self.tick();
        assert!(report.refused.is_empty(), "{:?}", report.refused);
    }

    fn new_paused_agent_target(&mut self, label: &str) -> (Device, GrantId) {
        let agent = self.invite_person(label, PersonKind::Agent);
        self.name_agent_here(agent.id);
        let ping_grant = self.give(
            None,
            Holder::person(agent.id),
            &[VERB_PING],
            Reach::Vault,
            GrantKind::Ordinary,
        );
        self.advance_ms(PAUSE_MS + 5_000);
        let (_, _, paused_ans) = self.device_call(&agent, VERB_PING, &(), vault_place(), None);
        expect_refused(
            paused_ans,
            &core_grant::words::PAUSED,
            "target agent paused",
        );
        (agent, ping_grant)
    }

    fn new_paused_pack_grant(&mut self) -> GrantId {
        let grant = self.give(
            None,
            pack_holder(&PACK),
            &[VERB_PING],
            Reach::Vault,
            GrantKind::Ordinary,
        );
        self.advance_ms(PAUSE_MS + 5_000);
        expect_refused(
            self.pack_job_ping("paused-check"),
            &core_grant::words::PAUSED,
            "target pack grant paused",
        );
        grant
    }
}

fn expect_done(ans: CallAnswer, ctx: &str) -> (Vec<u8>, Receipt) {
    match ans {
        CallAnswer::Done { output, receipt } => (output, receipt),
        other => panic!("{ctx}: expected Done, got {other:?}"),
    }
}

fn expect_refused(ans: CallAnswer, expected_word: &Name, ctx: &str) -> (Refusal, Option<Receipt>) {
    match ans {
        CallAnswer::Refused { refusal, receipt } => {
            assert_eq!(
                &refusal.word, expected_word,
                "{ctx}: expected {expected_word}, got {refusal:?}"
            );
            (refusal, receipt)
        }
        other => panic!("{ctx}: expected Refused({expected_word}), got {other:?}"),
    }
}

fn grant_entry(shown: &Shown, id: GrantId) -> (core_grant::Grant, GrantState) {
    shown
        .grants
        .iter()
        .find(|(g, _)| g.id == id)
        .cloned()
        .expect("grant present in grant.show")
}

fn check_catalogue_and_seam(env: &mut Env) {
    let key = resume_key();
    assert_eq!(key, Name::new("grant.owner_open.resume"));
    let decl = env
        .gate
        .tables
        .keys
        .get(&key)
        .expect("grant.owner_open.resume registered");
    assert_eq!(decl.value_type, ValueType::Bool);
    assert_eq!(decl.default, Value::Bool(false));
    assert_eq!(decl.strictest, Value::Bool(false));
    assert_eq!(decl.rule, CompareRule::FalseIsStricter);
    assert_eq!(decl.set_by, SetBy::Risky);
    assert_eq!(decl.places, [PlaceKind::Vault]);

    let in_force = env.setting_read(&key);
    assert_eq!(in_force.value, Value::Bool(false));

    let power = resume_open_power();
    let roles_table = RoleTable::read(&default_role_table()).expect("default role table");
    for role in roles_table.roles() {
        let powers_of_role = roles_table.powers_of(role).expect("role powers");
        assert!(
            !powers_of_role.contains(&power),
            "no default role may hold {power}"
        );
    }

    // Verify core_grant::judge::owner_access standing-edge variants directly.
    let chain = ParentChain::alone(vault_place());
    let now = Moment(env.clock);
    let pause_after = Value::Int(PAUSE_MS as i64);
    let direct_in = OwnerAccessIn {
        caller: Some(env.owner_id),
        direct_eligible: true,
        verb: &RESUME,
        at: &Reach::Vault,
        grants: &env.gate.folded.grant,
        people: &env.gate.folded.people,
        chain: &chain,
        authority_now: now,
        recording_now: now,
        pause_after: &pause_after,
        setting_open: false,
    };
    assert_eq!(
        owner_access(&direct_in, |id| env.last_use(*id)),
        OwnerAccess::Direct
    );

    let probe = env.invite_person("SeamProbe", PersonKind::Agent);
    let probe_open = env.give(
        None,
        Holder::person(probe.id),
        &[power],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let probe_at = Moment(env.clock);
    let named_in = OwnerAccessIn {
        caller: Some(probe.id),
        direct_eligible: true,
        verb: &RESUME,
        at: &Reach::Vault,
        grants: &env.gate.folded.grant,
        people: &env.gate.folded.people,
        chain: &chain,
        authority_now: probe_at,
        recording_now: probe_at,
        pause_after: &pause_after,
        setting_open: false,
    };
    assert_eq!(
        owner_access(&named_in, |id| env.last_use(*id)),
        OwnerAccess::Named {
            grant: probe_open,
            giver: env.owner_id,
        }
    );
    let paused_in = OwnerAccessIn {
        recording_now: Moment(probe_at.0 + PAUSE_MS + 1_000),
        ..named_in
    };
    assert_eq!(
        owner_access(&paused_in, |id| env.last_use(*id)),
        OwnerAccess::Closed,
        "paused opening Grant must evaluate Closed"
    );
    let setting_in = OwnerAccessIn {
        setting_open: true,
        ..paused_in
    };
    assert_eq!(
        owner_access(&setting_in, |id| env.last_use(*id)),
        OwnerAccess::SettingOpen
    );
    env.take_back(probe_open);
}

fn check_owner_direct(env: &mut Env) {
    // 1. Owner direct -> resumes paused agent Grant and paused pack Grant with no named slot.
    let (agent, agent_grant) = env.new_paused_agent_target("DirectTargetAgent");
    let before = grant_entry(&env.grant_show_owner(), agent_grant);
    let (t, ans) = env.owner_call(RESUME, &agent_grant, vault_place());
    let (out, receipt) = expect_done(ans, "owner direct resume agent");
    assert!(out.is_empty());
    assert_eq!(env.last_use(agent_grant), Some(t.recording));
    assert_eq!(receipt.actor, Holder::person(env.owner_id));
    assert_eq!(receipt.verb, RESUME);
    assert_eq!(receipt.end, ReceiptEnd::Applied);
    assert_eq!(receipt.under, vec![env.owner_grant.0]);
    assert_eq!(env.stored_receipt(receipt.id), receipt);
    assert_eq!(grant_entry(&env.grant_show_owner(), agent_grant), before);
    let (_, _, use_ans) = env.device_call(&agent, VERB_PING, &(), vault_place(), None);
    let (pong, _) = expect_done(use_ans, "agent works after owner resume");
    assert_eq!(pong, b"pong");

    let pack_grant = env.new_paused_pack_grant();
    let (t_pack, ans_pack) = env.owner_call(RESUME, &pack_grant, vault_place());
    let (_, rec_pack) = expect_done(ans_pack, "owner direct resume pack");
    assert_eq!(env.last_use(pack_grant), Some(t_pack.recording));
    assert_eq!(rec_pack.under, vec![env.owner_grant.0]);
    let (pong_pack, _) = expect_done(
        env.pack_job_ping("after-owner"),
        "pack works after owner resume",
    );
    assert_eq!(pong_pack, b"pong");
    env.take_back(pack_grant);

    // Unknown GrantId while open -> UNKNOWN_GRANT.
    let (_, unk_ans) = env.owner_call(RESUME, &unknown_grant_id(b"owner"), vault_place());
    let (_, unk_rec) = expect_refused(unk_ans, &core_grant::words::UNKNOWN_GRANT, "owner unknown");
    assert_eq!(unk_rec.expect("refused receipt").end, ReceiptEnd::Refused);

    // Owner cannot resume Owner's own Grant.
    let (_, self_ans) = env.owner_call(RESUME, &env.owner_grant.clone(), vault_place());
    expect_refused(
        self_ans,
        &core_grant::words::OWN_WIDENING,
        "owner self resume",
    );
}

#[derive(Clone, Copy)]
enum TargetKind {
    Agent,
    Pack,
}

fn check_public_matrix_and_setting_open(env: &mut Env) {
    let bram = env.invite_person("Bram", PersonKind::Human);
    env.set_reversible_mode(bram.id, Mode::NeverAsk);
    let bram_ord = env.give(
        None,
        Holder::person(bram.id),
        &[RESUME, powers::READ],
        Reach::Vault,
        GrantKind::Ordinary,
    );

    let cora = env.invite_person("Cora", PersonKind::Agent);
    env.name_agent_here(cora.id);
    env.set_reversible_mode(cora.id, Mode::NeverAsk);
    let cora_ord = env.give(
        None,
        Holder::person(cora.id),
        &[RESUME, powers::READ],
        Reach::Vault,
        GrantKind::Ordinary,
    );

    // Non-Owner with Named opening Grant but WITHOUT ordinary `grant.resume` power -> MISSING_POWER.
    let no_ord = env.invite_person("NoOrd", PersonKind::Human);
    env.set_reversible_mode(no_ord.id, Mode::NeverAsk);
    let no_ord_open = env.give(
        None,
        Holder::person(no_ord.id),
        &[resume_open_power()],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let (_, paused_for_no_ord) = env.new_paused_agent_target("NoOrdTarget");
    let before_no_ord = env.last_use(paused_for_no_ord);
    let (_, _, ans_no_ord) =
        env.device_call(&no_ord, RESUME, &paused_for_no_ord, vault_place(), None);
    expect_refused(
        ans_no_ord,
        &core_grant::words::MISSING_POWER,
        "opening does not bypass ordinary verb power",
    );
    assert_eq!(env.last_use(paused_for_no_ord), before_no_ord);
    env.take_back(no_ord_open);

    // 2. Closed matrix: both Human Bram and Agent Cora with ordinary `grant.resume`, no K ->
    //    exact NOT_AN_OWNER_KEY on paused agent target, paused pack target, AND unknown target;
    //    no last-use change and no opening leak in reply words.
    let (closed_agent, closed_agent_grant) = env.new_paused_agent_target("ClosedTargetAgent");
    let closed_pack_grant = env.new_paused_pack_grant();
    // Keep Cora's ordinary grant fresh so Cora's call reaches the Owner-access check.
    env.owner_done(RESUME, &cora_ord, vault_place());

    for (label, caller) in [("human-bram", &bram), ("agent-cora", &cora)] {
        let before_agent = env.last_use(closed_agent_grant);
        let (_, _, ans_a) =
            env.device_call(caller, RESUME, &closed_agent_grant, vault_place(), None);
        let (ref_a, rec_a) = expect_refused(
            ans_a,
            &core_people::words::NOT_AN_OWNER_KEY,
            &format!("{label} closed on agent target"),
        );
        assert!(!ref_a.why.contains("setting.key."));
        assert_eq!(rec_a.expect("refused receipt").end, ReceiptEnd::Refused);
        assert_eq!(env.last_use(closed_agent_grant), before_agent);

        let before_pack = env.last_use(closed_pack_grant);
        let (_, _, ans_p) =
            env.device_call(caller, RESUME, &closed_pack_grant, vault_place(), None);
        let (ref_p, _) = expect_refused(
            ans_p,
            &core_people::words::NOT_AN_OWNER_KEY,
            &format!("{label} closed on pack target"),
        );
        assert_eq!(ref_p.word, ref_a.word);
        assert_eq!(env.last_use(closed_pack_grant), before_pack);

        let unknown = unknown_grant_id(label.as_bytes());
        let before_unknown = env.last_use(unknown);
        let (_, _, ans_u) = env.device_call(caller, RESUME, &unknown, vault_place(), None);
        let (ref_u, _) = expect_refused(
            ans_u,
            &core_people::words::NOT_AN_OWNER_KEY,
            &format!("{label} closed on unknown target"),
        );
        assert_eq!(ref_u.word, ref_a.word);
        assert_eq!(ref_u.why, ref_a.why);
        assert_eq!(env.last_use(unknown), before_unknown);
    }
    let (_, _, still_paused) = env.device_call(&closed_agent, VERB_PING, &(), vault_place(), None);
    expect_refused(
        still_paused,
        &core_grant::words::PAUSED,
        "agent still paused",
    );
    env.take_back(closed_pack_grant);

    // 3. Named direct Owner Grant matrix: table-driven across (Human, Agent) x (Agent target, Pack target).
    let bram_open = env.give(
        None,
        Holder::person(bram.id),
        &[resume_open_power()],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let cora_open = env.give(
        None,
        Holder::person(cora.id),
        &[resume_open_power()],
        Reach::Vault,
        GrantKind::Ordinary,
    );

    let matrix: &[(&str, &Device, GrantId, GrantId, TargetKind)] = &[
        (
            "bram-named-agent",
            &bram,
            bram_ord,
            bram_open,
            TargetKind::Agent,
        ),
        (
            "bram-named-pack",
            &bram,
            bram_ord,
            bram_open,
            TargetKind::Pack,
        ),
        (
            "cora-named-agent",
            &cora,
            cora_ord,
            cora_open,
            TargetKind::Agent,
        ),
        (
            "cora-named-pack",
            &cora,
            cora_ord,
            cora_open,
            TargetKind::Pack,
        ),
    ];

    let mut persisted_named_receipt = None;
    let mut persisted_named_target = None;

    for (case, caller, ord_grant, open_grant, kind) in matrix {
        // Refresh Cora's live grants before pausing a fresh target.
        let (target_agent, target_grant) = match kind {
            TargetKind::Agent => {
                let (a, g) = env.new_paused_agent_target(case);
                (Some(a), g)
            }
            TargetKind::Pack => (None, env.new_paused_pack_grant()),
        };
        if caller.id == cora.id {
            env.owner_done(RESUME, &cora_ord, vault_place());
            env.owner_done(RESUME, &cora_open, vault_place());
        }
        let before_entry = grant_entry(&env.grant_show_owner(), target_grant);
        let (t, _, ans) = env.device_call(caller, RESUME, &target_grant, vault_place(), None);
        let (out, receipt) = expect_done(ans, case);
        assert!(out.is_empty(), "{case}: empty output");
        assert_eq!(
            env.last_use(target_grant),
            Some(t.recording),
            "{case}: last_use updated"
        );
        assert_eq!(
            receipt.actor,
            Holder::person(caller.id),
            "{case}: actual actor"
        );
        assert_eq!(receipt.verb, RESUME, "{case}: verb");
        assert_eq!(receipt.end, ReceiptEnd::Applied, "{case}: applied");
        assert_eq!(
            receipt.under,
            vec![ord_grant.0, open_grant.0],
            "{case}: exact opening Grant recorded"
        );
        assert_eq!(env.stored_receipt(receipt.id), receipt);
        assert_eq!(
            grant_entry(&env.grant_show_owner(), target_grant),
            before_entry,
            "{case}: Grant content unchanged"
        );
        // Never promotes caller into Owner list or Owner openings inventory.
        assert!(!is_owner(
            caller.id,
            &env.gate.folded.grant,
            &env.gate.folded.people
        ));
        assert!(!owners(&env.gate.folded.grant, &env.gate.folded.people).contains(&caller.id));
        assert!(env.grant_show_device(caller).openings.is_empty());

        match target_agent {
            Some(ref agent) => {
                let (_, _, ok_ans) = env.device_call(agent, VERB_PING, &(), vault_place(), None);
                let (pong, _) = expect_done(ok_ans, &format!("{case} subsequent agent use"));
                assert_eq!(pong, b"pong");
                if persisted_named_receipt.is_none() {
                    persisted_named_receipt = Some(receipt);
                    persisted_named_target = Some((target_grant, t.recording));
                }
            }
            None => {
                let (pong, _) = expect_done(
                    env.pack_job_ping(case),
                    &format!("{case} subsequent pack use"),
                );
                assert_eq!(pong, b"pong");
                env.take_back(target_grant);
            }
        }
    }

    // Open caller targeting unknown GrantId -> UNKNOWN_GRANT.
    let (_, _, bram_unk) = env.device_call(
        &bram,
        RESUME,
        &unknown_grant_id(b"bram-open"),
        vault_place(),
        None,
    );
    expect_refused(
        bram_unk,
        &core_grant::words::UNKNOWN_GRANT,
        "bram open unknown",
    );

    // 4. Distinct non-Owner attempting to grant setting.key.grant.owner_open.resume -> closed.
    let dax = env.invite_person("Dax", PersonKind::Human);
    let pipa = env.invite_person("Pipa", PersonKind::Human);
    env.set_reversible_mode(dax.id, Mode::NeverAsk);
    env.set_class_mode(dax.id, WIDEN_OTHERS_GRANT, Mode::NeverAsk);
    env.set_reversible_mode(pipa.id, Mode::NeverAsk);
    let _dax_give = env.give(
        None,
        Holder::person(dax.id),
        &[powers::GIVE],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let _pipa_ord = env.give(
        None,
        Holder::person(pipa.id),
        &[RESUME],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let give_without_power = Give {
        holder: Holder::person(pipa.id),
        role: None,
        powers: [resume_open_power()].into_iter().collect(),
        reach: Reach::Vault,
        kind: GrantKind::Ordinary,
        line_maxima: BTreeMap::new(),
        widens: None,
    };
    let (_, _, refused_give) = env.device_call(
        &dax,
        Name::new("grant.give"),
        &give_without_power,
        vault_place(),
        None,
    );
    expect_refused(
        refused_give,
        &core_grant::words::GIVER_LACKS_POWER,
        "non-owner without key cannot grant it",
    );
    // Even if Owner gave Dax the key power and Dax passes it to Pipa, non-Owner giver stays closed.
    let _dax_open = env.give(
        None,
        Holder::person(dax.id),
        &[resume_open_power()],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let _pipa_from_dax = env.give(
        Some(&dax),
        Holder::person(pipa.id),
        &[resume_open_power()],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let (_, paused_for_pipa) = env.new_paused_agent_target("PipaTarget");
    let before_pipa = env.last_use(paused_for_pipa);
    let (_, _, pipa_ans) = env.device_call(&pipa, RESUME, &paused_for_pipa, vault_place(), None);
    expect_refused(
        pipa_ans,
        &core_people::words::NOT_AN_OWNER_KEY,
        "non-owner-granted opening key must stay closed",
    );
    assert_eq!(env.last_use(paused_for_pipa), before_pipa);

    // 5. Owner takes back opening Grant once -> fresh call closes while ordinary power stands.
    env.take_back(bram_open);
    env.take_back(cora_open);
    env.owner_done(RESUME, &cora_ord, vault_place());
    let (_, paused_after_tb) = env.new_paused_agent_target("AfterTakeBackTarget");
    env.owner_done(RESUME, &cora_ord, vault_place());
    let before_tb = env.last_use(paused_after_tb);
    for (label, caller, ord_id) in [
        ("bram-post-tb", &bram, bram_ord),
        ("cora-post-tb", &cora, cora_ord),
    ] {
        let (_, _, ans_tb) = env.device_call(caller, RESUME, &paused_after_tb, vault_place(), None);
        expect_refused(
            ans_tb,
            &core_people::words::NOT_AN_OWNER_KEY,
            &format!("{label} closed after take_back"),
        );
        assert_eq!(env.last_use(paused_after_tb), before_tb);
        let (_, state) = grant_entry(&env.grant_show_owner(), ord_id);
        assert_eq!(
            state,
            GrantState::Standing,
            "{label} ordinary grant still stands"
        );
    }

    // 6. Change One: Setting K = true opens with SettingOpen basis; K = false closes again.
    let key = resume_key();
    let setting_basis = owner_open_setting_basis(&key);
    env.owner_set_key(key.clone(), Value::Bool(true));
    assert_eq!(env.setting_read(&key).value, Value::Bool(true));

    let (set_agent_1, set_grant_1) = env.new_paused_agent_target("SettingTargetHuman");
    let (t_s1, _, ans_s1) = env.device_call(&bram, RESUME, &set_grant_1, vault_place(), None);
    let (_, rec_s1) = expect_done(ans_s1, "bram setting_open resume");
    assert_eq!(env.last_use(set_grant_1), Some(t_s1.recording));
    assert_eq!(rec_s1.actor, Holder::person(bram.id));
    assert_eq!(rec_s1.verb, RESUME);
    assert_eq!(rec_s1.end, ReceiptEnd::Applied);
    assert_eq!(rec_s1.under, vec![bram_ord.0, setting_basis]);
    assert_eq!(env.stored_receipt(rec_s1.id), rec_s1);
    let (_, _, use_s1) = env.device_call(&set_agent_1, VERB_PING, &(), vault_place(), None);
    expect_done(use_s1, "agent works after bram setting_open resume");

    let (set_agent_2, set_grant_2) = env.new_paused_agent_target("SettingTargetAgent");
    env.owner_done(RESUME, &cora_ord, vault_place());
    let (t_s2, _, ans_s2) = env.device_call(&cora, RESUME, &set_grant_2, vault_place(), None);
    let (_, rec_s2) = expect_done(ans_s2, "cora setting_open resume");
    assert_eq!(env.last_use(set_grant_2), Some(t_s2.recording));
    assert_eq!(rec_s2.actor, Holder::person(cora.id));
    assert_eq!(rec_s2.verb, RESUME);
    assert_eq!(rec_s2.under, vec![cora_ord.0, setting_basis]);
    let (_, _, use_s2) = env.device_call(&set_agent_2, VERB_PING, &(), vault_place(), None);
    expect_done(use_s2, "agent works after cora setting_open resume");

    // Reopen persistence check for both Named and SettingOpen receipts and last-use rows.
    env.reopen();
    let named_rec = persisted_named_receipt.expect("named receipt recorded");
    let (named_gid, named_at) = persisted_named_target.expect("named target recorded");
    assert_eq!(env.stored_receipt(named_rec.id), named_rec);
    assert_eq!(env.last_use(named_gid), Some(named_at));
    assert_eq!(env.stored_receipt(rec_s1.id), rec_s1);
    assert_eq!(env.last_use(set_grant_1), Some(t_s1.recording));
    assert_eq!(env.stored_receipt(rec_s2.id), rec_s2);
    assert_eq!(env.last_use(set_grant_2), Some(t_s2.recording));
    let (_, _, post_reopen_use) =
        env.device_call(&set_agent_2, VERB_PING, &(), vault_place(), None);
    expect_done(post_reopen_use, "resumed grant still works after reopen");

    // Setting K back to false closes again immediately.
    env.owner_set_key(key.clone(), Value::Bool(false));
    assert_eq!(env.setting_read(&key).value, Value::Bool(false));
    let (_, paused_after_close) = env.new_paused_agent_target("AfterSettingFalse");
    let before_close = env.last_use(paused_after_close);
    let (_, _, ans_closed_again) =
        env.device_call(&bram, RESUME, &paused_after_close, vault_place(), None);
    expect_refused(
        ans_closed_again,
        &core_people::words::NOT_AN_OWNER_KEY,
        "setting K = false closes grant.resume again",
    );
    assert_eq!(env.last_use(paused_after_close), before_close);
}

fn check_self_authority_and_live_opening_boundaries(env: &mut Env) {
    // Agent Quin holds:
    //   - quin_work (paused target of Quin itself!)
    //   - quin_ord (live grant.resume)
    //   - quin_open (live setting.key.grant.owner_open.resume)
    let quin = env.invite_person("Quin", PersonKind::Agent);
    env.name_agent_here(quin.id);
    env.set_reversible_mode(quin.id, Mode::NeverAsk);
    let quin_work = env.give(
        None,
        Holder::person(quin.id),
        &[VERB_PING],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    env.advance_ms(PAUSE_MS + 5_000);
    let (_, _, paused_work) = env.device_call(&quin, VERB_PING, &(), vault_place(), None);
    expect_refused(paused_work, &core_grant::words::PAUSED, "quin work paused");

    // Give fresh live ordinary + fresh live opening AFTER quin_work is already paused.
    let quin_ord = env.give(
        None,
        Holder::person(quin.id),
        &[RESUME],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let quin_open = env.give(
        None,
        Holder::person(quin.id),
        &[resume_open_power()],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let before_self = env.last_use(quin_work);

    // 7b-1: Agent with separate live Named opening CANNOT resume its own paused Grant.
    let (_, _, self_named) = env.device_call(&quin, RESUME, &quin_work, vault_place(), None);
    expect_refused(
        self_named,
        &core_grant::words::OWN_WIDENING,
        "agent cannot resume its own paused grant under Named opening",
    );
    assert_eq!(env.last_use(quin_work), before_self);
    let (_, _, still_paused) = env.device_call(&quin, VERB_PING, &(), vault_place(), None);
    expect_refused(
        still_paused,
        &core_grant::words::PAUSED,
        "quin work stays paused",
    );

    // 7b-2: Agent CANNOT resume its own paused Grant even when K = true (SettingOpen).
    let key = resume_key();
    env.owner_set_key(key.clone(), Value::Bool(true));
    let (_, _, self_setting) = env.device_call(&quin, RESUME, &quin_work, vault_place(), None);
    expect_refused(
        self_setting,
        &core_grant::words::OWN_WIDENING,
        "agent cannot resume its own paused grant under SettingOpen",
    );
    assert_eq!(env.last_use(quin_work), before_self);
    env.owner_set_key(key, Value::Bool(false));

    // 7c-1: Paused opening Grant closes while ordinary `grant.resume` stays live (cannot self-open).
    let (other_agent, other_paused) = env.new_paused_agent_target("OtherForPausedOpen");
    // Advance past PAUSE_MS so quin_open pauses, then refresh ONLY quin_ord (NOT quin_open).
    env.advance_ms(PAUSE_MS + 5_000);
    env.owner_done(RESUME, &quin_ord, vault_place());
    let before_other = env.last_use(other_paused);
    let before_quin_open = env.last_use(quin_open);

    let (_, _, ans_paused_open_other) =
        env.device_call(&quin, RESUME, &other_paused, vault_place(), None);
    expect_refused(
        ans_paused_open_other,
        &core_people::words::NOT_AN_OWNER_KEY,
        "paused opening grant must close grant.resume for other target",
    );
    assert_eq!(env.last_use(other_paused), before_other);

    let (_, _, ans_paused_open_self) =
        env.device_call(&quin, RESUME, &quin_open, vault_place(), None);
    expect_refused(
        ans_paused_open_self,
        &core_people::words::NOT_AN_OWNER_KEY,
        "paused opening grant cannot resume itself",
    );
    assert_eq!(env.last_use(quin_open), before_quin_open);

    // 7c-2: Paused ordinary `grant.resume` + live opening Grant refuses with PAUSED.
    env.advance_ms(PAUSE_MS + 5_000);
    env.owner_done(RESUME, &quin_open, vault_place());
    let (_, _, ans_paused_ord) = env.device_call(&quin, RESUME, &other_paused, vault_place(), None);
    expect_refused(
        ans_paused_ord,
        &core_grant::words::PAUSED,
        "paused ordinary grant.resume refuses before body",
    );
    assert_eq!(env.last_use(other_paused), before_other);

    // Once another live actor (Owner) resumes quin_ord while quin_open is live, Quin resumes other_paused.
    env.owner_done(RESUME, &quin_ord, vault_place());
    let (t_ok, _, ans_ok) = env.device_call(&quin, RESUME, &other_paused, vault_place(), None);
    let (_, rec_ok) = expect_done(ans_ok, "quin with live ord + live open resumes other");
    assert_eq!(env.last_use(other_paused), Some(t_ok.recording));
    assert_eq!(rec_ok.under, vec![quin_ord.0, quin_open.0]);
    let (_, _, other_works) = env.device_call(&other_agent, VERB_PING, &(), vault_place(), None);
    expect_done(other_works, "other agent works after quin resume");
}

fn check_ended_and_expired_grants_not_revived(env: &mut Env) {
    let wren = env.invite_person("Wren", PersonKind::Human);
    env.set_reversible_mode(wren.id, Mode::NeverAsk);
    let _wren_ord = env.give(
        None,
        Holder::person(wren.id),
        &[RESUME],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let _wren_open = env.give(
        None,
        Holder::person(wren.id),
        &[resume_open_power()],
        Reach::Vault,
        GrantKind::Ordinary,
    );

    // Human caller cannot resume their own Grant either.
    let (_, _, wren_self) = env.device_call(&wren, RESUME, &_wren_ord, vault_place(), None);
    expect_refused(
        wren_self,
        &core_grant::words::OWN_WIDENING,
        "human self resume refused",
    );

    // 7d-1: Taken-back (Ended) Grant is NEVER revived and Grant content/ends stay identical.
    let (ended_agent, ended_grant) = env.new_paused_agent_target("EndedTargetAgent");
    env.take_back(ended_grant);
    let shown_before = env.grant_show_owner();
    let entry_before = grant_entry(&shown_before, ended_grant);
    assert_eq!(entry_before.1, GrantState::Ended);
    let end_before = shown_before
        .ends
        .iter()
        .find(|e| e.grant == ended_grant)
        .cloned()
        .expect("end recorded");

    let (_, _, ans_ended) = env.device_call(&wren, RESUME, &ended_grant, vault_place(), None);
    expect_done(ans_ended, "resume on ended grant touches only last_use");
    let shown_after = env.grant_show_owner();
    assert_eq!(grant_entry(&shown_after, ended_grant), entry_before);
    assert_eq!(
        shown_after
            .ends
            .iter()
            .find(|e| e.grant == ended_grant)
            .cloned(),
        Some(end_before)
    );
    let (_, _, use_ended) = env.device_call(&ended_agent, VERB_PING, &(), vault_place(), None);
    expect_refused(
        use_ended,
        &core_grant::words::MISSING_POWER,
        "ended grant must not be revived by grant.resume",
    );

    // 7d-2: Expired OrdinaryEnding Grant is NEVER revived and kind/end stay unchanged.
    let exp_agent = env.invite_person("ExpiredTargetAgent", PersonKind::Agent);
    env.name_agent_here(exp_agent.id);
    let end_at = Moment(env.clock + DAY_MS);
    let exp_grant = env.give(
        None,
        Holder::person(exp_agent.id),
        &[VERB_PING],
        Reach::Vault,
        GrantKind::OrdinaryEnding {
            end: EndChoice::At(end_at),
        },
    );
    env.advance_ms(2 * DAY_MS);
    let exp_before = grant_entry(&env.grant_show_owner(), exp_grant);
    let (_, _, ans_exp) = env.device_call(&wren, RESUME, &exp_grant, vault_place(), None);
    expect_done(ans_exp, "resume on expired grant touches only last_use");
    assert_eq!(grant_entry(&env.grant_show_owner(), exp_grant), exp_before);
    let (_, _, use_exp) = env.device_call(&exp_agent, VERB_PING, &(), vault_place(), None);
    expect_refused(
        use_exp,
        &core_grant::words::MISSING_POWER,
        "expired grant must not be revived by grant.resume",
    );
}

fn check_sibling_nested_for_whom_and_held_revocation(env: &mut Env) {
    let toby = env.invite_person("Toby", PersonKind::Human);
    let oren = env.invite_person("Oren", PersonKind::Human);
    env.set_reversible_mode(toby.id, Mode::NeverAsk);
    let toby_ord = env.give(
        None,
        Holder::person(toby.id),
        &[RESUME, VERB_NESTED_RESUME],
        Reach::Vault,
        GrantKind::Ordinary,
    );

    // 7a: Sibling key separation: grant.owner_open.hosted_guests Grant + Setting=true NEVER opens grant.resume.
    let sib_grant = env.give(
        None,
        Holder::person(toby.id),
        &[sibling_open_power()],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    env.owner_set_key(sibling_key(), Value::Bool(true));
    assert_eq!(env.setting_read(&sibling_key()).value, Value::Bool(true));
    let (_, paused_sib) = env.new_paused_agent_target("SiblingTarget");
    let before_sib = env.last_use(paused_sib);
    let (_, _, ans_sib) = env.device_call(&toby, RESUME, &paused_sib, vault_place(), None);
    expect_refused(
        ans_sib,
        &core_people::words::NOT_AN_OWNER_KEY,
        "sibling grant.owner_open.hosted_guests must not open grant.resume",
    );
    assert_eq!(env.last_use(paused_sib), before_sib);
    env.owner_set_key(sibling_key(), Value::Bool(false));
    env.take_back(sib_grant);

    // 7e: Nested pack call isolation (K = false stays closed for Owner and Named Grant;
    //     K = true allows nested resume of another holder, but STILL forbids pack self-resume and caller self-resume).
    let pack_paused_work = env.new_paused_pack_grant();
    let pack_live_resume = env.give(
        None,
        pack_holder(&PACK),
        &[RESUME],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let toby_open = env.give(
        None,
        Holder::person(toby.id),
        &[resume_open_power()],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let (nested_target_agent, nested_target_grant) = env.new_paused_agent_target("NestedTarget");
    env.owner_done(RESUME, &pack_live_resume, vault_place());
    let before_nested = env.last_use(nested_target_grant);

    let (_, owner_nested) = env.owner_call(VERB_NESTED_RESUME, &nested_target_grant, vault_place());
    expect_refused(
        owner_nested,
        &core_people::words::NOT_AN_OWNER_KEY,
        "nested Owner call stays closed when K = false",
    );
    assert_eq!(env.last_use(nested_target_grant), before_nested);

    let (_, _, toby_nested) = env.device_call(
        &toby,
        VERB_NESTED_RESUME,
        &nested_target_grant,
        vault_place(),
        None,
    );
    expect_refused(
        toby_nested,
        &core_people::words::NOT_AN_OWNER_KEY,
        "nested Named Grant call stays closed when K = false",
    );
    assert_eq!(env.last_use(nested_target_grant), before_nested);

    // Acting for another holder (`for_whom != actor`) never carries direct opening.
    let (_, _, for_other) = env.device_call(
        &toby,
        RESUME,
        &nested_target_grant,
        vault_place(),
        Some(Holder::person(oren.id)),
    );
    assert!(
        matches!(for_other, CallAnswer::Refused { .. }),
        "{for_other:?}"
    );
    assert_eq!(env.last_use(nested_target_grant), before_nested);

    // Under Setting K = true: nested resume of another holder works, while pack self-resume & caller self-resume refuse!
    let key = resume_key();
    env.owner_set_key(key.clone(), Value::Bool(true));

    let before_pack_self = env.last_use(pack_paused_work);
    let (_, _, pack_self_nested) = env.device_call(
        &toby,
        VERB_NESTED_RESUME,
        &pack_paused_work,
        vault_place(),
        None,
    );
    expect_refused(
        pack_self_nested,
        &core_grant::words::OWN_WIDENING,
        "pack cannot resume its own paused grant via nested call under K = true",
    );
    assert_eq!(env.last_use(pack_paused_work), before_pack_self);

    let (_, _, caller_self_nested) =
        env.device_call(&toby, VERB_NESTED_RESUME, &toby_ord, vault_place(), None);
    expect_refused(
        caller_self_nested,
        &core_grant::words::OWN_WIDENING,
        "caller cannot resume its own grant via nested call under K = true",
    );

    let (t_nest_ok, _, nest_ok) = env.device_call(
        &toby,
        VERB_NESTED_RESUME,
        &nested_target_grant,
        vault_place(),
        None,
    );
    expect_done(
        nest_ok,
        "nested resume of another holder succeeds under K = true",
    );
    assert_eq!(env.last_use(nested_target_grant), Some(t_nest_ok.recording));
    let (_, _, nested_agent_ok) =
        env.device_call(&nested_target_agent, VERB_PING, &(), vault_place(), None);
    expect_done(nested_agent_ok, "nested-resumed agent works");

    env.owner_set_key(key, Value::Bool(false));
    env.take_back(toby_open);
    env.take_back(pack_live_resume);
    env.take_back(pack_paused_work);
}

fn check_held_revocation() {
    // 7f: Held Check-in ask + revocation of opening Grant while held -> refuses on resume, no last_use change.
    let mut env = Env::new();
    let held_caller = env.invite_person("HeldCaller", PersonKind::Agent);
    env.name_agent_here(held_caller.id);
    env.set_reversible_mode(held_caller.id, Mode::AlwaysAsk);
    let held_ord = env.give(
        None,
        Holder::person(held_caller.id),
        &[RESUME],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let held_open = env.give(
        None,
        Holder::person(held_caller.id),
        &[resume_open_power()],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let (_, held_target) = env.new_paused_agent_target("HeldTarget");
    env.owner_done(RESUME, &held_ord, vault_place());
    env.owner_done(RESUME, &held_open, vault_place());
    let before_held = env.last_use(held_target);
    let (_, _, ans_held) = env.device_call(&held_caller, RESUME, &held_target, vault_place(), None);
    assert!(
        matches!(ans_held, CallAnswer::Held { .. }),
        "AlwaysAsk mode should hold agent grant.resume: {ans_held:?}"
    );
    env.take_back(held_open);
    env.approve_one_open_ask_no_tick();
    let report = env.tick();
    assert!(
        report
            .refused
            .iter()
            .any(|refusal| refusal.word == core_people::words::NOT_AN_OWNER_KEY),
        "revoked opening while held must refuse on tick resume: {:?}",
        report.refused
    );
    assert_eq!(env.last_use(held_target), before_held);
}

#[test]
fn owner_key_resume() {
    let mut env = Env::new();
    check_catalogue_and_seam(&mut env);
    check_owner_direct(&mut env);
    check_public_matrix_and_setting_open(&mut env);
    check_self_authority_and_live_opening_boundaries(&mut env);
    check_ended_and_expired_grants_not_revived(&mut env);
    check_sibling_nested_for_whom_and_held_revocation(&mut env);
    check_held_revocation();
}
