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

use crate::reader::met_into_one;
use crate::{Moment, Place, ScopeValue, ScopeValueRules, words};
use core_base::register::Refusal;
use serde::{Deserialize, Serialize};

/// The tier of a row for disclosure before others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    /// Withheld before anyone who may not read it, the Owner present or not: rows about what other
    /// people agreed to and their standing, rows marked by the Owner, rows of an unreadable band.
    A,
    /// Every other row.
    B,
}

/// Effective disclosure tier for a row of sensitivity band `level`: `level::RESTRICTED` and above
/// (including `level::SEALED`) are ALWAYS [`Tier::A`], never downgraded to [`Tier::B`].
pub const fn effective_tier(requested: Tier, level: u8) -> Tier {
    if level >= core_rows::scope::level::RESTRICTED {
        Tier::A
    } else {
        requested
    }
}

/// Who is with the caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    OwnerAlone,
    /// The Owner and at least one other.
    OwnerWithOthers,
    NoOwner,
}

/// Governed disclosure profile selected by `scope.disclosure_profile`.
///
/// Ordered: [`DisclosureProfile::MeetAllReaders`] is strictly stricter (no wider) than
/// [`DisclosureProfile::OwnerPresentTierB`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DisclosureProfile {
    /// Governed seed default: meet all present readers after reader-class filtering across both
    /// Tier A and Tier B.
    #[default]
    MeetAllReaders,
    /// Explicit authorized opt-in preserving `OwnerWithOthers` Tier B visibility with presence
    /// notice while still strictly withholding Tier A from non-readers.
    OwnerPresentTierB,
}

impl DisclosureProfile {
    pub fn parse(text: &str) -> Result<Self, Refusal> {
        match text {
            "meet_all_readers" => Ok(Self::MeetAllReaders),
            "owner_present_tier_b" => Ok(Self::OwnerPresentTierB),
            other => Err(Refusal::new(
                words::DISCLOSURE_PROFILE_INVALID,
                format!("unknown scope.disclosure_profile value `{other}`"),
            )),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MeetAllReaders => "meet_all_readers",
            Self::OwnerPresentTierB => "owner_present_tier_b",
        }
    }

    /// `self` is no wider than `other`: `MeetAllReaders` is strictly stricter than `OwnerPresentTierB`.
    pub const fn is_no_wider_than(self, other: Self) -> bool {
        matches!(
            (self, other),
            (Self::MeetAllReaders, _) | (Self::OwnerPresentTierB, Self::OwnerPresentTierB)
        )
    }
}

/// Reader-class filter applied before meeting present readers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReaderClass {
    /// Admissible present reader whose scope participates in the disclosure meet.
    Present,
    /// Non-disclosing observer/metadata excluded by reader-class filtering.
    FilteredOut,
}

/// One candidate present reader handed into [`Clamp::for_present_readers`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresentReader {
    pub scope: ScopeValue,
    pub class: ReaderClass,
    pub is_owner: bool,
}

/// Central enforcement surface evaluated through [`Clamp`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisclosureSurface {
    RowRead,
    DerivedResult,
    ViewerRead,
    StreamRevalidation,
}

/// Result of enforcing a disclosure clamp on a row, derived result, viewer read, or stream event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisclosureVerdict {
    pub admitted: bool,
    /// True when Tier B was revealed to an Owner with other readers present under `owner_present_tier_b`.
    pub presence_notice: bool,
    pub profile: DisclosureProfile,
    pub surface: DisclosureSurface,
}

/// What a turn may draw on, by tier.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clamp {
    pub presence: Presence,
    tier_a: ScopeValue,
    tier_b: ScopeValue,
    profile: DisclosureProfile,
    presence_notice: bool,
}

impl Clamp {
    /// Backward-compatible constructor preserving legacy `OwnerWithOthers` Tier B semantics.
    /// Central callers governed by `scope.disclosure_profile` call [`Clamp::with_profile`].
    pub fn of(caller: &ScopeValue, owner: Option<&ScopeValue>, others: &[ScopeValue]) -> Clamp {
        Self::with_profile(caller, owner, others, DisclosureProfile::OwnerPresentTierB)
    }

