//! The sentences of the pack's gate that the core as it stands can prove, each named as the promise it proves.
//! "One send" is counted at the far side: the rows of the test platform's own table.

use super::platform::{Service, Taken, table_taken};
use super::*;
use core_gate::types::{CallAnswer, CallId, ReceiptEnd};
use pack_channels::forms::{DeliveryState, Sent};
use pack_channels::words;
use proofs_host::{decode, done, refused};

/// The sends the service of `pack` took, as its rows are stored. The vault is closed by the read: reopen it.
fn taken(vault: &mut Vault, pack: &str) -> Vec<Taken> {
    vault.rows_of::<Taken>(&table_taken(pack))
}

/// One send by the Owner under a call id of the test's choosing, so that the same call can be made again.
fn send_under(vault: &mut Vault, call: &str, args: &SendArgs) -> Sent {
    let answer = vault.host().call_with_this_machines_key(CallId::of(&[call.as_bytes()]), verbs::SEND, frame_at(args, home()).encode(), home()).expect("this machine keeps the Owner's key");
    let (output, receipt) = done(answer, &verbs::SEND);
    assert_eq!(receipt.end, ReceiptEnd::Applied, "the send's receipt says it was applied");
    let sent: Sent = decode(&output);
    // Sentence 1: the receipt of a send that was delivered ends in `delivered_to_channel`, and no other does.
    assert_eq!(receipt.word, (sent.state == DeliveryState::Delivered).then_some(words::DELIVERED_TO_CHANNEL), "the receipt's word follows the delivery's state: {:?}", sent.state);
    sent
}

/// Sentence 1, as far as the core carries it: with one test platform installed as a filler, a send in a thread
/// makes one request at the platform; the delivery row is delivered with the service's id; the same call again
/// sends nothing, before the close and after the reopen.
#[test]
fn a_send_makes_one_request_at_the_platform_its_delivery_is_delivered_with_the_services_id_and_the_same_call_again_sends_nothing() {
    let mut vault = vault_with(&[("test-platform", Service::Answers)]);
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, "test-platform", "chat-42", home()));
    let args = send_args("send", &thread, &turn);
    let sent = send_under(&mut vault, "one send", &args);
    assert_eq!(sent.state, DeliveryState::Delivered);
    // The same call again, before any close: the same answer, and nothing more at the far side.
    assert_eq!(send_under(&mut vault, "one send", &args), sent);
    let at_the_service = taken(&mut vault, "test-platform");
    assert_eq!(at_the_service.len(), 1, "one request reached the platform: {at_the_service:?}");
    assert_eq!((at_the_service[0].word.as_str(), at_the_service[0].conversation.as_str(), at_the_service[0].text_bytes), ("send", "chat-42", WORDS.len() as u64), "it carried the word, the conversation and the turn's words");
    // After a close and a reopen: the same call gives the same answer, a tick sends nothing, one row stands.
    vault.reopen();
    assert_eq!(send_under(&mut vault, "one send", &args), sent);
    vault.ticks(3);
    assert_eq!(taken(&mut vault, "test-platform").len(), 1, "nothing was sent twice");
    assert_eq!(super::platform::calls("test-platform", "encode"), 1, "the platform's send entry ran once for three calls of the same act, before the close and after the reopen");
    let rows = deliveries(&mut vault);
    assert_eq!(rows.len(), 1, "one delivery row for one send: {rows:?}");
    assert_eq!((rows[0].state, rows[0].service_id.as_deref(), &rows[0].turn, rows[0].platform.as_str()), (DeliveryState::Delivered, Some(at_the_service[0].service_id.as_str()), &turn, "test-platform"), "delivered with the id the service gave");
    assert_eq!((rows[0].route.outside.as_str(), sent.delivery.table.as_str()), ("chat-42", "channels.delivery"), "the row keeps its route; the answer names the row");
}

/// Sentence 3, its send half: a send whose service gave no answer is unknown; after a close and a reopen one tick
/// looks it up by the send's key through the filler's look-up and settles it; nothing is sent twice.
#[test]
fn a_send_whose_service_gave_no_answer_is_unknown_and_after_a_reopen_one_tick_looks_it_up_by_its_key_and_settles_it_and_nothing_is_sent_twice() {
    let mut vault = vault_with(&[("test-platform", Service::TakesAndGivesNoAnswer)]);
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, "test-platform", "chat-42", home()));
    let sent = send_under(&mut vault, "one send", &send_args("send", &thread, &turn));
    assert_eq!(sent.state, DeliveryState::Unknown, "no answer proves no delivery");
    let at_the_service = taken(&mut vault, "test-platform");
    assert_eq!(at_the_service.len(), 1, "the service did take the message");
    assert_eq!(deliveries(&mut vault)[0].state, DeliveryState::Unknown);
    vault.reopen();
    // Before the look-up is due nothing changes; when it is due one tick settles the delivery.
    vault.tick_after(1_000);
    assert_eq!(deliveries(&mut vault)[0].state, DeliveryState::Unknown, "the look-up is not due yet");
    vault.reopen();
    vault.tick_after(pack_channels::defaults::LOOKUP_AFTER_MS as u64);
    let rows = deliveries(&mut vault);
    assert_eq!((rows.len(), rows[0].state, rows[0].service_id.as_deref()), (1, DeliveryState::Delivered, Some(at_the_service[0].service_id.as_str())), "settled from the look-up, with the service's id: {rows:?}");
    vault.reopen();
    vault.ticks(3);
    assert_eq!(taken(&mut vault, "test-platform").len(), 1, "the look-up sent nothing");
}

