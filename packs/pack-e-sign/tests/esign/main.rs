//! The e-sign pack in a real, rooted vault through the base host and the Gate: install, call and tick only. Each
//! sentence of the pack's gate that this build reaches is one test, named as the sentence; the port `esign.seal`
//! is filled by the test filler `stand_sealer`.

mod ceremony;
mod draft_and_send;
mod event_records;
mod nested_caller;
mod seal_work;
mod stand_sealer;

use core_gate::types::CallAnswer;
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::Holder;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{BlobHash, RowKey};
use pack_e_sign::forms::*;
use pack_e_sign::request_forms::*;
use pack_e_sign::seal_port::{SealVerdict, VerifyAnswer};
use pack_e_sign::{declaration, keys, kinds, verbs, words};
use proofs_host::{Build, LetIn, Vault, done, refused};
use stand_sealer::{Calls, Mode, PAGE_BREAK, SEAL_MARK, sealer};

const TEST: Purpose = Purpose::new("esign.real_vault_test");
/// The title of every test request: looked for in every stored row before and after an erase.
const TITLE: &str = "Lease of the orchard cottage";
/// The frozen bytes of the one item: looked for in the stored large bytes.
const ORIGINAL: &[u8] = b"%PDF-1.7 stand-in original of the orchard cottage lease";
const GOOD: &str = "stand-sealer";
const DOWN: &str = "stand-sealer-down";
const NO_ORGAN: &str = "stand-sealer-no-organ";

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home"]))
}

fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"elsewhere"]))
}

fn reference(label: &str) -> String {
    Id::of(TEST, &[label.as_bytes()]).to_hex()
}

/// The build of every test vault: the pack and the test fillers, with the declarations to install.
fn build() -> (Build, Vec<core_pack_api::Declaration>) {
    let (good, good_body) = sealer(GOOD, Mode::Seals);
    let (down, down_body) = sealer(DOWN, Mode::Unavailable);
    let (absent, absent_body) = sealer(NO_ORGAN, Mode::OrganNotHere);
    let build = Build::default().with_pack(declaration(), pack_e_sign::body()).with_pack(good.clone(), good_body).with_pack(down.clone(), down_body).with_pack(absent.clone(), absent_body);
    (build, vec![declaration(), good, down, absent])
}

/// A rooted vault of `build`, each pack installed with the core's verb and one tick.
fn installed(build: Build, declarations: &[core_pack_api::Declaration]) -> Vault {
    let mut vault = Vault::open(build);
    for declaration in declarations {
        vault.install(declaration);
    }
    vault
}

/// The name of the one filler of [`vault_sealed_by`].
const UNDER_TEST: &str = "stand-sealer-under-test";

/// A rooted vault with the pack and ONE test filler that answers as `mode` says, named in the Setting; and what
/// that filler was asked, counted on its side.
fn vault_sealed_by(mode: Mode) -> (Vault, Calls) {
    let (filler, body) = sealer(UNDER_TEST, mode);
    let calls = body.calls.clone();
    let mut vault = installed(Build::default().with_pack(declaration(), pack_e_sign::body()).with_pack(filler.clone(), body), &[declaration(), filler]);
    name_the_sealer(&mut vault, UNDER_TEST);
    (vault, calls)
}

/// A rooted vault with the pack and the test fillers.
fn vault() -> Vault {
    let (build, declarations) = build();
    installed(build, &declarations)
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
        items: Vec::new(),
        recipients: recipients.collect(),
        fields: fields.collect(),
        full_trail_appendix: false,
        lifecycle: None,
    }
}

/// The Owner drafts and sends a request for these signers.
fn sent(vault: &mut Vault, sequential: bool, signers: &[(&str, &LetIn)], window: u64) -> Id {
    let document = document(vault, sequential, signers, window);
    send_document(vault, document)
}

fn send_document(vault: &mut Vault, document: EsignDocument) -> Id {
    let args = DraftArgs { document, originals: vec![Original::Pdf(ORIGINAL.to_vec())] };
    let drafted: RequestState = vault.owner(verbs::DRAFT, &args, home());
    assert_eq!(drafted.status, Status::Draft);
    let (answer, receipt) = done(vault.owner_answer(verbs::SEND, &RequestRef { request: drafted.request }, home()), &verbs::SEND);
    let state: RequestState = proofs_host::decode(&answer);
    assert!(matches!(state.status, Status::Pending | Status::AwaitingSeal), "a sent request waits for its signers or its seal: {state:?}");
    assert_eq!(receipt.word, Some(Name::new("esign.frozen")), "the receipt of a write ends in the word of the event it wrote");
    drafted.request
}

/// What the signer was shown before a review: the signer READS the frozen item (`esign.item.read`) and hands in
/// the hash of the bytes that came back, their own field and the version of the rules' text.
fn shown_to(vault: &mut Vault, who: &LetIn, request: Id, label: &str) -> ReviewShown {
    let seen: RequestShown = vault.done_by(Some(who.key), verbs::READ, &RequestRef { request }, home());
    let read: Vec<u8> = done(vault.call_as(&who.key, verbs::ITEM_READ, &ItemRange { request, item: 0, from: 0, len: seen.document.items[0].len }, home()), &verbs::ITEM_READ).0;
    ReviewShown { item_sha256: vec![BlobHash::of(&read).0], fields: vec![reference(&format!("{label}/place"))], disclosure_version: pack_e_sign::disclosure_version(), values_sha256: values_shown(&seen, label) }
}

/// The hash of the values the read showed this recipient: their own, by field id.
fn values_shown(seen: &RequestShown, label: &str) -> [u8; 32] {
    pack_e_sign::values_hash(&seen.values.iter().filter(|row| row.recipient == reference(label)).map(|row| (row.field.clone(), row.value.clone())).collect())
}

/// The arguments of one step; a review hands in what the signer was shown.
fn step_args(vault: &mut Vault, who: &LetIn, request: Id, label: &str, action: SignAction) -> SignArgs {
    let shown = matches!(action, SignAction::Review).then(|| shown_to(vault, who, request, label));
    SignArgs { request, recipient: reference(label), action, shown, next: None }
}

fn step(vault: &mut Vault, who: &LetIn, request: Id, label: &str, action: SignAction) -> SignOutput {
    let args = step_args(vault, who, request, label, action);
    vault.done_by(Some(who.key), verbs::SIGN, &args, home())
}

const YES: SignAction = SignAction::Complete { stated_yes: true };

