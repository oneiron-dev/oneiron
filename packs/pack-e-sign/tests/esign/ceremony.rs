//! The ceremony: a signer's act is the signer's own direct call, a review is evidence of what was shown, every
//! read of a request is judged by one rule, and a reseal is the Owner's own act.
use super::*;
use proofs_host::calling_pack::{CALL, Called, TABLE_CALLED, calling};

/// What the calling pack kept of its last call of `esign.sign`: done, or the word it was refused with.
fn last_called(vault: &mut Vault) -> Called {
    let called: Vec<Called> = vault.rows_of(&TABLE_CALLED);
    vault.reopen();
    called.last().cloned().expect("the calling pack kept its call")
}

#[test]
fn a_pack_that_holds_esign_sign_cannot_review_complete_or_decline_in_a_persons_name() {
    let (build, mut declarations) = build();
    let (caller, caller_body) = calling(verbs::SIGN);
    declarations.push(caller.clone());
    let mut vault = installed(build.with_pack(caller, caller_body), &declarations);
    let signer = vault.let_in("signer-a", Some(home()));
    vault.give(Holder::person(signer.person.0), None, &[CALL], Reach::Vault);
    let request = sent(&mut vault, false, &[("signer-a", &signer)], 3_600);
    // The signer starts the other pack, and that pack's body calls `esign.sign` with an input it chose: the proved
    // actor of the nested call is the signer.
    let through_the_pack = |vault: &mut Vault, action: SignAction| -> Called {
        vault.tick_after(1_000);
        let args = step_args(vault, &signer, request, "signer-a", action);
        let answer = vault.call_as(&signer.key, CALL, &args, home());
        vault.done_or_confirmed(answer, &CALL);
        last_called(vault)
    };
    // The calling pack is shown no event of the request (its own Grant reads no record of Memory's), so a load it
    // makes reaches no request at all: the verb answers it as it answers anyone who may not see the request.
    let loaded = through_the_pack(&mut vault, SignAction::Load);
    assert_eq!(loaded.refused.as_deref(), Some("esign.no_such_request"), "{loaded:?}");
    // The acts that are the signer's own are refused when another body makes the call.
    let saved = SignAction::SaveField { field: reference("signer-a/place"), value: FieldValue::Text("Orchard Lane".to_string()) };
    for action in [saved, SignAction::Review, YES, SignAction::Decline { reason: "chosen by the pack".to_string() }] {
        let called = through_the_pack(&mut vault, action.clone());
        assert_eq!(called.refused.as_deref(), Some("esign.not_a_direct_act"), "{action:?} through another pack: {called:?}");
    }
    assert_eq!(words_of(&shown(&mut vault, request)), ["drafted", "frozen"], "nothing was reviewed, signed or declined in the signer's name");
    // The signer's own direct calls land.
    let saved = SignAction::SaveField { field: reference("signer-a/place"), value: FieldValue::Text("Orchard Lane".to_string()) };
    assert_eq!(step(&mut vault, &signer, request, "signer-a", saved).step, Step::Page);
    assert_eq!(step(&mut vault, &signer, request, "signer-a", SignAction::Review).step, Step::Page);
    assert_eq!(step(&mut vault, &signer, request, "signer-a", YES).step, Step::AwaitingSeal);
}

