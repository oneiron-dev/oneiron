//! Gate calls that commit secret custody and journal outside effects.
use super::tests::{
    args_frame as frame, at, done, held_of, refused,
    rooted::{Caller, Vault, open_args},
};
use super::*;
use crate::core_body::part_b::{checkin as checkin_verbs, secret as secret_verbs};
use crate::effect::{IntentState, LookUp, RequestFrame, SendOutcome, tests::Script};
use crate::open::vault_place as place;
use crate::types::{CallAnswer, CallId, CallReq};
use crate::walk::verbs::{Call, verbs};
use core_checkin::{ProofKind as AnswerProof, Reply};
use core_pack_api::{
    ActInput, Answer, BodyForm, Declaration, EffectDecl, PortDecl, Undo, VerbDecl, Version,
};
use core_people::Presented;
use core_rows::scope::Moment;
use core_secret::broker::{Binding, Destination, Placement};
use core_secret::custody::{LendBasis, LendTarget, RevealBasis};
use proofs_harness::recording::{Taken, holds};
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::Arc;

const MAIL: Name = Name::new("mail");
const MAIL_SEND: Name = Name::new("mail.send");
const MAIL_RELAY: Name = Name::new("mail.relay");
const MAIL_SENT: Name = Name::new("mail.message_sent");
const SMTP: Name = Name::new("mail.smtp");
/// A made-up value for the tests: never a real key.
const FAKE_KEY: &[u8] = b"sk-trialfake-j1-0123456789abcdef";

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