/// The whole ceremony of one signer: a field saved, the review of what was read, the stated yes.
fn signs(vault: &mut Vault, who: &LetIn, request: Id, label: &str) -> SignOutput {
    let saved = SignAction::SaveField { field: reference(&format!("{label}/place")), value: FieldValue::Text("Orchard Lane".to_string()) };
    assert_eq!(step(vault, who, request, label, saved).step, Step::Page);
    assert_eq!(step(vault, who, request, label, SignAction::Review).step, Step::Page);
    step(vault, who, request, label, YES)
}

/// A rooted vault with the pack, the test fillers and the test pack that calls a verb of e-sign it is handed.
fn vault_with_the_nested_caller() -> Vault {
    let (build, mut declarations) = build();
    let (caller, caller_body) = nested_caller::nested_caller();
    declarations.push(caller.clone());
    installed(build.with_pack(caller, caller_body), &declarations)
}

/// `who` (none: the Owner) starts the test pack, and that pack's body calls `verb` with the arguments handed in:
/// the proved actor of the nested call is `who`, and its input is another body's. What the called verb answered.
fn through_the_pack<T: serde::Serialize>(vault: &mut Vault, who: Option<&LetIn>, verb: Name, args: &T) -> nested_caller::Called {
    vault.tick_after(1_000);
    let call = nested_caller::NestedCall { verb, args: postcard::to_allocvec(args).expect("plain data") };
    let answer = match who {
        Some(person) => vault.call_as(&person.key, nested_caller::CALL, &call, home()),
        None => vault.owner_answer(nested_caller::CALL, &call, home()),
    };
    vault.done_or_confirmed(answer, &nested_caller::CALL);
    let called: Vec<nested_caller::Called> = vault.rows_of(&nested_caller::TABLE_CALLED);
    vault.reopen();
    called.last().cloned().expect("the test pack kept its call")
}

fn shown(vault: &mut Vault, request: Id) -> RequestShown {
    vault.owner(verbs::READ, &RequestRef { request }, home())
}

fn words_of(shown: &RequestShown) -> Vec<&'static str> {
    shown.events.iter().map(|row| row.event.receipt_word()).collect()
}

#[test]
fn the_seal_through_the_port_the_sealed_version_completed_and_the_newer_status_are_one_commit_with_no_ask() {
    let (mut vault, calls) = vault_sealed_by(Mode::Seals);
    let signer_a = vault.let_in("signer-a", Some(home()));
    let request = sent(&mut vault, false, &[("signer-a", &signer_a)], 3_600);
    let signed = signs(&mut vault, &signer_a, request, "signer-a");
    assert_eq!((signed.step, signed.state.status), (Step::AwaitingSeal, Status::AwaitingSeal), "the seal is owed, not written inline");
    assert!(shown(&mut vault, request).sealed.is_empty());
    let ticked = vault.ticks(4);
    // ONE act wrote all three: its receipt names the sealed copy's row, the event's record with its place in the
    // chain, and the request's row with the newer status. One receipt is one commit.
    let [completed] = ticked.iter().filter(|receipt| receipt.word == Some(Name::new("esign.completed"))).collect::<Vec<_>>()[..] else { panic!("the seal's own act ends in completed, once: {ticked:?}") };
    let wrote: std::collections::BTreeSet<&str> = completed.changed.iter().map(|key| key.table.as_str()).collect();
    for table in ["esign.sealed", "memory.record", "esign.event_ref", "esign.request"] {
        assert!(wrote.contains(table), "the one commit of the seal wrote a row of {table}: {wrote:?}");
    }
    assert!(completed.changed.contains(&RowKey::by_id(kinds::REQUEST, request)));
    assert_eq!(calls.seals(), 1, "the filler was asked for one seal");
    assert!(vault.open_asks().is_empty(), "the seal asks nobody");
    let after = shown(&mut vault, request);
    assert_eq!(after.state.status, Status::Completed);
    assert_eq!(words_of(&after), ["drafted", "frozen", "viewed", "field_saved", "reviewed", "signed", "completed"]);
    let [copy] = after.sealed.as_slice() else { panic!("one sealed copy of the one item: {:?}", after.sealed) };
    // The sealed version stands beside the original: it begins with the frozen bytes and none is written over.
    let bytes: Vec<u8> = done(vault.owner_answer(verbs::SEALED_READ, &SealedRange { request, item: 0, event: None, from: 0, len: copy.len }, home()), &verbs::SEALED_READ).0;
    assert!(bytes.starts_with(ORIGINAL) && bytes[ORIGINAL.len()..].starts_with(SEAL_MARK));
    // The row, the event and the status were one commit: the event's sequence is the row's count less one.
    assert_eq!(after.state.events, 7);
    let verified: VerifyAnswer = vault.owner(verbs::VERIFY, &ItemRef { request, item: 0, event: None }, home());
    assert!(matches!(verified, VerifyAnswer::Verified(report) if report.verdict == SealVerdict::Passed));
}

#[test]
fn with_a_filler_that_fails_the_request_stays_signed_and_waiting_for_a_seal_and_the_work_is_tried_again() {
    let (mut vault, calls) = vault_sealed_by(Mode::FailsOnce);
    let signer_a = vault.let_in("signer-a", Some(home()));
    let request = sent(&mut vault, false, &[("signer-a", &signer_a)], 3_600);
    signs(&mut vault, &signer_a, request, "signer-a");
    vault.ticks_and_refusals(3);
    let waiting = shown(&mut vault, request);
    assert_eq!(waiting.state.status, Status::AwaitingSeal, "a sealer that cannot work completes nothing");
    assert!(waiting.sealed.is_empty());
    assert_eq!(calls.seals(), 1, "the filler was asked once, and could not");
    // The SAME filler is asked again after the wait, by the same owed work, and seals once.
    vault.tick_after(20_000);
    vault.ticks_and_refusals(3);
    let after = shown(&mut vault, request);
    assert_eq!(after.state.status, Status::Completed);
    assert_eq!(after.sealed.len(), 1);
    assert_eq!(words_of(&after).iter().filter(|word| **word == "completed").count(), 1);
    assert_eq!(calls.seals(), 2, "one failed try and one that sealed");
    assert_eq!(calls.operations()[0], calls.operations()[1], "the try after the failure asks for the same seal");
}

