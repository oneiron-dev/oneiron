// PORTED FROM crates/oneiron/src/disclosure/mod.rs @ fc850abbb26
//! The disclosure clamp over the readers who are present (design chapter 6, "The reader rule in
//! full"; SC16): who is with the caller decides what a turn may draw on.
//!
//! Worked out from who is present at each call and kept nowhere (SP-1). Three cases:
//! - the Owner alone: nothing is clamped beyond the caller's and the Owner's own scope;
//! - the Owner with others: a row of tier A that any of them may not read is absent; a row of
//!   tier B the Owner may read is given, with the notice that others are present;
//! - no Owner: a row that anyone present may not read is absent, whatever its tier.
//!
//! Someone more who is present narrows what is drawn on and never widens it. Whether the Owner is
//! present is the Gate's proved fact, as every value here is; an input never says it. Which tier a
//! row has is said by the notion that owns the row.

use crate::ScopeValue;
use crate::reader::met_into_one;

/// The tier of a row for disclosure before others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    /// Withheld before anyone who may not read it, the Owner present or not: rows about what other
    /// people agreed to and their standing, rows marked by the Owner, rows of an unreadable band.
    A,
    /// Every other row.
    B,
}

/// Who is with the caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    OwnerAlone,
    /// The Owner and at least one other.
    OwnerWithOthers,
    NoOwner,
}

/// What a turn may draw on, by tier.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clamp {
    pub presence: Presence,
    tier_a: ScopeValue,
    tier_b: ScopeValue,
}

impl Clamp {
    /// `owner` is the Owner's scope when the Owner is present; `others` the scope of everyone else
    /// present (one without a value: `ScopeValue::nothing`). The caller's own scope bounds every case.
    pub fn of(caller: &ScopeValue, owner: Option<&ScopeValue>, others: &[ScopeValue]) -> Clamp {
        let with_owner = owner.map(|o| met_into_one(caller, std::slice::from_ref(o)));
        let everyone = met_into_one(with_owner.as_ref().unwrap_or(caller), others);
        match with_owner {
            Some(owner_only) if others.is_empty() => Clamp { presence: Presence::OwnerAlone, tier_a: owner_only.clone(), tier_b: owner_only },
            Some(owner_only) => Clamp { presence: Presence::OwnerWithOthers, tier_a: everyone, tier_b: owner_only },
            None => Clamp { presence: Presence::NoOwner, tier_a: everyone.clone(), tier_b: everyone },
        }
    }

    /// The scope a row of `tier` is read under: hand it to [`crate::reader::readable`].
    pub fn scope(&self, tier: Tier) -> &ScopeValue {
        match tier {
            Tier::A => &self.tier_a,
            Tier::B => &self.tier_b,
        }
    }

    /// True when what is given goes with the notice that others are present.
    pub fn with_notice(&self) -> bool {
        self.presence == Presence::OwnerWithOthers
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ScopeValueRules;
    use crate::reader::{Proved, reader_scope};
    use crate::test_values::{id, shown, sight, value};
    use crate::{Moment, Place, level};
    use proptest::collection::vec;
    use proptest::prelude::*;

    proptest! {
        /// SC16 and SC7: someone more who is present never widens what a turn may draw on, in any
        /// case and for either tier; and nothing passes the caller's own scope.
        #[test]
        fn sc_16_someone_more_present_narrows_what_a_turn_may_draw_on_and_never_widens_it(
            caller in vec(sight(), 0..4),
            others in vec(vec(sight(), 0..3), 0..3),
            one_more in vec(sight(), 0..3),
            owner_is_present in any::<bool>(),
            row in shown(),
        ) {
            let caller = value("caller", &caller);
            let owner = reader_scope(id("owner"), Moment(50), Proved::Owner { worlds: &[id("w0"), id("w1")] });
            let owner = owner_is_present.then_some(&owner);
            let mut present: Vec<ScopeValue> = others.iter().enumerate().map(|(n, s)| value(&format!("other{n}"), s)).collect();
            let before = Clamp::of(&caller, owner, &present);
            present.push(value("one more", &one_more));
            let after = Clamp::of(&caller, owner, &present);
            let admits = |v: &ScopeValue| v.admits(&row.place, row.written, row.level);
            for tier in [Tier::A, Tier::B] {
                prop_assert!(!admits(after.scope(tier)) || admits(before.scope(tier)), "one more present widened tier {:?}", tier);
                prop_assert!(!admits(before.scope(tier)) || admits(&caller), "more than the caller's own scope");
            }
            prop_assert!(!admits(after.scope(Tier::A)) || present.iter().all(admits), "a row of tier A reached someone who may not read it");
        }
    }

    #[test]
    fn the_owner_with_others_gives_tier_b_under_a_notice_and_keeps_tier_a_absent() {
        let world = Place::whole_world(id("w0"));
        let owner = reader_scope(id("owner"), Moment(50), Proved::Owner { worlds: &[id("w0")] });
        let agent = value("agent", &[crate::Sight { place: world, window: crate::Window::ALWAYS, floor: level::RESTRICTED }]);
        let guest = ScopeValue::nothing(id("guest"), Moment(50));
        let reads = |c: &Clamp, tier| c.scope(tier).admits(&world, Moment(5), level::PRIVATE);
        let alone = Clamp::of(&agent, Some(&owner), &[]);
        assert_eq!((alone.presence, reads(&alone, Tier::A), reads(&alone, Tier::B), alone.with_notice()), (Presence::OwnerAlone, true, true, false));
        let with_guest = Clamp::of(&agent, Some(&owner), std::slice::from_ref(&guest));
        assert_eq!((with_guest.presence, reads(&with_guest, Tier::A), reads(&with_guest, Tier::B), with_guest.with_notice()), (Presence::OwnerWithOthers, false, true, true));
        let no_owner = Clamp::of(&agent, None, &[guest]);
        assert_eq!((no_owner.presence, reads(&no_owner, Tier::A), reads(&no_owner, Tier::B), no_owner.with_notice()), (Presence::NoOwner, false, false, false));
    }
}