    /// Profile-aware disclosure clamp enforced centrally across rows, derived results, viewer
    /// reads, and stream revalidation.
    ///
    /// - Under [`DisclosureProfile::MeetAllReaders`] (governed default), both Tier A and Tier B
    ///   meet ALL present readers (Owner + every other present reader + caller).
    /// - Under [`DisclosureProfile::OwnerPresentTierB`] (explicit authorized opt-in), Tier A
    ///   still meets ALL present readers, while Tier B admits the Owner's scope with
    ///   `presence_notice == true` when others are present.
    pub fn with_profile(
        caller: &ScopeValue,
        owner: Option<&ScopeValue>,
        others: &[ScopeValue],
        profile: DisclosureProfile,
    ) -> Clamp {
        let with_owner = owner.map(|o| met_into_one(caller, std::slice::from_ref(o)));
        let everyone = met_into_one(with_owner.as_ref().unwrap_or(caller), others);
        match (with_owner, others.is_empty(), profile) {
            (Some(owner_only), true, _) => Clamp {
                presence: Presence::OwnerAlone,
                tier_a: owner_only.clone(),
                tier_b: owner_only,
                profile,
                presence_notice: false,
            },
            (Some(_), false, DisclosureProfile::MeetAllReaders) => Clamp {
                presence: Presence::OwnerWithOthers,
                tier_a: everyone.clone(),
                tier_b: everyone,
                profile,
                presence_notice: false,
            },
            (Some(owner_only), false, DisclosureProfile::OwnerPresentTierB) => Clamp {
                presence: Presence::OwnerWithOthers,
                tier_a: everyone,
                tier_b: owner_only,
                profile,
                presence_notice: true,
            },
            (None, _, _) => Clamp {
                presence: Presence::NoOwner,
                tier_a: everyone.clone(),
                tier_b: everyone,
                profile,
                presence_notice: false,
            },
        }
    }

    /// Filters `present` by [`ReaderClass::Present`], separates proved Owners from non-Owner
    /// readers, and builds [`Clamp::with_profile`].
    pub fn for_present_readers(
        caller: &ScopeValue,
        present: &[PresentReader],
        profile: DisclosureProfile,
    ) -> Clamp {
        let mut owners = Vec::new();
        let mut others = Vec::new();
        for reader in present {
            if reader.class != ReaderClass::Present {
                continue;
            }
            if reader.is_owner {
                owners.push(reader.scope.clone());
            } else {
                others.push(reader.scope.clone());
            }
        }
        let owner = owners.split_first().map(|(first, rest)| {
            if rest.is_empty() {
                first.clone()
            } else {
                met_into_one(first, rest)
            }
        });
        Self::with_profile(caller, owner.as_ref(), &others, profile)
    }

    /// The scope a row of `tier` is read under: hand it to [`crate::reader::readable`].
    pub fn scope(&self, tier: Tier) -> &ScopeValue {
        match tier {
            Tier::A => &self.tier_a,
            Tier::B => &self.tier_b,
        }
    }

    pub const fn profile(&self) -> DisclosureProfile {
        self.profile
    }

    /// True when others are present alongside the Owner under [`DisclosureProfile::OwnerPresentTierB`].
    pub const fn presence_notice(&self) -> bool {
        self.presence_notice
    }

    /// Evaluates one row on `surface` under this clamp.
    pub fn admits_row(
        &self,
        surface: DisclosureSurface,
        tier: Tier,
        place: &Place,
        written: Moment,
        level: u8,
    ) -> DisclosureVerdict {
        let tier = effective_tier(tier, level);
        let admitted = self.scope(tier).admits(place, written, level);
        let presence_notice = admitted && tier == Tier::B && self.presence_notice;
        DisclosureVerdict {
            admitted,
            presence_notice,
            profile: self.profile,
            surface,
        }
    }