/// An outcome nobody can tell: the delivery rests unknown, the look-up asks once, and nothing is sent again.
#[test]
fn a_send_whose_outcome_the_platform_cannot_tell_rests_unknown_and_is_never_sent_again() {
    let mut vault = vault_with(&[("test-platform", Service::TakesAndCannotTell)]);
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, "test-platform", "chat-42", home()));
    let sent = send_under(&mut vault, "one send", &send_args("send", &thread, &turn));
    assert_eq!(sent.state, DeliveryState::Unknown);
    vault.tick_after(pack_channels::defaults::LOOKUP_AFTER_MS as u64);
    vault.tick_after(pack_channels::defaults::LOOKUP_AFTER_MS as u64);
    vault.ticks(3);
    assert_eq!(taken(&mut vault, "test-platform").len(), 1, "one request reached the platform and no look-up sent another");
    assert_eq!((super::platform::calls("test-platform", "encode"), super::platform::calls("test-platform", "lookup")), (1, 1), "the platform was asked once what became of the send, and a send that rests unknown is not asked about again");
    let rows = deliveries(&mut vault);
    assert_eq!((rows.len(), rows[0].state, &rows[0].service_id), (1, DeliveryState::Unknown, &None), "unknown is not delivered: {rows:?}");
    // A person finds the send that rests unknown by its state, to decide on it; no delivered send is among them.
    vault.reopen();
    use pack_channels::forms::{ReadAnswer, ReadArgs};
    let ReadAnswer::Deliveries(unknown) = vault.owner(verbs::READ, &ReadArgs::DeliveriesIn { state: DeliveryState::Unknown }, home()) else { panic!("deliveries") };
    assert_eq!((unknown.len(), &unknown[0].0, &unknown[0].1.turn), (1, &sent.delivery, &turn));
    assert_eq!(vault.owner::<_, ReadAnswer>(verbs::READ, &ReadArgs::DeliveriesIn { state: DeliveryState::Delivered }, home()), ReadAnswer::Deliveries(Vec::new()));
}

/// Sentence 4: with two platforms installed the thread's row picks the filler and the other is not called; a word
/// the filler does not carry is refused with `channels.word_not_carried` and the words it offers.
#[test]
fn with_two_platforms_the_threads_row_picks_the_filler_and_the_other_is_not_called_and_a_word_it_does_not_carry_is_refused_with_the_words_it_offers() {
    let mut vault = vault_with(&[("platform-a", Service::Answers), ("platform-b", Service::Answers)]);
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, "platform-b", "chat-42", home()));
    let refusal = refused(vault.owner_frame(verbs::SEND, frame_at(&send_args("narrowcast", &thread, &turn), home()), home()));
    assert_eq!(refusal.word, words::WORD_NOT_CARRIED, "{refusal}");
    assert!(refusal.why.contains("send, send_media, react, edit"), "the refusal lists the words the platform offers: {refusal}");
    let sent = send_under(&mut vault, "one send", &send_args("send", &thread, &turn));
    assert_eq!(sent.state, DeliveryState::Delivered);
    assert_eq!(taken(&mut vault, "platform-b").len(), 1, "the platform the thread names took the one send");
    // At the OTHER filler: no entry of it was called at all, not for a send and not to describe itself; and its
    // rows show no send.
    use super::platform::calls;
    assert_eq!((calls("platform-a", "describe"), calls("platform-a", "encode"), calls("platform-a", "lookup")), (0, 0, 0), "the other platform was not called");
    assert!(taken(&mut vault, "platform-a").is_empty(), "the other platform took nothing");
    assert_eq!(calls("platform-b", "encode"), 1, "the thread's platform was handed one send; the refused word reached no send entry");
}

/// A platform that refuses: the delivery is failed with the platform's reason, and nothing is looked up or sent again.
#[test]
fn a_send_the_service_refuses_is_failed_with_its_reason_and_is_not_sent_again() {
    let mut vault = vault_with(&[("test-platform", Service::Refuses)]);
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, "test-platform", "chat-42", home()));
    let sent = send_under(&mut vault, "one send", &send_args("send", &thread, &turn));
    assert_eq!(sent.state, DeliveryState::Failed);
    vault.tick_after(pack_channels::defaults::LOOKUP_AFTER_MS as u64);
    let rows = deliveries(&mut vault);
    assert_eq!((rows[0].state, rows[0].reason.as_deref()), (DeliveryState::Failed, Some("chat_not_found")));
    assert!(taken(&mut vault, "test-platform").is_empty());
    // Counted where a refused attempt is seen too: the send entry ran once, and a failed send is not looked up.
    assert_eq!((super::platform::calls("test-platform", "encode"), super::platform::calls("test-platform", "lookup")), (1, 0), "one attempt, no second one and no look-up");
}

