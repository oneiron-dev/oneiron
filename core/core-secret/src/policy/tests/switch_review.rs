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

/// The fork-end MED: in the Owner's act that ends a fork, whatever ANY head counted as nothing counts as lifted, and
/// the lift is judged against every head. The review's sequence: revision 3 counts FrodoKEM as nothing; a second act
/// on revision 2 (another Owner, a restored copy) counts HQC-5 as nothing; the Owner's revision 4 extends that second
/// head. Before the mend it was judged against the head it extends alone and counted, and FrodoKEM counted again
/// with no act made for the lift. Now it is refused; the act that keeps what both heads counted as nothing counts.
#[test]
fn the_act_that_ends_a_fork_keeps_what_any_head_counted_as_nothing_unless_it_is_made_for_the_lift() {
    use core_decls::setting::ChangeSigner::Owner;
    let revision_2 = next(&Policy::default_of_the_build());
    let frodo = Policy { counted_as_nothing: vec![AlgorithmId::FRODO_KEM_1344_AES], ..next(&revision_2) };
    let hqc = Policy { counted_as_nothing: vec![AlgorithmId::HQC_5], ..next(&revision_2) };
    for head in [&frodo, &hqc] {
        assert_eq!(check(&[revision_2.to_value()], Some(&head.to_value()), Owner), Ok(()), "each head counts by itself");
    }
    let heads = [frodo.to_value(), hqc.to_value()];
    let extends_hqc = next(&hqc);
    assert_eq!(check(&heads, Some(&extends_hqc.to_value()), Owner).unwrap_err().word, words::POLICY_LIFT_NOT_THE_OWNERS_ALONE);
    let mut both = vec![AlgorithmId::FRODO_KEM_1344_AES, AlgorithmId::HQC_5];
    both.sort();
    let keeps_both = Policy { counted_as_nothing: both, ..next(&hqc) };
    assert_eq!(check(&heads, Some(&keeps_both.to_value()), Owner), Ok(()), "the fork ends keeping both");
}
