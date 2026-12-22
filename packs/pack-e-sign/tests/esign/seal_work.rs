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