/// A thread that names a platform whose pack is not installed: the send is refused with `channels.no_platform`.
#[test]
fn a_send_in_a_thread_whose_platform_is_not_installed_is_refused_with_no_platform() {
    let mut vault = vault_with(&[("test-platform", Service::Answers)]);
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, "platform-gone", "chat-42", home()));
    let refusal = refused(vault.owner_frame(verbs::SEND, frame_at(&send_args("send", &thread, &turn), home()), home()));
    assert_eq!(refusal.word, words::NO_PLATFORM, "{refusal}");
    assert!(refusal.why.contains("platform-gone"), "the refusal names the platform: {refusal}");
    assert!(deliveries(&mut vault).is_empty(), "a refused send leaves no delivery");
}

/// A member's send asks every time. She holds what the install gave her role and nothing given by hand; her send
/// is held for the Owner, nothing reaches the platform before his yes, and after it the send leaves once. The
/// Owner is asked EXACTLY ONCE for one send: his yes to `channels.send` covers the platform pack's own send entry
/// below it. (Turned round: until the core's held acts in depth this test pinned two asks, request CHAN-R1.) The
/// call names the thread's binding row as the row its run binds (`ActInput::binds`, need BOUND-KEYS): a row bound
/// that the ask did not carry asks again.
#[test]
fn a_members_send_is_held_for_the_owner_and_leaves_once_after_his_one_yes_with_no_power_given_by_hand() {
    let mut vault = vault_with(&[("test-platform", Service::Answers)]);
    let member = vault.let_in("a member", Some(home()));
    let thread = a_thread(&mut vault, "test-platform", "chat-42", home());
    let put: proofs_test_client::forms::PutOutput = vault.done_by(Some(member.key), proofs_test_client::verbs::PUT, &proofs_test_client::forms::PutArgs { text: WORDS.to_string() }, home());
    let turn = record_key(RecordId(put.note));
    let binding = RowKey::new(pack_channels::kinds::TABLE_BINDING, [thread.key.as_slice(), b"/binding"].concat());
    let frame = ActInput { binds: vec![binding], ..frame_at(&send_args("send", &thread, &turn), home()) };
    let held = vault.call(Some(member.key), verbs::SEND, frame, home());
    assert!(matches!(held, CallAnswer::Held { .. }), "a member's send is held: {held:?}");
    let mut asks = 0;
    while vault.open_asks().len() == 1 && asks < 8 {
        assert!(taken(&mut vault, "test-platform").is_empty(), "nothing leaves before the Owner's yes number {}", asks + 1);
        vault.reopen();
        vault.answer_the_one_open_ask();
        vault.ticks(4);
        asks += 1;
    }
    assert_eq!((asks, vault.open_asks().len()), (1, 0), "the Owner was asked exactly once for one send, and no ask is left open");
    assert_eq!(taken(&mut vault, "test-platform").len(), 1, "the send left once after the yes");
    assert_eq!(super::platform::calls("test-platform", "encode"), 1, "the platform's send entry ran once");
    let rows = deliveries(&mut vault);
    assert_eq!((rows.len(), rows[0].state), (1, DeliveryState::Delivered), "{rows:?}");
    // She is in the thread's place and reads her turn: the delivery of it is hers to read.
    vault.reopen();
    let pack_channels::forms::ReadAnswer::Deliveries(seen) = vault.done_by(Some(member.key), verbs::READ, &pack_channels::forms::ReadArgs::Deliveries { turn: turn.clone() }, home()) else { panic!("deliveries") };
    assert_eq!((seen.len(), seen[0].1.state), (1, DeliveryState::Delivered), "a member in the thread reads the delivery of a turn she reads");
}

/// What an installed platform carries is read through its own answer; a word over the vocabulary's ceiling is
/// refused before anything is read or written.
#[test]
fn what_a_platform_carries_is_its_own_answer_and_a_word_over_the_ceiling_is_refused() {
    use pack_channels::forms::{ReadAnswer, ReadArgs};
    let mut vault = vault_with(&[("test-platform", Service::Answers)]);
    let carried: ReadAnswer = vault.owner(verbs::READ, &ReadArgs::Carried { platform: name("test-platform") }, home());
    assert_eq!(carried, ReadAnswer::Carried(super::platform::carried("test-platform")));
    let gone = refused(vault.owner_answer(verbs::READ, &ReadArgs::Carried { platform: name("platform-gone") }, home()));
    assert_eq!(gone.word, words::NO_PLATFORM, "{gone}");
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, "test-platform", "chat-42", home()));
    let long = refused(vault.owner_frame(verbs::SEND, frame_at(&send_args(&"w".repeat(65), &thread, &turn), home()), home()));
    assert_eq!(long.word, words::UNREADABLE, "{long}");
    assert!(taken(&mut vault, "test-platform").is_empty() && deliveries(&mut vault).is_empty(), "nothing was sent or written");
}

