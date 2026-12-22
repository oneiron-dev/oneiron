//! A finished request is sealed again by the Owner's own direct act, or by whom he opened `esign.reseal` to
//! (`esign.owner_open.reseal`); the event names the Owner who authorized it, whoever called.

#[allow(dead_code)]
#[path = "esign/stand_sealer.rs"]
mod stand_sealer;

use core_gate::core_body::part_a::setting;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use pack_e_sign::forms::*;
use pack_e_sign::request_forms::*;
use pack_e_sign::{body, declaration, keys, verbs, words};
use proofs_host::openings::{Openings, plain};
use proofs_host::{Build, Vault, decode, done, refused};
use stand_sealer::{Mode, sealer};

const SEALER: &str = "stand-sealer";

fn id(label: &str) -> Id {
    Id::of(
        Purpose::new("esign.owner_key_reseal_test"),
        &[label.as_bytes()],
    )
}

fn home() -> Place {
    Place::whole_world(id("home"))
}

fn choose_the_sealer(v: &mut Vault) {
    let chosen = v.set(None, keys::SEALER, Value::Text(SEALER.into()));
    done(chosen, &setting::SET);
}

/// A request of one recipient, the Owner. With a viewer alone it is whole once it is sent.
fn drafted(v: &mut Vault, title: &str, role: RecipientRole) -> RequestRef {
    let (now, recipient) = (v.now() / 1_000, id("the Owner's part").to_hex());
    let field = EsignField {
        id: id("the field").to_hex(),
        item: 0,
        recipient: recipient.clone(),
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
    let document = EsignDocument {
        schema_version: DOCUMENT_FORM_VERSION,
        kind: DocumentKind::Document,
        title: title.into(),
        sequential: false,
        expires_at: now + 86_400,
        token_expires_at: None,
        items: Vec::new(),
        fields: match role {
            RecipientRole::Signer => vec![field],
            _ => Vec::new(),
        },
        recipients: vec![EsignRecipient {
            id: recipient,
            email: "owner@example.com".into(),
            name: "The Owner".into(),
            role,
            order: 1,
            expires_at: now + 3_600,
            principal_ref: Some(v.owner_person().0.to_hex()),
            automated: false,
            natural_person: None,
        }],
        full_trail_appendix: false,
        lifecycle: None,
    };
    let originals = vec![Original::Pdf(b"%PDF-1.7 the agreement".to_vec())];
    let args = DraftArgs {
        document,
        originals,
    };
    let RequestState { request, .. } = v.owner(verbs::DRAFT, &args, home());
    RequestRef { request }
}

fn sent(v: &mut Vault, title: &str, role: RecipientRole) -> RequestRef {
    let request = drafted(v, title, role);
    let _: RequestState = v.owner(verbs::SEND, &request, home());
    v.ticks(4);
    request
}

fn shown(v: &mut Vault, request: &RequestRef) -> RequestShown {
    v.owner(verbs::READ, request, home())
}

#[test]
fn owner_key_reseal() {
    let (sealer, seals) = sealer(SEALER, Mode::Seals);
    Openings::of(declaration(), body())
        .beside(sealer, seals)
        .ordinary(&[powers::READ, powers::WORK], home())
        .prepared(choose_the_sealer)
        .verb(verbs::RESEAL, words::OWNERS_DIRECT_ACT, |v, n| {
            plain(&sent(v, &format!("Notice {n}"), RecipientRole::Viewer))
        })
        .open(|v, frame, _| {
            let request: RequestRef = decode(&frame.args);
            let owner = v.owner_person().0.to_hex();
            let asked = shown(v, &request);
            let EsignEvent::ResealRequested { owner: by, .. } = &asked.events.last().unwrap().event
            else {
                panic!("the reseal is an event")
            };
            assert_eq!(by, &owner);
            let again = refused(v.owner_answer(verbs::RESEAL, &request, home()));
            assert_eq!(again.word, words::REQUEST_INVALID);
            v.ticks(4);
            let sealed = shown(v, &request);
            assert_eq!(sealed.sealed.len(), asked.sealed.len() + 1);
            assert_eq!(sealed.sealed[0], asked.sealed[0]);
        })
        .hold();
}

/// A declined request and one whose seal failed are sealed again too; a draft and one still out are not.
#[test]
fn only_a_request_that_ended_is_sealed_again() {
    let (sealer, seals) = sealer(SEALER, Mode::FatalOn(1));
    let mut v = Vault::open(
        Build::default()
            .with_pack(declaration(), body())
            .with_pack(sealer.clone(), seals),
    );
    v.install(&declaration());
    v.install(&sealer);
    choose_the_sealer(&mut v);

    let failed = sent(&mut v, "Failed", RecipientRole::Viewer);
    assert_eq!(shown(&mut v, &failed).state.status, Status::SealFailed);
    let declined = sent(&mut v, "Declined", RecipientRole::Signer);
    let still_out = refused(v.owner_answer(verbs::RESEAL, &declined, home()));
    assert_eq!(still_out.word, words::REQUEST_INVALID);
    let decline = SignArgs {
        request: declined.request,
        recipient: id("the Owner's part").to_hex(),
        action: SignAction::Decline {
            reason: "not these terms".into(),
        },
        shown: None,
        next: None,
    };
    let _: SignOutput = v.owner(verbs::SIGN, &decline, home());
    v.ticks(4);
    for (request, end) in [(failed, Status::Completed), (declined, Status::Rejected)] {
        let copies = shown(&mut v, &request).sealed.len();
        let _: RequestState = v.owner(verbs::RESEAL, &request, home());
        v.ticks(4);
        let sealed = shown(&mut v, &request);
        assert_eq!(
            (sealed.state.status, sealed.sealed.len()),
            (end, copies + 1)
        );
    }

    let draft = drafted(&mut v, "Draft", RecipientRole::Viewer);
    let missing = RequestRef {
        request: id("no such request"),
    };
    for (request, word) in [
        (draft, words::REQUEST_INVALID),
        (missing, words::NO_SUCH_REQUEST),
    ] {
        let answer = v.owner_answer(verbs::RESEAL, &request, home());
        assert_eq!(refused(answer).word, word);
    }
}
