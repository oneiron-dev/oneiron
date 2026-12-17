//! Post-expiry `EsignState::unsignable` behavior when `esign.remind.on = false`,
//! before and after `esign.expire` transitions the request to `DocumentStatus::Expired`.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use pack_e_sign::event_chain::fold_event_rows;
use pack_e_sign::forms::*;
use pack_e_sign::request_fold::EsignState;
use pack_e_sign::request_forms::*;
use pack_e_sign::{declaration, keys, verbs};
use proofs_host::{Build, LetIn, Vault, done};

const TEST: Purpose = Purpose::new("esign.reminder_expired_unsignable_test");
const ORIGINAL: &[u8] = b"%PDF-1.7 stand-in original for expired unsignable test";
const DAY: u64 = 86_400;

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home"]))
}

fn reference(label: &str) -> String {
    Id::of(TEST, &[label.as_bytes()]).to_hex()
}

fn vault() -> Vault {
    let build = Build::default().with_pack(declaration(), pack_e_sign::body());
    let mut vault = Vault::open(build);
    vault.install(&declaration());
    vault
}

fn set(vault: &mut Vault, key: Name, value: Value) {
    done(vault.set(None, key, value), &Name::new("setting.set"));
}

fn document(label: &str, signer: &LetIn) -> EsignDocument {
    let recipient = EsignRecipient {
        id: reference(label),
        email: format!("{label}@example.com"),
        name: format!("Signer {label}"),
        role: RecipientRole::Signer,
        order: 1,
        expires_at: 0,
        principal_ref: Some(signer.person.0.to_hex()),
        automated: false,
        natural_person: None,
    };
    let field = EsignField {
        id: reference(&format!("{label}/place")),
        item: 0,
        recipient: reference(label),
        required: true,
        geometry: FieldGeometry {
            page: 1,
            x_percent: 10.0,
            y_percent: 10.0,
            width_percent: 20.0,
            height_percent: 5.0,
        },
        meta: FieldMeta::Text { max_bytes: 64 },
    };
    EsignDocument {
        schema_version: DOCUMENT_FORM_VERSION,
        kind: DocumentKind::Document,
        title: "Lease of the orchard cottage".to_string(),
        sequential: false,
        expires_at: 0,
        token_expires_at: None,
        items: Vec::new(),
        recipients: vec![recipient],
        fields: vec![field],
        full_trail_appendix: false,
        lifecycle: None,
    }
}

fn sent(vault: &mut Vault, label: &str, signer: &LetIn) -> Id {
    let args = DraftArgs {
        document: document(label, signer),
        originals: vec![Original::Pdf(ORIGINAL.to_vec())],
    };
    let drafted: RequestState = vault.owner(verbs::DRAFT, &args, home());
    assert_eq!(drafted.status, Status::Draft);
    let request = RequestRef {
        request: drafted.request,
    };
    let sent: RequestState = vault.owner(verbs::SEND, &request, home());
    assert_eq!(sent.status, Status::Pending);
    drafted.request
}

fn shown(vault: &mut Vault, request: Id) -> RequestShown {
    vault.owner(verbs::READ, &RequestRef { request }, home())
}

fn state_of(shown: &RequestShown) -> EsignState {
    fold_event_rows(&shown.events)
        .expect("the events fold")
        .expect("the request stands")
}

fn rules_of(state: &EsignState) -> EsignLifecycleRules {
    state
        .document
        .lifecycle
        .clone()
        .expect("the rules are stamped on the request")
}

#[test]
fn reminder_off_unsignable_before_and_after_expire() {
    let mut vault = vault();
    let signer = vault.let_in("signer-a", Some(home()));
    set(&mut vault, keys::WINDOW, Value::Int(10));
    let steps = Value::List(vec![Value::Int(1), Value::Int(1), Value::Int(5)]);
    set(&mut vault, keys::REMIND_STEPS, steps);
    set(&mut vault, keys::REMIND_ON, Value::Bool(false));

    let off_request = sent(&mut vault, "off-signer", &signer);
    let off_shown = shown(&mut vault, off_request);
    let off_state = state_of(&off_shown);
    let off_rules = rules_of(&off_state);
    assert!(!off_rules.notices.reminders);
    assert_eq!(off_rules.expiry_after_seconds, 10 * DAY);
    assert_eq!(off_state.status, DocumentStatus::Pending);

    let off_recipient = reference("off-signer");
    let off_sent_at = off_state.frozen_at().expect("the off request was sent");
    assert_eq!(
        off_state.next_reminder(&off_recipient, off_sent_at + DAY),
        Ok(None)
    );

    // Pre-expiry unsignable boundary on pending off_state.
    let off_expires = off_state.document.expires_at;
    assert_eq!(
        off_state.unsignable(&off_recipient, "off-signer@example.com", off_expires - 1),
        None
    );
    assert_eq!(
        off_state.unsignable(&off_recipient, "off-signer@example.com", off_expires),
        Some("the document's deadline passed")
    );
    assert_eq!(
        off_state.unsignable(&off_recipient, "off-signer@example.com", off_expires + 1),
        Some("the document's deadline passed")
    );

    // Advance the vault clock past (off_expires + 1) * 1_000 ms and invoke verbs::EXPIRE.
    let target_ms = (off_expires + 2) * 1_000;
    let now_ms = vault.now();
    assert!(target_ms > now_ms);
    vault.machine.later(target_ms - now_ms);
    let expired: RequestState = vault.owner(
        verbs::EXPIRE,
        &RequestRef {
            request: off_request,
        },
        home(),
    );
    assert_eq!(expired.status, Status::Expired);

    // Read back, fold once into after_state, and verify post-expiry unsignable reason.
    let after = shown(&mut vault, off_request);
    assert_eq!(after.state.status, Status::Expired);
    let after_state = state_of(&after);
    assert_eq!(after_state.status, DocumentStatus::Expired);
    assert_eq!(
        after_state.unsignable(&off_recipient, "off-signer@example.com", off_expires + 1),
        Some("the document no longer takes signatures")
    );
    assert_eq!(
        after_state.unsignable(&off_recipient, "off-signer@example.com", off_expires),
        Some("the document no longer takes signatures")
    );
    assert_eq!(
        after_state.unsignable(&off_recipient, "off-signer@example.com", off_expires - 1),
        Some("the document no longer takes signatures")
    );
}
