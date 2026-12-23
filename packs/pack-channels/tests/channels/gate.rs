//! The sentences of the pack's gate that the core as it stands can prove, each named as the promise it proves.
//! "One send" is counted at the far side: the rows of the test platform's own table.

use super::platform::{Service, Taken, table_taken};
use super::*;
use core_gate::types::{CallId, ReceiptEnd};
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

// Loss guarded: words reach the thread contacts who were not the framed audience.
#[test]
fn a_send_naming_outside_recipients_is_refused_before_the_platform_is_called() {
    let mut vault = vault_with(&[("test-platform", Service::Answers)]);
    let (turn, thread) = (a_turn(&mut vault, home()), a_thread(&mut vault, "test-platform", "chat-42", home()));
    let args = send_args("send", &thread, &turn);
    let refusal = refused(vault.owner_frame(verbs::SEND, frame_naming(&args, home(), &["someone-else@platform.example"]), home()));
    assert_eq!(refusal.word, words::RECIPIENTS_DIFFER, "{refusal}");
    assert!(!refusal.why.contains("someone-else"), "the refusal names no address: {refusal}");
    assert!(taken(&mut vault, "test-platform").is_empty() && deliveries(&mut vault).is_empty(), "nothing was sent or written");
    vault.reopen();
    assert_eq!(send_under(&mut vault, "one send", &args).state, DeliveryState::Delivered);
    assert_eq!(taken(&mut vault, "test-platform").len(), 1);
}