/// A word about an earlier message names the service's id of the message its turn became in the same thread,
/// and never the id of a message of another thread.
#[test]
fn an_edit_names_the_services_id_of_the_message_its_turn_became_in_the_same_thread() {
    let mut vault = vault_with(&[("test-platform", Service::Answers)]);
    let turn = a_turn(&mut vault, home());
    let (thread, other) = (a_thread(&mut vault, "test-platform", "chat-42", home()), a_thread(&mut vault, "test-platform", "chat-43", home()));
    send_under(&mut vault, "the message", &send_args("send", &thread, &turn));
    let edit = |thread: &RowKey| SendArgs { about: Some(turn.clone()), ..send_args("edit", thread, &turn) };
    send_under(&mut vault, "its edit", &edit(&thread));
    // The same turn was never delivered into the other thread: an edit there has no message to name. It is
    // refused before anything leaves, and never sent bare or with a message of another conversation.
    let refusal = refused(vault.owner_frame(verbs::SEND, frame_at(&edit(&other), home()), home()));
    assert_eq!(refusal.word, words::NO_SUCH_DELIVERY, "{refusal}");
    let at_the_service = taken(&mut vault, "test-platform");
    let edits: Vec<_> = at_the_service.iter().filter(|taken| taken.word == "edit").collect();
    let message = at_the_service.iter().find(|taken| taken.word == "send").map(|taken| taken.service_id.clone());
    assert_eq!((edits.len(), edits[0].conversation.as_str(), &edits[0].about), (1, "chat-42", &message), "one edit left, into the message's own conversation, naming the message");
}

/// Nothing waits in a row of the pack to be released: a release or a cancel called by hand finds no verb, also by
/// the Owner; a send leaves in its own act (the Owner's) and its delivery is never in a state that waits.
#[test]
fn no_send_waits_in_a_row_of_the_pack_and_a_release_or_a_cancel_by_hand_finds_no_verb() {
    let mut vault = vault_with(&[("test-platform", Service::Answers)]);
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, "test-platform", "chat-42", home()));
    let sent = send_under(&mut vault, "one send", &send_args("send", &thread, &turn));
    assert_eq!(sent.state, DeliveryState::Delivered, "the Owner's send left in its own act");
    for gone in ["channels.release", "channels.cancel"] {
        let frame = ActInput { args: postcard::to_allocvec(&sent.delivery).expect("plain data"), ..ActInput::default() };
        let refusal = refused(vault.owner_frame(name(gone), frame, home()));
        assert_eq!(refusal.word.as_str(), "gate.no_such_verb", "{gone} by hand is refused: {refusal}");
    }
    assert_eq!(taken(&mut vault, "test-platform").len(), 1, "one request, and no second one by a release called by hand");
}

/// The lead's ruling 3 on the second reading (HIGH 4): `channels.send` reads its recipients from the frame, and the
/// body takes only a frame that names exactly the thread's contacts as its row holds them. A frame that names
/// nobody, another address, one more or the same one twice is refused with `channels.recipients_differ` before the
/// platform is asked anything; the frame with the true audience leaves once.
#[test]
fn a_send_whose_frame_names_other_recipients_than_the_threads_contacts_is_refused_before_the_platform_is_called() {
    let mut vault = vault_with(&[("test-platform", Service::Answers)]);
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, "test-platform", "chat-42", home()));
    let args = send_args("send", &thread, &turn);
    for wrong in [&[][..], &["someone-else@platform.example"][..], &[CONTACT, "someone-else@platform.example"][..], &[CONTACT, CONTACT][..]] {
        let refusal = refused(vault.owner_frame(verbs::SEND, frame_naming(&args, home(), wrong), home()));
        assert_eq!(refusal.word, words::RECIPIENTS_DIFFER, "{wrong:?}: {refusal}");
        assert!(!refusal.why.contains("someone-else"), "the refusal names no address: {refusal}");
    }
    assert!(taken(&mut vault, "test-platform").is_empty() && deliveries(&mut vault).is_empty(), "nothing was sent or written");
    vault.reopen();
    assert_eq!(send_under(&mut vault, "one send", &args).state, DeliveryState::Delivered, "the frame that names the thread's contacts leaves");
    assert_eq!(taken(&mut vault, "test-platform").len(), 1);
}

