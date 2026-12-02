//! The seal work against fillers that fail in the ways a seal organ fails, each counted on the filler's side, and
//! one door against the real filler of the port.
use super::*;

/// A request of one signer, sent and signed: the seal is owed.
fn signed_request(vault: &mut Vault) -> Id {
    let signer = vault.let_in("signer-a", Some(home()));
    let request = sent(vault, false, &[("signer-a", &signer)], 3_600);
    assert_eq!(signs(vault, &signer, request, "signer-a").state.status, Status::AwaitingSeal);
    request
}

fn stored_sealed_copies(vault: &mut Vault) -> usize {
    let copies = vault.stored_rows().iter().filter(|(key, _)| key.table == kinds::SEALED).count();
    vault.reopen();
    copies
}

#[test]
fn a_report_that_passed_with_its_second_flag_false_and_sealed_bytes_that_are_the_frozen_bytes_unchanged_complete_nothing() {
    for mode in [Mode::SecondFlagFalse, Mode::BytesUnchanged] {
        let (mut vault, calls) = vault_sealed_by(mode);
        let request = signed_request(&mut vault);
        vault.ticks_and_refusals(4);
        let after = shown(&mut vault, request);
        assert!(calls.seals() >= 1, "the filler was asked");
        assert_eq!(after.state.status, Status::AwaitingSeal, "no seal that both reports did not verify, and none that added nothing, completes a request");
        assert!(!words_of(&after).contains(&"completed") && after.sealed.is_empty());
        assert_eq!(stored_sealed_copies(&mut vault), 0);
    }
}

#[test]
fn a_seal_interrupted_between_the_fillers_answer_and_the_commit_is_made_once_across_a_close_and_a_reopen() {
    let (mut vault, calls) = vault_sealed_by(Mode::GoneAfterTheFirstSeal);
    let request = signed_request(&mut vault);
    vault.ticks_and_refusals(3);
    // The filler answered with a sealed copy, and the try ended before its commit: nothing of it is stored.
    assert_eq!(calls.seals(), 1);
    assert_eq!(shown(&mut vault, request).state.status, Status::AwaitingSeal);
    assert_eq!(stored_sealed_copies(&mut vault), 0);
    vault.close();
    vault.reopen();
    vault.tick_after(20_000);
    vault.ticks_and_refusals(3);
    vault.close();
    vault.reopen();
    vault.ticks_and_refusals(3);
    let after = shown(&mut vault, request);
    assert_eq!(after.state.status, Status::Completed);
    assert_eq!(words_of(&after).iter().filter(|word| **word == "completed").count(), 1, "completed is written once");
    assert_eq!(calls.seals(), 2, "the interrupted try and the one that committed");
    assert_eq!(calls.operations()[0], calls.operations()[1], "both asked for the same seal of the same item");
    assert_eq!(stored_sealed_copies(&mut vault), 1, "one sealed copy is stored");
}

#[test]
fn a_fillers_fatal_answer_moves_the_request_to_seal_failed_with_the_fillers_word_and_esign_reseal_asks_again() {
    let (mut vault, calls) = vault_sealed_by(Mode::FatalOn(1));
    let request = signed_request(&mut vault);
    vault.ticks_and_refusals(3);
    vault.tick_after(20_000);
    vault.ticks_and_refusals(3);
    let failed = shown(&mut vault, request);
    assert_eq!(failed.state.status, Status::SealFailed);
    assert_eq!(failed.events.last().map(|row| &row.event), Some(&EsignEvent::SealFailed { code: "stand-sealer.will_not_seal".to_string() }), "the filler's own word is kept");
    assert_eq!(calls.seals(), 1, "a seal the filler says it will not make is not asked again by itself");
    // The expiry does not take a signed request whose seal failed.
    vault.tick_after(4_000_000);
    vault.ticks_and_refusals(3);
    assert_eq!(shown(&mut vault, request).state.status, Status::SealFailed);
    // The Owner asks again, and the same request is sealed.
    let asked: RequestState = vault.owner(verbs::RESEAL, &RequestRef { request }, home());
    assert_eq!(asked.status, Status::AwaitingSeal);
    vault.ticks_and_refusals(4);
    let after = shown(&mut vault, request);
    assert_eq!((after.state.status, after.sealed.len(), calls.seals()), (Status::Completed, 1, 2));
}

#[test]
fn a_reseal_that_failed_does_not_block_the_next_one() {
    let (mut vault, calls) = vault_sealed_by(Mode::FatalOn(2));
    let request = signed_request(&mut vault);
    vault.ticks_and_refusals(4);
    assert_eq!(shown(&mut vault, request).state.status, Status::Completed);
    let _: RequestState = vault.owner(verbs::RESEAL, &RequestRef { request }, home());
    vault.ticks_and_refusals(4);
    let failed = shown(&mut vault, request);
    assert_eq!((failed.state.status, failed.sealed.len()), (Status::Completed, 1), "the older sealed copy stands");
    assert_eq!(words_of(&failed).last(), Some(&"seal_failed"));
    // The failed reseal is no longer pending: the Owner asks once more, and a second copy is added.
    let _: RequestState = vault.owner(verbs::RESEAL, &RequestRef { request }, home());
    vault.ticks_and_refusals(4);
    let after = shown(&mut vault, request);
    assert_eq!((after.state.status, after.sealed.len(), calls.seals()), (Status::Completed, 2, 3));
}