fn run_mail(
    Call {
        verb: name,
        input,
        core,
        ..
    }: Call<'_>,
) -> Result<Answer, Refusal> {
    if *name == MAIL_RELAY {
        // A body that makes its guess through another verb, and goes on whatever that verb answered.
        let learned: &[u8] = match core.call_verb(&MAIL_SEND, input) {
            core_pack_api::InnerCall::Done(_) | core_pack_api::InnerCall::DoneNotAtHand(_) => {
                b"the guess is no kept value"
            }
            core_pack_api::InnerCall::Held(held) => {
                return Ok(Answer::waiting_on(held));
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
    // A body can ignore a rejected port call and try to expose the result to its caller.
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
    answered.journalled()?;
    Ok(Answer {
        output: b"queued".to_vec(),
        ..Answer::default()
    })
}

fn open_a() -> Vault {
    let vault = Vault::open(open_args(vec![], vec![]));
    assert!(vault.gate.folded.rooted);
    vault
}

fn scripted(
    script: &Arc<Script>,
    decl: Declaration,
    run: fn(Call<'_>) -> Result<Answer, Refusal>,
) -> Vault {
    let port = decl.ports_offered[0].name.clone();
    let entry = decl.verbs[0].name.clone();
    let body = Arc::new(verbs(decl.pin(), run));
    let mut args = open_args(vec![decl], vec![body]);
    args.ports.outside.insert(port, script.clone());
    let vault = Vault::installed(args);
    assert!(vault.gate.folded.rooted);
    assert!(matches!(
        vault.gate.verbs.get(&entry).map(|r| &r.body),
        Some(VerbBody::Pack(_))
    ));
    vault
}

impl Vault {
    pub(super) fn only_intent(&self, call: CallId) -> crate::effect::IntentRow {
        let rows = crate::effect::rows::intents_of_act(&self.gate.store.snapshot(), &call)
            .expect("read intents");
        let [row]: [_; 1] = rows
            .try_into()
            .unwrap_or_else(|_| panic!("one request from {call:?}"));
        assert_eq!(row.key, crate::effect::IntentKey { call, number: 0 });
        row
    }

    fn signed_at(&mut self, tag: &str, verb: Name, args: &impl Serialize, t: Times) -> CallAnswer {
        self.seq = t.recording.0;
        Caller::Owner.call(&mut self.gate, tag, verb, frame(args), t)
    }

    fn erase_confirmed(&mut self, call: &str, s: core_secret::SecretId, t: Times) -> Receipt {
        let (held, receipt) = held_of(self.signed_at(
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
        let (row, _) = read_held(&self.gate.store.snapshot(), &held).expect("held erase");
        let later = |ms| at(t.recording.0 + ms);
        done(self.signed_at(
            "confirm erase",
            checkin_verbs::ANSWER,
            &checkin_verbs::AnswerArgs {
                ask: row.ask,
                reply: Reply::ApproveOnce,
                proof: AnswerProof::ConfirmByHand,
                effect: row.effect,
            },
            later(10),
        ));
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

fn custody(gate: &Gate, secret: core_secret::SecretId) -> core_secret::CustodyRecord {
    gate.store
        .snapshot()
        .get(&RowKey::by_id(
            core_secret::custody::TABLE_CUSTODY,
            secret.0,
        ))
        .and_then(|r| r.read())
        .expect("custody")
}

fn put_value(b: &mut Vault, t: Times) -> core_secret::SecretId {
    let account = Id::of(crate::judge::PURPOSE_EFFECT, &[b"account"]);
    let a = secret_args(account, FAKE_KEY);
    let (output, receipt) = done(b.signed_at("put", secret_verbs::PUT, &a, t));
    assert_eq!(receipt.end, ReceiptEnd::Applied);
    let put: secret_verbs::PutDone = postcard::from_bytes(&output).expect("the put's answer");
    put.secret
}

pub(super) fn secret_args(account: Id, value: &[u8]) -> secret_verbs::PutArgs {
    secret_verbs::PutArgs {
        bindings: vec![Binding {
            account,
            destination: Destination {
                host: "api.example.com".into(),
                subdomains: false,
            },
            purpose: secret_verbs::USE,
        }],
        placement: Placement::BearerHeader,
        paid: false,
        value: value.to_vec(),
    }
}

pub(super) fn no_row_holds(gate: &Gate, value: &[u8]) {
    for (key, row) in gate.store.snapshot().raw_rows() {
        assert!(!holds(&row.body, value), "the row {key:?} holds the value");
    }
}

#[test]
fn the_keystore_verbs_put_rotate_and_erase_run_with_the_gates_keystore() {
    let mut b = open_a();
    let s = put_value(&mut b, at(2_000));
    assert!(
        b.gate.keystore.is_saved(),
        "the keys are saved before the commit names them"
    );
    no_row_holds(&b.gate, FAKE_KEY);
    let rotate = secret_verbs::RotateArgs {
        secret: s,
        value: b"sk-trialfake-j1-second-value-000".to_vec(),
    };
    let (_, receipt) = done(b.signed_at("rotate", secret_verbs::ROTATE, &rotate, at(2_001)));
    assert_eq!(receipt.end, ReceiptEnd::Applied);
    let receipt = b.erase_confirmed("erase", s, at(2_002));
    assert_eq!(receipt.end, ReceiptEnd::Applied);
    let record = custody(&b.gate, s);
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
    b: &mut Vault,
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
    match b.signed_at(call, secret_verbs::REVEAL, &reveal, t) {
        CallAnswer::Done { output, .. } => {
            let [value]: [_; 1] = taken.bytes().try_into().expect("exactly one handoff");
            assert!(
                !holds(&output, &value),
                "the reveal's output holds no byte of the value"
            );
            Ok(value)
        }
        CallAnswer::Refused { refusal, .. } => {
            assert!(
                taken.bytes().is_empty(),
                "refusal must not hand over a value"
            );
            Err(refusal)
        }
        other => panic!("a reveal is not held here: {other:?}"),
    }
}

#[test]
fn an_erase_whose_commit_is_refused_leaves_the_value_usable_and_one_that_lands_retires_its_keys() {
    let mut b = open_a();
    let s = put_value(&mut b, at(2_000));
    let wraps: Vec<_> = custody(&b.gate, s)
        .versions
        .iter()
        .map(|v| v.wrap)
        .collect();
    // The Gate's step, then a commit the door refuses.
    let view = b.gate.store.snapshot();
    let (answer, pending) =
        secret_verbs::erase_rows(&view, &frame(&secret_verbs::SecretArgs { secret: s }))
            .expect("the erase's rows");
    drop(view);
    let owes = |w: &core_rows::store::Want| matches!(w, core_rows::store::Want::Owe { work, .. } if *work == core_secret::custody::WORK_RETIRE_KEYS);
    assert_eq!(
        answer.batch.wants.iter().filter(|w| owes(w)).count(),
        1,
        "the erase's batch owes secret.retire_keys"
    );
    let gone = RowKey::by_id(core_secret::custody::TABLE_CUSTODY, s.0);
    let plan = crate::open::plan_of(
        CallId::of(&[b"erase refused"]),
        secret_verbs::ERASE,
        Holder::person(b.owner),
        Origin::Host,
        ReceiptEnd::Applied,
        answer.batch.expect(gone, Expected::Absent),
    );
    let refusal = commit::commit_at(&mut b.gate, plan, at(2_001))
        .expect_err("the door refuses a batch whose expectation no longer holds");
    assert_eq!(refusal.word, crate::words::STALE);
    drop(pending);
    assert!(
        wraps.iter().all(|w| b.gate.keystore.holds_wrapping_key(w)),
        "no key was retired before a commit"
    );
    assert_eq!(custody(&b.gate, s).state, core_secret::ValueState::Kept);
    assert_eq!(
        reveal_value(&mut b, "reveal after the refused erase", s, at(2_002))
            .expect("the value is usable"),
        FAKE_KEY
    );
    // The erase through `call`, held for the Owner's own confirm, resumed at `tick`: retired after its commit.
    let receipt = b.erase_confirmed("erase", s, at(2_003));
    assert_eq!(receipt.end, ReceiptEnd::Applied);
    assert_eq!(custody(&b.gate, s).state, core_secret::ValueState::Erased);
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
    let sandbox = Taken::default();
    b.gate.ports.sandbox = Some(Box::new(sandbox.clone()));
    let s = put_value(&mut b, at(2_000));
    let lend = secret_verbs::LendArgs {
        secret: s,
        holder: Id::of(crate::judge::PURPOSE_EFFECT, &[b"sandbox holder"]),
        target: LendTarget::Sandbox(Id::of(crate::judge::PURPOSE_EFFECT, &[b"sandbox"])),
        until: Moment(50_000),
        basis: LendBasis::OwnerYes(Id::of(crate::judge::PURPOSE_EFFECT, &[b"ann's yes"])),
    };
    let call = "lend";
    let (output, _) = done(b.signed_at(call, secret_verbs::LEND, &lend, at(2_001)));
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
    let (again, _) = done(b.signed_at(call, secret_verbs::LEND, &lend, at(2_001)));
    assert_eq!(
        postcard::from_bytes::<secret_verbs::LendMade>(&again).ok(),
        Some(made),
        "a repeat gives the lend's own answer"
    );
    assert_eq!(sandbox.bytes().len(), 1, "and hands no bytes again");
    no_row_holds(&b.gate, FAKE_KEY);

    assert_eq!(
        reveal_value(&mut b, "reveal", s, at(2_002)).unwrap(),
        FAKE_KEY
    );
    no_row_holds(&b.gate, FAKE_KEY);
}

#[test]
fn the_steps_not_built_are_refused_with_the_word_that_names_what_is_missing() {
    let mut b = open_a();
    use crate::core_body::part_b::replica::*;
    use core_replica::copies::words;
    let (with_values, _) =
        done(b.signed_at("export with values", EXPORT_WITH_SECRETS, &(), at(2_000)));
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
    for (tag, verb, word, time) in [
        (
            "hand over",
            HAND_OVER_HOME,
            crate::judge::words::INPUT_UNREADABLE,
            2_000,
        ),
        (
            "word",
            NO_OTHER_MACHINE_LEFT,
            words::NOT_RESTORED_UNJOINED,
            2_001,
        ),
    ] {
        let (r, receipt) = refused(b.signed_at(tag, verb, &(), at(time)));
        assert_eq!(r.word, word, "{tag}: {}", r.why);
        assert!(receipt.is_some(), "refusal after proof leaves a receipt");
    }
    let (archive, _) = done(b.signed_at("export", EXPORT, &(), at(2_002)));
    let files = postcard::from_bytes(&archive).expect("archive files");
    let (r, _) = refused(b.signed_at("import", IMPORT, &ImportArgs { files }, at(2_003)));
    assert_eq!(r.word, words::NOT_AN_EMPTY_PLACE, "{}", r.why);
}

// The body intentionally finishes after the port refuses a request. The Gate
// must override that answer, including when the request came from a nested call.
fn refused_guess(b: &mut Vault, verb: Name) {
    put_value(b, at(1_900));
    if verb == MAIL_RELAY {
        b.grant(crate::judge::pack_holder(&MAIL), &[MAIL_SEND]);
    }
    let guess = format!("guess {}", String::from_utf8_lossy(FAKE_KEY));
    let (refusal, receipt) = refused(b.signed_at("a guess", verb.clone(), &guess, at(2_000)));
    let word = crate::effect::words::REQUEST_CARRIES_LOGIN;
    assert_eq!(refusal.word, word);
    let receipt = receipt.expect("the outer act's refusal");
    assert_eq!(
        (receipt.verb, receipt.end, receipt.word),
        (verb, ReceiptEnd::Refused, Some(word))
    );
    let intents = crate::effect::rows::intents_of_act(&b.gate.store.snapshot(), &receipt.call)
        .expect("read intents");
    assert!(intents.is_empty(), "refused request was journalled");
    no_row_holds(&b.gate, FAKE_KEY);
}

#[test]
fn a_guess_at_a_kept_value_ends_the_act_with_the_word_whatever_the_body_does_with_the_refusal() {
    let script = Script::new();
    let mut b = scripted(&script, mail(), run_mail);
    refused_guess(&mut b, MAIL_SEND);
    let (learned, _) = done(b.signed_at(
        "a wrong guess",
        MAIL_SEND,
        &"guess stand-in-value-no-one-keeps-0001",
        at(2_100),
    ));
    assert_eq!(learned, b"the guess is no kept value");
    crate::effect::work(&mut b.gate, at(3_000));
    assert_eq!(script.sends(), 1, "only the control request is sent");
    no_row_holds(&b.gate, FAKE_KEY);
}

#[test]
fn a_guess_through_a_nested_verb_ends_the_outer_act_with_its_word() {
    let script = Script::new();
    let mut b = scripted(&script, mail(), run_mail);
    refused_guess(&mut b, MAIL_RELAY);
    crate::effect::work(&mut b.gate, at(3_000));
    assert_eq!(script.sends(), 0);
}

#[test]
fn the_owners_send_again_after_an_unknown_send_reaches_the_intent_through_tick() {
    let script = Script::new()
        .on_send(vec![SendOutcome::Unknown])
        .on_look_up(vec![
            LookUp::CannotTell,
            LookUp::VerifiedNotThere {
                operation: SMTP_SEND,
                sender_epoch: 1,
                late_arrival_excluded: true,
            },
        ]);
    let mut b = scripted(&script, mail(), run_mail);
    let (_, receipt) = done(b.signed_at("mail unknown", MAIL_SEND, &"maybe", at(2_000)));
    crate::effect::work(&mut b.gate, at(3_000));
    let intent = b.only_intent(receipt.call);
    assert_eq!(intent.state, IntentState::Unknown);
    let ask_id = intent.ask.expect("the owner is asked").ask;
    let (ask, _) = core_checkin::read_ask(&b.gate.store.snapshot(), ask_id).expect("the ask");
    let a = checkin_verbs::AnswerArgs {
        ask: ask_id,
        reply: Reply::ApproveOnce,
        proof: AnswerProof::ConfirmByHand,
        effect: ask.act.effect,
    };
    done(b.signed_at("send again", checkin_verbs::ANSWER, &a, at(3_100)));
    for t in [4_000, 5_000] {
        b.gate.tick(at(t), crate::tick::TickBudget::default());
    }
    assert_eq!(
        script.sends_under(receipt.call.0),
        2,
        "the Owner's 'send again' sends it once more"
    );
    assert_eq!(b.only_intent(receipt.call).state, IntentState::Closed);
}

// Guards against a job being judged and run under another pack's contract and grant reach.
#[test]
fn a_job_firing_another_packs_verb_is_refused() {
    let script = Script::new();
    let mut b = scripted(&script, mail(), run_mail);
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

fn run_asker(
    Call {
        verb: name,
        input,
        core,
        ..
    }: Call<'_>,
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

#[test]
fn an_awaited_send_leaves_at_the_tick_after_the_commit() {
    let script = Script::new();
    let mut b = scripted(&script, asker(), run_asker);
    let before = b.gate.seq();
    let (held, receipt) = held_of(b.signed_at("ask one", ASKER_ASK, &"hello", at(2_000)));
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
    let view = b.gate.store.snapshot();
    let intent = b.only_intent(receipt.call);
    let key = intent.key;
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
    assert_eq!(b.only_intent(receipt.call).state, IntentState::Closed);
    b.gate.tick(at(4_000), crate::tick::TickBudget::default());
    assert_eq!(script.sends(), 1, "never sent twice");
}
