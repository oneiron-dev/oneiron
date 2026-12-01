//! The delivery pack in a real, rooted vault through the base host and the real Gate (the set-up of `proofs-host`):
//! the four doors every pack owes, and the sentences of its gate that the core as it stands lets it prove.

mod channels_stand_in;

use core_gate::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use pack_delivery_policy::forms::{JudgeArgs, JudgeEnd, Judged, window_fields as wf};
use pack_delivery_policy::ladder::window_value;
use pack_delivery_policy::{VERB_JUDGE, body, declaration, keys, words};
use proofs_host::{Build, Vault, decode, done, refused};

const TEST: Purpose = Purpose::new("delivery.real_vault_test");

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

/// A build with the packs whose send verbs the hook names: mail (landed) and the stand-in of channels.
fn build() -> Build {
    Build::default()
        .with_pack(pack_mail::declaration(), pack_mail::body())
        .with_pack(channels_stand_in::declaration(), channels_stand_in::StandInBody)
        .with_pack(declaration(), body())
}

fn installed() -> Vault {
    let mut vault = Vault::open(build());
    vault.install(&declaration());
    vault
}

fn args_for(receiver: Id) -> JudgeArgs {
    JudgeArgs {
        receiver,
        platform: core_pack_api::base::register::Name::new("mail"),
        from: "sender@example.com".into(),
        word: "message".into(),
        interrupts: true,
        quiet_form: false,
        picked_by_sender: false,
    }
}

fn judged(answer: CallAnswer) -> Judged {
    decode(&done(answer, &VERB_JUDGE).0)
}

/// Two windows that together cover every minute of the day, so that "now" is inside one, whatever the machine's time.
fn all_day() -> Value {
    Value::List(vec![
        window_value(&[(wf::FROM, Value::Int(0)), (wf::TO, Value::Int(720)), (wf::ZONE, Value::Text("UTC".into()))]),
        window_value(&[(wf::FROM, Value::Int(720)), (wf::TO, Value::Int(0)), (wf::ZONE, Value::Text("UTC".into()))]),
    ])
}

#[test]
fn installed_and_used_with_no_step_by_hand() {
    let mut vault = installed();
    let owner: Id = vault.owner_person().into();
    let answer = judged(vault.owner_answer(VERB_JUDGE, &args_for(owner), home()));
    assert_eq!(answer, Judged::Own { end: JudgeEnd::Now, key: None, until: None }, "no window ships: nothing is held");
}

#[test]
fn a_window_held_by_the_owner_holds_his_own_interrupt_to_its_edge_and_names_the_key() {
    let mut vault = installed();
    let owner: Id = vault.owner_person().into();
    done(vault.set(None, keys::WINDOW, all_day()), &core_gate::core_body::part_a::setting::SET);
    match judged(vault.owner_answer(VERB_JUDGE, &args_for(owner), home())) {
        Judged::Own { end: JudgeEnd::HeldUntil, key: Some(key), until: Some(_) } => assert_eq!(key, keys::WINDOW),
        other => panic!("held to the window's edge expected: {other:?}"),
    }
    let picked = JudgeArgs { picked_by_sender: true, ..args_for(owner) };
    assert_eq!(
        judged(vault.owner_answer(VERB_JUDGE, &picked, home())),
        Judged::Own { end: JudgeEnd::Now, key: Some(keys::WINDOW), until: None },
        "a person who picks the moment is not held, and the row is still named",
    );
}

#[test]
fn after_close_reopen_and_tick_the_same_answer() {
    let mut vault = installed();
    let owner: Id = vault.owner_person().into();
    done(vault.set(None, keys::WINDOW, all_day()), &core_gate::core_body::part_a::setting::SET);
    let before = judged(vault.owner_answer(VERB_JUDGE, &args_for(owner), home()));
    vault.close();
    vault.reopen();
    vault.tick_after(1_000);
    let after = judged(vault.owner_answer(VERB_JUDGE, &args_for(owner), home()));
    assert!(matches!(before, Judged::Own { end: JudgeEnd::HeldUntil, .. }), "{before:?}");
    assert!(matches!(after, Judged::Own { end: JudgeEnd::HeldUntil, .. }), "{after:?}");
}

#[test]
fn a_second_reader_who_must_not_see_does_not_see() {
    let mut vault = installed();
    let owner: Id = vault.owner_person().into();
    done(vault.set(None, keys::WINDOW, all_day()), &core_gate::core_body::part_a::setting::SET);
    // A member of the place asks about the Owner: no time of his window is shown.
    let member = vault.let_in("member", Some(home()));
    let refusal = refused(vault.call_as(&member.key, VERB_JUDGE, &args_for(owner), home()));
    assert_eq!(refusal.word, words::WINDOW_NOT_READABLE, "{refusal:?}");
    // A person with no power in the place is refused by the Gate before the body runs.
    let stranger = vault.let_in("stranger", None);
    let refusal = refused(vault.call_as(&stranger.key, VERB_JUDGE, &args_for(stranger.person.into()), home()));
    assert_ne!(refusal.word, words::WINDOW_NOT_READABLE, "the Gate refuses it, not the body: {refusal:?}");
    // The member about themselves is answered.
    let own = judged(vault.call_as(&member.key, VERB_JUDGE, &args_for(member.person.into()), home()));
    assert!(matches!(own, Judged::Own { .. }), "{own:?}");
}

#[test]
fn an_erase_reaches_everything_the_pack_keeps_none() {
    let mut vault = installed();
    let owner: Id = vault.owner_person().into();
    judged(vault.owner_answer(VERB_JUDGE, &args_for(owner), home()));
    let address = b"sender@example.com";
    let rows = vault.stored_rows();
    assert!(rows.iter().all(|(key, _)| !key.table.as_str().starts_with("delivery.")), "the pack keeps no table");
    assert!(vault.tables_holding(address).is_empty(), "a read keeps no answer: the address it was asked about is in no row");
}

/// Gate sentence 8: the hook grants nothing. A send the Gate refused stays refused with the pack installed; with
/// the pack switched off a send goes as the Gate allows (here the Owner's own send, which goes with no ask).
#[test]
fn the_hook_grants_nothing_a_refused_send_stays_refused_and_with_the_pack_off_a_send_goes_as_the_gate_allows() {
    let mut vault = installed();
    vault.install(&channels_stand_in::declaration());
    let thread = home();
    let stranger = vault.let_in("stranger", None);
    let refusal = refused(vault.call_as(&stranger.key, channels_stand_in::SEND, &(), thread));
    assert!(!refusal.word.as_str().starts_with("delivery."), "refused by the Gate, not by this pack: {refusal:?}");
    // With the pack on, the Owner's own send goes as the Gate allows (the hook holds nothing it is not handed).
    done(vault.owner_answer(channels_stand_in::SEND, &(), thread), &channels_stand_in::SEND);
    // The hook RAN before that send (its note is on the act's measurement row), and stopped nothing.
    let ran = vault.tables_holding(b"this hook is not handed its own keys");
    let not_reached = vault.tables_holding(b"the hook was not run");
    vault.reopen();
    assert!(!ran.is_empty() && not_reached.is_empty(), "the hook ran: {ran:?}; not reached: {not_reached:?}");
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_delivery_policy::PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    let refusal = refused(vault.call_as(&stranger.key, channels_stand_in::SEND, &(), thread));
    assert!(!refusal.word.as_str().starts_with("delivery."), "{refusal:?}");
    done(vault.owner_answer(channels_stand_in::SEND, &(), thread), &channels_stand_in::SEND);
}