#[test]
fn with_no_filler_it_is_not_completed_and_esign_verify_ends_in_esign_no_sealer_here() {
    let mut vault = vault();
    let signer_a = vault.let_in("signer-a", Some(home()));
    let request = sent(&mut vault, false, &[("signer-a", &signer_a)], 3_600);
    signs(&mut vault, &signer_a, request, "signer-a");
    vault.ticks_and_refusals(3);
    assert_eq!(shown(&mut vault, request).state.status, Status::AwaitingSeal);
    let verify = refused(vault.owner_answer(verbs::VERIFY, &ItemRef { request, item: 0, event: None }, home()));
    assert_eq!(verify.word, words::NO_SEALER_HERE);
}

#[test]
fn two_signers_in_order_a_signer_out_of_turn_gets_esign_not_your_turn_and_after_the_window_esign_window_ended() {
    let mut vault = vault();
    name_the_sealer(&mut vault, GOOD);
    let (signer_a, signer_b) = (vault.let_in("signer-a", Some(home())), vault.let_in("signer-b", Some(home())));
    let request = sent(&mut vault, true, &[("signer-a", &signer_a), ("signer-b", &signer_b)], 600);
    let early = SignArgs { request, recipient: reference("signer-b"), action: SignAction::Review, shown: None, next: None };
    assert_eq!(refused(vault.call_as(&signer_b.key, verbs::SIGN, &early, home())).word, words::NOT_YOUR_TURN);
    assert_eq!(words_of(&shown(&mut vault, request)), ["drafted", "frozen"], "a signer out of turn writes nothing, not even viewed");
    // The first signer is not the second: the recipient names the person who may act for it.
    let as_noa = SignArgs { request, recipient: reference("signer-b"), action: SignAction::Load, shown: None, next: None };
    assert_eq!(refused(vault.call_as(&signer_a.key, verbs::SIGN, &as_noa, home())).word, words::NO_SUCH_REQUEST, "the same word as for a request that does not stand");
    assert_eq!(signs(&mut vault, &signer_a, request, "signer-a").state.status, Status::Pending, "the second signer's turn came");
    // The second signer's window ends before they act: the deadline armed for that window writes "expired" once, with their id.
    vault.tick_after(601_000);
    vault.ticks(3);
    let late = SignArgs { request, recipient: reference("signer-b"), action: SignAction::Review, shown: None, next: None };
    assert_eq!(refused(vault.call_as(&signer_b.key, verbs::SIGN, &late, home())).word, words::WINDOW_ENDED);
    // The old rule, kept: a request past a window is the expiry's, and an extend does not open it again.
    let extend = refused(vault.owner_answer(verbs::EXTEND, &ExtendArgs { request, expires_at: vault.now() / 1_000 + 200_000 }, home()));
    assert_eq!((extend.word, extend.why.as_str()), (words::REQUEST_INVALID, "signing window cannot be extended"));
    let after = shown(&mut vault, request);
    assert_eq!(after.state.status, Status::Expired);
    let expiries: Vec<&EsignEvent> = after.events.iter().map(|row| &row.event).filter(|event| matches!(event, EsignEvent::Expired { .. })).collect();
    assert_eq!(expiries, [&EsignEvent::Expired { recipient: Some(reference("signer-b")) }]);
    assert!(after.sealed.is_empty() && vault.open_asks().is_empty());
}

#[test]
fn esign_extend_before_the_window_ends_moves_it_and_the_signer_signs_after_the_first_end() {
    let mut vault = vault();
    name_the_sealer(&mut vault, GOOD);
    let signer_b = vault.let_in("signer-b", Some(home()));
    let request = sent(&mut vault, false, &[("signer-b", &signer_b)], 600);
    let extended: RequestState = vault.owner(verbs::EXTEND, &ExtendArgs { request, expires_at: vault.now() / 1_000 + 200_000 }, home());
    assert_eq!(extended.status, Status::Pending);
    // Past the first end of the window and of the request (a day after it): nothing expired, and the signer signs.
    vault.tick_after(100_000_000);
    assert_eq!(shown(&mut vault, request).state.status, Status::Pending, "the expiry armed for the first end did not fire");
    assert_eq!(signs(&mut vault, &signer_b, request, "signer-b").state.status, Status::AwaitingSeal);
    vault.ticks(4);
    assert_eq!(shown(&mut vault, request).state.status, Status::Completed);
}

#[test]
fn at_the_end_of_its_window_a_request_nobody_signed_is_expired_once_with_no_seal() {
    let mut vault = vault();
    name_the_sealer(&mut vault, GOOD);
    let signer_b = vault.let_in("signer-b", Some(home()));
    let request = sent(&mut vault, false, &[("signer-b", &signer_b)], 600);
    // Not before the end of the window; at it, once.
    vault.tick_after(500_000);
    assert_eq!(shown(&mut vault, request).state.status, Status::Pending);
    vault.tick_after(101_000);
    vault.ticks(3);
    vault.tick_after(87_000_000);
    vault.ticks(3);
    assert!(vault.open_asks().is_empty(), "the expiry asks nobody");
    let after = shown(&mut vault, request);
    assert_eq!(after.state.status, Status::Expired);
    assert_eq!(words_of(&after), ["drafted", "frozen", "expired"], "expired is written once, by the armed job");
    assert!(after.sealed.is_empty());
    let late = SignArgs { request, recipient: reference("signer-b"), action: SignAction::Review, shown: None, next: None };
    assert_eq!(refused(vault.call_as(&signer_b.key, verbs::SIGN, &late, home())).word, words::WINDOW_ENDED);
}

#[test]
fn esign_void_before_the_last_signature_ends_the_request_and_no_seal_runs() {
    let (mut vault, calls) = vault_sealed_by(Mode::Seals);
    let (signer_a, signer_b) = (vault.let_in("signer-a", Some(home())), vault.let_in("signer-b", Some(home())));
    let request = sent(&mut vault, false, &[("signer-a", &signer_a), ("signer-b", &signer_b)], 3_600);
    signs(&mut vault, &signer_a, request, "signer-a");
    let voided: RequestState = vault.owner(verbs::VOID, &VoidArgs { request, reason: "the tenant withdrew".to_string() }, home());
    assert_eq!(voided.status, Status::Voided);
    // An ended request answers its status: no edit and no sign act lands.
    let late = step(&mut vault, &signer_b, request, "signer-b", SignAction::Review);
    assert_eq!((late.step, late.state.status), (Step::Ended, Status::Voided));
    vault.ticks(4);
    let after = shown(&mut vault, request);
    assert_eq!(after.state.status, Status::Voided);
    assert!(!words_of(&after).contains(&"completed") && words_of(&after).iter().filter(|word| **word == "reviewed").count() == 1, "only the review before the void stands: {:?}", words_of(&after));
    assert!(after.sealed.is_empty(), "no seal runs for a voided request");
    assert_eq!(calls.seals(), 0, "the filler was asked for no seal");
}

