//! Card T12 through the real Gate: what a port call answers (a read outside inside the act, its leaving recorded
//! first; an operation the verb did not declare), the envelope a send to people is bound to, and the login that is
//! in no answer. The pack, the far side and the host are the G1 cases' own.

use super::*;
use crate::core_body::part_b::secret::{PutArgs, PutDone};
use crate::effect::{IntentKey, IntentOutcome, outcomes_of, reads_left_of};
use crate::types::ReceiptEnd;
use core_pack_api::FarAnswer;
use core_secret::broker::{Binding, Destination, Placement};

/// No kept login: the request leaves as it is.
const NO_LOGIN: Option<(Id, Id)> = None;

fn call_id(name: &str) -> CallId {
    CallId::of(&[name.as_bytes()])
}

/// A far side that answers in the contract's form.
fn far() -> Arc<Wire> {
    Arc::new(Wire { far_answer: true, ..Wire::default() })
}

/// The one address the test pack's envelope names.
fn bob() -> core_pack_api::Recipient {
    core_pack_api::Recipient { role: core_pack_api::RecipientRole::To, address: "bob@far.example".into() }
}

/// The frame of the test pack's send: the revision that was approved, and the addresses the act is judged for.
pub(super) fn send_frame_to(approved: &Id, recipients: Vec<core_pack_api::Recipient>) -> ActInput {
    ActInput { args: postcard::to_allocvec(approved).expect("a test value encodes"), recipients, ..ActInput::default() }
}

/// [`send_frame_to`] the address the envelope names.
pub(super) fn send_frame(approved: &Id) -> ActInput {
    send_frame_to(approved, vec![bob()])
}

fn ends_of(gate: &Gate, call: CallId) -> Vec<ReceiptEnd> {
    receipts(gate).into_iter().filter(|r| r.call == call).map(|r| r.end).collect()
}

/// Card T12, "What a port call answers", a read outside: it is sent while the body runs, the body reads the far
/// side's answer in the contract's form, and no intent is written. That it left is a record of its own: the port,
/// the operation and the request's key, nothing of the request; and nothing is ever sent from that record.
#[test]
fn t12_a_read_outside_answers_inside_the_act_and_its_leaving_is_recorded() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let wire = far();
    let mut gate = installed_with(&dir, ports_with(&wire));
    let (output, receipt) = done(call(&mut gate, "fetch", FETCH.as_str(), &(NO_LOGIN, false), home(), at(2_000)));
    assert_eq!(receipt.end, ReceiptEnd::Applied, "the read is over when the act is: nothing is journalled");
    assert_eq!(wire.sends(), 1, "sent inside the act");
    let answer = FarAnswer::read(&output).expect("the body read the far side's answer in the contract's form");
    assert_eq!((answer.status, answer.body), (200, b"you sent  to /messages".to_vec()));
    let view = gate.store.snapshot();
    let left = reads_left_of(&view, &receipt.call);
    assert_eq!(left.len(), 1, "one read left");
    assert_eq!((left[0].key, &left[0].verb, &left[0].port, &left[0].operation), (IntentKey { call: receipt.call, number: 0 }, &FETCH, &WIRE, &WIRE_FETCH));
    let record = view.get(&left[0].row_key()).expect("the record is a row");
    assert!(!record.body.windows(9).any(|w| w == b"/messages"), "the record holds nothing of the request");
    assert_eq!(outcomes_of(&view, &receipt.call), Ok(Vec::new()), "a read outside has no intent");
    let mut ends = ends_of(&gate, receipt.call);
    ends.sort_by_key(|end| *end == ReceiptEnd::Applied);
    assert_eq!(ends, [ReceiptEnd::ReadLeft, ReceiptEnd::Applied], "the short commit of the leaving, and the act's own");
    let report = gate.tick(at(2_100), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(wire.sends(), 1, "the record is no order to send");
}

