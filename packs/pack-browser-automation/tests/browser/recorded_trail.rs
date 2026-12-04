//! The recorded trail's two doors (the old `session/demonstration.rs` and `session/trail.rs`): a person's input is
//! never in the trail, and a field's own secret mark is taken first, before any label.

use crate::harness::*;
use pack_browser_automation::forms::{Act, ReleaseArgs, Recorded, SeatRef, SeatSeen};
use pack_browser_automation::verbs;
use serde_json::{Value as Json, json};

fn trail_of(vault: &mut Vault, seat: core_pack_api::base::fingerprint::Id) -> (Json, String) {
    let recorded: Recorded = vault.done_by(None, verbs::RECORDED_READ, &SeatRef { seat }, home());
    (serde_json::from_slice(&recorded.trail).expect("the trail is JSON"), String::from_utf8_lossy(&recorded.trail).into_owned())
}

/// A PERSON'S INPUT IS NEVER IN THE TRAIL. A recorder that kept what a person typed and chose while they held the
/// guest (its contract says it never does) hands it to no reader: the text and the option are handed on only for a
/// step whose receipt names one of the seat's own journalled acts; every other step says that they were withheld.
#[test]
fn what_a_person_typed_during_a_takeover_is_in_no_read_of_the_trail_after_the_release() {
    let mut vault = Vault::installed();
    let member = vault.let_in("member-a", Some(home())).key;
    let seat = vault.open_seat(Some(member)).seat;
    started(vault.act(None, seat, Act::Type { target: "e2".into(), text: "bob@example.org".into(), clear: true }), &verbs::ACT);
    vault.ticks(4);
    let _: SeatSeen = vault.done_by(Some(member), verbs::TAKEOVER_TAKE, &SeatRef { seat }, home());
    let kept = |seq: u64, verb: &str, operand: &str, value: &str, act: Option<&str>| {
        let mut step = json!({ "seq": seq, "verb": verb, "url": format!("{SITE}/account"), "title": "Account", "target_name": "Note", "target_role": "textbox", "target_locator": "loc-e2" });
        step[operand] = json!(value);
        step["act"] = act.map_or(Json::Null, Json::from);
        step
    };
    // Typed and chosen by the person; the third names an act that is none of the seat's.
    let of_no_act = "ab".repeat(33);
    for step in [kept(2, "type", "text", "what the person wrote", None), kept(3, "select", "option", "what the person chose", None), kept(4, "type", "text", "typed under another act", Some(&of_no_act))] {
        vault.guest.lock().expect("the guest").recorded.push(step);
    }
    let _: SeatSeen = vault.done_by(Some(member), verbs::TAKEOVER_RELEASE, &ReleaseArgs { seat, signed_in: None }, home());
    let (trail, whole) = trail_of(&mut vault, seat);
    let steps = trail["steps"].as_array().expect("the trail's steps");
    assert_eq!(steps.len(), 4, "{trail}");
    assert_eq!((&steps[0]["text"], &steps[0]["withheld"]), (&json!("bob@example.org"), &Json::Null), "the client's own act keeps its text: {trail}");
    for step in &steps[1..] {
        assert_eq!((&step["text"], &step["option"], &step["withheld"]), (&Json::Null, &Json::Null, &json!(true)), "a step of no act of the seat's says that its operands were withheld: {step}");
    }
    assert!(!whole.contains("the person") && !whole.contains("another act"), "nothing a person typed or chose is handed on: {whole}");
}

/// The field's own secret mark is taken FIRST, before any label (the old `session/trail.rs`, `typed_secret_kind`):
/// a protected field with a plain label, typed with a text that reads as no secret, leaves a mark that a secret
/// was typed and never its text, even for one of the seat's own acts.
#[test]
fn a_protected_field_with_a_plain_label_leaves_a_mark_that_a_secret_was_typed_and_never_its_text() {
    let mut vault = Vault::installed();
    let seat = vault.open_seat(None).seat;
    started(vault.act(None, seat, Act::Type { target: "e2".into(), text: "plain words".into(), clear: true }), &verbs::ACT);
    vault.ticks(4);
    // The recorder read the field as protected before the act; it did not mark the step itself.
    vault.guest.lock().expect("the guest").recorded.last_mut().expect("the act was recorded")["target_secret"] = json!(true);
    let (trail, whole) = trail_of(&mut vault, seat);
    let step = &trail["steps"][0];
    assert_eq!((&step["text"], &step["secret_typed"]), (&Json::Null, &json!(true)), "{trail}");
    assert!(!whole.contains("plain words"), "the text typed into a protected field is not handed on: {whole}");
}
