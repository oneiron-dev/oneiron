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

#[test]
fn a_discarded_draft_does_not_come_back_from_a_second_copy_of_the_vault() {
    let mut vault = vault();
    let member = vault.let_in("signer-a", Some(home()));
    let args = DraftArgs { document: document(&vault, false, &[("signer-a", &member)], 3_600), originals: vec![Original::Pdf(ORIGINAL.to_vec())] };
    let drafted: RequestState = vault.owner(verbs::DRAFT, &args, home());
    let request = drafted.request;
    // A second edit of the draft: its events are more than the first one.
    let _: RequestState = vault.owner(verbs::RECIPIENTS_SET, &RecipientsArgs { request, recipients: args.document.recipients.clone() }, home());
    let mut second = vault.pair_a_second_machine();
    vault.give_a_full_copy(&mut second);
    second.reopen();
    let read = |machine: &mut Vault| machine.call_as(&member.key, verbs::READ, &RequestRef { request }, home());
    for machine in [&mut vault, &mut second] {
        let seen: RequestShown = proofs_host::decode(&done(read(machine), &verbs::READ).0);
        assert_eq!(seen.state.status, Status::Draft, "both copies hold the draft");
    }
    // The Owner discards it on the first machine: no word and no byte of it stays there.
    let answer = vault.owner_answer(verbs::DRAFT_DISCARD, &RequestRef { request }, home());
    vault.done_or_confirmed(answer, &verbs::DRAFT_DISCARD);
    assert_eq!(refused(read(&mut vault)).word, words::NO_SUCH_REQUEST);
    assert!(vault.tables_holding(TITLE.as_bytes()).is_empty(), "no row of the first machine holds the draft's words");
    assert!(vault.large_bytes_holding(b"orchard cottage lease").is_empty(), "nor its bytes");
    vault.reopen();
    // The machines meet, twice: the draft comes back on neither.
    for _ in 0..2 {
        vault.exchange_after_an_erase_with(&mut second);
    }
    for machine in [&mut vault, &mut second] {
        assert_eq!(refused(read(machine)).word, words::NO_SUCH_REQUEST, "the discarded draft is read on neither machine");
        let listed: Listed = machine.done_by(Some(member.key), verbs::LIST, &ListArgs {}, home());
        assert!(listed.requests.is_empty(), "and is listed on neither: {listed:?}");
    }
    assert!(vault.tables_holding(TITLE.as_bytes()).is_empty(), "the words did not come back to the first machine");
    vault.reopen();
    let on_the_second = second.tables_holding(TITLE.as_bytes());
    assert!(on_the_second.is_empty(), "the second machine keeps no word of the discarded draft: {on_the_second:?}");
    assert!(second.large_bytes_holding(b"orchard cottage lease").is_empty(), "nor its bytes");
    second.reopen();
    let left: Vec<String> = second.stored_rows().into_iter().filter(|(key, row)| key.table.as_str().starts_with("esign.") || row.kind.as_str().starts_with("esign.")).map(|(key, _)| key.table.as_str().to_string()).collect();
    assert_eq!(left, ["esign.request"], "what stays on each machine is the fence: one row that holds a state and no word");
}

