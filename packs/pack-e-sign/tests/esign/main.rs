//! The e-sign pack in a real, rooted vault through the base host and the Gate: install, call and tick only. Each
//! sentence of the pack's gate that this build reaches is one test, named as the sentence; the port `esign.seal`
//! is filled by the test filler `stand_sealer`.

mod stand_sealer;

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_e_sign::forms::*;
use pack_e_sign::request_forms::*;
use pack_e_sign::seal_port::{SealVerdict, VerifyAnswer};
use pack_e_sign::{declaration, keys, kinds, verbs, words};
use proofs_host::{Build, LetIn, Vault, done, refused};
use stand_sealer::{Mode, SEAL_MARK, sealer};

const TEST: Purpose = Purpose::new("esign.real_vault_test");
/// The title of every test request: looked for in every stored row before and after an erase.
const TITLE: &str = "Lease of the orchard cottage";
/// The frozen bytes of the one item: looked for in the stored large bytes.
const ORIGINAL: &[u8] = b"%PDF-1.7 stand-in original of the orchard cottage lease";
const GOOD: &str = "stand-sealer";
const DOWN: &str = "stand-sealer-down";

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home"]))
}

fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"elsewhere"]))
}

fn reference(label: &str) -> String {
    Id::of(TEST, &[label.as_bytes()]).to_hex()
}

/// A rooted vault with the pack and both test fillers, each installed with the core's verb and one tick.
fn vault() -> Vault {
    let (good, good_body) = sealer(GOOD, Mode::Seals);
    let (down, down_body) = sealer(DOWN, Mode::Unavailable);
    let build = Build::default().with_pack(declaration(), pack_e_sign::body()).with_pack(good.clone(), good_body).with_pack(down.clone(), down_body);
    let mut vault = Vault::open(build);
    for declaration in [&declaration(), &good, &down] {
        vault.install(declaration);
    }
    vault
}

fn name_the_sealer(vault: &mut Vault, pack: &str) {
    done(vault.set(None, keys::SEALER, Value::Text(pack.to_string())), &Name::new("setting.set"));
}

/// A request for these signers (a label and the person the recipient names), each with one required text field;
/// every window ends `window` seconds from now, the request's own a day later.
fn document(vault: &Vault, sequential: bool, signers: &[(&str, &LetIn)], window: u64) -> EsignDocument {
    let now = vault.now() / 1_000;
    let recipients = signers.iter().enumerate().map(|(order, (label, person))| EsignRecipient {
        id: reference(label),
        email: format!("{label}@example.com"),
        name: format!("Signer {label}"),
        role: RecipientRole::Signer,
        order: order as u32 + 1,
        expires_at: now + window,
        principal_ref: Some(person.person.0.to_hex()),
        automated: false,
        natural_person: None,
    });
    let fields = signers.iter().map(|(label, _)| EsignField {
        id: reference(&format!("{label}/place")),
        item: 0,
        recipient: reference(label),
        required: true,
        geometry: FieldGeometry { page: 1, x_percent: 10.0, y_percent: 10.0, width_percent: 20.0, height_percent: 5.0 },
        meta: FieldMeta::Text { max_bytes: 64 },
    });
    EsignDocument {
        schema_version: DOCUMENT_FORM_VERSION,
        kind: DocumentKind::Document,
        title: TITLE.to_string(),
        sequential,
        expires_at: now + window + 86_400,
        token_expires_at: None,
        items: vec![EsignItem { artifact_ref: reference("the lease"), original_version: 1 }],
        recipients: recipients.collect(),
        fields: fields.collect(),
        full_trail_appendix: false,
        lifecycle: None,
    }
}

/// The Owner drafts and sends a request for these signers.
fn sent(vault: &mut Vault, sequential: bool, signers: &[(&str, &LetIn)], window: u64) -> Id {
    let args = DraftArgs { document: document(vault, sequential, signers, window), originals: vec![ORIGINAL.to_vec()] };
    let drafted: RequestState = vault.owner(verbs::DRAFT, &args, home());
    assert_eq!(drafted.status, Status::Draft);
    let state: RequestState = vault.owner(verbs::SEND, &RequestRef { request: drafted.request }, home());
    assert_eq!(state.status, Status::Pending);
    drafted.request
}

fn step(vault: &mut Vault, who: &LetIn, request: Id, label: &str, action: SignAction) -> SignOutput {
    vault.done_by(Some(who.key), verbs::SIGN, &SignArgs { request, recipient: reference(label), action }, home())
}

