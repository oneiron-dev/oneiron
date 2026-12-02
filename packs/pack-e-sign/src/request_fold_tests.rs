//! The cases of the old e-sign tests and of the numbered fixes the fold guards.
use super::*;
use crate::event_chain::{check_event_chain, fold_event_rows, next_event_row};
use crate::link_lifetime::{check_link_spelling, link_lifetime, link_reach, link_usable};

fn id(n: u128) -> String {
    format!("01{n:064x}")
}

fn recipient(n: u128, role: RecipientRole, order: u32) -> EsignRecipient {
    EsignRecipient {
        id: id(n),
        email: format!("signer{n}@example.com"),
        name: format!("Signer {n}"),
        role,
        order,
        expires_at: 1_000,
        principal_ref: None,
        automated: false,
        natural_person: None,
    }
}

fn field(n: u128, owner: u128, meta: FieldMeta) -> EsignField {
    let geometry = FieldGeometry {
        page: 1,
        x_percent: 10.0,
        y_percent: 10.0,
        width_percent: 20.0,
        height_percent: 5.0,
    };
    EsignField {
        id: id(n),
        item: 0,
        recipient: id(owner),
        required: true,
        geometry,
        meta,
    }
}

fn document(
    sequential: bool,
    recipients: Vec<EsignRecipient>,
    fields: Vec<EsignField>,
) -> EsignDocument {
    EsignDocument {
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
        recipients,
        fields,
        full_trail_appendix: false,
        lifecycle: None,
    }
}

fn rules() -> EsignLifecycleRules {
    EsignLifecycleRules {
        expiry_after_seconds: 900,
        first_reminder_after_seconds: 100,
        repeat_reminder_every_seconds: 50,
        reminder_cap_seconds: 300,
        notices: EsignNoticeSwitches::default(),
        token_cap_seconds: None,
    }
}

fn two_signers_in_order() -> EsignState {
    let signers = vec![
        recipient(1, RecipientRole::Signer, 1),
        recipient(2, RecipientRole::Signer, 2),
    ];
    let fields = vec![field(11, 1, FieldMeta::Name), field(12, 2, FieldMeta::Name)];
    let mut state = EsignState::draft(document(true, signers, fields), 0).unwrap();
    state.apply(&EsignEvent::Frozen, 10).unwrap();
    state
}

fn save(state: &mut EsignState, field: u128, owner: u128, text: &str, at: u64) -> Checked<()> {
    let signature = SignatureRow {
        field: id(field),
        recipient: id(owner),
        value: FieldValue::Text(text.into()),
        at,
    };
    state.apply(&EsignEvent::FieldSaved { signature }, at)
}

fn signed(owner: u128) -> EsignEvent {
    let evidence = EsignSigningEvidence {
        authentication_method: EsignAuthenticationMethod::Bearer,
        disclosure_version: Some("1".into()),
        stated_yes: true,
        intent: EsignSigningIntent::Direct,
    };
    EsignEvent::Signed {
        recipient: id(owner),
        next: None,
        evidence,
        items: vec![],
    }
}

fn view(owner: u128) -> EsignEvent {
    EsignEvent::Viewed {
        recipient: id(owner),
    }
}

#[test]
fn a_draft_waits_for_signers_and_counts_copies_done() {
    let people = vec![
        recipient(1, RecipientRole::Signer, 1),
        recipient(2, RecipientRole::Cc, 2),
    ];
    let state = EsignState::draft(document(false, people, vec![]), 0).unwrap();
    assert_eq!(state.status, DocumentStatus::Draft);
    assert_eq!(state.recipients[&id(1)].signing, SigningStatus::Waiting);
    assert_eq!(state.recipients[&id(2)].signing, SigningStatus::Completed);
}

