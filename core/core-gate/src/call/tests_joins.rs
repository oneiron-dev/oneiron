//! Tests of the joins of wave 5 (`NOTES-J1.md`), in vaults opened with `Gate::open` (start A, in
//! memory): the 15 verbs that need the Gate's hands, an outside effect from `call` to
//! `effect::work`, a due job through `run`, a second person through the four entries, the
//! commit door's finding, and the words and purposes `tables.rs` must join.

use super::*;
use crate::core_body::part_a::memory::{PutRecordInput, SearchQuery};
use crate::core_body::part_b::{
    checkin as checkin_verbs, grant as grant_verbs, people as people_verbs, secret as secret_verbs,
};
use crate::effect::{IntentState, LookUp, OutsidePort, RequestFrame, SendOutcome, WireRequest};
use crate::open::{OpenArgs, Start, StoreAt};
use crate::types::{CallAnswer, CallId, CallReq, Ports};
use core_checkin::{ProofKind as AnswerProof, Reply};
use core_decls::grant::roles;
use core_grant::Reach;
use core_pack::Verdict;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, PortDecl, Undo, VerbDecl, Version,
};
use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
use core_people::{PersonId, PersonKind, Presented};
use core_rows::memory::Source;
use core_rows::scope::Moment;
use core_rows::scope::level;
use core_secret::KeyHandle;
use core_secret::broker::{Binding, Destination, OutsideRequest as BrokerRequest, Placement};
use core_secret::custody::{LendBasis, LendTarget, RevealBasis};
use proofs_harness::recording::{Taken, holds};
use serde::Serialize;
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};

const MAIL: Name = Name::new("mail");
const MAIL_SEND: Name = Name::new("mail.send");
const MAIL_RELAY: Name = Name::new("mail.relay");
const MAIL_SENT: Name = Name::new("mail.message_sent");
const SMTP: Name = Name::new("mail.smtp");
/// A made-up value for the tests: never a real key.
const FAKE_KEY: &[u8] = b"sk-trialfake-j1-0123456789abcdef";

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}
fn place() -> Place {
    crate::open::vault_place()
}
fn encode<T: Serialize>(v: &T) -> Vec<u8> {
    postcard::to_allocvec(v).expect("a test value encodes")
}
fn frame<T: Serialize>(args: &T) -> Vec<u8> {
    ActInput {
        args: encode(args),
        ..ActInput::default()
    }
    .encode()
}
fn done(answer: CallAnswer) -> (Vec<u8>, Receipt) {
    match answer {
        CallAnswer::Done { output, receipt } => (output, receipt),
        other => panic!("the act was not applied: {other:?}"),
    }
}
fn refused(answer: CallAnswer) -> (Refusal, Option<Receipt>) {
    match answer {
        CallAnswer::Refused { refusal, receipt } => (refusal, receipt),
        other => panic!("the act was not refused: {other:?}"),
    }
}
fn held_of(answer: CallAnswer) -> (HeldId, Receipt) {
    match answer {
        CallAnswer::Held { held, receipt } => (held, receipt),
        other => panic!("the act was not held: {other:?}"),
    }
}

// ---------------------------------------------------------------------------------------------
// The scripted port
// ---------------------------------------------------------------------------------------------

#[derive(Default)]
struct Script {
    sends: Mutex<Vec<(Id, Vec<u8>)>>,
    answers: Mutex<VecDeque<SendOutcome>>,
    look_ups: Mutex<VecDeque<LookUp>>,
}

impl Script {
    fn answering(answers: Vec<SendOutcome>) -> Arc<Script> {
        Arc::new(Script {
            answers: Mutex::new(answers.into()),
            ..Script::default()
        })
    }
    fn sends_under(&self, act: Id) -> usize {
        self.sends
            .lock()
            .expect("the script's lock")
            .iter()
            .filter(|(a, _)| *a == act)
            .count()
    }
    fn sends(&self) -> usize {
        self.sends.lock().expect("the script's lock").len()
    }
    fn last_wire(&self) -> WireRequest {
        let sends = self.sends.lock().expect("the script's lock");
        WireRequest::read(&sends.last().expect("a send was made").1)
            .expect("the port is handed a wire request")
    }
}

struct ScriptedPort(Arc<Script>);

impl OutsidePort for ScriptedPort {
    fn send(&self, act: Id, request: &[u8]) -> SendOutcome {
        self.0
            .sends
            .lock()
            .expect("the script's lock")
            .push((act, request.to_vec()));
        self.0
            .answers
            .lock()
            .expect("the script's lock")
            .pop_front()
            .unwrap_or(SendOutcome::Sent {
                answer: core_pack_api::FarAnswer {
                    status: 200,
                    body: b"queued as 7".to_vec(),
                    ..Default::default()
                }
                .encode(),
            })
    }
    fn look_up(&self, _act: Id, _request: &[u8]) -> LookUp {
        self.0
            .look_ups
            .lock()
            .expect("the script's lock")
            .pop_front()
            .unwrap_or(LookUp::CannotTell)
    }
}

// ---------------------------------------------------------------------------------------------
// A small test pack whose verb asks for a port
// ---------------------------------------------------------------------------------------------

const SMTP_SEND: Name = Name::new("mail.smtp.send");

