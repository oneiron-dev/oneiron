//! What every pack owes, beside the sentences of its gate: a second reader who must not see does not see, and an
//! erase reaches everything with the body switched off. (Installed and used with no step by hand, and close,
//! reopen and tick with the same result once, are proved by the gate's tests.)

use super::platform::Service;
use super::*;
use pack_channels::forms::{DeliveryState, ReadAnswer, ReadArgs};
use proofs_host::{done, refused};

fn read(vault: &mut Vault, who: Option<core_secret::KeyHandle>, args: &ReadArgs, place: Place) -> ReadAnswer {
    vault.done_by(who, verbs::READ, args, place)
}

/// Sentence 5, its first half: a member who is not in the thread's place reads no thread and no delivery of it:
/// not from another place where she holds the power, and not in the thread's place, where she holds none.
#[test]
fn a_member_who_is_not_in_the_threads_place_reads_no_thread_and_no_delivery_of_it() {
    let mut vault = vault_with(&[("test-platform", Service::Answers)]);
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, "test-platform", "chat-42", home()));
    done(vault.owner_frame(verbs::SEND, frame_at(&send_args("send", &thread, &turn), home()), home()), &verbs::SEND);
    // The rows are there: the Owner reads one thread and one delivery of the turn.
    let ReadAnswer::Threads(threads) = read(&mut vault, None, &ReadArgs::Threads, home()) else { panic!("threads") };
    assert_eq!((threads.len(), &threads[0].0, threads[0].1.outside.as_str()), (1, &thread, "chat-42"));
    let ReadAnswer::Deliveries(seen) = read(&mut vault, None, &ReadArgs::Deliveries { turn: turn.clone() }, home()) else { panic!("deliveries") };
    assert_eq!((seen.len(), seen[0].1.state), (1, DeliveryState::Delivered));
    // A turn of another place is not sent into this thread, also by the Owner, who reads both.
    let far_turn = a_turn(&mut vault, elsewhere());
    let refusal = refused(vault.owner_frame(verbs::SEND, frame_at(&send_args("send", &thread, &far_turn), home()), home()));
    assert_eq!(refusal.word, pack_channels::words::NO_SUCH_TURN, "{refusal}");
    // She is a member elsewhere: with the power there she reads nothing of this place.
    let member = vault.let_in("a member", Some(elsewhere()));
    assert_eq!(read(&mut vault, Some(member.key), &ReadArgs::Threads, elsewhere()), ReadAnswer::Threads(Vec::new()));
    assert_eq!(read(&mut vault, Some(member.key), &ReadArgs::Deliveries { turn: turn.clone() }, elsewhere()), ReadAnswer::Deliveries(Vec::new()));
    // In the thread's own place she holds no power: the call is refused.
    let refusal = refused(vault.call_as(&member.key, verbs::READ, &ReadArgs::Deliveries { turn: turn.clone() }, home()));
    assert_eq!(refusal.word.as_str(), "grant.missing_power", "{refusal}");
    // And she sends nothing into it from elsewhere: her send is held like every member's, and after the Owner's
    // yes it ends refused (the thread is not bound for her there) and nothing more reached the platform.
    let held = vault.call(Some(member.key), verbs::SEND, frame_at(&send_args("send", &thread, &turn), elsewhere()), elsewhere());
    assert!(matches!(held, core_gate::types::CallAnswer::Held { .. }), "{held:?}");
    vault.answer_the_one_open_ask();
    let (_, refusals) = vault.ticks_and_refusals(4);
    assert!(refusals.iter().any(|refusal| refusal.word == pack_channels::words::NOT_BOUND), "her send ends refused, not bound: {refusals:?}");
    assert_eq!(vault.rows_of::<super::platform::Taken>(&super::platform::table_taken("test-platform")).len(), 1, "only the Owner's own send reached the platform");
}