#[test]
fn fix_9607_a_request_of_copies_only_is_ready_to_seal() {
    let mut state = EsignState::draft(
        document(false, vec![recipient(1, RecipientRole::Cc, 1)], vec![]),
        0,
    )
    .unwrap();
    state.apply(&EsignEvent::Frozen, 1).unwrap();
    assert!(state.ready_to_seal());
}

#[test]
fn fix_9608_a_void_lands_while_ready_to_seal_and_not_after_the_seal() {
    let mut state = EsignState::draft(
        document(false, vec![recipient(1, RecipientRole::Cc, 1)], vec![]),
        0,
    )
    .unwrap();
    state.apply(&EsignEvent::Frozen, 1).unwrap();
    let mut voided = state.clone();
    voided
        .apply(
            &EsignEvent::Voided {
                reason: "withdrawn".into(),
            },
            2,
        )
        .unwrap();
    assert_eq!(voided.status, DocumentStatus::Voided);
    let sealed = EsignEvent::Sealed {
        rejected: false,
        item_sha256: vec![[7; 32]],
        item_profiles: vec![vec![1]],
    };
    state.apply(&sealed, 2).unwrap();
    assert_eq!(state.status, DocumentStatus::Completed);
    assert!(
        state
            .apply(
                &EsignEvent::Voided {
                    reason: "late".into()
                },
                3
            )
            .is_err()
    );
}

#[test]
fn fix_7855_an_agents_proven_access_writes_no_view() {
    let mut state = two_signers_in_order();
    state
        .apply(&EsignEvent::AccessVerified { recipient: id(1) }, 11)
        .unwrap();
    assert_eq!(state.recipients[&id(1)].access, AccessStatus::Verified);
    assert_eq!(state.recipients[&id(1)].delivery, DeliveryStatus::Unsent, "nothing left: no recipient is marked sent");
}

#[test]
fn signers_in_order_take_their_turns() {
    let mut state = two_signers_in_order();
    assert_eq!(state.recipients[&id(2)].signing, SigningStatus::Waiting);
    assert_eq!(
        state.apply(&view(2), 11),
        Err(Refused("recipient view unavailable"))
    );
    assert!(save(&mut state, 12, 2, "Two", 11).is_err());
    state.apply(&view(1), 11).unwrap();
    assert_eq!(
        state.apply(&signed(1), 12),
        Err(Refused("required fields are incomplete"))
    );
    save(&mut state, 11, 1, "One", 12).unwrap();
    state.apply(&signed(1), 13).unwrap();
    assert_eq!(state.recipients[&id(2)].signing, SigningStatus::Ready);
    assert!(!state.ready_to_seal());
    state.apply(&view(2), 14).unwrap();
    save(&mut state, 12, 2, "Two", 15).unwrap();
    state.apply(&signed(2), 16).unwrap();
    assert!(state.ready_to_seal());
}

#[test]
fn a_dictated_next_signer_must_be_waiting_and_in_a_sequential_request() {
    let mut state = two_signers_in_order();
    state.apply(&view(1), 11).unwrap();
    save(&mut state, 11, 1, "One", 12).unwrap();
    let mut wrong = signed(1);
    if let EsignEvent::Signed { next, .. } = &mut wrong {
        *next = Some(id(1));
    }
    assert_eq!(
        state.clone().apply(&wrong, 13),
        Err(Refused("next signer is not waiting"))
    );
    let people = vec![recipient(1, RecipientRole::Signer, 1)];
    let mut parallel = EsignState::draft(document(false, people, vec![]), 0).unwrap();
    parallel.apply(&EsignEvent::Frozen, 1).unwrap();
    parallel.apply(&view(1), 2).unwrap();
    let mut dictated = signed(1);
    if let EsignEvent::Signed { next, .. } = &mut dictated {
        *next = Some(id(2));
    }
    assert_eq!(
        parallel.apply(&dictated, 3),
        Err(Refused("next signer only applies to sequential documents"))
    );
}