    /// Evaluates a derived result backed by `sources` (`(tier, place, written, level)`):
    /// admitted iff `sources` is non-empty and every source is admitted under its tier.
    pub fn admits_derived(
        &self,
        surface: DisclosureSurface,
        sources: &[(Tier, Place, Moment, u8)],
    ) -> DisclosureVerdict {
        if sources.is_empty() {
            return DisclosureVerdict {
                admitted: false,
                presence_notice: false,
                profile: self.profile,
                surface,
            };
        }
        let mut notice = false;
        for (tier, place, written, level) in sources {
            let v = self.admits_row(surface, *tier, place, *written, *level);
            if !v.admitted {
                return DisclosureVerdict {
                    admitted: false,
                    presence_notice: false,
                    profile: self.profile,
                    surface,
                };
            }
            notice |= v.presence_notice;
        }
        DisclosureVerdict {
            admitted: true,
            presence_notice: notice,
            profile: self.profile,
            surface,
        }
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
    fn the_owner_with_others_gives_tier_b_and_keeps_tier_a_absent() {
        let world = Place::whole_world(id("w0"));
        let owner = reader_scope(id("owner"), Moment(50), Proved::Owner { worlds: &[id("w0")] });
        let agent = value("agent", &[crate::Sight { place: world, window: crate::Window::ALWAYS, floor: level::RESTRICTED }]);
        let guest = ScopeValue::nothing(id("guest"), Moment(50));
        let reads = |c: &Clamp, tier| c.scope(tier).admits(&world, Moment(5), level::PRIVATE);
        let alone = Clamp::of(&agent, Some(&owner), &[]);
        let seen = |c: &Clamp| (c.presence, reads(c, Tier::A), reads(c, Tier::B));
        assert_eq!(seen(&alone), (Presence::OwnerAlone, true, true));
        let with_guest = Clamp::of(&agent, Some(&owner), std::slice::from_ref(&guest));
        assert_eq!(seen(&with_guest), (Presence::OwnerWithOthers, false, true));
        let no_owner = Clamp::of(&agent, None, &[guest]);
        assert_eq!(seen(&no_owner), (Presence::NoOwner, false, false));
    }

    proptest! {
        /// P10 disclosure profile law: `MeetAllReaders` is always strictly no wider than
        /// `OwnerPresentTierB`, adding one more present reader never widens either tier under
        /// either profile, and Tier A never reaches any present reader who cannot read it.
        #[test]
        fn p10_clamp_with_profile_strictness_and_monotonicity(
            caller in vec(sight(), 0..4),
            others in vec(vec(sight(), 0..3), 1..3),
            one_more in vec(sight(), 0..3),
            row in shown(),
        ) {
            let caller = value("caller", &caller);
            let owner = reader_scope(
                id("owner"),
                Moment(50),
                Proved::Owner { worlds: &[id("w0"), id("w1")] },
            );
            let mut present: Vec<ScopeValue> = others
                .iter()
                .enumerate()
                .map(|(n, s)| value(&format!("other{n}"), s))
                .collect();
            let strict = Clamp::with_profile(
                &caller,
                Some(&owner),
                &present,
                DisclosureProfile::MeetAllReaders,
            );
            let opt_in = Clamp::with_profile(
                &caller,
                Some(&owner),
                &present,
                DisclosureProfile::OwnerPresentTierB,
            );
            let admits = |v: &ScopeValue| v.admits(&row.place, row.written, row.level);
            for tier in [Tier::A, Tier::B] {
                prop_assert!(!admits(strict.scope(tier)) || admits(opt_in.scope(tier)));
                prop_assert!(!admits(strict.scope(tier)) || present.iter().all(admits));
            }
            prop_assert!(!admits(opt_in.scope(Tier::A)) || present.iter().all(admits));
            prop_assert!(!strict.presence_notice());
            prop_assert!(opt_in.presence_notice());

            present.push(value("extra", &one_more));
            for profile in [DisclosureProfile::MeetAllReaders, DisclosureProfile::OwnerPresentTierB] {
                let before = if profile == DisclosureProfile::MeetAllReaders {
                    &strict
                } else {
                    &opt_in
                };
                let after = Clamp::with_profile(&caller, Some(&owner), &present, profile);
                for tier in [Tier::A, Tier::B] {
                    prop_assert!(!admits(after.scope(tier)) || admits(before.scope(tier)));
                }
            }
        }
    }
}