#[test]
fn a_review_names_what_the_signer_was_shown_and_is_refused_when_that_is_not_what_the_request_holds() {
    let mut vault = vault();
    let signer = vault.let_in("signer-a", Some(home()));
    let request = sent(&mut vault, false, &[("signer-a", &signer)], 3_600);
    let saved = SignAction::SaveField { field: reference("signer-a/place"), value: FieldValue::Text("Orchard Lane".to_string()) };
    assert_eq!(step(&mut vault, &signer, request, "signer-a", saved).step, Step::Page);
    // No review stands: the yes is not taken.
    assert_eq!(step(&mut vault, &signer, request, "signer-a", YES).step, Step::ReviewRequired);
    let right = shown_to(&mut vault, &signer, request, "signer-a");
    assert_eq!(right.item_sha256, [BlobHash::of(ORIGINAL).0], "the signer read the frozen bytes");
    let review = |vault: &mut Vault, shown: Option<ReviewShown>| vault.call_as(&signer.key, verbs::SIGN, &SignArgs { request, recipient: reference("signer-a"), action: SignAction::Review, shown, next: None }, home());
    // A review that says nothing of what was shown, or names other bytes, other fields or another text, is refused.
    let other_bytes = ReviewShown { item_sha256: vec![BlobHash::of(b"another document").0], ..right.clone() };
    let other_fields = ReviewShown { fields: Vec::new(), ..right.clone() };
    let other_text = ReviewShown { disclosure_version: "esign.rules/0".to_string(), ..right.clone() };
    for wrong in [None, Some(other_bytes), Some(other_fields), Some(other_text)] {
        assert_eq!(refused(review(&mut vault, wrong.clone())).word.as_str(), "esign.review_mismatch", "{wrong:?}");
    }
    assert!(!words_of(&shown(&mut vault, request)).contains(&"reviewed"), "a refused review writes no review");
    assert_eq!(step(&mut vault, &signer, request, "signer-a", YES).step, Step::ReviewRequired);
    // The review of what the request holds is written with the rules' version and the hash of their bytes.
    done(review(&mut vault, Some(right.clone())), &verbs::SIGN);
    let after = shown(&mut vault, request);
    let evidence = after.events.iter().find_map(|row| match &row.event {
        EsignEvent::Reviewed { shown, .. } => shown.clone(),
        _ => None,
    });
    let expected = ReviewEvidence { item_sha256: right.item_sha256, fields: right.fields, disclosure_version: "esign.rules/1".to_string(), disclosure_sha256: BlobHash::of(pack_e_sign::RULES_SEED).0 };
    assert_eq!(evidence, Some(expected));
    // The signature's evidence records the version of the text agreed to, from the review that stands.
    assert_eq!(step(&mut vault, &signer, request, "signer-a", YES).step, Step::AwaitingSeal);
    let signed = shown(&mut vault, request).events.into_iter().find_map(|row| match row.event {
        EsignEvent::Signed { evidence, .. } => Some(evidence),
        _ => None,
    });
    assert_eq!(signed.and_then(|evidence| evidence.disclosure_version), Some("esign.rules/1".to_string()));
}

#[test]
fn a_pack_that_holds_esign_sign_and_esign_signature_put_saves_no_field_and_puts_no_image_in_a_persons_name() {
    let mut vault = vault_with_the_nested_caller();
    let signer = vault.let_in("signer-a", Some(home()));
    vault.give(Holder::person(signer.person.0), None, &[nested_caller::CALL], Reach::Vault);
    let request = sent(&mut vault, false, &[("signer-a", &signer)], 3_600);
    let as_the_signer = |action: SignAction| SignArgs { request, recipient: reference("signer-a"), action, shown: None, next: None };
    // The test pack's Grant shows it the request: a load in the signer's name, which sets nothing that is signed, lands.
    let loaded = through_the_pack(&mut vault, Some(&signer), verbs::SIGN, &as_the_signer(SignAction::Load));
    assert!(loaded.done.is_some(), "the test pack reaches the request: {loaded:?}");
    // A value and an image set what is signed: each is the signer's own direct act, and another body's call is refused.
    let saved = as_the_signer(SignAction::SaveField { field: reference("signer-a/place"), value: FieldValue::Text("chosen by the pack".to_string()) });
    let called = through_the_pack(&mut vault, Some(&signer), verbs::SIGN, &saved);
    assert_eq!(called.refused.as_deref(), Some("esign.not_a_direct_act"), "a field saved through another pack: {called:?}");
    let image = SignatureArgs { request, recipient: reference("signer-a"), image: png() };
    let called = through_the_pack(&mut vault, Some(&signer), verbs::SIGNATURE_PUT, &image);
    assert_eq!(called.refused.as_deref(), Some("esign.not_a_direct_act"), "an image put through another pack: {called:?}");
    let after = shown(&mut vault, request);
    assert!(after.values.is_empty() && !words_of(&after).contains(&"field_saved"), "no value was saved in the signer's name: {:?}", words_of(&after));
    assert_eq!(vault.stored_rows().iter().filter(|(key, _)| key.table == kinds::SIGNATURE_IMAGE).count(), 0, "no image was kept in the signer's name");
    vault.reopen();
    // The signer's own direct calls land.
    done(vault.call_as(&signer.key, verbs::SIGNATURE_PUT, &image, home()), &verbs::SIGNATURE_PUT);
    assert_eq!(signs(&mut vault, &signer, request, "signer-a").step, Step::AwaitingSeal);
}

