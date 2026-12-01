//! Card T23, fourth reading: the fold that reads the signer alone, and an act made for another person.

use super::*;

/// A person's key signs a give FOR another person. In the fold that is handed no answer of People's
/// the act is nobody's (People says the same: a key proves its own person and no other), and the
/// same give naming its own signer folds.
#[test]
fn t23_a_keys_act_made_for_another_person_is_nobodys_in_the_fold_that_reads_the_signer() {
    let mut v = Vault::new(&["alice", "bob"]);
    let (alice, bob, to) = (v.person("alice"), v.person("bob"), v.holder("bob"));
    let give = v.give_act("alice", to, None, &[Name::new("machine.hold")], Reach::Vault, GrantKind::Ordinary);
    let before = v.part.clone();
    let mut named = |actor: PersonId| {
        let body = ActBody { actor: Some(actor.0), ..give.body.clone() };
        let act = SignedAct::sign(body, &v.ks, &v.keys["alice"].1).expect("a test key signs");
        (v.fold(&act).map_err(|r| r.word), v.part.clone())
    };
    let (for_bob, after) = named(bob);
    assert_eq!((for_bob, after == before), (Err(words::SIGNER_UNKNOWN), true));
    assert_eq!(named(alice).0, Ok(()));
}