/// HIGH 6 of the second reading, and sentence 4's "the identity's row picks": who speaks in a thread is the answer
/// of `identity.select`, asked at every send, and no data of the binding (a thread's row has no field for it).
/// Where the selector answers that none fits, the send is refused with `channels.no_identity` and the platform the
/// thread names is not called; where it answers, the platform is handed the selector's identity and address.
/// (The selector is the tests' stand-in: the real one is the pack `channel-identity`, which is not built.)
#[test]
fn who_speaks_in_a_thread_is_the_answer_of_identity_select_and_where_none_fits_nothing_is_sent() {
    let mut vault = vault_with_speakers(&[("platform-a", Service::Answers), ("platform-b", Service::Answers)], &["platform-a"]);
    let turn = a_turn(&mut vault, home());
    let (spoken, silent) = (a_thread(&mut vault, "platform-a", "chat-42", home()), a_thread(&mut vault, "platform-b", "chat-43", home()));
    let refusal = refused(vault.owner_frame(verbs::SEND, frame_at(&send_args("send", &silent, &turn), home()), home()));
    assert_eq!(refusal.word, words::NO_IDENTITY, "{refusal}");
    assert!(refusal.why.contains("identity.none_fits"), "the refusal says what the selector answered: {refusal}");
    assert!(taken(&mut vault, "platform-b").is_empty(), "the platform of a thread nobody speaks in was not called");
    vault.reopen();
    let sent = send_under(&mut vault, "one send", &send_args("send", &spoken, &turn));
    assert_eq!(sent.state, DeliveryState::Delivered);
    let at_the_service = taken(&mut vault, "platform-a");
    assert_eq!((at_the_service.len(), at_the_service[0].from.as_str()), (1, super::identity::ADDRESS), "the platform was handed the address the selector answered");
    let rows = deliveries(&mut vault);
    assert_eq!((rows.len(), rows[0].identity), (1, identity()), "the delivery names the identity the selector answered");
}

/// HIGH 8 and 9 of the second reading. A target is the delivery that CREATED the message its turn became: after a
/// reaction on the same turn was delivered (the service gave an id for it too), a later edit still names the
/// MESSAGE, never the reaction's id. The payload and the target are settled per word before anything is sent: a
/// reaction is handed no text and its mark; an edit that names no turn, a plain send that names one, a reaction
/// with no mark and a mark on a word that carries none are refused with `channels.no_target` and nothing leaves.
#[test]
fn a_word_about_a_message_names_the_delivery_that_created_it_and_a_bare_or_misfit_word_is_refused_before_it_leaves() {
    let mut vault = vault_with(&[("test-platform", Service::Answers)]);
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, "test-platform", "chat-42", home()));
    send_under(&mut vault, "the message", &send_args("send", &thread, &turn));
    let reaction = send_under(&mut vault, "a reaction", &SendArgs { mark: Some("+1".to_string()), ..send_args("react", &thread, &turn) });
    assert_eq!(reaction.state, DeliveryState::Delivered);
    send_under(&mut vault, "its edit", &SendArgs { about: Some(turn.clone()), ..send_args("edit", &thread, &turn) });
    let bare_edit = send_args("edit", &thread, &turn);
    let send_about = SendArgs { about: Some(turn.clone()), ..send_args("send", &thread, &turn) };
    let react_bare = send_args("react", &thread, &turn);
    let react_control = SendArgs { mark: Some("\u{7}".to_string()), ..send_args("react", &thread, &turn) };
    let send_marked = SendArgs { mark: Some("+1".to_string()), ..send_args("send", &thread, &turn) };
    for (what, misfit) in [("an edit of nothing", &bare_edit), ("a send about a turn", &send_about), ("a reaction with no mark", &react_bare), ("a mark that is a control character", &react_control), ("a mark on a send", &send_marked)] {
        let refusal = refused(vault.owner_frame(verbs::SEND, frame_at(misfit, home()), home()));
        assert_eq!(refusal.word, words::NO_TARGET, "{what}: {refusal}");
    }
    let at_the_service = taken(&mut vault, "test-platform");
    assert_eq!(at_the_service.len(), 3, "the message, the reaction and the edit left; no misfit word did: {at_the_service:?}");
    let by_word = |word: &str| at_the_service.iter().find(|taken| taken.word == word).expect("it left");
    let message = Some(by_word("send").service_id.clone());
    assert_ne!(Some(by_word("react").service_id.clone()), message, "the service gave the reaction an id of its own");
    assert_eq!((by_word("react").text_bytes, by_word("react").mark.as_deref(), &by_word("react").about), (0, Some("+1"), &message), "a reaction is handed no text, its mark and the message");
    assert_eq!(&by_word("edit").about, &message, "the edit names the message, not the reaction that was delivered after it");
}