/// Sentence 6, its delivery half: an erase of the turn removes its delivery row, with the pack's body switched
/// off, and no stored row holds the turn's words after it.
#[test]
fn an_erase_of_the_turn_removes_its_delivery_row_with_the_body_switched_off_and_no_row_holds_its_words() {
    let mut vault = vault_with(&[("test-platform", Service::Answers)]);
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, "test-platform", "chat-42", home()));
    done(vault.owner_frame(verbs::SEND, frame_at(&send_args("send", &thread, &turn), home()), home()), &verbs::SEND);
    // Where the words sit before the erase, and that the delivery stands.
    let holding = vault.tables_holding(WORDS.as_bytes());
    assert!(!holding.is_empty(), "the turn's words are stored before the erase");
    assert_eq!(deliveries(&mut vault).len(), 1);
    vault.reopen();
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_channels::PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&turn, home());
    assert_eq!(vault.tables_holding(WORDS.as_bytes()), Vec::<String>::new(), "no stored row holds the turn's words (before: {holding:?})");
    assert!(deliveries(&mut vault).is_empty(), "the delivery row went with its turn");
}

/// An erase of a thread takes its binding row (the conversation's id) and its contacts' addresses with it: after it
/// they stand in no row of this pack and in no row of Memory's. (The far side keeps its own rows: the test platform's table.)
#[test]
fn an_erase_of_a_thread_leaves_its_conversations_id_and_its_address_in_no_row_of_the_pack_or_of_memory() {
    let mut vault = vault_with(&[("test-platform", Service::Answers)]);
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, "test-platform", "chat-42-of-the-heron", home()));
    done(vault.owner_frame(verbs::SEND, frame_at(&send_args("send", &thread, &turn), home()), home()), &verbs::SEND);
    let far_side = |tables: Vec<String>| tables.into_iter().filter(|table| !table.starts_with("test-platform.")).collect::<Vec<_>>();
    let before = far_side(vault.tables_holding(b"chat-42-of-the-heron"));
    assert_eq!(before, vec!["channels.binding (channels.binding)".to_string()], "the conversation's id sits in the thread's binding row and nowhere else");
    let contact_before = far_side(vault.tables_holding(CONTACT.as_bytes()));
    assert!(contact_before.iter().any(|table| table.starts_with("memory.record")), "the contact's address sits in the thread's record: {contact_before:?}");
    vault.reopen();
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_channels::PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&thread, home());
    assert_eq!(far_side(vault.tables_holding(b"chat-42-of-the-heron")), Vec::<String>::new(), "before the erase: {before:?}");
    assert_eq!(far_side(vault.tables_holding(CONTACT.as_bytes())), Vec::<String>::new(), "before the erase: {contact_before:?}");
}

/// A turn erased while its send waits for the Owner's answer is not sent: after his yes the send ends refused,
/// nothing reached the platform, and no stored row holds the turn's words. (This holds at the ask of
/// `channels.send`. At the platform pack's own second ask it does NOT hold today: requests CHAN-R1 and CHAN-R5,
/// and the pack's notes.)
#[test]
fn a_turn_erased_while_its_send_waits_for_the_owners_answer_is_not_sent_and_no_row_holds_its_words() {
    let mut vault = vault_with(&[("test-platform", Service::Answers)]);
    let member = vault.let_in("a member", Some(home()));
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, "test-platform", "chat-42", home()));
    let held = vault.call(Some(member.key), verbs::SEND, frame_at(&send_args("send", &thread, &turn), home()), home());
    assert!(matches!(held, core_gate::types::CallAnswer::Held { .. }), "{held:?}");
    assert_eq!(vault.tables_holding(WORDS.as_bytes()), vec!["memory.record (notes.note)".to_string()], "while the send waits, only the turn holds its words");
    vault.reopen();
    vault.erase(&turn, home());
    assert_eq!(vault.tables_holding(WORDS.as_bytes()), Vec::<String>::new(), "the erase leaves no word of the turn, with its send still waiting");
    vault.reopen();
    let asks = vault.open_asks();
    assert_eq!(asks.len(), 1, "the send's ask is still open: {asks:?}");
    vault.answer_the_one_open_ask();
    let (_, refusals) = vault.ticks_and_refusals(4);
    assert!(refusals.iter().any(|refusal| refusal.word == pack_channels::words::NO_SUCH_TURN), "after the yes the send ends refused: {refusals:?}");
    assert!(vault.rows_of::<super::platform::Taken>(&super::platform::table_taken("test-platform")).is_empty(), "nothing reached the platform");
    assert!(deliveries(&mut vault).is_empty(), "and no delivery claims a send");
}

