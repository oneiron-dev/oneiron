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

/// A pin's rule over every pair of base and named tier of the shipped tiers: `At` names its tier, `AtLeast` the
/// readier of the two, and `Never` the base unless it is the named tier, which steps to the tier beside it
/// (the readier one, or the next where there is none readier). A tier the Setting does not hold stands for warm.
#[test]
fn a_rule_applies_over_every_pair_of_the_shipped_tiers() {
    use crate::forms::Rule;
    use crate::pins::apply;
    use crate::tiers::{COLD, COOL, HOT, Tiers, WARM};

    let tiers = Tiers::shipped();
    let order = [HOT, WARM, COOL, COLD];
    let rank = |name: &str| {
        order
            .iter()
            .position(|tier| *tier == name)
            .expect("a shipped tier")
    };
    for base in order {
        for tier in order {
            assert_eq!(
                apply(&Rule::At(tier.into()), base, &tiers),
                tier,
                "at {tier} on {base}"
            );
            assert_eq!(
                apply(&Rule::AtLeast(tier.into()), base, &tiers),
                order[rank(tier).min(rank(base))],
                "at least {tier} on {base}"
            );
            let beside = rank(base);
            let never = if tier == base {
                order[if beside == 0 { 1 } else { beside - 1 }]
            } else {
                base
            };
            assert_eq!(
                apply(&Rule::Never(tier.into()), base, &tiers),
                never,
                "never {tier} on {base}"
            );
        }
    }
    assert_eq!(apply(&Rule::At("elsewhere".into()), HOT, &tiers), WARM);
    assert_eq!(apply(&Rule::AtLeast("elsewhere".into()), COLD, &tiers), WARM);
    assert_eq!(apply(&Rule::AtLeast(COLD.into()), "elsewhere", &tiers), WARM);
    assert_eq!(apply(&Rule::Never("elsewhere".into()), HOT, &tiers), HOT);
    assert_eq!(apply(&Rule::Never(WARM.into()), "elsewhere", &tiers), HOT);
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
