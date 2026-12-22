//! The cases of the old ceremony: the order of its gates, "viewed" once and only on a real act, the yes, the review
//! and the dial.
use super::*;

fn id(n: u128) -> String {
    format!("01{n:064x}")
}

fn request(sequential: bool, automated: bool) -> EsignState {
    let recipient = |n: u128, order| EsignRecipient {
        id: id(n),
        email: format!("signer{n}@example.com"),
        name: format!("Signer {n}"),
        role: RecipientRole::Signer,
        order,
        expires_at: 1_000,
        principal_ref: None,
        automated,
        natural_person: None,
    };
    let geometry = FieldGeometry {
        page: 1,
        x_percent: 1.0,
        y_percent: 1.0,
        width_percent: 10.0,
        height_percent: 5.0,
    };
    let date = EsignField {
        id: id(11),
        item: 0,
        recipient: id(1),
        required: true,
        geometry,
        meta: FieldMeta::Date,
    };
    let doc = EsignDocument {
        schema_version: DOCUMENT_FORM_VERSION,
        kind: DocumentKind::Document,
        title: "Lease".into(),
        sequential,
        expires_at: 1_000,
        token_expires_at: None,
        items: vec![EsignItem {
            sha256: [9; 32],
            len: 4,
        }],
        recipients: vec![recipient(1, 1), recipient(2, 2)],
        fields: vec![date],
        full_trail_appendix: false,
        lifecycle: None,
    };
    let mut state = EsignState::draft(doc, 0).unwrap();
    state.apply(&EsignEvent::Frozen, 1).unwrap();
    state
}

const LINK: LinkStanding = LinkStanding {
    revoked: false,
    hard_expires_at: 1_000,
};

fn at(now: u64) -> SigningMoment<'static> {
    SigningMoment {
        now,
        today: "2026-12-02",
        agent_may_sign: false,
    }
}

fn run(
    state: &mut EsignState,
    who: u128,
    action: SigningAction,
    caller: SigningCaller,
    now: u64,
) -> SigningPlan {
    let plan = plan_signing_action(state, &id(who), LINK, &action, caller, at(now)).unwrap();
    for event in &plan.events {
        state.apply(event, now).unwrap();
    }
    plan
}

fn complete() -> SigningAction {
    SigningAction::Complete {
        stated_yes: true,
        next: None,
    }
}

#[test]
fn an_agents_sign_act_goes_to_a_human_while_the_dial_is_closed() {
    let mut state = request(false, false);
    run(
        &mut state,
        1,
        SigningAction::Review,
        SigningCaller::Agent,
        5,
    );
    let save = SigningAction::SaveField {
        field: id(11),
        value: FieldValue::Text(String::new()),
    };
    run(&mut state, 1, save, SigningCaller::Agent, 6);
    run(
        &mut state,
        1,
        SigningAction::Review,
        SigningCaller::Agent,
        7,
    );
    let held = run(&mut state, 1, complete(), SigningCaller::Agent, 8);
    assert!(matches!(
        held.step,
        SigningStep::NeedsAHuman {
            signed: EsignEvent::Signed { .. }
        }
    ));
    assert!(held.events.is_empty());
    let open = SigningMoment {
        agent_may_sign: true,
        ..at(9)
    };
    let plan = plan_signing_action(
        &state,
        &id(1),
        LINK,
        &complete(),
        SigningCaller::Agent,
        open,
    )
    .unwrap();
    assert!(matches!(
        plan.events.last(),
        Some(EsignEvent::Signed { .. })
    ));
}
