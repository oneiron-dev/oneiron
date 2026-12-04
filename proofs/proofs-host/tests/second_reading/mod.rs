//! The helpers every pack's tests stand on, held to what a second reading of them asked: the Owner's confirm
//! answers the ask of the act it was handed, and the Owner is who his own call proves.

use core_gate::core_body::part_a::memory::ERASE;
use core_gate::types::CallAnswer;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::Place;
use core_people::{PersonId, PersonKind};
use proofs_test_client::forms::{ListArgs, NoteSeen, PutArgs, PutOutput};
use proofs_host::{Build, Vault};

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("proofs.host_test"), &[b"home"]))
}

fn vault_with_notes() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(proofs_test_client::declaration(), proofs_test_client::body()));
    vault.install(&proofs_test_client::declaration());
    vault
}

/// The Owner's erase of a new note, held for his own confirm: the Gate's answer as it is.
fn held_erase(vault: &mut Vault, text: &str) -> CallAnswer {
    let put: PutOutput = vault.owner(proofs_test_client::verbs::PUT, &PutArgs { text: text.to_string() }, home());
    let args = postcard::to_allocvec(&record_key(RecordId(put.note))).expect("plain data");
    let held = vault.owner_frame(ERASE, ActInput { place: Some(home()), args, ..ActInput::default() }, home());
    assert!(matches!(held, CallAnswer::Held { .. }), "an Owner's erase is held for his own confirm: {held:?}");
    held
}

fn notes(vault: &mut Vault) -> Vec<String> {
    let seen: Vec<NoteSeen> = vault.owner(proofs_test_client::verbs::LIST, &ListArgs::default(), home());
    seen.into_iter().map(|note| note.text).collect()
}

/// The door of the Owner's confirm: with two of his acts held, the confirm of one answers that one's ask and
/// finishes that one's call; the other stays held until its own confirm.
#[test]
fn the_owners_confirm_answers_the_ask_of_the_held_act_it_is_handed_and_no_other() {
    let mut vault = vault_with_notes();
    let (first, second) = (held_erase(&mut vault, "the first note"), held_erase(&mut vault, "the second note"));
    assert_eq!(vault.open_asks().len(), 2);
    vault.done_or_confirmed(second, &ERASE);
    assert_eq!((vault.open_asks().len(), notes(&mut vault)), (1, vec!["the first note".to_string()]), "the second erase is done, the first still waits");
    vault.done_or_confirmed(first, &ERASE);
    assert_eq!((vault.open_asks().len(), notes(&mut vault)), (0, Vec::new()));
}

/// The door the second reading found open: a held answer kept from an act that is already finished must not
/// approve whichever other ask is open.
#[test]
#[should_panic(expected = "no open ask of the held act")]
fn a_kept_answer_of_a_finished_act_does_not_confirm_another_acts_ask() {
    let mut vault = vault_with_notes();
    let first = held_erase(&mut vault, "the first note");
    vault.done_or_confirmed(first.clone(), &ERASE);
    held_erase(&mut vault, "the second note");
    vault.done_or_confirmed(first, &ERASE);
}

/// The same door on the other arm: an act of another verb that is done is not "the act is done".
#[test]
#[should_panic(expected = "the act that is done is the memory.erase that was asked for")]
fn a_done_answer_of_another_verb_is_not_the_act_that_was_asked_for() {
    let mut vault = vault_with_notes();
    let listed = vault.owner_answer(proofs_test_client::verbs::LIST, &ListArgs::default(), home());
    vault.done_or_confirmed(listed, &Name::new("memory.erase"));
}

/// The door of "who is the Owner": his own call proves him, also when the roster lists a member before him. The
/// roster is in the order of the ids, and ids are drawn: vaults are opened until one lists a member first.
#[test]
fn the_owner_is_the_proved_actor_of_his_own_call_also_when_the_roster_lists_a_member_first() {
    for _ in 0..40 {
        let mut vault = Vault::open(Build::default());
        let roster = |vault: &mut Vault| -> Vec<(PersonId, PersonKind)> { vault.owner(Name::new("people.read"), &(), core_vault::log::log_place()) };
        let alone = roster(&mut vault);
        let [(owner, _)] = alone.as_slice() else { panic!("a new vault has one person, its Owner: {alone:?}") };
        vault.let_in("Ben", None);
        vault.let_in("Cy", None);
        assert_eq!(vault.owner_person(), *owner);
        if roster(&mut vault)[0].0 != *owner {
            return;
        }
    }
    panic!("no vault of 40 listed a member before its Owner");
}