#[test]
fn after_the_window_a_turn_is_refused_and_an_extension_needs_open_windows() {
    let mut state = two_signers_in_order();
    state.apply(&view(1), 11).unwrap();
    assert_eq!(
        state.require_turn(&id(1), 1_000),
        Err(Refused("recipient turn unavailable"))
    );
    assert_eq!(state.expiry_target(1_000), Some(Some(id(1))));
    assert!(
        state
            .clone()
            .apply(&EsignEvent::Extended { expires_at: 2_000 }, 1_000)
            .is_err()
    );
    assert!(
        state
            .clone()
            .apply(&EsignEvent::Extended { expires_at: 1_000 }, 500)
            .is_err()
    );
    state
        .apply(&EsignEvent::Extended { expires_at: 2_000 }, 500)
        .unwrap();
    assert!(state.require_turn(&id(1), 1_500).is_ok());
    assert_eq!(state.recipients[&id(2)].expires_at, 2_000);
    let mut expired = state.clone();
    assert!(
        expired
            .apply(
                &EsignEvent::Expired {
                    recipient: Some(id(1))
                },
                1_999
            )
            .is_err()
    );
    expired
        .apply(
            &EsignEvent::Expired {
                recipient: Some(id(1)),
            },
            2_000,
        )
        .unwrap();
    assert_eq!(expired.status, DocumentStatus::Expired);
}

#[test]
fn a_saved_field_voids_the_review_and_a_person_completes_only_on_a_persons_review() {
    let mut state = two_signers_in_order();
    state.apply(&view(1), 11).unwrap();
    save(&mut state, 11, 1, "One", 12).unwrap();
    let review = |method| EsignEvent::Reviewed {
        recipient: id(1),
        items: state.document.items.clone(),
        values: state.recipient_values(&id(1)),
        authentication_method: method,
        shown: None,
    };
    let (by_agent, by_bearer) = (
        review(EsignAuthenticationMethod::Agent),
        review(EsignAuthenticationMethod::Bearer),
    );
    let mut agent_reviewed = state.clone();
    agent_reviewed.apply(&by_agent, 13).unwrap();
    assert!(agent_reviewed.review_stands(&id(1), EsignAuthenticationMethod::Agent));
    assert!(!agent_reviewed.review_stands(&id(1), EsignAuthenticationMethod::Bearer));
    state.apply(&by_bearer, 13).unwrap();
    assert!(state.review_stands(&id(1), EsignAuthenticationMethod::Bearer));
    save(&mut state, 11, 1, "One changed", 14).unwrap();
    assert!(!state.review_stands(&id(1), EsignAuthenticationMethod::Bearer));
    let stale = EsignEvent::Reviewed {
        recipient: id(1),
        items: state.document.items.clone(),
        values: BTreeMap::new(),
        authentication_method: EsignAuthenticationMethod::Bearer,
        shown: None,
    };
    assert!(state.apply(&stale, 15).is_err());
}

#[test]
fn fix_6424_reminders_come_in_rungs_and_none_after_a_void() {
    let people = vec![recipient(1, RecipientRole::Signer, 1)];
    let mut doc = document(false, people, vec![]);
    doc.lifecycle = Some(rules());
    let mut state = EsignState::draft(doc, 0).unwrap();
    assert_eq!(state.next_reminder(&id(1), 500), Ok(None));
    state.apply(&EsignEvent::Frozen, 10).unwrap();
    assert_eq!(state.next_reminder(&id(1), 109), Ok(None));
    assert_eq!(state.next_reminder(&id(1), 110), Ok(Some(0)));
    assert!(
        state
            .apply(
                &EsignEvent::Reminded {
                    recipient: id(1),
                    rung: 1
                },
                110
            )
            .is_err()
    );
    state
        .apply(
            &EsignEvent::Reminded {
                recipient: id(1),
                rung: 0,
            },
            110,
        )
        .unwrap();
    assert!(
        state
            .apply(
                &EsignEvent::Reminded {
                    recipient: id(1),
                    rung: 1
                },
                120
            )
            .is_err()
    );
    assert_eq!(state.next_reminder(&id(1), 160), Ok(Some(1)));
    assert_eq!(state.reminders_sent(&id(1)), 1);
    assert_eq!(state.next_reminder(&id(1), 311), Ok(None), "past the cap");
    state
        .apply(
            &EsignEvent::Voided {
                reason: "withdrawn".into(),
            },
            150,
        )
        .unwrap();
    assert_eq!(state.next_reminder(&id(1), 160), Ok(None));
}