#[test]
fn a_draft_edited_on_a_second_copy_after_the_first_copys_discard_is_discarded_on_both_when_they_meet() {
    let mut vault = vault();
    let member = vault.let_in("signer-a", Some(home()));
    let args = DraftArgs { document: document(&vault, false, &[("signer-a", &member)], 3_600), originals: vec![Original::Pdf(ORIGINAL.to_vec())] };
    let drafted: RequestState = vault.owner(verbs::DRAFT, &args, home());
    let request = drafted.request;
    let mut second = vault.pair_a_second_machine();
    vault.give_a_full_copy(&mut second);
    second.reopen();
    // Apart: the Owner discards the draft on the first machine, and after that a member edits it on the second,
    // which has not heard of the discard. The edit writes the request's row with a later stamp than the fence.
    let answer = vault.owner_answer(verbs::DRAFT_DISCARD, &RequestRef { request }, home());
    vault.done_or_confirmed(answer, &verbs::DRAFT_DISCARD);
    vault.reopen();
    second.tick_after(5_000);
    let edited: RequestState = second.done_by(Some(member.key), verbs::RECIPIENTS_SET, &RecipientsArgs { request, recipients: args.document.recipients.clone() }, home());
    assert_eq!((edited.status, edited.events), (Status::Draft, 2), "the second copy took the edit: it had not met the first");
    for _ in 0..2 {
        vault.exchange_after_an_erase_with(&mut second);
    }
    // The fence wins: the draft's records carry Memory's mark of the delete, and a later row does not bring it back.
    for (machine, name) in [(&mut vault, "first"), (&mut second, "second")] {
        let read = refused(machine.call_as(&member.key, verbs::READ, &RequestRef { request }, home()));
        assert_eq!(read.word, words::NO_SUCH_REQUEST, "the discarded draft is read on neither machine ({name}): {read:?}");
        let listed: Listed = machine.done_by(Some(member.key), verbs::LIST, &ListArgs {}, home());
        assert!(listed.requests.is_empty(), "and is listed on neither ({name}): {listed:?}");
        let send = refused(machine.call_as(&member.key, verbs::RECIPIENTS_SET, &RecipientsArgs { request, recipients: args.document.recipients.clone() }, home()));
        assert_eq!(send.word, words::NO_SUCH_REQUEST, "and takes no further edit ({name})");
    }
    for (machine, name) in [(&mut vault, "first"), (&mut second, "second")] {
        let holding = machine.tables_holding(TITLE.as_bytes());
        machine.reopen();
        let left: Vec<String> = machine.stored_rows().into_iter().filter(|(key, row)| key.table.as_str().starts_with("esign.") || row.kind.as_str().starts_with("esign.")).map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect();
        machine.reopen();
        assert!(holding.is_empty(), "no row of the {name} machine holds a word of the draft or of its edit: {holding:?}");
        assert_eq!(left, ["esign.request (esign.request)"], "what stays on the {name} machine is the request's one row, which holds a state and no word");
    }
}

/// A call that may be held names the rows its request is made from (`ActInput::binds`): a member's `esign.send`
/// names the request's row and its first event's record. The yes covers those rows as they stood at the ask: a
/// draft that changed in between is not sent on the older yes.
#[test]
fn a_held_send_names_the_requests_rows_and_a_draft_changed_before_the_yes_is_not_sent() {
    use core_pack_api::ActInput;
    use core_pack_api::rows::memory::{RecordId, record_key};
    let mut vault = vault();
    let member = vault.let_in("signer-a", Some(home()));
    vault.give(Holder::person(member.person.0), None, &[verbs::SEND], Reach::Vault);
    let args = DraftArgs { document: document(&vault, false, &[("signer-a", &member)], 3_600), originals: vec![Original::Pdf(ORIGINAL.to_vec())] };
    let send = |vault: &mut Vault, request: Id| {
        let frame = ActInput { args: postcard::to_allocvec(&RequestRef { request }).expect("plain data"), binds: vec![record_key(RecordId(request)), RowKey::by_id(kinds::REQUEST, request)], ..ActInput::default() };
        vault.call(Some(member.key), verbs::SEND, frame, home())
    };
    // The yes over the rows as they stood at the ask: the request is frozen, once.
    let untouched: RequestState = vault.done_by(Some(member.key), verbs::DRAFT, &args, home());
    let held = send(&mut vault, untouched.request);
    assert!(matches!(held, CallAnswer::Held { .. }), "a member's send waits for the Owner: {held:?}");
    vault.done_or_confirmed(held, &verbs::SEND);
    assert_eq!(words_of(&shown(&mut vault, untouched.request)), ["drafted", "frozen"]);
    // A second draft is edited between the ask and the yes: the yes runs nothing, and the draft stays a draft.
    vault.tick_after(1_000);
    let edited: RequestState = vault.done_by(Some(member.key), verbs::DRAFT, &args, home());
    let held = send(&mut vault, edited.request);
    assert!(matches!(held, CallAnswer::Held { .. }));
    let _: RequestState = vault.owner(verbs::FIELDS_PLACE, &FieldsArgs { request: edited.request, fields: Vec::new() }, home());
    let (receipts, _) = vault.confirm_every_open_ask();
    let dropped: Vec<_> = receipts.iter().filter(|receipt| receipt.verb == verbs::SEND).map(|receipt| receipt.word.clone()).collect();
    assert_eq!(dropped, [Some(Name::new("gate.envelope_changed"))], "the yes meets a named row that changed, and the send is dropped: {receipts:?}");
    let after = shown(&mut vault, edited.request);
    assert_eq!((after.state.status, after.document.fields.len()), (Status::Draft, 0), "the changed draft was not sent on the older yes");
}