/// Card T12: "The act's receipt names the same key, also when the act ends refused or stale." The body refuses
/// after its read came back; the read's record stands under the refused act's id, and nothing of the act is applied.
#[test]
fn t12_a_refused_act_still_names_its_read_outside() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let wire = far();
    let mut gate = installed_with(&dir, ports_with(&wire));
    let CallAnswer::Refused { refusal, receipt: Some(ending) } = call(&mut gate, "fetch", FETCH.as_str(), &(NO_LOGIN, true), home(), at(2_000)) else { panic!("the act is refused, with its receipt") };
    assert_eq!(refusal.word, Name::new("gatecase.refused_after_reading"));
    assert_eq!(wire.sends(), 1, "the read left before the act was refused");
    let view = gate.store.snapshot();
    // The link, followed from the receipt the refused act ended with: the act's id it names is the key of the
    // record of its read, and the leaving has its own receipt under the same act's id. (A receipt lists no row of
    // the Gate's own tables among those it changed, so the act's id is the link.)
    assert_eq!((ending.call, ending.end), (call_id("fetch"), ReceiptEnd::Refused));
    let left = reads_left_of(&view, &ending.call);
    assert_eq!(left.iter().map(|l| l.key).collect::<Vec<_>>(), [IntentKey { call: ending.call, number: 0 }], "the refused act names its read by the same key");
    assert!(receipts(&gate).iter().any(|r| r.call == ending.call && r.end == ReceiptEnd::ReadLeft), "the leaving has its own receipt under the act's id");
    assert!(view.get(&mark_key("fetched")).is_none(), "nothing of the refused act is applied");
}

/// Card T12: the record that a read leaves is committed BEFORE it leaves, and it is "a record, never an order to
/// send again: after a stop of the machine it reads 'left, outcome unknown'". The machine stops while the request is
/// out; the vault is opened again and ticks: the record is there, the act never ended, and nothing is sent.
#[test]
fn t12_a_stop_of_the_machine_after_a_read_left_sends_nothing_at_open() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let wire = Arc::new(Wire { stops: true, ..Wire::default() });
    let mut gate = installed_with(&dir, ports_with(&wire));
    let stopped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| call(&mut gate, "fetch", FETCH.as_str(), &(NO_LOGIN, false), home(), at(2_000))));
    assert!(stopped.is_err(), "the machine stopped while the read was out");
    assert_eq!(wire.sends(), 1, "the request had left");
    drop(gate);

    let after = far();
    let mut gate = open(&dir, at(3_000), ports_with(&after));
    for t in [3_100, 3_200, 3_300] {
        let report = gate.tick(at(t), TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
    }
    assert_eq!(after.sends(), 0, "`open` and the ticks send nothing from the record");
    let view = gate.store.snapshot();
    assert_eq!(reads_left_of(&view, &call_id("fetch")).len(), 1, "recorded before it left: left, outcome unknown");
    assert_eq!(ends_of(&gate, call_id("fetch")), [ReceiptEnd::ReadLeft], "the act itself never ended");
    assert!(view.get(&mark_key("fetched")).is_none());
}

/// Card T12: "A verb declares the port operations it may call"; the builders' paragraph: "An operation the body
/// calls beyond the verb's declared list is stopped once with a word that names it." The port declares the
/// operation and the verb does not list it; the body goes on after the refusal, and the Gate stops the act.
#[test]
fn t12_an_operation_the_verb_did_not_declare_is_stopped_with_a_word_that_names_the_missing_line() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let wire = far();
    let mut gate = installed_with(&dir, ports_with(&wire));
    let refusal = refused(call(&mut gate, "peek", PEEK.as_str(), &(NO_LOGIN, false), home(), at(2_000)));
    assert_eq!(refusal.word, crate::effect::words::OPERATION_NOT_DECLARED);
    for named in [PEEK, WIRE, WIRE_PEEK] {
        assert!(refusal.why.contains(named.as_str()), "the refusal names {named}: {}", refusal.why);
    }
    assert_eq!(wire.sends(), 0, "nothing left");
    let view = gate.store.snapshot();
    assert!(reads_left_of(&view, &call_id("peek")).is_empty() && view.get(&mark_key("fetched")).is_none(), "and nothing of the act is applied, though its body went on");
    // The body called the core again after the refusal (a verb of its own): that call answered the stored refusal
    // and started no act.
    assert!(!receipts(&gate).iter().any(|r| r.outer == Some(call_id("peek"))), "after the stop no call of the core by that body starts anything");
}

