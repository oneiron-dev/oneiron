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

/// An erase of a thread takes its binding row (the conversation's id), its contacts' addresses and THE DELIVERIES
/// MADE INTO IT with it: a delivery holds its route and the platform's id of the message, and that id holds the
/// conversation's id (`<platform>:<conversation>:<number>`). Before the erase those bytes stand in the binding row
/// and the delivery row and in NO table of the Gate's: the answer of `channels.send`, which the Gate keeps for a
/// repeat of the call, names the delivery row's key and no id of the platform. After the erase they stand in no
/// stored row. (The far side keeps its own rows: the test platform's table.)
#[test]
fn an_erase_of_a_thread_leaves_its_conversations_id_and_its_address_in_no_row_of_the_pack_or_of_memory_or_of_the_gate() {
    let mut vault = vault_with(&[("test-platform", Service::Answers)]);
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, "test-platform", "chat-42-of-the-heron", home()));
    let (answer, _) = done(vault.owner_frame(verbs::SEND, frame_at(&send_args("send", &thread, &turn), home()), home()), &verbs::SEND);
    assert!(!answer.windows(b"chat-42".len()).any(|bytes| bytes == b"chat-42"), "the answer of the send holds no id of the platform");
    let far_side = |tables: Vec<String>| tables.into_iter().filter(|table| !table.starts_with("test-platform.")).collect::<Vec<_>>();
    let rows = deliveries(&mut vault);
    assert!(rows[0].service_id.as_deref().is_some_and(|id| id.contains("chat-42-of-the-heron")), "the platform's id of the message holds the conversation's id: {rows:?}");
    let before = far_side(vault.tables_holding(b"chat-42-of-the-heron"));
    // No table of the Gate's: the send's own answer names no id, and the platform pack's entry that fills `encode`
    // declares its answer as not kept (the port's rule for a platform pack: its answer holds its id of the message).
    assert_eq!(before, ["channels.binding (channels.binding)", "channels.delivery (channels.delivery)"].map(str::to_string).to_vec(), "the conversation's id sits in the thread's binding row and in the delivery made into it, and in no kept answer");
    let contact_before = far_side(vault.tables_holding(CONTACT.as_bytes()));
    assert_eq!(contact_before, vec!["channels.binding (channels.binding)".to_string()], "the contact's address sits in the thread's binding row");
    vault.reopen();
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_channels::PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase_confirmed(&thread, home());
    vault.ticks_and_refusals(8);
    assert_eq!(far_side(vault.tables_holding(b"chat-42-of-the-heron")), Vec::<String>::new(), "before the erase: {before:?}");
    assert_eq!(far_side(vault.tables_holding(CONTACT.as_bytes())), Vec::<String>::new(), "before the erase: {contact_before:?}");
    assert!(deliveries(&mut vault).is_empty(), "the delivery went with its thread");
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

/// A member's send into a thread bound to `platform-a`, held for the Owner's answer. The vault, the turn, the thread.
fn a_members_send_that_waits_for_the_owner() -> (Vault, RowKey, RowKey) {
    let mut vault = vault_with(&[("platform-a", Service::Answers), ("platform-b", Service::Answers)]);
    let member = vault.let_in("a member", Some(home()));
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, "platform-a", "chat-42", home()));
    let held = vault.call(Some(member.key), verbs::SEND, frame_at(&send_args("send", &thread, &turn), home()), home());
    assert!(matches!(held, core_gate::types::CallAnswer::Held { .. }), "{held:?}");
    (vault, turn, thread)
}

/// The Owner binds `thread` again to `to`, or to nothing.
fn bind_again(vault: &mut Vault, thread: &RowKey, to: Option<(&str, &str)>) {
    let to = to.map(|(pack, outside)| Binding { platform: name(pack), outside: outside.to_string() });
    let contacts = to.iter().map(|_| CONTACT.to_string()).collect();
    let _: Bound = vault.owner(verbs::THREAD_BIND, &BindArgs { thread: Some(thread.clone()), to, contacts }, home());
}

/// The requests that reached the two platforms.
fn reached(vault: &mut Vault) -> (usize, usize) {
    let at = |vault: &mut Vault, pack: &str| vault.rows_of::<super::platform::Taken>(&super::platform::table_taken(pack)).len();
    (at(vault, "platform-a"), at(vault, "platform-b"))
}

