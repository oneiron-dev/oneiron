//! The Gate's fold of an end already proved (card T2): `fold_proved_end` writes what the end
//! writes without judging its signer again.

use super::*;
use core_vault::Ancestry;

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
