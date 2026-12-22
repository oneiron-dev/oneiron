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
mod pre_wait {
    use super::*;
    use core_checkin::{TABLE_ASK, WORK_NOTICE};
    use core_decls::grant::GrantId;
    use core_gate::call::read_measurement;
    use core_gate::call::words::SKIPPED_BY_HOOK;
    use core_gate::core_body::part_a::scope::{ADD_TO_ROOM, History, RoomAdd, SET_ROOM_ROLE};
    use core_gate::kinds::{TABLE_HELD, TABLE_RUN_CUT_PENDING};
    use core_gate::words::OPENING_REQUIRED;
    use core_gate_read::carry::words::CARRY_WOULD_HOLD;
    use core_grant::fold::TakeBack;
    use core_line::TABLE_HOLD;
    use core_pack_api::{
        Callers, CarryDecl, CarryLive, EnqueueWork, HookAt, HookDecl, Narrowing, NextMove,
        OutcomeKind, VerbPattern, VerbSelector, WorkDecl, WorkTry,
    };
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    pub(super) const VERB_CORE: Name = Name::new("gate.opening_before_wait_probe");
    pub(super) const VERB_UNSIGNALLED: Name = Name::new("gate.opening_before_wait_unsignalled");
    pub(super) const WORD_CLOSED_CORE: Name = Name::new("gate.opening_before_wait_closed");
    const WORD_NO_SIGNER: Name = Name::new("gate.opening_before_wait_no_signer");
    const WORD_ADMISSION: Name = Name::new("gate.opening_before_wait_admission");
    const PACK_HOOKS: Name = Name::new("prewait_hooks");
    const HOOK_BEFORE: Name = Name::new("prewait_hooks.before");
    const VERB_CARRIED: Name = Name::new("memory.put_record");
    const PACK_RELAY: Name = Name::new("prewait_relay");
    const VERB_RELAY_START: Name = Name::new("prewait_relay.start");
    const VERB_RELAY_STEP: Name = Name::new("prewait_relay.step");
    const KIND_CORE_MARK: Name = Name::new("opening_probe.marker");
    const KIND_RELAY_SEEN: Name = Name::new("prewait_relay.seen");

    static CORE_RUNS: AtomicUsize = AtomicUsize::new(0);
    static BEYOND_RUNS: AtomicUsize = AtomicUsize::new(0);
    static FORWARD_RESULT: Mutex<Option<Refusal>> = Mutex::new(None);

    pub(super) fn core_mark_key(tag: &str) -> RowKey {
        RowKey::new(KIND_CORE_MARK, format!("prewait:{tag}").into_bytes())
    }

    pub(super) fn core_decl() -> VerbDecl {
        VerbDecl::write(
            VERB_CORE,
            Name::new("gate.opening_before_wait_in"),
            Name::new("gate.opening_before_wait_out"),
            REVERSIBLE_WORK,
            Undo::ByVerb { verb: VERB_CORE },
            &[core_gate::tables::effects::GATE],
        )
    }

    fn unsignalled_decl() -> VerbDecl {
        VerbDecl::write(
            VERB_UNSIGNALLED,
            Name::new("gate.opening_before_wait_in"),
            Name::new("gate.opening_before_wait_out"),
            REVERSIBLE_WORK,
            Undo::ByVerb {
                verb: VERB_UNSIGNALLED,
            },
            &[core_gate::tables::effects::GATE],
        )
    }

    fn mark_answer(cx: &ActContext, tag: &str, out: &[u8]) -> CoreAnswer {
        let draft = Draft::of(core_mark_key(tag), KIND_CORE_MARK, cx.place, &cx.actor);
        CoreAnswer {
            output: out.to_vec(),
            batch: Batch::new().put(draft),
            acts: Vec::new(),
        }
    }

    pub(super) fn core_body(
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        facts: &CoreFacts<'_>,
    ) -> Result<CoreAnswer, Refusal> {
        CORE_RUNS.fetch_add(1, Ordering::SeqCst);
        let frame: ActInput = postcard::from_bytes(input)
            .map_err(|_| Refusal::new(WORD_CLOSED_CORE, "unreadable prewait frame"))?;
        let tag: String = postcard::from_bytes(&frame.args)
            .map_err(|_| Refusal::new(WORD_ADMISSION, "malformed prewait args"))?;
        // Read a row from the narrowed view to prove probe reads never leak into measurement.
        let _ = view.get(&core_mark_key("probe-read-target"));
        let mut parts = tag.splitn(2, ':');
        let mode = parts.next().unwrap_or("");
        let label = parts.next().unwrap_or(&tag);
        let family = Refusal::new(WORD_CLOSED_CORE, "core prewait owner branch closed");
        match mode {
            "bind" => {
                if facts.owner_access().is_open() {
                    return Ok(mark_answer(cx, label, b"prewait-applied"));
                }
                Err(facts.deny_opening(family))
            }
            "need_signer" => {
                if facts.signer.is_none() {
                    return Err(Refusal::new(WORD_NO_SIGNER, "missing signer eligibility"));
                }
                if facts.owner_access().is_open() {
                    return Ok(mark_answer(cx, label, b"signer-applied"));
                }
                Err(facts.deny_opening(family))
            }
            "narrow_ok" => {
                let _ = facts.owner_access();
                Ok(mark_answer(cx, label, b"narrow-ok"))
            }
            "check_only" => {
                let _ = facts.owner_access();
                Err(family)
            }
            "no_check" => Err(facts.deny_opening(family)),
            "diff_why" => {
                let _ = facts.owner_access();
                let _ = facts.deny_opening(Refusal::new(WORD_CLOSED_CORE, "signalled why"));
                Err(Refusal::new(WORD_CLOSED_CORE, "altered why"))
            }
            "fabricate" => {
                let _ = facts.owner_access();
                let key = owner_open_key(VERB_CORE.as_str()).expect("key");
                Err(Refusal::new(
                    OPENING_REQUIRED,
                    format!("An Owner opening is required for {key}."),
                ))
            }
            other => Err(Refusal::new(
                WORD_ADMISSION,
                format!("unknown prewait mode: {other}"),
            )),
        }
    }

    fn unsignalled_body(
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        facts: &CoreFacts<'_>,
    ) -> Result<CoreAnswer, Refusal> {
        let frame: ActInput = postcard::from_bytes(input)
            .map_err(|_| Refusal::new(WORD_CLOSED_CORE, "unreadable unsignalled frame"))?;
        let tag: String = postcard::from_bytes(&frame.args).unwrap_or_default();
        let _ = view.get(&core_mark_key("probe-read-target"));
        if facts.owner_access().is_open() {
            return Ok(mark_answer(cx, &tag, b"unsignalled-open"));
        }
        Err(Refusal::new(
            WORD_CLOSED_CORE,
            "core prewait owner branch closed",
        ))
    }

    fn beyond_add_to_room_body(
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        facts: &CoreFacts<'_>,
    ) -> Result<CoreAnswer, Refusal> {
        BEYOND_RUNS.fetch_add(1, Ordering::SeqCst);
        let frame: ActInput =
            postcard::from_bytes(input).map_err(|_| Refusal::new(WORD_ADMISSION, "bad frame"))?;
        let add: RoomAdd = postcard::from_bytes(&frame.args)
            .map_err(|_| Refusal::new(WORD_ADMISSION, "bad room add args"))?;
        let _ = view.get(&core_mark_key("beyond-probe-read"));
        let tag = add.room;
        if tag == Id::of(TEST_P, &[b"beyond-signal"]) {
            if facts.signer.is_none() {
                return Err(Refusal::new(WORD_NO_SIGNER, "missing signer eligibility"));
            }
            if facts.owner_access().is_open() {
                return Ok(mark_answer(cx, "beyond-signal-open", b"beyond-open"));
            }
            return Err(
                facts.deny_opening(Refusal::new(WORD_CLOSED_CORE, "beyond owner branch closed"))
            );
        }
        if tag == Id::of(TEST_P, &[b"beyond-needs-local-signer"]) {
            if facts.signer.is_none() {
                return Err(Refusal::new(WORD_NO_SIGNER, "local signer required"));
            }
            return Ok(CoreAnswer::default());
        }
        if tag == Id::of(TEST_P, &[b"beyond-ok-no-signer"]) {
            return Ok(CoreAnswer::default());
        }
        Err(Refusal::new(WORD_ADMISSION, "independent beyond admission"))
    }

    struct HookPack(Pin);

    fn hook_pack_decl() -> Declaration {
        let mut d = Declaration::new(PACK_HOOKS, Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        d.grant_asked.powers.insert(powers::WORK);
        d.hooks = vec![HookDecl {
            name: HOOK_BEFORE,
            at: HookAt::Before(VerbSelector {
                verbs: vec![VerbPattern::Exact(SET_ROOM_ROLE)],
                keys: Vec::new(),
            }),
            actors: Vec::new(),
            priority: 10,
            outcomes: vec![
                OutcomeKind::Continue,
                OutcomeKind::Rewrite,
                OutcomeKind::Skip,
            ],
        }];
        d
    }

    impl CompiledBody for HookPack {
        fn pin(&self) -> Pin {
            self.0.clone()
        }

        fn call(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &[u8],
            _: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            Ok(Answer::default())
        }

        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            point: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            let Ok(mut frame) = postcard::from_bytes::<ActInput>(&point.args) else {
                return Ok(vec![HookOutcome::Continue]);
            };
            let Ok(tag) = postcard::from_bytes::<String>(&frame.args) else {
                return Ok(vec![HookOutcome::Continue]);
            };
            if tag == "skip:1" {
                return Ok(vec![HookOutcome::Skip {
                    reason: "skipped before prewait".into(),
                }]);
            }
            if tag == "bind:rewrite-to-ok" {
                frame.args = args("narrow_ok:rewritten");
                return Ok(vec![HookOutcome::Rewrite(frame.encode())]);
            }
            if tag == "narrow_ok:rewrite-to-bind" {
                frame.args = args("bind:rewritten");
                return Ok(vec![HookOutcome::Rewrite(frame.encode())]);
            }
            Ok(vec![HookOutcome::Continue])
        }
    }

