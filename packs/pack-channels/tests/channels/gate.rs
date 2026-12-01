//! The sentences of the pack's gate that the core as it stands can prove, each named as the promise it proves.
//! "One send" is counted at the far side: the rows of the test platform's own table.

use super::platform::{Service, Taken, table_taken};
use super::*;
use core_gate::types::{CallAnswer, CallId, ReceiptEnd};
use core_grant::Reach;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use pack_channels::forms::{DeliveryRef, DeliveryState, Sent};
use pack_channels::{keys, words};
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
    decode(&output)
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
    assert_eq!(sent.service_id.as_deref(), Some(at_the_service[0].service_id.as_str()), "delivered with the id the service gave");
    // After a close and a reopen: the same call gives the same answer, a tick sends nothing, one row stands.
    vault.reopen();
    assert_eq!(send_under(&mut vault, "one send", &args), sent);
    vault.ticks(3);
    assert_eq!(taken(&mut vault, "test-platform").len(), 1, "nothing was sent twice");
    let rows = deliveries(&mut vault);
    assert_eq!(rows.len(), 1, "one delivery row for one send: {rows:?}");
    assert_eq!((rows[0].state, &rows[0].service_id, &rows[0].turn, rows[0].platform.as_str()), (DeliveryState::Delivered, &sent.service_id, &turn, "test-platform"));
}

/// Sentence 3, its send half: a send whose service gave no answer is unknown; after a close and a reopen one tick
/// looks it up by the send's key through the filler's look-up and settles it; nothing is sent twice.
#[test]
fn a_send_whose_service_gave_no_answer_is_unknown_and_after_a_reopen_one_tick_looks_it_up_by_its_key_and_settles_it_and_nothing_is_sent_twice() {
    let mut vault = vault_with(&[("test-platform", Service::TakesAndGivesNoAnswer)]);
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, "test-platform", "chat-42", home()));
    let sent = send_under(&mut vault, "one send", &send_args("send", &thread, &turn));
    assert_eq!((sent.state, &sent.service_id), (DeliveryState::Unknown, &None), "no answer proves no delivery");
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
    assert!(taken(&mut vault, "platform-a").is_empty(), "the other platform was not called");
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

/// The undo of a send is true: inside the undo window the delivery waits, its cancel takes it back, and nothing
/// reaches the platform, also after the window has closed.
#[test]
fn inside_the_undo_window_a_send_waits_and_its_cancel_takes_it_back_and_nothing_reaches_the_platform() {
    let mut vault = vault_with(&[("test-platform", Service::Answers)]);
    done(vault.set(None, keys::UNDO_WINDOW, Value::Int(60)), &name("setting.set"));
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, "test-platform", "chat-42", home()));
    let sent = send_under(&mut vault, "one send", &send_args("send", &thread, &turn));
    assert_eq!(sent.state, DeliveryState::Waiting);
    let cancelled: Sent = vault.owner(verbs::CANCEL, &DeliveryRef { delivery: sent.delivery.clone() }, home());
    assert_eq!(cancelled.state, DeliveryState::Cancelled);
    let again = refused(vault.owner_answer(verbs::CANCEL, &DeliveryRef { delivery: sent.delivery.clone() }, home()));
    assert_eq!(again.word, words::NOT_WAITING, "{again}");
    vault.tick_after(61_000);
    vault.ticks(3);
    assert!(taken(&mut vault, "test-platform").is_empty(), "a cancelled send never reached the platform");
    assert_eq!(deliveries(&mut vault)[0].state, DeliveryState::Cancelled);
}

/// When the undo window closes the word leaves, once. As the core stands the release is the pack's own act of
/// the class of a send, so the Owner is asked again before it leaves (request CHAN-R2): nothing leaves before
/// his yes, and one request leaves after it.
#[test]
fn when_the_undo_window_closes_the_word_leaves_once() {
    let mut vault = vault_with(&[("test-platform", Service::Answers)]);
    done(vault.set(None, keys::UNDO_WINDOW, Value::Int(60)), &name("setting.set"));
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, "test-platform", "chat-42", home()));
    let sent = send_under(&mut vault, "one send", &send_args("send", &thread, &turn));
    assert_eq!(sent.state, DeliveryState::Waiting);
    assert!(taken(&mut vault, "test-platform").is_empty(), "nothing leaves inside the window");
    vault.reopen();
    vault.tick_after(61_000);
    let mut asks = 0;
    while !vault.open_asks().is_empty() && asks < 4 {
        assert!(taken(&mut vault, "test-platform").is_empty(), "nothing leaves while the release waits for the Owner");
        vault.reopen();
        vault.answer_the_one_open_ask();
        vault.ticks(4);
        asks += 1;
    }
    vault.ticks(4);
    assert_eq!(taken(&mut vault, "test-platform").len(), 1, "the word left once when the window closed ({asks} asks answered)");
    assert_eq!(deliveries(&mut vault)[0].state, DeliveryState::Delivered);
}

