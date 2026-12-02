//! The words of the guard that refuses to leave the vault with no Owner, or with no Owner who has a
//! way back in (the owner's ruling on the lock-out guard): each of its refusals says plainly what the
//! vault would lose and points to deleting the vault; an owner key with no recovery root points to
//! setting a recovery root.

use super::*;

fn points_to_deleting_the_vault(r: Refusal, loses: &str) {
    assert!(r.why.contains(loses), "the refusal names what the vault would lose: {}", r.why);
    assert!(r.why.contains("delete the vault"), "the refusal points to deleting the vault: {}", r.why);
}

#[test]
fn the_last_owner_guards_refusals_point_to_deleting_the_vault_and_a_missing_root_to_setting_one() {
    let (mut v, oh, rh) = start_a();
    // Grant's answer handed in: the person is the last Owner. The strongest values otherwise.
    let mv = put_out(&v.store.snapshot(), &v.part, v.first, PutOutHow::Leave, place(), true).unwrap();
    let h = Handed { person_is_last_owner: true, power: Power::Holds, signer_is_owner: Some(true), ..v.as_owner() };
    points_to_deleting_the_vault(v.fold(&oh, mv.act.unwrap(), &h).unwrap_err(), "last Owner");
    assert!(v.part.is_in(&v.first));
    // The commit's check: no Owner in, and no Owner with a way back in.
    points_to_deleting_the_vault(check_commit(&v.part, &v.rooting, &[]).unwrap_err(), "no Owner");
    let h = v.as_owner();
    let rk = v.w.ks.public(&rh).unwrap();
    let ok = v.w.ks.public(&oh).unwrap();
    v.fold(&oh, remove_key(&v.part, v.first, rk).unwrap(), &h).unwrap();
    let no_root = check_commit(&v.part, &v.rooting, &[v.first]).unwrap_err();
    assert!(no_root.why.contains("set a recovery root") && !no_root.why.contains("delete the vault"), "{}", no_root.why);
    v.fold(&oh, remove_key(&v.part, v.first, ok).unwrap(), &h).unwrap();
    points_to_deleting_the_vault(check_commit(&v.part, &v.rooting, &[v.first]).unwrap_err(), "way back in");
}
