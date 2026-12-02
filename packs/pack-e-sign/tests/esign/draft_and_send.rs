//! The draft and the send: what a draft is taken with, what the send says of itself, a discard that stays one.
use super::*;

#[test]
fn the_send_fixes_the_version_and_marks_no_recipient_sent_while_no_notice_leaves() {
    let mut vault = vault();
    let signer = vault.let_in("signer-a", Some(home()));
    let request = sent(&mut vault, false, &[("signer-a", &signer)], 3_600);
    let after = shown(&mut vault, request);
    assert_eq!(after.state.status, Status::Pending);
    for (recipient, state) in &after.recipients {
        assert_eq!(state.delivery, DeliveryStatus::Unsent, "no notice left for {recipient}: nothing says it was sent");
    }
}

#[test]
fn a_draft_is_taken_only_with_bytes_that_begin_as_a_pdf() {
    let mut vault = vault();
    let signer = vault.let_in("signer-a", Some(home()));
    for bytes in [Vec::new(), b"plain words, no PDF".to_vec()] {
        let args = DraftArgs { document: document(&vault, false, &[("signer-a", &signer)], 3_600), originals: vec![Original::Pdf(bytes)] };
        let refusal = refused(vault.owner_answer(verbs::DRAFT, &args, home()));
        assert_eq!((refusal.word, refusal.why.as_str()), (words::REQUEST_INVALID, "signing item is not a PDF"));
    }
    let listed: Listed = vault.owner(verbs::LIST, &ListArgs {}, home());
    assert!(listed.requests.is_empty(), "a refused draft wrote nothing");
}

#[test]
fn a_draft_claims_no_file_and_the_request_its_evidence_and_its_copies_are_bound_to_the_hash_of_the_bytes() {
    let (mut vault, _) = vault_sealed_by(Mode::Seals);
    let signer = vault.let_in("signer-a", Some(home()));
    // A caller who names an item (a file it says the bytes are) is refused: nothing checks such a claim today.
    let mut claims = document(&vault, false, &[("signer-a", &signer)], 3_600);
    claims.items = vec![EsignItem { sha256: BlobHash::of(b"some other file").0, len: 15 }];
    let refusal = refused(vault.owner_answer(verbs::DRAFT, &DraftArgs { document: claims, originals: vec![Original::Pdf(ORIGINAL.to_vec())] }, home()));
    assert_eq!((refusal.word, refusal.why.as_str()), (words::REQUEST_INVALID, "a draft names no item: its items are made from the bytes handed in"));
    // The request's one item is the hash and the length of the bytes handed in; the send fixes that hash.
    let request = sent(&mut vault, false, &[("signer-a", &signer)], 3_600);
    let bound = EsignItem { sha256: BlobHash::of(ORIGINAL).0, len: ORIGINAL.len() as u64 };
    assert_eq!(shown(&mut vault, request).document.items, [bound.clone()]);
    signs(&mut vault, &signer, request, "signer-a");
    vault.ticks(4);
    let after = shown(&mut vault, request);
    // The review and the signature name the same hash, and the sealed copy begins with those bytes.
    for row in &after.events {
        match &row.event {
            EsignEvent::Reviewed { items, .. } | EsignEvent::Signed { items, .. } => assert_eq!(items, &[bound.clone()]),
            _ => {}
        }
    }
    let copy: Vec<u8> = done(vault.owner_answer(verbs::SEALED_READ, &SealedRange { request, item: 0, event: None, from: 0, len: bound.len }, home()), &verbs::SEALED_READ).0;
    assert_eq!(BlobHash::of(&copy).0, bound.sha256, "the sealed copy's first bytes are the frozen bytes");
}
