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
            artifact_ref: id(900),
            original_version: 1,
        }],
        recipients: vec![recipient(1, 1), recipient(2, 2)],
        fields: vec![date],
        full_trail_appendix: false,
        lifecycle: None,
    };
    let mut state = EsignState::draft(doc, 0).unwrap();
    state.apply(&EsignEvent::Sent, 1).unwrap();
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
fn a_later_signer_is_not_marked_viewed_and_a_dead_link_reads_nothing() {
    let state = request(true, false);
    let plan = plan_signing_action(
        &state,
        &id(2),
        LINK,
        &SigningAction::Review,
        SigningCaller::Bearer,
        at(5),
    )
    .unwrap();
    assert_eq!(
        (plan.events.len(), plan.step),
        (0, SigningStep::NotYourTurn)
    );
    let revoked = LinkStanding {
        revoked: true,
        ..LINK
    };
    let refusal = plan_signing_action(
        &state,
        &id(1),
        revoked,
        &SigningAction::Load,
        SigningCaller::Bearer,
        at(5),
    );
    assert_eq!(refusal, Err(Refused("invalid capability")));
    let ended = plan_signing_action(
        &state,
        &id(1),
        LINK,
        &SigningAction::Load,
        SigningCaller::Bearer,
        at(1_000),
    );
    assert_eq!(ended, Err(Refused("invalid capability")));
}

#[test]
fn viewed_is_written_once_and_only_on_a_real_act_and_never_for_an_agent() {
    let mut state = request(false, false);
    assert!(
        run(&mut state, 1, SigningAction::Load, SigningCaller::Bearer, 5)
            .events
            .is_empty()
    );
    let first = run(
        &mut state,
        1,
        SigningAction::Review,
        SigningCaller::Bearer,
        6,
    );
    assert!(matches!(first.events[0], EsignEvent::Viewed { .. }));
    let second = run(
        &mut state,
        1,
        SigningAction::Review,
        SigningCaller::Bearer,
        7,
    );
    assert!(
        !second
            .events
            .iter()
            .any(|e| matches!(e, EsignEvent::Viewed { .. }))
    );
    let agent = run(
        &mut state,
        2,
        SigningAction::Review,
        SigningCaller::Agent,
        8,
    );
    assert!(matches!(agent.events[0], EsignEvent::AccessVerified { .. }));
    assert!(
        !agent
            .events
            .iter()
            .any(|e| matches!(e, EsignEvent::Viewed { .. }))
    );
}

#[test]
fn a_completion_needs_the_yes_and_a_standing_review_and_then_owes_the_seal() {
    let mut state = request(true, false);
    let save = SigningAction::SaveField {
        field: id(11),
        value: FieldValue::Text("1999-01-01".into()),
    };
    let saved = run(&mut state, 1, save, SigningCaller::Bearer, 5);
    let Some(EsignEvent::FieldSaved { signature }) = saved.events.last() else {
        panic!("no field saved")
    };
    assert_eq!(
        signature.value,
        FieldValue::Text("2026-12-02".into()),
        "a date field holds the day of the act"
    );
    let no_yes = SigningAction::Complete {
        stated_yes: false,
        next: None,
    };
    assert_eq!(
        run(&mut state, 1, no_yes, SigningCaller::Bearer, 6).step,
        SigningStep::StatedYesRequired
    );
    let unreviewed = run(&mut state, 1, complete(), SigningCaller::Bearer, 6);
    assert_eq!(
        unreviewed.step,
        SigningStep::ReviewRequired {
            row: REVIEW_BEFORE_COMPLETE_ROW
        }
    );
    run(
        &mut state,
        1,
        SigningAction::Review,
        SigningCaller::Bearer,
        7,
    );
    let signed = run(&mut state, 1, complete(), SigningCaller::Bearer, 8);
    assert_eq!(signed.step, SigningStep::AwaitingSeal);
    assert_eq!(
        (signed.seal_owed, signed.promoted.clone()),
        (false, vec![id(2)]),
        "the second turn comes with the first signature"
    );
    let again = run(&mut state, 1, complete(), SigningCaller::Bearer, 9);
    assert_eq!(
        (again.events.len(), again.step),
        (0, SigningStep::AwaitingSeal),
        "a second complete gets the first answer"
    );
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

#[test]
fn a_decline_owes_the_seal_and_an_ended_request_takes_no_act() {
    let mut state = request(false, false);
    let decline = run(
        &mut state,
        1,
        SigningAction::Reject {
            reason: "terms".into(),
        },
        SigningCaller::Person,
        5,
    );
    assert!(decline.seal_owed);
    let after = run(
        &mut state,
        2,
        SigningAction::Review,
        SigningCaller::Person,
        6,
    );
    assert_eq!(after.step, SigningStep::AwaitingSeal);
    state
        .apply(
            &EsignEvent::Voided {
                reason: "withdrawn".into(),
            },
            7,
        )
        .unwrap();
    let ended = plan_signing_action(
        &state,
        &id(2),
        LINK,
        &SigningAction::Load,
        SigningCaller::Person,
        at(8),
    )
    .unwrap();
    assert_eq!(
        ended.step,
        SigningStep::Ended {
            status: DocumentStatus::Voided
        }
    );
}