/// An erase of a turn whose send is held at the platform pack's OWN ask (the second ask of a member's send, request
/// CHAN-R1) leaves no word of the turn in any stored row, and after the Owner's yes nothing reaches the platform:
/// the fill is bound to the turn's row at the version the send read (the core's mend of request CHAN-R5).
#[test]
fn an_erase_of_a_turn_whose_send_is_held_at_the_platforms_own_ask_leaves_no_word_and_nothing_is_sent() {
    let mut vault = vault_with(&[("test-platform", Service::Answers)]);
    let member = vault.let_in("a member", Some(home()));
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, "test-platform", "chat-42", home()));
    let held = vault.call(Some(member.key), verbs::SEND, frame_at(&send_args("send", &thread, &turn), home()), home());
    assert!(matches!(held, core_gate::types::CallAnswer::Held { .. }), "{held:?}");
    // The Owner's first yes: the send's own ask. The platform pack's entry is then held with its request.
    vault.answer_the_one_open_ask();
    vault.ticks_and_refusals(4);
    assert_eq!(vault.open_asks().len(), 1, "the platform pack's own send entry asks (request CHAN-R1)");
    let while_held = vault.tables_holding(WORDS.as_bytes());
    assert!(while_held.iter().any(|table| table.starts_with("gate.held")), "the held fill's request holds the turn's words: {while_held:?}");
    vault.reopen();
    // The erase drops the held fill (`gate.envelope_changed` for the fill; the send's own act then runs again and
    // ends refused: its turn is gone).
    vault.erase_confirmed(&turn, home());
    let (_, at_the_erase) = vault.ticks_and_refusals(8);
    assert!(at_the_erase.iter().any(|refusal| refusal.word == pack_channels::words::NO_SUCH_TURN), "the send ends refused, its turn is gone: {at_the_erase:?}");
    assert_eq!(vault.tables_holding(WORDS.as_bytes()), Vec::<String>::new(), "the erase leaves no word of the turn, also in the held fill's request");
    vault.reopen();
    // The Owner's second yes, where the ask still stands: nothing may leave.
    let (_, refusals) = vault.confirm_every_open_ask();
    let (_, later) = vault.ticks_and_refusals(4);
    assert!(vault.rows_of::<super::platform::Taken>(&super::platform::table_taken("test-platform")).is_empty(), "nothing reached the platform (refusals: {refusals:?} {later:?})");
    assert!(deliveries(&mut vault).is_empty(), "no delivery claims a send");
}

/// An act stays where it was judged (HIGH 5 of the second reading): the thread's own place is resolved, and the
/// turn is cut to it. A call judged at the place that holds two rooms does not carry a turn of the sibling room
/// into the chosen thread, also for the Owner, who reads both; the thread's own turn leaves, and its delivery row
/// sits at the thread's own place.
#[test]
fn a_turn_of_a_sibling_room_is_not_sent_into_the_chosen_thread_by_a_call_at_the_place_that_holds_both() {
    let mut vault = vault_with(&[("test-platform", Service::Answers)]);
    let (room_a, room_b) = (room(b"room a"), room(b"room b"));
    let thread = a_thread(&mut vault, "test-platform", "chat-42", room_a);
    let (own_turn, sibling_turn) = (a_turn(&mut vault, room_a), a_turn(&mut vault, room_b));
    // Judged at the world that holds both rooms: the thread and the sibling's turn are each inside the call's place.
    let refusal = refused(vault.owner_frame(verbs::SEND, frame_at(&send_args("send", &thread, &sibling_turn), home()), home()));
    assert_eq!(refusal.word, pack_channels::words::NO_SUCH_TURN, "{refusal}");
    assert!(vault.rows_of::<super::platform::Taken>(&super::platform::table_taken("test-platform")).is_empty(), "nothing reached the platform");
    vault.reopen();
    done(vault.owner_frame(verbs::SEND, frame_at(&send_args("send", &thread, &own_turn), home()), home()), &verbs::SEND);
    assert_eq!(vault.rows_of::<super::platform::Taken>(&super::platform::table_taken("test-platform")).len(), 1, "the thread's own turn left");
    let places: Vec<Place> = vault.stored_rows().into_iter().filter(|(key, _)| key.table == pack_channels::kinds::TABLE_DELIVERY).map(|(_, row)| row.place).collect();
    assert_eq!(places, vec![room_a], "the delivery row sits at the thread's own place, not at the call's");
}