/// The bound envelope (`core_pack_api::BoundEnvelope`): a send to people is admitted with the outgoing row at one
/// revision. The row changes after the approval and before the request leaves: it is NOT sent, its intent ends
/// failed with a word of its own, and the pack hears that outcome once, like every final outcome. A send asked for
/// under a revision the row no longer has is refused when it is admitted. The intent holds no address.
#[test]
fn t12_a_changed_envelope_is_not_sent_under_the_earlier_approval_and_the_pack_hears_the_failure_once() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let wire = Arc::new(Wire::default());
    let mut gate = installed_with(&dir, ports_with(&wire));
    let revision = |gate: &Gate| gate.store.snapshot().get(&mark_key("draft")).expect("the draft is stored").version();
    done(call(&mut gate, "draft", DRAFT.as_str(), &"hello bob".to_string(), home(), at(2_000)));
    let approved = revision(&gate);
    let (_, receipt) = done(call_framed(&mut gate, "send", &SEND_DRAFT, send_frame(&approved), home(), at(2_100)));
    assert_eq!(receipt.end, ReceiptEnd::IntentWritten, "admitted: the row is at the approved revision");
    let key = IntentKey { call: receipt.call, number: 0 };
    let view = gate.store.snapshot();
    let intent = crate::effect::rows::read_intent(&view, &key).expect("the intent reads").expect("the intent is stored");
    assert_eq!(intent.bound.as_ref().map(|b| b.revision), Some(approved), "the binding is recorded with the intent");
    let stored = view.get(&key.row_key()).expect("the intent's row");
    assert!(!stored.body.windows(15).any(|w| w == b"bob@far.example"), "the intent holds no address");
    drop(view);

    // The draft changes after the approval, before the request leaves.
    done(call(&mut gate, "draft again", DRAFT.as_str(), &"hello bob, and eve".to_string(), home(), at(2_200)));
    assert_ne!(revision(&gate), approved);
    for t in [2_300, 2_400, 2_500] {
        let _ = gate.tick(at(t), TickBudget::default());
    }
    assert_eq!(wire.sends(), 0, "not sent under the earlier approval");
    let outcomes = outcomes_of(&gate.store.snapshot(), &receipt.call).expect("the outcomes read");
    assert!(matches!(&outcomes[..], [(0, Some(IntentOutcome::Failed { word, before_send: true, .. }))] if *word == crate::effect::words::ENVELOPE_CHANGED), "{outcomes:?}");
    let heard: (u32, Vec<u8>) = gate.store.snapshot().get(&mark_key("outcome")).and_then(|r| r.read()).expect("the pack heard the outcome");
    assert_eq!(heard, (0, crate::effect::words::ENVELOPE_CHANGED.as_str().as_bytes().to_vec()), "the request's number and the word it failed with");
    assert_eq!(receipts(&gate).iter().filter(|r| r.verb == OUTCOME).count(), 1, "told once");

    // The approval covered one envelope: asked again under it, the send is refused when it is admitted.
    let refusal = refused(call_framed(&mut gate, "send under the old approval", &SEND_DRAFT, send_frame(&approved), home(), at(2_600)));
    assert_eq!(refusal.word, crate::effect::words::ENVELOPE_CHANGED);
    let _ = gate.tick(at(2_700), TickBudget::default());
    assert_eq!(wire.sends(), 0);
}

/// The same envelope, unchanged: the act that sends moves its own outgoing row on in the commit that journals the
/// request (the row then has another version than the one approved). That write is the act's own, made from the
/// approved revision, so the request leaves once and the pack hears it sent.
#[test]
fn t12_a_send_whose_own_act_moved_its_outgoing_row_on_leaves_under_its_approval() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let wire = Arc::new(Wire::default());
    let mut gate = installed_with(&dir, ports_with(&wire));
    done(call(&mut gate, "draft", DRAFT.as_str(), &"hello bob".to_string(), home(), at(2_000)));
    let approved = gate.store.snapshot().get(&mark_key("draft")).expect("the draft is stored").version();
    done(call_framed(&mut gate, "send", &SEND_DRAFT, send_frame(&approved), home(), at(2_100)));
    assert_ne!(gate.store.snapshot().get(&mark_key("draft")).expect("the draft is stored").version(), approved, "the act wrote the row it sends");
    for t in [2_200, 2_300, 2_400] {
        let report = gate.tick(at(t), TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
    }
    assert_eq!(wire.sends(), 1, "sent once under its approval");
    let heard: (u32, Vec<u8>) = gate.store.snapshot().get(&mark_key("outcome")).and_then(|r| r.read()).expect("the pack heard the outcome");
    assert_eq!(heard, (0, b"taken".to_vec()));
}

