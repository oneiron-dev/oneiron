//! A person who left or was put out is let back in by an Owner (the owner's ruling on removal; the
//! design's ARCH-0043: what a leaver wrote stays in the vault as theirs). The same identity comes
//! back: their record, and the keys bound to them, which speak for them again. Each test proves one
//! door of the fold: an Owner's own key lets them in; a key of an Admin or a Deputy (the power to
//! remove, no owner key), and a former Owner's key, are refused; a person never in the vault is
//! refused; a second let-back-in changes nothing; a removed key stays removed (PE-9).

use super::*;
use core_vault::Ancestry;

fn remove(person: PersonId) -> ActDraft {
    ActDraft::of(KIND_PERSON_PUT_OUT, &PutOut { person, how: PutOutHow::Remove })
}

fn back(person: PersonId) -> ActDraft {
    ActDraft::of(KIND_PERSON_LET_BACK_IN, &LetBackIn { person })
}

/// Start A, a member `dana` with a device key, and `ada`, who holds the power to remove (an Admin
/// or a Deputy of the default roles) and a device key that is no owner key. Dana is put out.
struct DanaOut {
    v: Vault,
    oh: KeyHandle,
    dana: (PersonId, KeyHandle, PublicKey),
    ada: KeyHandle,
    /// Dana's key's enrolment and the act that put her out.
    enrolled: core_vault::ActId,
    out: SignedAct,
}

fn dana_put_out() -> DanaOut {
    let (mut v, oh, _) = start_a();
    let dana = v.invite_and_accept(&oh, v.first, PersonKind::Human);
    let (dh, dk) = v.enrol(&oh, dana, KeyClass::Device, &v.with_power()).unwrap();
    let ada = v.invite_and_accept(&oh, v.first, PersonKind::Human);
    let (ah, _) = v.enrol(&oh, ada, KeyClass::Device, &v.with_power()).unwrap();
    let enrolled = v.part.key_standing_acts(&dk).0.unwrap();
    let mv = put_out(&v.store.snapshot(), &v.part, dana, PutOutHow::Remove, place(), true).unwrap();
    apply(&mut v.wh, mv.batch).unwrap();
    let out = v.w.sign_after(&oh, mv.act.unwrap(), vec![enrolled], 30);
    let h = v.with_power();
    fold_act(&mut v.part, &out, &h).unwrap();
    assert!(!v.part.is_in(&dana) && v.part.person_of_key(&dk).is_none(), "out, her key speaks for nobody");
    DanaOut { v, oh, dana: (dana, dh, dk), ada: ah, enrolled, out }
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

/// Out, back in, out again: every put-out is kept with its lift. The second put-out ends her key
/// again for an act that had seen it; an act between the let-back-in and the second put-out stands.
/// `held_a_key` and `erased_before` read the same lifts: a person let back in holds her key and is
/// not erased for an act that had seen the let-back-in, and is again for one that had seen the
/// second put-out.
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