/// The discard's inner delete names the request's row and its first event's record. An image is put only on a sent
/// request, and the send writes the request's row: so a draft that was sent, and whose signer put an image, between
/// a discard's ask and its yes is not deleted on the older yes, image and all.
#[test]
fn a_held_discard_deletes_nothing_of_a_draft_that_was_sent_and_given_an_image_before_the_yes() {
    let mut vault = vault();
    let (member, signer) = (vault.let_in("member-a", Some(home())), vault.let_in("signer-a", Some(home())));
    let args = DraftArgs { document: document(&vault, false, &[("signer-a", &signer)], 3_600), originals: vec![Original::Pdf(ORIGINAL.to_vec())] };
    let drafted: RequestState = vault.owner(verbs::DRAFT, &args, home());
    let request = drafted.request;
    let image = SignatureArgs { request, recipient: reference("signer-a"), image: png() };
    // A draft holds no image: the turn of a recipient comes with the send.
    let early = refused(vault.call_as(&signer.key, verbs::SIGNATURE_PUT, &image, home()));
    assert_eq!((early.word, early.why.as_str()), (words::REQUEST_INVALID, "recipient turn unavailable"));
    // A member who was given the core's delete by name asks to discard the Owner's draft: the delete of another
    // person's records waits for a yes.
    vault.give(Holder::person(member.person.0), None, &[core_pack_api::decls::grant::powers::DELETE], Reach::Vault);
    let held = vault.call_as(&member.key, verbs::DRAFT_DISCARD, &RequestRef { request }, home());
    assert!(matches!(held, CallAnswer::Held { .. }), "the discard of another person's draft waits: {held:?}");
    // Before the yes the Owner sends the draft and the signer puts an image.
    let _: RequestState = vault.owner(verbs::SEND, &RequestRef { request }, home());
    done(vault.call_as(&signer.key, verbs::SIGNATURE_PUT, &image, home()), &verbs::SIGNATURE_PUT);
    let (receipts, refusals) = vault.confirm_every_open_ask();
    // The yes meets a named row that changed (the send wrote the request's row): the delete runs nothing.
    let delete: Vec<_> = receipts.iter().filter(|receipt| receipt.verb.as_str() == "memory.delete").map(|receipt| receipt.word.clone()).collect();
    assert_eq!(delete, [Some(Name::new("gate.envelope_changed"))], "the held delete is dropped: {receipts:?}");
    assert_eq!(refusals.iter().map(|refusal| refusal.word.clone()).collect::<Vec<_>>(), [words::REQUEST_ENDED], "and the discard ends: a sent request is voided, not discarded");
    let after = shown(&mut vault, request);
    assert_eq!((after.state.status, words_of(&after)), (Status::Pending, vec!["drafted", "frozen"]), "the sent request stands");
    assert_eq!(vault.stored_rows().iter().filter(|(key, _)| key.table == kinds::SIGNATURE_IMAGE).count(), 1, "and its image with it");
    vault.reopen();
}