#[test]
fn after_a_close_a_reopen_and_a_tick_a_request_signed_before_the_close_is_sealed_once() {
    let (mut vault, calls) = vault_sealed_by(Mode::Seals);
    let signer_a = vault.let_in("signer-a", Some(home()));
    let request = sent(&mut vault, false, &[("signer-a", &signer_a)], 3_600);
    signs(&mut vault, &signer_a, request, "signer-a");
    vault.close();
    vault.reopen();
    vault.ticks(4);
    vault.close();
    vault.reopen();
    vault.ticks(4);
    let after = shown(&mut vault, request);
    assert_eq!(after.state.status, Status::Completed);
    assert_eq!(words_of(&after).iter().filter(|word| **word == "completed").count(), 1, "sealed once");
    assert_eq!(calls.seals(), 1, "the filler was asked for one seal, before and after the reopen");
    assert_eq!(vault.stored_rows().iter().filter(|(key, _)| key.table == kinds::SEALED).count(), 1, "one sealed copy is stored");
}

#[test]
fn a_member_with_no_esign_read_at_the_requests_place_sees_no_request_recipient_field_or_event() {
    let mut vault = vault();
    let signer_a = vault.let_in("signer-a", Some(home()));
    let request = sent(&mut vault, false, &[("signer-a", &signer_a)], 3_600);
    // In the same place without the power: a person who holds no Grant.
    let guest = vault.let_in("guest-a", None);
    assert_eq!(refused(vault.call_as(&guest.key, verbs::READ, &RequestRef { request }, home())).word.as_str(), "grant.missing_power");
    assert_eq!(refused(vault.call_as(&guest.key, verbs::LIST, &ListArgs {}, home())).word.as_str(), "grant.missing_power");
    // In another place with the power: the request is not there, and the list is empty.
    let far = vault.let_in("reader-far", Some(elsewhere()));
    assert_eq!(refused(vault.call_as(&far.key, verbs::READ, &RequestRef { request }, elsewhere())).word, words::NO_SUCH_REQUEST);
    let listed: Listed = vault.done_by(Some(far.key), verbs::LIST, &ListArgs {}, elsewhere());
    assert!(listed.requests.is_empty());
    let step = SignArgs { request, recipient: reference("signer-a"), action: SignAction::Load, shown: None, next: None };
    assert_eq!(refused(vault.call_as(&far.key, verbs::SIGN, &step, elsewhere())).word, words::NO_SUCH_REQUEST);
    // The member of the request's own place reads it.
    let listed: Listed = vault.done_by(Some(signer_a.key), verbs::LIST, &ListArgs {}, home());
    assert_eq!(listed.requests.len(), 1);
}

#[test]
fn erase_the_request_its_events_items_and_sealed_copies_are_gone_in_the_erases_commit_with_the_body_switched_off() {
    let mut vault = vault();
    name_the_sealer(&mut vault, GOOD);
    let signer_a = vault.let_in("signer-a", Some(home()));
    let request = sent(&mut vault, false, &[("signer-a", &signer_a)], 3_600);
    let image = SignatureArgs { request, recipient: reference("signer-a"), image: png() };
    done(vault.call_as(&signer_a.key, verbs::SIGNATURE_PUT, &image, home()), &verbs::SIGNATURE_PUT);
    signs(&mut vault, &signer_a, request, "signer-a");
    vault.ticks(4);
    assert_eq!(shown(&mut vault, request).state.status, Status::Completed);
    // Where the words and the bytes sit before the erase: a row stands in each of the pack's five tables.
    let tables: std::collections::BTreeSet<String> = vault.stored_rows().into_iter().map(|(key, _)| key.table.as_str().to_string()).filter(|table| table.starts_with("esign.")).collect();
    assert_eq!(tables.into_iter().collect::<Vec<_>>(), ["esign.event_ref", "esign.item", "esign.request", "esign.sealed", "esign.signature_image"]);
    vault.reopen();
    let holding: std::collections::BTreeSet<String> = vault.tables_holding(TITLE.as_bytes()).into_iter().collect();
    assert_eq!(holding.into_iter().collect::<Vec<_>>(), ["memory.record (esign.event)"], "the request's words stand in its events, which are records of Memory's, and nowhere else");
    assert!(!vault.large_bytes_holding(b"orchard cottage lease").is_empty(), "the frozen item and its sealed copy are stored");
    vault.reopen();
    let switch = |vault: &mut Vault, verb: Name| done(vault.owner_answer(verb.clone(), &pack_e_sign::PACK, core_vault::log::log_place()), &verb);
    switch(&mut vault, core_pack::verbs::SWITCH_OFF);
    vault.erase(&RowKey::by_id(kinds::REQUEST, request), home());
    vault.ticks_and_refusals(4);
    assert!(vault.tables_holding(TITLE.as_bytes()).is_empty(), "no row holds the request's words");
    assert!(vault.large_bytes_holding(b"orchard cottage lease").is_empty(), "no stored large bytes hold the item or its sealed copy");
    let left: Vec<String> = vault.stored_rows().into_iter().filter(|(key, row)| key.table.as_str().starts_with("esign.") || row.kind.as_str().starts_with("esign.")).map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect();
    assert!(left.is_empty(), "no row of the pack's own tables and no record of its kind stays: {left:?}");
}

