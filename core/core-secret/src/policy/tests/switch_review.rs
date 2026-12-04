//! The lines of the switch review (a second reader's reading of the switch's design against the landed code) that the
//! policy's own check answers. Each test walks the review's sequence.

use super::*;

/// The first HIGH: nobody raises a line they cannot themselves meet. An act whose own signature meets format 1 (a key
/// with no pins, which the Gate signs classically) and that asks format 2 of the next act is refused (under a Grant
/// condition 8 refuses any change of the line already); before the mend the Owner's counted, and every later act of
/// his was refused below the line for good. A dual record that meets the line may ask it; an act at line 2 may keep
/// it or lower it.
#[test]
fn an_act_that_asks_a_line_its_own_signature_does_not_meet_is_refused() {
    use core_decls::setting::ChangeSigner::Owner;
    let asks = Policy { signed_as: 2, ..next(&Policy::default_of_the_build()) };
    assert_eq!(check_at_line(&[], Some(&asks.to_value()), Owner.signed_in(1)).unwrap_err().word, words::POLICY_LINE_ABOVE_ITS_OWN);
    assert_eq!(check_at_line(&[], Some(&asks.to_value()), Owner.signed_in(2)), Ok(()));
    let keeps = Policy { signed_as: 2, ..next(&asks) };
    let lowers = Policy { signed_as: 1, ..next(&asks) };
    assert_eq!(check_at_line(&[asks.to_value()], Some(&keeps.to_value()), Owner.signed_in(2)), Ok(()));
    assert_eq!(check_at_line(&[asks.to_value()], Some(&lowers.to_value()), Owner.signed_in(2)), Ok(()));
}
