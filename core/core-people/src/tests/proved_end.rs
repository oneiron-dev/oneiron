//! The Gate's fold of an end already proved (card T2): `fold_proved_end` writes what the end
//! writes without judging its signer again.

use super::*;
use core_vault::Ancestry;

/// Two keys of one person remove each other at the same moment: the ordinary fold refuses the
/// second (its signer is gone); as proved ends both count, and both orders give the same part,
/// each key ended by the act that removed it.
#[test]
fn t2_two_proved_ends_of_one_moment_both_count_in_either_order() {
    let (mut v, oh, _) = start_a();
    let h = v.as_owner();
    let (ah, ak) = v.enrol(&oh, v.first, KeyClass::Device, &h).unwrap();
    let (bh, bk) = v.enrol(&oh, v.first, KeyClass::Device, &h).unwrap();
    let a_ends_b = v.w.sign(&ah, remove_key(&v.part, v.first, bk).unwrap(), 5);
    let b_ends_a = v.w.sign(&bh, remove_key(&v.part, v.first, ak).unwrap(), 5);
    let ancestry = Ancestry::of([&a_ends_b, &b_ends_a]);
    let base = v.part.clone();
    let mut ordinary = base.clone();
    fold_act(&mut ordinary, &a_ends_b, &h).unwrap();
    assert!(fold_act(&mut ordinary, &b_ends_a, &h).is_err(), "the ordinary fold judges the signer, whom the first end removed");
    let proved = |order: [&SignedAct; 2]| {
        let mut p = base.clone();
        for act in order {
            fold_proved_end(&mut p, act, &h, &ancestry).unwrap();
        }
        p
    };
    let (ab, ba) = (proved([&a_ends_b, &b_ends_a]), proved([&b_ends_a, &a_ends_b]));
    assert_eq!(ab, ba);
    assert_eq!((ab.person_of_key(&ak), ab.person_of_key(&bk)), (None, None));
    assert_eq!(ab.key_standing_acts(&bk).1, Some(a_ends_b.id()));
    assert_eq!(ab.key_standing_acts(&ak).1, Some(b_ends_a.id()));
    assert_eq!(word(fold_proved_end(&mut base.clone(), &v.w.sign(&oh, switch_back_to_sign_in(&base), 5), &h, &ancestry)), words::BAD_PAYLOAD, "only an end");
}

/// A proved end that removes a recovery root removes its anchor with it, as the ordinary fold does.
#[test]
fn a_proved_end_of_the_recovery_root_takes_its_anchor_with_it() {
    let (mut v, oh, rh) = start_a();
    let h = v.as_owner();
    let rk = v.w.ks.public(&rh).unwrap();
    let end = v.w.sign(&oh, remove_key(&v.part, v.first, rk).unwrap(), 5);
    fold_proved_end(&mut v.part, &end, &h, &Ancestry::of([&end])).unwrap();
    assert_eq!(v.part.recovery_root_of(&v.first), None);
    assert_eq!(v.part.key_standing_acts(&rk).1, Some(end.id()));
}
