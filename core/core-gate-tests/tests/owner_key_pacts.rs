//! Row `owner-key-pacts`: end-to-end Gate and fold tests for `grant.hosted_guests`,
//! `grant.pact_scoped`, `grant.pact_disconnect`, and `grant.pact_resign` under
//! `CoreFacts::owner_access()` and parent-evaluated signed-act fold hand-through.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_checkin::{Author, Mode, ModeRow, ProofKind, Reply, Subject, Whom, classes, mode_row_id};
use core_decls::grant::{
    GrantId, GrantKind, GuestPower, Holder, OwnerAccess, PURPOSE_PACT_ENDING, PURPOSE_PACT_TERMS,
    PactEndKind, PactEnding, PactId, PactParty, PactProof, PactShare, PactState, PactTerms,
    PactView, Reach, owner_open_key, owner_open_setting_basis, pack_holder, powers, roles,
};
use core_decls::setting::{CompareRule, PlaceKind, SetBy, SlotValue, Value, ValueType};
use core_gate::call::{
    HandedValue, closed_write, invitee::accept_on_own_proof, opening_key, read_held,
};
use core_gate::commit::{commit_at, read_receipt};
use core_gate::core_body::part_b::checkin::{
    ANSWER, AnswerArgs, ModeChange, OPEN_ASKS, OpenAskSeen, WRITE_MODE_ROW,
};
use core_gate::core_body::part_b::grant::{GIVE, TAKE_BACK};
use core_gate::core_body::part_b::grant_hosted_guests::{HOSTED_GUESTS, HostedGuestRow};
use core_gate::core_body::part_b::grant_pact_disconnect::PACT_DISCONNECT;
use core_gate::core_body::part_b::grant_pact_resign::PACT_RESIGN;
use core_gate::core_body::part_b::grant_pact_scoped::PACT_SCOPED;
use core_gate::core_body::part_b::machine::NAME_AGENT;
use core_gate::core_body::part_b::people::{INVITE, InviteArgs, Invited};
use core_gate::core_body::part_b::words::{ACTOR_NOT_A_PERSON, OWNERS_ONLY};
use core_gate::fold::refold;
use core_gate::open::{OpenArgs, Start, StoreAt, plan_of, vault_place};
use core_gate::tick::TickBudget;
use core_gate::{CallAnswer, CallId, CallReq, CoreFacts, Gate, Origin, Receipt, ReceiptEnd, Times};
use core_gate_read::types::OwnerAccessHandle;
use core_grant::fold::{self, Give, GuestGive, GuestTakeBack, PactEnd, TakeBack};
use core_grant::judge::{OwnerAccessIn, owner_access, setting_key_power};
use core_grant::pact::{PactEndProof, PactEndV2, PactNarrow, PactOffer, PactSignedTerms};
use core_grant::{GrantState, act_kinds, judge_guest, words as grant_words};
use core_machine::acts::AgentNamed;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, Version,
};
use core_people::{PersonId, PersonKind, Presented};
use core_rows::scope::{Moment, ScopeValue};
use core_rows::store::{Batch, View};
use core_scope::ParentChain;
use core_secret::{KeyHandle, Keystore};
use core_setting::SettingPlace;
use core_vault::{ActBody, ActId, SignedAct, log};
use serde::Serialize;
use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::sync::Arc;

const PROBE_PACK: Name = Name::new("pact_probe");
const VIA_HOSTED_GUESTS: Name = Name::new("pact_probe.hosted_guests");
const VIA_PACT_SCOPED: Name = Name::new("pact_probe.pact_scoped");
const VIA_PACT_DISCONNECT: Name = Name::new("pact_probe.pact_disconnect");
const VIA_PACT_RESIGN: Name = Name::new("pact_probe.pact_resign");
const SETTING_SET: Name = Name::new("setting.set");
const PACK_INSTALL: Name = Name::new("pack.install");
const TEST_P: Purpose = Purpose::new("test.owner_key_pacts");

const ALL_VERBS: [Name; 4] = [HOSTED_GUESTS, PACT_SCOPED, PACT_DISCONNECT, PACT_RESIGN];

fn key_for(verb: &Name) -> Name {
    owner_open_key(verb.as_str()).expect("valid owner_open key")
}

fn key_power_for(verb: &Name) -> Name {
    setting_key_power(&key_for(verb)).expect("valid setting.key power")
}

fn ord_power_for(verb: &Name) -> Name {
    let decl = core_gate::tables::core_decl().expect("core decl");
    decl.verbs
        .into_iter()
        .find(|v| v.name == *verb)
        .expect("declared core verb")
        .power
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
        if *name == VIA_HOSTED_GUESTS {
            let inner = ActInput::default().encode();
            match core.call_verb(&HOSTED_GUESTS, &inner) {
                InnerCall::Done(bytes) => Ok(Answer {
                    output: bytes,
                    ..Answer::default()
                }),
                other => panic!("unexpected nested grant.hosted_guests answer: {other:?}"),
            }
        } else if *name == VIA_PACT_SCOPED {
            match core.call_verb(&PACT_SCOPED, input) {
                InnerCall::Done(bytes) => Ok(Answer {
                    output: bytes,
                    ..Answer::default()
                }),
                other => panic!("unexpected nested grant.pact_scoped answer: {other:?}"),
            }
        } else if *name == VIA_PACT_DISCONNECT {
            match core.call_verb(&PACT_DISCONNECT, input) {
                InnerCall::Refused(r) => Err(r),
                other => panic!("nested grant.pact_disconnect must be refused: {other:?}"),
            }
        } else if *name == VIA_PACT_RESIGN {
            match core.call_verb(&PACT_RESIGN, input) {
                InnerCall::Refused(r) => Err(r),
                other => panic!("nested grant.pact_resign must be refused: {other:?}"),
            }
        } else {
            panic!("unexpected probe verb {name}");
        }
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

fn probe_decl() -> Declaration {
    let mut d = Declaration::new(PROBE_PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    let effect = Name::new("pact_probe.none");
    d.effects.push(EffectDecl {
        name: effect.clone(),
        guarded: false,
    });
    for (verb, in_t, out_t) in [
        (
            VIA_HOSTED_GUESTS,
            Name::new("pact_probe.guests_in"),
            Name::new("pact_probe.guests_out"),
        ),
        (
            VIA_PACT_SCOPED,
            Name::new("pact_probe.scoped_in"),
            Name::new("pact_probe.scoped_out"),
        ),
    ] {
        let mut r = VerbDecl::read(verb.clone(), in_t, out_t);
        r.power = verb;
        d.verbs.push(r);
    }
    for (verb, in_t, out_t) in [
        (
            VIA_PACT_DISCONNECT,
            Name::new("pact_probe.disc_in"),
            Name::new("pact_probe.disc_out"),
        ),
        (
            VIA_PACT_RESIGN,
            Name::new("pact_probe.resign_in"),
            Name::new("pact_probe.resign_out"),
        ),
    ] {
        let mut w = VerbDecl::write(
            verb.clone(),
            in_t,
            out_t,
            classes::REVERSIBLE_WORK,
            Undo::OneWay,
            std::slice::from_ref(&effect),
        );
        w.power = verb;
        d.verbs.push(w);
    }
    d.grant_asked.powers.insert(HOSTED_GUESTS);
    d.grant_asked.powers.insert(powers::READ);
    d.grant_asked.powers.insert(PACT_DISCONNECT);
    d.grant_asked.powers.insert(PACT_RESIGN);
    d
}

struct Device {
    id: PersonId,
    keys: Keystore,
    key: KeyHandle,
}

struct Env {
    gate: Gate,
    owner: PersonId,
    now_ms: u64,
    seq: u64,
}

impl Env {
    fn open_home() -> Self {
        let decl = probe_decl();
        let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(ProbeBody(decl.pin()));
        let gate = OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), ts(1_000))
            .start(Start::OwnersKey)
            .first_person("Vera")
            .compiled(vec![decl.clone()])
            .bodies(vec![body])
            .open()
            .expect("open home gate");
        let owner = gate.folded.people.first_person().expect("first owner");
        let mut env = Self {
            gate,
            owner,
            now_ms: 1_050,
            seq: 1,
        };
        env.owner_done_raw(PACK_INSTALL, decl.encode());
        let report = env.tick();
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        env
    }

    fn open_peer() -> Self {
        let gate = OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), ts(1_000))
            .start(Start::OwnersKey)
            .first_person("Kieran")
            .open()
            .expect("open peer gate");
        let owner = gate.folded.people.first_person().expect("peer owner");
        Self {
            gate,
            owner,
            now_ms: 1_050,
            seq: 1,
        }
    }

    fn next_time(&mut self) -> Times {
        self.now_ms += 10;
        ts(self.now_ms)
    }

    fn next_call(&mut self, tag: &str) -> CallId {
        self.seq += 1;
        CallId::of(&[tag.as_bytes(), &self.seq.to_le_bytes()])
    }

    fn tick(&mut self) -> core_gate::tick::TickReport {
        let t = self.next_time();
        self.gate.tick(t, TickBudget::default())
    }

    fn owner_call_raw(
        &mut self,
        verb: Name,
        args: Vec<u8>,
        for_whom: Option<Holder>,
    ) -> CallAnswer {
        let t = self.next_time();
        let call = self.next_call(verb.as_str());
        let presented = self.gate.present_signing_key(call, t).expect("owner proof");
        let req = CallReq {
            call,
            verb,
            input: ActInput {
                args,
                ..ActInput::default()
            }
            .encode(),
            presented,
            for_whom,
            place: vault_place(),
        };
        self.gate.call(req, t)
    }

    fn owner_call<T: Serialize>(&mut self, verb: Name, args: &T) -> CallAnswer {
        self.owner_call_raw(verb, encode_args(args), None)
    }

    fn owner_done_raw(&mut self, verb: Name, args: Vec<u8>) -> (Vec<u8>, Receipt) {
        match self.owner_call_raw(verb.clone(), args, None) {
            CallAnswer::Done { output, receipt } => (output, receipt),
            other => panic!("expected owner Done for {verb}: {other:?}"),
        }
    }

    fn owner_done<T: Serialize>(&mut self, verb: Name, args: &T) -> (Vec<u8>, Receipt) {
        self.owner_done_raw(verb, encode_args(args))
    }

    fn device_present(&self, dev: &Device, call: CallId, t: Times) -> Presented {
        let msg = self.gate.challenge_for(call, t).message();
        Presented::Key {
            key: dev.keys.public(&dev.key).expect("pub"),
            signature: dev
                .keys
                .sign(&dev.key, core_people::proof::PURPOSE_CALLER_PROOF, &msg)
                .expect("sig"),
        }
    }

    fn device_call<T: Serialize>(
        &mut self,
        dev: &Device,
        verb: Name,
        args: &T,
        for_whom: Option<Holder>,
    ) -> CallAnswer {
        let call = self.next_call(verb.as_str());
        let input = ActInput {
            args: encode_args(args),
            ..ActInput::default()
        }
        .encode();
        let mut signed = Vec::new();
        for _ in 0..4 {
            let t = self.next_time();
            let presented = self.device_present(dev, call, t);
            let req = CallReq {
                call,
                verb: verb.clone(),
                input: input.clone(),
                presented: presented.clone(),
                for_whom,
                place: vault_place(),
            };
            let ans = self.gate.call(req, t);
            let CallAnswer::Refused { refusal, .. } = &ans else {
                return ans;
            };
            if refusal.word != core_gate::words::SIGN_THIS_FIRST {
                return ans;
            }
            let frames = self.gate.acts_to_sign(call, &presented, t);
            assert!(
                !frames.is_empty(),
                "SIGN_THIS_FIRST must expose frames to sign"
            );
            for frame in frames {
                if !signed.iter().any(|a: &SignedAct| a.body == frame) {
                    signed.push(SignedAct::sign(frame, &dev.keys, &dev.key).expect("sign act"));
                }
            }
            self.gate.hand_signed_acts(call, signed.clone());
        }
        panic!("device_call exceeded signing rounds for {verb}");
    }

    fn approve_all_open_asks(&mut self) {
        let (raw, _) = self.owner_done(OPEN_ASKS, &());
        let asks: Vec<OpenAskSeen> = postcard::from_bytes(&raw).expect("open asks decode");
        assert!(!asks.is_empty(), "expected at least one open ask");
        for ask in asks {
            let ans = AnswerArgs {
                ask: ask.ask,
                reply: Reply::ApproveOnce,
                proof: ProofKind::HolderKey,
                effect: ask.effect,
            };
            self.owner_done(ANSWER, &ans);
        }
    }

    fn owner_set_key(&mut self, key: Name, value: Value) {
        let slot = SlotValue {
            key,
            place: SettingPlace::Vault,
            value,
        };
        match self.owner_call(SETTING_SET, &slot) {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { .. } => {
                self.approve_all_open_asks();
                let report = self.tick();
                assert!(report.refused.is_empty(), "{:?}", report.refused);
            }
            other => panic!("unexpected setting.set answer: {other:?}"),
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
        let (raw, _) = self.owner_done(INVITE, &invite);
        let handed: HandedValue = postcard::from_bytes(&raw).expect("handed value");
        let invited: Invited = postcard::from_bytes(&handed.answer).expect("invited");
        let secret: [u8; 32] = handed.value.as_slice().try_into().expect("invite secret");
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
        .expect("accept invite");
        assert!(matches!(ans, CallAnswer::Done { .. }), "{ans:?}");
        if kind == PersonKind::Agent {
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
            );
        }
        Device {
            id: invited.person,
            keys,
            key,
        }
    }

    fn give_role(&mut self, holder: Holder, role: Option<Name>, powers: &[Name]) -> GrantId {
        let before: BTreeSet<GrantId> = self
            .gate
            .folded
            .grant
            .standing_of(&holder)
            .into_iter()
            .map(|g| g.id)
            .collect();
        let args = Give::new(
            holder,
            role,
            powers.iter().cloned().collect(),
            Reach::Vault,
            GrantKind::Ordinary,
        );
        self.owner_done(GIVE, &args);
        let after: Vec<GrantId> = self
            .gate
            .folded
            .grant
            .standing_of(&holder)
            .into_iter()
            .map(|g| g.id)
            .filter(|id| !before.contains(id))
            .collect();
        assert_eq!(after.len(), 1, "expected one new standing Grant");
        after[0]
    }

    fn give(&mut self, holder: Holder, powers: &[Name]) -> GrantId {
        self.give_role(holder, None, powers)
    }

    fn take_back(&mut self, grant: GrantId) {
        self.owner_done(TAKE_BACK, &TakeBack { grant });
    }

    fn commit_owner_act<T: Serialize>(&mut self, kind: Name, payload: &T) -> ActId {
        let key = self.gate.signing_key.expect("owner signing key");
        let signer = self.gate.keystore.public(&key).expect("owner pub");
        let t = self.next_time();
        let view = self.gate.store.snapshot();
        let body = ActBody {
            vault: self.gate.folded.vault.vault(),
            kind: kind.clone(),
            payload: fold::payload(payload),
            signer,
            seq: log::signer_seq(&view, &signer).expect("seq").last + 1,
            parents: log::heads(&view),
            at: t.authority,
            actor: None,
        };
        let act = SignedAct::sign(body, &self.gate.keystore, &key).expect("owner sign");
        let id = act.id();
        let mut plan = plan_of(
            self.next_call(kind.as_str()),
            kind,
            Holder::person(self.owner),
            Origin::Host,
            ReceiptEnd::Applied,
            Batch::new(),
        );
        plan.acts.push(act);
        commit_at(&mut self.gate, plan, t).expect("owner act commits");
        id
    }

    fn sign_device_act<T: Serialize>(
        &mut self,
        dev: &Device,
        kind: Name,
        payload: &T,
        parents: Vec<ActId>,
        actor: Option<Id>,
    ) -> SignedAct {
        let signer = dev.keys.public(&dev.key).expect("dev pub");
        let t = self.next_time();
        let view = self.gate.store.snapshot();
        let seq = log::signer_seq(&view, &signer)
            .map(|s| s.last + 1)
            .unwrap_or(1);
        let body = ActBody {
            vault: self.gate.folded.vault.vault(),
            kind,
            payload: fold::payload(payload),
            signer,
            seq,
            parents,
            at: t.authority,
            actor,
        };
        SignedAct::sign(body, &dev.keys, &dev.key).expect("dev signs raw act")
    }

    fn try_commit_act(&mut self, actor: Holder, act: SignedAct) -> Result<(), Refusal> {
        let t = self.next_time();
        let kind = act.body.kind.clone();
        let mut plan = plan_of(
            self.next_call("raw"),
            kind,
            actor,
            Origin::Host,
            ReceiptEnd::Applied,
            Batch::new(),
        );
        plan.acts.push(act);
        commit_at(&mut self.gate, plan, t).map(|_| ())
    }

    fn party(&self) -> PactParty {
        let key = self
            .gate
            .keystore
            .public(&self.gate.signing_key.expect("signing key"))
            .expect("pub");
        PactParty {
            vault: self.gate.folded.vault.vault().expect("vault id").0,
            key: key.to_stored().to_vec(),
        }
    }

    fn vault_id(&self) -> Id {
        self.gate.folded.vault.vault().expect("vault id").0
    }

    fn set_class_mode(&mut self, person: PersonId, class: Name, mode: Mode) {
        let about = Subject::Class(class);
        let whom = Whom::Person(person);
        let author = Author::PolicyHolder(self.owner);
        let row = ModeRow {
            id: mode_row_id(&about, &Reach::Vault, &whom, &author),
            about,
            at: Reach::Vault,
            whom,
            mode,
            author,
        };
        self.owner_done(WRITE_MODE_ROW, &ModeChange::Put(row));
    }

    fn open_asks(&mut self) -> Vec<OpenAskSeen> {
        let (raw, _) = self.owner_done(OPEN_ASKS, &());
        postcard::from_bytes(&raw).expect("open asks decode")
    }

    fn deny_all_open_asks(&mut self) {
        let asks = self.open_asks();
        assert!(!asks.is_empty(), "expected at least one open ask to deny");
        for ask in asks {
            let ans = AnswerArgs {
                ask: ask.ask,
                reply: Reply::Deny,
                proof: ProofKind::HolderKey,
                effect: ask.effect,
            };
            self.owner_done(ANSWER, &ans);
        }
    }

    fn device_call_with_id<T: Serialize>(
        &mut self,
        dev: &Device,
        call: CallId,
        verb: Name,
        args: &T,
        for_whom: Option<Holder>,
    ) -> CallAnswer {
        let t = self.next_time();
        let presented = self.device_present(dev, call, t);
        let req = CallReq {
            call,
            verb,
            input: ActInput {
                args: encode_args(args),
                ..ActInput::default()
            }
            .encode(),
            presented,
            for_whom,
            place: vault_place(),
        };
        self.gate.call(req, t)
    }

    fn machine_call<T: Serialize>(&mut self, verb: Name, args: &T) -> CallAnswer {
        let t = self.next_time();
        let call = self.next_call(verb.as_str());
        let presented = self
            .gate
            .present_machine_key(call, t)
            .expect("machine proof");
        let req = CallReq {
            call,
            verb,
            input: ActInput {
                args: encode_args(args),
                ..ActInput::default()
            }
            .encode(),
            presented,
            for_whom: None,
            place: vault_place(),
        };
        self.gate.call(req, t)
    }
}

