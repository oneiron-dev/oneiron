//! Both needs together, the shape many packs have: the entry that HEARS asks a port's FILLER. `labels` hears a
//! note and asks `label-maker`, the pack its Setting names, for the label's text.

use super::heard_change::{build, labels_of, own_acts, put};
use super::label_maker::{self, LONG, LabelMakerBody, MAKE, SHORT};
use super::labels::{self, KEY_MAKER, Label};
use super::vault_place;
use core_gate::core_body::part_a::setting as setting_verbs;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::{Declaration, Undo};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::decls::setting::Value;
use proofs_host::{Vault, done};

/// A rooted vault with the notes pack, the pack that hears it and the label-maker, and the Owner's Setting that
/// names the label-maker as the pack which makes a label's text.
fn vault() -> Vault {
    vault_with(label_maker::declaration(), label_maker::body())
}

/// The same vault with this declaration and body of the label-maker.
fn vault_with(maker: Declaration, body: LabelMakerBody) -> Vault {
    let mut vault = Vault::open(build().with_pack(maker.clone(), body));
    for declaration in [proofs_test_client::declaration(), labels::declaration(), maker] {
        vault.install(&declaration);
    }
    done(vault.set(None, KEY_MAKER, Value::Name(label_maker::PACK)), &setting_verbs::SET);
    vault
}

fn texts(labels: &[(Vec<u8>, Label)]) -> Vec<Name> {
    labels.iter().map(|(_, label)| label.text.clone()).collect()
}

#[test]
fn the_entry_that_hears_asks_a_filler_for_the_labels_text_with_no_ask_and_as_the_pack_that_hears() {
    let mut vault = vault();
    put(&mut vault, None, "buy seeds");
    put(&mut vault, None, "buy seeds for the tomatoes and the beans");
    let receipts = vault.ticks(8);
    assert!(vault.open_asks().is_empty(), "nobody is asked: the entry that hears and the read entry it leans on go with no ask");
    assert_eq!(texts(&labels_of(&mut vault)), vec![SHORT, LONG], "each label is the one the label-maker made");
    // Under whose Grant, as a test can tell: the act that hears names the pack as its actor and ONE Grant, the
    // pack's own from its install. No person is on the way.
    let heard: Vec<_> = own_acts(&receipts).collect();
    assert_eq!(heard.len(), 1, "one act heard both notes: {receipts:?}");
    assert_eq!((heard[0].actor.kind, heard[0].under.len()), (HolderKind::Pack, 1), "{:?}", heard[0]);
    // The filler's entry is a read: it leaves no receipt of its own.
    assert!(receipts.iter().all(|receipt| receipt.verb != MAKE), "{receipts:?}");
}

#[test]
fn ten_notes_heard_in_one_stretch_are_labelled_by_one_call_of_the_filler() {
    let mut vault = vault();
    let notes: Vec<Vec<u8>> = (0..10).map(|n| put(&mut vault, None, &format!("note {n}, {}", "long ".repeat(n))).key).collect();
    vault.ticks(8);
    let labelled = labels_of(&mut vault);
    assert_eq!(labelled.iter().map(|(key, _)| key.clone()).collect::<Vec<_>>(), notes, "ten labels, in the order of the notes");
    assert_eq!(texts(&labelled), [vec![SHORT; 3], vec![LONG; 7]].concat(), "each made from its own note");
}

#[test]
fn a_label_maker_that_is_switched_off_refuses_the_entry_that_hears_and_the_notes_are_labelled_when_it_is_on_again() {
    let mut vault = vault();
    let switch = |vault: &mut Vault, verb: Name| done(vault.owner_answer(verb.clone(), &label_maker::PACK, vault_place()), &verb);
    switch(&mut vault, core_pack::verbs::SWITCH_OFF);
    put(&mut vault, None, "buy seeds");
    let (receipts, refused) = vault.ticks_and_refusals(4);
    assert_eq!(own_acts(&receipts).count(), 0, "the entry that hears did not answer: {receipts:?}");
    assert!(refused.iter().any(|refusal| refusal.word.as_str() == "pack.route_halted"), "it was refused with the filler's word: {refused:?}");
    assert!(labels_of(&mut vault).is_empty(), "nothing was acknowledged, so nothing is labelled");
    switch(&mut vault, core_pack::verbs::SWITCH_ON);
    // The same change is told again after the job's back-off.
    vault.machine.later(600_000);
    let (_, refused) = vault.ticks_and_refusals(8);
    assert!(refused.is_empty(), "{refused:?}");
    assert_eq!(texts(&labels_of(&mut vault)), vec![SHORT], "the note that waited is labelled");
}

#[test]
fn a_fillers_reversible_work_reached_from_the_entry_that_hears_goes_with_no_ask() {
    let maker = label_maker::declaration_with_an_entry_of(classes::REVERSIBLE_WORK, Undo::Unstated);
    let mut vault = vault_with(maker.clone(), label_maker::body_of(maker));
    put(&mut vault, None, "buy seeds");
    vault.ticks(8);
    assert!(vault.open_asks().is_empty(), "the filler's reversible work is asked of nobody");
    assert_eq!(texts(&labels_of(&mut vault)), vec![SHORT]);
}

/// An entry that hears is never held, so it cannot wait on a filler whose act is: a filler declared as a send is
/// held for the Owner, the entry that hears is refused, and nothing is acknowledged until he has answered.
#[test]
fn a_filler_that_sends_holds_back_the_entry_that_hears_until_the_owner_says_yes() {
    let maker = label_maker::declaration_with_an_entry_of(classes::OUTBOUND_SEND, Undo::OneWay);
    let mut vault = vault_with(maker.clone(), label_maker::body_of(maker));
    put(&mut vault, None, "buy seeds");
    let (_, refused) = vault.ticks_and_refusals(8);
    assert_eq!(refused.iter().map(|refusal| refusal.word.as_str()).collect::<Vec<_>>(), vec!["pack.port_answered_otherwise"], "the entry that hears is refused: its filler waits");
    let asks = vault.open_asks();
    assert_eq!(asks.iter().map(|ask| ask.class.as_str()).collect::<Vec<_>>(), vec!["checkin.class.outbound_send"], "the Owner is asked for the filler's send, once");
    assert!(labels_of(&mut vault).is_empty(), "nothing is labelled while he has not answered");
    vault.machine.later(600_000);
    let (_, refused) = vault.ticks_and_refusals(8);
    assert_eq!((refused.len(), vault.open_asks().len()), (1, 1), "told again after the back-off, refused again, and no second ask");
    vault.answer_the_one_open_ask();
    vault.machine.later(600_000);
    let (receipts, refused) = vault.ticks_and_refusals(8);
    assert_eq!((refused.len(), own_acts(&receipts).count()), (0, 1), "after his yes the same stretch is told again and answered: {refused:?}");
    assert_eq!(texts(&labels_of(&mut vault)), vec![SHORT], "with the label the filler made");
    // Every later stretch asks him again: a filler that sends makes a pack that hears wait for a person each time.
    put(&mut vault, None, "a second note");
    vault.machine.later(600_000);
    let (_, refused) = vault.ticks_and_refusals(8);
    assert_eq!((refused.len(), vault.open_asks().len()), (1, 1));
}
