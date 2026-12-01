//! A port between packs (need G1), from a pack's seat: `platforms` offers it, two or more platforms fill it.

use super::platform_filler::{Encodes, LONGEST_TEXT, filler, table_encoded};
use super::platforms::{self, Choice, Described, Sent, Text, kinds, verbs};
use super::{home, rows_in_form, vault_place};
use core_gate::types::{CallAnswer, ReceiptEnd};
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::ActInput;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, roles};
use core_pack_api::rows::scope::Place;
use proofs_host::{Build, Vault, decode, done, owner_answer_on_host, refused};

/// A rooted vault with the offering pack and these platforms, each installed with the core's verb and one tick.
fn vault_with(fillers: &[(&'static str, Encodes)]) -> Vault {
    let mut build = Build::default().with_pack(platforms::declaration(), platforms::body());
    let mut declarations = vec![platforms::declaration()];
    for (pack, encodes) in fillers {
        let (declaration, body) = filler(pack, *encodes);
        build = build.with_pack(declaration.clone(), body);
        declarations.push(declaration);
    }
    let mut vault = Vault::open(build);
    for declaration in &declarations {
        vault.install(declaration);
    }
    vault
}

fn choice(pack: &str) -> Choice {
    Choice { platform: Name::parse(pack).expect("a pack's name") }
}

fn text(text: &str) -> Text {
    Text { text: text.to_string() }
}

/// What the platform `pack` answers for `text`, as `send_text` reports it.
fn sent_by(pack: &str, text: &str) -> Sent {
    Sent { platform: Name::parse(pack).expect("a pack's name"), frame_bytes: format!("{pack}:{text}").len() as u64 }
}

#[test]
fn a_members_call_reaches_the_filler_her_identity_names_and_only_it() {
    let mut vault = vault_with(&[("platform-a", Encodes::Counting), ("platform-b", Encodes::Counting)]);
    let bea = vault.let_in("Bea", Some(home()));
    let _: Choice = vault.done_by(Some(bea.key), verbs::CHOOSE, &choice("platform-a"), home());
    let sent: Sent = vault.done_by(Some(bea.key), verbs::SEND_TEXT, &text("hello"), home());
    assert_eq!(sent, sent_by("platform-a", "hello"), "the answer is the one platform-a gives");
    assert_eq!(vault.rows_of::<u64>(&table_encoded("platform-a")), vec![1], "platform-a encoded one text");
    assert!(vault.rows_of::<u64>(&table_encoded("platform-b")).is_empty(), "platform-b was not reached");
}

#[test]
fn the_other_filler_is_reached_by_naming_it() {
    let mut vault = vault_with(&[("platform-a", Encodes::Reading), ("platform-b", Encodes::Reading)]);
    let bea = vault.let_in("Bea", Some(home()));
    for pack in ["platform-b", "platform-a"] {
        let _: Choice = vault.done_by(Some(bea.key), verbs::CHOOSE, &choice(pack), home());
        let sent: Sent = vault.done_by(Some(bea.key), verbs::SEND_TEXT, &text("hello"), home());
        assert_eq!(sent, sent_by(pack, "hello"));
        let described: Described = vault.done_by(Some(bea.key), verbs::DESCRIBE, &choice(pack), home());
        assert_eq!(described, Described { platform: choice(pack).platform, longest_text: LONGEST_TEXT });
    }
}

#[test]
fn an_identity_that_names_a_pack_that_is_not_installed_is_switched_off_or_does_not_fill_the_port_is_refused_with_a_word_a_person_can_act_on() {
    let mut vault = vault_with(&[("platform-a", Encodes::Reading)]);
    let bea = vault.let_in("Bea", Some(home()));
    let refused_for = |vault: &mut Vault, pack: &str| {
        let _: Choice = vault.done_by(Some(bea.key), verbs::CHOOSE, &choice(pack), home());
        refused(vault.call_as(&bea.key, verbs::SEND_TEXT, &text("hello"), home()))
    };
    // A pack that is not installed: the word says the route is closed, and the sentence names the pack.
    let not_installed = refused_for(&mut vault, "platform-c");
    assert_eq!(not_installed.word.as_str(), "pack.route_halted", "{not_installed}");
    assert!(not_installed.why.contains("platform-c"), "the sentence names the pack to install: {not_installed}");
    // A pack that is installed and has no entry for the operation.
    let no_filler = refused_for(&mut vault, "platforms");
    assert_eq!(no_filler.word.as_str(), "gate.not_a_filler", "{no_filler}");
    assert!(no_filler.why.contains("platforms") && no_filler.why.contains("encode"), "the sentence names the pack and the operation: {no_filler}");
    // A pack that fills, switched off by the Owner after it was chosen.
    let _: Choice = vault.done_by(Some(bea.key), verbs::CHOOSE, &choice("platform-a"), home());
    let _: Sent = vault.done_by(Some(bea.key), verbs::SEND_TEXT, &text("hello"), home());
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &Name::new("platform-a"), vault_place()), &core_pack::verbs::SWITCH_OFF);
    let switched_off = refused(vault.call_as(&bea.key, verbs::SEND_TEXT, &text("hello"), home()));
    assert_eq!(switched_off.word.as_str(), "pack.route_halted", "{switched_off}");
    assert!(switched_off.why.contains("platform-a") && switched_off.why.contains("Off"), "the sentence names the pack and says it is off: {switched_off}");
}