#[test]
fn a_fillers_own_wait_is_honoured_before_the_next_try() {
    let (mut vault, calls) = vault_sealed_by(Mode::RetryAfter(120_000));
    let request = signed_request(&mut vault);
    vault.ticks_and_refusals(3);
    assert_eq!(calls.seals(), 1);
    // Past the vault's own wait (15 seconds) and before the filler's: no try.
    vault.tick_after(30_000);
    vault.ticks_and_refusals(3);
    assert_eq!((calls.seals(), shown(&mut vault, request).state.status), (1, Status::AwaitingSeal));
    vault.tick_after(100_000);
    vault.ticks_and_refusals(3);
    assert_eq!((calls.seals(), shown(&mut vault, request).state.status), (2, Status::Completed));
}

#[test]
fn esign_verify_and_the_copys_read_end_in_esign_no_sealer_here_when_the_filler_named_is_not_installed() {
    let mut vault = vault();
    let signer = vault.let_in("signer-a", Some(home()));
    let request = sent(&mut vault, false, &[("signer-a", &signer)], 3_600);
    // With a filler that fills the port and no sealed copy yet, the request holds no such copy.
    name_the_sealer(&mut vault, GOOD);
    let verify = |vault: &mut Vault| refused(vault.owner_answer(verbs::VERIFY, &ItemRef { request, item: 0, event: None }, home()));
    let read = |vault: &mut Vault| refused(vault.owner_answer(verbs::SEALED_READ, &SealedRange { request, item: 0, event: None, from: 0, len: 1 }, home()));
    assert_eq!((verify(&mut vault).word, read(&mut vault).word), (words::NO_SUCH_REQUEST, words::NO_SUCH_REQUEST));
    // With a filler NAMED that is not installed, the route says why there is none: no sealer here.
    name_the_sealer(&mut vault, "no-such-sealer");
    assert_eq!((verify(&mut vault).word, read(&mut vault).word), (words::NO_SEALER_HERE, words::NO_SEALER_HERE));
}

/// One door against the REAL filler of the port (the pack `seal`), which runs no organ yet: the half of sentence 3
/// that needs no sealed PDF.
#[test]
fn with_the_real_filler_and_no_organ_a_draft_with_fields_is_refused_by_the_fillers_word_and_a_signed_request_waits_for_its_seal() {
    let real = pack_document_seal::declaration();
    let mut vault = installed(Build::default().with_pack(declaration(), pack_e_sign::body()).with_pack(real.clone(), pack_document_seal::body()), &[declaration(), real]);
    name_the_sealer(&mut vault, "seal");
    let signer = vault.let_in("signer-a", Some(home()));
    // The pages cannot be read: a draft whose fields would lie on them is refused with the filler's own word.
    let with_fields = DraftArgs { document: document(&vault, false, &[("signer-a", &signer)], 3_600), originals: vec![Original::Pdf(ORIGINAL.to_vec())] };
    assert_eq!(refused(vault.owner_answer(verbs::DRAFT, &with_fields, home())).word.as_str(), "seal.organ_not_here");
    // A signer with no field needs no page: the request is sent, reviewed and signed, and owes its seal.
    let mut no_fields = document(&vault, false, &[("signer-a", &signer)], 3_600);
    no_fields.fields.clear();
    let request = send_document(&mut vault, no_fields);
    let read: Vec<u8> = done(vault.call_as(&signer.key, verbs::ITEM_READ, &ItemRange { request, item: 0, from: 0, len: ORIGINAL.len() as u64 }, home()), &verbs::ITEM_READ).0;
    let shown_to_the_signer = ReviewShown { item_sha256: vec![BlobHash::of(&read).0], fields: Vec::new(), disclosure_version: pack_e_sign::disclosure_version(), values_sha256: pack_e_sign::values_hash(&Default::default()) };
    done(vault.call_as(&signer.key, verbs::SIGN, &SignArgs { request, recipient: reference("signer-a"), action: SignAction::Review, shown: Some(shown_to_the_signer), next: None }, home()), &verbs::SIGN);
    assert_eq!(step(&mut vault, &signer, request, "signer-a", YES).state.status, Status::AwaitingSeal);
    // The real filler cannot seal: the request stays signed and waiting, and the owed work is tried again.
    let tries = |receipts: &[core_gate::types::Receipt]| receipts.iter().filter(|receipt| receipt.verb == verbs::SEAL_STEP && receipt.actor.kind == core_pack_api::decls::grant::HolderKind::Pack).count();
    let first = tries(&vault.ticks_and_refusals(3).0);
    vault.machine.later(20_000);
    let second = tries(&vault.ticks_and_refusals(3).0);
    assert!(first >= 1 && second >= 1, "the seal work was tried, and tried again after the wait: {first} then {second}");
    let waiting = shown(&mut vault, request);
    assert_eq!((waiting.state.status, waiting.sealed.len()), (Status::AwaitingSeal, 0));
}