/// A thread's binding is a row under the thread's stored id that changes in place (the lead's ruling on the second
/// reading's line on `channels.thread.bind`). A thread bound to one platform is BOUND AGAIN to another: the same
/// thread, the next send goes to the other platform, and the first conversation's id stands in no row. UNBOUND,
/// the thread stays, without contacts (they are the binding's), is listed by no read and takes no send. Bound once more it sends again. An
/// erase of the thread, with the body switched off, takes the binding: no stored row of the vault holds any of the
/// conversations' ids or the contact's address. (The far side keeps its own rows: the test platforms' tables.)
#[test]
fn a_thread_is_bound_again_to_another_platform_and_unbound_in_place_and_its_erase_takes_the_binding() {
    use pack_channels::forms::{ReadAnswer, ReadArgs};
    let mut vault = vault_with(&[("platform-a", Service::Answers), ("platform-b", Service::Answers)]);
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, "platform-a", "chat-42-of-the-heron", home()));
    let send = |vault: &mut Vault, call: &str| send_under(vault, call, &send_args("send", &thread, &turn)).state;
    let bind = |vault: &mut Vault, to: Option<(&str, &str)>| -> Bound {
        let to = to.map(|(pack, outside)| Binding { platform: name(pack), outside: outside.to_string() });
        let contacts = to.iter().map(|_| CONTACT.to_string()).collect();
        vault.owner(verbs::THREAD_BIND, &BindArgs { thread: Some(thread.clone()), to, contacts }, home())
    };
    let ours = |tables: Vec<String>| tables.into_iter().filter(|table| !table.starts_with("platform-a.") && !table.starts_with("platform-b.")).collect::<Vec<_>>();
    // A delivery keeps its route. No kept answer holds a conversation's id.
    let (binding_row, delivery_row) = (vec!["channels.binding (channels.binding)".to_string()], vec!["channels.delivery (channels.delivery)".to_string()]);
    assert_eq!(send(&mut vault, "the first send"), DeliveryState::Delivered);
    // The thread's record is written by the act's PROVED writer, the Owner, and labelled as a person's statement.
    use core_pack_api::rows::memory::{RecordBody, Source, WriterClass};
    let record: RecordBody = vault.stored_rows().into_iter().find(|(key, _)| key == &thread).and_then(|(_, row)| row.read()).expect("the thread's record");
    assert_eq!((record.writer.class, record.source), (WriterClass::Human, Source::UserStated));
    vault.reopen();

    // Bound again, to another platform: the same thread, its one binding row written again in place.
    assert_eq!(bind(&mut vault, Some(("platform-b", "room-7-of-the-crane"))).thread, thread);
    assert_eq!(send(&mut vault, "the second send"), DeliveryState::Delivered);
    assert_eq!((taken(&mut vault, "platform-a").len(), taken(&mut vault, "platform-b").len()), (1, 1), "the second send went to the platform the thread is bound to now");
    assert_eq!(ours(vault.tables_holding(b"chat-42-of-the-heron")), delivery_row, "the binding was written again in place: the first conversation's id stands only in the route of the delivery made under it");
    assert_eq!(ours(vault.tables_holding(b"room-7-of-the-crane")), [binding_row.clone(), delivery_row.clone()].concat());
    vault.reopen();

    // Unbound: the thread stays, without contacts (they are the binding's), is listed by no read and takes no send.
    assert_eq!(bind(&mut vault, None).thread, thread);
    let unbound = vault.host().call_with_this_machines_key(CallId::of(&[b"a send into the unbound thread"]), verbs::SEND, frame_at(&send_args("send", &thread, &turn), home()).encode(), home()).expect("this machine keeps the Owner's key");
    assert_eq!(refused(unbound).word, words::NOT_BOUND);
    let listed: ReadAnswer = vault.done_by(None, verbs::READ, &ReadArgs::Threads, home());
    assert_eq!(listed, ReadAnswer::Threads(Vec::new()));
    assert_eq!(ours(vault.tables_holding(b"room-7-of-the-crane")), delivery_row, "the binding row is deleted; the delivery made under it keeps its route");
    assert_eq!(ours(vault.tables_holding(CONTACT.as_bytes())), Vec::<String>::new(), "the unbind took the contacts with the binding");
    assert!(vault.stored_rows().iter().any(|(key, _)| key == &thread), "the thread's record stays");
    assert_eq!((taken(&mut vault, "platform-a").len(), taken(&mut vault, "platform-b").len()), (1, 1), "nothing left while it was unbound");
    vault.reopen();

    // Bound once more it sends again; then the erase of the thread takes the binding with it.
    bind(&mut vault, Some(("platform-a", "chat-99-of-the-wren")));
    assert_eq!(send(&mut vault, "the third send"), DeliveryState::Delivered);
    assert_eq!(ours(vault.tables_holding(b"chat-99-of-the-wren")), [binding_row.clone(), delivery_row.clone()].concat());
    vault.reopen();
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_channels::PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&thread, home());
    for gone in ["chat-99-of-the-wren", "room-7-of-the-crane", "chat-42-of-the-heron", CONTACT] {
        assert_eq!(ours(vault.tables_holding(gone.as_bytes())), Vec::<String>::new(), "{gone} after the erase of the thread");
    }
}

