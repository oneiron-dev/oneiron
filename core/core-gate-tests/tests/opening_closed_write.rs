//! Row opening-closed-write (ruling 0015, points 2 and 3): at the shared Closed write exit the Gate surfaces ONE
//! declared refusal word, `gate.opening_required`, and the exact key `K` of the branch, and nothing else.
//!
//! A probe pack's families each end their Closed Owner branch in a way of their own: a terminal denial signalled on
//! the bound check (`deny_opening`), the program path's hook (`closed_write`), a word of their own, a narrower
//! success, a masking read. Only the signalled denial of an actual write, with `K` declared and not `true` in force,
//! is bound to the word; it is the same on the Gate's answer, the receipt, a nested call's result and a retell.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_checkin::{Author, Mode, ModeRow, Reply, Subject, Whom, classes::REVERSIBLE_WORK};
use core_decls::grant::{
    GrantKind, Holder, OwnerAccess, Reach, owner_open_key, pack_holder, powers,
};
use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, SlotValue, Value};
use core_gate::call::invitee::accept_on_own_proof;
use core_gate::call::{HandedValue, closed_write, deny_opening, opening_key};
use core_gate::commit::read_receipt;
use core_gate::core_body::part_b::checkin::{AnswerArgs, ModeChange, OpenAskSeen};
use core_gate::core_body::part_b::people::{InviteArgs, Invited};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::tick::TickBudget;
use core_gate::types::{CoreAnswer, CoreFacts, CoreVerb};
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, Receipt, ReceiptEnd, Times};
use core_grant::fold::Give;
use core_grant::judge::setting_key_power;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, BoundEnvelope, CompiledBody, CoreCalls, Declaration,
    EffectDecl, HookOutcome, HookPoint, InnerCall, Pin, PortAnswer, PortCall, Undo, VerbDecl,
    Version,
};
use core_people::{PersonId, PersonKind, Presented};
use core_rows::memory::{
    Filter, Found, MemoryCalls, NewRecord, Query, RecordId, Seen, WriteContext,
};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, BlobHash, ByteRange, Draft, KindDecl, Row, RowKey, Shape, View};
use core_secret::{KeyHandle, Keystore};
use core_setting::SettingPlace;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::Arc;

const OPENING: Name = Name::new("gate.opening_required");
const PACK: Name = Name::new("opening_probe");
/// A write whose family signals its denial on the bound check.
const VERB_WRITE: Name = Name::new("opening_probe.write");
/// A write on a program path: the hook gives the bound denial before the family propagates it.
const VERB_HOOK: Name = Name::new("opening_probe.hook");
/// A write whose family refuses with its own word and signals nothing.
const VERB_OWN_WORD: Name = Name::new("opening_probe.own_word");
/// A write whose family falls back to a narrower success.
const VERB_NARROW: Name = Name::new("opening_probe.narrow");
/// A write whose family signals one refusal and returns another.
const VERB_OTHER: Name = Name::new("opening_probe.other");
/// A write whose family signals its denial, with no `owner_open` key declared.
const VERB_UNKEYED: Name = Name::new("opening_probe.unkeyed");
/// A write that calls `VERB_WRITE` through `call_verb` and answers with the inner call's refusal.
const VERB_NESTED: Name = Name::new("opening_probe.nested");
/// A read whose family masks: the empty answer.
const VERB_READ: Name = Name::new("opening_probe.read");
/// A write whose family signals its denial through `CoreCalls::deny_opening`.
const VERB_BODY_DENY: Name = Name::new("opening_probe.body_deny");
/// A write whose body triggers a stopped call and then calls `CoreCalls::deny_opening`.
const VERB_STOPPED_DENY: Name = Name::new("opening_probe.stopped_deny");
/// A keyed outer write that invokes a core verb to test nested-vs-outer isolation.
const VERB_OUTER_CORE: Name = Name::new("opening_probe.outer_core");
/// A read whose family signals the denial: it keeps its own word.
const VERB_READ_DENIES: Name = Name::new("opening_probe.read_denies");
/// Test-only core verb exercising bound `CoreFacts::deny_opening` with `Tracker` inside `Exit`.
const CORE_DENY: Name = Name::new("gate.opening_body_denial_probe");
const CORE_WORD_CLOSED: Name = Name::new("gate.opening_body_denial_closed");
const KIND_MARKER: Name = Name::new("opening_probe.marker");
const EFFECT_MARK: Name = Name::new("opening_probe.mark");
const WORD_CLOSED: Name = Name::new("opening_probe.closed");
const WORD_OTHER: Name = Name::new("opening_probe.other_reason");
const WORD_FRAME: Name = Name::new("opening_probe.frame");
const TEST_P: Purpose = Purpose::new("test.opening_closed_write");

const WRITES: [Name; 10] = [
    VERB_WRITE,
    VERB_HOOK,
    VERB_OWN_WORD,
    VERB_NARROW,
    VERB_OTHER,
    VERB_UNKEYED,
    VERB_NESTED,
    VERB_BODY_DENY,
    VERB_STOPPED_DENY,
    VERB_OUTER_CORE,
];
const READS: [Name; 2] = [VERB_READ, VERB_READ_DENIES];
const KEYED: [Name; 10] = [
    VERB_WRITE,
    VERB_HOOK,
    VERB_OWN_WORD,
    VERB_NARROW,
    VERB_OTHER,
    VERB_BODY_DENY,
    VERB_STOPPED_DENY,
    VERB_OUTER_CORE,
    VERB_READ,
    VERB_READ_DENIES,
];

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
    d.words.error_words = vec![WORD_CLOSED, WORD_OTHER, WORD_FRAME];
    let tag = Name::new("opening_probe.tag");
    let out = Name::new("opening_probe.out");
    let write = |verb: Name| {
        let undo = Undo::ByVerb { verb: VERB_WRITE };
        VerbDecl::write(
            verb,
            tag.clone(),
            out.clone(),
            REVERSIBLE_WORK,
            undo,
            &[EFFECT_MARK],
        )
    };
    d.verbs = WRITES.iter().cloned().map(write).collect();
    d.verbs.extend(
        READS
            .iter()
            .map(|verb| VerbDecl::read(verb.clone(), tag.clone(), out.clone())),
    );
    d.keys = KEYED.iter().map(owner_open_decl).collect();
    d
}

fn owner_open_decl(verb: &Name) -> KeyDecl {
    let key = owner_open_key(verb.as_str()).expect("a probe verb has an owner_open key");
    KeyDecl::new(
        key,
        Value::Bool(false),
        Value::Bool(false),
        CompareRule::FalseIsStricter,
    )
    .at(&[PlaceKind::Vault])
    .risky()
}

fn decl_of(verb: &Name) -> VerbDecl {
    let verbs = fixture_decl().verbs;
    verbs
        .into_iter()
        .find(|v| v.name == *verb)
        .expect("a probe verb")
}

struct Probe(Pin);

