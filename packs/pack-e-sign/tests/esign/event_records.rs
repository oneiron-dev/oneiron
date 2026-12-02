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
    ["Drafted", "Viewed", "FieldSaved", "Reviewed", "Signed", "Voided", "Extended", "Sealed"].into_iter().find(|word| text.contains(&format!("\"{word}\""))).unwrap_or("?").to_string()
}

#[test]
fn two_machines_that_each_append_at_the_same_place_both_keep_their_event_and_the_request_answers_esign_chain_forked() {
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
    // Both chains of events stand on both machines: nothing signed is lost to a later stamp.
    for machine in [&mut vault, &mut second] {
        let words = stored_event_words(machine);
        assert_eq!(words.iter().filter(|word| *word == "Signed").count(), 2, "both machines' signatures are kept: {words:?}");
        // A member reads on either machine (on the second, the test set-up's Owner call is the machine's own).
        let read = refused(machine.call_as(&first_signer.key, verbs::READ, &RequestRef { request }, home()));
        assert_eq!(read.word.as_str(), "esign.chain_forked", "a forked request answers a word of its own: {read:?}");
    }
    // While the fork stands the request takes no signature and starts no seal.
    let again = SignArgs { request, recipient: reference("signer-a"), action: SignAction::Load, shown: None, next: None };
    assert_eq!(refused(vault.call_as(&first_signer.key, verbs::SIGN, &again, home())).word.as_str(), "esign.chain_forked");
    vault.ticks_and_refusals(4);
    assert!(!stored_event_words(&mut vault).contains(&"Sealed".to_string()), "no seal while the fork stands");
    assert_eq!(vault.stored_rows().iter().filter(|(key, _)| key.table == kinds::SEALED).count(), 0, "no sealed copy is written");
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