#[test]
fn esign_send_by_a_member_is_held_as_an_outbound_send_until_admitted_then_the_version_is_fixed_and_nothing_is_called_sent() {
    let mut vault = vault();
    let signer_a = vault.let_in("signer-a", Some(home()));
    // `esign.send` is given by name: a member's role does not hold it.
    let args = DraftArgs { document: document(&vault, false, &[("signer-a", &signer_a)], 3_600), originals: vec![Original::Pdf(ORIGINAL.to_vec())] };
    let drafted: RequestState = vault.done_by(Some(signer_a.key), verbs::DRAFT, &args, home());
    let request = RequestRef { request: drafted.request };
    assert_eq!(refused(vault.call_as(&signer_a.key, verbs::SEND, &request, home())).word.as_str(), "grant.missing_power");
    vault.give(Holder::person(signer_a.person.0), None, &[verbs::SEND], Reach::Vault);
    let held = vault.call_as(&signer_a.key, verbs::SEND, &request, home());
    assert!(matches!(held, CallAnswer::Held { .. }), "a member's send waits for the Owner: {held:?}");
    let before = shown(&mut vault, drafted.request);
    assert_eq!((before.state.status, words_of(&before)), (Status::Draft, vec!["drafted"]), "nothing is written while the send is held");
    vault.done_or_confirmed(held, &verbs::SEND);
    let after = shown(&mut vault, drafted.request);
    assert_eq!((after.state.status, words_of(&after)), (Status::Pending, vec!["drafted", "frozen"]));
    let rows: Vec<RequestRow> = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::REQUEST).filter_map(|(_, row)| row.read_in_form().ok()).collect();
    let [row] = rows.as_slice() else { panic!("one request row: {rows:?}") };
    assert_eq!(row.frozen, [BlobHash::of(ORIGINAL).0], "the version is fixed: its hash is in the request");
}

/// One step of an agent: the Gate holds an agent's write for a person, the Owner says yes, and the ticks run it.
/// The words the ticks refused with.
fn agent_step(vault: &mut Vault, who: &LetIn, request: Id, label: &str, action: SignAction) -> Vec<String> {
    let args = step_args(vault, who, request, label, action);
    let answer = vault.call_as(&who.key, verbs::SIGN, &args, home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "an agent's sign act asks a human: {answer:?}");
    vault.confirm_every_open_ask().1.into_iter().map(|refusal| refusal.word.as_str().to_string()).collect()
}

#[test]
fn an_agents_esign_sign_ends_in_an_ask_to_a_human_and_with_the_dial_closed_in_esign_needs_a_human() {
    let mut vault = vault();
    let agent = vault.let_in_agent("agent-a", Some(home()));
    let request = sent(&mut vault, false, &[("agent-a", &agent)], 3_600);
    let saved = SignAction::SaveField { field: reference("agent-a/place"), value: FieldValue::Text("Orchard Lane".to_string()) };
    assert!(agent_step(&mut vault, &agent, request, "agent-a", saved.clone()).is_empty());
    assert!(agent_step(&mut vault, &agent, request, "agent-a", SignAction::Review).is_empty());
    // An agent's act is never "viewed" (the old fix 7855): its access is proven, and the chain says so.
    assert_eq!(words_of(&shown(&mut vault, request)), ["drafted", "frozen", "access_verified", "field_saved", "reviewed"]);
    // The dial is closed: the yes to the Gate's ask does not make the agent's act a person's, and nothing is signed.
    let refused_with = agent_step(&mut vault, &agent, request, "agent-a", YES);
    assert_eq!(refused_with, [words::NEEDS_A_HUMAN.as_str()]);
    assert!(!words_of(&shown(&mut vault, request)).contains(&"signed"), "nothing is signed while the dial is closed");
    // The Owner opens the dial (a risky Setting). That is one half: this request does not open this recipient
    // to an automated sign act, so the agent's act still goes to a human.
    done(vault.set(None, keys::AGENT_MAY_SIGN, Value::Bool(true)), &Name::new("setting.set"));
    assert_eq!(agent_step(&mut vault, &agent, request, "agent-a", YES), [words::NEEDS_A_HUMAN.as_str()]);
    assert!(!words_of(&shown(&mut vault, request)).contains(&"signed"), "the dial alone opens nothing: the request's own rule for the recipient is closed by default");
    // A request whose sender opened this recipient to an automated act, under the open dial: the agent's act
    // lands after the Gate's own ask.
    let mut opened = document(&vault, false, &[("agent-a", &agent)], 3_600);
    opened.recipients[0].automated = true;
    let request = send_document(&mut vault, opened.clone());
    assert!(agent_step(&mut vault, &agent, request, "agent-a", saved.clone()).is_empty());
    assert!(agent_step(&mut vault, &agent, request, "agent-a", SignAction::Review).is_empty());
    assert!(agent_step(&mut vault, &agent, request, "agent-a", YES).is_empty());
    let after = shown(&mut vault, request);
    assert!(words_of(&after).contains(&"signed"));
    assert_eq!(after.state.status, Status::AwaitingSeal);
    // The request's rule alone opens nothing either: with the dial closed again the same kind of request waits.
    done(vault.set(None, keys::AGENT_MAY_SIGN, Value::Bool(false)), &Name::new("setting.set"));
    let request = send_document(&mut vault, opened);
    assert!(agent_step(&mut vault, &agent, request, "agent-a", saved).is_empty());
    assert!(agent_step(&mut vault, &agent, request, "agent-a", SignAction::Review).is_empty());
    assert_eq!(agent_step(&mut vault, &agent, request, "agent-a", YES), [words::NEEDS_A_HUMAN.as_str()]);
}

fn png() -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(3, 2, image::Rgba([10, 20, 30, 255])).write_to(&mut out, image::ImageFormat::Png).expect("a small image encodes");
    out.into_inner()
}

