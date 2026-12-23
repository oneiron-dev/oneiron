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
use core_pack_api::rows::store::{BlobHash};
use pack_e_sign::forms::*;
use pack_e_sign::request_forms::*;
use pack_e_sign::{declaration, keys, kinds, verbs, words};
use proofs_host::{Build, LetIn, Vault, done, refused};
use stand_sealer::{Calls, Mode, sealer};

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

fn shown(vault: &mut Vault, request: Id) -> RequestShown {
    vault.owner(verbs::READ, &RequestRef { request }, home())
}

fn words_of(shown: &RequestShown) -> Vec<&'static str> {
    shown.events.iter().map(|row| row.event.receipt_word()).collect()
}

fn png() -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(3, 2, image::Rgba([10, 20, 30, 255])).write_to(&mut out, image::ImageFormat::Png).expect("a small image encodes");
    out.into_inner()
}

#[test]
fn a_draft_takes_the_vaults_window_and_its_recipients_and_fields_change_until_it_is_sent() {
    let mut vault = vault();
    let (signer_a, signer_b) = (vault.let_in("signer-a", Some(home())), vault.let_in("signer-b", Some(home())));
    const DAY: u64 = 86_400;
    // A request that names no window is drafted under the vault's: no end while nobody has set one, and the rules
    // are kept in it.
    let mut unwindowed = document(&vault, false, &[("signer-a", &signer_a)], 3_600);
    unwindowed.expires_at = 0;
    unwindowed.recipients[0].expires_at = 0;
    let draft = |vault: &mut Vault, document: &EsignDocument| -> RequestShown {
        let drafted: RequestState = vault.owner(verbs::DRAFT, &DraftArgs { document: document.clone(), originals: vec![Original::Pdf(ORIGINAL.to_vec())] }, home());
        shown(vault, drafted.request)
    };
    let first = draft(&mut vault, &unwindowed);
    assert_eq!(
        (
            first.document.expires_at,
            first.document.recipients[0].expires_at
        ),
        (NO_END, NO_END)
    );
    let rules = first.document.lifecycle.clone().expect("the rules are kept in the request");
    assert_eq!(
        (
            rules.expiry_after_seconds,
            rules.first_reminder_after_seconds,
            rules.repeat_reminder_every_seconds,
            rules.reminder_cap_seconds
        ),
        (NO_END, 5 * DAY, 2 * DAY, 30 * DAY)
    );
    // The Owner's Setting moves the window of the next draft, and not of the first.
    done(vault.set(None, keys::WINDOW, Value::Int(45)), &Name::new("setting.set"));
    let second = draft(&mut vault, &unwindowed);
    assert_eq!(second.document.expires_at, second.events[0].at + 45 * DAY);
    assert_eq!(
        shown(&mut vault, first.state.request).document.expires_at,
        NO_END
    );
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

/// Nobody set a window: nothing ends a request but the deadline its sender names, however far, and a request that
/// names none takes a signature whenever it comes.
#[test]
fn with_no_window_set_a_senders_own_deadline_stands_and_a_request_that_names_none_takes_a_late_signature()
 {
    let mut vault = vault();
    let signer = vault.let_in("signer-a", Some(home()));
    const DAY: u64 = 86_400;
    let mut open = document(&vault, false, &[("signer-a", &signer)], 3_600);
    (open.expires_at, open.recipients[0].expires_at) = (0, 0);
    let mut dated = open.clone();
    let named = vault.now() / 1_000 + 400 * DAY;
    (dated.expires_at, dated.recipients[0].expires_at) = (named, named);
    let (open, dated) = (
        send_document(&mut vault, open),
        send_document(&mut vault, dated),
    );
    let ends = |vault: &mut Vault| {
        let shown = shown(vault, dated);
        (shown.document.expires_at, shown.recipients[0].1.expires_at)
    };
    assert_eq!(ends(&mut vault), (named, named));
    vault.tick_after(200 * DAY * 1_000);
    let _: RequestState = vault.owner(
        verbs::EXTEND,
        &ExtendArgs {
            request: dated,
            expires_at: named + 400 * DAY,
        },
        home(),
    );
    assert_eq!(ends(&mut vault), (named + 400 * DAY, named + 400 * DAY));
    assert_eq!(
        signs(&mut vault, &signer, open, "signer-a").state.status,
        Status::AwaitingSeal
    );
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