    struct RelayPack(Pin);

    fn relay_pack_decl() -> Declaration {
        let mut d = Declaration::new(PACK_RELAY, Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![KindDecl::new(
            KIND_RELAY_SEEN,
            KIND_RELAY_SEEN,
            Shape::Table,
        )];
        d.effects = vec![EffectDecl {
            name: Name::new("prewait_relay.keep"),
            guarded: false,
        }];
        d.grant_asked.powers.insert(powers::READ);
        d.grant_asked.powers.insert(powers::WORK);
        d.grant_asked.powers.insert(VERB_RELAY_STEP);
        let form = Name::new("prewait_relay.form");
        let start = VerbDecl::write(
            VERB_RELAY_START,
            form.clone(),
            form.clone(),
            REVERSIBLE_WORK,
            Undo::OneWay,
            &[Name::new("prewait_relay.keep")],
        );
        let step = VerbDecl::write(
            VERB_RELAY_STEP,
            form.clone(),
            form,
            core_checkin::classes::STANDING_GRANT_WORK,
            Undo::Unstated,
            &[Name::new("prewait_relay.keep")],
        );
        d.verbs = vec![
            start,
            VerbDecl {
                callers: Callers::CoreOnly,
                ..step
            },
        ];
        d.work = vec![WorkDecl::new(VERB_RELAY_STEP)];
        d.carries = vec![CarryDecl {
            entry: VERB_RELAY_START,
            targets: vec![VerbPattern::Exact(VERB_CARRIED)],
            reads_only: false,
            live: CarryLive::Run,
        }];
        d
    }

    impl CompiledBody for RelayPack {
        fn pin(&self) -> Pin {
            self.0.clone()
        }

        fn call(
            &self,
            name: &Name,
            cx: &ActContext,
            _: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            let frame: ActInput =
                postcard::from_bytes(input).map_err(|_| Refusal::new(WORD_FRAME, "bad frame"))?;
            if *name == VERB_RELAY_START {
                return Ok(Answer {
                    work: vec![EnqueueWork {
                        kind: VERB_RELAY_STEP,
                        key: b"fwd-1".to_vec(),
                        bytes: frame.args,
                    }],
                    ..Answer::default()
                });
            }
            let tr: WorkTry = postcard::from_bytes(&frame.args)
                .map_err(|_| Refusal::new(WORD_FRAME, "bad work try"))?;
            let inner = ActInput {
                args: tr.bytes,
                place: Some(cx.place),
                ..ActInput::default()
            };
            let ans = core.forward(&VERB_CARRIED, &inner.encode(), &Narrowing::default());
            if let InnerCall::Refused(r) = ans {
                *FORWARD_RESULT.lock().unwrap() = Some(r.clone());
                let row = Draft::of(
                    RowKey::new(KIND_RELAY_SEEN, tr.key),
                    KIND_RELAY_SEEN,
                    cx.place,
                    &r.word.as_str().to_string(),
                );
                return Ok(Answer {
                    batch: Batch::new().put(row),
                    next: NextMove::Done,
                    ..Answer::default()
                });
            }
            Ok(Answer {
                next: NextMove::Done,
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

    pub(super) struct WaitCounts {
        pub(super) asks: usize,
        pub(super) held: usize,
        pub(super) run_cut_pending: usize,
        pub(super) line_holds: usize,
        pub(super) notices: usize,
    }

    pub(super) fn wait_counts(env: &Env) -> WaitCounts {
        let snap = env.gate.store.snapshot();
        WaitCounts {
            asks: snap.scan(&TABLE_ASK, b"").len(),
            held: snap.scan(&TABLE_HELD, b"").len(),
            run_cut_pending: snap.scan(&TABLE_RUN_CUT_PENDING, b"").len(),
            line_holds: snap.scan(&TABLE_HOLD, b"").len(),
            notices: snap.markers(&WORK_NOTICE).len(),
        }
    }

    pub(super) fn assert_zero_wait_delta(before: &WaitCounts, after: &WaitCounts, ctx: &str) {
        assert_eq!(after.asks, before.asks, "{ctx}: zero AskRow");
        assert_eq!(after.held, before.held, "{ctx}: zero HeldAct");
        assert_eq!(
            after.run_cut_pending, before.run_cut_pending,
            "{ctx}: zero run_cut_pending"
        );
        assert_eq!(after.line_holds, before.line_holds, "{ctx}: zero line.hold");
        assert_eq!(after.notices, before.notices, "{ctx}: zero checkin.notice");
    }

    pub(super) fn set_mode_for(env: &mut Env, whom: Whom, mode: Mode) {
        let author = Author::PolicyHolder(env.owner);
        let about = Subject::Class(REVERSIBLE_WORK);
        let row = ModeRow {
            id: core_checkin::mode_row_id(&about, &Reach::Vault, &whom, &author),
            about,
            at: Reach::Vault,
            whom,
            mode,
            author,
        };
        let bytes = postcard::to_allocvec(&ModeChange::Put(row)).expect("encodes");
        env.owner_done(Name::new("checkin.write_mode_row"), bytes, vault_place());
    }

    pub(super) fn give_id(env: &mut Env, holder: Holder, powers: &[Name]) -> GrantId {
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
        let (_, receipt) = env.owner_done(Name::new("grant.give"), bytes, vault_place());
        match receipt.acts.first() {
            Some(act_id) => GrantId::of(&[&act_id.0.to_stored()]),
            None => GrantId::of(&[&receipt.call.0.to_stored()]),
        }
    }

    pub(super) fn take_back(env: &mut Env, grant: GrantId) {
        let bytes = postcard::to_allocvec(&TakeBack { grant }).expect("encodes");
        env.owner_done(Name::new("grant.take_back"), bytes, vault_place());
    }

    pub(super) fn open_env() -> Env {
        let probe_decl = fixture_decl();
        let hook_decl = hook_pack_decl();
        let relay_decl = relay_pack_decl();
        let probe_body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(Probe(probe_decl.pin()));
        let hook_body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(HookPack(hook_decl.pin()));
        let relay_body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(RelayPack(relay_decl.pin()));
        let gate = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: Keystore::in_memory(),
            compiled: vec![probe_decl.clone(), hook_decl.clone(), relay_decl.clone()],
            bodies: vec![probe_body.clone(), hook_body.clone(), relay_body.clone()],
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Ann".into(),
            times: at(1_000),
        })
        .expect("gate opens");
        let owner = gate.first_person().expect("first person");
        let mut env = Env {
            gate,
            owner,
            clock: 1_100,
        };
        for decl in [&probe_decl, &hook_decl, &relay_decl] {
            env.owner_done(Name::new("pack.install"), decl.encode(), vault_place());
            let t = env.next_time();
            let report = env.gate.tick(t, TickBudget::default());
            assert!(report.refused.is_empty(), "{:?}", report.refused);
        }

        let mut core_d = core_gate::tables::core_decl().expect("core decl");
        core_d.verbs.push(core_decl());
        core_d.verbs.push(unsignalled_decl());
        core_d.keys.push(owner_open_decl(&VERB_CORE));
        core_d.keys.push(owner_open_decl(&VERB_UNSIGNALLED));
        core_d.keys.push(owner_open_decl(&VERB_CARRIED));
        core_d.words.error_words.push(WORD_CLOSED_CORE);
        core_d.words.error_words.push(WORD_NO_SIGNER);
        core_d.words.error_words.push(WORD_ADMISSION);

        let mut core_verbs = core_gate::core_body::all();
        for cv in &mut core_verbs {
            if cv.decl.name == ADD_TO_ROOM {
                cv.run = beyond_add_to_room_body;
            } else if cv.decl.name == SET_ROOM_ROLE || cv.decl.name == VERB_CARRIED {
                cv.run = core_body;
            }
        }
        core_verbs.push(CoreVerb {
            decl: core_decl(),
            run: core_body,
        });
        core_verbs.push(CoreVerb {
            decl: unsignalled_decl(),
            run: unsignalled_body,
        });

        let snap = env.gate.store.snapshot();
        let compiled_decls = vec![probe_decl, hook_decl, relay_decl];
        let compiled_bodies = vec![probe_body, hook_body, relay_body];
        let tables = core_gate::tables::build_tables(&core_d, &compiled_decls, &snap)
            .expect("tables with prewait core probes");
        let verbs =
            core_gate::verbs::build_verb_table(&tables, &core_verbs, &compiled_bodies, &snap)
                .expect("verb table with prewait core probes");
        env.gate.tables = Arc::new(tables);
        env.gate.verbs = Arc::new(verbs);
        env
    }

    fn open_asks_at(env: &mut Env, place: Place) -> Vec<OpenAskSeen> {
        let none = postcard::to_allocvec(&()).expect("encodes");
        let (raw, _) = env.owner_done(Name::new("checkin.open_asks"), none, place);
        postcard::from_bytes(&raw).expect("open asks")
    }

    fn confirm_one_ask_at(env: &mut Env, place: Place) {
        let asks = open_asks_at(env, place);
        assert_eq!(asks.len(), 1, "one open ask at {place:?}: {asks:?}");
        let answer = AnswerArgs {
            ask: asks[0].ask,
            reply: Reply::ApproveOnce,
            proof: core_checkin::ProofKind::HolderKey,
            effect: asks[0].effect,
        };
        let bytes = postcard::to_allocvec(&answer).expect("encodes");
        env.owner_done(Name::new("checkin.answer"), bytes, place);
        let t = env.next_time();
        let report = env.gate.tick(t, TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
    }

    pub(super) fn deny_all_asks(env: &mut Env, place: Place) {
        for ask in open_asks_at(env, place) {
            let ans = AnswerArgs {
                ask: ask.ask,
                reply: Reply::Deny,
                proof: core_checkin::ProofKind::HolderKey,
                effect: ask.effect,
            };
            let bytes = postcard::to_allocvec(&ans).expect("encodes");
            env.owner_done(Name::new("checkin.answer"), bytes, place);
        }
        let t = env.next_time();
        let _ = env.gate.tick(t, TickBudget::default());
    }

    fn invite_agent(env: &mut Env, label: &str) -> Device {
        let invite = InviteArgs {
            kind: PersonKind::Agent,
            label: label.into(),
            lasts: 86_400_000,
            by_link: true,
            asks_account: false,
        };
        let bytes = postcard::to_allocvec(&invite).expect("encodes");
        let (raw, _) = env.owner_done(Name::new("people.invite"), bytes, vault_place());
        let handed: HandedValue = postcard::from_bytes(&raw).expect("handed");
        let invited: Invited = postcard::from_bytes(&handed.answer).expect("invited");
        let secret: [u8; 32] = handed.value.as_slice().try_into().expect("secret");
        let mut keys = Keystore::in_memory();
        let key = keys.generate();
        let t = env.next_time();
        let joined = accept_on_own_proof(
            &mut env.gate,
            &keys,
            &key,
            invited.invitation,
            secret,
            &format!("join-{label}"),
            vault_place(),
            t,
        )
        .expect("agent accepts");
        assert!(matches!(joined, CallAnswer::Done { .. }), "{joined:?}");
        Device {
            id: invited.person,
            keys,
            key,
        }
    }

    pub(super) fn call_add_to_room_full(
        env: &mut Env,
        who: &Device,
        room_tag: &[u8],
        place: Place,
    ) -> CallAnswer {
        let add = RoomAdd {
            room: Id::of(TEST_P, &[room_tag]),
            who: env.owner.0,
            history: History::Full,
            role: None,
        };
        let input = ActInput {
            args: postcard::to_allocvec(&add).expect("room add encodes"),
            place: Some(place),
            ..ActInput::default()
        }
        .encode();
        let label = format!(
            "add-room-{}-{}",
            String::from_utf8_lossy(room_tag),
            env.clock
        );
        let req = CallReq {
            call: CallId::of(&[label.as_bytes()]),
            verb: ADD_TO_ROOM,
            input,
            presented: Presented::OneMachine,
            for_whom: None,
            place,
        };
        env.tell(who, &req)
    }

    pub(super) fn run_test() {
        let mut env = open_env();
        let place = world("world-before-the-wait");
        let core_key = owner_open_key(VERB_CORE.as_str()).expect("core key");
        let core_decl_v = core_decl();
        let family = Refusal::new(WORD_CLOSED_CORE, "core prewait owner branch closed");

        // Create remote eligible members Bob (Human), Scout (Agent for beyond-effect ADD_TO_ROOM),
        // and Carol (no power). All have remote device keys NOT in gate.keystore.
        let bob = env.invite("Bob");
        let scout = invite_agent(&mut env, "Scout");
        let carol = env.invite("Carol");
        give_id(
            &mut env,
            Holder::person(scout.id),
            &[powers::WORK, powers::READ],
        );
        give_id(
            &mut env,
            Holder::person(bob.id),
            &[
                VERB_CORE,
                VERB_UNSIGNALLED,
                powers::WORK,
                VERB_RELAY_START,
                powers::READ,
            ],
        );
        give_id(&mut env, pack_holder(&PACK_HOOKS), &[powers::WORK]);

        // Put Bob under AlwaysAsk for REVERSIBLE_WORK.
        set_mode_for(&mut env, Whom::Person(bob.id), Mode::AlwaysAsk);

        // 1. Signalling closed core write under AlwaysAsk -> FIRST answer Refused (NOT Held),
        //    exact gate.opening_required, why, opening_key, recorded receipt, zero wait artifacts,
        //    zero probe read-log entries, zero leaked standalone denial slot, idempotent retell.
        let before = wait_counts(&env);
        let (req1, ans1) = env.device_call(&bob, VERB_CORE, "bind:closed-1", place);
        let (r1, rec1) = refused(ans1);
        assert_eq!(r1, required(&core_key));
        assert_eq!(opening_key(&r1, &VERB_CORE), Some(core_key.clone()));
        assert_eq!(
            (rec1.verb.clone(), rec1.word.clone(), rec1.end),
            (VERB_CORE, Some(OPENING_REQUIRED), ReceiptEnd::Refused)
        );
        let stored1 = read_receipt(&env.gate.store.snapshot(), &rec1.id).expect("stored receipt");
        assert_eq!(
            (stored1.word, stored1.end),
            (Some(OPENING_REQUIRED), ReceiptEnd::Refused)
        );
        let after = wait_counts(&env);
        assert_zero_wait_delta(&before, &after, "signalling closed core write");
        assert!(
            env.gate
                .store
                .snapshot()
                .get(&core_mark_key("closed-1"))
                .is_none(),
            "refused pre-wait call must write no marker row"
        );
        let meas = read_measurement(&env.gate.store.snapshot(), &req1.call);
        assert!(
            meas.is_none_or(|m| m.served.is_empty()),
            "pre-wait probe must leave zero read-log entries in gate.measurement"
        );
        assert_eq!(
            closed_write(&core_decl_v, OwnerAccess::Closed, &family),
            None,
            "pre-wait refusal must leave zero leaked standalone denial"
        );
        // Retell of the same CallId repeats the exact bound refusal with zero wait artifacts.
        let (r1_retell, rec1_retell) = refused(env.tell(&bob, &req1));
        assert_eq!(r1_retell, r1);
        assert_eq!(rec1_retell.word, Some(OPENING_REQUIRED));
        assert_zero_wait_delta(&before, &wait_counts(&env), "retell of pre-wait refusal");

        // 2. Unsignalled / negative probe controls -> FIRST answer stays Held under AlwaysAsk,
        //    zero written probe rows, zero leaked standalone denial slot.
        let (_, ans_unsig) = env.device_call(&bob, VERB_UNSIGNALLED, "unsig-1", place);
        assert!(
            matches!(ans_unsig, CallAnswer::Held { .. }),
            "paired unsignalled core write must stay Held: {ans_unsig:?}"
        );
        assert_eq!(
            closed_write(&unsignalled_decl(), OwnerAccess::Closed, &family),
            None
        );

        for (tag, marker_label) in [
            ("narrow_ok:neg-narrow", Some("neg-narrow")),
            ("check_only:neg-check", None),
            ("no_check:neg-nocheck", None),
            ("diff_why:neg-diffwhy", None),
            ("fabricate:neg-fab", None),
        ] {
            let (_, ans) = env.device_call(&bob, VERB_CORE, tag, place);
            assert!(
                matches!(ans, CallAnswer::Held { .. }),
                "negative control {tag} must stay Held under AlwaysAsk: {ans:?}"
            );
            if let Some(lbl) = marker_label {
                assert!(
                    env.gate.store.snapshot().get(&core_mark_key(lbl)).is_none(),
                    "narrow_ok probe must discard batch rows before wait"
                );
            }
            assert_eq!(
                closed_write(&core_decl_v, OwnerAccess::Closed, &family),
                None,
                "negative control {tag} must leak zero standalone denial"
            );
        }
        deny_all_asks(&mut env, place);

        // 3. Opened caller & re-close contrast: Direct Owner, Named Grant, Setting K = true;
        //    approve once, apply once under original actor; re-closing restores gate.opening_required.
        // 3a. Direct Owner under AlwaysAsk: second Owner Dana waits -> Ann approves once ->
        //     applies once under Dana (the original actor).
        let dana = env.invite("Dana");
        env.owner_confirmed(
            Name::new("grant.make_owner"),
            postcard::to_allocvec(&Holder::person(dana.id)).expect("encodes"),
        );
        set_mode_for(&mut env, Whom::Person(dana.id), Mode::AlwaysAsk);
        CORE_RUNS.store(0, Ordering::SeqCst);
        let (_, owner_ans) = env.device_call(&dana, VERB_CORE, "bind:owner-held", place);
        assert!(
            matches!(owner_ans, CallAnswer::Held { .. }),
            "Direct Owner must still wait under AlwaysAsk: {owner_ans:?}"
        );
        assert_eq!(
            CORE_RUNS.load(Ordering::SeqCst),
            0,
            "Direct Owner must not trigger closed pre-wait probe"
        );
        confirm_one_ask_at(&mut env, place);
        assert_eq!(
            CORE_RUNS.load(Ordering::SeqCst),
            1,
            "approved Direct Owner call applies once"
        );
        let owner_row = env
            .gate
            .store
            .snapshot()
            .get(&core_mark_key("owner-held"))
            .expect("owner marker written");
        let owner_actor: Holder = owner_row.read().expect("actor");
        assert_eq!(owner_actor, Holder::person(dana.id));

        // 3b. Live Named Owner Grant for K: Held -> approve once -> applies once under Bob
        //     (resume never re-runs pre-wait probe).
        let named_grant = give_id(
            &mut env,
            Holder::person(bob.id),
            &[setting_key_power(&core_key).expect("setting key power")],
        );
        CORE_RUNS.store(0, Ordering::SeqCst);
        let (_, named_ans) = env.device_call(&bob, VERB_CORE, "bind:named-held", place);
        assert!(
            matches!(named_ans, CallAnswer::Held { .. }),
            "Named-opened Bob must wait under AlwaysAsk: {named_ans:?}"
        );
        assert_eq!(
            CORE_RUNS.load(Ordering::SeqCst),
            0,
            "Named-opened caller must skip closed pre-wait probe"
        );
        confirm_one_ask_at(&mut env, place);
        assert_eq!(
            CORE_RUNS.load(Ordering::SeqCst),
            1,
            "approved Named-opened call applies once without re-probing on resume"
        );
        let named_row = env
            .gate
            .store
            .snapshot()
            .get(&core_mark_key("named-held"))
            .expect("named marker written");
        let named_actor: Holder = named_row.read().expect("actor");
        assert_eq!(named_actor, Holder::person(bob.id));

        // TakeBack Named Grant -> re-closed fresh call restores gate.opening_required.
        take_back(&mut env, named_grant);
        let before_reclose = wait_counts(&env);
        let (_, reclosed_ans) = env.device_call(&bob, VERB_CORE, "bind:after-takeback", place);
        let (r_reclosed, _) = refused(reclosed_ans);
        assert_eq!(r_reclosed, required(&core_key));
        assert_zero_wait_delta(
            &before_reclose,
            &wait_counts(&env),
            "re-closed after take_back",
        );

        // 3c. Setting K = true -> Held -> approve once -> applies once under Bob;
        //     resetting K = false restores gate.opening_required.
        env.set_key(core_key.clone(), Value::Bool(true));
        CORE_RUNS.store(0, Ordering::SeqCst);
        let (_, setting_ans) = env.device_call(&bob, VERB_CORE, "bind:setting-held", place);
        assert!(
            matches!(setting_ans, CallAnswer::Held { .. }),
            "SettingOpen Bob must wait under AlwaysAsk: {setting_ans:?}"
        );
        assert_eq!(CORE_RUNS.load(Ordering::SeqCst), 0);
        confirm_one_ask_at(&mut env, place);
        assert_eq!(CORE_RUNS.load(Ordering::SeqCst), 1);
        let setting_row = env
            .gate
            .store
            .snapshot()
            .get(&core_mark_key("setting-held"))
            .expect("setting marker written");
        let setting_actor: Holder = setting_row.read().expect("actor");
        assert_eq!(setting_actor, Holder::person(bob.id));

        env.set_key(core_key.clone(), Value::Bool(false));
        let before_reset = wait_counts(&env);
        let (_, reset_ans) = env.device_call(&bob, VERB_CORE, "bind:after-reset", place);
        let (r_reset, _) = refused(reset_ans);
        assert_eq!(r_reset, required(&core_key));
        assert_zero_wait_delta(&before_reset, &wait_counts(&env), "re-closed after K=false");

        // 4. Actual signer, beyond-effect preflight, post-hook frame, and independent errors.
        // 4a. Remote eligible member (acting_key present, no local keystore key) calling
        //     need_signer still gets gate.opening_required instead of waiting.
        let before_sig = wait_counts(&env);
        let (_, sig_ans) = env.device_call(&bob, VERB_CORE, "need_signer:remote-1", place);
        let (r_sig, _) = refused(sig_ans);
        assert_eq!(r_sig, required(&core_key));
        assert_zero_wait_delta(&before_sig, &wait_counts(&env), "remote eligible signer");

        // 4b. Beyond-effect preflight (`scope.add_to_room` with `History::Full`):
        //     - Remote eligible member signalling closed write -> gate.opening_required in 1 probe
        //       (before local-only signer miss can misclassify).
        //     - Non-signalling write needing local signer -> keeps WORD_NO_SIGNER (not relaxed).
        //     - Independent admission error -> keeps WORD_ADMISSION.
        //     - Unchanged frame returning Ok -> never double-probed in to_the_hold.
        let room_key = owner_open_key(ADD_TO_ROOM.as_str()).expect("add_to_room key");
        let before_beyond = wait_counts(&env);
        BEYOND_RUNS.store(0, Ordering::SeqCst);
        let beyond_sig = call_add_to_room_full(&mut env, &scout, b"beyond-signal", place);
        let (r_beyond_sig, _) = refused(beyond_sig);
        assert_eq!(r_beyond_sig, required(&room_key));
        assert_eq!(opening_key(&r_beyond_sig, &ADD_TO_ROOM), Some(room_key));
        assert_eq!(
            BEYOND_RUNS.load(Ordering::SeqCst),
            1,
            "beyond signalling closed write must probe once with actual signer"
        );
        assert_zero_wait_delta(&before_beyond, &wait_counts(&env), "beyond signalling");

        let beyond_local_req =
            call_add_to_room_full(&mut env, &scout, b"beyond-needs-local-signer", place);
        let (r_local_req, _) = refused(beyond_local_req);
        assert_eq!(
            r_local_req.word, WORD_NO_SIGNER,
            "beyond preflight must not relax local signing requirements"
        );
        assert_eq!(opening_key(&r_local_req, &ADD_TO_ROOM), None);

        let beyond_adm = call_add_to_room_full(&mut env, &scout, b"beyond-independent", place);
        let (r_adm, _) = refused(beyond_adm);
        assert_eq!(r_adm.word, WORD_ADMISSION);
        assert_eq!(opening_key(&r_adm, &ADD_TO_ROOM), None);

        // Unchanged frame with beyond returning Ok -> held and never double-probed in to_the_hold.
        BEYOND_RUNS.store(0, Ordering::SeqCst);
        let beyond_ok = call_add_to_room_full(&mut env, &scout, b"beyond-ok-no-signer", place);
        assert!(
            matches!(beyond_ok, CallAnswer::Held { .. }),
            "non-signalling beyond Ok must stay Held: {beyond_ok:?}"
        );
        // 1 probe with actual_signer + 1 local_signer preflight; to_the_hold does NOT run a 3rd.
        assert_eq!(BEYOND_RUNS.load(Ordering::SeqCst), 2);
        deny_all_asks(&mut env, place);

        // 4c. Post-hook rewrites govern pre-wait outcome; hook skip keeps SKIPPED_BY_HOOK.
        let role_key = owner_open_key(SET_ROOM_ROLE.as_str()).expect("set_room_role key");
        let role_req = |tag: &str, nonce: u64| CallReq {
            call: CallId::of(&[format!("role-{tag}-{nonce}").as_bytes()]),
            verb: SET_ROOM_ROLE,
            input: ActInput {
                args: args(tag),
                place: Some(place),
                ..ActInput::default()
            }
            .encode(),
            presented: Presented::OneMachine,
            for_whom: None,
            place,
        };
        let rw_to_ok = env.tell(&bob, &role_req("bind:rewrite-to-ok", 1));
        assert!(
            matches!(rw_to_ok, CallAnswer::Held { .. }),
            "hook rewriting bind -> narrow_ok must stay Held: {rw_to_ok:?}"
        );
        deny_all_asks(&mut env, place);

        let before_rw_bind = wait_counts(&env);
        let rw_to_bind = env.tell(&bob, &role_req("narrow_ok:rewrite-to-bind", 2));
        let (r_rw_bind, _) = refused(rw_to_bind);
        assert_eq!(r_rw_bind, required(&role_key));
        assert_zero_wait_delta(
            &before_rw_bind,
            &wait_counts(&env),
            "hook rewriting narrow_ok -> bind",
        );

        let skip_ans = env.tell(&bob, &role_req("skip:1", 3));
        let (r_skip, _) = refused(skip_ans);
        assert_eq!(r_skip.word, SKIPPED_BY_HOOK);
        assert_eq!(opening_key(&r_skip, &SET_ROOM_ROLE), None);

        // 4d. Independent errors: missing ordinary power, malformed frame, carried forward.
        let (_, carol_ans) = env.device_call(&carol, VERB_CORE, "bind:no-power", place);
        let (r_carol, _) = refused(carol_ans);
        assert_ne!(r_carol.word, OPENING_REQUIRED);
        assert_eq!(opening_key(&r_carol, &VERB_CORE), None);

        let bad_req = CallReq {
            call: CallId::of(&[b"bad-prewait-frame"]),
            verb: VERB_CORE,
            input: vec![0xff, 0xff, 0xff],
            presented: Presented::OneMachine,
            for_whom: None,
            place,
        };
        let (r_bad, _) = refused(env.tell(&bob, &bad_req));
        assert_eq!(r_bad.word, core_pack_api::words::INPUT_FRAME);
        assert_eq!(opening_key(&r_bad, &VERB_CORE), None);

        // Carried forward of VERB_CORE under AlwaysAsk keeps CARRY_WOULD_HOLD.
        *FORWARD_RESULT.lock().unwrap() = None;
        let (_, start_ans) = env.device_call(&bob, VERB_RELAY_START, "bind:carried", place);
        assert!(
            matches!(start_ans, CallAnswer::Held { .. }),
            "relay start waits under AlwaysAsk: {start_ans:?}"
        );
        confirm_one_ask_at(&mut env, place);
        let t = env.next_time();
        let _ = env.gate.tick(t, TickBudget::default());
        let fwd = FORWARD_RESULT
            .lock()
            .unwrap()
            .clone()
            .expect("relay step forwarded VERB_CORE");
        assert_eq!(
            fwd.word, CARRY_WOULD_HOLD,
            "carried forward under AlwaysAsk must keep CARRY_WOULD_HOLD: {fwd:?}"
        );
        assert_eq!(opening_key(&fwd, &VERB_CARRIED), None);

        // 5. No-Gate bench: calling core_body directly returns original family word and arms nothing.
        let no_blobs = |_: &RowKey| Vec::new();
        let no_children = |_: &RowKey, _: &str| Vec::new();
        let bench_facts = CoreFacts {
            folded: &env.gate.folded,
            tables: &env.gate.tables,
            machine: env.gate.machine,
            copy: env.gate.copy,
            times: at(50_000),
            signer: None,
            large_bytes_of: &no_blobs,
            called_by: None,
            parent_fields: &[],
            children_in_vault: &no_children,
            owner_access_of: &|| OwnerAccess::Closed,
        };
        let bench_cx = ActContext {
            actor: Holder::person(bob.id),
            for_whom: Holder::person(bob.id),
            place,
            settings: BTreeMap::new(),
            at: Moment(50_000),
            act: Id::of(TEST_P, &[b"bench-act"]),
            scope: core_scope::ScopeValue::nothing(bob.id.0, Moment(50_000)),
        };
        let bench_input = ActInput {
            args: args("bind:bench"),
            ..ActInput::default()
        }
        .encode();
        let snap = env.gate.store.snapshot();
        let bench_res = core_body(&bench_cx, &snap, &bench_input, &bench_facts);
        let bench_err = bench_res.expect_err("bench call must refuse with family word");
        assert_eq!(bench_err, family);
        assert_eq!(opening_key(&bench_err, &VERB_CORE), None);
        assert_eq!(
            closed_write(&core_decl_v, OwnerAccess::Closed, &bench_err),
            None,
            "no-Gate bench must arm nothing"
        );
    }
}

#[test]
fn opening_before_the_wait() {
    pre_wait::run_test();
}

mod pre_wait_packs {
    use super::*;
    use core_gate::call::read_measurement;
    use core_gate::core_body::part_a::scope::{ADD_TO_ROOM, History, RoomAdd};
    use core_gate::words::{INPUT_UNREADABLE, OPENING_REQUIRED};
    use core_pack::verbs::ACCEPT_UPGRADE;
    use core_pack::words::UPGRADE_WAITS;
    use core_rows::memory::{Source, Writer, WriterClass};
    use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};

    const PACK_PREWAIT: Name = Name::new("prewait_pack");
    const VERB_PACK_WRITE: Name = Name::new("prewait_pack.write");
    const VERB_PACK_UNKEYED: Name = Name::new("prewait_pack.unkeyed");
    const VERB_PACK_INNER: Name = Name::new("prewait_pack.inner");
    const KIND_PACK_MARK: Name = Name::new("prewait_pack.marker");
    const KIND_PACK_REC: Name = Name::new("prewait_pack.record");
    const EFFECT_PACK_MARK: Name = Name::new("prewait_pack.mark");
    const WORD_PACK_CLOSED: Name = Name::new("prewait_pack.closed");
    const WORD_PACK_FRAME: Name = Name::new("prewait_pack.frame");
    const WORD_REACHES_OTHER: Name = Name::new("gate.reaches_other_word");

    static PACK_BEFORE_WAIT_RUNS: AtomicUsize = AtomicUsize::new(0);
    static PACK_CALL_RUNS: AtomicUsize = AtomicUsize::new(0);
    static INNER_CALL_RUNS: AtomicUsize = AtomicUsize::new(0);
    // 0 = unsignalled UPGRADE_WAITS; 1 = matching bound UPGRADE_WAITS;
    // 2 = bound UPGRADE_WAITS with different why; 3 = bound different word;
    // 4 = body returns Ok(()) despite reaches error.
    static REACHES_BODY_MODE: AtomicU8 = AtomicU8::new(0);

    fn pack_mark_key(label: &str) -> RowKey {
        RowKey::new(KIND_PACK_MARK, format!("pack-prewait:{label}").into_bytes())
    }

    fn record_kind_decl() -> KindDecl {
        KindDecl::new(KIND_PACK_REC, KIND_PACK_REC, Shape::Record)
    }

    fn prewait_pack_decl() -> Declaration {
        let mut d = Declaration::new(PACK_PREWAIT, Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        d.kinds
            .push(KindDecl::new(KIND_PACK_MARK, KIND_PACK_MARK, Shape::Table));
        d.kinds.push(record_kind_decl());
        d.effects.push(EffectDecl {
            name: EFFECT_PACK_MARK,
            guarded: false,
        });
        d.words.error_words = vec![WORD_PACK_CLOSED, WORD_PACK_FRAME];
        let inp = Name::new("prewait_pack.in");
        let out = Name::new("prewait_pack.out");
        let make_write = |verb: Name| {
            VerbDecl::write(
                verb,
                inp.clone(),
                out.clone(),
                REVERSIBLE_WORK,
                Undo::ByVerb {
                    verb: VERB_PACK_WRITE,
                },
                &[EFFECT_PACK_MARK],
            )
        };
        d.verbs = vec![
            make_write(VERB_PACK_WRITE),
            make_write(VERB_PACK_UNKEYED),
            make_write(VERB_PACK_INNER),
        ];
        d.keys.push(owner_open_decl(&VERB_PACK_WRITE));
        d
    }

    fn pack_closed_family() -> Refusal {
        Refusal::new(WORD_PACK_CLOSED, "pack prewait owner branch closed")
    }

    fn decode_tag(input: &[u8]) -> Option<String> {
        let frame = postcard::from_bytes::<ActInput>(input).ok()?;
        postcard::from_bytes::<String>(&frame.args).ok()
    }

    /// Shared predicate called by BOTH `CompiledBody::before_wait` and `CompiledBody::call`.
    fn shared_pack_predicate(
        verb: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<String, Refusal> {
        let Some(tag) = decode_tag(input) else {
            return Err(Refusal::new(WORD_PACK_FRAME, "unreadable pack frame"));
        };
        let mut parts = tag.splitn(2, ':');
        let mode = parts.next().unwrap_or("");
        let label = parts.next().unwrap_or(&tag).to_string();
        let family = pack_closed_family();
        let pack_key = owner_open_key(VERB_PACK_WRITE.as_str()).expect("pack owner_open key");

        // Exercise pure read-only facts on `core` and `view` to confirm they work without poisoning
        // and leave zero measurement leak during `before_wait`.
        let _ = view.get(&pack_mark_key("probe-read-target"));
        let _ = core
            .memory()
            .read_row(view, &pack_mark_key("probe-read-row"));
        let owners = core.owners()?;
        assert!(
            !owners.is_empty(),
            "read-only owners() returns vault Owners"
        );
        assert!(!core.called_by_a_body());
        assert_eq!(core.calling_pack(), None);
        let _ = core.setting_at(&pack_key, &cx.place)?;

        match mode {
            "bind" => {
                if core.owner_access().is_open() {
                    Ok(label)
                } else {
                    Err(core.deny_opening(family))
                }
            }
            "narrow_ok" => {
                let _ = core.owner_access();
                Ok(label)
            }
            "check_only" => {
                let _ = core.owner_access();
                Err(family)
            }
            "no_check" => Err(core.deny_opening(family)),
            "diff_why" => {
                let _ = core.owner_access();
                let _ = core.deny_opening(family);
                Err(Refusal::new(WORD_PACK_CLOSED, "altered why after signal"))
            }
            "fabricate" => Err(Refusal::new(
                OPENING_REQUIRED,
                format!("An Owner opening is required for {pack_key}."),
            )),
            "poison_call_verb" => {
                let inner = core.call_verb(&VERB_PACK_INNER, input);
                assert!(
                    matches!(inner, InnerCall::Refused(_)),
                    "call_verb inside before_wait must refuse: {inner:?}"
                );
                let _ = core.owner_access();
                Err(core.deny_opening(family))
            }
            "poison_call_port" => {
                let port = PortCall::new(Name::new("prewait_pack.port"), Name::new("send"));
                let ans = core.call_port(&port, b"payload", None);
                assert!(
                    matches!(ans, PortAnswer::Refused(_)),
                    "call_port inside before_wait must refuse: {ans:?}"
                );
                let _ = core.owner_access();
                Err(core.deny_opening(family))
            }
            "poison_stage_blob" => {
                let staged = core.stage_blob(b"staged-bytes");
                assert!(staged.is_err(), "stage_blob inside before_wait must refuse");
                let _ = core.owner_access();
                Err(core.deny_opening(family))
            }
            "poison_put_record" => {
                let writer = core.memory().writer().unwrap_or(Writer {
                    id: cx.actor.id,
                    class: WriterClass::Human,
                });
                let wcx = WriteContext { writer, at: cx.at };
                let rec = NewRecord {
                    place: cx.place,
                    text: "poisoned record".into(),
                    fields: BTreeMap::new(),
                    source: Source::UserStated,
                    level: 0,
                    written_from: Vec::new(),
                    origin: b"poison-put-record".to_vec(),
                };
                let put = core
                    .memory()
                    .put_record(view, &record_kind_decl(), &wcx, rec);
                assert!(
                    put.is_err(),
                    "memory().put_record inside before_wait must refuse"
                );
                let _ = core.owner_access();
                Err(core.deny_opening(family))
            }
            "poison_after_signal" => {
                let _ = core.owner_access();
                let signalled = core.deny_opening(family);
                let inner = core.call_verb(&VERB_PACK_INNER, input);
                assert!(
                    matches!(inner, InnerCall::Refused(_)),
                    "call_verb after signal must still refuse and poison"
                );
                Err(signalled)
            }
            other => {
                let _ = verb;
                panic!("unexpected prewait_pack mode: {other}")
            }
        }
    }

    struct PreWaitPackBody(Pin);

    impl CompiledBody for PreWaitPackBody {
        fn pin(&self) -> Pin {
            self.0.clone()
        }

        fn reads_input(&self, verb: &Name, input: &[u8]) -> bool {
            if *verb == VERB_PACK_INNER {
                return true;
            }
            let Some(tag) = decode_tag(input) else {
                return false;
            };
            !tag.starts_with("unreadable:")
        }

        fn before_wait(
            &self,
            name: &Name,
            cx: &ActContext,
            view: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<(), Refusal> {
            PACK_BEFORE_WAIT_RUNS.fetch_add(1, Ordering::SeqCst);
            if *name == VERB_PACK_WRITE || *name == VERB_PACK_UNKEYED {
                shared_pack_predicate(name, cx, view, input, core).map(|_| ())
            } else {
                Ok(())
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

        fn call(
            &self,
            name: &Name,
            cx: &ActContext,
            view: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            if *name == VERB_PACK_INNER {
                INNER_CALL_RUNS.fetch_add(1, Ordering::SeqCst);
                return Ok(Answer {
                    output: b"inner-ok".to_vec(),
                    ..Answer::default()
                });
            }
            PACK_CALL_RUNS.fetch_add(1, Ordering::SeqCst);
            let label = shared_pack_predicate(name, cx, view, input, core)?;
            let draft = Draft::of(pack_mark_key(&label), KIND_PACK_MARK, cx.place, &cx.actor);
            Ok(Answer {
                output: format!("pack-applied:{label}").into_bytes(),
                batch: Batch::new().put(draft),
                ..Answer::default()
            })
        }
    }

    fn reaches_accept_upgrade_body(
        _cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        facts: &CoreFacts<'_>,
    ) -> Result<CoreAnswer, Refusal> {
        let frame: ActInput = postcard::from_bytes(input)
            .map_err(|_| Refusal::new(core_pack_api::words::INPUT_FRAME, "bad frame"))?;
        let decl = Declaration::decode(&frame.args)?;
        let exact_why = format!(
            "the changed declaration of the pack {} waits for the Owner: only the Owner's own pack.accept_upgrade takes it",
            decl.name
        );
        match REACHES_BODY_MODE.load(Ordering::SeqCst) {
            0 => {
                // Unsignalled matching refusal (mirrors unmodified pack::accept_upgrade).
                if facts.called_by.is_some() || !facts.owner_access().is_open() {
                    return Err(Refusal::new(UPGRADE_WAITS, exact_why));
                }
                Ok(CoreAnswer {
                    output: b"upgrade-open".to_vec(),
                    ..CoreAnswer::default()
                })
            }
            1 => {
                // Matching bound denial via facts.owner_access() + facts.deny_opening().
                if facts.called_by.is_some() {
                    return Err(Refusal::new(UPGRADE_WAITS, exact_why));
                }
                if !facts.owner_access().is_open() {
                    return Err(facts.deny_opening(Refusal::new(UPGRADE_WAITS, exact_why)));
                }
                Ok(CoreAnswer {
                    output: b"upgrade-open".to_vec(),
                    ..CoreAnswer::default()
                })
            }
            2 => {
                // Bound denial with a different `why` -> must NOT replace reaches' orig_err.
                if !facts.owner_access().is_open() {
                    return Err(
                        facts.deny_opening(Refusal::new(UPGRADE_WAITS, "different why from body"))
                    );
                }
                Ok(CoreAnswer::default())
            }
            3 => {
                // Bound denial with a different `word` -> must NOT replace reaches' orig_err.
                if !facts.owner_access().is_open() {
                    return Err(facts.deny_opening(Refusal::new(WORD_REACHES_OTHER, exact_why)));
                }
                Ok(CoreAnswer::default())
            }
            4 => {
                // Body returns Ok despite reaches returning Err -> must NOT replace orig_err.
                let _ = facts.owner_access();
                Ok(CoreAnswer::default())
            }
            other => panic!("unexpected REACHES_BODY_MODE: {other}"),
        }
    }

    fn reaches_ok_room_add_body(
        _cx: &ActContext,
        _view: &dyn View,
        _input: &[u8],
        _facts: &CoreFacts<'_>,
    ) -> Result<CoreAnswer, Refusal> {
        Ok(CoreAnswer {
            output: b"room-add-ok".to_vec(),
            ..CoreAnswer::default()
        })
    }

    fn open_asks_at(env: &mut Env, place: Place) -> Vec<OpenAskSeen> {
        let none = postcard::to_allocvec(&()).expect("encodes");
        let (raw, _) = env.owner_done(Name::new("checkin.open_asks"), none, place);
        postcard::from_bytes(&raw).expect("open asks")
    }

    fn confirm_one_ask_at(env: &mut Env, place: Place) {
        let asks = open_asks_at(env, place);
        assert_eq!(asks.len(), 1, "one open ask at {place:?}: {asks:?}");
        let answer = AnswerArgs {
            ask: asks[0].ask,
            reply: Reply::ApproveOnce,
            proof: core_checkin::ProofKind::HolderKey,
            effect: asks[0].effect,
        };
        let bytes = postcard::to_allocvec(&answer).expect("encodes");
        env.owner_done(Name::new("checkin.answer"), bytes, place);
        let t = env.next_time();
        let report = env.gate.tick(t, TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
    }

    fn deny_all_asks(env: &mut Env, place: Place) {
        for ask in open_asks_at(env, place) {
            let answer = AnswerArgs {
                ask: ask.ask,
                reply: Reply::Deny,
                proof: core_checkin::ProofKind::HolderKey,
                effect: ask.effect,
            };
            let bytes = postcard::to_allocvec(&answer).expect("encodes");
            env.owner_done(Name::new("checkin.answer"), bytes, place);
        }
    }

    fn invite_agent(env: &mut Env, label: &str) -> Device {
        let invite = InviteArgs {
            kind: PersonKind::Agent,
            label: label.into(),
            lasts: 86_400_000,
            by_link: true,
            asks_account: false,
        };
        let bytes = postcard::to_allocvec(&invite).expect("encodes");
        let (raw, _) = env.owner_done(Name::new("people.invite"), bytes, vault_place());
        let handed: HandedValue = postcard::from_bytes(&raw).expect("handed");
        let invited: Invited = postcard::from_bytes(&handed.answer).expect("invited");
        let secret: [u8; 32] = handed.value.as_slice().try_into().expect("secret");
        let mut keys = Keystore::in_memory();
        let key = keys.generate();
        let t = env.next_time();
        let joined = accept_on_own_proof(
            &mut env.gate,
            &keys,
            &key,
            invited.invitation,
            secret,
            &format!("join-{label}"),
            vault_place(),
            t,
        )
        .expect("agent accepts");
        assert!(matches!(joined, CallAnswer::Done { .. }), "{joined:?}");
        Device {
            id: invited.person,
            keys,
            key,
        }
    }

    fn open_packs_env() -> (Env, Declaration) {
        let probe_decl = fixture_decl();
        let pack_decl = prewait_pack_decl();
        let probe_body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(Probe(probe_decl.pin()));
        let pack_body: Arc<dyn CompiledBody + Send + Sync> =
            Arc::new(PreWaitPackBody(pack_decl.pin()));
        let gate = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: Keystore::in_memory(),
            compiled: vec![probe_decl.clone(), pack_decl.clone()],
            bodies: vec![probe_body.clone(), pack_body.clone()],
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Ann".into(),
            times: at(1_000),
        })
        .expect("gate opens");
        let owner = gate.first_person().expect("first person");
        let mut env = Env {
            gate,
            owner,
            clock: 1_100,
        };
        for decl in [&probe_decl, &pack_decl] {
            env.owner_done(Name::new("pack.install"), decl.encode(), vault_place());
            let t = env.next_time();
            let report = env.gate.tick(t, TickBudget::default());
            assert!(report.refused.is_empty(), "{:?}", report.refused);
        }
        (env, pack_decl)
    }

    fn install_reaches_test_bodies(env: &mut Env, pack_decl: &Declaration) {
        let probe_decl = fixture_decl();
        let probe_body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(Probe(probe_decl.pin()));
        let pack_body: Arc<dyn CompiledBody + Send + Sync> =
            Arc::new(PreWaitPackBody(pack_decl.pin()));
        let mut core_d = core_gate::tables::core_decl().expect("core decl");
        core_d.words.error_words.push(WORD_REACHES_OTHER);
        let mut core_verbs = core_gate::core_body::all();
        for cv in &mut core_verbs {
            if cv.decl.name == ACCEPT_UPGRADE {
                cv.run = reaches_accept_upgrade_body;
            } else if cv.decl.name == ADD_TO_ROOM {
                cv.run = reaches_ok_room_add_body;
            }
        }
        let snap = env.gate.store.snapshot();
        let compiled_decls = vec![probe_decl, pack_decl.clone()];
        let compiled_bodies = vec![probe_body, pack_body];
        let tables = core_gate::tables::build_tables(&core_d, &compiled_decls, &snap)
            .expect("tables with reaches test bodies");
        let verbs =
            core_gate::verbs::build_verb_table(&tables, &core_verbs, &compiled_bodies, &snap)
                .expect("verb table with reaches test bodies");
        env.gate.tables = Arc::new(tables);
        env.gate.verbs = Arc::new(verbs);
    }

    pub(super) fn run_test() {
        let (mut env, pack_decl) = open_packs_env();
        let place = world("pack-prewait-world");
        let pack_key = owner_open_key(VERB_PACK_WRITE.as_str()).expect("pack owner_open key");
        let pack_verb_decl = pack_decl
            .verbs
            .iter()
            .find(|v| v.name == VERB_PACK_WRITE)
            .expect("pack write decl")
            .clone();
        let family = pack_closed_family();

        let bob = env.invite("Bob");
        pre_wait::give_id(
            &mut env,
            Holder::person(bob.id),
            &[
                VERB_PACK_WRITE,
                VERB_PACK_UNKEYED,
                VERB_PACK_INNER,
                VERB_WRITE,
                ACCEPT_UPGRADE,
                powers::WORK,
                powers::READ,
            ],
        );
        pre_wait::set_mode_for(&mut env, Whom::Person(bob.id), Mode::AlwaysAsk);

        // 1. Signalling pack `before_wait` under AlwaysAsk:
        //    FIRST answer Refused (NOT Held), exact gate.opening_required, exact why,
        //    opening_key == Some(K), refused receipt stored, zero AskRow / HeldAct / notices /
        //    launch draft / money hold, zero target writes, zero measurement leak, and
        //    CompiledBody::call was NOT invoked!
        PACK_BEFORE_WAIT_RUNS.store(0, Ordering::SeqCst);
        PACK_CALL_RUNS.store(0, Ordering::SeqCst);
        let before = pre_wait::wait_counts(&env);
        let (req1, ans1) = env.device_call(&bob, VERB_PACK_WRITE, "bind:closed-1", place);
        let (r1, rec1) = refused(ans1);
        assert_eq!(r1, required(&pack_key));
        assert_eq!(
            r1.why,
            format!("An Owner opening is required for {pack_key}.")
        );
        assert_eq!(opening_key(&r1, &VERB_PACK_WRITE), Some(pack_key.clone()));
        assert_eq!(
            (rec1.verb.clone(), rec1.word.clone(), rec1.end),
            (VERB_PACK_WRITE, Some(OPENING_REQUIRED), ReceiptEnd::Refused)
        );
        let stored1 = read_receipt(&env.gate.store.snapshot(), &rec1.id).expect("stored receipt");
        assert_eq!(
            (stored1.verb, stored1.word, stored1.end),
            (VERB_PACK_WRITE, Some(OPENING_REQUIRED), ReceiptEnd::Refused)
        );
        pre_wait::assert_zero_wait_delta(&before, &pre_wait::wait_counts(&env), "pack signalling");
        assert!(
            env.gate
                .store
                .snapshot()
                .get(&pack_mark_key("closed-1"))
                .is_none(),
            "refused pack pre-wait must write zero target rows"
        );
        assert_eq!(
            PACK_BEFORE_WAIT_RUNS.load(Ordering::SeqCst),
            1,
            "before_wait must run once"
        );
        assert_eq!(
            PACK_CALL_RUNS.load(Ordering::SeqCst),
            0,
            "CompiledBody::call must NOT be invoked when before_wait denies"
        );
        let meas = read_measurement(&env.gate.store.snapshot(), &req1.call);
        assert!(
            meas.is_none_or(|m| m.served.is_empty()),
            "pack before_wait probe reads must never leak into gate.measurement"
        );
        assert_eq!(
            closed_write(&pack_verb_decl, OwnerAccess::Closed, &family),
            None,
            "pack pre-wait refusal must leave zero leaked standalone denial"
        );
        // Retell of same CallId repeats exact bound refusal with zero wait artifacts and zero call.
        let (r1_retell, rec1_retell) = refused(env.tell(&bob, &req1));
        assert_eq!(r1_retell, r1);
        assert_eq!(rec1_retell.word, Some(OPENING_REQUIRED));
        assert_eq!(PACK_CALL_RUNS.load(Ordering::SeqCst), 0);
        pre_wait::assert_zero_wait_delta(
            &before,
            &pre_wait::wait_counts(&env),
            "retell of pack pre-wait refusal",
        );

        // Non-binding / negative controls on before_wait stay Held under AlwaysAsk, with call == 0.
        for (verb, tag) in [
            (VERB_PACK_WRITE, "narrow_ok:neg-narrow"),
            (VERB_PACK_WRITE, "check_only:neg-check"),
            (VERB_PACK_WRITE, "no_check:neg-nocheck"),
            (VERB_PACK_WRITE, "diff_why:neg-diffwhy"),
            (VERB_PACK_WRITE, "fabricate:neg-fab"),
            (VERB_PACK_UNKEYED, "bind:neg-unkeyed"),
        ] {
            PACK_CALL_RUNS.store(0, Ordering::SeqCst);
            let (_, ans) = env.device_call(&bob, verb.clone(), tag, place);
            assert!(
                matches!(ans, CallAnswer::Held { .. }),
                "negative control {verb}/{tag} must stay Held: {ans:?}"
            );
            assert_eq!(PACK_CALL_RUNS.load(Ordering::SeqCst), 0);
            assert_eq!(
                closed_write(&pack_verb_decl, OwnerAccess::Closed, &family),
                None,
                "negative control {verb}/{tag} must leak zero standalone denial"
            );
        }
        deny_all_asks(&mut env, place);

        // 2. Poison guard: calling forbidden CoreCalls / mutating MemoryCalls methods, catching the
        //    refusal, and returning Err(core.deny_opening(family)) (or signalling before poisoning)
        //    MUST be poisoned and discarded -> falls through to Held with zero inner calls/effects.
        for tag in [
            "poison_call_verb:p1",
            "poison_call_port:p2",
            "poison_stage_blob:p3",
            "poison_put_record:p4",
            "poison_after_signal:p5",
        ] {
            PACK_CALL_RUNS.store(0, Ordering::SeqCst);
            INNER_CALL_RUNS.store(0, Ordering::SeqCst);
            let (_, ans) = env.device_call(&bob, VERB_PACK_WRITE, tag, place);
            assert!(
                matches!(ans, CallAnswer::Held { .. }),
                "poisoned before_wait ({tag}) must be discarded and fall through to Held: {ans:?}"
            );
            assert_eq!(
                INNER_CALL_RUNS.load(Ordering::SeqCst),
                0,
                "poisoned before_wait ({tag}) must never invoke inner verbs"
            );
            assert_eq!(
                PACK_CALL_RUNS.load(Ordering::SeqCst),
                0,
                "poisoned before_wait ({tag}) must not invoke CompiledBody::call"
            );
            assert_eq!(
                closed_write(&pack_verb_decl, OwnerAccess::Closed, &family),
                None,
                "poisoned before_wait ({tag}) must leak zero standalone denial"
            );
        }
        assert!(
            env.gate
                .store
                .snapshot()
                .scan(&KIND_PACK_REC, b"")
                .is_empty(),
            "poisoned put_record must write zero records"
        );
        deny_all_asks(&mut env, place);

        // 3. Frame validation precedence (`reads_input`):
        //    Unreadable frame returns gate.input_unreadable (NOT gate.opening_required and NOT Held),
        //    never invokes before_wait or call, and creates zero wait artifacts.
        let before_unreadable = pre_wait::wait_counts(&env);
        PACK_BEFORE_WAIT_RUNS.store(0, Ordering::SeqCst);
        PACK_CALL_RUNS.store(0, Ordering::SeqCst);
        let (_, ans_unreadable) =
            env.device_call(&bob, VERB_PACK_WRITE, "unreadable:closed-1", place);
        let (r_unreadable, rec_unreadable) = refused(ans_unreadable);
        assert_eq!(
            r_unreadable.word, INPUT_UNREADABLE,
            "unreadable frame must return gate.input_unreadable, got: {r_unreadable:?}"
        );
        assert_eq!(rec_unreadable.word, Some(INPUT_UNREADABLE));
        assert_eq!(opening_key(&r_unreadable, &VERB_PACK_WRITE), None);
        assert_eq!(
            PACK_BEFORE_WAIT_RUNS.load(Ordering::SeqCst),
            0,
            "reads_input failure must stop ahead of before_wait"
        );
        assert_eq!(PACK_CALL_RUNS.load(Ordering::SeqCst), 0);
        pre_wait::assert_zero_wait_delta(
            &before_unreadable,
            &pre_wait::wait_counts(&env),
            "unreadable frame",
        );

        // Raw invalid args bytes inside a valid ActInput also return gate.input_unreadable.
        let bad_args_req = CallReq {
            call: CallId::of(&[b"pack-prewait-bad-args"]),
            verb: VERB_PACK_WRITE,
            input: ActInput {
                args: vec![0xff, 0xff, 0xff],
                ..ActInput::default()
            }
            .encode(),
            presented: Presented::OneMachine,
            for_whom: None,
            place,
        };
        let (r_bad_args, _) = refused(env.tell(&bob, &bad_args_req));
        assert_eq!(r_bad_args.word, INPUT_UNREADABLE);
        assert_eq!(opening_key(&r_bad_args, &VERB_PACK_WRITE), None);
        assert_eq!(PACK_BEFORE_WAIT_RUNS.load(Ordering::SeqCst), 0);

        // 4. Silent pack & opened caller controls:
        // 4a. Silent pack (`Probe` uses default `CompiledBody::before_wait` -> Ok(())) waits under AlwaysAsk.
        let (_, silent_ans) = env.device_call(&bob, VERB_WRITE, "silent-wait-1", place);
        assert!(
            matches!(silent_ans, CallAnswer::Held { .. }),
            "silent pack using default before_wait must still wait (Held): {silent_ans:?}"
        );
        deny_all_asks(&mut env, place);

        // 4b. Direct Owner under AlwaysAsk: waits (Held), skips before_wait, succeeds once confirmed.
        let dana = env.invite("Dana");
        env.owner_confirmed(
            Name::new("grant.make_owner"),
            postcard::to_allocvec(&Holder::person(dana.id)).expect("encodes"),
        );
        pre_wait::set_mode_for(&mut env, Whom::Person(dana.id), Mode::AlwaysAsk);
        PACK_BEFORE_WAIT_RUNS.store(0, Ordering::SeqCst);
        PACK_CALL_RUNS.store(0, Ordering::SeqCst);
        let (_, direct_ans) = env.device_call(&dana, VERB_PACK_WRITE, "bind:direct-ok", place);
        assert!(
            matches!(direct_ans, CallAnswer::Held { .. }),
            "Direct Owner must wait under AlwaysAsk: {direct_ans:?}"
        );
        assert_eq!(PACK_BEFORE_WAIT_RUNS.load(Ordering::SeqCst), 0);
        assert_eq!(PACK_CALL_RUNS.load(Ordering::SeqCst), 0);
        confirm_one_ask_at(&mut env, place);
        assert_eq!(PACK_BEFORE_WAIT_RUNS.load(Ordering::SeqCst), 0);
        assert_eq!(PACK_CALL_RUNS.load(Ordering::SeqCst), 1);
        let direct_row = env
            .gate
            .store
            .snapshot()
            .get(&pack_mark_key("direct-ok"))
            .expect("direct owner marker written after confirmation");
        assert_eq!(
            direct_row.read::<Holder>().unwrap(),
            Holder::person(dana.id)
        );

        // 4c. Live Named opening: waits (Held), skips before_wait, succeeds once confirmed;
        //     taking back the Grant re-closes and restores gate.opening_required.
        let named_grant = pre_wait::give_id(
            &mut env,
            Holder::person(bob.id),
            &[setting_key_power(&pack_key).expect("pack setting key power")],
        );
        PACK_BEFORE_WAIT_RUNS.store(0, Ordering::SeqCst);
        PACK_CALL_RUNS.store(0, Ordering::SeqCst);
        let (_, named_ans) = env.device_call(&bob, VERB_PACK_WRITE, "bind:named-ok", place);
        assert!(
            matches!(named_ans, CallAnswer::Held { .. }),
            "Named-opened caller must wait under AlwaysAsk: {named_ans:?}"
        );
        assert_eq!(PACK_BEFORE_WAIT_RUNS.load(Ordering::SeqCst), 0);
        assert_eq!(PACK_CALL_RUNS.load(Ordering::SeqCst), 0);
        confirm_one_ask_at(&mut env, place);
        assert_eq!(PACK_BEFORE_WAIT_RUNS.load(Ordering::SeqCst), 0);
        assert_eq!(PACK_CALL_RUNS.load(Ordering::SeqCst), 1);
        assert!(
            env.gate
                .store
                .snapshot()
                .get(&pack_mark_key("named-ok"))
                .is_some(),
            "named-opened pack write succeeds once confirmed"
        );
        pre_wait::take_back(&mut env, named_grant);
        let (_, reclosed_named) =
            env.device_call(&bob, VERB_PACK_WRITE, "bind:reclosed-named", place);
        let (r_reclosed_named, _) = refused(reclosed_named);
        assert_eq!(r_reclosed_named, required(&pack_key));

        // 4d. Settled Setting (`SettingOpen`): waits (Held), skips before_wait, succeeds once confirmed.
        env.set_key(pack_key.clone(), Value::Bool(true));
        PACK_BEFORE_WAIT_RUNS.store(0, Ordering::SeqCst);
        PACK_CALL_RUNS.store(0, Ordering::SeqCst);
        let (_, setting_ans) = env.device_call(&bob, VERB_PACK_WRITE, "bind:setting-ok", place);
        assert!(
            matches!(setting_ans, CallAnswer::Held { .. }),
            "SettingOpen caller must wait under AlwaysAsk: {setting_ans:?}"
        );
        assert_eq!(PACK_BEFORE_WAIT_RUNS.load(Ordering::SeqCst), 0);
        assert_eq!(PACK_CALL_RUNS.load(Ordering::SeqCst), 0);
        confirm_one_ask_at(&mut env, place);
        assert_eq!(PACK_BEFORE_WAIT_RUNS.load(Ordering::SeqCst), 0);
        assert_eq!(PACK_CALL_RUNS.load(Ordering::SeqCst), 1);
        assert!(
            env.gate
                .store
                .snapshot()
                .get(&pack_mark_key("setting-ok"))
                .is_some(),
            "setting-opened pack write succeeds once confirmed"
        );
        env.set_key(pack_key.clone(), Value::Bool(false));

        // 5. Earlier exit on `reaches` (`_reaching`) in `act_facts`:
        //    Test with `pack.accept_upgrade` (in `BRING_INTO_FORCE`, keyed by
        //    `owner_open.pack.accept_upgrade`) and `scope.add_to_room` (successful `reaches`
        //    returning extra guarded effects).
        let upgrade_key =
            owner_open_key(ACCEPT_UPGRADE.as_str()).expect("pack.accept_upgrade owner_open key");
        let mut upgraded_decl = pack_decl.clone();
        upgraded_decl.version = Version::new(1, 0, 1);
        let upgrade_req = |tag: &str, payload: Vec<u8>| CallReq {
            call: CallId::of(&[b"reaches-upgrade", tag.as_bytes()]),
            verb: ACCEPT_UPGRADE,
            input: ActInput {
                args: payload,
                ..ActInput::default()
            }
            .encode(),
            presented: Presented::OneMachine,
            for_whom: None,
            place: vault_place(),
        };

        // 5a. Unmodified real `pack.accept_upgrade` (unsignalled): reaches returns UPGRADE_WAITS,
        //     pure body returns unsignalled UPGRADE_WAITS -> propagates UPGRADE_WAITS unchanged.
        let before_real_upg = pre_wait::wait_counts(&env);
        let (r_real_upg, _) =
            refused(env.tell(&bob, &upgrade_req("real-unsig", upgraded_decl.encode())));
        assert_eq!(r_real_upg.word, UPGRADE_WAITS);
        assert_eq!(opening_key(&r_real_upg, &ACCEPT_UPGRADE), None);
        pre_wait::assert_zero_wait_delta(
            &before_real_upg,
            &pre_wait::wait_counts(&env),
            "unmodified pack.accept_upgrade reaches error",
        );

        // Install test bodies for `pack.accept_upgrade` and `scope.add_to_room` to exercise
        // matching bound denial, non-matching why/word, Ok body on Err reaches, and Ok reaches.
        install_reaches_test_bodies(&mut env, &pack_decl);

        // 5b. Matching bound core denial on terminal `reaches` error -> converts to gate.opening_required!
        REACHES_BODY_MODE.store(1, Ordering::SeqCst);
        let before_match = pre_wait::wait_counts(&env);
        let (r_match, rec_match) =
            refused(env.tell(&bob, &upgrade_req("match-bound", upgraded_decl.encode())));
        assert_eq!(r_match, required(&upgrade_key));
        assert_eq!(
            r_match.why,
            format!("An Owner opening is required for {upgrade_key}.")
        );
        assert_eq!(
            opening_key(&r_match, &ACCEPT_UPGRADE),
            Some(upgrade_key.clone())
        );
        assert_eq!(
            (rec_match.verb, rec_match.word, rec_match.end),
            (ACCEPT_UPGRADE, Some(OPENING_REQUIRED), ReceiptEnd::Refused)
        );
        pre_wait::assert_zero_wait_delta(
            &before_match,
            &pre_wait::wait_counts(&env),
            "matching bound reaches denial",
        );
        assert_eq!(
            closed_write(
                &core_gate::tables::core_decl()
                    .expect("core decl")
                    .verbs
                    .into_iter()
                    .find(|v| v.name == ACCEPT_UPGRADE)
                    .expect("accept_upgrade decl"),
                OwnerAccess::Closed,
                &r_real_upg,
            ),
            None,
            "_reaching and bind_reaches_error must never leak a standalone denial slot"
        );

        // 5c. Unsignalled body (mode 0) -> propagates UPGRADE_WAITS unchanged.
        REACHES_BODY_MODE.store(0, Ordering::SeqCst);
        let (r_unsig, _) =
            refused(env.tell(&bob, &upgrade_req("mode-unsig", upgraded_decl.encode())));
        assert_eq!(r_unsig.word, UPGRADE_WAITS);
        assert_eq!(r_unsig.why, r_real_upg.why);
        assert_eq!(opening_key(&r_unsig, &ACCEPT_UPGRADE), None);

        // 5d. Non-matching `why` from body (mode 2) -> propagates UPGRADE_WAITS unchanged.
        REACHES_BODY_MODE.store(2, Ordering::SeqCst);
        let (r_diff_why, _) =
            refused(env.tell(&bob, &upgrade_req("mode-diff-why", upgraded_decl.encode())));
        assert_eq!(r_diff_why.word, UPGRADE_WAITS);
        assert_eq!(r_diff_why.why, r_real_upg.why);
        assert_eq!(opening_key(&r_diff_why, &ACCEPT_UPGRADE), None);

        // 5e. Non-matching `word` from body (mode 3) -> propagates UPGRADE_WAITS unchanged.
        REACHES_BODY_MODE.store(3, Ordering::SeqCst);
        let (r_diff_word, _) =
            refused(env.tell(&bob, &upgrade_req("mode-diff-word", upgraded_decl.encode())));
        assert_eq!(r_diff_word.word, UPGRADE_WAITS);
        assert_eq!(r_diff_word.why, r_real_upg.why);
        assert_eq!(opening_key(&r_diff_word, &ACCEPT_UPGRADE), None);

        // 5f. Body returning Ok despite reaches error (mode 4) -> propagates UPGRADE_WAITS unchanged.
        REACHES_BODY_MODE.store(4, Ordering::SeqCst);
        let (r_body_ok, _) =
            refused(env.tell(&bob, &upgrade_req("mode-body-ok", upgraded_decl.encode())));
        assert_eq!(r_body_ok.word, UPGRADE_WAITS);
        assert_eq!(r_body_ok.why, r_real_upg.why);
        assert_eq!(opening_key(&r_body_ok, &ACCEPT_UPGRADE), None);

        // 5g. Independent validation error in reaches (malformed declaration) under mode 1 ->
        //     never converted to gate.opening_required.
        REACHES_BODY_MODE.store(1, Ordering::SeqCst);
        let (r_bad_decl, _) =
            refused(env.tell(&bob, &upgrade_req("bad-decl", vec![0xff, 0xff, 0xff])));
        assert_ne!(r_bad_decl.word, OPENING_REQUIRED);
        assert_eq!(opening_key(&r_bad_decl, &ACCEPT_UPGRADE), None);

        // 5h. Successful `reaches` call is NEVER converted into a denial and keeps extra guarded
        //     effects: an Agent calling `scope.add_to_room` with `History::Full` returns
        //     `Ok({WORLD_WIDENING})` from `reaches`; under NeverAsk for REVERSIBLE_WORK, the
        //     extra guarded effect is preserved and causes Held (never converted to a denial)!
        let scout = invite_agent(&mut env, "ScoutPackPreWait");
        pre_wait::give_id(
            &mut env,
            Holder::person(scout.id),
            &[powers::WORK, powers::READ],
        );
        pre_wait::set_mode_for(&mut env, Whom::Person(scout.id), Mode::NeverAsk);
        let room_add = RoomAdd {
            room: Id::of(TEST_P, &[b"reaches-ok-room"]),
            who: env.owner.0,
            history: History::Full,
            role: None,
        };
        let room_req = CallReq {
            call: CallId::of(&[b"reaches-ok-add-to-room"]),
            verb: ADD_TO_ROOM,
            input: ActInput {
                args: postcard::to_allocvec(&room_add).expect("encodes"),
                place: Some(place),
                ..ActInput::default()
            }
            .encode(),
            presented: Presented::OneMachine,
            for_whom: None,
            place,
        };
        let room_ans = env.tell(&scout, &room_req);
        assert!(
            matches!(room_ans, CallAnswer::Held { .. }),
            "successful reaches with extra guarded effects must NOT be converted into a denial and must preserve the guarded wait: {room_ans:?}"
        );
        deny_all_asks(&mut env, place);

        // 5i. Open caller (`Direct` Owner) on `pack.accept_upgrade` succeeds when `reaches` returns Ok
        //     (never converted into `gate.opening_required`).
        REACHES_BODY_MODE.store(1, Ordering::SeqCst);
        let (owner_upg_out, owner_upg_rec) =
            env.owner_done(ACCEPT_UPGRADE, upgraded_decl.encode(), vault_place());
        assert_eq!(owner_upg_out, b"upgrade-open".to_vec());
        assert_eq!(owner_upg_rec.end, ReceiptEnd::Applied);
    }
}

#[test]
fn opening_before_the_wait_packs() {
    pre_wait_packs::run_test();
}