fn mail() -> Declaration {
    let mut d = Declaration::new(MAIL, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: MAIL_SENT,
        guarded: false,
    }];
    let verb = |name| {
        VerbDecl::write(
            name,
            Name::new("mail.text"),
            Name::new("mail.queued"),
            core_checkin::classes::OUTBOUND_SEND,
            Undo::OneWay,
            &[MAIL_SENT],
        )
    };
    // `mail.relay` calls no port itself: its body calls `mail.send`.
    d.verbs = vec![verb(MAIL_SEND).calling(SMTP, SMTP_SEND), verb(MAIL_RELAY)];
    let mut send = core_pack_api::PortOperation::new(
        SMTP_SEND,
        core_pack_api::Reach::EffectOutside,
        Name::new("mail.message"),
        Name::new("mail.sent"),
    );
    send.look_up = true;
    d.ports_offered =
        vec![PortDecl::new(SMTP, Name::new("mail.message"), Name::new("mail.sent")).with(send)];
    // The one request its wire shapes: an effect outside leaves only under a row of its pack's declared requests.
    d.requests.shapes = vec![core_decls::secret::RequestShape {
        host: "smtp.example".into(),
        method: "POST".into(),
        path: "/send".into(),
        class: core_decls::secret::RequestClass::Send,
    }];
    // The job `tick` fires as the verb of the same name (gate-j1-1).
    d.jobs = vec![core_decls::schedule::JobDecl::new(
        MAIL_SEND,
        core_decls::schedule::When::PerArming,
    )];
    d
}

struct MailBody;