/// Sentence 5's first half, inside one world (MED 15 of the second reading): two rooms under one place, each with
/// a thread of its own. A member of the one room reads no thread and no delivery of the other room's thread: not
/// from her own room, where she holds the power, and not in the other room, where she holds none. The Owner, who
/// reads both, sees one thread and one delivery in each room.
#[test]
fn a_member_of_one_room_reads_no_thread_and_no_delivery_of_the_thread_in_the_sibling_room() {
    let mut vault = vault_with(&[("test-platform", Service::Answers)]);
    let (room_a, room_b) = (room(b"room a"), room(b"room b"));
    let (thread_a, thread_b) = (a_thread(&mut vault, "test-platform", "chat-a", room_a), a_thread(&mut vault, "test-platform", "chat-b", room_b));
    let (turn_a, turn_b) = (a_turn(&mut vault, room_a), a_turn(&mut vault, room_b));
    done(vault.owner_frame(verbs::SEND, frame_at(&send_args("send", &thread_a, &turn_a), room_a), room_a), &verbs::SEND);
    done(vault.owner_frame(verbs::SEND, frame_at(&send_args("send", &thread_b, &turn_b), room_b), room_b), &verbs::SEND);
    let member = vault.let_in("a member of room b", Some(room_b));
    // In her own room she reads her room's thread and its delivery, and nothing of the sibling's.
    let ReadAnswer::Threads(hers) = read(&mut vault, Some(member.key), &ReadArgs::Threads, room_b) else { panic!("threads") };
    assert_eq!(hers.iter().map(|(key, thread)| (key, thread.outside.as_str())).collect::<Vec<_>>(), vec![(&thread_b, "chat-b")], "her room's thread and no other");
    let ReadAnswer::Deliveries(own) = read(&mut vault, Some(member.key), &ReadArgs::Deliveries { turn: turn_b.clone() }, room_b) else { panic!("deliveries") };
    assert_eq!(own.len(), 1, "the delivery of her room's turn");
    assert_eq!(read(&mut vault, Some(member.key), &ReadArgs::Deliveries { turn: turn_a.clone() }, room_b), ReadAnswer::Deliveries(Vec::new()), "no delivery of the sibling room's turn");
    let ReadAnswer::Deliveries(delivered) = read(&mut vault, Some(member.key), &ReadArgs::DeliveriesIn { state: DeliveryState::Delivered }, room_b) else { panic!("deliveries") };
    assert_eq!(delivered.iter().map(|(_, delivery)| &delivery.thread).collect::<Vec<_>>(), vec![&thread_b], "by state too: only her room's");
    // In the sibling room she holds no power: the call is refused.
    let refusal = refused(vault.call_as(&member.key, verbs::READ, &ReadArgs::Threads, room_a));
    assert_eq!(refusal.word.as_str(), "grant.missing_power", "{refusal}");
    // The Owner reads one thread in each room.
    for (place, thread) in [(room_a, &thread_a), (room_b, &thread_b)] {
        let ReadAnswer::Threads(seen) = read(&mut vault, None, &ReadArgs::Threads, place) else { panic!("threads") };
        assert_eq!(seen.iter().map(|(key, _)| key).collect::<Vec<_>>(), vec![thread], "one thread in each room");
    }
}
