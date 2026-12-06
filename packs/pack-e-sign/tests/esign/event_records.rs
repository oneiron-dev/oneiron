//! The events of a request are records of Memory's, and their chain holds on two copies of the vault.
use super::*;
use core_pack_api::rows::memory::{RecordBody, WriterClass};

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

#[test]
fn with_a_fork_standing_both_events_are_kept_the_reads_answer_the_sender_voids_and_every_other_append_is_refused_esign_chain_forked() {
    let mut vault = vault();
    name_the_sealer(&mut vault, GOOD);
    let (first_signer, second_signer) = (vault.let_in("signer-a", Some(home())), vault.let_in("signer-b", Some(home())));
    let request = sent(&mut vault, false, &[("signer-a", &first_signer), ("signer-b", &second_signer)], 3_600);
    let mut second = vault.pair_a_second_machine();
    vault.give_a_full_copy(&mut second);
    second.reopen();
    // Apart: one signer signs on the first machine, the other on the second. Each machine appends after "frozen".
    assert_eq!(signs(&mut vault, &first_signer, request, "signer-a").state.status, Status::Pending);
    assert_eq!(signs(&mut second, &second_signer, request, "signer-b").state.status, Status::Pending);
    vault.exchange_with(&mut second);
    let read = |machine: &mut Vault| -> RequestShown { proofs_host::decode(&done(machine.call_as(&first_signer.key, verbs::READ, &RequestRef { request }, home()), &verbs::READ).0) };
    for machine in [&mut vault, &mut second] {
        // Both chains of events stand on both machines: nothing signed is lost to a later stamp.
        let words = stored_event_words(machine);
        assert_eq!(words.iter().filter(|word| *word == "Signed").count(), 2, "both machines' signatures are kept: {words:?}");
        // The request's read answers: the state of the part both branches share, both branches, and the fork's word.
        let seen = read(machine);
        assert_eq!((seen.state.status, words_of(&seen)), (Status::Pending, vec!["drafted", "frozen"]), "the state is of the shared part");
        let fork = seen.fork.expect("the read says the chain is forked");
        assert_eq!(fork.word, "esign.chain_forked");
        let branches: std::collections::BTreeSet<[u8; 32]> = fork.events.iter().filter(|row| matches!(row.event, EsignEvent::Signed { .. })).map(|row| row.previous_sha256).collect();
        assert_eq!((fork.events.len(), branches.len()), (8, 2), "both branches are shown whole: {:?}", fork.events.iter().map(|row| row.event.receipt_word()).collect::<Vec<_>>());
        // Each signer reads the frozen bytes they signed; a sealed copy's read and the report answer as they do for
        // a request that has no sealed copy, and not with the fork's word.
        for signer in [&first_signer, &second_signer] {
            let bytes: Vec<u8> = done(machine.call_as(&signer.key, verbs::ITEM_READ, &ItemRange { request, item: 0, from: 0, len: ORIGINAL.len() as u64 }, home()), &verbs::ITEM_READ).0;
            assert_eq!(bytes, ORIGINAL, "the frozen bytes are read over the fork");
        }
        let no_copy = [
            refused(machine.call_as(&first_signer.key, verbs::SEALED_READ, &SealedRange { request, item: 0, event: None, from: 0, len: 4 }, home())),
            refused(machine.call_as(&first_signer.key, verbs::VERIFY, &ItemRef { request, item: 0, event: None }, home())),
        ];
        for refusal in no_copy {
            assert_eq!((refusal.word, refusal.why.as_str()), (words::NO_SUCH_REQUEST, "the request holds no such sealed copy of that item"));
        }
        // An act that would extend the chain is refused with the fork's word: a sign step, an image, an extend.
        let again = SignArgs { request, recipient: reference("signer-a"), action: SignAction::Decline { reason: "after the fork".to_string() }, shown: None, next: None };
        assert_eq!(refused(machine.call_as(&first_signer.key, verbs::SIGN, &again, home())).word.as_str(), "esign.chain_forked");
        let image = SignatureArgs { request, recipient: reference("signer-a"), image: png() };
        assert_eq!(refused(machine.call_as(&first_signer.key, verbs::SIGNATURE_PUT, &image, home())).word.as_str(), "esign.chain_forked");
    }
    let later = vault.now() / 1_000 + 200_000;
    assert_eq!(refused(vault.owner_answer(verbs::EXTEND, &ExtendArgs { request, expires_at: later }, home())).word.as_str(), "esign.chain_forked");
    // While the fork stands the request starts no seal.
    vault.ticks_and_refusals(4);
    assert!(!stored_event_words(&mut vault).contains(&"Sealed".to_string()), "no seal while the fork stands");
    assert_eq!(vault.stored_rows().iter().filter(|(key, _)| key.table == kinds::SEALED).count(), 0, "no sealed copy is written");
    vault.reopen();
    // The sender voids over the fork: the request ends on both machines, and both branches stay shown.
    let voided: RequestState = vault.owner(verbs::VOID, &VoidArgs { request, reason: "two machines signed apart".to_string() }, home());
    assert_eq!(voided.status, Status::Voided);
    vault.exchange_with(&mut second);
    for machine in [&mut vault, &mut second] {
        let seen = read(machine);
        assert_eq!(seen.state.status, Status::Voided, "the void ends the request whatever the branches say");
        let fork = seen.fork.expect("the fork still stands and is shown");
        let words: Vec<&str> = fork.events.iter().map(|row| row.event.receipt_word()).collect();
        assert_eq!((words.iter().filter(|word| **word == "signed").count(), words.iter().filter(|word| **word == "voided").count()), (2, 1), "both signatures and the void are kept: {words:?}");
        let listed: Listed = machine.done_by(Some(first_signer.key), verbs::LIST, &ListArgs {}, home());
        assert_eq!(listed.requests.iter().map(|listed| listed.status).collect::<Vec<_>>(), [Status::Voided]);
    }
    let twice = refused(vault.owner_answer(verbs::VOID, &VoidArgs { request, reason: "again".to_string() }, home()));
    assert_eq!(twice.word, words::REQUEST_INVALID, "an ended request is not voided again: {twice:?}");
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

/// The stored records of the pack's events in the chain's order: each event's word and the class of the writer
/// Memory keeps for it.
fn stored_event_writers(vault: &mut Vault) -> Vec<(&'static str, WriterClass)> {
    let rows = vault.stored_rows();
    vault.reopen();
    let mut events: Vec<(u64, &'static str, WriterClass)> = rows.into_iter().filter(|(key, row)| key.table.as_str() == "memory.record" && row.kind == kinds::EVENT).map(|(_, row)| {
        let body: RecordBody = row.read().expect("an event's record reads as a record");
        let event: EsignEventRow = serde_json::from_str(&body.fields[pack_e_sign::EVENT_FIELD]).expect("the record holds the event");
        (event.sequence, event.event.receipt_word(), body.writer.class)
    }).collect();
    events.sort();
    events.into_iter().map(|(_, word, class)| (word, class)).collect()
}