#[test]
fn after_close_reopen_and_tick_the_same_call_gives_the_same_answer() {
    let mut vault = vault_with(&[("platform-a", Encodes::Reading), ("platform-b", Encodes::Reading)]);
    let bea = vault.let_in("Bea", Some(home()));
    let _: Choice = vault.done_by(Some(bea.key), verbs::CHOOSE, &choice("platform-b"), home());
    let before: Sent = vault.done_by(Some(bea.key), verbs::SEND_TEXT, &text("hello"), home());
    vault.reopen();
    assert!(vault.tick_after(100).refused.is_empty());
    let after: Sent = vault.done_by(Some(bea.key), verbs::SEND_TEXT, &text("hello"), home());
    assert_eq!((before.clone(), after), (sent_by("platform-b", "hello"), before));
    let described: Described = vault.done_by(Some(bea.key), verbs::DESCRIBE, &choice("platform-b"), home());
    assert_eq!(described.platform.as_str(), "platform-b");
}

#[test]
fn a_filler_whose_entry_writes_a_row_of_its_own_writes_it_once_for_one_call_also_when_the_call_is_repeated_with_the_same_call_id() {
    let mut vault = vault_with(&[("platform-a", Encodes::Counting)]);
    let _: Choice = vault.owner(verbs::CHOOSE, &choice("platform-a"), vault_place());
    let send = |vault: &mut Vault, call: &str| -> Sent { decode(&done(owner_answer_on_host(vault.host(), call, "platforms.send_text", &text("hello")), &verbs::SEND_TEXT).0) };
    let first = send(&mut vault, "one call");
    assert_eq!(first, sent_by("platform-a", "hello"));
    assert_eq!(send(&mut vault, "one call"), first, "the repeat of the same call gives the same answer");
    assert_eq!(vault.rows_of::<u64>(&table_encoded("platform-a")), vec![1], "one call, one count, also when it is repeated");
    vault.reopen();
    assert_eq!(send(&mut vault, "one call"), first, "and after a close and a reopen");
    assert_eq!(send(&mut vault, "another call"), first);
    assert_eq!(vault.rows_of::<u64>(&table_encoded("platform-a")), vec![2], "a second call is a second count");
    assert_eq!(rows_in_form::<Sent>(&mut vault, &kinds::SENT).len(), 2, "and the offering pack kept one row for each call");
}

#[test]
fn a_filler_that_is_held_holds_the_members_act_and_after_the_owners_yes_the_act_finishes_with_the_fillers_answer() {
    let mut vault = vault_with(&[("platform-a", Encodes::Sending)]);
    let bea = vault.let_in("Bea", Some(home()));
    let _: Choice = vault.done_by(Some(bea.key), verbs::CHOOSE, &choice("platform-a"), home());
    let held = vault.call_as(&bea.key, verbs::SEND_TEXT, &text("hello"), home());
    assert!(matches!(held, CallAnswer::Held { .. }), "the member's act is held with its filler: {held:?}");
    let receipts = vault.confirm_the_one_open_ask();
    let finished = receipts.iter().filter(|receipt| receipt.verb == verbs::SEND_TEXT && receipt.end == ReceiptEnd::Applied).count();
    assert_eq!(finished, 1, "the member's act finishes once after the Owner's yes: {receipts:?}");
    assert_eq!(rows_in_form::<Sent>(&mut vault, &kinds::SENT), vec![sent_by("platform-a", "hello")], "with the filler's answer");
    assert_eq!(vault.rows_of::<u64>(&table_encoded("platform-a")), vec![1], "and the filler encoded once");
}

/// A door of the offering pack's own: the row that names a person's platform is cut to the call's place by the
/// pack's body, so a choice made at one place is not used at another.
#[test]
fn a_platform_chosen_at_one_place_is_not_used_at_another() {
    let mut vault = vault_with(&[("platform-a", Encodes::Reading)]);
    let elsewhere = Place::whole_world(Id::of(Purpose::new("proofs.example_packs"), &[b"elsewhere"]));
    let bea = vault.let_in("Bea", Some(home()));
    vault.give(Holder::person(bea.person), Some(roles::MEMBER), &[], Reach::At(elsewhere));
    let _: Choice = vault.done_by(Some(bea.key), verbs::CHOOSE, &choice("platform-a"), home());
    let _: Sent = vault.done_by(Some(bea.key), verbs::SEND_TEXT, &text("hello"), home());
    let other_place = refused(vault.call_as(&bea.key, verbs::SEND_TEXT, &text("hello"), elsewhere));
    assert_eq!(other_place.word, platforms::words::NO_IDENTITY, "{other_place}");
}

/// The door of a filler's entry: it is reached through a call of the operation and by no call of its own name,
/// neither by a member nor by the Owner, so no caller's input reaches it and its counter does not move.
#[test]
fn a_fillers_entry_is_no_verb_a_person_can_call_by_its_name() {
    let mut vault = vault_with(&[("platform-a", Encodes::Counting)]);
    let bea = vault.let_in("Bea", Some(home()));
    let entry = Name::new("platform-a.encode");
    let request = platforms::EncodeRequest { text: "hello".to_string() };
    for who in [Some(bea.key), None] {
        let refusal = refused(vault.call(who, entry.clone(), ActInput { args: postcard::to_allocvec(&request).expect("plain data"), ..ActInput::default() }, home()));
        assert_eq!(refusal.word.as_str(), "gate.no_such_verb", "{refusal}");
    }
    assert!(vault.rows_of::<u64>(&table_encoded("platform-a")).is_empty(), "the entry did not run");
}