/// "A held act that is answered and resumed is compared the same way: the approval covered one envelope." A second
/// person's send waits for its ask (no row covers his work); the outgoing row changes while it waits; the Owner says
/// go. The resumed act binds the revision that was approved, the row is no longer at it, and nothing is journalled
/// or sent.
#[test]
fn t12_a_held_send_answered_after_its_envelope_changed_is_not_sent() {
    use crate::core_body::part_b::checkin::AnswerArgs;
    let dir = tempfile::tempdir().expect("a temporary folder");
    let wire = Arc::new(Wire::default());
    let mut gate = installed_with(&dir, ports_with(&wire));
    let vault = crate::open::vault_place();
    let (bob, device, key) = second_person(&mut gate);
    let give = core_grant::fold::Give {
        holder: core_decls::grant::Holder::person(bob),
        role: None,
        powers: [SEND_DRAFT].into_iter().collect(),
        reach: core_grant::Reach::At(home()),
        kind: core_grant::GrantKind::Ordinary,
        line_maxima: Default::default(),
        widens: None,
    };
    done(call(&mut gate, "give bob", "grant.give", &give, vault, at(1_500)));
    done(call(&mut gate, "draft", DRAFT.as_str(), &"hello bob".to_string(), home(), at(2_000)));
    let approved = gate.store.snapshot().get(&mark_key("draft")).expect("the draft is stored").version();
    let CallAnswer::Held { receipt: send, .. } = call_signed(&mut gate, &device, &key, "send", &SEND_DRAFT, send_frame(&approved), at(2_100)) else { panic!("the send waits for its ask") };
    // The draft changes while the ask waits.
    done(call(&mut gate, "draft again", DRAFT.as_str(), &"hello bob, and eve".to_string(), home(), at(2_200)));
    let (held, _) = crate::call::read_held(&gate.store.snapshot(), &judge::held_of(send.call)).expect("the held send is a row");
    let go = AnswerArgs { ask: held.ask, reply: core_checkin::Reply::ApproveOnce, proof: core_checkin::ProofKind::ConfirmByHand, effect: held.effect };
    done(call(&mut gate, "go", "checkin.answer", &go, vault, at(2_300)));
    for t in [2_400, 2_500, 2_600] {
        let _ = gate.tick(at(t), TickBudget::default());
    }
    assert_eq!(wire.sends(), 0, "the approval covered one envelope, and that envelope is gone");
    assert_eq!(outcomes_of(&gate.store.snapshot(), &send.call), Ok(Vec::new()), "nothing was journalled");
    let said: Vec<Receipt> = receipts(&gate).into_iter().filter(|r| r.call == send.call).collect();
    assert!(said.iter().any(|r| r.word == Some(crate::effect::words::ENVELOPE_CHANGED)), "the resumed act ended with the envelope's word: {said:?}");
}

/// DESIGN.md 3.16 and the mail design's gap mail-3: the broker places the kept login at the send and strips every
/// form of it from the BODY of the far side's answer before the answer is framed again. The far side says the login
/// back; the answer the body reads is still the contract's form and holds no byte of it, and neither does any row.
#[test]
fn t12_the_answer_of_a_request_that_used_a_login_holds_no_byte_of_the_login() {
    const TOKEN: &[u8] = b"stand-in-token-0001";
    let holds = |bytes: &[u8]| bytes.windows(TOKEN.len()).any(|w| w == TOKEN);
    let dir = tempfile::tempdir().expect("a temporary folder");
    let wire = far();
    let mut gate = installed_with(&dir, ports_with(&wire));
    let account = Id::of(Purpose::new("test.gate.g1"), &[b"an account at the far side"]);
    // The purpose of the use is the name of the verb that asks.
    let binding = Binding { account, destination: Destination { host: FAR_HOST.into(), subdomains: false }, purpose: FETCH };
    let put = PutArgs { bindings: vec![binding], placement: Placement::BearerHeader, paid: false, value: TOKEN.to_vec() };
    let kept: PutDone = done_as(call(&mut gate, "put", "secret.put", &put, crate::open::vault_place(), at(2_000)));
    let (output, _) = done(call(&mut gate, "fetch", FETCH.as_str(), &(Some((kept.secret.0, account)), false), home(), at(2_100)));
    assert!(wire.sends.lock().expect("the far side's list").iter().any(|request| holds(request)), "the broker placed the login at the send");
    let answer = FarAnswer::read(&output).expect("the stripped answer still reads in the contract's form");
    assert_eq!(answer.status, 200);
    assert!(answer.body.starts_with(b"you sent Bearer ") && answer.body.ends_with(b" to /messages"), "the rest of the answer is whole");
    assert!(!holds(&answer.body) && !holds(&output), "no byte of the login in the body's hands");
    for (key, row) in gate.store.snapshot().raw_rows() {
        assert!(!holds(&row.body), "the row {key:?} holds the login");
    }
}

