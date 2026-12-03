//! Needs BOOK-N2 and EXP-N1 through the real Gate: an act is shown the rows its own inner act just committed.

use super::*;

/// `grove.plant_then_state` plants a tree by an inner act of `grove.plant` and, in the same act, reads the tree and
/// states a fact about it: the act's view gives the tree the inner act just wrote, Memory takes it as the fact's
/// subject, and both stand after the act.
#[test]
fn an_act_is_shown_the_rows_its_own_inner_act_just_committed() {
    let mut vault = vault();
    let (tree, seen, fact): (Id, bool, Id) = vault.owner(PLANT_THEN_STATE, &"oak".to_string(), home());
    assert!(seen, "the act's view gives the tree its inner act planted");
    assert!(stands(&mut vault, &tree_key(tree)) && stands(&mut vault, &claim_key(EntityId(tree), ClaimId(fact))), "the tree and the fact about it stand");
}