/// The whole ceremony of one signer: a field saved, the review, the stated yes.
fn signs(vault: &mut Vault, who: &LetIn, request: Id, label: &str) -> SignOutput {
    let saved = SignAction::SaveField { field: reference(&format!("{label}/place")), value: FieldValue::Text("Orchard Lane".to_string()) };
    assert_eq!(step(vault, who, request, label, saved).step, Step::Page);
    assert_eq!(step(vault, who, request, label, SignAction::Review).step, Step::Page);
    step(vault, who, request, label, SignAction::Complete { stated_yes: true })
}

fn shown(vault: &mut Vault, request: Id) -> RequestShown {
    vault.owner(verbs::READ, &RequestRef { request }, home())
}

fn words_of(shown: &RequestShown) -> Vec<&'static str> {
    shown.events.iter().map(|row| row.event.receipt_word()).collect()
}

#[test]
fn the_seal_through_the_port_the_sealed_version_completed_and_the_newer_status_are_one_commit_with_no_ask() {
    let mut vault = vault();
    name_the_sealer(&mut vault, GOOD);
    let mia = vault.let_in("Mia", Some(home()));
    let request = sent(&mut vault, false, &[("mia", &mia)], 3_600);
    let signed = signs(&mut vault, &mia, request, "mia");
    assert_eq!((signed.step, signed.state.status), (Step::AwaitingSeal, Status::AwaitingSeal), "the seal is owed, not written inline");
    assert!(shown(&mut vault, request).sealed.is_empty());
    vault.ticks(4);
    assert!(vault.open_asks().is_empty(), "the seal asks nobody");
    let after = shown(&mut vault, request);
    assert_eq!(after.state.status, Status::Completed);
    assert_eq!(words_of(&after), ["drafted", "sent", "viewed", "field_saved", "reviewed", "signed", "completed"]);
    let [copy] = after.sealed.as_slice() else { panic!("one sealed copy of the one item: {:?}", after.sealed) };
    // The sealed version stands beside the original: it begins with the frozen bytes and none is written over.
    let bytes: Vec<u8> = done(vault.owner_answer(verbs::SEALED_READ, &SealedRange { request, item: 0, from: 0, len: copy.len }, home()), &verbs::SEALED_READ).0;
    assert!(bytes.starts_with(ORIGINAL) && bytes[ORIGINAL.len()..].starts_with(SEAL_MARK));
    // The row, the event and the status were one commit: the event's sequence is the row's count less one.
    assert_eq!(after.state.events, 7);
    let verified: VerifyAnswer = vault.owner(verbs::VERIFY, &ItemRef { request, item: 0 }, home());
    assert!(matches!(verified, VerifyAnswer::Verified(report) if report.verdict == SealVerdict::Passed));
}

#[test]
fn with_a_filler_that_fails_the_request_stays_signed_and_waiting_for_a_seal_and_the_work_is_tried_again() {
    let mut vault = vault();
    name_the_sealer(&mut vault, DOWN);
    let mia = vault.let_in("Mia", Some(home()));
    let request = sent(&mut vault, false, &[("mia", &mia)], 3_600);
    signs(&mut vault, &mia, request, "mia");
    vault.ticks_and_refusals(3);
    let waiting = shown(&mut vault, request);
    assert_eq!(waiting.state.status, Status::AwaitingSeal, "a sealer that cannot work completes nothing");
    assert!(waiting.sealed.is_empty());
    // The Owner names a sealer that works: the same owed work is tried again and seals once.
    name_the_sealer(&mut vault, GOOD);
    vault.tick_after(20_000);
    vault.ticks_and_refusals(3);
    let after = shown(&mut vault, request);
    assert_eq!(after.state.status, Status::Completed);
    assert_eq!(after.sealed.len(), 1);
    assert_eq!(words_of(&after).iter().filter(|word| **word == "completed").count(), 1);
}

#[test]
fn with_no_filler_it_is_not_completed_and_esign_verify_ends_in_esign_no_sealer_here() {
    let mut vault = vault();
    let mia = vault.let_in("Mia", Some(home()));
    let request = sent(&mut vault, false, &[("mia", &mia)], 3_600);
    signs(&mut vault, &mia, request, "mia");
    vault.ticks_and_refusals(3);
    assert_eq!(shown(&mut vault, request).state.status, Status::AwaitingSeal);
    let verify = refused(vault.owner_answer(verbs::VERIFY, &ItemRef { request, item: 0 }, home()));
    assert_eq!(verify.word, words::NO_SEALER_HERE);
}