/// A DELIVERY KEEPS ITS ROUTE (the second reading's line on the target of a word): a message delivered under one
/// binding of a thread is not what an edit or a reaction names after the thread was bound again, to another
/// platform or to another conversation of the same platform. The word is refused with `channels.target_elsewhere`
/// and nothing is sent: no id of one conversation is handed to another. The turn sent again under the binding in
/// force is a message there, and a word about it names that one.
#[test]
fn a_word_about_a_message_delivered_before_the_thread_was_bound_again_is_refused_and_nothing_is_sent() {
    let mut vault = vault_with(&[("platform-a", Service::Answers), ("platform-b", Service::Answers)]);
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, "platform-a", "chat-42", home()));
    send_under(&mut vault, "the message", &send_args("send", &thread, &turn));
    let edit = SendArgs { about: Some(turn.clone()), ..send_args("edit", &thread, &turn) };
    let react = SendArgs { mark: Some("+1".to_string()), ..send_args("react", &thread, &turn) };
    for (pack, outside) in [("platform-b", "room-7"), ("platform-a", "chat-43")] {
        let _: Bound = vault.owner(verbs::THREAD_BIND, &BindArgs { thread: Some(thread.clone()), to: Some(Binding { platform: name(pack), outside: outside.to_string() }), contacts: vec![CONTACT.to_string()] }, home());
        for word in [&edit, &react] {
            let refusal = refused(vault.owner_frame(verbs::SEND, frame_at(word, home()), home()));
            assert_eq!(refusal.word, words::TARGET_ELSEWHERE, "{} after a bind to {pack} {outside}: {refusal}", word.word);
        }
    }
    assert_eq!((taken(&mut vault, "platform-a").len(), taken(&mut vault, "platform-b").len()), (1, 0), "only the message left; no word about it reached either platform");
    vault.reopen();
    send_under(&mut vault, "the message again", &send_args("send", &thread, &turn));
    send_under(&mut vault, "its edit", &edit);
    let at_a = taken(&mut vault, "platform-a");
    let (again, edited) = (at_a.iter().find(|taken| taken.word == "send" && taken.conversation == "chat-43").expect("the message, sent again"), at_a.iter().find(|taken| taken.word == "edit").expect("the edit"));
    assert_eq!((edited.conversation.as_str(), edited.about.as_deref()), ("chat-43", Some(again.service_id.as_str())), "the edit names the message of the binding in force");
}

/// Once the platform pack's own act is DONE, the send does not end refused (the second reading's line on a
/// filler's inner act): a filler that took the message and answers bytes that are not the port's form leaves ONE
/// delivery, in the unknown state, with its route; the caller is told so, not "refused"; the look-up settles it by
/// the send's key, and nothing is sent twice.
#[test]
fn a_filler_that_took_the_send_and_answers_what_does_not_read_leaves_one_unknown_delivery_that_the_look_up_settles() {
    let mut vault = vault_with(&[("test-platform", Service::TakesAndAnswersWhatDoesNotRead)]);
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, "test-platform", "chat-42", home()));
    let sent = send_under(&mut vault, "one send", &send_args("send", &thread, &turn));
    assert_eq!(sent.state, DeliveryState::Unknown, "an answer that does not read proves nothing: unknown, not refused");
    let at_the_service = taken(&mut vault, "test-platform");
    assert_eq!(at_the_service.len(), 1, "the service did take the message");
    let rows = deliveries(&mut vault);
    assert_eq!((rows.len(), rows[0].state, &rows[0].service_id, rows[0].route.outside.as_str()), (1, DeliveryState::Unknown, &None, "chat-42"), "one delivery stands, unknown, with its route: {rows:?}");
    vault.reopen();
    vault.tick_after(pack_channels::defaults::LOOKUP_AFTER_MS as u64);
    let rows = deliveries(&mut vault);
    assert_eq!((rows.len(), rows[0].state, rows[0].service_id.as_deref()), (1, DeliveryState::Delivered, Some(at_the_service[0].service_id.as_str())), "settled by the look-up: {rows:?}");
    vault.reopen();
    vault.ticks(3);
    assert_eq!(taken(&mut vault, "test-platform").len(), 1, "nothing was sent twice");
}