/// The lead's ruling on card T12's bound envelope: at admission the envelope's recipients are the addresses the act
/// was judged for, every role, Bcc included. A frame that names another address, one more address, the same address
/// under another role, or none is refused with the word of its own; nothing is journalled and nothing is sent. The
/// same send judged for the address its envelope names is admitted.
#[test]
fn t12_an_envelope_whose_recipients_are_not_the_ones_the_act_was_judged_for_is_refused_and_nothing_is_journalled() {
    use core_pack_api::{Recipient, RecipientRole};
    let dir = tempfile::tempdir().expect("a temporary folder");
    let wire = Arc::new(Wire::default());
    let mut gate = installed_with(&dir, ports_with(&wire));
    done(call(&mut gate, "draft", DRAFT.as_str(), &"hello bob".to_string(), home(), at(2_000)));
    let approved = gate.store.snapshot().get(&mark_key("draft")).expect("the draft is stored").version();
    let eve = Recipient { role: RecipientRole::To, address: "eve@far.example".into() };
    let hidden_bob = Recipient { role: RecipientRole::Bcc, ..bob() };
    let cases = [("another address", vec![eve.clone()]), ("one the envelope leaves out", vec![bob(), eve]), ("another role", vec![hidden_bob]), ("no address", Vec::new())];
    for (n, (what, judged_for)) in cases.into_iter().enumerate() {
        let refusal = refused(call_framed(&mut gate, what, &SEND_DRAFT, send_frame_to(&approved, judged_for), home(), at(2_100 + n as u64)));
        assert_eq!(refusal.word, crate::effect::words::ENVELOPE_RECIPIENTS_DIFFER, "{what}: {refusal:?}");
        assert!(!refusal.why.contains("far.example"), "the refusal names no address: {}", refusal.why);
        assert_eq!(outcomes_of(&gate.store.snapshot(), &call_id(what)), Ok(Vec::new()), "{what}: nothing is journalled");
    }
    assert!(gate.store.snapshot().scan(&crate::kinds::TABLE_INTENT, b"").is_empty(), "no intent is in the store");
    assert_eq!(gate.store.snapshot().get(&mark_key("draft")).expect("the draft is stored").version(), approved, "a refused send wrote nothing on its outgoing row");
    for t in [2_200, 2_300] {
        let _ = gate.tick(at(t), TickBudget::default());
    }
    assert_eq!(wire.sends(), 0, "nothing is sent");

    let (_, receipt) = done(call_framed(&mut gate, "judged for the envelope's address", &SEND_DRAFT, send_frame(&approved), home(), at(2_400)));
    assert_eq!(receipt.end, ReceiptEnd::IntentWritten, "the envelope names exactly the judged addresses: admitted");
}