#[test]
fn an_event_another_body_chose_stands_in_memory_as_an_agents_and_a_persons_own_direct_act_as_a_humans() {
    let mut vault = vault_with_the_nested_caller();
    let signer = vault.let_in("signer-a", Some(home()));
    // The Owner drafts by their own call. The send, the extend and the void are then made by the test pack's body
    // with inputs it was handed: the proved actor of each is the Owner, and the call is another body's.
    let args = DraftArgs { document: document(&vault, false, &[("signer-a", &signer)], 3_600), originals: vec![Original::Pdf(ORIGINAL.to_vec())] };
    let drafted: RequestState = vault.owner(verbs::DRAFT, &args, home());
    let request = drafted.request;
    let sent = through_the_pack(&mut vault, None, verbs::SEND, &RequestRef { request });
    assert!(sent.done.is_some(), "the send through the test pack: {sent:?}");
    // The signer saves a value by their own direct call (through another body it is refused: see the ceremony).
    let saved = SignAction::SaveField { field: reference("signer-a/place"), value: FieldValue::Text("Orchard Lane".to_string()) };
    assert_eq!(step(&mut vault, &signer, request, "signer-a", saved).step, Step::Page);
    let later = vault.now() / 1_000 + 200_000;
    let extended = through_the_pack(&mut vault, None, verbs::EXTEND, &ExtendArgs { request, expires_at: later });
    assert!(extended.done.is_some(), "the extend through the test pack: {extended:?}");
    let voided = through_the_pack(&mut vault, None, verbs::VOID, &VoidArgs { request, reason: "chosen by the pack".to_string() });
    assert!(voided.done.is_some(), "the void through the test pack: {voided:?}");
    use WriterClass::{Agent, Human};
    let expected = [("drafted", Human), ("frozen", Agent), ("viewed", Human), ("field_saved", Human), ("extended", Agent), ("voided", Agent)];
    assert_eq!(stored_event_writers(&mut vault), expected, "only a person's own direct act is written as a human's");
}

#[test]
fn an_event_whose_moment_is_before_the_last_events_is_refused_and_nothing_is_written() {
    let mut vault = vault();
    let signer = vault.let_in("signer-a", Some(home()));
    vault.tick_after(60_000);
    let request = sent(&mut vault, false, &[("signer-a", &signer)], 3_600);
    let before = shown(&mut vault, request);
    // The machine's clock is set back behind the last event.
    let now = vault.now();
    vault.machine.at(now - 30_000);
    let early = refused(vault.owner_answer(verbs::VOID, &VoidArgs { request, reason: "too early".to_string() }, home()));
    assert_eq!((early.word, early.why.as_str()), (words::REQUEST_INVALID, "event clock moved backwards"));
    vault.machine.at(now + 1_000);
    let after = shown(&mut vault, request);
    assert_eq!((after.state, after.events), (before.state, before.events), "the refused event wrote nothing");
    // With the clock right again the same act lands.
    let voided: RequestState = vault.owner(verbs::VOID, &VoidArgs { request, reason: "in time".to_string() }, home());
    assert_eq!(voided.status, Status::Voided);
}