#[test]
fn a_signature_image_is_decoded_written_again_and_bound_to_its_recipient_before_it_is_evidence() {
    let mut vault = vault();
    name_the_sealer(&mut vault, GOOD);
    let (signer_a, signer_b) = (vault.let_in("signer-a", Some(home())), vault.let_in("signer-b", Some(home())));
    let mut document = document(&vault, false, &[("signer-a", &signer_a), ("signer-b", &signer_b)], 3_600);
    for field in &mut document.fields {
        field.meta = FieldMeta::Signature;
    }
    let request = send_document(&mut vault, document);
    let put = |vault: &mut Vault, who: &LetIn, label: &str, image: Vec<u8>| vault.call_as(&who.key, verbs::SIGNATURE_PUT, &SignatureArgs { request, recipient: reference(label), image }, home());
    // Who puts it is judged before a byte is decoded; bytes that are no image are refused by the decoder's own word.
    assert_eq!(refused(put(&mut vault, &signer_b, "signer-a", png())).word, words::NO_SUCH_REQUEST);
    let no_image = refused(put(&mut vault, &signer_a, "signer-a", b"not an image".to_vec()));
    assert_eq!((no_image.word, no_image.why.as_str()), (words::REQUEST_INVALID, "signature image format"));
    let first_image: SignaturePut = proofs_host::decode(&done(put(&mut vault, &signer_a, "signer-a", png()), &verbs::SIGNATURE_PUT).0);
    // The second signer cannot sign with the first signer's image: it is bound to the first.
    let borrowed = SignArgs { request, recipient: reference("signer-b"), action: SignAction::SaveField { field: reference("signer-b/place"), value: FieldValue::Signature { image_ref: first_image.image_ref.clone() } }, shown: None, next: None };
    let not_bound = refused(vault.call_as(&signer_b.key, verbs::SIGN, &borrowed, home()));
    assert_eq!((not_bound.word, not_bound.why.as_str()), (words::REQUEST_INVALID, "signature image is not bound to this recipient"));
    let second_image: SignaturePut = proofs_host::decode(&done(put(&mut vault, &signer_b, "signer-b", png()), &verbs::SIGNATURE_PUT).0);
    assert_ne!(first_image.image_ref, second_image.image_ref, "the same pixels under another recipient are another reference");
    for (who, label, image_ref) in [(&signer_a, "signer-a", first_image.image_ref), (&signer_b, "signer-b", second_image.image_ref)] {
        let saved = SignAction::SaveField { field: reference(&format!("{label}/place")), value: FieldValue::Signature { image_ref } };
        assert_eq!(step(&mut vault, who, request, label, saved).step, Step::Page);
        step(&mut vault, who, request, label, SignAction::Review);
        step(&mut vault, who, request, label, YES);
    }
    vault.ticks(4);
    let after = shown(&mut vault, request);
    assert_eq!(after.state.status, Status::Completed);
    let bytes: Vec<u8> = done(vault.owner_answer(verbs::SEALED_READ, &SealedRange { request, item: 0, event: None, from: 0, len: after.sealed[0].len }, home()), &verbs::SEALED_READ).0;
    let appended = String::from_utf8_lossy(&bytes[ORIGINAL.len()..]).to_string();
    assert!(appended.contains("2 fields, 2 signature images"), "the sealer was handed both images as PNG: {appended}");
}

#[test]
fn a_request_with_only_copies_is_sealed_after_the_send_and_no_signer_is_invented() {
    let mut vault = vault();
    name_the_sealer(&mut vault, GOOD);
    let signer_a = vault.let_in("signer-a", Some(home()));
    let mut document = document(&vault, false, &[("signer-a", &signer_a)], 3_600);
    document.recipients[0].role = RecipientRole::Cc;
    document.fields.clear();
    let request = send_document(&mut vault, document);
    vault.ticks(4);
    let after = shown(&mut vault, request);
    assert_eq!((after.state.status, words_of(&after)), (Status::Completed, vec!["drafted", "frozen", "completed"]));
}

#[test]
fn esign_reseal_adds_a_new_sealed_version_beside_the_older_one_and_none_is_written_over() {
    let mut vault = vault();
    name_the_sealer(&mut vault, GOOD);
    let signer_a = vault.let_in("signer-a", Some(home()));
    let request = sent(&mut vault, false, &[("signer-a", &signer_a)], 3_600);
    // Only a sealed request is sealed again.
    let early = refused(vault.owner_answer(verbs::RESEAL, &RequestRef { request }, home()));
    assert_eq!((early.word, early.why.as_str()), (words::REQUEST_INVALID, "reseal needs owner authorization and a sealed outcome"));
    signs(&mut vault, &signer_a, request, "signer-a");
    vault.ticks(4);
    let [first] = shown(&mut vault, request).sealed.clone().try_into().expect("one sealed copy");
    let read = |vault: &mut Vault, event: Option<u64>, len: u64| -> Vec<u8> { done(vault.owner_answer(verbs::SEALED_READ, &SealedRange { request, item: 0, event, from: 0, len }, home()), &verbs::SEALED_READ).0 };
    let first_bytes = read(&mut vault, None, first.len);
    // The power is an Owner's: no role holds it.
    assert_eq!(refused(vault.call_as(&signer_a.key, verbs::RESEAL, &RequestRef { request }, home())).word.as_str(), "grant.missing_power");
    let asked: RequestState = vault.owner(verbs::RESEAL, &RequestRef { request }, home());
    assert_eq!(asked.status, Status::Completed);
    let twice = refused(vault.owner_answer(verbs::RESEAL, &RequestRef { request }, home()));
    assert_eq!(twice.why, "reseal already pending");
    vault.ticks(4);
    assert!(vault.open_asks().is_empty(), "a reseal asks nobody further");
    let after = shown(&mut vault, request);
    let [older, newer] = after.sealed.clone().try_into().expect("two sealed copies of the one item");
    assert_eq!(older, first, "the older copy's row is as it was");
    assert!(newer.event > older.event && newer.hash != older.hash);
    assert_eq!(read(&mut vault, Some(older.event), older.len), first_bytes, "the older copy's bytes are as they were");
    let newest = read(&mut vault, None, newer.len);
    assert!(newest.starts_with(ORIGINAL) && newest != first_bytes, "the newest copy is made from the frozen original");
    assert_eq!(words_of(&after)[6..], ["completed", "reseal_requested", "completed"]);
}

