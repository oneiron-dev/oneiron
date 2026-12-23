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

// Guards against sealing a signature over values the signer never reviewed as shown.
#[test]
fn a_person_completes_only_on_a_standing_persons_review_over_the_signed_values() {
    let save = || SigningAction::SaveField {
        field: id(11),
        value: FieldValue::Text(String::new()),
    };
    let needs_review = |plan: &SigningPlan| {
        assert_eq!(
            plan.step,
            SigningStep::ReviewRequired {
                row: REVIEW_BEFORE_COMPLETE_ROW
            },
            "{plan:?}"
        );
        assert!(
            !plan
                .events
                .iter()
                .any(|event| matches!(event, EsignEvent::Signed { .. })),
            "no signature event: {plan:?}"
        );
    };
    // No review at all.
    let mut state = request(false, false);
    run(&mut state, 1, save(), SigningCaller::Bearer, 5);
    needs_review(&run(&mut state, 1, complete(), SigningCaller::Bearer, 6));
    // A review voided by saving a field afterwards.
    let mut state = request(false, false);
    run(
        &mut state,
        1,
        SigningAction::Review,
        SigningCaller::Bearer,
        5,
    );
    run(&mut state, 1, save(), SigningCaller::Bearer, 6);
    needs_review(&run(&mut state, 1, complete(), SigningCaller::Bearer, 7));
    // An agent's review is not a person's review.
    let mut state = request(false, false);
    run(&mut state, 1, save(), SigningCaller::Agent, 5);
    run(
        &mut state,
        1,
        SigningAction::Review,
        SigningCaller::Agent,
        6,
    );
    needs_review(&run(&mut state, 1, complete(), SigningCaller::Person, 7));
    // A standing review of the same values signs.
    run(
        &mut state,
        1,
        SigningAction::Review,
        SigningCaller::Person,
        8,
    );
    let signed = run(&mut state, 1, complete(), SigningCaller::Person, 9);
    assert_eq!(signed.step, SigningStep::AwaitingSeal, "{signed:?}");
    assert!(matches!(
        signed.events.last(),
        Some(EsignEvent::Signed { .. })
    ));
}

// Guards against manufacturing consent evidence for a signature never said yes to.
#[test]
fn a_completion_without_the_stated_yes_writes_no_signature() {
    let mut state = request(false, false);
    run(
        &mut state,
        1,
        SigningAction::Review,
        SigningCaller::Bearer,
        5,
    );
    let no_yes = SigningAction::Complete {
        stated_yes: false,
        next: None,
    };
    let plan = run(&mut state, 1, no_yes, SigningCaller::Bearer, 6);
    assert_eq!(plan.step, SigningStep::StatedYesRequired, "{plan:?}");
    assert!(
        !plan
            .events
            .iter()
            .any(|event| matches!(event, EsignEvent::Signed { .. })),
        "no signature event: {plan:?}"
    );
    assert_eq!(state.recipients[&id(1)].signing, SigningStatus::Ready);
}

// Guards against a machine signature where the law required the person's own act.
#[test]
fn an_agent_never_completes_a_natural_person_recipients_signature() {
    let mut state = request(false, false);
    state.document.recipients[0].natural_person = Some("wills act".into());
    let save = SigningAction::SaveField {
        field: id(11),
        value: FieldValue::Text(String::new()),
    };
    run(
        &mut state,
        1,
        SigningAction::Review,
        SigningCaller::Agent,
        5,
    );
    run(&mut state, 1, save, SigningCaller::Agent, 6);
    run(
        &mut state,
        1,
        SigningAction::Review,
        SigningCaller::Agent,
        7,
    );
    let plan = plan_signing_action(
        &state,
        &id(1),
        LINK,
        &complete(),
        SigningCaller::Agent,
        at(8),
    );
    assert_eq!(
        plan,
        Err(Refused(
            "a natural-person recipient signs in person, never through an agent"
        )),
        "{plan:?}"
    );
}

// Guards: a revoked or ended signing link signs in nobody's name.
#[test]
fn a_revoked_or_ended_link_is_no_authority_to_act_on_a_request() {
    let state = request(true, false);
    let revoked = LinkStanding {
        revoked: true,
        ..LINK
    };
    assert_eq!(
        plan_signing_action(
            &state,
            &id(1),
            revoked,
            &SigningAction::Load,
            SigningCaller::Bearer,
            at(5)
        ),
        Err(Refused("invalid capability"))
    );
    assert_eq!(
        plan_signing_action(
            &state,
            &id(1),
            LINK,
            &SigningAction::Load,
            SigningCaller::Bearer,
            at(1_000)
        ),
        Err(Refused("invalid capability"))
    );
}
