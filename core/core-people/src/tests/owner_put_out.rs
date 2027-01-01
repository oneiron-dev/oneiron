use super::*;
use core_vault::Ancestry;

struct TwoOwners {
    v: Vault,
    /// The first Owner's key and recovery root.
    oh: KeyHandle,
    rh: KeyHandle,
    bob: (PersonId, KeyHandle),
    dana: (PersonId, KeyHandle),
}

fn two_owners_and_a_member() -> TwoOwners {
    let (mut v, oh, rh) = start_a();
    let (bob, bh, bk) = v.member_with_device(&oh, &Handed { power: Power::Holds, ..v.as_owner() });
    assert!(v.part.key_record(&bk).unwrap().owner_grade);
    let (dana, dh, dk) = v.member_with_device(&oh, &v.with_power());
    assert!(!v.part.key_record(&dk).unwrap().owner_grade);
    TwoOwners { v, oh, rh, bob: (bob, bh), dana: (dana, dh) }
}

/// Grant may change its answer between the proof and the landing. T2 still reads the key's
/// grade if another end has already retired the key.
#[test]
fn a_proved_removal_lands_on_an_owner_only_when_an_owner_signed_it_with_an_owner_key() {
    let TwoOwners { mut v, oh, bob: (bob, bh), dana: (dana, dh), .. } = two_owners_and_a_member();
    let (_, eh, _) = v.member_with_device(&oh, &v.with_power());
    // Proved on its own branch, where dana is a member: erin's key holds the power to remove.
    let by_no_owner_key = v.w.sign(&eh, remove(dana), 5);
    fold_act(&mut v.part.clone(), &by_no_owner_key, &v.with_power()).expect("proved where dana is a member");
    let by_bob = v.w.sign(&bh, remove(dana), 5);
    let ancestry = Ancestry::of([&by_no_owner_key, &by_bob]);
    // It lands where dana is an Owner (Grant's answer of the landing, handed in).
    let lands_on_an_owner = Handed { person_is_owner: true, ..v.handed() };
    let before = v.part.clone();
    assert_eq!(word(fold_proved_end(&mut v.part, &by_no_owner_key, &lands_on_an_owner, &ancestry)), words::NOT_AN_OWNER_KEY);
    let former = Handed { signer_is_owner: Some(false), ..lands_on_an_owner };
    assert_eq!(word(fold_proved_end(&mut v.part, &by_bob, &former, &ancestry)), words::NOT_AN_OWNER_KEY);
    assert!(v.part == before && v.part.is_in(&dana), "a refused landing leaves the part as it was");
    // The strictest values ask nothing: the end lands as it was proved.
    fold_proved_end(&mut v.part.clone(), &by_no_owner_key, &v.handed(), &ancestry).unwrap();
    // Her own leave is no removal: it lands.
    let leave = v.w.sign(&dh, ActDraft::of(KIND_PERSON_PUT_OUT, &PutOut { person: dana, how: PutOutHow::Leave }), 5);
    fold_proved_end(&mut v.part.clone(), &leave, &lands_on_an_owner, &ancestry).unwrap();
    // An Owner's removal of the Owner bob, beside bob's removal of the key that signed it.
    let ok = v.w.ks.public(&oh).unwrap();
    let out = v.w.sign(&oh, remove(bob), 5);
    let key_gone = v.w.sign(&bh, remove_key(&v.part, v.first, ok).unwrap(), 5);
    let ancestry = Ancestry::of([&out, &key_gone]);
    let by_an_owner = Handed { signer_is_owner: Some(true), ..lands_on_an_owner };
    let landed = [[&out, &key_gone], [&key_gone, &out]].map(|order| {
        let mut part = v.part.clone();
        for end in order {
            fold_proved_end(&mut part, end, &by_an_owner, &ancestry).unwrap();
        }
        part
    });
    assert_eq!(landed[0], landed[1]);
    assert!(!landed[0].is_in(&bob) && landed[0].person_of_key(&ok).is_none());
}

/// A demoted Admin keeps both the grade of the old key and the power to remove members.
#[test]
fn a_former_owner_puts_no_owner_out_and_removes_no_key_of_an_owner_with_the_old_owner_key() {
    let TwoOwners { mut v, oh, rh, bob: (bob, bh), dana: (dana, _) } = two_owners_and_a_member();
    let former = Handed { signer_is_owner: Some(false), power: Power::Holds, ..v.as_owner() };
    let owner = Handed { signer_is_owner: Some(true), ..former };
    let ok = v.w.ks.public(&oh).unwrap();
    for draft in [remove(v.first), remove_key(&v.part, v.first, ok).unwrap()] {
        let act = v.w.sign(&bh, draft, 5);
        let mut part = v.part.clone();
        assert_eq!(word(fold_act(&mut part, &act, &former)), words::NOT_AN_OWNER_KEY);
        assert_eq!(part, v.part);
        fold_act(&mut part, &act, &owner).unwrap();
        if act.body.kind == KIND_PERSON_PUT_OUT {
            assert!(!part.is_in(&v.first));
        } else {
            assert!(part.person_of_key(&ok).is_none());
        }
    }
    let by_kit = v.w.sign_kit_on(&rh, remove(bob), vec![], 0);
    assert_eq!(word(fold_act(&mut v.part, &by_kit, &former)), words::NOT_AN_OWNER_KEY);
    v.fold(&bh, remove(dana), &Handed { person_is_owner: false, ..former }).unwrap();
    assert!(!v.part.is_in(&dana));
}