fn ts(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn encode_args<T: Serialize>(args: &T) -> Vec<u8> {
    postcard::to_allocvec(args).expect("encode args")
}

fn signed_terms(
    home: &Env,
    peer: &Env,
    tag: &str,
    epoch: u64,
    powers: &[GuestPower],
) -> PactSignedTerms {
    let share = PactShare {
        place: vault_place(),
        powers: powers.iter().copied().collect(),
    };
    let terms = PactTerms::new(
        Id::of(TEST_P, &[tag.as_bytes()]),
        epoch,
        (home.party(), [share.clone()].into()),
        (peer.party(), [share].into()),
    );
    let message = terms.signed_bytes();
    let proof_of = |env: &Env| PactProof {
        vault: env.vault_id(),
        signature: env
            .gate
            .keystore
            .sign(
                &env.gate.signing_key.expect("signing key"),
                PURPOSE_PACT_TERMS,
                &message,
            )
            .expect("sign pact terms")
            .to_stored(),
    };
    PactSignedTerms {
        peer_vault: peer.vault_id(),
        terms,
        proofs: [proof_of(home), proof_of(peer)],
    }
}

fn create_live_pact(home: &mut Env, peer: &mut Env, tag: &str) -> (PactId, Id, GrantId) {
    let e1 = signed_terms(home, peer, tag, 1, &[GuestPower::Read]);
    let pact_id = e1.terms.pact_id();
    home.commit_owner_act(act_kinds::PACT_MATCH, &e1);
    let mut peer_e1 = e1.clone();
    peer_e1.peer_vault = home.vault_id();
    peer.commit_owner_act(act_kinds::PACT_MATCH, &peer_e1);

    let guest_id = peer.owner.0;
    let gg = GuestGive {
        pact: pact_id,
        guest: guest_id,
        powers: [GuestPower::Read, GuestPower::Propose].into(),
        place: vault_place(),
    };
    home.commit_owner_act(act_kinds::GUEST_GIVE, &gg);
    let guest_grant = judge_guest(
        pact_id,
        guest_id,
        GuestPower::Read,
        &vault_place(),
        &home.gate.folded.grant,
    )
    .expect("guest can read under live pact");
    assert_eq!(
        judge_guest(
            pact_id,
            guest_id,
            GuestPower::Propose,
            &vault_place(),
            &home.gate.folded.grant,
        )
        .unwrap_err()
        .word,
        grant_words::GUEST_NEVER_WIDENS
    );
    (pact_id, guest_id, guest_grant)
}

fn assert_closed_write_refusal(ans: CallAnswer) -> Refusal {
    let CallAnswer::Refused { refusal, .. } = ans else {
        panic!("expected refused closed write, got {ans:?}");
    };
    assert_eq!(
        refusal.word,
        core_gate::words::OPENING_REQUIRED,
        "unexpected closed write word: {refusal:?}"
    );
    refusal
}

fn assert_nested_write_refusal(ans: CallAnswer) -> Refusal {
    let CallAnswer::Refused { refusal, .. } = ans else {
        panic!("expected refused nested write, got {ans:?}");
    };
    assert_eq!(
        refusal.word, OWNERS_ONLY,
        "unexpected nested write word: {refusal:?}"
    );
    refusal
}

fn assert_declarations_and_missing_power(home: &mut Env, dev: &Device, pact: PactId) {
    // Verify all 4 risky key declarations have the exact shape required.
    for verb in &ALL_VERBS {
        let key = key_for(verb);
        let decl = home
            .gate
            .tables
            .keys
            .get(&key)
            .unwrap_or_else(|| panic!("missing key decl {key}"));
        assert_eq!(decl.value_type, ValueType::Bool, "{key}");
        assert_eq!(decl.default, Value::Bool(false), "{key}");
        assert_eq!(decl.strictest, Value::Bool(false), "{key}");
        assert_eq!(decl.rule, CompareRule::FalseIsStricter, "{key}");
        assert_eq!(decl.set_by, SetBy::Risky, "{key}");
        assert_eq!(decl.places, [PlaceKind::Vault], "{key}");
    }
    assert_eq!(ord_power_for(&HOSTED_GUESTS), HOSTED_GUESTS);
    assert_eq!(ord_power_for(&PACT_SCOPED), powers::READ);
    assert_eq!(ord_power_for(&PACT_DISCONNECT), PACT_DISCONNECT);
    assert_eq!(ord_power_for(&PACT_RESIGN), PACT_RESIGN);

    // Without ordinary power, even with opening Grants, all 4 verbs refuse with MISSING_POWER.
    let opening_powers: Vec<Name> = ALL_VERBS.iter().map(key_power_for).collect();
    let opening_grant = home.give(Holder::person(dev.id), &opening_powers);
    let dummy_resign = PactSignedTerms {
        peer_vault: Id::of(TEST_P, &[b"peer"]),
        terms: PactTerms::new(
            Id::of(TEST_P, &[b"dummy"]),
            2,
            (home.party(), Default::default()),
            (
                PactParty {
                    vault: Id::of(TEST_P, &[b"other"]),
                    key: vec![1; 32],
                },
                Default::default(),
            ),
        ),
        proofs: [
            PactProof {
                vault: home.vault_id(),
                signature: vec![0; 64],
            },
            PactProof {
                vault: Id::of(TEST_P, &[b"other"]),
                signature: vec![0; 64],
            },
        ],
    };
    let checks = [
        home.device_call(dev, HOSTED_GUESTS, &(), None),
        home.device_call(dev, PACT_SCOPED, &pact, None),
        home.device_call(dev, PACT_DISCONNECT, &pact, None),
        home.device_call(dev, PACT_RESIGN, &dummy_resign, None),
    ];
    for ans in checks {
        let CallAnswer::Refused { refusal, .. } = ans else {
            panic!("expected MISSING_POWER refusal, got {ans:?}");
        };
        assert_eq!(refusal.word, grant_words::MISSING_POWER);
    }
    home.take_back(opening_grant);
}

fn assert_stored_receipt(
    home: &Env,
    receipt: &Receipt,
    expected_actor: PersonId,
    expected_verb: Name,
    expected_under: &[Id],
) {
    let snap = home.gate.store.snapshot();
    let stored = read_receipt(&snap, &receipt.id).expect("stored receipt");
    assert_eq!(&stored, receipt, "stored receipt matches returned receipt");
    assert_eq!(stored.actor, Holder::person(expected_actor));
    assert_eq!(stored.for_whom, Holder::person(expected_actor));
    assert_eq!(stored.verb, expected_verb);
    assert_eq!(stored.end, ReceiptEnd::Applied);
    assert_eq!(stored.under, expected_under);
}

fn assert_receipt_write_act(
    home: &Env,
    receipt: &Receipt,
    expected_actor: PersonId,
    expected_verb: Name,
    expected_kind: Name,
    expected_under: &[Id],
) {
    assert_stored_receipt(home, receipt, expected_actor, expected_verb, expected_under);
    assert_eq!(receipt.acts.len(), 1, "write receipt holds one act");
    let act = log::act(&home.gate.store.snapshot(), &receipt.acts[0]).expect("logged act");
    assert_eq!(act.body.kind, expected_kind);
    assert_eq!(
        home.gate.folded.people.person_of_key(&act.body.signer),
        Some(expected_actor)
    );
    assert_eq!(act.body.actor, None);
}

fn assert_pact_disconnected(home: &Env, pact: PactId, guest: Id, guest_grant: GrantId) {
    let view = home.gate.folded.grant.pact_view(&pact).expect("pact view");
    assert_eq!(view.state, PactState::Disconnected);
    assert_eq!(view.in_force, None, "both directions stopped");
    assert_eq!(
        home.gate.folded.grant.pact(&pact).unwrap().guests[&guest_grant].state,
        GrantState::Ended
    );
    assert_eq!(
        judge_guest(
            pact,
            guest,
            GuestPower::Read,
            &vault_place(),
            &home.gate.folded.grant,
        )
        .unwrap_err()
        .word,
        grant_words::PACT_NOT_STANDING
    );
    assert_eq!(
        home.gate.folded.grant.pact(&pact).unwrap().made_by,
        home.owner,
        "real maker preserved"
    );
}

fn assert_pact_resigned_epoch2(
    home: &Env,
    peer: &mut Env,
    pact: PactId,
    guest: Id,
    e2: &PactSignedTerms,
) {
    let view = home.gate.folded.grant.pact_view(&pact).expect("pact view");
    assert_eq!(view.state, PactState::Live);
    assert_eq!(view.epoch, 2);
    assert_eq!(view.in_force.as_ref(), Some(&e2.terms));
    assert_eq!(
        home.gate.folded.grant.pact(&pact).unwrap().made_by,
        home.owner,
        "real maker preserved"
    );
    judge_guest(
        pact,
        guest,
        GuestPower::Propose,
        &vault_place(),
        &home.gate.folded.grant,
    )
    .expect("widened ceiling permits Propose");

    // Higher jointly signed terms also count on peer fold.
    let mut peer_e2 = e2.clone();
    peer_e2.peer_vault = home.vault_id();
    let (out, _) = peer.owner_done(PACT_RESIGN, &peer_e2);
    assert!(out.is_empty());
    let peer_view = peer
        .gate
        .folded
        .grant
        .pact_view(&pact)
        .expect("peer pact view");
    assert_eq!(peer_view.state, PactState::Live);
    assert_eq!(peer_view.epoch, 2);
    assert_eq!(peer_view.in_force.as_ref(), Some(&e2.terms));
}

#[test]
fn owner_key_pacts() {
    let mut home = Env::open_home();
    let mut peer = Env::open_peer();

    let empty_guests_bytes = encode_args(&Vec::<HostedGuestRow>::new());
    let none_pact_bytes = encode_args(&None::<PactView>);
    let unknown_pact = PactId::of(&[b"no-such-pact"]);

    // Baseline pacts: one permanent readable pact + fresh targets for consumptive writes.
    let (read_pact, _read_guest, _read_gg) = create_live_pact(&mut home, &mut peer, "read-base");
    let (owner_disc_pact, owner_disc_guest, owner_disc_gg) =
        create_live_pact(&mut home, &mut peer, "owner-disc");
    let (owner_resign_pact, owner_resign_guest, _) =
        create_live_pact(&mut home, &mut peer, "owner-resign");
    let (named_disc_pact, named_disc_guest, named_disc_gg) =
        create_live_pact(&mut home, &mut peer, "named-disc");
    let (named_resign_pact, named_resign_guest, _) =
        create_live_pact(&mut home, &mut peer, "named-resign");
    let (setting_disc_pact, setting_disc_guest, setting_disc_gg) =
        create_live_pact(&mut home, &mut peer, "setting-disc");
    let (setting_resign_pact, setting_resign_guest, _) =
        create_live_pact(&mut home, &mut peer, "setting-resign");
    let (agent_disc_pact, agent_disc_guest, agent_disc_gg) =
        create_live_pact(&mut home, &mut peer, "agent-disc");
    let (agent_resign_pact, _agent_resign_guest, _) =
        create_live_pact(&mut home, &mut peer, "agent-resign");
    let (replay_disc_pact, _, _) = create_live_pact(&mut home, &mut peer, "replay-disc");
    let (replay_resign_pact, _, _) = create_live_pact(&mut home, &mut peer, "replay-resign");

    let lina = home.invite_person("Lina", PersonKind::Human);
    let niko = home.invite_person("Niko", PersonKind::Human);
    let scout = home.invite_person("Scout", PersonKind::Agent);

    assert_declarations_and_missing_power(&mut home, &lina, read_pact);

    // Give Lina ordinary powers for all 4 verbs and all 4 nested probe verbs, no opening yet.
    let lina_ord = home.give_role(
        Holder::person(lina.id),
        Some(roles::MEMBER),
        &[
            HOSTED_GUESTS,
            powers::READ,
            PACT_DISCONNECT,
            PACT_RESIGN,
            VIA_HOSTED_GUESTS,
            VIA_PACT_SCOPED,
            VIA_PACT_DISCONNECT,
            VIA_PACT_RESIGN,
        ],
    );
    // Give Niko grant.give + ordinary powers (still non-Owner).
    let _niko_ord = home.give_role(
        Holder::person(niko.id),
        Some(roles::MEMBER),
        &[
            powers::GIVE,
            HOSTED_GUESTS,
            powers::READ,
            PACT_DISCONNECT,
            PACT_RESIGN,
        ],
    );
    // Give Scout (Agent) ordinary powers for all 4 verbs.
    let scout_ord = home.give_role(
        Holder::person(scout.id),
        Some(roles::MEMBER),
        &[HOSTED_GUESTS, powers::READ, PACT_DISCONNECT, PACT_RESIGN],
    );

    let owner_grant = home
        .gate
        .folded
        .grant
        .standing_of(&Holder::person(home.owner))
        .into_iter()
        .find(|g| g.role == Some(roles::OWNER))
        .expect("owner standing grant")
        .id;

    // -------------------------------------------------------------------------
    // 1. Owner direct -> original result, identity, exact ordinary Owner `under`
    //    basis with NO extra named Grant slot and NO setting opening basis.
    // -------------------------------------------------------------------------
    let (owner_guests_bytes, r_owner_guests) = home.owner_done(HOSTED_GUESTS, &());
    let owner_guests: Vec<HostedGuestRow> = postcard::from_bytes(&owner_guests_bytes).unwrap();
    assert!(!owner_guests.is_empty(), "nonempty hosted guests list");
    assert_stored_receipt(
        &home,
        &r_owner_guests,
        home.owner,
        HOSTED_GUESTS,
        &[owner_grant.0],
    );
    assert!(
        !r_owner_guests
            .under
            .contains(&owner_open_setting_basis(&key_for(&HOSTED_GUESTS)))
    );

    let (owner_scoped_bytes, r_owner_scoped) = home.owner_done(PACT_SCOPED, &read_pact);
    let owner_scoped: Option<PactView> = postcard::from_bytes(&owner_scoped_bytes).unwrap();
    assert!(owner_scoped.is_some());
    assert_eq!(owner_scoped, home.gate.folded.grant.pact_view(&read_pact));
    assert_stored_receipt(
        &home,
        &r_owner_scoped,
        home.owner,
        PACT_SCOPED,
        &[owner_grant.0],
    );
    assert!(
        !r_owner_scoped
            .under
            .contains(&owner_open_setting_basis(&key_for(&PACT_SCOPED)))
    );
    let (owner_unknown_scoped, _) = home.owner_done(PACT_SCOPED, &unknown_pact);
    assert_eq!(owner_unknown_scoped, none_pact_bytes);

    let (disc_out, r_owner_disc) = home.owner_done(PACT_DISCONNECT, &owner_disc_pact);
    assert!(disc_out.is_empty());
    assert_receipt_write_act(
        &home,
        &r_owner_disc,
        home.owner,
        PACT_DISCONNECT,
        act_kinds::PACT_END_V2,
        &[owner_grant.0],
    );
    assert!(
        !r_owner_disc
            .under
            .contains(&owner_open_setting_basis(&key_for(&PACT_DISCONNECT)))
    );
    assert_pact_disconnected(&home, owner_disc_pact, owner_disc_guest, owner_disc_gg);

    let owner_e2 = signed_terms(
        &home,
        &peer,
        "owner-resign",
        2,
        &[GuestPower::Read, GuestPower::Propose],
    );
    let (resign_out, r_owner_resign) = home.owner_done(PACT_RESIGN, &owner_e2);
    assert!(resign_out.is_empty());
    assert_receipt_write_act(
        &home,
        &r_owner_resign,
        home.owner,
        PACT_RESIGN,
        act_kinds::PACT_RESIGN,
        &[owner_grant.0],
    );
    assert!(
        !r_owner_resign
            .under
            .contains(&owner_open_setting_basis(&key_for(&PACT_RESIGN)))
    );
    assert_pact_resigned_epoch2(
        &home,
        &mut peer,
        owner_resign_pact,
        owner_resign_guest,
        &owner_e2,
    );

    // -------------------------------------------------------------------------
    // 2. Eligible non-Owner with ordinary power, no K -> closed before lookup.
    // -------------------------------------------------------------------------
    let CallAnswer::Done {
        output: lina_guests_closed,
        ..
    } = home.device_call(&lina, HOSTED_GUESTS, &(), None)
    else {
        panic!("closed grant.hosted_guests must answer Applied empty list");
    };
    assert_eq!(lina_guests_closed, empty_guests_bytes);

    let CallAnswer::Done {
        output: lina_scoped_known,
        ..
    } = home.device_call(&lina, PACT_SCOPED, &read_pact, None)
    else {
        panic!("closed grant.pact_scoped must answer Applied None");
    };
    let CallAnswer::Done {
        output: lina_scoped_unknown,
        ..
    } = home.device_call(&lina, PACT_SCOPED, &unknown_pact, None)
    else {
        panic!("closed grant.pact_scoped (unknown) must answer Applied None");
    };
    assert_eq!(lina_scoped_known, none_pact_bytes);
    assert_eq!(lina_scoped_unknown, none_pact_bytes);

    let r_disc_known = assert_closed_write_refusal(home.device_call(
        &lina,
        PACT_DISCONNECT,
        &named_disc_pact,
        None,
    ));
    let r_disc_unknown =
        assert_closed_write_refusal(home.device_call(&lina, PACT_DISCONNECT, &unknown_pact, None));
    assert_eq!(
        r_disc_known, r_disc_unknown,
        "closed disconnect must not reveal whether pact exists"
    );

    let named_e2 = signed_terms(
        &home,
        &peer,
        "named-resign",
        2,
        &[GuestPower::Read, GuestPower::Propose],
    );
    let unknown_e2 = signed_terms(
        &home,
        &peer,
        "unknown-resign-target",
        2,
        &[GuestPower::Read, GuestPower::Propose],
    );
    let r_resign_known =
        assert_closed_write_refusal(home.device_call(&lina, PACT_RESIGN, &named_e2, None));
    let r_resign_unknown =
        assert_closed_write_refusal(home.device_call(&lina, PACT_RESIGN, &unknown_e2, None));
    assert_eq!(
        r_resign_known, r_resign_unknown,
        "closed resign must not reveal whether pact exists"
    );

    // -------------------------------------------------------------------------
    // 4. Distinct non-Owner (Niko) attempting to grant setting.key.<K> -> closed.
    // -------------------------------------------------------------------------
    for verb in &ALL_VERBS {
        let give_key = Give::new(
            Holder::person(lina.id),
            None,
            [key_power_for(verb)].into(),
            Reach::Vault,
            GrantKind::Ordinary,
        );
        let ans = home.device_call(&niko, GIVE, &give_key, None);
        assert!(
            matches!(ans, CallAnswer::Refused { .. }),
            "non-Owner must not grant setting.key for {verb}: {ans:?}"
        );
    }

    // -------------------------------------------------------------------------
    // 3 & 5 & 7a. Direct Owner Named Grant per verb, sibling separation,
    //             and take-back closes while ordinary power stands.
    // -------------------------------------------------------------------------
    // (a) grant.hosted_guests
    let (expected_guests_bytes, _) = home.owner_done(HOSTED_GUESTS, &());
    let g_guests = home.give(Holder::person(lina.id), &[key_power_for(&HOSTED_GUESTS)]);
    let CallAnswer::Done {
        output: out_guests,
        receipt: rec_guests,
    } = home.device_call(&lina, HOSTED_GUESTS, &(), None)
    else {
        panic!("Lina Named grant.hosted_guests should succeed");
    };
    assert_eq!(out_guests, expected_guests_bytes);
    assert_stored_receipt(
        &home,
        &rec_guests,
        lina.id,
        HOSTED_GUESTS,
        &[lina_ord.0, g_guests.0],
    );
    // Siblings stay closed while only hosted_guests is open.
    assert_eq!(
        match home.device_call(&lina, PACT_SCOPED, &read_pact, None) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("{other:?}"),
        },
        none_pact_bytes
    );
    assert_closed_write_refusal(home.device_call(&lina, PACT_DISCONNECT, &named_disc_pact, None));
    assert_closed_write_refusal(home.device_call(&lina, PACT_RESIGN, &named_e2, None));
    // Nested call isolation while Owner or Named delegate calls pack verb.
    let (owner_nested, _) = home.owner_done(VIA_HOSTED_GUESTS, &());
    assert_eq!(owner_nested, empty_guests_bytes);
    let CallAnswer::Done {
        output: lina_nested_named,
        ..
    } = home.device_call(&lina, VIA_HOSTED_GUESTS, &(), None)
    else {
        panic!("nested call should answer Done empty");
    };
    assert_eq!(lina_nested_named, empty_guests_bytes);
    // for_whom != actor stays closed.
    let CallAnswer::Done {
        output: lina_for_other,
        ..
    } = home.device_call(&lina, HOSTED_GUESTS, &(), Some(Holder::person(niko.id)))
    else {
        panic!("for_whom != actor should return empty");
    };
    assert_eq!(lina_for_other, empty_guests_bytes);
    home.take_back(g_guests);
    // Stored receipt retains actor, verb, and exact opening Grant id after take-back.
    assert_stored_receipt(
        &home,
        &rec_guests,
        lina.id,
        HOSTED_GUESTS,
        &[lina_ord.0, g_guests.0],
    );
    let CallAnswer::Done {
        output: after_tb_guests,
        ..
    } = home.device_call(&lina, HOSTED_GUESTS, &(), None)
    else {
        panic!("after take-back must still be Applied empty");
    };
    assert_eq!(after_tb_guests, empty_guests_bytes);

    // (b) grant.pact_scoped
    let (expected_scoped_bytes, _) = home.owner_done(PACT_SCOPED, &read_pact);
    let g_scoped = home.give(Holder::person(lina.id), &[key_power_for(&PACT_SCOPED)]);
    let CallAnswer::Done {
        output: out_scoped,
        receipt: rec_scoped,
    } = home.device_call(&lina, PACT_SCOPED, &read_pact, None)
    else {
        panic!("Lina Named grant.pact_scoped should succeed");
    };
    assert_eq!(out_scoped, expected_scoped_bytes);
    assert_stored_receipt(
        &home,
        &rec_scoped,
        lina.id,
        PACT_SCOPED,
        &[lina_ord.0, g_scoped.0],
    );
    // Nested pack call for grant.pact_scoped stays closed for both Owner and Named delegate.
    let (owner_nested_scoped, _) = home.owner_done(VIA_PACT_SCOPED, &read_pact);
    assert_eq!(owner_nested_scoped, none_pact_bytes);
    let CallAnswer::Done {
        output: lina_nested_scoped,
        ..
    } = home.device_call(&lina, VIA_PACT_SCOPED, &read_pact, None)
    else {
        panic!("nested pact_scoped should answer Done None");
    };
    assert_eq!(lina_nested_scoped, none_pact_bytes);
    // Sibling hosted_guests stays closed.
    let CallAnswer::Done {
        output: sib_guests, ..
    } = home.device_call(&lina, HOSTED_GUESTS, &(), None)
    else {
        panic!("sibling hosted_guests");
    };
    assert_eq!(sib_guests, empty_guests_bytes);
    home.take_back(g_scoped);
    assert_stored_receipt(
        &home,
        &rec_scoped,
        lina.id,
        PACT_SCOPED,
        &[lina_ord.0, g_scoped.0],
    );
    let CallAnswer::Done {
        output: after_tb_scoped,
        ..
    } = home.device_call(&lina, PACT_SCOPED, &read_pact, None)
    else {
        panic!("after take-back must still be Applied None");
    };
    assert_eq!(after_tb_scoped, none_pact_bytes);

    // (c) grant.pact_disconnect (Named)
    let g_disc = home.give(Holder::person(lina.id), &[key_power_for(&PACT_DISCONNECT)]);
    // Sibling resign stays closed.
    assert_closed_write_refusal(home.device_call(&lina, PACT_RESIGN, &named_e2, None));
    // Unknown pact under opening still refuses UNKNOWN_PACT.
    let CallAnswer::Refused { refusal: r_unk, .. } =
        home.device_call(&lina, PACT_DISCONNECT, &unknown_pact, None)
    else {
        panic!("expected UNKNOWN_PACT");
    };
    assert_eq!(r_unk.word, grant_words::UNKNOWN_PACT);

    // Nested pack call for grant.pact_disconnect stays closed for both Owner and Named delegate,
    // leaving the live target untouched before the successful direct control below.
    assert_nested_write_refusal(home.owner_call(VIA_PACT_DISCONNECT, &named_disc_pact));
    assert_nested_write_refusal(home.device_call(
        &lina,
        VIA_PACT_DISCONNECT,
        &named_disc_pact,
        None,
    ));
    assert_eq!(
        home.gate
            .folded
            .grant
            .pact_view(&named_disc_pact)
            .unwrap()
            .state,
        PactState::Live
    );

    let CallAnswer::Done {
        output: out_disc,
        receipt: rec_disc,
    } = home.device_call(&lina, PACT_DISCONNECT, &named_disc_pact, None)
    else {
        panic!("Lina Named grant.pact_disconnect should succeed");
    };
    assert!(out_disc.is_empty());
    assert_receipt_write_act(
        &home,
        &rec_disc,
        lina.id,
        PACT_DISCONNECT,
        act_kinds::PACT_END_V2,
        &[lina_ord.0, g_disc.0],
    );
    assert_pact_disconnected(&home, named_disc_pact, named_disc_guest, named_disc_gg);
    // Delegate cannot dissolve a pact using pact_disconnect opening.
    let heads_now = log::heads(&home.gate.store.snapshot());
    let dissolve_act = home.sign_device_act(
        &lina,
        act_kinds::PACT_END_V2,
        &PactEndV2 {
            peer_vault: peer.vault_id(),
            ending: PactEnding {
                pact: setting_disc_pact,
                kind: PactEndKind::Dissolve,
            },
            proof: None,
        },
        heads_now,
        None,
    );
    assert_eq!(
        home.try_commit_act(Holder::person(lina.id), dissolve_act)
            .unwrap_err()
            .word,
        grant_words::OWNER_ONLY
    );
    home.take_back(g_disc);
    assert_stored_receipt(
        &home,
        &rec_disc,
        lina.id,
        PACT_DISCONNECT,
        &[lina_ord.0, g_disc.0],
    );
    assert_closed_write_refusal(home.device_call(&lina, PACT_DISCONNECT, &setting_disc_pact, None));

    // (d) grant.pact_resign (Named)
    let g_resign = home.give(Holder::person(lina.id), &[key_power_for(&PACT_RESIGN)]);
    // Sibling disconnect stays closed.
    assert_closed_write_refusal(home.device_call(&lina, PACT_DISCONNECT, &setting_disc_pact, None));
    // Forged delegate signature substituting for Owner's PactProof is refused!
    let mut forged = named_e2.clone();
    forged.proofs[0] = PactProof {
        vault: home.vault_id(),
        signature: lina
            .keys
            .sign(&lina.key, PURPOSE_PACT_TERMS, &forged.terms.signed_bytes())
            .expect("delegate sign")
            .to_stored(),
    };
    let CallAnswer::Refused {
        refusal: r_forged, ..
    } = home.device_call(&lina, PACT_RESIGN, &forged, None)
    else {
        panic!("forged delegate proof must be refused");
    };
    assert_eq!(r_forged.word, grant_words::PACT_PROOF_INVALID);

    // Nested pack call for grant.pact_resign stays closed for both Owner and Named delegate,
    // leaving the live pact at epoch 1 before the successful direct control below.
    assert_nested_write_refusal(home.owner_call(VIA_PACT_RESIGN, &named_e2));
    assert_nested_write_refusal(home.device_call(&lina, VIA_PACT_RESIGN, &named_e2, None));
    assert_eq!(
        home.gate
            .folded
            .grant
            .pact_view(&named_resign_pact)
            .unwrap()
            .epoch,
        1
    );

    // Opened-path re-sign boundaries while `g_resign` is in force:
    // (a) Unknown pact target refuses UNKNOWN_PACT without creating a pact record.
    let CallAnswer::Refused {
        refusal: r_unk_resign,
        ..
    } = home.device_call(&lina, PACT_RESIGN, &unknown_e2, None)
    else {
        panic!("unknown resign target under opening must refuse UNKNOWN_PACT");
    };
    assert_eq!(r_unk_resign.word, grant_words::UNKNOWN_PACT);
    assert!(
        home.gate
            .folded
            .grant
            .pact(&unknown_e2.terms.pact_id())
            .is_none()
    );

    // (a') Non-live (disconnected) pact target refuses PACT_NOT_STANDING and stays Disconnected.
    let disc_resign_e2 = signed_terms(
        &home,
        &peer,
        "named-disc",
        2,
        &[GuestPower::Read, GuestPower::Propose],
    );
    let CallAnswer::Refused {
        refusal: r_dead_resign,
        ..
    } = home.device_call(&lina, PACT_RESIGN, &disc_resign_e2, None)
    else {
        panic!("disconnected resign target under opening must refuse PACT_NOT_STANDING");
    };
    assert_eq!(r_dead_resign.word, grant_words::PACT_NOT_STANDING);
    let dead_view = home
        .gate
        .folded
        .grant
        .pact_view(&named_disc_pact)
        .expect("disconnected view");
    assert_eq!(dead_view.state, PactState::Disconnected);
    assert_eq!(dead_view.epoch, 1);

    // (b) Non-increasing epoch (epoch 1 when already at epoch 1) with valid proofs refuses
    //     PACT_TERMS_MALFORMED and leaves the live pact unchanged.
    let same_e1 = signed_terms(
        &home,
        &peer,
        "named-resign",
        1,
        &[GuestPower::Read, GuestPower::Propose],
    );
    let before_e1_view = home
        .gate
        .folded
        .grant
        .pact_view(&named_resign_pact)
        .expect("before non-increasing e1");
    let CallAnswer::Refused {
        refusal: r_same_e1, ..
    } = home.device_call(&lina, PACT_RESIGN, &same_e1, None)
    else {
        panic!("non-increasing epoch 1 with valid proofs must refuse");
    };
    assert_eq!(r_same_e1.word, grant_words::PACT_TERMS_MALFORMED);
    assert_eq!(
        home.gate.folded.grant.pact_view(&named_resign_pact),
        Some(before_e1_view)
    );

    let CallAnswer::Done {
        output: out_resign,
        receipt: rec_resign,
    } = home.device_call(&lina, PACT_RESIGN, &named_e2, None)
    else {
        panic!("Lina Named grant.pact_resign should succeed");
    };
    assert!(out_resign.is_empty());
    assert_receipt_write_act(
        &home,
        &rec_resign,
        lina.id,
        PACT_RESIGN,
        act_kinds::PACT_RESIGN,
        &[lina_ord.0, g_resign.0],
    );
    assert_pact_resigned_epoch2(
        &home,
        &mut peer,
        named_resign_pact,
        named_resign_guest,
        &named_e2,
    );

    // (b') Non-increasing epoch (epoch 2 when already at epoch 2) with valid proofs refuses
    //      PACT_TERMS_MALFORMED and leaves the epoch-2 pact state unchanged.
    let dup_e2 = signed_terms(&home, &peer, "named-resign", 2, &[GuestPower::Read]);
    let before_dup_e2 = home
        .gate
        .folded
        .grant
        .pact_view(&named_resign_pact)
        .expect("before dup e2");
    let CallAnswer::Refused {
        refusal: r_dup_e2, ..
    } = home.device_call(&lina, PACT_RESIGN, &dup_e2, None)
    else {
        panic!("non-increasing epoch 2 with valid proofs must refuse");
    };
    assert_eq!(r_dup_e2.word, grant_words::PACT_TERMS_MALFORMED);
    assert_eq!(
        home.gate.folded.grant.pact_view(&named_resign_pact),
        Some(before_dup_e2)
    );

    home.take_back(g_resign);
    // Stored receipt retains actor, verb, and opening Grant id after take-back.
    assert_stored_receipt(
        &home,
        &rec_resign,
        lina.id,
        PACT_RESIGN,
        &[lina_ord.0, g_resign.0],
    );
    // Matrix 5: immediately after taking back `g_resign` (BEFORE changing Setting K, while
    // ordinary power still stands), a fresh `grant.pact_resign` on a live pact with valid higher
    // terms is refused closed and leaves the pact at epoch 1.
    let setting_e2 = signed_terms(
        &home,
        &peer,
        "setting-resign",
        2,
        &[GuestPower::Read, GuestPower::Propose],
    );
    assert_closed_write_refusal(home.device_call(&lina, PACT_RESIGN, &setting_e2, None));
    assert_eq!(
        home.gate
            .folded
            .grant
            .pact_view(&setting_resign_pact)
            .unwrap()
            .epoch,
        1
    );
    assert!(matches!(
        home.gate.folded.grant.grant(&lina_ord),
        Some((_, GrantState::Standing))
    ));

    // After take-back, Lina holds NO enduring maker rights on the pacts she touched.
    let heads_now = log::heads(&home.gate.store.snapshot());
    let try_maker_end = home.sign_device_act(
        &lina,
        act_kinds::PACT_END,
        &PactEnd {
            pact: named_resign_pact,
        },
        heads_now.clone(),
        None,
    );
    assert_eq!(
        home.try_commit_act(Holder::person(lina.id), try_maker_end)
            .unwrap_err()
            .word,
        grant_words::NOT_YOURS_TO_TAKE_BACK
    );
    let named_resign_gg = home
        .gate
        .folded
        .grant
        .pact(&named_resign_pact)
        .unwrap()
        .guests
        .keys()
        .copied()
        .next()
        .unwrap();
    let try_maker_gtb = home.sign_device_act(
        &lina,
        act_kinds::GUEST_TAKE_BACK,
        &GuestTakeBack {
            pact: named_resign_pact,
            grant: named_resign_gg,
        },
        heads_now,
        None,
    );
    assert_eq!(
        home.try_commit_act(Holder::person(lina.id), try_maker_gtb)
            .unwrap_err()
            .word,
        grant_words::NOT_YOURS_TO_TAKE_BACK
    );

    // -------------------------------------------------------------------------
    // 6. Change One: Setting K = true opens each verb; K = false closes again.
    //    Also capture pre-K-true heads for negative parent-evaluation test!
    // -------------------------------------------------------------------------
    let heads_before_k_true = log::heads(&home.gate.store.snapshot());
    let stale_resign_e2 = signed_terms(
        &home,
        &peer,
        "replay-resign",
        2,
        &[GuestPower::Read, GuestPower::Propose],
    );

    // 6a. grant.owner_open.hosted_guests = true
    let k_guests = key_for(&HOSTED_GUESTS);
    home.owner_set_key(k_guests.clone(), Value::Bool(true));
    let (expected_guests_k, _) = home.owner_done(HOSTED_GUESTS, &());
    let CallAnswer::Done {
        output: out_guests_k,
        receipt: rec_guests_k,
    } = home.device_call(&lina, HOSTED_GUESTS, &(), None)
    else {
        panic!("Lina SettingOpen grant.hosted_guests should succeed");
    };
    assert_eq!(out_guests_k, expected_guests_k);
    assert_stored_receipt(
        &home,
        &rec_guests_k,
        lina.id,
        HOSTED_GUESTS,
        &[lina_ord.0, owner_open_setting_basis(&k_guests)],
    );
    // Nested pack call stays closed even under K = true (`pact_owner` checks `called_by.is_none()`).
    let CallAnswer::Done {
        output: nested_under_k,
        ..
    } = home.device_call(&lina, VIA_HOSTED_GUESTS, &(), None)
    else {
        panic!("nested under K=true");
    };
    assert_eq!(nested_under_k, empty_guests_bytes);
    // RULED 2 guest invariant: under K = true, a guest still gets OwnerAccess::Closed at the
    // policy decision and peer's key is not a local vault member at the real Gate.
    let guest_decision = owner_access(
        &OwnerAccessIn {
            caller: Some(PersonId(peer.owner.0)),
            direct_eligible: true,
            verb: &HOSTED_GUESTS,
            at: &Reach::Vault,
            grants: &home.gate.folded.grant,
            people: &home.gate.folded.people,
            chain: &ParentChain::default(),
            authority_now: ts(home.now_ms).authority,
            recording_now: ts(home.now_ms).recording,
            pause_after: &Value::Int(0),
            setting_open: true,
        },
        |_| None,
    );
    assert_eq!(
        guest_decision,
        OwnerAccess::Closed,
        "guest never receives OwnerAccess::SettingOpen"
    );
    home.owner_set_key(k_guests, Value::Bool(false));
    let CallAnswer::Done {
        output: closed_guests_k,
        ..
    } = home.device_call(&lina, HOSTED_GUESTS, &(), None)
    else {
        panic!("closed after K = false");
    };
    assert_eq!(closed_guests_k, empty_guests_bytes);

    // 6b. grant.owner_open.pact_scoped = true
    let k_scoped = key_for(&PACT_SCOPED);
    home.owner_set_key(k_scoped.clone(), Value::Bool(true));
    let (expected_scoped_k, _) = home.owner_done(PACT_SCOPED, &read_pact);
    let CallAnswer::Done {
        output: out_scoped_k,
        receipt: rec_scoped_k,
    } = home.device_call(&lina, PACT_SCOPED, &read_pact, None)
    else {
        panic!("Lina SettingOpen grant.pact_scoped should succeed");
    };
    assert_eq!(out_scoped_k, expected_scoped_k);
    assert_stored_receipt(
        &home,
        &rec_scoped_k,
        lina.id,
        PACT_SCOPED,
        &[lina_ord.0, owner_open_setting_basis(&k_scoped)],
    );
    // Nested pack call for grant.pact_scoped stays closed even under K = true.
    let CallAnswer::Done {
        output: nested_scoped_under_k,
        ..
    } = home.device_call(&lina, VIA_PACT_SCOPED, &read_pact, None)
    else {
        panic!("nested pact_scoped under K=true");
    };
    assert_eq!(nested_scoped_under_k, none_pact_bytes);
    home.owner_set_key(k_scoped, Value::Bool(false));
    let CallAnswer::Done {
        output: closed_scoped_k,
        ..
    } = home.device_call(&lina, PACT_SCOPED, &read_pact, None)
    else {
        panic!("closed after K = false");
    };
    assert_eq!(closed_scoped_k, none_pact_bytes);

    // 6c. grant.owner_open.pact_disconnect = true
    let k_disc = key_for(&PACT_DISCONNECT);
    home.owner_set_key(k_disc.clone(), Value::Bool(true));
    // Nested pack call for grant.pact_disconnect stays closed even under K = true.
    assert_nested_write_refusal(home.device_call(
        &lina,
        VIA_PACT_DISCONNECT,
        &setting_disc_pact,
        None,
    ));
    assert_eq!(
        home.gate
            .folded
            .grant
            .pact_view(&setting_disc_pact)
            .unwrap()
            .state,
        PactState::Live
    );
    let CallAnswer::Done {
        output: out_disc_k,
        receipt: rec_disc_k,
    } = home.device_call(&lina, PACT_DISCONNECT, &setting_disc_pact, None)
    else {
        panic!("Lina SettingOpen grant.pact_disconnect should succeed");
    };
    assert!(out_disc_k.is_empty());
    assert_receipt_write_act(
        &home,
        &rec_disc_k,
        lina.id,
        PACT_DISCONNECT,
        act_kinds::PACT_END_V2,
        &[lina_ord.0, owner_open_setting_basis(&k_disc)],
    );
    assert_pact_disconnected(
        &home,
        setting_disc_pact,
        setting_disc_guest,
        setting_disc_gg,
    );
    // Pre-K-true signed disconnect act MUST be refused even while K = true now!
    let stale_disc_act = home.sign_device_act(
        &niko,
        act_kinds::PACT_END_V2,
        &PactEndV2 {
            peer_vault: peer.vault_id(),
            ending: PactEnding {
                pact: replay_disc_pact,
                kind: PactEndKind::Disconnect,
            },
            proof: None,
        },
        heads_before_k_true.clone(),
        None,
    );
    assert_eq!(
        home.try_commit_act(Holder::person(niko.id), stale_disc_act)
            .unwrap_err()
            .word,
        grant_words::OWNER_ONLY
    );
    assert_eq!(
        home.gate
            .folded
            .grant
            .pact_view(&replay_disc_pact)
            .unwrap()
            .state,
        PactState::Live
    );

    // 6d. grant.owner_open.pact_resign = true
    let k_resign = key_for(&PACT_RESIGN);
    home.owner_set_key(k_resign.clone(), Value::Bool(true));
    // Nested pack call for grant.pact_resign stays closed even under K = true.
    assert_nested_write_refusal(home.device_call(&lina, VIA_PACT_RESIGN, &setting_e2, None));
    assert_eq!(
        home.gate
            .folded
            .grant
            .pact_view(&setting_resign_pact)
            .unwrap()
            .epoch,
        1
    );
    let CallAnswer::Done {
        output: out_resign_k,
        receipt: rec_resign_k,
    } = home.device_call(&lina, PACT_RESIGN, &setting_e2, None)
    else {
        panic!("Lina SettingOpen grant.pact_resign should succeed");
    };
    assert!(out_resign_k.is_empty());
    assert_receipt_write_act(
        &home,
        &rec_resign_k,
        lina.id,
        PACT_RESIGN,
        act_kinds::PACT_RESIGN,
        &[lina_ord.0, owner_open_setting_basis(&k_resign)],
    );
    assert_pact_resigned_epoch2(
        &home,
        &mut peer,
        setting_resign_pact,
        setting_resign_guest,
        &setting_e2,
    );
    // Pre-K-true signed resign act MUST be refused even while K = true now!
    let stale_resign_act = home.sign_device_act(
        &niko,
        act_kinds::PACT_RESIGN,
        &stale_resign_e2,
        heads_before_k_true,
        None,
    );
    assert_eq!(
        home.try_commit_act(Holder::person(niko.id), stale_resign_act)
            .unwrap_err()
            .word,
        grant_words::OWNER_ONLY
    );
    assert_eq!(
        home.gate
            .folded
            .grant
            .pact_view(&replay_resign_pact)
            .unwrap()
            .epoch,
        1
    );

    // -------------------------------------------------------------------------
    // 7b. Agent eligibility (reads + disconnect) + guarded widening (WORLD_WIDENING
    //     still holds Agent's grant.pact_resign; never relaxed!).
    // -------------------------------------------------------------------------
    let scout_g_guests = home.give(Holder::person(scout.id), &[key_power_for(&HOSTED_GUESTS)]);
    let (owner_guests_for_agent, _) = home.owner_done(HOSTED_GUESTS, &());
    let CallAnswer::Done {
        output: scout_guests_out,
        receipt: scout_guests_rec,
    } = home.device_call(&scout, HOSTED_GUESTS, &(), None)
    else {
        panic!("Agent Named grant.hosted_guests should succeed");
    };
    assert_eq!(scout_guests_out, owner_guests_for_agent);
    assert_eq!(scout_guests_rec.actor, Holder::person(scout.id));
    assert_eq!(scout_guests_rec.under.last(), Some(&scout_g_guests.0));
    home.take_back(scout_g_guests);

    let scout_g_scoped = home.give(Holder::person(scout.id), &[key_power_for(&PACT_SCOPED)]);
    let (owner_scoped_for_agent, _) = home.owner_done(PACT_SCOPED, &read_pact);
    let CallAnswer::Done {
        output: scout_scoped_out,
        receipt: scout_scoped_rec,
    } = home.device_call(&scout, PACT_SCOPED, &read_pact, None)
    else {
        panic!("Agent Named grant.pact_scoped should succeed");
    };
    assert_eq!(scout_scoped_out, owner_scoped_for_agent);
    assert_eq!(scout_scoped_rec.actor, Holder::person(scout.id));
    assert_eq!(scout_scoped_rec.under.last(), Some(&scout_g_scoped.0));
    home.take_back(scout_g_scoped);

    let CallAnswer::Done {
        receipt: rec_agent_disc,
        ..
    } = home.device_call(&scout, PACT_DISCONNECT, &agent_disc_pact, None)
    else {
        panic!("Agent SettingOpen grant.pact_disconnect should succeed");
    };
    assert_receipt_write_act(
        &home,
        &rec_agent_disc,
        scout.id,
        PACT_DISCONNECT,
        act_kinds::PACT_END_V2,
        &[scout_ord.0, owner_open_setting_basis(&k_disc)],
    );
    assert_pact_disconnected(&home, agent_disc_pact, agent_disc_guest, agent_disc_gg);

    let agent_e2 = signed_terms(
        &home,
        &peer,
        "agent-resign",
        2,
        &[GuestPower::Read, GuestPower::Propose],
    );
    let agent_resign_ans = home.device_call(&scout, PACT_RESIGN, &agent_e2, None);
    assert!(
        matches!(agent_resign_ans, CallAnswer::Held { .. }),
        "guarded WORLD_WIDENING must still hold Agent's grant.pact_resign: {agent_resign_ans:?}"
    );
    assert_eq!(
        home.gate
            .folded
            .grant
            .pact_view(&agent_resign_pact)
            .unwrap()
            .epoch,
        1,
        "held Agent resign must not advance epoch"
    );

    // -------------------------------------------------------------------------
    // 7c. Never relaxed pact moves (offer, match, narrow, bogus peer proof,
    //     actor-bearing act, missing ordinary power at fold) while K = true!
    // -------------------------------------------------------------------------
    let heads_now = log::heads(&home.gate.store.snapshot());
    let fresh_e1 = signed_terms(&home, &peer, "never-relaxed", 1, &[GuestPower::Read]);
    let offer_act = home.sign_device_act(
        &lina,
        act_kinds::PACT_OFFER,
        &PactOffer {
            peer_vault: peer.vault_id(),
            terms: fresh_e1.terms.clone(),
        },
        heads_now.clone(),
        None,
    );
    assert_eq!(
        home.try_commit_act(Holder::person(lina.id), offer_act)
            .unwrap_err()
            .word,
        grant_words::OWNER_ONLY
    );
    let match_act = home.sign_device_act(
        &lina,
        act_kinds::PACT_MATCH,
        &fresh_e1,
        heads_now.clone(),
        None,
    );
    assert_eq!(
        home.try_commit_act(Holder::person(lina.id), match_act)
            .unwrap_err()
            .word,
        grant_words::OWNER_ONLY
    );
    let narrow_act = home.sign_device_act(
        &lina,
        act_kinds::PACT_NARROW,
        &PactNarrow {
            peer_vault: peer.vault_id(),
            terms: fresh_e1.terms.clone(),
            proof: None,
        },
        heads_now.clone(),
        None,
    );
    assert_eq!(
        home.try_commit_act(Holder::person(lina.id), narrow_act)
            .unwrap_err()
            .word,
        grant_words::OWNER_ONLY
    );
    let bad_peer_end = home.sign_device_act(
        &lina,
        act_kinds::PACT_END_V2,
        &PactEndV2 {
            peer_vault: peer.vault_id(),
            ending: PactEnding {
                pact: replay_disc_pact,
                kind: PactEndKind::Disconnect,
            },
            proof: Some(PactEndProof {
                proof: PactProof {
                    vault: peer.vault_id(),
                    signature: lina
                        .keys
                        .sign(
                            &lina.key,
                            PURPOSE_PACT_ENDING,
                            &PactEnding {
                                pact: replay_disc_pact,
                                kind: PactEndKind::Disconnect,
                            }
                            .signed_bytes(),
                        )
                        .expect("bad sig")
                        .to_stored(),
                },
                key: peer.party().key,
            }),
        },
        heads_now.clone(),
        None,
    );
    assert_eq!(
        home.try_commit_act(Holder::person(lina.id), bad_peer_end)
            .unwrap_err()
            .word,
        grant_words::PACT_PROOF_INVALID
    );
    // Actor-bearing act (body.actor = Some(lina)) is rejected at fold even while K = true.
    let actor_bearing = home.sign_device_act(
        &lina,
        act_kinds::PACT_END_V2,
        &PactEndV2 {
            peer_vault: peer.vault_id(),
            ending: PactEnding {
                pact: replay_disc_pact,
                kind: PactEndKind::Disconnect,
            },
            proof: None,
        },
        heads_now.clone(),
        Some(lina.id.0),
    );
    assert!(
        home.try_commit_act(Holder::person(lina.id), actor_bearing)
            .is_err()
    );

    // Actor-bearing raw PACT_RESIGN is also rejected at fold even while K = true.
    let actor_bearing_resign = home.sign_device_act(
        &lina,
        act_kinds::PACT_RESIGN,
        &stale_resign_e2,
        heads_now.clone(),
        Some(lina.id.0),
    );
    assert!(
        home.try_commit_act(Holder::person(lina.id), actor_bearing_resign)
            .is_err()
    );
    assert_eq!(
        home.gate
            .folded
            .grant
            .pact_view(&replay_resign_pact)
            .unwrap()
            .epoch,
        1
    );

    // Raw delegated local disconnect / re-sign for an unknown pact MUST be rejected without
    // creating a phantom pact record.
    let raw_unk_disc = home.sign_device_act(
        &lina,
        act_kinds::PACT_END_V2,
        &PactEndV2 {
            peer_vault: peer.vault_id(),
            ending: PactEnding {
                pact: unknown_pact,
                kind: PactEndKind::Disconnect,
            },
            proof: None,
        },
        heads_now.clone(),
        None,
    );
    assert_eq!(
        home.try_commit_act(Holder::person(lina.id), raw_unk_disc)
            .unwrap_err()
            .word,
        grant_words::UNKNOWN_PACT
    );
    assert!(home.gate.folded.grant.pact(&unknown_pact).is_none());

    let raw_unk_resign =
        home.sign_device_act(&lina, act_kinds::PACT_RESIGN, &unknown_e2, heads_now, None);
    assert_eq!(
        home.try_commit_act(Holder::person(lina.id), raw_unk_resign)
            .unwrap_err()
            .word,
        grant_words::UNKNOWN_PACT
    );
    assert!(
        home.gate
            .folded
            .grant
            .pact(&unknown_e2.terms.pact_id())
            .is_none()
    );

    // Match visible in working fold but ABSENT from delegate act's parents MUST be rejected for
    // delegated local disconnect and delegated local re-sign (even with K = true & ordinary power).
    let heads_before_late_match = log::heads(&home.gate.store.snapshot());
    let (late_match_pact, _, _) = create_live_pact(&mut home, &mut peer, "late-match");
    let blind_disc = home.sign_device_act(
        &niko,
        act_kinds::PACT_END_V2,
        &PactEndV2 {
            peer_vault: peer.vault_id(),
            ending: PactEnding {
                pact: late_match_pact,
                kind: PactEndKind::Disconnect,
            },
            proof: None,
        },
        heads_before_late_match.clone(),
        None,
    );
    assert!(
        home.try_commit_act(Holder::person(niko.id), blind_disc)
            .is_err(),
        "delegated disconnect whose parents lack pact_match must be refused"
    );
    assert_eq!(
        home.gate
            .folded
            .grant
            .pact_view(&late_match_pact)
            .unwrap()
            .state,
        PactState::Live
    );

    let late_match_e2 = signed_terms(
        &home,
        &peer,
        "late-match",
        2,
        &[GuestPower::Read, GuestPower::Propose],
    );
    let blind_resign = home.sign_device_act(
        &niko,
        act_kinds::PACT_RESIGN,
        &late_match_e2,
        heads_before_late_match,
        None,
    );
    assert!(
        home.try_commit_act(Holder::person(niko.id), blind_resign)
            .is_err(),
        "delegated resign whose parents lack pact_match must be refused"
    );
    assert_eq!(
        home.gate
            .folded
            .grant
            .pact_view(&late_match_pact)
            .unwrap()
            .epoch,
        1
    );

    // Delegate holding K = true WITHOUT ordinary power cannot commit raw pact_end_v2 OR pact_resign
    // (proving `signer_holds` is enforced on both disconnect and re-sign).
    let unpowered = home.invite_person("Tessa", PersonKind::Human);
    let heads_now = log::heads(&home.gate.store.snapshot());
    let unpowered_disc = home.sign_device_act(
        &unpowered,
        act_kinds::PACT_END_V2,
        &PactEndV2 {
            peer_vault: peer.vault_id(),
            ending: PactEnding {
                pact: replay_disc_pact,
                kind: PactEndKind::Disconnect,
            },
            proof: None,
        },
        heads_now.clone(),
        None,
    );
    assert_eq!(
        home.try_commit_act(Holder::person(unpowered.id), unpowered_disc)
            .unwrap_err()
            .word,
        grant_words::OWNER_ONLY
    );
    assert_eq!(
        home.gate
            .folded
            .grant
            .pact_view(&replay_disc_pact)
            .unwrap()
            .state,
        PactState::Live
    );

    let unpowered_resign = home.sign_device_act(
        &unpowered,
        act_kinds::PACT_RESIGN,
        &stale_resign_e2,
        heads_now,
        None,
    );
    assert_eq!(
        home.try_commit_act(Holder::person(unpowered.id), unpowered_resign)
            .unwrap_err()
            .word,
        grant_words::OWNER_ONLY
    );
    assert_eq!(
        home.gate
            .folded
            .grant
            .pact_view(&replay_resign_pact)
            .unwrap()
            .epoch,
        1
    );

    // Close both write keys back to false and verify fresh calls close again.
    home.owner_set_key(k_disc, Value::Bool(false));
    home.owner_set_key(k_resign, Value::Bool(false));
    assert_closed_write_refusal(home.device_call(&lina, PACT_DISCONNECT, &replay_disc_pact, None));
    assert_closed_write_refusal(home.device_call(&lina, PACT_RESIGN, &stale_resign_e2, None));

    // -------------------------------------------------------------------------
    // 7d. Historical refold after all openings are revoked and all K = false:
    //     every accepted delegate disconnect & resign still stands intact!
    // -------------------------------------------------------------------------
    let t_refold = home.next_time();
    let read_state = home.gate.read_state(t_refold);
    let refolded = refold(&read_state, 0)
        .expect("full refold succeeds")
        .next
        .grant;

    for disc_pact in [
        owner_disc_pact,
        named_disc_pact,
        setting_disc_pact,
        agent_disc_pact,
    ] {
        let view = refolded.pact_view(&disc_pact).expect("refolded disc view");
        assert_eq!(view.state, PactState::Disconnected, "{disc_pact:?}");
        assert_eq!(view.in_force, None, "{disc_pact:?}");
        assert_eq!(refolded.pact(&disc_pact).unwrap().made_by, home.owner);
    }
    for (resign_pact, expected_terms) in [
        (owner_resign_pact, &owner_e2.terms),
        (named_resign_pact, &named_e2.terms),
        (setting_resign_pact, &setting_e2.terms),
    ] {
        let view = refolded
            .pact_view(&resign_pact)
            .expect("refolded resign view");
        assert_eq!(view.state, PactState::Live, "{resign_pact:?}");
        assert_eq!(view.epoch, 2, "{resign_pact:?}");
        assert_eq!(view.in_force.as_ref(), Some(expected_terms));
        assert_eq!(refolded.pact(&resign_pact).unwrap().made_by, home.owner);
    }
    assert_eq!(
        refolded.pact_view(&replay_disc_pact).unwrap().state,
        PactState::Live
    );
    assert_eq!(refolded.pact_view(&replay_resign_pact).unwrap().epoch, 1);
    let late_view = refolded
        .pact_view(&late_match_pact)
        .expect("refolded late-match view");
    assert_eq!(late_view.state, PactState::Live);
    assert_eq!(late_view.epoch, 1);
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

fn assert_opening_required_refusal(
    home: &Env,
    verb: &Name,
    expected_key: &Name,
    ans: CallAnswer,
) -> Refusal {
    let CallAnswer::Refused { refusal, receipt } = ans else {
        panic!("expected Refused({verb}), got {ans:?}");
    };
    let expected_why = format!("An Owner opening is required for {expected_key}.");
    assert_eq!(refusal.word, core_gate::words::OPENING_REQUIRED, "{verb}");
    assert_eq!(refusal.why, expected_why, "{verb}");
    assert_eq!(
        opening_key(&refusal, verb),
        Some(expected_key.clone()),
        "{verb}"
    );
    let receipt = receipt.expect("refused receipt must be returned");
    assert_eq!(receipt.verb, *verb);
    assert_eq!(receipt.end, ReceiptEnd::Refused);
    assert_eq!(receipt.word, Some(core_gate::words::OPENING_REQUIRED));
    assert!(receipt.acts.is_empty(), "refused write must log zero acts");
    let stored = read_receipt(&home.gate.store.snapshot(), &receipt.id)
        .expect("refused receipt must be stored");
    assert_eq!(stored, receipt);
    refusal
}

fn assert_closed_after_ask_go<T: Serialize>(
    home: &mut Env,
    dev: &Device,
    verb: &Name,
    expected_key: &Name,
    args: &T,
    live_pact: PactId,
) -> Refusal {
    let heads_before = log::heads(&home.gate.store.snapshot());
    let pact_before = home.gate.folded.grant.pact_view(&live_pact);
    let call_id = home.next_call(&format!("ask-go-{}", verb.as_str()));

    let CallAnswer::Held { held, receipt } =
        home.device_call_with_id(dev, call_id, verb.clone(), args, None)
    else {
        panic!("expected Held under AlwaysAsk for {verb}");
    };
    assert_eq!(receipt.end, ReceiptEnd::Held);
    assert!(
        read_held(&home.gate.store.snapshot(), &held).is_some(),
        "held row must exist before ask answer"
    );

    home.approve_all_open_asks();
    let report = home.tick();
    assert!(
        read_held(&home.gate.store.snapshot(), &held).is_none(),
        "held row must clear after ask go"
    );
    assert_eq!(
        report.refused.len(),
        1,
        "expected one refused resume for {verb}: {:?}",
        report.refused
    );
    let expected_why = format!("An Owner opening is required for {expected_key}.");
    let resumed_refusal = &report.refused[0];
    assert_eq!(resumed_refusal.word, core_gate::words::OPENING_REQUIRED);
    assert_eq!(resumed_refusal.why, expected_why);
    assert_eq!(
        opening_key(resumed_refusal, verb),
        Some(expected_key.clone())
    );
    let refused_receipt = report
        .receipts
        .iter()
        .find(|r| r.verb == *verb && r.end == ReceiptEnd::Refused)
        .expect("resumed refusal receipt must be in tick report");
    assert_eq!(
        refused_receipt.word,
        Some(core_gate::words::OPENING_REQUIRED)
    );
    assert!(refused_receipt.acts.is_empty());
    let stored = read_receipt(&home.gate.store.snapshot(), &refused_receipt.id)
        .expect("resumed refused receipt must be stored");
    assert_eq!(&stored, refused_receipt);

    // Retelling the exact same CallId yields the exact same gate.opening_required refusal.
    let retold_ans = home.device_call_with_id(dev, call_id, verb.clone(), args, None);
    let retold = assert_opening_required_refusal(home, verb, expected_key, retold_ans);
    assert_eq!(&retold, resumed_refusal);
    assert_eq!(
        log::heads(&home.gate.store.snapshot()),
        heads_before,
        "closed write after ask go must mutate zero log heads"
    );
    assert_eq!(
        home.gate.folded.grant.pact_view(&live_pact),
        pact_before,
        "closed write after ask go must mutate zero pact state"
    );
    retold
}

#[test]
fn opening_signal_pacts() {
    let mut home = Env::open_home();
    let mut peer = Env::open_peer();

    let empty_guests_bytes = encode_args(&Vec::<HostedGuestRow>::new());
    let none_pact_bytes = encode_args(&None::<PactView>);
    let unknown_pact = PactId::of(&[b"opening-signal-no-such-pact"]);

    let (live_pact, _live_guest, _live_gg) = create_live_pact(&mut home, &mut peer, "sig-live");
    let (dead_pact, _dead_guest, _dead_gg) = create_live_pact(&mut home, &mut peer, "sig-dead");
    home.owner_done(PACT_DISCONNECT, &dead_pact);

    let live_e1 = signed_terms(&home, &peer, "sig-live", 1, &[GuestPower::Read]);
    let live_e2 = signed_terms(
        &home,
        &peer,
        "sig-live",
        2,
        &[GuestPower::Read, GuestPower::Propose],
    );
    let unknown_e2 = signed_terms(
        &home,
        &peer,
        "sig-unknown",
        2,
        &[GuestPower::Read, GuestPower::Propose],
    );
    let dead_e2 = signed_terms(
        &home,
        &peer,
        "sig-dead",
        2,
        &[GuestPower::Read, GuestPower::Propose],
    );

    let lina = home.invite_person("Lina", PersonKind::Human);
    let niko = home.invite_person("Niko", PersonKind::Human);
    let unbound = {
        let mut keys = Keystore::in_memory();
        let key = keys.generate();
        Device {
            id: niko.id,
            keys,
            key,
        }
    };

    home.give_role(
        Holder::person(lina.id),
        Some(roles::MEMBER),
        &[
            HOSTED_GUESTS,
            powers::READ,
            PACT_DISCONNECT,
            PACT_RESIGN,
            VIA_HOSTED_GUESTS,
            VIA_PACT_SCOPED,
            VIA_PACT_DISCONNECT,
            VIA_PACT_RESIGN,
        ],
    );
    home.give(
        Holder::machine(home.gate.machine),
        &[HOSTED_GUESTS, powers::READ, PACT_DISCONNECT, PACT_RESIGN],
    );

    let k_disc = key_for(&PACT_DISCONNECT);
    let k_resign = key_for(&PACT_RESIGN);
    assert_eq!(k_disc, Name::new("grant.owner_open.pact_disconnect"));
    assert_eq!(k_resign, Name::new("grant.owner_open.pact_resign"));

    // -------------------------------------------------------------------------
    // 1a. Closed direct-self writes with NO ask wait: exact gate.opening_required,
    //     why, opening_key, stored refused receipt, retell, no existence oracle,
    //     zero log/pact mutation, and zero open asks.
    // -------------------------------------------------------------------------
    let heads_0 = log::heads(&home.gate.store.snapshot());
    let pact_0 = home.gate.folded.grant.pact_view(&live_pact);
    let asks_0 = home.open_asks().len();

    let disc_present_id = home.next_call("disc-present");
    let ans_r_disc_present =
        home.device_call_with_id(&lina, disc_present_id, PACT_DISCONNECT, &live_pact, None);
    let r_disc_present =
        assert_opening_required_refusal(&home, &PACT_DISCONNECT, &k_disc, ans_r_disc_present);
    let ans_r_disc_retell =
        home.device_call_with_id(&lina, disc_present_id, PACT_DISCONNECT, &live_pact, None);
    let r_disc_retell =
        assert_opening_required_refusal(&home, &PACT_DISCONNECT, &k_disc, ans_r_disc_retell);
    assert_eq!(r_disc_retell, r_disc_present);

    let disc_absent_id = home.next_call("disc-absent");
    let ans_r_disc_absent =
        home.device_call_with_id(&lina, disc_absent_id, PACT_DISCONNECT, &unknown_pact, None);
    let r_disc_absent =
        assert_opening_required_refusal(&home, &PACT_DISCONNECT, &k_disc, ans_r_disc_absent);
    assert_eq!(
        r_disc_present, r_disc_absent,
        "closed disconnect must not reveal whether pact exists"
    );

    let resign_present_id = home.next_call("resign-present");
    let ans_r_resign_present =
        home.device_call_with_id(&lina, resign_present_id, PACT_RESIGN, &live_e2, None);
    let r_resign_present =
        assert_opening_required_refusal(&home, &PACT_RESIGN, &k_resign, ans_r_resign_present);
    let ans_r_resign_retell =
        home.device_call_with_id(&lina, resign_present_id, PACT_RESIGN, &live_e2, None);
    let r_resign_retell =
        assert_opening_required_refusal(&home, &PACT_RESIGN, &k_resign, ans_r_resign_retell);
    assert_eq!(r_resign_retell, r_resign_present);

    let resign_absent_id = home.next_call("resign-absent");
    let ans_r_resign_absent =
        home.device_call_with_id(&lina, resign_absent_id, PACT_RESIGN, &unknown_e2, None);
    let r_resign_absent =
        assert_opening_required_refusal(&home, &PACT_RESIGN, &k_resign, ans_r_resign_absent);
    assert_eq!(
        r_resign_present, r_resign_absent,
        "closed resign must not reveal whether pact exists"
    );

    assert_eq!(log::heads(&home.gate.store.snapshot()), heads_0);
    assert_eq!(home.gate.folded.grant.pact_view(&live_pact), pact_0);
    assert_eq!(home.open_asks().len(), asks_0, "no ask filed without wait");

    // -------------------------------------------------------------------------
    // 1b. Closed direct-self writes AFTER an ask's go (AlwaysAsk policy),
    //     plus opened callers (Named Grant and SettingOpen) still wait!
    // -------------------------------------------------------------------------
    home.set_class_mode(lina.id, classes::REVERSIBLE_WORK, Mode::AlwaysAsk);
    home.set_class_mode(lina.id, classes::WIDEN_OTHERS_GRANT, Mode::AlwaysAsk);

    let r_disc_ask_present = assert_closed_after_ask_go(
        &mut home,
        &lina,
        &PACT_DISCONNECT,
        &k_disc,
        &live_pact,
        live_pact,
    );
    let r_disc_ask_absent = assert_closed_after_ask_go(
        &mut home,
        &lina,
        &PACT_DISCONNECT,
        &k_disc,
        &unknown_pact,
        live_pact,
    );
    assert_eq!(r_disc_ask_present, r_disc_ask_absent);
    assert_eq!(r_disc_ask_present, r_disc_present);

    let r_resign_ask_present = assert_closed_after_ask_go(
        &mut home,
        &lina,
        &PACT_RESIGN,
        &k_resign,
        &live_e2,
        live_pact,
    );
    let r_resign_ask_absent = assert_closed_after_ask_go(
        &mut home,
        &lina,
        &PACT_RESIGN,
        &k_resign,
        &unknown_e2,
        live_pact,
    );
    assert_eq!(r_resign_ask_present, r_resign_ask_absent);
    assert_eq!(r_resign_ask_present, r_resign_present);

    // Under AlwaysAsk, a Named-opened caller still yields Held (does not bypass Check-in).
    let g_named_both = home.give(
        Holder::person(lina.id),
        &[key_power_for(&PACT_DISCONNECT), key_power_for(&PACT_RESIGN)],
    );
    let heads_named = log::heads(&home.gate.store.snapshot());
    for (verb, ans) in [
        (
            PACT_DISCONNECT,
            home.device_call(&lina, PACT_DISCONNECT, &live_pact, None),
        ),
        (
            PACT_RESIGN,
            home.device_call(&lina, PACT_RESIGN, &live_e2, None),
        ),
    ] {
        let CallAnswer::Held { held, receipt } = ans else {
            panic!("Named-opened caller under AlwaysAsk must still wait for {verb}: {ans:?}");
        };
        assert_eq!(receipt.end, ReceiptEnd::Held);
        assert!(read_held(&home.gate.store.snapshot(), &held).is_some());
    }
    assert_eq!(log::heads(&home.gate.store.snapshot()), heads_named);
    home.deny_all_open_asks();
    let _ = home.tick();
    home.take_back(g_named_both);

    // Under AlwaysAsk, a SettingOpen caller (K = true) still yields Held too.
    home.owner_set_key(k_disc.clone(), Value::Bool(true));
    home.owner_set_key(k_resign.clone(), Value::Bool(true));
    let heads_setting = log::heads(&home.gate.store.snapshot());
    for (verb, ans) in [
        (
            PACT_DISCONNECT,
            home.device_call(&lina, PACT_DISCONNECT, &live_pact, None),
        ),
        (
            PACT_RESIGN,
            home.device_call(&lina, PACT_RESIGN, &live_e2, None),
        ),
    ] {
        let CallAnswer::Held { held, receipt } = ans else {
            panic!("SettingOpen caller under AlwaysAsk must still wait for {verb}: {ans:?}");
        };
        assert_eq!(receipt.end, ReceiptEnd::Held);
        assert!(read_held(&home.gate.store.snapshot(), &held).is_some());
    }
    assert_eq!(log::heads(&home.gate.store.snapshot()), heads_setting);
    home.deny_all_open_asks();
    let _ = home.tick();
    home.owner_set_key(k_disc.clone(), Value::Bool(false));
    home.owner_set_key(k_resign.clone(), Value::Bool(false));

    // Switch AlwaysAsk off for the negative & validation controls below.
    home.set_class_mode(lina.id, classes::REVERSIBLE_WORK, Mode::NeverAsk);
    home.set_class_mode(lina.id, classes::WIDEN_OTHERS_GRANT, Mode::NeverAsk);

    // -------------------------------------------------------------------------
    // 2. Independent refusal & masked-read controls: NEVER gate.opening_required.
    // -------------------------------------------------------------------------
    // 2a. Nested pack calls (`called_by.is_some()`): OWNERS_ONLY.
    for (verb, ans) in [
        (
            VIA_PACT_DISCONNECT,
            home.device_call(&lina, VIA_PACT_DISCONNECT, &live_pact, None),
        ),
        (
            VIA_PACT_DISCONNECT,
            home.owner_call(VIA_PACT_DISCONNECT, &live_pact),
        ),
        (
            VIA_PACT_RESIGN,
            home.device_call(&lina, VIA_PACT_RESIGN, &live_e2, None),
        ),
        (VIA_PACT_RESIGN, home.owner_call(VIA_PACT_RESIGN, &live_e2)),
    ] {
        let r = assert_nested_write_refusal(ans);
        assert_eq!(opening_key(&r, &verb), None);
    }

    // 2b. Acting-for-another (`actor != for_whom`): OWNERS_ONLY.
    let g_niko = home.give_role(
        Holder::person(niko.id),
        Some(roles::MEMBER),
        &[HOSTED_GUESTS, powers::READ, PACT_DISCONNECT, PACT_RESIGN],
    );
    let for_niko = Some(Holder::person(niko.id));
    for (verb, ans) in [
        (
            PACT_DISCONNECT,
            home.device_call(&lina, PACT_DISCONNECT, &live_pact, for_niko),
        ),
        (
            PACT_DISCONNECT,
            home.owner_call_raw(PACT_DISCONNECT, encode_args(&live_pact), for_niko),
        ),
        (
            PACT_RESIGN,
            home.device_call(&lina, PACT_RESIGN, &live_e2, for_niko),
        ),
        (
            PACT_RESIGN,
            home.owner_call_raw(PACT_RESIGN, encode_args(&live_e2), for_niko),
        ),
    ] {
        let CallAnswer::Refused { refusal, receipt } = ans else {
            panic!("acting-for-another {verb} must refuse: {ans:?}");
        };
        assert_eq!(refusal.word, OWNERS_ONLY, "{verb}");
        assert_eq!(opening_key(&refusal, &verb), None);
        if let Some(rec) = receipt {
            assert_eq!(rec.word, Some(OWNERS_ONLY));
        }
    }
    home.take_back(g_niko);

    // 2c. Non-person caller (Machine): ACTOR_NOT_A_PERSON (direct on pact_disconnect
    //     with NeverAsk for Everyone, and Held under WORLD_WIDENING on pact_resign ->
    //     ACTOR_NOT_A_PERSON after ask go).
    {
        let about = Subject::Class(classes::REVERSIBLE_WORK);
        let author = Author::PolicyHolder(home.owner);
        let row = ModeRow {
            id: mode_row_id(&about, &Reach::Vault, &Whom::Everyone, &author),
            about,
            at: Reach::Vault,
            whom: Whom::Everyone,
            mode: Mode::NeverAsk,
            author,
        };
        home.owner_done(WRITE_MODE_ROW, &ModeChange::Put(row));
    }
    let mach_disc_ans = home.machine_call(PACT_DISCONNECT, &live_pact);
    let CallAnswer::Refused {
        refusal: r_mach_disc,
        ..
    } = mach_disc_ans
    else {
        panic!("machine calling pact_disconnect must refuse, got {mach_disc_ans:?}");
    };
    assert_eq!(r_mach_disc.word, ACTOR_NOT_A_PERSON);
    assert_eq!(opening_key(&r_mach_disc, &PACT_DISCONNECT), None);

    match home.machine_call(PACT_RESIGN, &live_e2) {
        CallAnswer::Refused { refusal, .. } => {
            assert_eq!(refusal.word, ACTOR_NOT_A_PERSON);
            assert_eq!(opening_key(&refusal, &PACT_RESIGN), None);
        }
        CallAnswer::Held { held, receipt } => {
            assert_eq!(receipt.end, ReceiptEnd::Held);
            assert_eq!(receipt.word, None);
            assert!(read_held(&home.gate.store.snapshot(), &held).is_some());
        }
        other => panic!("unexpected machine pact_resign answer: {other:?}"),
    }

    // 2d. Unbound key: KEY_NOT_BOUND.
    for (verb, ans) in [
        (
            PACT_DISCONNECT,
            home.device_call(&unbound, PACT_DISCONNECT, &live_pact, None),
        ),
        (
            PACT_RESIGN,
            home.device_call(&unbound, PACT_RESIGN, &live_e2, None),
        ),
    ] {
        let CallAnswer::Refused { refusal, .. } = ans else {
            panic!("unbound key {verb} must refuse: {ans:?}");
        };
        assert_eq!(refusal.word, core_people::words::KEY_NOT_BOUND, "{verb}");
        assert_eq!(opening_key(&refusal, &verb), None);
    }

    // 2e. Opened caller validation failures: exact grant.* words, never gate.opening_required.
    let g_val = home.give(
        Holder::person(lina.id),
        &[key_power_for(&PACT_DISCONNECT), key_power_for(&PACT_RESIGN)],
    );
    let mut wrong_peer_e2 = live_e2.clone();
    wrong_peer_e2.peer_vault = home.vault_id();
    let mut forged_e2 = live_e2.clone();
    forged_e2.proofs[0] = PactProof {
        vault: home.vault_id(),
        signature: lina
            .keys
            .sign(
                &lina.key,
                PURPOSE_PACT_TERMS,
                &forged_e2.terms.signed_bytes(),
            )
            .expect("sign forged")
            .to_stored(),
    };
    let val_cases = [
        (
            PACT_DISCONNECT,
            home.device_call(&lina, PACT_DISCONNECT, &unknown_pact, None),
            grant_words::UNKNOWN_PACT,
        ),
        (
            PACT_RESIGN,
            home.device_call(&lina, PACT_RESIGN, &unknown_e2, None),
            grant_words::UNKNOWN_PACT,
        ),
        (
            PACT_RESIGN,
            home.device_call(&lina, PACT_RESIGN, &dead_e2, None),
            grant_words::PACT_NOT_STANDING,
        ),
        (
            PACT_RESIGN,
            home.device_call(&lina, PACT_RESIGN, &wrong_peer_e2, None),
            grant_words::PACT_TERMS_MALFORMED,
        ),
        (
            PACT_RESIGN,
            home.device_call(&lina, PACT_RESIGN, &live_e1, None),
            grant_words::PACT_TERMS_MALFORMED,
        ),
        (
            PACT_RESIGN,
            home.device_call(&lina, PACT_RESIGN, &forged_e2, None),
            grant_words::PACT_PROOF_INVALID,
        ),
    ];
    for (verb, ans, expected_word) in val_cases {
        let CallAnswer::Refused { refusal, .. } = ans else {
            panic!("expected validation refusal {expected_word} for {verb}, got {ans:?}");
        };
        assert_eq!(refusal.word, expected_word, "{verb}");
        assert_eq!(opening_key(&refusal, &verb), None);
    }
    home.take_back(g_val);

    // 2f. Masked reads (`grant.hosted_guests`, `grant.pact_scoped`): Done empty, Applied, word None.
    for (verb, ans, expected_bytes) in [
        (
            HOSTED_GUESTS,
            home.device_call(&lina, HOSTED_GUESTS, &(), None),
            &empty_guests_bytes,
        ),
        (
            PACT_SCOPED,
            home.device_call(&lina, PACT_SCOPED, &live_pact, None),
            &none_pact_bytes,
        ),
        (
            PACT_SCOPED,
            home.device_call(&lina, PACT_SCOPED, &unknown_pact, None),
            &none_pact_bytes,
        ),
    ] {
        let CallAnswer::Done { output, receipt } = ans else {
            panic!("masked read {verb} must answer Done: {ans:?}");
        };
        assert_eq!(&output, expected_bytes, "{verb}");
        assert_eq!(receipt.end, ReceiptEnd::Applied, "{verb}");
        assert_eq!(receipt.word, None, "{verb}");
        let stored = read_receipt(&home.gate.store.snapshot(), &receipt.id)
            .expect("masked read receipt stored");
        assert_eq!(stored.end, ReceiptEnd::Applied);
        assert_eq!(stored.word, None);
    }

    // -------------------------------------------------------------------------
    // 3. No-Gate core body bench: closure and custom OwnerAccessHandle spy.
    // -------------------------------------------------------------------------
    let verbs = core_gate::core_body::all();
    let find_verb = |name: &Name| {
        verbs
            .iter()
            .find(|v| v.decl.name == *name)
            .unwrap_or_else(|| panic!("missing core verb {name}"))
    };
    let v_disc = find_verb(&PACT_DISCONNECT);
    let v_resign = find_verb(&PACT_RESIGN);
    let v_guests = find_verb(&HOSTED_GUESTS);
    let v_scoped = find_verb(&PACT_SCOPED);

    let snap = home.gate.store.snapshot();
    let disc_input = ActInput {
        args: encode_args(&live_pact),
        ..ActInput::default()
    }
    .encode();
    let resign_input = ActInput {
        args: encode_args(&live_e2),
        ..ActInput::default()
    }
    .encode();
    let guests_input = ActInput::default().encode();
    let scoped_input = ActInput {
        args: encode_args(&live_pact),
        ..ActInput::default()
    }
    .encode();

    let make_cx = |actor: Holder, for_whom: Holder| ActContext {
        actor,
        for_whom,
        place: vault_place(),
        settings: Default::default(),
        at: ts(9_000).recording,
        act: Id::of(TEST_P, &[b"bench-act"]),
        scope: ScopeValue::nothing(actor.id, ts(9_000).recording),
    };
    let no_blobs = |_key: &core_rows::store::RowKey| Vec::new();
    let no_children = |_key: &core_rows::store::RowKey, _field: &str| Vec::new();
    // 3a. Closure handle (`|| OwnerAccess::Closed`) returns gate.owners_only verbatim
    //     and arms nothing (`closed_write == None`).
    let closed_closure = || OwnerAccess::Closed;
    let lina_cx = make_cx(Holder::person(lina.id), Holder::person(lina.id));
    let closure_facts = CoreFacts {
        folded: &home.gate.folded,
        tables: &home.gate.tables,
        machine: home.gate.machine,
        copy: home.gate.copy,
        times: ts(9_000),
        signer: None,
        large_bytes_of: &no_blobs,
        called_by: None,
        parent_fields: &[],
        children_in_vault: &no_children,
        owner_access_of: &closed_closure,
    };
    for (verb, input) in [(v_disc, &disc_input), (v_resign, &resign_input)] {
        let err = (verb.run)(&lina_cx, &snap, input, &closure_facts)
            .expect_err("no-Gate closed write must return Refusal");
        assert_eq!(err.word, OWNERS_ONLY, "{}", verb.decl.name);
        assert_eq!(opening_key(&err, &verb.decl.name), None);
        assert_eq!(
            closed_write(&verb.decl, OwnerAccess::Closed, &err),
            None,
            "closure handle must arm nothing for {}",
            verb.decl.name
        );
    }

    // 3b. Custom OwnerAccessHandle spy: verify check/deny_opening counts across
    //     direct-self Closed, acting-for-another, nested pack, non-person, and masked reads.
    let run_spy = |verb: &core_gate::CoreVerb,
                   cx: &ActContext,
                   input: &[u8],
                   called_by: Option<&Name>,
                   decision: OwnerAccess| {
        let spy = SpyOwnerAccess::new(decision);
        let facts = CoreFacts {
            folded: &home.gate.folded,
            tables: &home.gate.tables,
            machine: home.gate.machine,
            copy: home.gate.copy,
            times: ts(9_000),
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

    for (verb, input) in [(v_disc, &disc_input), (v_resign, &resign_input)] {
        // Direct-self Closed: check == 1, deny_opening == 1, returns OWNERS_ONLY verbatim.
        let (res, checks, denials, denied) =
            run_spy(verb, &lina_cx, input, None, OwnerAccess::Closed);
        let err = res.expect_err("direct-self closed write refuses");
        assert_eq!(err.word, OWNERS_ONLY);
        assert_eq!(checks, 1);
        assert_eq!(denials, 1);
        assert_eq!(denied, Some(err));

        // Acting-for-another: check == 0, deny_opening == 0, returns OWNERS_ONLY.
        let other_cx = make_cx(Holder::person(lina.id), Holder::person(niko.id));
        let (res, checks, denials, _) = run_spy(verb, &other_cx, input, None, OwnerAccess::Closed);
        assert_eq!(res.unwrap_err().word, OWNERS_ONLY);
        assert_eq!((checks, denials), (0, 0));

        // Nested pack call: check == 0, deny_opening == 0, returns OWNERS_ONLY.
        let (res, checks, denials, _) = run_spy(
            verb,
            &lina_cx,
            input,
            Some(&PROBE_PACK),
            OwnerAccess::Closed,
        );
        assert_eq!(res.unwrap_err().word, OWNERS_ONLY);
        assert_eq!((checks, denials), (0, 0));

        // Non-person (Machine & Pack): check == 0, deny_opening == 0, ACTOR_NOT_A_PERSON.
        for actor in [Holder::machine(home.gate.machine), pack_holder(&PROBE_PACK)] {
            let np_cx = make_cx(actor, actor);
            let (res, checks, denials, _) = run_spy(verb, &np_cx, input, None, OwnerAccess::Closed);
            assert_eq!(res.unwrap_err().word, ACTOR_NOT_A_PERSON);
            assert_eq!((checks, denials), (0, 0));
        }
    }

    // Masked reads never invoke deny_opening under OwnerAccess::Closed.
    for (verb, input, expected) in [
        (v_guests, &guests_input, &empty_guests_bytes),
        (v_scoped, &scoped_input, &none_pact_bytes),
    ] {
        let (res, checks, denials, denied) =
            run_spy(verb, &lina_cx, input, None, OwnerAccess::Closed);
        let ans = res.expect("masked read returns Ok");
        assert_eq!(&ans.output, expected);
        assert_eq!(checks, 1);
        assert_eq!(denials, 0);
        assert_eq!(denied, None);
    }

    // Live pact remained completely untouched throughout the entire negative/closed suite.
    assert_eq!(
        home.gate
            .folded
            .grant
            .pact_view(&live_pact)
            .expect("live pact intact")
            .state,
        PactState::Live
    );
    assert_eq!(
        home.gate
            .folded
            .grant
            .pact_view(&live_pact)
            .expect("live pact intact")
            .epoch,
        1
    );
}