#[test]
fn two_signers_in_order_a_signer_out_of_turn_gets_esign_not_your_turn_and_after_the_window_esign_window_ended() {
    let mut vault = vault();
    name_the_sealer(&mut vault, GOOD);
    let (mia, noa) = (vault.let_in("Mia", Some(home())), vault.let_in("Noa", Some(home())));
    let request = sent(&mut vault, true, &[("mia", &mia), ("noa", &noa)], 600);
    let early = SignArgs { request, recipient: reference("noa"), action: SignAction::Review };
    assert_eq!(refused(vault.call_as(&noa.key, verbs::SIGN, &early, home())).word, words::NOT_YOUR_TURN);
    assert_eq!(words_of(&shown(&mut vault, request)), ["drafted", "sent"], "a signer out of turn writes nothing, not even viewed");
    // Mia is not Noa: the recipient names the person who may act for it.
    let as_noa = SignArgs { request, recipient: reference("noa"), action: SignAction::Load };
    assert_eq!(refused(vault.call_as(&mia.key, verbs::SIGN, &as_noa, home())).word, words::NOT_THIS_RECIPIENT);
    assert_eq!(signs(&mut vault, &mia, request, "mia").state.status, Status::Pending, "the second signer's turn came");
    // Noa's window ends before she acts.
    vault.tick_after(601_000);
    let late = SignArgs { request, recipient: reference("noa"), action: SignAction::Review };
    assert_eq!(refused(vault.call_as(&noa.key, verbs::SIGN, &late, home())).word, words::WINDOW_ENDED);
    // The old rule, kept: a request past a window is the expiry's, and an extend does not open it again.
    let extend = refused(vault.owner_answer(verbs::EXTEND, &ExtendArgs { request, expires_at: vault.now() / 1_000 + 200_000 }, home()));
    assert_eq!((extend.word, extend.why.as_str()), (words::REQUEST_INVALID, "signing window cannot be extended"));
    assert_eq!(shown(&mut vault, request).state.status, Status::Pending);
}

#[test]
fn esign_extend_before_the_window_ends_moves_it_and_the_signer_signs_after_the_first_end() {
    let mut vault = vault();
    name_the_sealer(&mut vault, GOOD);
    let noa = vault.let_in("Noa", Some(home()));
    let request = sent(&mut vault, false, &[("noa", &noa)], 600);
    let extended: RequestState = vault.owner(verbs::EXTEND, &ExtendArgs { request, expires_at: vault.now() / 1_000 + 200_000 }, home());
    assert_eq!(extended.status, Status::Pending);
    // Past the first end of the window and of the request (a day after it): nothing expired, and Noa signs.
    vault.tick_after(100_000_000);
    assert_eq!(shown(&mut vault, request).state.status, Status::Pending, "the expiry armed for the first end did not fire");
    assert_eq!(signs(&mut vault, &noa, request, "noa").state.status, Status::AwaitingSeal);
    vault.ticks(4);
    assert_eq!(shown(&mut vault, request).state.status, Status::Completed);
}

#[test]
fn at_the_end_of_its_window_a_request_nobody_signed_is_expired_once_with_no_seal() {
    let mut vault = vault();
    name_the_sealer(&mut vault, GOOD);
    let noa = vault.let_in("Noa", Some(home()));
    let request = sent(&mut vault, false, &[("noa", &noa)], 600);
    vault.tick_after(87_100_000);
    vault.ticks(3);
    assert!(vault.open_asks().is_empty(), "the expiry asks nobody");
    let after = shown(&mut vault, request);
    assert_eq!(after.state.status, Status::Expired);
    assert_eq!(words_of(&after), ["drafted", "sent", "expired"], "expired is written once, by the armed job");
    assert!(after.sealed.is_empty());
    let late = SignArgs { request, recipient: reference("noa"), action: SignAction::Review };
    assert_eq!(refused(vault.call_as(&noa.key, verbs::SIGN, &late, home())).word, words::WINDOW_ENDED);
}

#[test]
fn esign_void_before_the_last_signature_ends_the_request_and_no_seal_runs() {
    let mut vault = vault();
    name_the_sealer(&mut vault, GOOD);
    let (mia, noa) = (vault.let_in("Mia", Some(home())), vault.let_in("Noa", Some(home())));
    let request = sent(&mut vault, false, &[("mia", &mia), ("noa", &noa)], 3_600);
    signs(&mut vault, &mia, request, "mia");
    let voided: RequestState = vault.owner(verbs::VOID, &VoidArgs { request, reason: "the tenant withdrew".to_string() }, home());
    assert_eq!(voided.status, Status::Voided);
    let late = SignArgs { request, recipient: reference("noa"), action: SignAction::Review };
    assert_eq!(refused(vault.call_as(&noa.key, verbs::SIGN, &late, home())).word, words::REQUEST_ENDED);
    vault.ticks(4);
    let after = shown(&mut vault, request);
    assert_eq!(after.state.status, Status::Voided);
    assert!(after.sealed.is_empty(), "no seal runs for a voided request");
}