#[test]
fn a_draft_takes_the_vaults_window_and_its_recipients_and_fields_change_until_it_is_sent() {
    let mut vault = vault();
    let (signer_a, signer_b) = (vault.let_in("signer-a", Some(home())), vault.let_in("signer-b", Some(home())));
    const DAY: u64 = 86_400;
    // A request that names no window is drafted under the vault's: 90 days, and the rules are kept in it.
    let mut unwindowed = document(&vault, false, &[("signer-a", &signer_a)], 3_600);
    unwindowed.expires_at = 0;
    unwindowed.recipients[0].expires_at = 0;
    let draft = |vault: &mut Vault, document: &EsignDocument| -> RequestShown {
        let drafted: RequestState = vault.owner(verbs::DRAFT, &DraftArgs { document: document.clone(), originals: vec![Original::Pdf(ORIGINAL.to_vec())] }, home());
        shown(vault, drafted.request)
    };
    let first = draft(&mut vault, &unwindowed);
    let drafted_at = first.events[0].at;
    assert_eq!((first.document.expires_at, first.document.recipients[0].expires_at), (drafted_at + 90 * DAY, drafted_at + 90 * DAY));
    let rules = first.document.lifecycle.clone().expect("the rules are kept in the request");
    assert_eq!((rules.expiry_after_seconds, rules.first_reminder_after_seconds, rules.repeat_reminder_every_seconds, rules.reminder_cap_seconds), (90 * DAY, 5 * DAY, 2 * DAY, 30 * DAY));
    // The Owner's Setting moves the window of the next draft, and not of the first.
    done(vault.set(None, keys::WINDOW, Value::Int(45)), &Name::new("setting.set"));
    let second = draft(&mut vault, &unwindowed);
    assert_eq!(second.document.expires_at, second.events[0].at + 45 * DAY);
    assert_eq!(shown(&mut vault, first.state.request).document.expires_at, drafted_at + 90 * DAY);
    // A window shorter than the reminder steps refuses no draft: the steps are trimmed to it.
    done(vault.set(None, keys::WINDOW, Value::Int(10)), &Name::new("setting.set"));
    let short = draft(&mut vault, &unwindowed).document.lifecycle.expect("the rules are kept in the request");
    assert_eq!((short.expiry_after_seconds, short.first_reminder_after_seconds, short.repeat_reminder_every_seconds, short.reminder_cap_seconds), (10 * DAY, 5 * DAY, 2 * DAY, 10 * DAY));
    done(vault.set(None, keys::WINDOW, Value::Int(3)), &Name::new("setting.set"));
    let shorter = draft(&mut vault, &unwindowed).document.lifecycle.expect("the rules are kept in the request");
    assert_eq!((shorter.expiry_after_seconds, shorter.first_reminder_after_seconds, shorter.reminder_cap_seconds), (3 * DAY, 3 * DAY, 3 * DAY));
    // A caller's own deadline never passes the Setting: a later one is cut to the window, at the draft and at an extend.
    let mut far = unwindowed.clone();
    far.expires_at = vault.now() / 1_000 + 400 * DAY;
    far.recipients[0].expires_at = far.expires_at;
    let cut = draft(&mut vault, &far);
    let cut_at = cut.events[0].at;
    assert_eq!((cut.document.expires_at, cut.document.recipients[0].expires_at), (cut_at + 3 * DAY, cut_at + 3 * DAY));
    let _: RequestState = vault.owner(verbs::SEND, &RequestRef { request: cut.state.request }, home());
    // A day later (a window moves only later, by the old rule): the extend asks for far more than the Setting gives.
    vault.tick_after(86_400_000);
    let _: RequestState = vault.owner(verbs::EXTEND, &ExtendArgs { request: cut.state.request, expires_at: vault.now() / 1_000 + 400 * DAY }, home());
    let extended = shown(&mut vault, cut.state.request);
    let moved = extended.events.last().expect("the extend's event").at;
    assert_eq!(extended.document.expires_at.max(extended.recipients[0].1.expires_at), moved + 3 * DAY, "an extend moves the window no further than the Setting");
    // The recipients of a draft are set whole, then its fields; a sent request is frozen.
    let request = first.state.request;
    let both = document(&vault, false, &[("signer-a", &signer_a), ("signer-b", &signer_b)], 3_600);
    let _: RequestState = vault.owner(verbs::RECIPIENTS_SET, &RecipientsArgs { request, recipients: both.recipients.clone() }, home());
    let _: RequestState = vault.owner(verbs::FIELDS_PLACE, &FieldsArgs { request, fields: both.fields.clone() }, home());
    let placed = shown(&mut vault, request);
    assert_eq!((placed.document.recipients.len(), placed.document.fields.len(), placed.state.status), (2, 2, Status::Draft));
    assert_eq!(placed.document.lifecycle, Some(rules), "the draft keeps the rules it was drafted under");
    let _: RequestState = vault.owner(verbs::SEND, &RequestRef { request }, home());
    for answer in [vault.owner_answer(verbs::RECIPIENTS_SET, &RecipientsArgs { request, recipients: both.recipients }, home()), vault.owner_answer(verbs::FIELDS_PLACE, &FieldsArgs { request, fields: both.fields }, home())] {
        let frozen = refused(answer);
        assert_eq!((frozen.word, frozen.why.as_str()), (words::REQUEST_INVALID, "sent content is frozen"));
    }
    // A draft is discarded with everything under it; a sent request is not.
    let discard = vault.owner_answer(verbs::DRAFT_DISCARD, &RequestRef { request: second.state.request }, home());
    vault.done_or_confirmed(discard, &verbs::DRAFT_DISCARD);
    assert_eq!(refused(vault.owner_answer(verbs::READ, &RequestRef { request: second.state.request }, home())).word, words::NO_SUCH_REQUEST);
    assert_eq!(refused(vault.owner_answer(verbs::DRAFT_DISCARD, &RequestRef { request }, home())).word, words::REQUEST_ENDED);
}

#[test]
fn a_field_on_a_page_its_item_lacks_is_refused_before_anything_is_written() {
    let mut vault = vault();
    name_the_sealer(&mut vault, GOOD);
    let signer_a = vault.let_in("signer-a", Some(home()));
    let mut on_page_two = document(&vault, false, &[("signer-a", &signer_a)], 3_600);
    on_page_two.fields[0].geometry.page = 2;
    let one_page = DraftArgs { document: on_page_two.clone(), originals: vec![Original::Pdf(ORIGINAL.to_vec())] };
    let lacks = refused(vault.owner_answer(verbs::DRAFT, &one_page, home()));
    assert_eq!((lacks.word, lacks.why.as_str()), (words::REQUEST_INVALID, "a field names a page its item lacks"));
    let listed: Listed = vault.owner(verbs::LIST, &ListArgs {}, home());
    assert!(listed.requests.is_empty(), "the refused draft wrote nothing");
    // The same fields on an item of two pages are taken; a field moved to a third page is not.
    let two_pages = [ORIGINAL, &[PAGE_BREAK], b"second page"].concat();
    let drafted: RequestState = vault.owner(verbs::DRAFT, &DraftArgs { document: on_page_two.clone(), originals: vec![Original::Pdf(two_pages)] }, home());
    let mut fields = on_page_two.fields.clone();
    fields[0].geometry.page = 3;
    let moved = refused(vault.owner_answer(verbs::FIELDS_PLACE, &FieldsArgs { request: drafted.request, fields }, home()));
    assert_eq!(moved.why, "a field names a page its item lacks");
    assert_eq!(shown(&mut vault, drafted.request).document.fields[0].geometry.page, 2);
    // A sealer named in the Setting that does not fill the port here is said so, not passed over.
    name_the_sealer(&mut vault, "no-such-sealer");
    assert_eq!(refused(vault.owner_answer(verbs::SEND, &RequestRef { request: drafted.request }, home())).word, words::NO_SEALER_HERE);
}