/// What the Owner says yes to is the turn's words TO THE DESTINATION THE THREAD HAD, or nothing leaves (the second
/// reading's line on a bind again while a send waits). The fill of a send is bound to the thread's binding row at
/// the version the send read. A thread bound to another destination while a member's send waits for the Owner:
/// his yes sends nothing, to the old destination or to the new one, and no delivery claims a send.
#[test]
fn a_thread_bound_to_another_destination_while_a_send_waits_for_the_owner_sends_nothing_on_his_yes() {
    let (mut vault, _, thread) = a_members_send_that_waits_for_the_owner();
    bind_again(&mut vault, &thread, Some(("platform-b", "room-7")));
    vault.answer_the_one_open_ask();
    let (_, refusals) = vault.ticks_and_refusals(4);
    assert_eq!(reached(&mut vault), (0, 0), "the yes was for the binding as it stood: nothing leaves under it ({refusals:?})");
    assert!(deliveries(&mut vault).is_empty(), "no delivery claims a send");
}

/// A thread UNBOUND while a member's send waits for the Owner: his yes sends nothing. And unbound while the fill
/// of a send waits (the fill that asks again after a bind to another destination): every yes after it sends
/// nothing, at either platform.
#[test]
fn a_thread_unbound_while_a_send_or_its_fill_waits_for_the_owner_sends_nothing_on_his_yes() {
    let (mut vault, _, thread) = a_members_send_that_waits_for_the_owner();
    bind_again(&mut vault, &thread, None);
    vault.answer_the_one_open_ask();
    let (_, refusals) = vault.ticks_and_refusals(4);
    assert!(refusals.iter().any(|refusal| refusal.word == pack_channels::words::NOT_BOUND), "after the yes the send ends refused, its thread is bound to nothing: {refusals:?}");
    assert_eq!(reached(&mut vault), (0, 0), "nothing reached a platform");

    let (mut vault, _, thread) = a_members_send_that_waits_for_the_owner();
    bind_again(&mut vault, &thread, Some(("platform-b", "room-7")));
    vault.answer_the_one_open_ask();
    vault.ticks_and_refusals(4);
    bind_again(&mut vault, &thread, None);
    vault.ticks_and_refusals(4);
    let (_, refusals) = vault.confirm_every_open_ask();
    let (_, later) = vault.ticks_and_refusals(4);
    assert_eq!(reached(&mut vault), (0, 0), "nothing reached a platform ({refusals:?} {later:?})");
    assert!(deliveries(&mut vault).is_empty(), "no delivery claims a send");
}

/// An erase of a turn while the FILL of its send waits for the Owner (the fill that asks again after a bind to
/// another destination) leaves no word of the turn in any stored row, the Gate's own tables included, and every
/// yes after it sends nothing: this act read the turn's row before it called the port, and the Gate ends a held
/// fill whose act read an erased row. (Turned round: until the core's held acts in depth this test reached the
/// held fill through the platform pack's own second ask, request CHAN-R1; one yes now covers that entry.)
#[test]
fn an_erase_of_a_turn_whose_sends_fill_waits_for_the_owner_leaves_no_word_and_nothing_is_sent() {
    let (mut vault, turn, thread) = a_members_send_that_waits_for_the_owner();
    bind_again(&mut vault, &thread, Some(("platform-b", "room-7")));
    vault.answer_the_one_open_ask();
    vault.ticks_and_refusals(4);
    assert_eq!(vault.open_asks().len(), 1, "the fill bound to the binding as it stands now asks again");
    let while_held = vault.tables_holding(WORDS.as_bytes());
    assert!(while_held.iter().any(|table| table.starts_with("gate.")), "the held fill's request holds the turn's words: {while_held:?}");
    vault.reopen();
    vault.erase_confirmed(&turn, home());
    let (_, at_the_erase) = vault.ticks_and_refusals(8);
    assert_eq!(vault.tables_holding(WORDS.as_bytes()), Vec::<String>::new(), "the erase leaves no word of the turn, also in the held fill's request ({at_the_erase:?})");
    vault.reopen();
    let (_, refusals) = vault.confirm_every_open_ask();
    let (_, later) = vault.ticks_and_refusals(4);
    assert_eq!(reached(&mut vault), (0, 0), "nothing reached a platform ({refusals:?} {later:?})");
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

/// On two machines an unbind holds (the second reading's line on the unbind). An unbind WRITES THE BINDING ROW
/// AGAIN, in the state unbound with its moment, and a row written again travels between machines. (Before need
/// ART-N5 a row a body deleted did not travel: the second machine's copy of the binding came back with its contacts
/// at the next exchange, and a send left to a conversation the Owner had unbound.) After the exchange the row stands on both
/// machines and holds neither the conversation's id nor a contact's address; a send on the machine that keeps the
/// Owner's key is refused with `channels.not_bound` and nothing reached a platform. A later bind writes over the
/// state as a bind does, and its send goes to the new destination.
#[test]
fn on_two_machines_an_unbound_thread_stays_unbound_after_the_exchange_and_a_send_is_refused() {
    use core_gate::types::CallId;
    let mut first = vault_with(&[("platform-a", Service::Answers), ("platform-b", Service::Answers)]);
    let (turn, thread) = (a_turn(&mut first, home()), a_thread(&mut first, "platform-a", "chat-42", home()));
    let mut second = first.pair_a_second_machine();
    first.give_a_full_copy(&mut second);
    first.exchange_with(&mut second);
    bind_again(&mut first, &thread, None);
    let send = |vault: &mut Vault, call: &[u8]| vault.host().call_with_this_machines_key(CallId::of(&[call]), verbs::SEND, frame_at(&send_args("send", &thread, &turn), home()).encode(), home()).expect("this machine keeps the Owner's key");
    assert_eq!(refused(send(&mut first, b"while it is unbound")).word, pack_channels::words::NOT_BOUND, "unbound on the machine that unbound it");
    first.exchange_with(&mut second);
    assert_eq!(refused(send(&mut first, b"after the exchange")).word, pack_channels::words::NOT_BOUND, "still unbound after the exchange: nothing came back");
    for (machine, which) in [(&mut first, "first"), (&mut second, "second")] {
        assert_eq!(binding_row(machine), (1, false), "on the {which} machine the row stands, unbound, with no id of the conversation and no address");
    }
    first.reopen();
    bind_again(&mut first, &thread, Some(("platform-b", "chat-77")));
    done(send(&mut first, b"bound again"), &verbs::SEND);
    assert_eq!(reached(&mut first), (0, 1), "nothing reached a platform while the thread was unbound; a later bind writes over the state and its send goes to the new destination");
}

/// The rows of the table of bindings, and whether one of them holds the test conversation's id or the contact's
/// address.
fn binding_row(vault: &mut Vault) -> (usize, bool) {
    let rows = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::TABLE_BINDING).count();
    let holds = |vault: &mut Vault, bytes: &[u8]| vault.tables_holding(bytes).iter().any(|table| table.starts_with("channels.binding"));
    (rows, holds(vault, b"chat-42") || holds(vault, CONTACT.as_bytes()))
}