/// The owner's ruling "a Grant taken back ends a running job", at the read door: the Grants an act was judged under
/// are asked again before its read outside leaves, also for a read that is repeated. An act judged while its Grant
/// stood reads; after the take-back lands, the same act's next read and its repeated read do not leave.
#[test]
fn t12_a_grant_taken_back_between_the_judgement_and_the_read_stops_the_read() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let wire = far();
    let mut gate = installed_with(&dir, ports_with(&wire));
    let vault = crate::open::vault_place();
    let (bob, device, key) = second_person(&mut gate);
    let give = core_grant::fold::Give {
        holder: core_decls::grant::Holder::person(bob),
        role: None,
        powers: [FETCH].into_iter().collect(),
        reach: core_grant::Reach::At(home()),
        kind: core_grant::GrantKind::Ordinary,
        line_maxima: Default::default(),
        widens: None,
    };
    done(call(&mut gate, "give bob", "grant.give", &give, vault, at(1_500)));
    super::always_asks(&mut gate, bob, core_checkin::classes::REVERSIBLE_WORK, at(1_510));
    let args = postcard::to_allocvec(&(NO_LOGIN, false)).expect("a test value encodes");
    // The Owner's row asks before Bob's work: the act is judged under his Grant and waits, its read not out yet.
    let CallAnswer::Held { receipt: judged, .. } = call_signed(&mut gate, &device, &key, "bob fetches", &FETCH, ActInput { args, ..ActInput::default() }, at(2_000)) else { panic!("bob's read waits for its ask") };
    assert!(!judged.under.is_empty(), "bob's act was judged under his Grant");
    assert_eq!(wire.sends(), 0);

    // An act of bob's as it stands at the read door: judged under the same Grants, its read not yet out.
    let header = crate::types::ActHeader { call: call_id("judged, not yet read"), verb: FETCH, actor: judged.actor, for_whom: judged.for_whom, place: judged.place, under: judged.under.clone(), origin: crate::types::Origin::Host, proved: None };
    let request = core_pack_api::RequestFrame { host: FAR_HOST.into(), method: "GET".into(), path: "/messages".into(), ..Default::default() }.encode();
    let operation = core_pack_api::PortCall::new(WIRE, WIRE_FETCH);
    crate::effect::read_outside(&mut gate, &header, None, &operation, 0, &request, false, at(2_100)).expect("while the Grant stands the read leaves");
    assert_eq!(wire.sends(), 1);

    for (n, grant) in judged.under.iter().enumerate() {
        let _ = call(&mut gate, &format!("take back {n}"), "grant.take_back", &core_grant::fold::TakeBack { grant: core_grant::GrantId(*grant) }, vault, at(2_200 + n as u64));
    }
    for (what, number) in [("the next read", 1), ("the repeated read", 0)] {
        let refusal = crate::effect::read_outside(&mut gate, &header, None, &operation, number, &request, false, at(2_300)).expect_err(what);
        assert_eq!(refusal.word, crate::words::POWER_ENDED, "{what}: {refusal:?}");
    }
    assert_eq!(wire.sends(), 1, "nothing left after the take-back");
}

/// The rule of who may call (`call::callers_admit`), called directly: no act is started or resumed here, so this
/// proves the rule alone, not that a fresh call and a resumed act both pass through it. An entry only the core
/// calls is no verb for a caller's origin and is reached by the core's own telling of an outcome to its pack
/// alone; a caller's verb is not reached by that origin.
#[test]
fn t12_the_rule_of_who_may_call_alone_keeps_an_entry_for_the_cores_telling_and_a_verb_for_a_caller() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let gate = installed_with(&dir, Ports::default());
    let entry = gate.verbs.get(&OUTCOME).expect("the pack's outcome entry").clone();
    let verb = gate.verbs.get(&FETCH).expect("a caller's verb").clone();
    let told = crate::types::Origin::Outcome { pack: PACK };
    let caller = crate::types::Origin::Host;
    let admit = |row: &crate::verbs::VerbRow, origin: &crate::types::Origin| crate::call::callers_admit(&row.entry.decl, &row.owner, origin);
    assert_eq!(admit(&entry, &caller).expect_err("a caller's origin").word, crate::words::NO_SUCH_VERB);
    assert!(admit(&entry, &told).is_ok(), "the core tells the outcome to the pack that sent");
    assert_eq!(admit(&entry, &crate::types::Origin::Outcome { pack: Name::new("another.pack") }).expect_err("another pack's outcome").word, crate::words::NO_SUCH_VERB);
    assert!(admit(&verb, &caller).is_ok(), "a caller's verb is called by a caller");
    assert_eq!(admit(&verb, &told).expect_err("the telling of an outcome reaches entries only").word, crate::words::NO_SUCH_VERB);
}