/// A member's send asks every time: it is held for the Owner, nothing reaches the platform before his yes, and
/// after it the send leaves once.
#[test]
fn a_members_send_is_held_for_the_owner_and_leaves_once_after_his_yes() {
    let mut vault = vault_with(&[("test-platform", Service::Answers)]);
    let bea = vault.let_in("Bea", Some(home()));
    vault.give(Holder::person(bea.person), None, &[verbs::THREAD_BIND], Reach::At(home()));
    let put: pack_notes::forms::PutOutput = vault.done_by(Some(bea.key), pack_notes::verbs::PUT, &pack_notes::forms::PutArgs { text: WORDS.to_string() }, home());
    let turn = record_key(RecordId(put.note));
    // A member's binding names no undo, so it is asked too: the Owner says yes, and the thread stands.
    let bind = vault.call_as(&bea.key, verbs::THREAD_BIND, &BindArgs { platform: name("test-platform"), outside: "chat-42".to_string(), identity: identity(), from: "agent@platform.example".to_string() }, home());
    vault.done_or_confirmed(bind, &verbs::THREAD_BIND);
    let pack_channels::forms::ReadAnswer::Threads(threads) = vault.done_by(Some(bea.key), verbs::READ, &pack_channels::forms::ReadArgs::Threads, home()) else { panic!("threads") };
    let bound = Bound { thread: threads[0].0.clone() };
    let held = vault.call(Some(bea.key), verbs::SEND, frame_at(&send_args("send", &bound.thread, &turn), home()), home());
    assert!(matches!(held, CallAnswer::Held { .. }), "a member's send is held: {held:?}");
    assert!(taken(&mut vault, "test-platform").is_empty(), "nothing leaves before the Owner's yes");
    vault.reopen();
    // As the core stands the Owner is asked for the member's send and again for the platform pack's own send
    // entry (request CHAN-R1): every ask is answered with yes, and one request leaves.
    let mut asks = 0;
    while !vault.open_asks().is_empty() && asks < 4 {
        vault.answer_the_one_open_ask();
        vault.ticks(4);
        asks += 1;
    }
    assert!(asks >= 1, "the Owner was asked");
    assert_eq!(taken(&mut vault, "test-platform").len(), 1, "the send left once after the yes ({asks} asks answered)");
    let rows = deliveries(&mut vault);
    assert_eq!((rows.len(), rows[0].state, rows[0].sender), (1, DeliveryState::Delivered, bea.person.0), "{rows:?}");
    // She is in the thread's place and reads her turn: the delivery of it is hers to read.
    vault.reopen();
    let pack_channels::forms::ReadAnswer::Deliveries(seen) = vault.done_by(Some(bea.key), verbs::READ, &pack_channels::forms::ReadArgs::Deliveries { turn: turn.clone() }, home()) else { panic!("deliveries") };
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
    let first = send_under(&mut vault, "the message", &send_args("send", &thread, &turn));
    let edit = |thread: &RowKey| SendArgs { about: Some(turn.clone()), ..send_args("edit", thread, &turn) };
    send_under(&mut vault, "its edit", &edit(&thread));
    // The same turn was never delivered into the other thread: an edit there has no message to name. It is
    // refused before anything leaves, and never sent bare or with a message of another conversation.
    let refusal = refused(vault.owner_frame(verbs::SEND, frame_at(&edit(&other), home()), home()));
    assert_eq!(refusal.word, words::NO_SUCH_DELIVERY, "{refusal}");
    let at_the_service = taken(&mut vault, "test-platform");
    let edits: Vec<_> = at_the_service.iter().filter(|taken| taken.word == "edit").collect();
    assert_eq!((edits.len(), edits[0].conversation.as_str(), &edits[0].about), (1, "chat-42", &first.service_id), "one edit left, into the message's own conversation, naming the message");
}

/// A waiting delivery whose thread was erased before its window closed fails with no route: nothing is sent,
/// and the delivery rests failed.
#[test]
fn a_waiting_send_whose_thread_was_erased_fails_with_no_route_and_nothing_is_sent() {
    let mut vault = vault_with(&[("test-platform", Service::Answers)]);
    done(vault.set(None, keys::UNDO_WINDOW, Value::Int(60)), &name("setting.set"));
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, "test-platform", "chat-42", home()));
    let sent = send_under(&mut vault, "one send", &send_args("send", &thread, &turn));
    assert_eq!(sent.state, DeliveryState::Waiting);
    vault.erase(&thread, home());
    vault.tick_after(61_000);
    let mut asks = 0;
    while !vault.open_asks().is_empty() && asks < 4 {
        vault.answer_the_one_open_ask();
        vault.ticks(4);
        asks += 1;
    }
    vault.ticks(4);
    assert!(taken(&mut vault, "test-platform").is_empty(), "nothing reached the platform");
    let rows = deliveries(&mut vault);
    assert_eq!((rows.len(), rows[0].state, rows[0].reason.as_deref()), (1, DeliveryState::Failed, Some("no_route")), "{rows:?}");
}

/// A word that waited inside the undo window still names the message it is about when it leaves.
#[test]
fn an_edit_that_waited_inside_the_undo_window_still_names_its_message_when_it_leaves() {
    let mut vault = vault_with(&[("test-platform", Service::Answers)]);
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, "test-platform", "chat-42", home()));
    let first = send_under(&mut vault, "the message", &send_args("send", &thread, &turn));
    done(vault.set(None, keys::UNDO_WINDOW, Value::Int(60)), &name("setting.set"));
    let waiting = send_under(&mut vault, "its edit", &SendArgs { about: Some(turn.clone()), ..send_args("edit", &thread, &turn) });
    assert_eq!(waiting.state, DeliveryState::Waiting);
    vault.tick_after(61_000);
    let mut asks = 0;
    while !vault.open_asks().is_empty() && asks < 4 {
        vault.answer_the_one_open_ask();
        vault.ticks(4);
        asks += 1;
    }
    vault.ticks(4);
    let at_the_service = taken(&mut vault, "test-platform");
    let edit = at_the_service.iter().find(|taken| taken.word == "edit").expect("the edit left when its window closed");
    assert_eq!((at_the_service.len(), &edit.about), (2, &first.service_id), "one message, one edit, and the edit names the message");
}