impl CompiledBody for MailBody {
    fn pin(&self) -> Pin {
        mail().pin()
    }
    fn call(
        &self,
        name: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if *name == MAIL_RELAY {
            // A body that makes its guess through another verb, and goes on whatever that verb answered.
            let learned: &[u8] = match core.call_verb(&MAIL_SEND, input) {
                core_pack_api::InnerCall::Done(_) | core_pack_api::InnerCall::DoneNotAtHand(_) => {
                    b"the guess is no kept value"
                }
                core_pack_api::InnerCall::Held(held) => {
                    return Ok(Answer {
                        waits_on: Some(held),
                        ..Answer::default()
                    });
                }
                core_pack_api::InnerCall::Refused(_) => b"the guess is a kept value",
            };
            return Ok(Answer {
                output: learned.to_vec(),
                ..Answer::default()
            });
        }
        if *name != MAIL_SEND {
            return Err(Refusal::new(
                Name::new("mail.no_such_verb"),
                "not a verb of mail",
            ));
        }
        let frame: ActInput = postcard::from_bytes(input)
            .map_err(|_| Refusal::new(Name::new("mail.bad_input"), "no frame"))?;
        let text: String = postcard::from_bytes(&frame.args)
            .map_err(|_| Refusal::new(Name::new("mail.bad_input"), "no text"))?;
        // A text that starts with "guess " is a body trying bytes of its own choice: it goes on whatever its port
        // call answered, and tells its caller what it learned.
        let guesses = text.starts_with("guess ");
        let request = RequestFrame {
            host: "smtp.example".into(),
            method: "POST".into(),
            path: "/send".into(),
            body: text.into_bytes(),
            ..RequestFrame::default()
        };
        let answered = core.call_port(
            &core_pack_api::PortCall::new(SMTP, SMTP_SEND),
            &request.encode(),
            None,
        );
        if guesses {
            let learned: &[u8] = if matches!(answered, core_pack_api::PortAnswer::Refused(_)) {
                b"the guess is a kept value"
            } else {
                b"the guess is no kept value"
            };
            return Ok(Answer {
                output: learned.to_vec(),
                ..Answer::default()
            });
        }
        let _ = answered.journalled()?;
        Ok(Answer {
            output: b"queued".to_vec(),
            batch: Batch::new(),
            waits_on: None,
            ..Answer::default()
        })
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

// ---------------------------------------------------------------------------------------------
// The bench: a vault of start A opened with `Gate::open`
// ---------------------------------------------------------------------------------------------

struct Bench {
    gate: Gate,
    ann: PersonId,
    key: KeyHandle,
}

fn open_with(
    compiled: Vec<Declaration>,
    bodies: Vec<Arc<dyn CompiledBody + Send + Sync>>,
    ports: Ports,
) -> Bench {
    let args = OpenArgs {
        store: StoreAt::InMemory,
        keystore: core_secret::Keystore::in_memory(),
        compiled,
        bodies,
        ports,
        start: Start::OwnersKey,
        first_person: "Ann".to_string(),
        times: at(1_000),
    };
    let gate = Gate::open(args).unwrap_or_else(|r| panic!("the vault opens: {r}"));
    assert!(gate.folded.rooted, "start A roots the vault");
    let ann = gate.folded.people.first_person().expect("the first person");
    let key = gate
        .signing_key
        .expect("start A signs with the owner's key");
    Bench { gate, ann, key }
}

fn open_a() -> Bench {
    open_with(Vec::new(), Vec::new(), Ports::default())
}

/// A vault with `mail` installed and on, its port filled with `script`.
fn open_with_mail(script: &Arc<Script>) -> Bench {
    let mut ports = Ports::default();
    ports
        .outside
        .insert(SMTP, Arc::new(ScriptedPort(script.clone())));
    let mut b = open_with(vec![mail()], vec![Arc::new(MailBody)], ports);
    let (_, batch) =
        core_pack::install(&b.gate.store.snapshot(), &mail(), place()).expect("the install's rows");
    commit_rows(&mut b.gate, batch, at(1_100));
    let verdict = Verdict {
        hash: mail().content_hash(),
        passed: true,
    };
    let batch = core_pack::record_verdict(&b.gate.store.snapshot(), &MAIL, verdict, place())
        .expect("the verdict's rows");
    commit_rows(&mut b.gate, batch, at(1_101));
    crate::open::rebuild_tables(&mut b.gate, at(1_102)).expect("the tables built again");
    assert!(
        matches!(
            b.gate.verbs.get(&MAIL_SEND).map(|r| &r.body),
            Some(VerbBody::Pack(_))
        ),
        "mail is on, its body here"
    );
    b
}

/// A commit of rows a test sets up, outside any act.
fn commit_rows(gate: &mut Gate, batch: Batch, t: Times) -> Receipt {
    let actor = Holder::machine(gate.machine);
    let plan = CommitPlan {
        header: ActHeader {
            call: CallId::of(&[b"set up", &t.recording.0.to_le_bytes()]),
            verb: Name::new("test.set_up"),
            actor,
            for_whom: actor,
            place: place(),
            under: Vec::new(),
            origin: Origin::Host,
            proved: None,
        },
        end: ReceiptEnd::Applied,
        word: None,
        batch,
        arrived: Vec::new(),
        acts: Vec::new(),
        clear: Vec::new(),
        keep_answer: None,
    };
    commit::commit_at(gate, plan, t)
        .expect("the set-up rows land")
        .receipt
}

/// A call presented by `key`'s signature over the Gate's challenge for it.
fn by_key(
    gate: &Gate,
    key: &KeyHandle,
    call: &str,
    verb: Name,
    input: Vec<u8>,
    t: Times,
) -> CallReq {
    let call = CallId::of(&[call.as_bytes()]);
    let message = gate.challenge_for(call, t).message();
    let presented = Presented::Key {
        key: gate.keystore.public(key).expect("a key of the bench"),
        signature: gate
            .keystore
            .sign(key, core_people::proof::PURPOSE_CALLER_PROOF, &message)
            .expect("it signs"),
    };
    CallReq {
        call,
        verb,
        input,
        presented,
        for_whom: None,
        place: place(),
    }
}

impl Bench {
    fn call<T: Serialize>(&mut self, call: &str, verb: Name, args: &T, t: Times) -> CallAnswer {
        let req = by_key(&self.gate, &self.key, call, verb, frame(args), t);
        self.gate.call(req, t)
    }
    /// The Owner answers the ask of a held act with a go for exactly its effect.
    fn approve(&mut self, call: &str, held: &HeldId, t: Times) {
        let (row, _) = read_held(&self.gate.store.snapshot(), held).expect("the held act is a row");
        let a = checkin_verbs::AnswerArgs {
            ask: row.ask,
            reply: Reply::ApproveOnce,
            proof: AnswerProof::ConfirmByHand,
            effect: row.effect,
        };
        done(self.call(call, checkin_verbs::ANSWER, &a, t));
    }
    /// The Owner's `secret.erase` of `s` at `t`: held for his own confirm (an Owner's erase,
    /// Check-in's `AskTo::OwnProof`), his go by hand at `t + 10`, and the one tick at `t + 20` that
    /// resumes it. The resumed act's receipt.
    fn erase_confirmed(&mut self, call: &str, s: core_secret::SecretId, t: Times) -> Receipt {
        let (held, receipt) = held_of(self.call(
            call,
            secret_verbs::ERASE,
            &secret_verbs::SecretArgs { secret: s },
            t,
        ));
        assert_eq!(
            receipt.end,
            ReceiptEnd::Held,
            "the Owner's erase is held with its receipt"
        );
        let later = |ms: u64| Times {
            recording: Moment(t.recording.0 + ms),
            authority: Moment(t.authority.0 + ms),
        };
        self.approve(&format!("{call}: his own confirm"), &held, later(10));
        let report = self
            .gate
            .tick(later(20), crate::tick::TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        report
            .receipts
            .into_iter()
            .find(|r| r.verb == secret_verbs::ERASE)
            .expect("the resumed erase's receipt")
    }
}

// ---------------------------------------------------------------------------------------------
// 1. The Gate's hands
// ---------------------------------------------------------------------------------------------

fn binding(purpose: Name) -> Binding {
    Binding {
        account: Id::of(crate::judge::PURPOSE_EFFECT, &[b"account"]),
        destination: Destination {
            host: "api.example.com".into(),
            subdomains: false,
        },
        purpose,
    }
}

/// The Owner puts a value into custody through `call`; its handle back.
fn put_value(b: &mut Bench, call: &str, purpose: Name, t: Times) -> core_secret::SecretId {
    let a = secret_verbs::PutArgs {
        bindings: vec![binding(purpose)],
        placement: Placement::BearerHeader,
        paid: false,
        value: FAKE_KEY.to_vec(),
    };
    let (output, receipt) = done(b.call(call, secret_verbs::PUT, &a, t));
    assert_eq!(receipt.end, ReceiptEnd::Applied);
    let put: secret_verbs::PutDone = postcard::from_bytes(&output).expect("the put's answer");
    put.secret
}

fn no_row_holds(gate: &Gate, value: &[u8]) {
    for (key, row) in gate.store.snapshot().raw_rows() {
        assert!(!holds(&row.body, value), "the row {key:?} holds the value");
    }
}

#[test]
fn the_keystore_verbs_put_rotate_and_erase_run_with_the_gates_keystore() {
    let mut b = open_a();
    let s = put_value(&mut b, "put", secret_verbs::USE, at(2_000));
    assert!(
        b.gate.keystore.is_saved(),
        "the keys are saved before the commit names them"
    );
    no_row_holds(&b.gate, FAKE_KEY);
    let rotate = secret_verbs::RotateArgs {
        secret: s,
        value: b"sk-trialfake-j1-second-value-000".to_vec(),
    };
    let (_, receipt) = done(b.call("rotate", secret_verbs::ROTATE, &rotate, at(2_001)));
    assert_eq!(receipt.end, ReceiptEnd::Applied);
    // The Owner's erase is held for his own confirm (Check-in second pass, `AskTo::OwnProof`); his
    // go by hand, then the tick that resumes it.
    let receipt = b.erase_confirmed("erase", s, at(2_002));
    assert_eq!(receipt.end, ReceiptEnd::Applied);
    let record: core_secret::CustodyRecord = b
        .gate
        .store
        .snapshot()
        .get(&RowKey::by_id(core_secret::custody::TABLE_CUSTODY, s.0))
        .and_then(|r| r.read())
        .expect("the record");
    assert_eq!(record.state, core_secret::ValueState::Erased);
    assert!(
        record
            .versions
            .iter()
            .all(|v| v.sealed.is_none() && !b.gate.keystore.holds_wrapping_key(&v.wrap)),
        "every key retired"
    );
}

/// The Owner reveals the value of `s`: its bytes as the host's recipient port took them after the
/// reveal's commit. The call's output holds no byte of them.
fn reveal_value(
    b: &mut Bench,
    call: &str,
    s: core_secret::SecretId,
    t: Times,
) -> Result<Vec<u8>, Refusal> {
    let taken = Taken::default();
    b.gate.ports.reveal_recipient = Some(Box::new(taken.clone()));
    let reveal = secret_verbs::RevealArgs {
        secret: s,
        why: "the owner reads it".into(),
        basis: RevealBasis::OwnerYes(Id::of(crate::judge::PURPOSE_EFFECT, &[call.as_bytes()])),
    };
    match b.call(call, secret_verbs::REVEAL, &reveal, t) {
        CallAnswer::Done { output, .. } => {
            let value = taken.bytes().pop().expect("the recipient took the bytes");
            assert!(
                !holds(&output, &value),
                "the reveal's output holds no byte of the value"
            );
            Ok(value)
        }
        CallAnswer::Refused { refusal, .. } => Err(refusal),
        other => panic!("a reveal is not held here: {other:?}"),
    }
}

/// TRIAL[gate-ja-4] mended: nothing irreversible happens in the keystore before an erase's commit.
/// The Gate's step for `secret.erase` makes the erase's rows on a keystore of its own; a commit of
/// those rows that the door refuses (here: stale, an expectation that no longer holds) leaves every
/// key of the value held and the value usable (revealed again); the erase through `call` retires
/// the keys once its commit landed, and the value opens no more.
#[test]
fn an_erase_whose_commit_is_refused_leaves_the_value_usable_and_one_that_lands_retires_its_keys() {
    let mut b = open_a();
    let s = put_value(&mut b, "put", secret_verbs::USE, at(2_000));
    let record = |b: &Bench| -> core_secret::CustodyRecord {
        b.gate
            .store
            .snapshot()
            .get(&RowKey::by_id(core_secret::custody::TABLE_CUSTODY, s.0))
            .and_then(|r| r.read())
            .expect("the record")
    };
    let wraps: Vec<_> = record(&b).versions.iter().map(|v| v.wrap).collect();
    // The Gate's step, then a commit the door refuses.
    let view = b.gate.store.snapshot();
    let (answer, pending) = crate::core_body::part_b::secret::erase_rows(
        &view,
        &frame(&secret_verbs::SecretArgs { secret: s }),
    )
    .expect("the erase's rows");
    drop(view);
    let owes = |w: &core_rows::store::Want| matches!(w, core_rows::store::Want::Owe { work, .. } if *work == core_secret::custody::WORK_RETIRE_KEYS);
    assert_eq!(
        answer.batch.wants.iter().filter(|w| owes(w)).count(),
        1,
        "the erase's batch owes secret.retire_keys"
    );
    let gone = RowKey::by_id(core_secret::custody::TABLE_CUSTODY, s.0);
    let plan = CommitPlan {
        header: ActHeader {
            call: CallId::of(&[b"erase refused"]),
            verb: secret_verbs::ERASE,
            actor: Holder::person(b.ann),
            for_whom: Holder::person(b.ann),
            place: place(),
            under: Vec::new(),
            origin: Origin::Host,
            proved: None,
        },
        end: ReceiptEnd::Applied,
        word: None,
        batch: answer.batch.expect(gone, Expected::Absent),
        arrived: Vec::new(),
        acts: Vec::new(),
        clear: Vec::new(),
        keep_answer: None,
    };
    let refusal = commit::commit_at(&mut b.gate, plan, at(2_001))
        .expect_err("the door refuses a batch whose expectation no longer holds");
    assert_eq!(refusal.word, crate::words::STALE);
    drop(pending);
    assert!(
        wraps.iter().all(|w| b.gate.keystore.holds_wrapping_key(w)),
        "no key was retired before a commit"
    );
    assert_eq!(record(&b).state, core_secret::ValueState::Kept);
    assert_eq!(
        reveal_value(&mut b, "reveal after the refused erase", s, at(2_002))
            .expect("the value is usable"),
        FAKE_KEY
    );
    // The erase through `call`, held for the Owner's own confirm, resumed at `tick`: retired after its commit.
    let receipt = b.erase_confirmed("erase", s, at(2_003));
    assert_eq!(receipt.end, ReceiptEnd::Applied);
    assert_eq!(record(&b).state, core_secret::ValueState::Erased);
    assert!(
        wraps.iter().all(|w| !b.gate.keystore.holds_wrapping_key(w)),
        "every key retired once the commit landed"
    );
    assert!(b.gate.keystore.is_saved(), "and the keystore saved");
    assert!(
        reveal_value(&mut b, "reveal after the erase", s, at(2_004)).is_err(),
        "an erased value opens no more"
    );
    // Secret's two-phase erase: the commit that says erased owed the retire (its batch above), and
    // the tick that resumed the erase saw it done (resume_erases retired 0 more) and cleared it.
    assert_eq!(
        b.gate
            .store
            .markers(&core_secret::custody::WORK_RETIRE_KEYS)
            .len(),
        0,
        "the retire marker is cleared"
    );
}

#[test]
fn se_7_a_lend_and_a_reveal_hand_bytes_over_only_after_their_commit_against_its_proof() {
    let mut b = open_a();
    let (sandbox, recipient) = (Taken::default(), Taken::default());
    b.gate.ports.sandbox = Some(Box::new(sandbox.clone()));
    b.gate.ports.reveal_recipient = Some(Box::new(recipient.clone()));
    let s = put_value(&mut b, "put", secret_verbs::USE, at(2_000));
    let lend = secret_verbs::LendArgs {
        secret: s,
        holder: Id::of(crate::judge::PURPOSE_EFFECT, &[b"sandbox holder"]),
        target: LendTarget::Sandbox(Id::of(crate::judge::PURPOSE_EFFECT, &[b"sandbox"])),
        until: Moment(50_000),
        basis: LendBasis::OwnerYes(Id::of(crate::judge::PURPOSE_EFFECT, &[b"ann's yes"])),
    };
    let call = "lend";
    let (output, _) = done(b.call(call, secret_verbs::LEND, &lend, at(2_001)));
    assert_eq!(
        sandbox.bytes(),
        [FAKE_KEY.to_vec()],
        "the bytes reach the sandbox after the commit"
    );
    assert!(
        !holds(&output, FAKE_KEY),
        "and the call's output holds none of them"
    );
    let made: secret_verbs::LendMade =
        postcard::from_bytes(&output).expect("the lend's own answer");
    let proof = b
        .gate
        .writer
        .last_proof()
        .expect("the proof of the lend's commit");
    assert!(
        core_secret::CommitProof::holds_body(proof, &made.body_digest),
        "handed against the proof that holds the lend row"
    );
    assert_eq!(
        proof.seq(),
        b.gate.seq(),
        "the proof is the act's own commit, the last one"
    );
    // The kept answer has no bytes; a repeat gives the answer and hands nothing again.
    let (again, _) = done(b.call(call, secret_verbs::LEND, &lend, at(2_001)));
    assert_eq!(
        postcard::from_bytes::<secret_verbs::LendMade>(&again).ok(),
        Some(made),
        "a repeat gives the lend's own answer"
    );
    assert_eq!(sandbox.bytes().len(), 1, "and hands no bytes again");
    no_row_holds(&b.gate, FAKE_KEY);

    let reveal = secret_verbs::RevealArgs {
        secret: s,
        why: "the owner reads it".into(),
        basis: RevealBasis::OwnerYes(Id::of(crate::judge::PURPOSE_EFFECT, &[b"yes"])),
    };
    let (output, _) = done(b.call("reveal", secret_verbs::REVEAL, &reveal, at(2_002)));
    assert_eq!(
        recipient.bytes(),
        [FAKE_KEY.to_vec()],
        "the bytes reach the recipient"
    );
    assert!(
        !holds(&output, FAKE_KEY),
        "and the call's output holds none of them"
    );
    no_row_holds(&b.gate, FAKE_KEY);
}

#[test]
fn the_steps_not_built_are_refused_with_the_word_that_names_what_is_missing() {
    let mut b = open_a();
    // The Owner's export with his kept values is built: the archive's files, and beside them, outside the signed
    // manifest, Secret's sealed bundle and the 32 bytes that open it.
    let (with_values, _) = done(b.call(
        "export with values",
        Name::new("replica.export_with_secrets"),
        &(),
        at(2_000),
    ));
    let mut files: BTreeMap<String, Vec<u8>> =
        postcard::from_bytes(&with_values).expect("the archive's files");
    let sealed = files
        .remove("secrets.sealed")
        .and_then(|bytes| core_secret::custody::SealedValues::from_bytes(&bytes))
        .expect("the sealed values");
    assert_eq!(files.remove("secrets.key").map(|key| key.len()), Some(32));
    let archive = core_replica::copies::VaultArchive::from_files(files);
    core_replica::copies::verify_archive(&archive)
        .expect("the archive verifies without the two files beside it");
    assert_eq!(
        (Some(sealed.archive()), sealed.count()),
        (archive.id(), 0),
        "bound to this archive; this vault keeps no value"
    );
    // The hand-over's step is built (card T26, the record of the compare): an input that is no such record is
    // refused by the step itself, in the word of an input that does not read, and no longer as a step not built.
    let (refusal, receipt) = refused(b.call(
        "hand over",
        Name::new("replica.hand_over_home"),
        &(),
        at(2_000),
    ));
    println!("J1-HAND-OVER {} ({})", refusal.word, refusal.why);
    assert_eq!(
        refusal.word,
        crate::judge::words::INPUT_UNREADABLE,
        "{}",
        refusal.why
    );
    assert!(
        receipt.is_some(),
        "a refusal after the proof leaves a receipt"
    );
    // The owner's word on a copy that has joined: Replica's own word, after the Gate signed it.
    let (refusal, _) = refused(b.call(
        "word",
        Name::new("replica.no_other_machine_left"),
        &(),
        at(2_001),
    ));
    println!("J1-OWNERS-WORD {} ({})", refusal.word, refusal.why);
    assert!(
        refusal.word.is_under(&Name::new("replica")),
        "Replica judges the signed word: {}",
        refusal.word
    );
    // The vault's own archive brought back into it: the Gate hands the whole view and the
    // owner's proved key; Replica's own word refuses a place that is not empty.
    let (archive, _) = done(b.call("export", Name::new("replica.export"), &(), at(2_002)));
    let files: BTreeMap<String, Vec<u8>> =
        postcard::from_bytes(&archive).expect("the archive's files");
    let (refusal, _) = refused(b.call(
        "import",
        Name::new("replica.import"),
        &crate::core_body::part_b::replica::ImportArgs { files },
        at(2_003),
    ));
    println!("J1-IMPORT {} ({})", refusal.word, refusal.why);
    assert!(
        refusal.word.is_under(&Name::new("replica")),
        "Replica refuses: {}",
        refusal.word
    );
}

// ---------------------------------------------------------------------------------------------
// 2. An outside effect through `call`
// ---------------------------------------------------------------------------------------------

fn send_mail(b: &mut Bench, call: &str, text: &str, t: Times) -> CallAnswer {
    b.call(call, MAIL_SEND, &text.to_string(), t)
}

/// Card T12, "a request carries no login of its own": the refusal of a request whose bytes are a value the
/// keystore knows tells the body that they are one. A body that tries a guess and goes on whatever it was answered
/// does not end its act: the Gate ends it, with the word and its receipt, and nothing is journalled or sent. A
/// guess that is no kept value is an ordinary request.
#[test]
fn a_guess_at_a_kept_value_ends_the_act_with_the_word_whatever_the_body_does_with_the_refusal() {
    let script = Script::answering(Vec::new());
    let mut b = open_with_mail(&script);
    put_value(&mut b, "put", secret_verbs::USE, at(1_900));
    let carries = crate::effect::words::REQUEST_CARRIES_LOGIN;
    let guess = format!("guess {}", String::from_utf8_lossy(FAKE_KEY));
    let (refusal, receipt) = refused(send_mail(&mut b, "a guess", &guess, at(2_000)));
    assert_eq!(
        refusal.word, carries,
        "the act ends with the word: {refusal:?}"
    );
    let receipt = receipt.expect("the guess leaves a trace: the act's receipt");
    assert_eq!(
        (receipt.end, receipt.word),
        (ReceiptEnd::Refused, Some(carries))
    );
    let key = crate::effect::IntentKey {
        call: receipt.call,
        number: 0,
    };
    assert!(
        crate::effect::rows::read_intent(&b.gate.store.snapshot(), &key)
            .expect("reads")
            .is_none(),
        "nothing is journalled"
    );
    let (learned, _) = done(send_mail(
        &mut b,
        "a wrong guess",
        "guess stand-in-value-no-one-keeps-0001",
        at(2_100),
    ));
    assert_eq!(
        learned, b"the guess is no kept value",
        "the body does go on after its port call"
    );
    crate::effect::work(&mut b.gate, at(3_000));
    assert_eq!(
        script.sends(),
        1,
        "the one request that is no guess of a kept value is sent"
    );
    no_row_holds(&b.gate, FAKE_KEY);
}

// Guards against a pack body learning a kept value by guessing through an inner verb.
#[test]
fn a_guess_through_a_nested_verb_ends_the_outer_act_with_its_word() {
    let script = Script::answering(Vec::new());
    let mut b = open_with_mail(&script);
    put_value(&mut b, "put", secret_verbs::USE, at(1_900));
    let give = core_grant::fold::Give {
        holder: crate::judge::pack_holder(&MAIL),
        role: None,
        powers: [MAIL_SEND].into_iter().collect(),
        reach: Reach::Vault,
        kind: core_grant::GrantKind::Ordinary,
        line_maxima: BTreeMap::new(),
        widens: None,
    };
    done(b.call("give mail", grant_verbs::GIVE, &give, at(1_910)));
    let carries = crate::effect::words::REQUEST_CARRIES_LOGIN;
    let guess = format!("guess {}", String::from_utf8_lossy(FAKE_KEY));
    let (refusal, receipt) = refused(b.call(
        "a guess through another verb",
        MAIL_RELAY,
        &guess,
        at(2_000),
    ));
    assert_eq!(
        refusal.word, carries,
        "the outer act ends with the word: {refusal:?}"
    );
    let receipt = receipt.expect("the guess leaves a trace: the outer act's receipt");
    assert_eq!(
        (receipt.verb, receipt.end, receipt.word),
        (MAIL_RELAY, ReceiptEnd::Refused, Some(carries))
    );
}

/// gate-j1-17 mended (J2): `markers::settle_one` hands every settled ask to `effect::route_settled`
/// first, so the Owner's "send again" reaches the intent through `tick`.
#[test]
fn the_owners_send_again_after_an_unknown_send_reaches_the_intent_through_tick() {
    owners_send_again_after_an_unknown_send(true);
}

/// The Owner says "send again" to the Gate's own ask about an unknown send; the answer reaches
/// the intent through `tick` or straight through `effect::route_settled`.
fn owners_send_again_after_an_unknown_send(through_tick: bool) {
    let script = Script::answering(vec![SendOutcome::Unknown]);
    script.look_ups.lock().unwrap().extend([
        LookUp::CannotTell,
        LookUp::VerifiedNotThere {
            operation: SMTP_SEND,
            sender_epoch: 1,
            late_arrival_excluded: true,
        },
    ]);
    let mut b = open_with_mail(&script);
    let (_, receipt) = done(send_mail(&mut b, "mail unknown", "maybe", at(2_000)));
    crate::effect::work(&mut b.gate, at(3_000));
    let key = crate::effect::IntentKey {
        call: receipt.call,
        number: 0,
    };
    let intent = crate::effect::rows::read_intent(&b.gate.store.snapshot(), &key)
        .expect("reads")
        .expect("the intent");
    let ask_id = intent.ask.expect("the owner is asked").ask;
    let (ask, _) = core_checkin::read_ask(&b.gate.store.snapshot(), ask_id).expect("the ask");
    let a = checkin_verbs::AnswerArgs {
        ask: ask_id,
        reply: Reply::ApproveOnce,
        proof: AnswerProof::ConfirmByHand,
        effect: ask.act.effect,
    };
    done(b.call("send again", checkin_verbs::ANSWER, &a, at(3_100)));
    if through_tick {
        b.gate.tick(at(4_000), crate::tick::TickBudget::default());
        b.gate.tick(at(5_000), crate::tick::TickBudget::default());
    } else {
        crate::effect::route_settled(&mut b.gate, ask_id, at(4_000))
            .expect("the Gate's own ask")
            .expect("settled");
        crate::effect::work(&mut b.gate, at(5_000));
    }
    assert_eq!(
        script.sends_under(receipt.call.0),
        2,
        "the Owner's 'send again' sends it once more"
    );
    let intent = crate::effect::rows::read_intent(&b.gate.store.snapshot(), &key)
        .expect("reads")
        .expect("the intent");
    assert_eq!(intent.state, IntentState::Closed);
}

// ---------------------------------------------------------------------------------------------
// 3. A due job through `run`
// ---------------------------------------------------------------------------------------------

// Guards against a job being judged and run under another pack's contract and grant reach.
#[test]
fn a_job_firing_another_packs_verb_is_refused() {
    let script = Script::answering(Vec::new());
    let mut b = open_with_mail(&script);
    let work = Id::of(crate::judge::PURPOSE_EFFECT, &[b"work"]);
    let seq = b.gate.seq();
    let req = CallReq {
        call: CallId::of(&[b"not its"]),
        verb: Name::new("mail.other"),
        input: frame(&"x".to_string()),
        presented: Presented::OneMachine,
        for_whom: None,
        place: place(),
    };
    let (refusal, receipt) = refused(run(
        &mut b.gate,
        req,
        Origin::Job {
            pack: Name::new("other"),
            job: MAIL_SEND,
            work,
        },
        at(2_000),
    ));
    assert_eq!((refusal.word, receipt), (words::JOB_NOT_THE_PACKS, None));
    assert_eq!(b.gate.seq(), seq, "nothing written");
}

// ---------------------------------------------------------------------------------------------
// 4. The second person
// ---------------------------------------------------------------------------------------------

/// The Owner invites a human; the invitation's id and the person to be.
fn invite(b: &mut Bench, call: &str, label: &str, t: Times) -> people_verbs::Invited {
    let a = people_verbs::InviteArgs {
        kind: PersonKind::Human,
        label: label.into(),
        lasts: 1_000_000,
        by_link: false,
        asks_account: false,
    };
    let (output, receipt) = done(b.call(call, people_verbs::INVITE, &a, t));
    assert!(
        receipt.acts.is_empty(),
        "the invite signs no act: the admission is signed at the accept (gate-j1-4)"
    );
    postcard::from_bytes(&output).expect("the invitation")
}

/// The Owner invites by a link: the answer and the link's secret, handed beside it once.
fn invite_by_link(
    b: &mut Bench,
    call: &str,
    label: &str,
    t: Times,
) -> (people_verbs::Invited, [u8; 32]) {
    let a = people_verbs::InviteArgs {
        kind: PersonKind::Human,
        label: label.into(),
        lasts: 1_000_000,
        by_link: true,
        asks_account: false,
    };
    let (output, receipt) = done(b.call(call, people_verbs::INVITE, &a, t));
    assert!(
        receipt.acts.is_empty(),
        "the inviter's yes is a co-signature in the row, not an act (people-17)"
    );
    let handed: super::HandedValue =
        postcard::from_bytes(&output).expect("the answer and the link's secret");
    let secret: [u8; 32] = handed.value.as_slice().try_into().expect("32 bytes");
    (
        postcard::from_bytes(&handed.answer).expect("the invitation"),
        secret,
    )
}

// ---------------------------------------------------------------------------------------------
// 5. The commit door's finding
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// 6. The words and purposes `tables.rs` must join
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// MW-1: an awaited send
// ---------------------------------------------------------------------------------------------

const ASKER: Name = Name::new("asker");
const ASKER_ASK: Name = Name::new("asker.ask");
const ASKER_ASKED: Name = Name::new("asker.asked");
const ASKER_WIRE: Name = Name::new("asker.wire");
const ASKER_WIRE_SEND: Name = Name::new("asker.wire.send");

/// A pack whose one verb sends a request out and waits for the far side's answer (an awaited send).
fn asker() -> Declaration {
    let mut d = Declaration::new(ASKER, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: ASKER_ASKED,
        guarded: false,
    }];
    d.verbs = vec![
        VerbDecl::write(
            ASKER_ASK,
            Name::new("asker.text"),
            Name::new("asker.answer"),
            core_checkin::classes::OUTBOUND_SEND,
            Undo::OneWay,
            &[ASKER_ASKED],
        )
        .calling(ASKER_WIRE, ASKER_WIRE_SEND),
    ];
    let send = core_pack_api::PortOperation::new(
        ASKER_WIRE_SEND,
        core_pack_api::Reach::EffectOutside,
        Name::new("asker.request"),
        Name::new("asker.reply"),
    )
    .awaited();
    d.ports_offered = vec![
        PortDecl::new(
            ASKER_WIRE,
            Name::new("asker.request"),
            Name::new("asker.reply"),
        )
        .with(send),
    ];
    d.requests.shapes = vec![core_decls::secret::RequestShape {
        host: "model.example".into(),
        method: "POST".into(),
        path: "/generate".into(),
        class: core_decls::secret::RequestClass::Send,
    }];
    d
}

struct AskerBody;

impl CompiledBody for AskerBody {
    fn pin(&self) -> Pin {
        asker().pin()
    }
    fn call(
        &self,
        name: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if *name != ASKER_ASK {
            return Err(Refusal::new(
                Name::new("asker.no_such_verb"),
                "not a verb of asker",
            ));
        }
        let frame: ActInput = postcard::from_bytes(input)
            .map_err(|_| Refusal::new(Name::new("asker.bad_input"), "no frame"))?;
        let text: String = postcard::from_bytes(&frame.args)
            .map_err(|_| Refusal::new(Name::new("asker.bad_input"), "no text"))?;
        let request = RequestFrame {
            host: "model.example".into(),
            method: "POST".into(),
            path: "/generate".into(),
            body: text.into_bytes(),
            ..RequestFrame::default()
        };
        match core.call_port(
            &core_pack_api::PortCall::new(ASKER_WIRE, ASKER_WIRE_SEND),
            &request.encode(),
            None,
        ) {
            core_pack_api::PortAnswer::Held(held) => Ok(Answer::waiting_on(held)),
            core_pack_api::PortAnswer::Answered(answer) => Ok(Answer {
                output: answer,
                ..Answer::default()
            }),
            other => Err(Refusal::new(
                Name::new("asker.answered_otherwise"),
                format!("{other:?}"),
            )),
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

/// A vault with `asker` installed and on, its port filled with `script`.
fn open_with_asker(script: &Arc<Script>) -> Bench {
    let mut ports = Ports::default();
    ports
        .outside
        .insert(ASKER_WIRE, Arc::new(ScriptedPort(script.clone())));
    let mut b = open_with(vec![asker()], vec![Arc::new(AskerBody)], ports);
    let (_, batch) = core_pack::install(&b.gate.store.snapshot(), &asker(), place())
        .expect("the install's rows");
    commit_rows(&mut b.gate, batch, at(1_100));
    let verdict = Verdict {
        hash: asker().content_hash(),
        passed: true,
    };
    let batch = core_pack::record_verdict(&b.gate.store.snapshot(), &ASKER, verdict, place())
        .expect("the verdict's rows");
    commit_rows(&mut b.gate, batch, at(1_101));
    crate::open::rebuild_tables(&mut b.gate, at(1_102)).expect("the tables built again");
    assert!(
        matches!(
            b.gate.verbs.get(&ASKER_ASK).map(|r| &r.body),
            Some(VerbBody::Pack(_))
        ),
        "asker is on, its body here"
    );
    b
}

/// MW-1, T1: a body that calls an awaited send is told to wait (`PortAnswer::Held`); its caller is answered Held,
/// and ONE commit keeps the act waiting on the send and journals the send's intent, with nothing handed to the port.
/// The send leaves at the tick after that commit, once, under the act's id.
#[test]
fn an_awaited_send_leaves_at_the_tick_after_the_commit() {
    let script = Script::answering(Vec::new());
    let mut b = open_with_asker(&script);
    let before = b.gate.seq();
    let (held, receipt) = held_of(b.call("ask one", ASKER_ASK, &"hello".to_string(), at(2_000)));
    assert_eq!(receipt.end, ReceiptEnd::Held, "the caller is answered Held");
    assert_eq!(
        held,
        crate::judge::held_of(receipt.call),
        "named by the held id of its own call"
    );
    assert_eq!(
        b.gate.seq(),
        before + 1,
        "the wait and the intent land in the act's one commit"
    );
    let key = crate::effect::IntentKey {
        call: receipt.call,
        number: 0,
    };
    let view = b.gate.store.snapshot();
    let intent = crate::effect::rows::read_intent(&view, &key)
        .expect("reads")
        .expect("the journalled intent");
    assert_eq!(intent.state, IntentState::IntentWritten);
    assert_eq!(
        view.get(&key.row_key()).map(|r| r.stamp.basis),
        Some(receipt.id.0),
        "stamped by the act's receipt"
    );
    let (waiting, _) =
        waiting::read_waiting(&view, &key.awaited()).expect("the act waits on its send");
    assert_eq!((waiting.call, waiting.verb), (receipt.call, ASKER_ASK));
    assert_eq!(script.sends(), 0, "nothing leaves before the commit's tick");

    let report = b.gate.tick(at(3_000), crate::tick::TickBudget::default());
    assert_eq!(
        script.sends_under(receipt.call.0),
        1,
        "one send under the act's id, at the tick after the commit: {:?}",
        report.refused
    );
    let intent = crate::effect::rows::read_intent(&b.gate.store.snapshot(), &key)
        .expect("reads")
        .expect("the intent");
    assert_eq!(intent.state, IntentState::Closed, "the outcome recorded");
    b.gate.tick(at(4_000), crate::tick::TickBudget::default());
    assert_eq!(script.sends(), 1, "never sent twice");
}
