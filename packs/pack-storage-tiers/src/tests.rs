//! The declaration, pinned.

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.3.0 efd145c9ab85e1b2a5d59099390dd996cfa0b30263d02a0dc77b3e455bf885cf",
    );
}

#[test]
fn a_rule_applies_over_every_pair_of_the_shipped_tiers() {
    use crate::forms::Rule::{At, AtLeast, Never};
    use crate::pins::apply;
    use crate::tiers::{COLD, COOL, HOT, Tiers, WARM};

    let tiers = Tiers::shipped();
    let order = [HOT, WARM, COOL, COLD];
    let beside = [WARM, HOT, WARM, COOL];
    for (i, base) in order.into_iter().enumerate() {
        for (j, tier) in order.into_iter().enumerate() {
            let rules = [At(tier.into()), AtLeast(tier.into()), Never(tier.into())];
            let expected = [tier, order[i.min(j)], if i == j { beside[i] } else { base }];
            assert_eq!(
                rules.map(|rule| apply(&rule, base, &tiers)),
                expected,
                "{base}, {tier}"
            );
        }
    }
    for (rule, base, expected) in [
        (At("elsewhere".into()), HOT, WARM),
        (AtLeast("elsewhere".into()), COLD, WARM),
        (AtLeast(COLD.into()), "elsewhere", WARM),
        (Never("elsewhere".into()), HOT, HOT),
        (Never(WARM.into()), "elsewhere", HOT),
    ] {
        assert_eq!(apply(&rule, base, &tiers), expected);
    }
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
