//! A pin on a concurrent branch cannot change an act's verdict.

use super::*;
use core_secret::{DualSuite, SignatureUse, SignatureVerdict};

#[test]
fn an_acts_verdict_takes_its_signers_pins_from_its_own_ancestors_alone() {
    let (ks, k, chain) = pinned_legacy();
    let kp = ks.public(&k).unwrap();
    let issue = |parent| {
        let mut body = chain.next_body(Name::new("setting.value_set"), &"a value", Moment(3));
        body.parents = vec![parent];
        SignedAct::sign_for_use(body, &ks, &k, SignatureUse::PolicyAct).unwrap()
    };
    let after = issue(chain.acts()[1].id());
    let beside = issue(chain.first().id());
    let (part, verdicts) = fold(chain.acts(), None);
    assert!(verdicts.iter().all(|(_, r)| r.is_ok()), "{verdicts:?}");
    let ancestry = Ancestry::of(chain.acts().iter().chain([&after, &beside]));
    assert_eq!(part.verdict_of(&beside), SignatureVerdict::Dual(DualSuite::Ed25519SlhDsa), "by the pins folded so far");
    assert_eq!(part.verdict_among(&after, &ancestry), SignatureVerdict::Dual(DualSuite::Ed25519SlhDsa), "the pin is its ancestor");
    assert_eq!(part.verdict_among(&beside, &ancestry), beside.verify_verdict(&core_secret::SignerKeys::classical_only(kp)), "not its pin: the classical key alone");
    assert_ne!(part.verdict_among(&beside, &ancestry), SignatureVerdict::Dual(DualSuite::Ed25519SlhDsa));
}