#[test]
fn after_a_close_a_reopen_and_a_tick_a_request_signed_before_the_close_is_sealed_once() {
    let mut vault = vault();
    name_the_sealer(&mut vault, GOOD);
    let mia = vault.let_in("Mia", Some(home()));
    let request = sent(&mut vault, false, &[("mia", &mia)], 3_600);
    signs(&mut vault, &mia, request, "mia");
    vault.close();
    vault.reopen();
    vault.ticks(4);
    vault.close();
    vault.reopen();
    vault.ticks(4);
    let after = shown(&mut vault, request);
    assert_eq!(after.state.status, Status::Completed);
    assert_eq!(words_of(&after).iter().filter(|word| **word == "completed").count(), 1, "sealed once");
    assert_eq!(vault.stored_rows().iter().filter(|(key, _)| key.table == kinds::SEALED).count(), 1, "one sealed copy is stored");
}

#[test]
fn a_member_with_no_esign_read_at_the_requests_place_sees_no_request_recipient_field_or_event() {
    let mut vault = vault();
    let mia = vault.let_in("Mia", Some(home()));
    let request = sent(&mut vault, false, &[("mia", &mia)], 3_600);
    // In the same place without the power: a person who holds no Grant.
    let guest = vault.let_in("Gus", None);
    assert_eq!(refused(vault.call_as(&guest.key, verbs::READ, &RequestRef { request }, home())).word.as_str(), "grant.missing_power");
    assert_eq!(refused(vault.call_as(&guest.key, verbs::LIST, &ListArgs {}, home())).word.as_str(), "grant.missing_power");
    // In another place with the power: the request is not there, and the list is empty.
    let far = vault.let_in("Fay", Some(elsewhere()));
    assert_eq!(refused(vault.call_as(&far.key, verbs::READ, &RequestRef { request }, elsewhere())).word, words::NO_SUCH_REQUEST);
    let listed: Listed = vault.done_by(Some(far.key), verbs::LIST, &ListArgs {}, elsewhere());
    assert!(listed.requests.is_empty());
    let step = SignArgs { request, recipient: reference("mia"), action: SignAction::Load };
    assert_eq!(refused(vault.call_as(&far.key, verbs::SIGN, &step, elsewhere())).word, words::NO_SUCH_REQUEST);
    // The member of the request's own place reads it.
    let listed: Listed = vault.done_by(Some(mia.key), verbs::LIST, &ListArgs {}, home());
    assert_eq!(listed.requests.len(), 1);
}

#[test]
fn erase_the_request_its_events_items_and_sealed_copies_are_gone_in_the_erases_commit_with_the_body_switched_off() {
    let mut vault = vault();
    name_the_sealer(&mut vault, GOOD);
    let mia = vault.let_in("Mia", Some(home()));
    let request = sent(&mut vault, false, &[("mia", &mia)], 3_600);
    signs(&mut vault, &mia, request, "mia");
    vault.ticks(4);
    assert_eq!(shown(&mut vault, request).state.status, Status::Completed);
    // Where the words and the bytes sit before the erase.
    let holding = vault.tables_holding(TITLE.as_bytes());
    assert_eq!(holding, ["esign.event (esign.event)"], "the request's words stand in its events and nowhere else");
    assert!(!vault.large_bytes_holding(b"orchard cottage lease").is_empty(), "the frozen item and its sealed copy are stored");
    vault.reopen();
    let switch = |vault: &mut Vault, verb: Name| done(vault.owner_answer(verb.clone(), &pack_e_sign::PACK, core_vault::log::log_place()), &verb);
    switch(&mut vault, core_pack::verbs::SWITCH_OFF);
    vault.erase(&RowKey::by_id(kinds::REQUEST, request), home());
    vault.ticks_and_refusals(4);
    assert!(vault.tables_holding(TITLE.as_bytes()).is_empty(), "no row holds the request's words");
    assert!(vault.large_bytes_holding(b"orchard cottage lease").is_empty(), "no stored large bytes hold the item or its sealed copy");
    let left: Vec<String> = vault.stored_rows().into_iter().filter(|(key, _)| key.table.as_str().starts_with("esign.")).map(|(key, _)| key.table.as_str().to_string()).collect();
    assert!(left.is_empty(), "no row of the pack's own tables stays: {left:?}");
}
