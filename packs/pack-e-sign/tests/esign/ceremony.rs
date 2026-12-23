//! The ceremony: a signer's act is the signer's own direct call, a review is evidence of what was shown, every
//! read of a request is judged by one rule, and a reseal is the Owner's own act.
use super::*;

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

/// An agent named as the recipient fills the field and reviews, and its yes is no signature: a person signs.
#[test]
fn an_agent_fills_its_field_and_its_yes_is_refused_as_no_signature() {
    let mut vault = vault();
    let agent = vault.let_in_agent("signer-a", Some(home()));
    let mut document = document(&vault, false, &[("signer-a", &agent)], 86_400);
    document.recipients[0].automated = true;
    let request = send_document(&mut vault, document);
    let saved = SignAction::SaveField { field: reference("signer-a/place"), value: FieldValue::Text("Orchard Lane".to_string()) };
    let mut act = |action| {
        let args = step_args(&mut vault, &agent, request, "signer-a", action);
        let answer = vault.call_as(&agent.key, verbs::SIGN, &args, home());
        vault.settled(answer).map_err(|(refusal, _)| refusal.word)
    };
    for action in [saved, SignAction::Review] {
        assert!(act(action).is_ok());
    }
    assert_eq!(act(YES).unwrap_err(), words::NEEDS_A_HUMAN);
}

// Guards against one person's signature image becoming another person's signature evidence in the sealed copy.
#[test]
fn a_signature_field_saves_only_an_image_bound_to_this_recipient_of_this_request() {
    let mut vault = vault();
    let (signer_a, signer_b) = (vault.let_in("signer-a", Some(home())), vault.let_in("signer-b", Some(home())));
    let mut doc = document(&vault, false, &[("signer-a", &signer_a), ("signer-b", &signer_b)], 3_600);
    for field in &mut doc.fields {
        field.meta = FieldMeta::Signature;
    }
    let request = send_document(&mut vault, doc);
    // signer-b's image, bound to signer-b of this request when it was put.
    let b_put: SignaturePut = vault.done_by(Some(signer_b.key), verbs::SIGNATURE_PUT, &SignatureArgs { request, recipient: reference("signer-b"), image: png() }, home());
    // signer-a names signer-b's image for signer-a's own signature field.
    let stolen = SignArgs {
        request,
        recipient: reference("signer-a"),
        action: SignAction::SaveField { field: reference("signer-a/place"), value: FieldValue::Signature { image_ref: b_put.image_ref.clone() } },
        shown: None,
        next: None,
    };
    let refusal = refused(vault.call_as(&signer_a.key, verbs::SIGN, &stolen, home()));
    assert_eq!(refusal.word, words::REQUEST_INVALID, "an image bound to another recipient is refused: {}", refusal.why);
    assert!(refusal.why.contains("not bound"), "the refusal names the unbound image: {}", refusal.why);
    assert!(shown(&mut vault, request).values.is_empty(), "no signature was saved in signer-a's name");
    // signer-a's own bound image saves on signer-a's field.
    let a_put: SignaturePut = vault.done_by(Some(signer_a.key), verbs::SIGNATURE_PUT, &SignatureArgs { request, recipient: reference("signer-a"), image: png() }, home());
    let own = SignAction::SaveField { field: reference("signer-a/place"), value: FieldValue::Signature { image_ref: a_put.image_ref } };
    assert_eq!(step(&mut vault, &signer_a, request, "signer-a", own).step, Step::Page, "an image bound to this recipient saves");
}

// Loss: an agent signs for a recipient the sender did not open to automated signing, binding the owner with no human signature.
#[test]
fn an_agent_may_sign_only_when_the_dial_is_open_and_the_request_opened_this_recipient() {
    let mut vault = vault();
    let agent = vault.let_in_agent("agent-a", Some(home()));
    let request = sent(&mut vault, false, &[("agent-a", &agent)], 3_600);
    done(vault.set(None, pack_e_sign::keys::AGENT_MAY_SIGN, core_pack_api::decls::setting::Value::Bool(true)), &core_pack_api::base::register::Name::new("setting.set"));
    let saved = SignAction::SaveField { field: reference("agent-a/place"), value: FieldValue::Text("Orchard Lane".to_string()) };
    let mut act = |action| {
        let args = step_args(&mut vault, &agent, request, "agent-a", action);
        let answer = vault.call_as(&agent.key, verbs::SIGN, &args, home());
        vault.settled(answer).map_err(|(refusal, _)| refusal.word)
    };
    assert!(act(saved).is_ok());
    assert!(act(SignAction::Review).is_ok());
    assert_eq!(act(YES).unwrap_err(), words::NEEDS_A_HUMAN);
    assert!(!words_of(&shown(&mut vault, request)).contains(&"signed"), "nothing is signed while this recipient is not opened to an automated sign act");
}

// Loss: a pack holding esign.sign puts a forged value into a person's name, and the request holds it as the signer's own.
#[test]
fn a_pack_that_holds_esign_sign_cannot_save_a_field_in_a_persons_name() {
    use proofs_host::calling_pack::{CALL, Called, TABLE_CALLED, calling};
    let (build, mut declarations) = build();
    let (caller, caller_body) = calling(verbs::SIGN);
    declarations.push(caller.clone());
    let mut vault = installed(build.with_pack(caller, caller_body), &declarations);
    let signer = vault.let_in("signer-a", Some(home()));
    vault.give(Holder::person(signer.person.0), None, &[CALL], Reach::Vault);
    let request = sent(&mut vault, false, &[("signer-a", &signer)], 3_600);
    vault.tick_after(1_000);
    let saved = SignAction::SaveField { field: reference("signer-a/place"), value: FieldValue::Text("Orchard Lane".to_string()) };
    let args = step_args(&mut vault, &signer, request, "signer-a", saved);
    let answer = vault.call_as(&signer.key, CALL, &args, home());
    vault.done_or_confirmed(answer, &CALL);
    let called_rows: Vec<Called> = vault.rows_of(&TABLE_CALLED);
    vault.reopen();
    let called = called_rows.last().expect("the calling pack kept its call");
    assert_eq!(called.refused.as_deref(), Some("esign.not_a_direct_act"), "{called:?}");
    assert_eq!(words_of(&shown(&mut vault, request)), ["drafted", "frozen"], "nothing was saved in the signer's name");
}