/// THE CONTACTS BELONG TO THE BINDING (the second reading's line on a bind to another conversation): a bind to
/// another destination that names no contact of it is refused with `channels.no_contacts` and changes nothing; with
/// the contacts of that destination it replaces the old ones in the same act. A send is then checked against the
/// audience of the binding its request goes to: the frame that names the old contact is refused before the platform
/// is called, the frame that names the new one leaves to the new conversation, and the old contact's address stands
/// in no row. A bind to the destination in force with no contact named keeps the ones that stand.
#[test]
fn a_bind_to_another_destination_names_that_destinations_contacts_and_a_send_is_checked_against_them() {
    use pack_channels::forms::{ReadAnswer, ReadArgs, Thread};
    const OTHER: &str = "someone-else@platform-b.example";
    let mut vault = vault_with(&[("platform-a", Service::Answers), ("platform-b", Service::Answers)]);
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, "platform-a", "chat-42", home()));
    let bind = |to: (&str, &str), contacts: &[&str]| BindArgs { thread: Some(thread.clone()), to: Some(Binding { platform: name(to.0), outside: to.1.to_string() }), contacts: contacts.iter().map(|contact| contact.to_string()).collect() };
    let args = send_args("send", &thread, &turn);
    let refusal = refused(vault.owner_answer(verbs::THREAD_BIND, &bind(("platform-b", "room-7"), &[]), home()));
    assert_eq!(refusal.word, words::NO_CONTACTS, "{refusal}");
    let _: Bound = vault.owner(verbs::THREAD_BIND, &bind(("platform-a", "chat-42"), &[]), home());
    let listed: ReadAnswer = vault.done_by(None, verbs::READ, &ReadArgs::Threads, home());
    assert_eq!(listed, ReadAnswer::Threads(vec![(thread.clone(), Thread { platform: name("platform-a"), outside: "chat-42".to_string(), contacts: vec![CONTACT.to_string()] })]), "the refused bind changed nothing, and a bind to the destination in force keeps its contacts");
    let _: Bound = vault.owner(verbs::THREAD_BIND, &bind(("platform-b", "room-7"), &[OTHER]), home());
    let listed: ReadAnswer = vault.done_by(None, verbs::READ, &ReadArgs::Threads, home());
    assert_eq!(listed, ReadAnswer::Threads(vec![(thread.clone(), Thread { platform: name("platform-b"), outside: "room-7".to_string(), contacts: vec![OTHER.to_string()] })]));
    let refusal = refused(vault.owner_frame(verbs::SEND, frame_at(&args, home()), home()));
    assert_eq!(refusal.word, words::RECIPIENTS_DIFFER, "the old destination's contact is not the audience of the new one: {refusal}");
    assert_eq!((taken(&mut vault, "platform-a").len(), taken(&mut vault, "platform-b").len()), (0, 0), "nothing was sent");
    vault.reopen();
    let answer = vault.host().call_with_this_machines_key(CallId::of(&[b"to the new audience"]), verbs::SEND, frame_naming(&args, home(), &[OTHER]).encode(), home()).expect("this machine keeps the Owner's key");
    done(answer, &verbs::SEND);
    let at_b = taken(&mut vault, "platform-b");
    assert_eq!((at_b.len(), at_b[0].conversation.as_str()), (1, "room-7"), "the send went to the new conversation, for its own contacts");
    let holding: Vec<String> = vault.tables_holding(CONTACT.as_bytes()).into_iter().filter(|table| !table.starts_with("platform-")).collect();
    assert_eq!(holding, Vec::<String>::new(), "the old destination's contact stands in no row");
}

/// A delivery that waits for a person's answer is told apart from one in flight, and is looked up at the old pace
/// (old `crates/oneiron/src/outbound/send_lookup.rs`, `UNCERTAIN_SEND_ANSWER_POLL_SECS`, 300 seconds, against 60
/// for a send in flight): the first look-up writes it `held`; a tick 60 seconds later asks the platform nothing;
/// the next look-up comes 300 seconds after the first. Nothing is sent again.
#[test]
fn a_delivery_that_waits_for_a_persons_answer_is_held_and_is_looked_up_at_the_slower_pace() {
    let mut vault = vault_with(&[("test-platform", Service::TakesAndWaitsForAPerson)]);
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, "test-platform", "chat-42", home()));
    assert_eq!(send_under(&mut vault, "one send", &send_args("send", &thread, &turn)).state, DeliveryState::Unknown);
    let lookups = || super::platform::calls("test-platform", "lookup");
    vault.tick_after(pack_channels::defaults::LOOKUP_AFTER_MS as u64);
    assert_eq!((deliveries(&mut vault)[0].state, lookups()), (DeliveryState::Held, 1), "the first look-up tells it apart from a send in flight");
    vault.reopen();
    vault.tick_after(pack_channels::defaults::LOOKUP_AFTER_MS as u64);
    assert_eq!(lookups(), 1, "a held delivery is not looked up at the pace of a send in flight");
    vault.tick_after((pack_channels::defaults::LOOKUP_HELD_AFTER_MS - pack_channels::defaults::LOOKUP_AFTER_MS) as u64);
    assert_eq!((deliveries(&mut vault)[0].state, lookups()), (DeliveryState::Held, 2), "it is looked up again 300 seconds after the first look-up");
    assert_eq!(taken(&mut vault, "test-platform").len(), 1, "nothing was sent again");
}

/// A word the platform describes as one that costs money for each send is not handed to the platform (the second
/// reading's line on a metered filler): `channels.send` declares no money that leaves and holds none, so the send
/// is refused with `channels.metered_word` before the platform's send entry is called, and nothing is written. A
/// word of the same platform that costs nothing leaves.
#[test]
fn a_word_the_platform_says_costs_money_is_refused_before_the_platforms_send_entry_is_called() {
    let mut vault = vault_with(&[("test-platform", Service::MetersItsSend)]);
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, "test-platform", "chat-42", home()));
    let refusal = refused(vault.owner_frame(verbs::SEND, frame_at(&send_args("send", &thread, &turn), home()), home()));
    assert_eq!(refusal.word, words::METERED_WORD, "{refusal}");
    assert_eq!(super::platform::calls("test-platform", "encode"), 0, "the platform's send entry was not called");
    assert_eq!(send_under(&mut vault, "a word that costs nothing", &send_args("send_media", &thread, &turn)).state, DeliveryState::Delivered);
    let at_the_service = taken(&mut vault, "test-platform");
    assert_eq!((at_the_service.len(), at_the_service[0].word.as_str()), (1, "send_media"), "only the word that costs nothing left");
    assert_eq!(deliveries(&mut vault).len(), 1, "the refused send wrote no delivery");
}