/// The request's row is a state and decides nothing: whether a request was sent is read from its events. A draft
/// sent on one copy and edited on a second before they meet is a fork, and the later row may say "draft".
#[test]
fn a_request_sent_on_one_copy_and_edited_as_a_draft_on_another_is_not_discarded_and_the_sender_voids_it() {
    let mut vault = vault();
    let (member, signer) = (vault.let_in("member-a", Some(home())), vault.let_in("signer-a", Some(home())));
    let args = DraftArgs { document: document(&vault, false, &[("signer-a", &signer)], 3_600), originals: vec![Original::Pdf(ORIGINAL.to_vec())] };
    let drafted: RequestState = vault.owner(verbs::DRAFT, &args, home());
    let request = drafted.request;
    let mut second = vault.pair_a_second_machine();
    vault.give_a_full_copy(&mut second);
    second.reopen();
    // Apart: the Owner sends on the first machine and the signer puts an image there; after that a member edits
    // the draft on the second machine, which has not heard of the send.
    let _: RequestState = vault.owner(verbs::SEND, &RequestRef { request }, home());
    done(vault.call_as(&signer.key, verbs::SIGNATURE_PUT, &SignatureArgs { request, recipient: reference("signer-a"), image: png() }, home()), &verbs::SIGNATURE_PUT);
    second.tick_after(60_000);
    let edited: RequestState = second.done_by(Some(member.key), verbs::RECIPIENTS_SET, &RecipientsArgs { request, recipients: args.document.recipients.clone() }, home());
    assert_eq!(edited.status, Status::Draft);
    vault.exchange_with(&mut second);
    let listed: Listed = vault.owner(verbs::LIST, &ListArgs {}, home());
    assert_eq!(listed.requests.iter().map(|listed| listed.status).collect::<Vec<_>>(), [Status::Draft], "the later row says draft");
    // The discard reads the events: one branch froze the request, and a sent request is voided, not discarded.
    let refusal = match vault.owner_answer(verbs::DRAFT_DISCARD, &RequestRef { request }, home()) {
        CallAnswer::Held { .. } => vault.confirm_every_open_ask().1.pop().expect("the discard is refused after the yes"),
        other => refused(other),
    };
    assert_eq!(refusal.word, words::REQUEST_ENDED, "{refusal:?}");
    let seen = shown(&mut vault, request);
    // Two events stand at the one place, in the order of their hashes.
    let branches: std::collections::BTreeSet<&str> = seen.fork.as_ref().expect("the fork is shown").events.iter().map(|row| row.event.receipt_word()).collect();
    assert_eq!(branches.into_iter().collect::<Vec<_>>(), ["drafted", "frozen"], "nothing of the sent request was deleted");
    assert_eq!(vault.stored_rows().iter().filter(|(key, _)| key.table == kinds::SIGNATURE_IMAGE).count(), 1, "nor its image");
    vault.reopen();
    let voided: RequestState = vault.owner(verbs::VOID, &VoidArgs { request, reason: "sent on one copy, edited on another".to_string() }, home());
    assert_eq!(voided.status, Status::Voided, "the sender ends it by a void");
}

/// The owner's ruling on staged bytes: an act's staged sum has no bound, so the pack keeps none of its own. An
/// item longer than the old ceiling of 256 MiB is drafted, frozen whole and read across the parts it is kept in.
#[test]
fn an_item_longer_than_the_old_ceiling_of_256_mib_is_frozen_whole_and_read_across_its_parts() {
    const PART: usize = 64 << 20;
    let mut vault = vault();
    let signer = vault.let_in("signer-a", Some(home()));
    let document = document(&vault, false, &[("signer-a", &signer)], 3_600);
    // One byte past the old ceiling, and no two parts alike: each part begins with its own number.
    let mut bytes = vec![0u8; (256 << 20) + 1];
    for (number, part) in bytes.chunks_mut(PART).enumerate() {
        part[0] = b'0' + number as u8;
    }
    bytes[..5].copy_from_slice(b"%PDF-");
    let (len, whole) = (bytes.len() as u64, BlobHash::of(&bytes).0);
    let drafted: RequestState = vault.owner(verbs::DRAFT, &DraftArgs { document, originals: vec![Original::Pdf(bytes)] }, home());
    let request = drafted.request;
    let (answer, _) = done(vault.owner_answer(verbs::SEND, &RequestRef { request }, home()), &verbs::SEND);
    assert_eq!(proofs_host::decode::<RequestState>(&answer).status, Status::Pending, "the request is sent with its item frozen");
    let seen = shown(&mut vault, request);
    assert_eq!(seen.document.items, [EsignItem { sha256: whole, len }], "the item is named whole: its own hash and its whole length");
    let mut read = |from: u64, len: u64| -> Vec<u8> { done(vault.call_as(&signer.key, verbs::ITEM_READ, &ItemRange { request, item: 0, from, len }, home()), &verbs::ITEM_READ).0 };
    // A stretch over the end of the first part, and the last two bytes: the fifth part holds one byte.
    assert_eq!(read(PART as u64 - 2, 4), [0, 0, b'1', 0], "a stretch is read across two parts");
    assert_eq!(read(len - 2, 2), [0, b'4'], "the last part is the one byte past the old ceiling");
    let key = [request.to_stored().as_slice(), b"/item/", &0u32.to_be_bytes()].concat();
    let rows: Vec<ItemRow> = vault.stored_rows().into_iter().filter(|(row, _)| row.table == kinds::ITEM && row.key == key).filter_map(|(_, row)| row.read_in_form().ok()).collect();
    assert_eq!((rows[0].hash, rows[0].len, rows[0].parts.len()), (whole, len, 5), "the item's row names the whole and its five parts");
    vault.reopen();
    // An erase of the request takes every part: no row of the pack's stays, and no stored large bytes hold the
    // zeros every full part of the item is made of.
    assert_eq!(vault.large_bytes_holding(&[0; 8]).len(), 4, "the four full parts are stored, each by itself");
    vault.reopen();
    vault.erase(&RowKey::by_id(kinds::REQUEST, request), home());
    vault.ticks_and_refusals(4);
    assert!(vault.large_bytes_holding(&[0; 8]).is_empty(), "no stored large bytes hold a part of the erased item");
    assert_eq!(vault.stored_rows().iter().filter(|(key, _)| key.table.as_str().starts_with("esign.")).count(), 0, "no row of the pack's tables stays");
}

