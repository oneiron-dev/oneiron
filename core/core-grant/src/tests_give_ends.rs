//! The ends a give carries (the second reading of c-grant-2, MED 7 and MED 8): an end left to the vault never folds as
//! "no end", and a Grant given under a Grant that ends ends no later than it.

use super::*;
use core_decls::grant::EndChoice;

/// MED 8: Bob holds `give` and `read` on a Grant that ends at 1,000. A Grant he gives with no end, or with an end
/// after his own, is refused; one that ends with his or before stands.
#[test]
fn a_grant_given_under_a_grant_that_ends_ends_no_later_than_it() {
    let mut v = Vault::new(&["alice", "bob", "carl"]);
    let (bob, carl) = (v.holder("bob"), v.holder("carl"));
    let ending = GrantKind::OrdinaryEnding { end: EndChoice::At(Moment(1_000)) };
    let to_bob = v.give_act("alice", bob, None, &[powers::GIVE, powers::READ], Reach::Vault, ending);
    v.fold(&to_bob).expect("the Owner gives an ending Grant");
    for kind in [GrantKind::Ordinary, GrantKind::OrdinaryEnding { end: EndChoice::Never }, GrantKind::OrdinaryEnding { end: EndChoice::At(Moment(1_001)) }] {
        let past = v.give_act("bob", carl, None, &[powers::READ], Reach::Vault, kind);
        assert_eq!(v.fold(&past).map_err(|r| r.word), Err(words::END_NOT_ALLOWED), "{kind:?} outlives the giver's Grant");
    }
    let within = v.give_act("bob", carl, None, &[powers::READ], Reach::Vault, GrantKind::OrdinaryEnding { end: EndChoice::At(Moment(1_000)) });
    v.fold(&within).expect("a Grant that ends with the giver's stands");
}

/// MED 7: a give whose end is still left to the vault (`EndChoice::Default`) is refused by the fold: the Gate writes
/// the end at the give, so every machine folds the same one.
#[test]
fn a_give_whose_end_is_left_to_the_vault_does_not_fold() {
    let mut v = Vault::new(&["alice", "bob"]);
    let bob = v.holder("bob");
    for kind in [GrantKind::OrdinaryEnding { end: EndChoice::Default }, GrantKind::DelegateEnding { end: EndChoice::Default }] {
        let give = v.give_act("alice", bob, None, &[powers::READ], Reach::Vault, kind);
        assert_eq!(v.fold(&give).map_err(|r| r.word), Err(words::END_NOT_ALLOWED), "{kind:?}");
    }
}
