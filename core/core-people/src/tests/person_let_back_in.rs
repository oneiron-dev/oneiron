//! Readmission restores standing only until the next removal.

use super::*;
use core_vault::Ancestry;

fn back(person: PersonId) -> ActDraft {
    ActDraft::of(KIND_PERSON_LET_BACK_IN, &LetBackIn { person })
}

struct DanaOut {
    v: Vault,
    oh: KeyHandle,
    dana: (PersonId, KeyHandle, PublicKey),
    ada: KeyHandle,
    out: SignedAct,
}

fn dana_put_out() -> DanaOut {
    let (mut v, oh, _) = start_a();
    let (dana, dh, dk) = v.member_with_device(&oh, &v.with_power());
    let (_, ah, _) = v.member_with_device(&oh, &v.with_power());
    let enrolled = v.part.key_standing_acts(&dk).0.unwrap();
    let mv = put_out(&v.store.snapshot(), &v.part, dana, PutOutHow::Remove, place(), true).unwrap();
    apply(&mut v.wh, mv.batch).unwrap();
    let out = v.w.sign_after(&oh, mv.act.unwrap(), vec![enrolled], 30);
    let h = v.with_power();
    fold_act(&mut v.part, &out, &h).unwrap();
    assert!(!v.part.is_in(&dana) && v.part.person_of_key(&dk).is_none(), "out, her key speaks for nobody");
    DanaOut { v, oh, dana: (dana, dh, dk), ada: ah, out }
}

#[test]
fn a_let_back_in_by_an_admins_or_a_deputys_key_or_a_former_owners_counts_for_nothing() {
    let DanaOut { mut v, oh, dana: (dana, _, _), ada, .. } = dana_put_out();
    let before = v.part.clone();
    // The power to remove and to add people, with a key that is no owner key.
    let admin = Handed { power: Power::Holds, ..v.handed() };
    assert_eq!(word(v.fold(&ada, back(dana), &admin)), words::NOT_AN_OWNER_KEY);
    // An owner key whose person Grant says is no Owner now (a key keeps its grade).
    let former = Handed { signer_is_owner: Some(false), ..v.handed() };
    assert_eq!(word(v.fold(&oh, back(dana), &former)), words::NOT_AN_OWNER_KEY);
    assert_eq!(v.part, before, "a refused let-back-in leaves the part as it was");
}

fn act_of(signer: &KeyHandle, v: &mut Vault, parents: Vec<core_vault::ActId>, at: u64) -> SignedAct {
    v.w.sign_after(signer, ActDraft { kind: KIND_SIGN_IN_SWITCH, payload: vec![] }, parents, at)
}

/// Both historical queries must see the interval between the lift and the second removal.
#[test]
fn a_second_put_out_after_a_let_back_in_ends_the_person_again() {
    let DanaOut { mut v, oh, dana: (dana, dh, dk), out, .. } = dana_put_out();
    let readmitted = v.w.sign_after(&oh, back(dana), vec![out.id()], 40);
    let h = v.handed();
    fold_act(&mut v.part, &readmitted, &h).unwrap();
    let between = act_of(&dh, &mut v, vec![readmitted.id()], 45);
    let out_again = v.w.sign_after(&oh, remove(dana), vec![between.id()], 50);
    let power = v.with_power();
    fold_act(&mut v.part, &out_again, &power).unwrap();
    let after = act_of(&dh, &mut v, vec![out_again.id()], 60);
    let ancestry = Ancestry::of([&out, &readmitted, &between, &out_again, &after]);
    let stood = |a: &SignedAct| v.part.stood_for(&dk, &a.id(), &a.body.parents, &ancestry);
    assert_eq!([stood(&between), stood(&after)], [true, false], "the second put-out ends her key again");
    assert!(!v.part.stood_at(&dk, &after.body.parents, &ancestry));
    let held = |a: &SignedAct| v.part.held_a_key(&dana, |id| a.body.parents.contains(id) || a.body.parents.iter().any(|p| ancestry.is_ancestor(id, p)));
    assert_eq!([held(&between), held(&after)], [true, false], "held_a_key reads the lifts");
    let erased = |a: &SignedAct| v.part.erased_before(&dana, &a.body.parents, &ancestry);
    assert_eq!([erased(&between), erased(&after)], [false, true], "erased_before reads the lifts");
}