#[test]
fn a_decline_needs_a_reason_and_the_seal_must_say_rejected() {
    let mut state = two_signers_in_order();
    state.apply(&view(1), 11).unwrap();
    assert!(
        state
            .clone()
            .apply(
                &EsignEvent::Declined {
                    recipient: id(1),
                    reason: " ".into()
                },
                12
            )
            .is_err()
    );
    state
        .apply(
            &EsignEvent::Declined {
                recipient: id(1),
                reason: "terms".into(),
            },
            12,
        )
        .unwrap();
    assert!(state.ready_to_seal());
    let seal = |rejected, hash| EsignEvent::Sealed {
        rejected,
        item_sha256: vec![hash],
        item_profiles: vec![vec![]],
    };
    assert!(state.clone().apply(&seal(false, [1; 32]), 13).is_err());
    assert!(state.clone().apply(&seal(true, [0; 32]), 13).is_err());
    state.apply(&seal(true, [1; 32]), 13).unwrap();
    assert_eq!(state.status, DocumentStatus::Rejected);
    let reseal = EsignEvent::ResealRequested {
        owner: id(77),
        authority: "owner".into(),
    };
    state.apply(&reseal, 14).unwrap();
    assert!(state.ready_to_seal());
}

#[test]
fn a_draft_refuses_what_it_cannot_be() {
    let ok = document(
        false,
        vec![recipient(1, RecipientRole::Signer, 1)],
        vec![field(11, 1, FieldMeta::Name)],
    );
    assert!(validate_document(&ok, 0).is_ok());
    let mut twice = ok.clone();
    twice
        .recipients
        .push(recipient(1, RecipientRole::Signer, 2));
    assert_eq!(
        validate_document(&twice, 0),
        Err(Refused("invalid recipient"))
    );
    let mut viewer_field = ok.clone();
    viewer_field.recipients[0].role = RecipientRole::Viewer;
    assert_eq!(
        validate_document(&viewer_field, 0),
        Err(Refused("invalid field geometry or owner"))
    );
    let mut overflow = ok.clone();
    overflow.fields[0].geometry.x_percent = 90.0;
    assert!(validate_document(&overflow, 0).is_err());
    let mut long_address = ok.clone();
    long_address.recipients[0].email = format!("{}@example.com", "a".repeat(EMAIL_MAX_BYTES));
    assert!(validate_document(&long_address, 0).is_err());
    let mut automated_person = ok.clone();
    automated_person.recipients[0].natural_person = Some("wills act".into());
    automated_person.recipients[0].automated = true;
    assert!(validate_document(&automated_person, 0).is_err());
    let mut late = ok.clone();
    late.recipients[0].expires_at = 1_001;
    assert!(validate_document(&late, 0).is_err());
    let mut repeated_choice = ok;
    repeated_choice.fields[0].meta = FieldMeta::Select {
        options: vec!["a".into(), "a".into()],
    };
    assert_eq!(
        validate_document(&repeated_choice, 0),
        Err(Refused("invalid choices"))
    );
}

#[test]
fn a_reference_is_spelled_as_a_stored_id() {
    assert!(canonical_reference(&id(1)).is_ok());
    assert!(canonical_reference(&"A".repeat(66)).is_err());
    assert!(canonical_reference(&"0".repeat(66)).is_err());
    assert!(canonical_reference(&"f".repeat(66)).is_err());
    assert!(canonical_reference(&format!("01{}", "f".repeat(30))).is_err());
    assert!(canonical_reference(&id(1)[1..]).is_err());
}