#[test]
fn a_step_that_writes_no_event_writes_no_row_and_arms_nothing() {
    let mut vault = vault();
    let signer = vault.let_in("signer-a", Some(home()));
    let request = sent(&mut vault, false, &[("signer-a", &signer)], 3_600);
    let rows_before = vault.stored_rows();
    vault.reopen();
    vault.tick_after(2_000);
    // The load of the page is no real action of the reader: it writes no event.
    let loaded = step(&mut vault, &signer, request, "signer-a", SignAction::Load);
    assert_eq!((loaded.step, loaded.state.events), (Step::Page, 2));
    let rows_after = vault.stored_rows();
    vault.reopen();
    type Rows = Vec<(RowKey, core_pack_api::rows::store::Row)>;
    let of_the_pack = |rows: &Rows| -> Rows { rows.iter().filter(|(key, row)| key.table.as_str().starts_with("esign.") || row.kind.as_str().starts_with("esign.")).cloned().collect() };
    assert!(of_the_pack(&rows_before).len() >= 4, "the request's row, its item and its two events stand: {}", of_the_pack(&rows_before).len());
    assert_eq!(of_the_pack(&rows_before), of_the_pack(&rows_after), "no row of the pack was written again, the request's row with its stamp included");
    let armed = |rows: &Rows| -> Rows { rows.iter().filter(|(key, _)| key.table.as_str().starts_with("schedule.")).cloned().collect() };
    assert!(!armed(&rows_before).is_empty(), "the expiry stands armed in a row of the schedule");
    assert_eq!(armed(&rows_before), armed(&rows_after), "the expiry was not armed again");
}

/// The old fix 9608, over a fork: a completed request is not voided. One machine seals the request while the other
/// appends at the same place; when they meet, the sender's void is refused with the pack's word and writes nothing.
#[test]
fn the_senders_void_over_a_fork_one_of_whose_branches_was_sealed_is_refused_esign_request_ended() {
    let mut vault = vault();
    name_the_sealer(&mut vault, GOOD);
    let signer = vault.let_in("signer-a", Some(home()));
    let request = sent(&mut vault, false, &[("signer-a", &signer)], 3_600);
    let mut second = vault.pair_a_second_machine();
    vault.give_a_full_copy(&mut second);
    second.reopen();
    // Apart: on the first machine the signer signs and the seal is made; on the second the signer saves another value.
    assert_eq!(signs(&mut vault, &signer, request, "signer-a").state.status, Status::AwaitingSeal);
    vault.ticks_and_refusals(4);
    assert_eq!(shown(&mut vault, request).state.status, Status::Completed, "the first machine sealed the request");
    let other = SignAction::SaveField { field: reference("signer-a/place"), value: FieldValue::Text("Mill Road".to_string()) };
    assert_eq!(step(&mut second, &signer, request, "signer-a", other).step, Step::Page);
    vault.exchange_with(&mut second);
    for machine in [&mut vault, &mut second] {
        let met: RequestShown = machine.done_by(Some(signer.key), verbs::READ, &RequestRef { request }, home());
        let branches = met.fork.expect("the two machines' events fork the chain").events;
        assert!(branches.iter().any(|row| matches!(row.event, EsignEvent::Sealed { .. })), "one branch holds the seal");
        assert_eq!((met.state.status, met.sealed.len()), (Status::Completed, 1), "the sealed branch decides the status shown beside its sealed copy");
        let listed: Listed = machine.done_by(Some(signer.key), verbs::LIST, &ListArgs {}, home());
        assert_eq!(listed.requests.iter().map(|listed| listed.status).collect::<Vec<_>>(), [Status::Completed], "the list shows what the read shows");
        let again = SignArgs { request, recipient: reference("signer-a"), action: SignAction::Review, shown: None, next: None };
        assert_eq!(refused(machine.call_as(&signer.key, verbs::SIGN, &again, home())).word, words::REQUEST_ENDED, "no sign step over a sealed branch");
    }
    // The sender voids on the sender's own machine: refused, and after the next exchange no machine holds a void.
    let refusal = refused(vault.owner_answer(verbs::VOID, &VoidArgs { request, reason: "after the seal".to_string() }, home()));
    assert_eq!(refusal.word, words::REQUEST_ENDED, "a request sealed on a branch is not voided: {refusal:?}");
    vault.exchange_with(&mut second);
    for machine in [&mut vault, &mut second] {
        let seen: RequestShown = machine.done_by(Some(signer.key), verbs::READ, &RequestRef { request }, home());
        let words: Vec<&str> = seen.fork.expect("the fork stands and is shown").events.iter().map(|row| row.event.receipt_word()).collect();
        assert!(words.contains(&"completed") && !words.contains(&"voided"), "the seal stands and no void is written: {words:?}");
    }
}