#[test]
fn a_value_changed_between_the_signers_load_and_the_review_refuses_the_review_and_nothing_is_recorded_as_reviewed() {
    let mut vault = vault();
    let signer = vault.let_in("signer-a", Some(home()));
    let request = sent(&mut vault, false, &[("signer-a", &signer)], 3_600);
    let save = |text: &str| SignAction::SaveField { field: reference("signer-a/place"), value: FieldValue::Text(text.to_string()) };
    assert_eq!(step(&mut vault, &signer, request, "signer-a", save("Orchard Lane")).step, Step::Page);
    // The signer loads the page: what is shown is the items and the values the request holds at that moment.
    let shown_at_the_load = shown_to(&mut vault, &signer, request, "signer-a");
    // The value changes after the load, before the review.
    assert_eq!(step(&mut vault, &signer, request, "signer-a", save("Another Lane")).step, Step::Page);
    let review = |vault: &mut Vault, shown: ReviewShown| vault.call_as(&signer.key, verbs::SIGN, &SignArgs { request, recipient: reference("signer-a"), action: SignAction::Review, shown: Some(shown), next: None }, home());
    let stale = refused(review(&mut vault, shown_at_the_load));
    assert_eq!(stale.word.as_str(), "esign.review_mismatch", "a review of values that are no longer the request's: {stale:?}");
    assert!(!words_of(&shown(&mut vault, request)).contains(&"reviewed"), "nothing is recorded as reviewed");
    assert_eq!(step(&mut vault, &signer, request, "signer-a", YES).step, Step::ReviewRequired);
    // The review of the values as the request holds them now is written, with those values.
    let shown_now = shown_to(&mut vault, &signer, request, "signer-a");
    done(review(&mut vault, shown_now), &verbs::SIGN);
    let reviewed = shown(&mut vault, request).events.into_iter().find_map(|row| match row.event {
        EsignEvent::Reviewed { values, .. } => Some(values),
        _ => None,
    });
    assert_eq!(reviewed, Some([(reference("signer-a/place"), FieldValue::Text("Another Lane".to_string()))].into_iter().collect()));
}

#[test]
fn in_an_ordered_request_the_signer_names_who_is_next_and_that_recipients_turn_comes() {
    let mut vault = vault();
    let people = [vault.let_in("signer-a", Some(home())), vault.let_in("signer-b", Some(home())), vault.let_in("signer-c", Some(home()))];
    let request = sent(&mut vault, true, &[("signer-a", &people[0]), ("signer-b", &people[1]), ("signer-c", &people[2])], 3_600);
    let saved = SignAction::SaveField { field: reference("signer-a/place"), value: FieldValue::Text("Orchard Lane".to_string()) };
    step(&mut vault, &people[0], request, "signer-a", saved);
    step(&mut vault, &people[0], request, "signer-a", SignAction::Review);
    // The old rule, kept by the fold: the next signer named must be one who waits.
    let yes_naming = |next: &str| SignArgs { request, recipient: reference("signer-a"), action: YES, shown: None, next: Some(reference(next)) };
    let not_waiting = yes_naming("signer-a");
    let refusal = refused(vault.call_as(&people[0].key, verbs::SIGN, &not_waiting, home()));
    assert_eq!((refusal.word, refusal.why.as_str()), (words::REQUEST_INVALID, "next signer is not waiting"));
    // The first signer hands the turn to the third: the third acts, the second still waits.
    let handed_over: SignOutput = vault.done_by(Some(people[0].key), verbs::SIGN, &yes_naming("signer-c"), home());
    assert_eq!(handed_over.state.status, Status::Pending);
    let second = SignArgs { request, recipient: reference("signer-b"), action: SignAction::Load, shown: None, next: None };
    assert_eq!(refused(vault.call_as(&people[1].key, verbs::SIGN, &second, home())).word, words::NOT_YOUR_TURN);
    assert_eq!(step(&mut vault, &people[2], request, "signer-c", SignAction::Load).step, Step::Page);
}

