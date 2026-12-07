//! Who reaches an Owner, through the Gate's door on two rooted machines of one vault (the audit's H4; the fold's
//! own tests are `fold/tests/owner_reach.rs` in `core-gate-read`): the power to remove, which the default roles
//! give an Admin, puts no Owner out and removes no key of an Owner.

use crate::vault_place;
use core_gate::core_body::part_b::people as people_verbs;
use core_gate::types::{CallAnswer, ReceiptEnd};
use core_grant::Reach;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, roles};
use core_people::acts::PutOutHow;
use core_people::{PersonId, PersonKind};
use proofs_host::{Build, Vault, decode, done};

/// The acts of the vault's log as this machine stores them, by their keys.
fn log_of(vault: &mut Vault) -> Vec<Vec<u8>> {
    let acts = vault.stored_rows().into_iter().filter(|(key, _)| key.table == Name::new("vault.act")).map(|(key, _)| key.key).collect();
    vault.reopen();
    acts
}

/// Two Owners, an Admin, two machines. The Admin calls `people.put_out` (a removal) and `people.remove_key` on the
/// second Owner with his own key. The put-out is refused with People's word for it; the key's removal is held for
/// the Owner and not applied when he says yes (it waits for his own device, q58). No act of either call is in the log of the machine he called at,
/// and after an exchange none is in the log of the second machine: on both the Owner is in the roster, and her own
/// key still proves her call.
/// What this walk does NOT prove: it passed before the fold's mend of the audit's H4 too (an Admin's key was already
/// refused by its grade), and the key's removal ends held for a device that never signs it, not with the
/// log's rule. The fold's own tests hold the rule; a walk with a former Owner's owner key waits for a kit that
/// gives a person one.
#[test]
fn an_admins_put_out_and_key_removal_of_an_owner_are_refused_and_nothing_lands_on_either_machine() {
    let mut first = Vault::open(Build::default());
    let owner = first.let_in("Bea", None);
    // The Owner's role is handed over by its own verb, which asks as a hand-over of ownership.
    let made = first.owner_answer(Name::new("grant.make_owner"), &Holder::person(owner.person), vault_place());
    first.done_or_confirmed(made, &Name::new("grant.make_owner"));
    let admin = first.let_in("Adam", None);
    first.give(Holder::person(admin.person), Some(roles::ADMIN), &[], Reach::Vault);
    // The Owner's own row: a change of keys by a person who holds the power goes with no ask, so the Admin's own
    // device signs his act in the call itself and the rule of the log answers it.
    first.never_ask_for_reversible_work();
    let mut second = first.pair_a_second_machine();
    first.exchange_with(&mut second);
    let (before_first, before_second) = (log_of(&mut first), log_of(&mut second));
    assert_eq!(before_first.len(), before_second.len(), "both machines hold the same log");

    let put_out = first.call_signed(&admin.key, people_verbs::PUT_OUT, &people_verbs::PutOutArgs { person: owner.person, how: PutOutHow::Remove }, vault_place());
    // The put-out is signed by his device in the call and answered by the rule of the log, at the commit's door.
    assert!(matches!(&put_out, CallAnswer::Refused { refusal, .. } if refusal.word == core_people::words::NOT_AN_OWNER_KEY), "the put-out of an Owner by an Admin: {put_out:?}");
    let key = first.public_key_of(&owner.key);
    let remove_key = first.call_signed(&admin.key, people_verbs::REMOVE_KEY, &people_verbs::RemoveKeyArgs { person: owner.person, key }, vault_place());
    // A change of keys asks the Owner first. His yes does not make it land: since q58 (row held-write-yes-lands) an
    // act a person's own device must sign stays held with its yes for that person's next telling of the call, and
    // nothing of it is applied at the tick. (The log's own rule for a key's removal is proved in the fold's tests, in
    // every arrival order.)
    assert!(matches!(remove_key, CallAnswer::Held { .. }), "an Admin's change of another person's keys is held for the Owner: {remove_key:?}");
    let (receipts, refusals) = first.confirm_every_open_ask();
    assert!(receipts.iter().all(|receipt| receipt.verb != people_verbs::REMOVE_KEY || receipt.end != ReceiptEnd::Applied), "after the Owner's yes the removal is not applied: {receipts:?} {refusals:?}");

    first.ticks_and_refusals(4);
    first.exchange_with(&mut second);
    assert_eq!((log_of(&mut first), log_of(&mut second)), (before_first, before_second), "no act of either call is in either machine's log");
    // On each machine the Owner's own key still proves her call, and the roster it reads has her in.
    for (n, machine) in [&mut first, &mut second].into_iter().enumerate() {
        let (roster, _) = done(machine.call_as(&owner.key, people_verbs::READ, &(), vault_place()), &people_verbs::READ);
        let roster: Vec<(PersonId, PersonKind)> = decode(&roster);
        assert!(roster.iter().any(|(person, _)| *person == owner.person), "the Owner is in the roster of machine {n}");
    }
}