#[test]
fn a_value_fits_its_field() {
    let select = field(
        11,
        1,
        FieldMeta::Select {
            options: vec!["yes".into()],
        },
    );
    assert!(validate_value(&select, &FieldValue::Text("yes".into())).is_ok());
    assert!(validate_value(&select, &FieldValue::Text("no".into())).is_err());
    let text = field(11, 1, FieldMeta::Text { max_bytes: 3 });
    assert!(validate_value(&text, &FieldValue::Text("abcd".into())).is_err());
    let email = field(11, 1, FieldMeta::Email);
    assert!(validate_value(&email, &FieldValue::Text("a@example.com\r\n".into())).is_err());
    let signature = field(11, 1, FieldMeta::Signature);
    assert!(validate_value(&signature, &FieldValue::Signature { image_ref: id(5) }).is_ok());
    assert!(validate_value(&signature, &FieldValue::Checked(true)).is_err());
}

#[test]
fn the_rules_fill_a_zero_deadline_from_the_window() {
    let mut doc = document(false, vec![recipient(1, RecipientRole::Signer, 1)], vec![]);
    doc.expires_at = 0;
    doc.recipients[0].expires_at = 0;
    let drafted = with_lifecycle(&doc, 100, &rules()).unwrap();
    assert_eq!(
        (drafted.expires_at, drafted.recipients[0].expires_at),
        (1_000, 1_000)
    );
    let mut bad = rules();
    bad.reminder_cap_seconds = 1_000;
    assert!(with_lifecycle(&doc, 100, &bad).is_err());
    assert!(with_lifecycle(&doc, u64::MAX, &rules()).is_err());
}

#[test]
fn a_notice_with_a_link_is_held_when_the_request_no_longer_takes_the_signature() {
    let mut state = two_signers_in_order();
    let email = "signer1@example.com";
    assert_eq!(state.unsignable(&id(1), email, 11), None);
    assert_eq!(
        state.unsignable(&id(1), "other@example.com", 11),
        Some("the recipient changed since the send")
    );
    assert_eq!(
        state.unsignable(&id(1), email, 1_000),
        Some("the document's deadline passed")
    );
    state
        .apply(
            &EsignEvent::Voided {
                reason: "withdrawn".into(),
            },
            12,
        )
        .unwrap();
    assert_eq!(
        state.unsignable(&id(1), email, 13),
        Some("the document no longer takes signatures")
    );
}

fn row(sequence: u64, previous: [u8; 32], event: EsignEvent, at: u64) -> EsignEventRow {
    let actor = EsignAuditActor {
        actor: "stand-in".into(),
        ip: None,
        user_agent: None,
    };
    EsignEventRow {
        sequence,
        previous_sha256: previous,
        event,
        actor,
        at,
    }
}

fn stand_in_hash(row: &EsignEventRow) -> [u8; 32] {
    let mut hash = [0; 32];
    hash[..8].copy_from_slice(&(row.sequence + 1).to_le_bytes());
    hash
}