#[test]
fn every_read_of_a_request_is_under_its_read_power_and_a_caller_who_may_not_see_it_hears_the_word_of_one_that_does_not_stand() {
    let mut vault = vault();
    name_the_sealer(&mut vault, GOOD);
    let signer = vault.let_in("signer-a", Some(home()));
    let request = sent(&mut vault, false, &[("signer-a", &signer)], 3_600);
    signs(&mut vault, &signer, request, "signer-a");
    vault.ticks(4);
    assert_eq!(shown(&mut vault, request).sealed.len(), 1);
    let unknown = Id::of(TEST, &[b"no such request"]);
    // At the same place, with no power to read the request: the item, the sealed copy and the report are refused
    // exactly as the request's own read is, for a request that stands and for one that does not.
    let guest = vault.let_in("guest-a", None);
    for id in [request, unknown] {
        let reads = [
            vault.call_as(&guest.key, verbs::READ, &RequestRef { request: id }, home()),
            vault.call_as(&guest.key, verbs::ITEM_READ, &ItemRange { request: id, item: 0, from: 0, len: 4 }, home()),
            vault.call_as(&guest.key, verbs::SEALED_READ, &SealedRange { request: id, item: 0, event: None, from: 0, len: 4 }, home()),
            vault.call_as(&guest.key, verbs::VERIFY, &ItemRef { request: id, item: 0, event: None }, home()),
        ];
        for answer in reads {
            assert_eq!(refused(answer).word.as_str(), "grant.missing_power");
        }
    }
    // With the power to sign alone, given by name: a caller the request names as no recipient is answered alike
    // for the request that stands and for one that does not. (The Gate holds such a call for a person before the
    // body runs; where the body answers, it is one word and one text: see the member who is not the recipient.)
    vault.give(Holder::person(guest.person.0), None, &[verbs::SIGN, verbs::SIGNATURE_PUT], Reach::Vault);
    let outcome = |answer: CallAnswer| match answer {
        CallAnswer::Held { .. } => "held".to_string(),
        other => { let refusal = refused(other); format!("{} {}", refusal.word, refusal.why) }
    };
    let as_the_signer = |id| SignArgs { request: id, recipient: reference("signer-a"), action: SignAction::Load, shown: None, next: None };
    let image = |id| SignatureArgs { request: id, recipient: reference("signer-a"), image: png() };
    let (stands, absent) = (outcome(vault.call_as(&guest.key, verbs::SIGN, &as_the_signer(request), home())), outcome(vault.call_as(&guest.key, verbs::SIGN, &as_the_signer(unknown), home())));
    assert_eq!(stands, absent);
    let (stands, absent) = (outcome(vault.call_as(&guest.key, verbs::SIGNATURE_PUT, &image(request), home())), outcome(vault.call_as(&guest.key, verbs::SIGNATURE_PUT, &image(unknown), home())));
    assert_eq!(stands, absent);
    // A member of the place who is not the recipient: the body answers, with one word and one text for both.
    let other = vault.let_in("signer-b", Some(home()));
    let (stands, absent) = (refused(vault.call_as(&other.key, verbs::SIGN, &as_the_signer(request), home())), refused(vault.call_as(&other.key, verbs::SIGN, &as_the_signer(unknown), home())));
    assert_eq!((stands.word.clone(), stands.why), (words::NO_SUCH_REQUEST, absent.why.clone()));
    assert_eq!(absent.word, words::NO_SUCH_REQUEST);
    let (stands, absent) = (refused(vault.call_as(&other.key, verbs::SIGNATURE_PUT, &image(request), home())), refused(vault.call_as(&other.key, verbs::SIGNATURE_PUT, &image(unknown), home())));
    assert_eq!((stands.word, stands.why), (absent.word, absent.why));
    // With the request's read power, a member of the place reads all four; in another place, none of them.
    let far = vault.let_in("reader-far", Some(elsewhere()));
    for (who, place, seen) in [(&signer, home(), true), (&far, elsewhere(), false)] {
        let answers = [
            vault.call_as(&who.key, verbs::READ, &RequestRef { request }, place),
            vault.call_as(&who.key, verbs::ITEM_READ, &ItemRange { request, item: 0, from: 0, len: 4 }, place),
            vault.call_as(&who.key, verbs::SEALED_READ, &SealedRange { request, item: 0, event: None, from: 0, len: 4 }, place),
            vault.call_as(&who.key, verbs::VERIFY, &ItemRef { request, item: 0, event: None }, place),
        ];
        for answer in answers {
            match seen {
                true => assert!(matches!(answer, CallAnswer::Done { .. }), "a reader of the request's place reads it: {answer:?}"),
                false => assert_eq!(refused(answer).word, words::NO_SUCH_REQUEST),
            }
        }
    }
}