/// The stored rows of the outsiders' links, by request.
fn stored_links(vault: &mut Vault) -> Vec<(Vec<u8>, LinkRow)> {
    let rows: Vec<(Vec<u8>, LinkRow)> = vault.stored_rows().into_iter().filter(|(row, _)| row.table == kinds::LINK).filter_map(|(row, kept)| Some((row.key, kept.read_in_form().ok()?))).collect();
    vault.reopen();
    rows
}

/// An outsider's link is made from the act's random bytes: two sends alike in every word a caller chooses make two
/// links, each kept as its hash under its request. A person of the vault has none, and an outsider whose turn has
/// not come has none until the commit of the signature before theirs.
#[test]
fn the_send_makes_an_outsiders_link_from_the_acts_random_bytes_and_keeps_its_hash_under_the_request() {
    let mut vault = vault();
    let signer = vault.let_in("signer-a", Some(home()));
    // In order: an outsider (a recipient who names no person of the vault) first, then a person of the vault.
    let mut alike = document(&vault, true, &[("outsider", &signer), ("signer-a", &signer)], 3_600);
    alike.recipients[0].principal_ref = None;
    let first = send_document(&mut vault, alike.clone());
    let second = send_document(&mut vault, alike);
    let kept = stored_links(&mut vault);
    assert_eq!(kept.iter().map(|(_, row)| row.recipient.clone()).collect::<Vec<_>>(), [reference("outsider"), reference("outsider")], "one link a request: for the outsider whose turn it is");
    assert_ne!(kept[0].1.hash, kept[1].1.hash, "two sends alike in every word draw two links: nothing a caller chooses makes one");
    for request in [first, second] {
        let under = [request.to_stored().as_slice(), format!("/link/{}/", reference("outsider")).as_bytes()].concat();
        let (key, row) = kept.iter().find(|(key, _)| key.starts_with(&under)).expect("a link's row is keyed under its request and its recipient");
        assert!(key.ends_with(&row.hash) && !row.revoked && row.hard_expires_at > row.made_at, "the key ends in the link's hash, and the link lives to the request's deadline: {row:?}");
    }
    // In order the other way: the person of the vault first. The send makes no link; the signature that opens
    // the outsider's turn makes it, in its own commit.
    let mut later = document(&vault, true, &[("signer-a", &signer), ("outsider", &signer)], 3_600);
    later.recipients[1].principal_ref = None;
    let third = send_document(&mut vault, later);
    assert_eq!(stored_links(&mut vault).len(), 2, "no link while the outsider's turn has not come");
    assert_eq!(signs(&mut vault, &signer, third, "signer-a").state.status, Status::Pending);
    let made: Vec<LinkRow> = stored_links(&mut vault).into_iter().filter(|(key, _)| key.starts_with(&third.to_stored())).map(|(_, row)| row).collect();
    assert_eq!(made.iter().map(|row| row.recipient.clone()).collect::<Vec<_>>(), [reference("outsider")], "the link is made with the signature before the outsider's turn, once");
}

/// A link's row goes with its request: after the erase no row of the pack's tables stays, the link's among them.
#[test]
fn erase_a_request_sent_to_an_outsider_and_the_links_row_is_gone_with_it() {
    let mut vault = vault();
    let signer = vault.let_in("signer-a", Some(home()));
    let mut document = document(&vault, false, &[("outsider", &signer)], 3_600);
    document.recipients[0].principal_ref = None;
    let request = send_document(&mut vault, document);
    assert_eq!(stored_links(&mut vault).len(), 1, "the send made the outsider's link");
    vault.erase(&RowKey::by_id(kinds::REQUEST, request), home());
    vault.ticks_and_refusals(4);
    let left: Vec<String> = vault.stored_rows().into_iter().filter(|(key, row)| key.table.as_str().starts_with("esign.") || row.kind.as_str().starts_with("esign.")).map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect();
    assert!(left.is_empty(), "no row of the pack's own tables stays, and no link: {left:?}");
}
