//! The events of a request are records of Memory's, and their chain holds on two copies of the vault.
use super::*;

/// The stored records of the pack's events, each read back as the event's own word.
fn stored_event_words(vault: &mut Vault) -> Vec<String> {
    let mut words: Vec<String> = vault.stored_rows().into_iter().filter(|(key, row)| key.table.as_str() == "memory.record" && row.kind == kinds::EVENT).map(|(_, row)| event_word(&row.body)).collect();
    vault.reopen();
    words.sort();
    words
}

/// The word of the event a stored record holds: the record carries the event as JSON, a variant by its name.
fn event_word(body: &[u8]) -> String {
    let text = String::from_utf8_lossy(body);
    ["Drafted", "Viewed", "FieldSaved", "Reviewed", "Signed", "Voided", "Extended", "Sealed", "Expired"].into_iter().find(|word| text.contains(&format!("\"{word}\""))).unwrap_or("?").to_string()
}

/// The old fix 9608 and the expiry over a fork: one machine expires the request while the other appends at the same
/// place; when they meet, the read and the list say "expired", a sign step and the sender's void are refused with
/// `esign.request_ended`, and nothing is written.
#[test]
fn over_a_fork_one_of_whose_branches_expired_the_read_and_list_say_expired_and_sign_and_void_are_refused_esign_request_ended() {
    let mut vault = vault();
    let signer = vault.let_in("signer-a", Some(home()));
    let request = sent(&mut vault, false, &[("signer-a", &signer)], 600);
    let mut second = vault.pair_a_second_machine();
    vault.give_a_full_copy(&mut second);
    second.reopen();
    // Apart: on the second machine the signer saves a value in time; on the first the window ends and the request expires.
    let other = SignAction::SaveField { field: reference("signer-a/place"), value: FieldValue::Text("Mill Road".to_string()) };
    assert_eq!(step(&mut second, &signer, request, "signer-a", other).step, Step::Page);
    vault.tick_after(601_000);
    vault.ticks(3);
    assert_eq!(shown(&mut vault, request).state.status, Status::Expired, "the first machine expired the request");
    vault.exchange_with(&mut second);
    for machine in [&mut vault, &mut second] {
        let met: RequestShown = machine.done_by(Some(signer.key), verbs::READ, &RequestRef { request }, home());
        let branches = met.fork.expect("the two machines' events fork the chain").events;
        assert!(branches.iter().any(|row| matches!(row.event, EsignEvent::Expired { .. })), "one branch holds the expiry");
        assert_eq!(met.state.status, Status::Expired, "the expired branch decides the status");
        let listed: Listed = machine.done_by(Some(signer.key), verbs::LIST, &ListArgs {}, home());
        assert_eq!(listed.requests.iter().map(|listed| listed.status).collect::<Vec<_>>(), [Status::Expired]);
        let again = SignArgs { request, recipient: reference("signer-a"), action: SignAction::Review, shown: None, next: None };
        assert_eq!(refused(machine.call_as(&signer.key, verbs::SIGN, &again, home())).word, words::REQUEST_ENDED, "no sign step over an expired branch");
    }
    let events_before = stored_event_words(&mut vault);
    let refusal = refused(vault.owner_answer(verbs::VOID, &VoidArgs { request, reason: "after the expiry".to_string() }, home()));
    assert_eq!(refusal.word, words::REQUEST_ENDED, "a request expired on a branch is not voided: {refusal:?}");
    assert_eq!(stored_event_words(&mut vault), events_before, "the refused void and sign steps wrote no event");
    assert!(!events_before.contains(&"Voided".to_string()), "no void stands");
}