#[test]
fn esign_reseal_is_the_owners_own_direct_act_and_a_member_who_holds_a_grant_that_names_it_is_refused() {
    let mut vault = vault();
    name_the_sealer(&mut vault, GOOD);
    let signer = vault.let_in("signer-a", Some(home()));
    let request = sent(&mut vault, false, &[("signer-a", &signer)], 3_600);
    signs(&mut vault, &signer, request, "signer-a");
    vault.ticks(4);
    vault.give(Holder::person(signer.person.0), None, &[verbs::RESEAL], Reach::Vault);
    let answer = vault.call_as(&signer.key, verbs::RESEAL, &RequestRef { request }, home());
    let refusal = match answer {
        // A member's act of this class may wait for the Owner first: his yes does not make it the Owner's own act.
        CallAnswer::Held { .. } => vault.confirm_every_open_ask().1.pop().expect("the member's reseal is refused after the yes"),
        other => refused(other),
    };
    assert_eq!(refusal.word.as_str(), "esign.owners_direct_act");
    assert!(!words_of(&shown(&mut vault, request)).contains(&"reseal_requested"), "no reseal was asked in the member's name");
    let asked: RequestState = vault.owner(verbs::RESEAL, &RequestRef { request }, home());
    assert_eq!(asked.status, Status::Completed, "the Owner's own call asks for the reseal");
}

#[test]
fn a_completion_as_the_signers_first_act_writes_the_evidence_of_access_and_no_signature() {
    let mut vault = vault();
    let signer = vault.let_in("signer-a", Some(home()));
    let request = sent(&mut vault, false, &[("signer-a", &signer)], 3_600);
    let no_yes = SignAction::Complete { stated_yes: false };
    assert_eq!(step(&mut vault, &signer, request, "signer-a", no_yes).step, Step::StatedYesRequired);
    assert_eq!(words_of(&shown(&mut vault, request)), ["drafted", "frozen", "viewed"], "the access is evidence, and nothing is signed");
    assert_eq!(step(&mut vault, &signer, request, "signer-a", YES).step, Step::ReviewRequired);
    assert_eq!(words_of(&shown(&mut vault, request)), ["drafted", "frozen", "viewed"], "viewed is written once");
}