impl CompiledBody for Probe {
    fn pin(&self) -> Pin {
        self.0.clone()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let Ok(frame) = postcard::from_bytes::<ActInput>(input) else {
            return Err(Refusal::new(WORD_FRAME, "the probe cannot read its frame"));
        };
        let tag: String = postcard::from_bytes(&frame.args).unwrap_or_default();
        if *name == VERB_NESTED {
            return Ok(nested(core, &frame));
        }
        if *name == VERB_OUTER_CORE {
            return outer_core(core, &tag);
        }
        let access = core.owner_access();
        if access.is_open() {
            return Ok(open_branch(name, cx, &tag));
        }
        closed_branch(name, access, core)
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

/// The Owner branch: a write puts its marker, a read answers what the Owner sees.
fn open_branch(name: &Name, cx: &ActContext, tag: &str) -> Answer {
    if READS.contains(name) {
        return Answer {
            output: b"the owner's view".to_vec(),
            ..Answer::default()
        };
    }
    let row = Draft::of(marker_key(tag), KIND_MARKER, cx.place, &tag.to_string());
    Answer {
        batch: Batch::new().put(row),
        ..Answer::default()
    }
}

/// Each family's end of its Closed branch.
fn closed_branch(
    name: &Name,
    access: OwnerAccess,
    core: &dyn CoreCalls,
) -> Result<Answer, Refusal> {
    let family = Refusal::new(
        WORD_CLOSED,
        "the probe's Owner branch is closed for this caller",
    );
    if *name == VERB_BODY_DENY {
        let returned = core.deny_opening(family.clone());
        assert_eq!(
            returned, family,
            "core.deny_opening must return the family refusal verbatim"
        );
        return Err(returned);
    }
    if *name == VERB_STOPPED_DENY {
        let port = PortCall::new(Name::new("opening_probe.no_port"), Name::new("nope"));
        let PortAnswer::Refused(stop) = core.call_port(&port, &[], None) else {
            panic!("undeclared port call must refuse and stop the act");
        };
        assert_eq!(stop.word, core_gate::effect::words::OPERATION_NOT_DECLARED);
        let returned = core.deny_opening(stop.clone());
        assert_eq!(
            returned, stop,
            "stopped core.deny_opening must return refusal unchanged"
        );
        return Err(returned);
    }
    if [VERB_WRITE, VERB_UNKEYED, VERB_READ_DENIES].contains(name) {
        return Err(deny_opening(family));
    }
    if *name == VERB_HOOK {
        let denial = deny_opening(family);
        let bound = closed_write(&decl_of(&VERB_HOOK), access, &denial);
        return Err(bound.unwrap_or(denial));
    }
    if *name == VERB_OTHER {
        let _signalled = deny_opening(family);
        return Err(Refusal::new(WORD_OTHER, "a reason of the probe's own"));
    }
    if *name == VERB_NARROW {
        return Ok(Answer {
            output: b"narrower".to_vec(),
            ..Answer::default()
        });
    }
    if *name == VERB_READ {
        return Ok(Answer::default());
    }
    Err(family)
}

fn outer_core(core: &dyn CoreCalls, tag: &str) -> Result<Answer, Refusal> {
    let mode = tag.split(':').next().unwrap_or("");
    let access = core.owner_access();
    assert!(!access.is_open(), "outer_core runs in Closed state");
    let core_key = owner_open_key(CORE_DENY.as_str()).expect("core deny key");
    let inner_input = |inner_tag: &str| {
        ActInput {
            args: args(inner_tag),
            ..ActInput::default()
        }
        .encode()
    };
    match mode {
        "inner_binds_outer_silent" => {
            let InnerCall::Refused(inner_refusal) =
                core.call_verb(&CORE_DENY, &inner_input("bind:nested-silent"))
            else {
                panic!("inner core bind must refuse");
            };
            assert_eq!(inner_refusal, required(&core_key));
            Err(Refusal::new(
                WORD_CLOSED,
                "outer silent after inner core bind",
            ))
        }
        "inner_no_check_outer_same_refusal" => {
            let InnerCall::Refused(inner_refusal) =
                core.call_verb(&CORE_DENY, &inner_input("no_check:nested-same"))
            else {
                panic!("inner core no_check must refuse");
            };
            assert_eq!(
                inner_refusal,
                Refusal::new(CORE_WORD_CLOSED, "core body closed")
            );
            Err(inner_refusal)
        }
        "inner_binds_outer_propagates" => {
            let InnerCall::Refused(inner_refusal) =
                core.call_verb(&CORE_DENY, &inner_input("bind:nested-propagate"))
            else {
                panic!("inner core bind must refuse");
            };
            assert_eq!(inner_refusal, required(&core_key));
            Err(inner_refusal)
        }
        "inner_binds_outer_denies" => {
            let InnerCall::Refused(inner_refusal) =
                core.call_verb(&CORE_DENY, &inner_input("bind:nested-outer-deny"))
            else {
                panic!("inner core bind must refuse");
            };
            assert_eq!(inner_refusal, required(&core_key));
            let outer_family = Refusal::new(WORD_CLOSED, "outer closed after inner core bind");
            let returned = core.deny_opening(outer_family.clone());
            assert_eq!(returned, outer_family);
            Err(returned)
        }
        other => panic!("unexpected outer_core mode: {other}"),
    }
}

/// The nested call of `VERB_WRITE`, answered with the refusal the body was handed (`None`: done).
fn nested(core: &dyn CoreCalls, frame: &ActInput) -> Answer {
    let inner = ActInput {
        args: frame.args.clone(),
        ..ActInput::default()
    }
    .encode();
    let told = match core.call_verb(&VERB_WRITE, &inner) {
        InnerCall::Refused(refusal) => Some(refusal),
        InnerCall::Done(_) => None,
        other => panic!("the nested write is refused or done: {other:?}"),
    };
    Answer {
        output: postcard::to_allocvec(&told).expect("encodes"),
        ..Answer::default()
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

fn args(tag: &str) -> Vec<u8> {
    postcard::to_allocvec(&tag.to_string()).expect("encodes")
}

/// The exact refusal of a closed write whose key is `key`.
fn required(key: &Name) -> Refusal {
    Refusal::new(OPENING, format!("An Owner opening is required for {key}."))
}

fn refused(answer: CallAnswer) -> (Refusal, Receipt) {
    match answer {
        CallAnswer::Refused {
            refusal,
            receipt: Some(receipt),
        } => (refusal, receipt),
        other => panic!("expected a refusal with its receipt, got {other:?}"),
    }
}

struct Device {
    id: PersonId,
    keys: Keystore,
    key: KeyHandle,
}

/// `who`'s request of `verb` with the probe's argument `tag`, before its proof.
fn request(who: &Device, verb: Name, tag: &str, place: Place) -> CallReq {
    let call = CallId::of(&[
        who.id.0.as_bytes(),
        verb.as_str().as_bytes(),
        tag.as_bytes(),
    ]);
    let input = ActInput {
        args: args(tag),
        ..ActInput::default()
    }
    .encode();
    CallReq {
        call,
        verb,
        input,
        presented: Presented::OneMachine,
        for_whom: None,
        place,
    }
}

struct Env {
    gate: Gate,
    owner: PersonId,
    clock: u64,
}

impl Env {
    fn open() -> Env {
        let decl = fixture_decl();
        let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(Probe(decl.pin()));
        let gate = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: Keystore::in_memory(),
            compiled: vec![decl.clone()],
            bodies: vec![body],
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Ann".into(),
            times: at(1_000),
        })
        .expect("the gate opens");
        let owner = gate.first_person().expect("the first person");
        let mut env = Env {
            gate,
            owner,
            clock: 1_100,
        };
        env.owner_done(Name::new("pack.install"), decl.encode(), vault_place());
        let t = env.next_time();
        let report = env.gate.tick(t, TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        env
    }

    fn next_time(&mut self) -> Times {
        self.clock += 100;
        at(self.clock)
    }

    fn owner_call(&mut self, verb: Name, args: Vec<u8>, place: Place) -> CallAnswer {
        let t = self.next_time();
        let label = format!("owner-{verb}-{}", t.recording.0);
        let call = CallId::of(&[label.as_bytes()]);
        let input = ActInput {
            args,
            ..ActInput::default()
        }
        .encode();
        let presented = self
            .gate
            .present_signing_key(call, t)
            .expect("the owner's key is on this machine");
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

    fn owner_done(&mut self, verb: Name, args: Vec<u8>, place: Place) -> (Vec<u8>, Receipt) {
        match self.owner_call(verb.clone(), args, place) {
            CallAnswer::Done { output, receipt } => (output, receipt),
            other => panic!("the owner's {verb} is done: {other:?}"),
        }
    }

    /// The owner's act, confirmed by the owner when it is held for an ask.
    fn owner_confirmed(&mut self, verb: Name, args: Vec<u8>) {
        match self.owner_call(verb.clone(), args, vault_place()) {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { .. } => self.confirm_one_open_ask(),
            other => panic!("the owner's {verb} is done or held: {other:?}"),
        }
    }

    fn open_asks(&mut self) -> Vec<OpenAskSeen> {
        let none = postcard::to_allocvec(&()).expect("encodes");
        let (raw, _) = self.owner_done(Name::new("checkin.open_asks"), none, vault_place());
        postcard::from_bytes(&raw).expect("open asks")
    }

    fn confirm_one_open_ask(&mut self) {
        let asks = self.open_asks();
        assert_eq!(asks.len(), 1, "one open ask: {asks:?}");
        let answer = AnswerArgs {
            ask: asks[0].ask,
            reply: Reply::ApproveOnce,
            proof: core_checkin::ProofKind::HolderKey,
            effect: asks[0].effect,
        };
        let bytes = postcard::to_allocvec(&answer).expect("encodes");
        self.owner_done(Name::new("checkin.answer"), bytes, vault_place());
        let t = self.next_time();
        let report = self.gate.tick(t, TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
    }

    fn invite(&mut self, label: &str) -> Device {
        let invite = InviteArgs {
            kind: PersonKind::Human,
            label: label.into(),
            lasts: 86_400_000,
            by_link: true,
            asks_account: false,
        };
        let bytes = postcard::to_allocvec(&invite).expect("encodes");
        let (raw, _) = self.owner_done(Name::new("people.invite"), bytes, vault_place());
        let handed: HandedValue = postcard::from_bytes(&raw).expect("handed");
        let invited: Invited = postcard::from_bytes(&handed.answer).expect("invited");
        let secret: [u8; 32] = handed.value.as_slice().try_into().expect("secret");
        let mut keys = Keystore::in_memory();
        let key = keys.generate();
        let t = self.next_time();
        let joined = accept_on_own_proof(
            &mut self.gate,
            &keys,
            &key,
            invited.invitation,
            secret,
            &format!("join-{label}"),
            vault_place(),
            t,
        )
        .expect("the invitee accepts");
        assert!(matches!(joined, CallAnswer::Done { .. }), "{joined:?}");
        Device {
            id: invited.person,
            keys,
            key,
        }
    }

    fn give(&mut self, holder: Holder, powers: &[Name]) {
        let give = Give {
            holder,
            role: None,
            powers: powers.iter().cloned().collect(),
            reach: Reach::Vault,
            kind: GrantKind::Ordinary,
            line_maxima: BTreeMap::new(),
            widens: None,
        };
        let bytes = postcard::to_allocvec(&give).expect("encodes");
        self.owner_done(Name::new("grant.give"), bytes, vault_place());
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
        let bytes = postcard::to_allocvec(&ModeChange::Put(row)).expect("encodes");
        self.owner_done(Name::new("checkin.write_mode_row"), bytes, vault_place());
    }

    fn set_key(&mut self, key: Name, value: Value) {
        let slot = SlotValue {
            key,
            place: SettingPlace::Vault,
            value,
        };
        let bytes = postcard::to_allocvec(&slot).expect("encodes");
        self.owner_confirmed(Name::new("setting.set"), bytes);
    }

    /// A call of `who`'s own device, with a proof made now: the same `req` told twice is a retell.
    fn tell(&mut self, who: &Device, req: &CallReq) -> CallAnswer {
        let t = self.next_time();
        let message = self.gate.challenge_for(req.call, t).message();
        let key = who.keys.public(&who.key).expect("the device's public key");
        let purpose = core_people::proof::PURPOSE_CALLER_PROOF;
        let signature = who.keys.sign(&who.key, purpose, &message).expect("signs");
        let presented = Presented::Key { key, signature };
        self.gate.call(
            CallReq {
                presented,
                ..req.clone()
            },
            t,
        )
    }

    fn device_call(
        &mut self,
        who: &Device,
        verb: Name,
        tag: &str,
        place: Place,
    ) -> (CallReq, CallAnswer) {
        let req = request(who, verb, tag, place);
        let answer = self.tell(who, &req);
        (req, answer)
    }

    fn marked(&self, tag: &str) -> bool {
        self.gate.store.snapshot().get(&marker_key(tag)).is_some()
    }
}

#[test]
fn opening_closed_write() {
    // The declaration: one more Gate word, in the Gate's one list of words.
    assert_eq!(core_gate::words::OPENING_REQUIRED, OPENING);
    assert!(core_gate::tables::gate_words().contains(&OPENING));

    let mut env = Env::open();
    let place = world("world-a");
    let bob = env.invite("Bob");
    env.never_ask(bob.id);
    let mut bobs = WRITES.to_vec();
    bobs.extend(READS);
    bobs.push(powers::READ);
    env.give(Holder::person(bob.id), &bobs);
    env.give(pack_holder(&PACK), &[VERB_WRITE]);
    let carol = env.invite("Carol");
    env.never_ask(carol.id);
    let asks_before = env.open_asks().len();
    let write_key = owner_open_key(VERB_WRITE.as_str()).expect("the write's key");

    // The Owner's own write: the branch is open, the family writes.
    let (_, receipt) = env.owner_done(VERB_WRITE, args("ann-1"), place);
    assert_eq!(receipt.end, ReceiptEnd::Applied);
    assert!(env.marked("ann-1"));

    // Bob's closed write: the one word, the exact why and K, on the answer, its receipt and the stored receipt.
    let (req, answer) = env.device_call(&bob, VERB_WRITE, "bob-1", place);
    let (refusal, receipt) = refused(answer);
    assert_eq!(refusal, required(&write_key));
    assert_eq!(opening_key(&refusal, &VERB_WRITE), Some(write_key.clone()));
    assert_eq!(
        (receipt.verb.clone(), receipt.word.clone(), receipt.end),
        (VERB_WRITE, Some(OPENING), ReceiptEnd::Refused)
    );
    let stored = read_receipt(&env.gate.store.snapshot(), &receipt.id).expect("stored");
    assert_eq!(
        (stored.word, stored.end),
        (Some(OPENING), ReceiptEnd::Refused)
    );
    assert!(!env.marked("bob-1"), "nothing of the refused write lands");
    // K is accepted by a request as it is: the vault's declared risky key, a name a Grant gives.
    assert_eq!(
        Name::parse(write_key.as_str()).ok(),
        Some(write_key.clone())
    );
    assert!(env.gate.tables.keys.get(&write_key).is_some());
    assert!(setting_key_power(&write_key).is_some());

    // A retell of the same request: the same word, key and why.
    let (again, again_receipt) = refused(env.tell(&bob, &req));
    assert_eq!(again, refusal);
    assert_eq!(opening_key(&again, &req.verb), Some(write_key.clone()));
    assert_eq!(again_receipt.word, Some(OPENING));

    // The nested result: a body that calls the write is handed the same word, key and why.
    let (_, answer) = env.device_call(&bob, VERB_NESTED, "nested-1", place);
    let CallAnswer::Done { output, .. } = answer else {
        panic!("the nested probe answers: {answer:?}");
    };
    let inner: Option<Refusal> = postcard::from_bytes(&output).expect("the inner refusal");
    assert_eq!(inner, Some(required(&write_key)));
    assert_eq!(
        opening_key(inner.as_ref().expect("refused"), &VERB_WRITE),
        Some(write_key.clone())
    );

    // The program path's hook gives the bound denial before the family propagates it.
    let hook_key = owner_open_key(VERB_HOOK.as_str()).expect("the hook's key");
    let (_, answer) = env.device_call(&bob, VERB_HOOK, "hook-1", place);
    let (refusal, receipt) = refused(answer);
    assert_eq!(refusal, required(&hook_key));
    assert_eq!(receipt.word, Some(OPENING));

    // What is no signalled denial stands: the family's own word, a narrower success, another reason than the one
    // signalled, and a denial of a verb whose key is not declared.
    for (verb, word) in [
        (VERB_OWN_WORD, WORD_CLOSED),
        (VERB_OTHER, WORD_OTHER),
        (VERB_UNKEYED, WORD_CLOSED),
    ] {
        let (_, answer) = env.device_call(&bob, verb.clone(), "stands", place);
        let (refusal, receipt) = refused(answer);
        assert_eq!(
            (refusal.word, receipt.word),
            (word.clone(), Some(word)),
            "{verb}"
        );
    }
    let (_, answer) = env.device_call(&bob, VERB_NARROW, "narrow-1", place);
    let CallAnswer::Done { output, .. } = answer else {
        panic!("the narrower success answers: {answer:?}");
    };
    assert_eq!(output, b"narrower".to_vec());

    // Reads stay unchanged: the masking read answers empty, applied; a read whose family signals keeps its own word.
    let (_, answer) = env.device_call(&bob, VERB_READ, "read-1", place);
    let CallAnswer::Done { output, receipt } = answer else {
        panic!("the closed read answers: {answer:?}");
    };
    assert!(output.is_empty());
    assert_eq!((receipt.end, receipt.word), (ReceiptEnd::Applied, None));
    let (_, answer) = env.device_call(&bob, VERB_READ_DENIES, "read-2", place);
    let (refusal, receipt) = refused(answer);
    assert_eq!(
        (refusal.word, receipt.word),
        (WORD_CLOSED, Some(WORD_CLOSED))
    );

    // Independent errors are not bound: an invalid frame, and a caller with no ordinary power.
    let frame = CallReq {
        input: vec![0xff, 0xff, 0xff],
        ..request(&bob, VERB_WRITE, "unreadable", place)
    };
    match env.tell(&bob, &frame) {
        CallAnswer::Refused { refusal, .. } => assert_ne!(refusal.word, OPENING),
        other => panic!("an unreadable frame is refused: {other:?}"),
    }
    let (_, answer) = env.device_call(&carol, VERB_WRITE, "carol-1", place);
    match answer {
        CallAnswer::Refused { refusal, .. } => assert_ne!(refusal.word, OPENING),
        other => panic!("a caller with no power is refused: {other:?}"),
    }

    // Normal writes file no request: no ask came of any of them.
    assert_eq!(env.open_asks().len(), asks_before, "no ask was filed");

    // Setting K = true opens the branch at the bound check: Bob's direct write and the powered
    // nested write both land.
    env.set_key(write_key.clone(), Value::Bool(true));
    let (_, answer) = env.device_call(&bob, VERB_WRITE, "bob-open", place);
    assert!(matches!(answer, CallAnswer::Done { .. }), "{answer:?}");
    assert!(env.marked("bob-open"));
    let (_, answer) = env.device_call(&bob, VERB_NESTED, "nested-open", place);
    let CallAnswer::Done { output, .. } = answer else {
        panic!("the nested probe answers: {answer:?}");
    };
    let inner: Option<Refusal> = postcard::from_bytes(&output).expect("the inner answer");
    assert_eq!(inner, None);
    assert!(env.marked("nested-open"));

    // The hook on its own arguments: an actual write, a closed branch, the signalled denial.
    let family = Refusal::new(WORD_CLOSED, "closed");
    let denial = deny_opening(family.clone());
    assert_eq!(denial, family, "the family's refusal comes back as it was");
    let write = decl_of(&VERB_WRITE);
    assert_eq!(
        closed_write(&write, OwnerAccess::Closed, &denial),
        Some(required(&write_key))
    );
    assert_eq!(
        closed_write(&decl_of(&VERB_READ), OwnerAccess::Closed, &denial),
        None
    );
    assert_eq!(
        closed_write(&write, OwnerAccess::SettingOpen, &denial),
        None
    );
    assert_eq!(closed_write(&write, OwnerAccess::Direct, &denial), None);
    let other = Refusal::new(WORD_OTHER, "not signalled");
    assert_eq!(closed_write(&write, OwnerAccess::Closed, &other), None);
    assert_eq!(opening_key(&other, &VERB_WRITE), None);
}

const PROP_PACK: Name = Name::new("opening_propagate");
const PROP_INNER: Name = Name::new("opening_propagate.inner");
const PROP_OUTER_UNKEYED: Name = Name::new("opening_propagate.nested");
const PROP_OUTER_KEYED: Name = Name::new("opening_propagate.outer_keyed");
const PROP_KIND: Name = Name::new("opening_propagate.marker");
const PROP_EFFECT: Name = Name::new("opening_propagate.mark");
const PROP_WORD_CLOSED: Name = Name::new("opening_propagate.closed");

fn prop_marker_key(tag: &str) -> RowKey {
    RowKey::new(PROP_KIND, tag.as_bytes().to_vec())
}

fn prop_decl() -> Declaration {
    let mut d = Declaration::new(PROP_PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds
        .push(KindDecl::new(PROP_KIND, PROP_KIND, Shape::Table));
    d.effects.push(EffectDecl {
        name: PROP_EFFECT,
        guarded: false,
    });
    d.words.error_words = vec![PROP_WORD_CLOSED];
    let tag = Name::new("opening_propagate.tag");
    let out = Name::new("opening_propagate.out");
    let write = |verb: Name| {
        VerbDecl::write(
            verb,
            tag.clone(),
            out.clone(),
            REVERSIBLE_WORK,
            Undo::ByVerb { verb: PROP_INNER },
            &[PROP_EFFECT],
        )
    };
    d.verbs = [PROP_INNER, PROP_OUTER_UNKEYED, PROP_OUTER_KEYED]
        .into_iter()
        .map(write)
        .collect();
    d.keys = [PROP_INNER, PROP_OUTER_KEYED]
        .iter()
        .map(owner_open_decl)
        .collect();
    d
}

struct PropagateProbe(Pin);

impl CompiledBody for PropagateProbe {
    fn pin(&self) -> Pin {
        self.0.clone()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let frame: ActInput = postcard::from_bytes(input)
            .map_err(|_| Refusal::new(PROP_WORD_CLOSED, "unreadable frame"))?;
        if *name == PROP_OUTER_UNKEYED || *name == PROP_OUTER_KEYED {
            let inner = ActInput {
                args: frame.args,
                ..ActInput::default()
            }
            .encode();
            return match core.call_verb(&PROP_INNER, &inner) {
                InnerCall::Refused(refusal) => Err(refusal),
                InnerCall::Done(_) => Ok(Answer::default()),
                other => panic!("expected refused or done inner call, got {other:?}"),
            };
        }
        let access = core.owner_access();
        if access.is_open() {
            let tag: String = postcard::from_bytes(&frame.args).unwrap_or_default();
            let row = Draft::of(prop_marker_key(&tag), PROP_KIND, cx.place, &tag);
            return Ok(Answer {
                batch: Batch::new().put(row),
                ..Answer::default()
            });
        }
        Err(deny_opening(Refusal::new(
            PROP_WORD_CLOSED,
            "the inner Owner branch is closed for this caller",
        )))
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

fn open_prop_env() -> Env {
    let decl = prop_decl();
    let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(PropagateProbe(decl.pin()));
    let gate = Gate::open(OpenArgs {
        store: StoreAt::InMemory,
        keystore: Keystore::in_memory(),
        compiled: vec![decl.clone()],
        bodies: vec![body],
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Ann".into(),
        times: at(1_000),
    })
    .expect("the gate opens");
    let owner = gate.first_person().expect("the first person");
    let mut env = Env {
        gate,
        owner,
        clock: 1_100,
    };
    env.owner_done(Name::new("pack.install"), decl.encode(), vault_place());
    let t = env.next_time();
    let report = env.gate.tick(t, TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    env
}

#[test]
fn outer_verb_propagating_inner_opening_does_not_leak_opening_word() {
    let mut env = open_prop_env();
    let place = world("world-propagate");
    let bob = env.invite("Bob");
    env.never_ask(bob.id);
    env.give(
        Holder::person(bob.id),
        &[
            PROP_INNER,
            PROP_OUTER_UNKEYED,
            PROP_OUTER_KEYED,
            powers::READ,
        ],
    );
    env.give(pack_holder(&PROP_PACK), &[PROP_INNER]);
    let inner_key = owner_open_key(PROP_INNER.as_str()).expect("inner key");

    // Direct call to the inner verb produces its own bound opening refusal.
    let (_, answer) = env.device_call(&bob, PROP_INNER, "direct-inner", place);
    let (refusal, receipt) = refused(answer);
    assert_eq!(refusal, required(&inner_key));
    assert_eq!(opening_key(&refusal, &PROP_INNER), Some(inner_key.clone()));
    assert_eq!(receipt.word, Some(OPENING));

    // Unkeyed outer verb propagating Err(inner_refusal) must NOT leak gate.opening_required.
    let (req, answer) = env.device_call(&bob, PROP_OUTER_UNKEYED, "prop-unkeyed", place);
    let (refusal, receipt) = refused(answer);
    assert_ne!(refusal.word, OPENING);
    assert_ne!(receipt.word, Some(OPENING));
    assert_eq!(opening_key(&refusal, &PROP_OUTER_UNKEYED), None);
    let stored = read_receipt(&env.gate.store.snapshot(), &receipt.id).expect("stored");
    assert_ne!(stored.word, Some(OPENING));

    // Retelling the propagated outer refusal still derives no opening key.
    let (again, again_receipt) = refused(env.tell(&bob, &req));
    assert_ne!(again.word, OPENING);
    assert_ne!(again_receipt.word, Some(OPENING));
    assert_eq!(opening_key(&again, &PROP_OUTER_UNKEYED), None);

    // Keyed outer verb with no bound denial of its own propagating Err(inner_refusal) must NOT
    // leak gate.opening_required or claim its own opening key.
    let (_, answer) = env.device_call(&bob, PROP_OUTER_KEYED, "prop-keyed", place);
    let (refusal, receipt) = refused(answer);
    assert_ne!(refusal.word, OPENING);
    assert_ne!(receipt.word, Some(OPENING));
    assert_eq!(opening_key(&refusal, &PROP_OUTER_KEYED), None);

    // Setting inner K = true opens the inner verb at the bound check so the outer verb succeeds.
    env.set_key(inner_key, Value::Bool(true));
    let (_, answer) = env.device_call(&bob, PROP_OUTER_UNKEYED, "prop-open", place);
    assert!(matches!(answer, CallAnswer::Done { .. }), "{answer:?}");
    assert!(
        env.gate
            .store
            .snapshot()
            .get(&prop_marker_key("prop-open"))
            .is_some()
    );
}

#[test]
fn standalone_closed_write_consumes_denial_signal_once() {
    let write = decl_of(&VERB_WRITE);
    let hook = decl_of(&VERB_HOOK);
    let write_key = owner_open_key(VERB_WRITE.as_str()).expect("write key");
    let hook_key = owner_open_key(VERB_HOOK.as_str()).expect("hook key");

    let family = Refusal::new(WORD_CLOSED, "closed");
    let denial = deny_opening(family.clone());
    assert_eq!(
        closed_write(&write, OwnerAccess::Closed, &denial),
        Some(required(&write_key))
    );

    // A fresh unsignalled refusal on the same thread with identical word and why must never
    // inherit the earlier consumed denial, for another write or the same write.
    let fresh = Refusal::new(WORD_CLOSED, "closed");
    assert_eq!(closed_write(&hook, OwnerAccess::Closed, &fresh), None);
    assert_eq!(closed_write(&write, OwnerAccess::Closed, &fresh), None);
    assert_eq!(closed_write(&write, OwnerAccess::Closed, &denial), None);

    // Signalling explicitly arms exactly one hook call again.
    let second = deny_opening(fresh);
    assert_eq!(
        closed_write(&hook, OwnerAccess::Closed, &second),
        Some(required(&hook_key))
    );
    let third = Refusal::new(WORD_CLOSED, "closed");
    assert_eq!(closed_write(&write, OwnerAccess::Closed, &third), None);
}

#[test]
fn standalone_denial_does_not_leak_past_ineligible_call() {
    let read = decl_of(&VERB_READ);
    let write = decl_of(&VERB_WRITE);
    let hook = decl_of(&VERB_HOOK);
    let hook_key = owner_open_key(VERB_HOOK.as_str()).expect("hook key");
    let unkeyed = VerbDecl::write(
        Name::new("unkeyed"),
        Name::new("opening_probe.tag"),
        Name::new("opening_probe.out"),
        REVERSIBLE_WORK,
        Undo::ByVerb { verb: VERB_WRITE },
        &[EFFECT_MARK],
    );
    assert_eq!(owner_open_key(unkeyed.name.as_str()), None);

    // 1. Ineligible read (`!verb.is_write()`): must clear the standalone denial slot.
    let denial = deny_opening(Refusal::new(WORD_CLOSED, "closed"));
    assert_eq!(closed_write(&read, OwnerAccess::Closed, &denial), None);
    let fresh = Refusal::new(WORD_CLOSED, "closed");
    assert_eq!(closed_write(&hook, OwnerAccess::Closed, &fresh), None);

    // 2. Ineligible open access (`OwnerAccess::Direct` and `OwnerAccess::SettingOpen`): must clear
    // the standalone denial slot.
    let denial = deny_opening(Refusal::new(WORD_CLOSED, "closed"));
    assert_eq!(closed_write(&write, OwnerAccess::Direct, &denial), None);
    let fresh = Refusal::new(WORD_CLOSED, "closed");
    assert_eq!(closed_write(&hook, OwnerAccess::Closed, &fresh), None);

    let denial = deny_opening(Refusal::new(WORD_CLOSED, "closed"));
    assert_eq!(
        closed_write(&write, OwnerAccess::SettingOpen, &denial),
        None
    );
    let fresh = Refusal::new(WORD_CLOSED, "closed");
    assert_eq!(closed_write(&hook, OwnerAccess::Closed, &fresh), None);

    // 3. Ineligible unkeyed write (`owner_open_key` is `None`): must clear the standalone denial
    // slot.
    let denial = deny_opening(Refusal::new(WORD_CLOSED, "closed"));
    assert_eq!(closed_write(&unkeyed, OwnerAccess::Closed, &denial), None);
    let fresh = Refusal::new(WORD_CLOSED, "closed");
    assert_eq!(closed_write(&hook, OwnerAccess::Closed, &fresh), None);

    // 4. Mismatched refusal on an eligible write: must also clear the standalone denial slot.
    let _denial = deny_opening(Refusal::new(WORD_CLOSED, "closed"));
    let other = Refusal::new(WORD_OTHER, "other");
    assert_eq!(closed_write(&write, OwnerAccess::Closed, &other), None);
    let fresh = Refusal::new(WORD_CLOSED, "closed");
    assert_eq!(closed_write(&hook, OwnerAccess::Closed, &fresh), None);

    // Direct signalled standalone path still works identically and consumes once.
    let signalled = deny_opening(Refusal::new(WORD_CLOSED, "closed"));
    assert_eq!(
        closed_write(&hook, OwnerAccess::Closed, &signalled),
        Some(required(&hook_key))
    );
    let after = Refusal::new(WORD_CLOSED, "closed");
    assert_eq!(closed_write(&hook, OwnerAccess::Closed, &after), None);
}

struct NoMemoryBench;

impl MemoryCalls for NoMemoryBench {
    fn put_record(
        &self,
        _: &dyn View,
        _: &KindDecl,
        _: &WriteContext,
        _: NewRecord,
    ) -> Result<(RecordId, Batch), Refusal> {
        Err(Refusal::new(WORD_OTHER, "no memory in bench"))
    }

    fn archive(&self, _: &dyn View, _: &WriteContext, _: &RowKey) -> Result<Batch, Refusal> {
        Err(Refusal::new(WORD_OTHER, "no memory in bench"))
    }

    fn read_row(&self, _: &dyn View, _: &RowKey) -> Option<Row> {
        None
    }

    fn read_rows(&self, _: &dyn View, _: &Name, _: &Filter, _: usize) -> Vec<Seen> {
        Vec::new()
    }

    fn plain_search(&self, _: &dyn View, _: &Query) -> Vec<Found> {
        Vec::new()
    }
}

/// Minimal no-Gate `CoreCalls` bench inheriting default `owner_access` and `deny_opening`.
struct NoGateCalls;

impl CoreCalls for NoGateCalls {
    fn call_verb(&self, _: &Name, _: &[u8]) -> InnerCall {
        InnerCall::Refused(Refusal::new(WORD_OTHER, "no verb in bench"))
    }

    fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        PortAnswer::Refused(Refusal::new(WORD_OTHER, "no port in bench"))
    }

    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        Err(Refusal::new(WORD_OTHER, "no blob in bench"))
    }

    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
        _: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        Err(Refusal::new(WORD_OTHER, "no blob in bench"))
    }

    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None
    }

    fn memory(&self) -> &dyn MemoryCalls {
        &NoMemoryBench
    }
}

fn core_deny_decl() -> VerbDecl {
    VerbDecl::write(
        CORE_DENY,
        Name::new("gate.opening_body_denial_mode"),
        Name::new("gate.opening_body_denial_out"),
        REVERSIBLE_WORK,
        Undo::ByVerb { verb: CORE_DENY },
        &[core_gate::tables::effects::GATE],
    )
}

fn core_deny_body(
    _cx: &ActContext,
    _view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let frame: ActInput = postcard::from_bytes(input)
        .map_err(|_| Refusal::new(CORE_WORD_CLOSED, "unreadable core probe frame"))?;
    let tag: String = postcard::from_bytes(&frame.args).unwrap_or_default();
    let mode = tag.split(':').next().unwrap_or("");
    let family = Refusal::new(CORE_WORD_CLOSED, "core body closed");
    match mode {
        "bind" => {
            let access = facts.owner_access();
            if access.is_open() {
                return Ok(CoreAnswer {
                    output: b"core-open".to_vec(),
                    ..CoreAnswer::default()
                });
            }
            let returned = facts.deny_opening(family.clone());
            assert_eq!(
                returned, family,
                "facts.deny_opening must return the family refusal verbatim"
            );
            Err(returned)
        }
        "no_check" => {
            let returned = facts.deny_opening(family.clone());
            assert_eq!(
                returned, family,
                "facts.deny_opening must return the family refusal verbatim"
            );
            Err(returned)
        }
        "check_only" => {
            let access = facts.owner_access();
            assert!(!access.is_open(), "check_only runs in Closed state");
            Err(family)
        }
        "diff_why" => {
            let access = facts.owner_access();
            assert!(!access.is_open(), "diff_why runs in Closed state");
            let signalled = Refusal::new(CORE_WORD_CLOSED, "signalled why");
            let returned = facts.deny_opening(signalled.clone());
            assert_eq!(returned, signalled);
            Err(Refusal::new(CORE_WORD_CLOSED, "different why"))
        }
        "open_still_denies" => {
            let access = facts.owner_access();
            assert!(access.is_open(), "open_still_denies runs in Open state");
            let open_family = Refusal::new(CORE_WORD_CLOSED, "core open still denies");
            let returned = facts.deny_opening(open_family.clone());
            assert_eq!(returned, open_family);
            Err(returned)
        }
        other => panic!("unexpected core_deny_body mode: {other}"),
    }
}

fn install_core_probe(env: &mut Env) {
    let probe_decl = fixture_decl();
    let probe_body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(Probe(probe_decl.pin()));
    let mut core_d = core_gate::tables::core_decl().expect("core decl");
    let verb_decl = core_deny_decl();
    core_d.verbs.push(verb_decl.clone());
    core_d.keys.push(owner_open_decl(&CORE_DENY));
    core_d.words.error_words.push(CORE_WORD_CLOSED);
    let mut core_verbs = core_gate::core_body::all();
    core_verbs.push(CoreVerb {
        decl: verb_decl,
        run: core_deny_body,
    });
    let snap = env.gate.store.snapshot();
    let tables = core_gate::tables::build_tables(&core_d, &[probe_decl], &snap)
        .expect("tables with core probe");
    let verbs = core_gate::verbs::build_verb_table(&tables, &core_verbs, &[probe_body], &snap)
        .expect("verb table with core probe");
    env.gate.tables = Arc::new(tables);
    env.gate.verbs = Arc::new(verbs);
}

#[test]
fn opening_body_denial() {
    let mut env = Env::open();
    install_core_probe(&mut env);
    let place = world("world-body-denial");

    // 1. No-Gate benches: minimal CoreCalls bench and CoreFacts closure bench.
    let no_gate_calls: &dyn CoreCalls = &NoGateCalls;
    assert_eq!(no_gate_calls.owner_access(), OwnerAccess::Closed);
    let bench_refusal = Refusal::new(WORD_CLOSED, "no-gate core calls bench");
    let calls_out = no_gate_calls.deny_opening(bench_refusal.clone());
    assert_eq!(calls_out, bench_refusal);
    assert_eq!(
        closed_write(&decl_of(&VERB_WRITE), OwnerAccess::Closed, &calls_out),
        None,
        "default CoreCalls::deny_opening must arm nothing"
    );

    let checks = Cell::new(0usize);
    let closure_access = || {
        checks.set(checks.get() + 1);
        OwnerAccess::Closed
    };
    let no_blobs = |_: &RowKey| Vec::new();
    let no_children = |_: &RowKey, _: &str| Vec::new();
    let closure_facts = CoreFacts {
        folded: &env.gate.folded,
        tables: &env.gate.tables,
        machine: env.gate.machine,
        copy: env.gate.copy,
        times: at(2_000),
        signer: None,
        large_bytes_of: &no_blobs,
        called_by: None,
        parent_fields: &[],
        children_in_vault: &no_children,
        owner_access_of: &closure_access,
    };
    let facts_refusal = Refusal::new(WORD_CLOSED, "no-gate core facts bench");
    let facts_out = closure_facts.deny_opening(facts_refusal.clone());
    assert_eq!(facts_out, facts_refusal);
    assert_eq!(
        checks.get(),
        0,
        "CoreFacts::deny_opening must not call owner_access()"
    );
    assert_eq!(
        closed_write(&decl_of(&VERB_WRITE), OwnerAccess::Closed, &facts_out),
        None,
        "closure CoreFacts::deny_opening must arm nothing"
    );
    assert_eq!(closure_facts.owner_access(), OwnerAccess::Closed);
    assert_eq!(checks.get(), 1);
    let facts_out_after = closure_facts.deny_opening(facts_refusal.clone());
    assert_eq!(facts_out_after, facts_refusal);
    assert_eq!(checks.get(), 1);
    assert_eq!(
        closed_write(&decl_of(&VERB_WRITE), OwnerAccess::Closed, &facts_out_after),
        None
    );

    let literal_facts = CoreFacts {
        owner_access_of: &|| OwnerAccess::Direct,
        ..closure_facts
    };
    assert_eq!(literal_facts.owner_access(), OwnerAccess::Direct);
    let literal_out = literal_facts.deny_opening(facts_refusal.clone());
    assert_eq!(literal_out, facts_refusal);
    assert_eq!(
        closed_write(&decl_of(&VERB_WRITE), OwnerAccess::Closed, &literal_out),
        None
    );

    // 2. Real Gate pack path (`core.deny_opening(r)` on Probe with waits off).
    let bob = env.invite("Bob");
    env.never_ask(bob.id);
    let mut bobs = WRITES.to_vec();
    bobs.extend(READS);
    bobs.push(CORE_DENY);
    bobs.push(powers::READ);
    env.give(Holder::person(bob.id), &bobs);
    env.give(pack_holder(&PACK), &[VERB_WRITE, CORE_DENY]);

    let body_deny_key = owner_open_key(VERB_BODY_DENY.as_str()).expect("body_deny key");
    let (_, answer) = env.device_call(&bob, VERB_BODY_DENY, "body-deny-1", place);
    let (refusal, receipt) = refused(answer);
    assert_eq!(refusal, required(&body_deny_key));
    assert_eq!(
        opening_key(&refusal, &VERB_BODY_DENY),
        Some(body_deny_key.clone())
    );
    assert_eq!(
        (receipt.verb.clone(), receipt.word.clone(), receipt.end),
        (VERB_BODY_DENY, Some(OPENING), ReceiptEnd::Refused)
    );
    let stored = read_receipt(&env.gate.store.snapshot(), &receipt.id).expect("stored");
    assert_eq!(
        (stored.word, stored.end),
        (Some(OPENING), ReceiptEnd::Refused)
    );
    assert!(
        !env.marked("body-deny-1"),
        "refused pack write must leave no effect"
    );
    assert_eq!(
        closed_write(
            &decl_of(&VERB_BODY_DENY),
            OwnerAccess::Closed,
            &Refusal::new(
                WORD_CLOSED,
                "the probe's Owner branch is closed for this caller",
            ),
        ),
        None,
        "pack Gate exit must leave no stale standalone denial"
    );

    // Silent Closed verb without deny_opening keeps its family refusal word.
    let (_, answer) = env.device_call(&bob, VERB_OWN_WORD, "silent-closed-1", place);
    let (refusal, receipt) = refused(answer);
    assert_eq!(
        (refusal.word.clone(), receipt.word.clone()),
        (WORD_CLOSED, Some(WORD_CLOSED))
    );
    assert_eq!(opening_key(&refusal, &VERB_OWN_WORD), None);
    assert!(!env.marked("silent-closed-1"));

    // Stopped GateCalls must not signal or override the stopped call's error.
    let (_, answer) = env.device_call(&bob, VERB_STOPPED_DENY, "stopped-deny-1", place);
    let (refusal, receipt) = refused(answer);
    assert_eq!(
        refusal.word,
        core_gate::effect::words::OPERATION_NOT_DECLARED
    );
    assert_eq!(
        receipt.word,
        Some(core_gate::effect::words::OPERATION_NOT_DECLARED)
    );
    assert_eq!(opening_key(&refusal, &VERB_STOPPED_DENY), None);
    assert_eq!(
        closed_write(&decl_of(&VERB_STOPPED_DENY), OwnerAccess::Closed, &refusal),
        None
    );

    // Owner call on the body-interface probe still runs the open branch.
    let (_, receipt) = env.owner_done(VERB_BODY_DENY, args("owner-body-deny"), place);
    assert_eq!(receipt.end, ReceiptEnd::Applied);
    assert!(env.marked("owner-body-deny"));

    // 3. Real bound CoreFacts with Tracker inside closed_write::Exit.
    let core_key = owner_open_key(CORE_DENY.as_str()).expect("core_deny key");
    let core_family = Refusal::new(CORE_WORD_CLOSED, "core body closed");
    let core_decl_v = core_deny_decl();

    // 3a. Bound check + facts.deny_opening(r) -> internal return exact r, outer Exit binds.
    let (_, answer) = env.device_call(&bob, CORE_DENY, "bind:closed-1", place);
    let (refusal, receipt) = refused(answer);
    assert_eq!(refusal, required(&core_key));
    assert_eq!(opening_key(&refusal, &CORE_DENY), Some(core_key.clone()));
    assert_eq!(
        (receipt.verb.clone(), receipt.word.clone(), receipt.end),
        (CORE_DENY, Some(OPENING), ReceiptEnd::Refused)
    );
    let stored = read_receipt(&env.gate.store.snapshot(), &receipt.id).expect("stored");
    assert_eq!(
        (stored.word, stored.end),
        (Some(OPENING), ReceiptEnd::Refused)
    );
    assert_eq!(
        closed_write(&core_decl_v, OwnerAccess::Closed, &core_family),
        None,
        "core Gate exit must leave no stale standalone denial"
    );

    // 3b. No-check: facts.deny_opening without facts.owner_access stays ordinary.
    let (_, answer) = env.device_call(&bob, CORE_DENY, "no_check:1", place);
    let (refusal, receipt) = refused(answer);
    assert_eq!(refusal, core_family);
    assert_eq!(receipt.word, Some(CORE_WORD_CLOSED));
    assert_eq!(opening_key(&refusal, &CORE_DENY), None);

    // 3c. Check-alone right after bind and no-check: ordinary with zero stale/cross-run binding.
    let (_, answer) = env.device_call(&bob, CORE_DENY, "check_only:1", place);
    let (refusal, receipt) = refused(answer);
    assert_eq!(refusal, core_family);
    assert_eq!(receipt.word, Some(CORE_WORD_CLOSED));
    assert_eq!(opening_key(&refusal, &CORE_DENY), None);

    // 3d. Different-why-same-word stays ordinary.
    let (_, answer) = env.device_call(&bob, CORE_DENY, "diff_why:1", place);
    let (refusal, receipt) = refused(answer);
    assert_eq!(refusal, Refusal::new(CORE_WORD_CLOSED, "different why"));
    assert_eq!(receipt.word, Some(CORE_WORD_CLOSED));
    assert_eq!(opening_key(&refusal, &CORE_DENY), None);

    // 3e. Open decision (Direct via Owner): denial does not bind, normal open branch succeeds.
    let answer = env.owner_call(CORE_DENY, args("open_still_denies:direct"), place);
    let (refusal, receipt) = refused(answer);
    assert_eq!(
        refusal,
        Refusal::new(CORE_WORD_CLOSED, "core open still denies")
    );
    assert_eq!(receipt.word, Some(CORE_WORD_CLOSED));
    assert_eq!(opening_key(&refusal, &CORE_DENY), None);

    let (output, receipt) = env.owner_done(CORE_DENY, args("bind:direct-open"), place);
    assert_eq!(output, b"core-open".to_vec());
    assert_eq!(receipt.end, ReceiptEnd::Applied);

    // 3f. Nested-vs-outer isolation between outer Pack verb and inner CoreFacts verb.
    let outer_key = owner_open_key(VERB_OUTER_CORE.as_str()).expect("outer_core key");

    let (_, answer) = env.device_call(&bob, VERB_OUTER_CORE, "inner_binds_outer_silent:1", place);
    let (refusal, receipt) = refused(answer);
    assert_eq!(
        (refusal.word.clone(), receipt.word.clone()),
        (WORD_CLOSED, Some(WORD_CLOSED))
    );
    assert_eq!(opening_key(&refusal, &VERB_OUTER_CORE), None);

    let (_, answer) = env.device_call(
        &bob,
        VERB_OUTER_CORE,
        "inner_no_check_outer_same_refusal:1",
        place,
    );
    let (refusal, receipt) = refused(answer);
    assert_eq!(refusal, core_family);
    assert_eq!(receipt.word, Some(CORE_WORD_CLOSED));
    assert_eq!(opening_key(&refusal, &VERB_OUTER_CORE), None);

    let (_, answer) = env.device_call(
        &bob,
        VERB_OUTER_CORE,
        "inner_binds_outer_propagates:1",
        place,
    );
    let (refusal, receipt) = refused(answer);
    assert_ne!(refusal.word, OPENING);
    assert_ne!(receipt.word, Some(OPENING));
    assert_eq!(opening_key(&refusal, &VERB_OUTER_CORE), None);

    let (_, answer) = env.device_call(&bob, VERB_OUTER_CORE, "inner_binds_outer_denies:1", place);
    let (refusal, receipt) = refused(answer);
    assert_eq!(refusal, required(&outer_key));
    assert_eq!(
        opening_key(&refusal, &VERB_OUTER_CORE),
        Some(outer_key.clone())
    );
    assert_eq!(receipt.word, Some(OPENING));

    // Zero stale/cross-run binding after nested runs.
    let (_, answer) = env.device_call(&bob, CORE_DENY, "check_only:2", place);
    let (refusal, receipt) = refused(answer);
    assert_eq!(refusal, core_family);
    assert_eq!(receipt.word, Some(CORE_WORD_CLOSED));
    assert_eq!(opening_key(&refusal, &CORE_DENY), None);
    assert_eq!(
        closed_write(&core_decl_v, OwnerAccess::Closed, &core_family),
        None
    );

    // 3g. Open decision (SettingOpen via K = true): denial does not bind, normal open succeeds.
    env.set_key(core_key.clone(), Value::Bool(true));
    let (_, answer) = env.device_call(&bob, CORE_DENY, "open_still_denies:setting", place);
    let (refusal, receipt) = refused(answer);
    assert_eq!(
        refusal,
        Refusal::new(CORE_WORD_CLOSED, "core open still denies")
    );
    assert_eq!(receipt.word, Some(CORE_WORD_CLOSED));
    assert_eq!(opening_key(&refusal, &CORE_DENY), None);

    let (_, answer) = env.device_call(&bob, CORE_DENY, "bind:setting-open", place);
    let CallAnswer::Done { output, receipt } = answer else {
        panic!("expected setting-open core verb to succeed, got {answer:?}");
    };
    assert_eq!(output, b"core-open".to_vec());
    assert_eq!(receipt.end, ReceiptEnd::Applied);
}
