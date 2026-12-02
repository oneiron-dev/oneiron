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
fn an_owner_lets_a_person_who_was_put_out_back_in_as_the_same_identity() {
    let DanaOut { mut v, oh, dana: (dana, dh, dk), enrolled, out, .. } = dana_put_out();
    let row_before = read_person(&v.store.snapshot(), &dana).unwrap();
    assert_eq!(row_before.standing, Standing::Out);
    // The row of this machine: the same record, its standing in again.
    let moved = let_back_in(&v.store.snapshot(), &v.part, dana, place(), true).unwrap();
    apply(&mut v.wh, moved.batch).unwrap();
    let row = read_person(&v.store.snapshot(), &dana).unwrap();
    assert_eq!((row.person, row.kind, row.standing, &row.label), (dana, row_before.kind, Standing::In, &row_before.label));
    // The act, signed by an Owner's owner key.
    let readmitted = v.w.sign_after(&oh, moved.act.unwrap(), vec![out.id()], 40);
    let h = v.handed();
    fold_act(&mut v.part, &readmitted, &h).unwrap();
    assert!(v.part.is_in(&dana));
    assert_eq!(v.part.person_of_key(&dk), Some(dana), "the same identity's key speaks for her again");
    // An act of her key that had seen the let-back-in stands; one that had seen only the put-out does not.
    let after = v.w.sign_after(&dh, ActDraft { kind: KIND_SIGN_IN_SWITCH, payload: vec![] }, vec![readmitted.id()], 50);
    let while_out = v.w.sign_after(&dh, ActDraft { kind: KIND_SIGN_IN_SWITCH, payload: vec![] }, vec![out.id()], 35);
    let ancestry = Ancestry::of([&out, &readmitted, &after, &while_out]);
    assert!(v.part.stood_for(&dk, &after.id(), &after.body.parents, &ancestry));
    assert!(!v.part.stood_for(&dk, &while_out.id(), &while_out.body.parents, &ancestry));
    assert_eq!(v.part.key_standing_acts(&dk).0, Some(enrolled), "the key's standing keeps its first start");
    // A person who left on their own proof comes back the same way.
    let leave = ActDraft::of(KIND_PERSON_PUT_OUT, &PutOut { person: dana, how: PutOutHow::Leave });
    v.fold(&dh, leave, &v.handed()).unwrap();
    v.fold(&oh, back(dana), &v.handed()).unwrap();
    assert!(v.part.is_in(&dana));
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

#[test]
fn a_let_back_in_of_a_person_never_in_the_vault_or_one_who_is_in_changes_nothing() {
    let DanaOut { mut v, oh, dana: (dana, _, _), .. } = dana_put_out();
    let stranger = PersonId::of(&[b"never here"]);
    assert_eq!(word(v.fold(&oh, back(stranger), &v.handed())), words::PERSON_UNKNOWN);
    assert_eq!(word(let_back_in(&v.store.snapshot(), &v.part, stranger, place(), true)), words::PERSON_UNKNOWN);
    v.fold(&oh, back(dana), &v.handed()).unwrap();
    let once = v.part.clone();
    assert_eq!(word(v.fold(&oh, back(dana), &v.handed())), words::ALREADY_ON_ROSTER);
    assert_eq!(word(let_back_in(&v.store.snapshot(), &v.part, dana, place(), true)), words::ALREADY_ON_ROSTER);
    assert_eq!(v.part, once, "a second let-back-in changes nothing");
}

#[test]
fn a_key_removed_before_the_put_out_does_not_come_back_with_the_person() {
    let (mut v, oh, _) = start_a();
    let dana = v.invite_and_accept(&oh, v.first, PersonKind::Human);
    let (_, dk) = v.enrol(&oh, dana, KeyClass::Device, &v.with_power()).unwrap();
    v.fold(&oh, remove_key(&v.part, dana, dk).unwrap(), &v.with_power()).unwrap();
    v.fold(&oh, remove(dana), &v.with_power()).unwrap();
    v.fold(&oh, back(dana), &v.handed()).unwrap();
    assert!(v.part.is_in(&dana));
    assert_eq!(v.part.person_of_key(&dk), None, "PE-9: a removed key never comes back");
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

/// A key removed after a let-back-in ends at its removal and no earlier: an act it signed between
/// the let-back-in and the removal stands, one after the removal does not.
#[test]
fn a_key_removed_after_a_let_back_in_stood_for_the_acts_before_its_removal() {
    let DanaOut { mut v, oh, dana: (dana, dh, dk), out, .. } = dana_put_out();
    let readmitted = v.w.sign_after(&oh, back(dana), vec![out.id()], 40);
    let h = v.handed();
    fold_act(&mut v.part, &readmitted, &h).unwrap();
    let before = act_of(&dh, &mut v, vec![readmitted.id()], 45);
    let removal = v.w.sign_after(&oh, remove_key(&v.part, dana, dk).unwrap(), vec![before.id()], 50);
    let power = v.with_power();
    fold_act(&mut v.part, &removal, &power).unwrap();
    let after = act_of(&dh, &mut v, vec![removal.id()], 60);
    let ancestry = Ancestry::of([&out, &readmitted, &before, &removal, &after]);
    let stood = |a: &SignedAct| v.part.stood_for(&dk, &a.id(), &a.body.parents, &ancestry);
    assert_eq!([stood(&before), stood(&after)], [true, false]);
}

/// A hosted member who signs in by account and holds no key is proved by her account again after
/// she is let back in: the let-back-in gives back the binding the put-out dropped, for the acts
/// that had seen the let-back-in. An act of the machine for her that had seen only the put-out
/// proves nobody.
#[test]
fn a_hosted_member_let_back_in_is_proved_by_her_account_again() {
    let (mut v, hh, id) = super::sign_in::hosted_with_account_invitation();
    let here = v.signed_in_here();
    let (member, accept) = v.accept_with_account(&hh, id, &here).unwrap();
    let out = v.w.sign_after(&hh, remove(member), vec![accept.id()], 30);
    let power = v.with_power();
    fold_act(&mut v.part, &out, &power).unwrap();
    let readmitted = v.w.sign_after(&hh, back(member), vec![out.id()], 40);
    let h = v.handed();
    fold_act(&mut v.part, &readmitted, &h).unwrap();
    let after = v.act_for(&hh, member, vec![readmitted.id()]);
    let while_out = v.act_for(&hh, member, vec![out.id()]);
    let ancestry = Ancestry::of([&accept, &out, &readmitted, &after, &while_out]);
    let no_ends = BTreeMap::new();
    let proves = |act: &SignedAct| {
        let seen = SignerSeen::of(&v.part, act, &ancestry).signing_people_in(Some(machine("here")), &no_ends);
        whom_signer_proves(&v.part, &v.rooting, &seen).map(|p| p.person)
    };
    assert_eq!([proves(&after), proves(&while_out)], [Some(member), None]);
}