/// An erase of a thread that was unbound takes the row of its state too, with the pack's body switched off: the
/// state is the thread's binding row, and that kind goes with its thread.
#[test]
fn an_erase_of_an_unbound_thread_takes_the_row_of_its_unbound_state() {
    let mut vault = vault_with(&[("platform-a", Service::Answers), ("platform-b", Service::Answers)]);
    let thread = a_thread(&mut vault, "platform-a", "chat-42", home());
    bind_again(&mut vault, &thread, None);
    assert_eq!(binding_row(&mut vault), (1, false), "unbound: the row stands and holds nothing of the destination");
    vault.reopen();
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_channels::PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase_confirmed(&thread, home());
    vault.ticks_and_refusals(8);
    assert_eq!(binding_row(&mut vault), (0, false), "the row of the state went with its thread");
}

/// Sentence 5, its second half, AS FAR AS THIS PACK PROVES IT: a send is judged for its caller, and the Gate's own
/// judgment of the audience a send reaches is not built (request CHAN-R4). Until it stands the send fails closed:
/// a turn kept at a narrower place than its thread's own (here a person's own place under the place of the
/// thread), whose readers may be fewer than the thread's contacts, is refused before the platform is asked
/// anything, and no delivery is written. The same words kept at the thread's own place go.
#[test]
fn a_turn_kept_at_a_narrower_place_than_its_threads_is_refused_before_any_fill_and_at_the_threads_place_it_goes() {
    let mut vault = vault_with(&[("test-platform", Service::Answers)]);
    let thread = a_thread(&mut vault, "test-platform", "chat-42", home());
    let own = a_turn(&mut vault, room(b"a person's own place"));
    let taken = |vault: &mut Vault| vault.rows_of::<super::platform::Taken>(&super::platform::table_taken("test-platform")).len();
    let refusal = refused(vault.owner_frame(verbs::SEND, frame_at(&send_args("send", &thread, &own), home()), home()));
    assert_eq!(refusal.word.as_str(), "channels.narrower_turn", "{refusal}");
    assert!(refusal.to_string().contains("CHAN-R4"), "the sentence names what it waits for: {refusal}");
    assert_eq!((taken(&mut vault), deliveries(&mut vault).len()), (0, 0), "nothing reached the platform and no delivery was written");
    vault.reopen();
    let shared = a_turn(&mut vault, home());
    done(vault.owner_frame(verbs::SEND, frame_at(&send_args("send", &thread, &shared), home()), home()), &verbs::SEND);
    assert_eq!(taken(&mut vault), 1, "the same words at the thread's own place went");
}