#[test]
fn the_events_are_one_chain_and_the_state_is_read_from_it() {
    let doc = document(false, vec![recipient(1, RecipientRole::Signer, 1)], vec![]);
    let first = row(0, [0; 32], EsignEvent::Drafted { document: doc }, 5);
    let second = next_event_row(
        std::slice::from_ref(&first),
        EsignEvent::Frozen,
        first.actor.clone(),
        6,
        stand_in_hash,
    )
    .unwrap();
    let rows = vec![first, second];
    check_event_chain(&rows, stand_in_hash).unwrap();
    assert_eq!(
        fold_event_rows(&rows).unwrap().unwrap().status,
        DocumentStatus::Pending
    );
    let mut wrong_hash = rows.clone();
    wrong_hash[1].previous_sha256 = [9; 32];
    assert!(check_event_chain(&wrong_hash, stand_in_hash).is_err());
    let mut back_in_time = rows.clone();
    back_in_time[1].at = 4;
    assert!(check_event_chain(&back_in_time, stand_in_hash).is_err());
    let mut gap = rows.clone();
    gap[1].sequence = 2;
    assert!(check_event_chain(&gap, stand_in_hash).is_err());
    assert_eq!(
        fold_event_rows(&rows[1..]).err(),
        Some(Refused("missing document draft"))
    );
    assert_eq!(fold_event_rows(&[]), Ok(None));
}

#[test]
fn a_link_lives_to_the_earlier_of_its_cap_and_the_deadline() {
    let mut doc = document(false, vec![recipient(1, RecipientRole::Signer, 1)], vec![]);
    assert_eq!(link_lifetime(&doc, 10).hard_expires_at, 1_000);
    let mut capped = rules();
    capped.token_cap_seconds = Some(100);
    doc.lifecycle = Some(capped);
    doc.token_expires_at = Some(50);
    let lifetime = link_lifetime(&doc, 10);
    assert_eq!(
        (lifetime.hard_expires_at, lifetime.cap_expires_at),
        (50, Some(50))
    );
    doc.token_expires_at = None;
    let lifetime = link_lifetime(&doc, 10);
    assert_eq!(lifetime.cap_expires_at, Some(110));
    doc.expires_at = 2_000;
    assert_eq!(
        link_reach(lifetime.cap_expires_at, &doc),
        110,
        "an extension never moves a link's cap"
    );
    assert!(link_usable(
        lifetime.hard_expires_at,
        lifetime.cap_expires_at,
        false,
        &doc,
        109
    ));
    assert!(!link_usable(
        lifetime.hard_expires_at,
        lifetime.cap_expires_at,
        true,
        &doc,
        50
    ));
    assert!(!link_usable(
        lifetime.hard_expires_at,
        lifetime.cap_expires_at,
        false,
        &doc,
        110
    ));
    assert!(check_link_spelling(&"a".repeat(64)).is_ok());
    assert!(check_link_spelling(&"A".repeat(64)).is_err());
    assert!(check_link_spelling(&"a".repeat(63)).is_err());
}

#[test]
fn fields_are_placed_only_on_a_draft_and_as_a_draft_is_checked() {
    let people = vec![recipient(1, RecipientRole::Signer, 1)];
    let mut state = EsignState::draft(document(false, people, vec![]), 0).unwrap();
    let placed = state
        .placed_fields_draft(&[field(11, 1, FieldMeta::Name)], 1)
        .unwrap();
    state.apply(&placed, 1).unwrap();
    assert_eq!(state.document.fields.len(), 1);
    assert!(
        state
            .placed_fields_draft(&[field(11, 2, FieldMeta::Name)], 1)
            .is_err(),
        "no such recipient"
    );
    state.apply(&EsignEvent::Frozen, 2).unwrap();
    assert_eq!(
        state.placed_fields_draft(&[], 3),
        Err(Refused("sent content is frozen"))
    );
}

#[test]
fn a_signer_saves_only_their_own_fields() {
    let mut state = two_signers_in_order();
    state.apply(&view(1), 11).unwrap();
    assert_eq!(
        save(&mut state, 12, 1, "Not mine", 12),
        Err(Refused("field is not assigned to recipient"))
    );
    assert_eq!(
        save(&mut state, 99, 1, "No such field", 12),
        Err(Refused("field is not assigned to recipient"))
    );
    save(&mut state, 11, 1, "Mine", 12).unwrap();
    assert_eq!(state.recipient_values(&id(1)).len(), 1);
    assert!(state.recipient_values(&id(2)).is_empty());
}
