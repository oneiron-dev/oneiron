//! Card T13: "the machine that made the vault is the home until the home moves". The one answer is
//! [`MachinePart::effective_home`]; a machine that is put out stops being the home at once.

use crate::acts::*;
use crate::pairing::LinkAnswer;
use crate::tests::{PLAIN, World};
use crate::*;
use core_grant::Reach;
use core_people::ActDraft;

/// The door of the home: the machine that made the vault is the home with no pick; the Owner's pick
/// moves it; the removal of the picked home puts the home back on the machine that made the vault
/// in the same fold, and the removal of that one leaves no home, never a machine that is out.
#[test]
fn the_machine_that_made_the_vault_is_the_home_until_the_home_moves_and_a_machine_put_out_is_no_home_at_once() {
    let mut w = World::start_a();
    let first = w.home;
    let yours = Some(LinkAnswer { owner: w.owner, class: MachineClass::Yours });
    let (laptop, _, signed) = w.pair(1, Reach::Vault, yours, None);
    w.fold_grant(&signed[1]).unwrap();
    assert_eq!((w.part.home(), w.part.effective_home()), (None, Some(first)), "no pick: the machine that made the vault");
    let owner_key = w.owner_key.clone();
    let moved = w.sign_next(&owner_key, ActDraft::of(KIND_HOME_PICKED, &HomePick { machine: laptop }));
    w.fold(&moved, PLAIN).unwrap();
    assert_eq!(w.part.effective_home(), Some(laptop), "the home moves with the pick");

    let out = w.sign_next(&owner_key, ActDraft::of(KIND_REMOVED, &Removal { machine: laptop, reason: RemovalReason::ByOwner }));
    w.fold_with_full_copy(&out, first).unwrap();
    assert_eq!(w.part.effective_home(), Some(first), "the picked home is put out: at once the machine that made the vault");

    let last = w.sign_next(&owner_key, ActDraft::of(KIND_REMOVED, &Removal { machine: first, reason: RemovalReason::ByOwner }));
    let ancestry = w.ancestry_with(&last);
    let switched_on = Handed { last_copy_allowed: true, ..Handed::new(w.rooting, &w.people, &w.grants, &ancestry) };
    fold_act(&mut w.part, &last, &switched_on).unwrap();
    assert_eq!(w.part.effective_home(), None, "the machine that made the vault is put out: no home");
}