#[test]
fn a_decline_owes_the_seal_and_rejected_is_written_only_with_a_sealed_copy_that_verified() {
    let mut vault = vault();
    name_the_sealer(&mut vault, DOWN);
    let (signer_a, signer_b) = (vault.let_in("signer-a", Some(home())), vault.let_in("signer-b", Some(home())));
    let request = sent(&mut vault, false, &[("signer-a", &signer_a), ("signer-b", &signer_b)], 3_600);
    let declined = step(&mut vault, &signer_a, request, "signer-a", SignAction::Decline { reason: "the rent is not the rent we agreed".to_string() });
    assert_eq!((declined.step, declined.state.status), (Step::AwaitingSeal, Status::AwaitingSeal));
    // The other signer no longer signs, and nothing says "rejected" while no sealed copy verified.
    assert_eq!(step(&mut vault, &signer_b, request, "signer-b", SignAction::Review).step, Step::AwaitingSeal);
    vault.ticks_and_refusals(3);
    assert_eq!(shown(&mut vault, request).state.status, Status::AwaitingSeal);
    name_the_sealer(&mut vault, GOOD);
    vault.tick_after(20_000);
    vault.ticks_and_refusals(3);
    let after = shown(&mut vault, request);
    assert_eq!(after.state.status, Status::Rejected);
    assert_eq!(words_of(&after)[2..], ["viewed", "declined", "viewed", "rejected"]);
    assert!(after.sealed.len() == 1 && after.sealed[0].rejected, "the sealed copy of a declined request says so");
}

#[test]
fn against_a_filler_whose_organ_does_not_run_a_draft_with_fields_is_refused_by_the_fillers_word_and_a_seal_waits() {
    let mut vault = vault();
    name_the_sealer(&mut vault, NO_ORGAN);
    let signer_a = vault.let_in("signer-a", Some(home()));
    // The pages cannot be read: a draft whose fields would lie on them is refused, with the filler's own word.
    let with_fields = DraftArgs { document: document(&vault, false, &[("signer-a", &signer_a)], 3_600), originals: vec![Original::Pdf(ORIGINAL.to_vec())] };
    assert_eq!(refused(vault.owner_answer(verbs::DRAFT, &with_fields, home())).word.as_str(), "stand-sealer-no-organ.organ_not_here");
    // A request with no field needs no page: it is sent, owes its seal, and waits while the filler cannot seal.
    let mut copies = document(&vault, false, &[("signer-a", &signer_a)], 3_600);
    copies.recipients[0].role = RecipientRole::Cc;
    copies.fields.clear();
    let request = send_document(&mut vault, copies);
    vault.ticks_and_refusals(3);
    vault.tick_after(20_000);
    vault.ticks_and_refusals(3);
    let waiting = shown(&mut vault, request);
    assert_eq!((waiting.state.status, waiting.sealed.len()), (Status::AwaitingSeal, 0));
    // With a filler that seals, the same owed work completes it.
    name_the_sealer(&mut vault, GOOD);
    vault.tick_after(20_000);
    vault.ticks_and_refusals(3);
    assert_eq!(shown(&mut vault, request).state.status, Status::Completed);
}

#[test]
fn a_template_and_its_values_become_the_same_pdf_bytes_every_time_and_unsafe_content_is_refused() {
    use pack_e_sign::html_template::{HtmlContentTemplate, TemplatePage};
    let mut vault = vault();
    let signer_a = vault.let_in("signer-a", Some(home()));
    let from_template = |vault: &mut Vault, html: &str, tenant: Option<&str>| {
        let template = HtmlContentTemplate { html: html.to_string(), page: TemplatePage::default() };
        let values = tenant.map(|name| ("tenant".to_string(), name.to_string())).into_iter().collect();
        let args = DraftArgs { document: document(vault, false, &[("signer-a", &signer_a)], 3_600), originals: vec![Original::Template { template, values }] };
        vault.owner_answer(verbs::DRAFT, &args, home())
    };
    let lease = "<h1>Lease</h1><p>Tenant: {{tenant}}</p>";
    let bytes_of = |vault: &mut Vault, answer| -> Vec<u8> {
        let drafted: RequestState = proofs_host::decode(&done(answer, &verbs::DRAFT).0);
        // A member of the place reads the frozen item as the signers see it.
        done(vault.call_as(&signer_a.key, verbs::ITEM_READ, &ItemRange { request: drafted.request, item: 0, from: 0, len: 5 }, home()), &verbs::ITEM_READ);
        let whole = ItemRange { request: drafted.request, item: 0, from: 0, len: 0 };
        let len = shown_len(vault, drafted.request);
        done(vault.owner_answer(verbs::ITEM_READ, &ItemRange { len, ..whole }, home()), &verbs::ITEM_READ).0
    };
    let first = from_template(&mut vault, lease, Some("tenant-a"));
    let first = bytes_of(&mut vault, first);
    let again = from_template(&mut vault, lease, Some("tenant-a"));
    let again = bytes_of(&mut vault, again);
    let other = from_template(&mut vault, lease, Some("tenant-b"));
    let other = bytes_of(&mut vault, other);
    assert!(first.starts_with(b"%PDF-"), "the pack wrote a PDF");
    assert_eq!(first, again, "the same template and values are the same bytes");
    assert_ne!(first, other);
    for (html, tenant, why) in [("<script>alert(1)</script>", Some("x"), "UnsupportedHtml"), ("<p onclick='run()'>{{tenant}}</p>", Some("x"), "UnsupportedHtml"), (lease, None, "MergeField")] {
        let refusal = refused(from_template(&mut vault, html, tenant));
        assert_eq!((refusal.word, refusal.why.as_str()), (words::REQUEST_INVALID, format!("the template is refused: {why}").as_str()));
    }
}

/// The length of the first frozen item of a request, from its stored row.
fn shown_len(vault: &mut Vault, request: Id) -> u64 {
    let key = [request.to_stored().as_slice(), b"/item/", &0u32.to_be_bytes()].concat();
    let rows: Vec<ItemRow> = vault.stored_rows().into_iter().filter(|(row, _)| row.table == kinds::ITEM && row.key == key).filter_map(|(_, row)| row.read_in_form().ok()).collect();
    vault.reopen();
    rows[0].len
}
