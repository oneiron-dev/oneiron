// PORTED FROM crates/oneiron/src/claim/decay.rs @ fc850abbb26
// lines 1 to 175 (the read-side access factor of a claim), with the constants of
// crates/oneiron-verb-wire/src/claim/decay.rs lines 1 to 60, the check of
// crates/oneiron-verb-wire/src/claim/aging_profiles.rs lines 49 to 61, `predicate_root` of
// crates/oneiron/src/claim/predicate_grammar.rs lines 198 to 203, and the reaction weight of
// crates/oneiron/src/claim/reaction_record.rs lines 10 to 29 and crates/oneiron/src/reaction/write.rs line 19.
//! Read-side memory decay: a claim's access factor, multiplied onto its blended score ONCE (`linear_blend`), so
//! decay changes surfacing and rank only, never the claim's value, confidence, history or survival. Confidence is
//! deliberately not an input. The aging class comes from the predicate's root ("drop the leaf").

/// The policy of one aging class: a half-life and a floor no live claim decays under.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AccessPolicy {
    pub half_life_secs: f64,
    pub floor: f32,
}

/// A policy that would make the factor meaningless: refused, never clamped.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PolicyRefused;

impl AccessPolicy {
    pub fn checked(half_life_days: f64, floor: f32) -> Result<Self, PolicyRefused> {
        let half_life_secs = half_life_days * SECONDS_PER_DAY;
        if !half_life_secs.is_finite() || half_life_secs <= 0.0 || !floor.is_finite() || !(0.0..=1.0).contains(&floor) {
            return Err(PolicyRefused);
        }
        Ok(Self { half_life_secs, floor })
    }
}

const SECONDS_PER_DAY: f64 = 86_400.0;
/// Today's floor and half-lives: the default of the Setting `recall.decay.access`.
pub const ACCESS_FACTOR_FLOOR: f32 = 0.05;
pub const DURABLE_HALF_LIFE_DAYS: f64 = 365.0;
pub const STANDARD_HALF_LIFE_DAYS: f64 = 90.0;
pub const EPHEMERAL_HALF_LIFE_DAYS: f64 = 14.0;
/// A reaction rides along with another record and only weakly stands alone.
pub const REACTION_STANDALONE_WEIGHT: f32 = 0.1;
// NAMES[channels]: the reaction predicates are the old engine's until the pack that keeps reactions publishes its own.
const REACTION_PREDICATES: [&str; 2] = ["conversation.reaction", "conversation.reaction.echo"];

/// How fast a claim of a predicate's root ages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgingClass {
    Durable,
    Standard,
    Ephemeral,
}

/// The policies of the three classes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AgingPolicies {
    pub durable: AccessPolicy,
    pub standard: AccessPolicy,
    pub ephemeral: AccessPolicy,
}

impl AgingPolicies {
    pub fn today() -> Self {
        let policy = |days| AccessPolicy { half_life_secs: days * SECONDS_PER_DAY, floor: ACCESS_FACTOR_FLOOR };
        Self { durable: policy(DURABLE_HALF_LIFE_DAYS), standard: policy(STANDARD_HALF_LIFE_DAYS), ephemeral: policy(EPHEMERAL_HALF_LIFE_DAYS) }
    }

    pub fn of(&self, class: AgingClass) -> AccessPolicy {
        match class {
            AgingClass::Durable => self.durable,
            AgingClass::Standard => self.standard,
            AgingClass::Ephemeral => self.ephemeral,
        }
    }
}

/// The predicate without its leaf: `location.current` has root `location`; a one-segment predicate is its own root.
pub fn predicate_root(predicate: &str) -> &str {
    match predicate.rfind('.') {
        Some(index) if index > 0 => &predicate[..index],
        _ => predicate,
    }
}

/// The class of a predicate, by its EXACT root: never by suffix or layer; every other root is Standard.
pub fn aging_class(predicate: &str) -> AgingClass {
    match predicate_root(predicate) {
        "identity" | "preference" | "relationship" | "core.relationship" => AgingClass::Durable,
        "status" | "availability" | "location" => AgingClass::Ephemeral,
        _ => AgingClass::Standard,
    }
}

/// A claim's access factor: 0 for a closed claim (replaced, withdrawn, or held until a moment at or before now),
/// unconditionally; else `max(floor, 2^(-age/half_life))` with the age clamped at zero (a claim learned "in the
/// future" is not aged), scaled by a reaction's standalone weight. Moments in seconds.
pub fn access_factor(predicate: &str, closed: bool, held_until: Option<u64>, learned_at: u64, now: u64, policies: &AgingPolicies) -> f32 {
    if closed || held_until.is_some_and(|until| until <= now) {
        return 0.0;
    }
    let policy = policies.of(aging_class(predicate));
    let age_secs = now.saturating_sub(learned_at) as f64;
    let decayed = (2.0_f64.powf(-age_secs / policy.half_life_secs) as f32).max(policy.floor);
    let weight = if REACTION_PREDICATES.contains(&predicate) { REACTION_STANDALONE_WEIGHT } else { 1.0 };
    decayed * weight
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn the_class_is_read_from_the_exact_root() {
        assert_eq!(aging_class("location.current"), AgingClass::Ephemeral);
        assert_eq!(aging_class("core.relationship.person_ref"), AgingClass::Durable);
        assert_eq!(aging_class("user.relationship.note"), AgingClass::Standard, "a wild layer is not stripped");
        assert_eq!(aging_class("relationship.mid.leaf"), AgingClass::Standard, "a three-segment root is not the bare root");
        assert_eq!(aging_class("identity"), AgingClass::Durable, "a one-segment predicate is its own root");
    }

    #[test]
    fn a_closed_claim_is_zero_and_a_live_one_never_falls_under_its_floor() {
        let p = AgingPolicies::today();
        assert_eq!(access_factor("preference.tea", true, None, 0, 10, &p), 0.0);
        assert_eq!(access_factor("preference.tea", false, Some(10), 0, 10, &p), 0.0, "held until now: closed");
        assert_eq!(access_factor("status.mood", false, None, 0, 100 * 365 * 86_400, &p), ACCESS_FACTOR_FLOOR);
        assert_eq!(access_factor("status.mood", false, None, 50, 10, &p), 1.0, "a claim learned in the future is not aged");
        let half = access_factor("topic.note", false, None, 0, 90 * 86_400, &p);
        assert!((half - 0.5).abs() < 1e-6, "a standard claim halves in 90 days: {half}");
        assert!((access_factor("conversation.reaction", false, None, 0, 0, &p) - REACTION_STANDALONE_WEIGHT).abs() < 1e-6);
    }

    #[test]
    fn a_policy_out_of_range_is_refused() {
        assert_eq!(AccessPolicy::checked(0.0, 0.05), Err(PolicyRefused));
        assert_eq!(AccessPolicy::checked(90.0, 1.5), Err(PolicyRefused));
        assert_eq!(AccessPolicy::checked(f64::NAN, 0.05), Err(PolicyRefused));
        assert!(AccessPolicy::checked(90.0, 0.05).is_ok());
    }

    proptest! {
        #[test]
        fn a_live_factor_lies_between_its_floor_and_one_and_falls_with_age(age in 0_u64..10_000_000_000, more in 1_u64..1_000_000_000) {
            let p = AgingPolicies::today();
            let young = access_factor("topic.note", false, None, 0, age, &p);
            let old = access_factor("topic.note", false, None, 0, age + more, &p);
            prop_assert!((ACCESS_FACTOR_FLOOR..=1.0).contains(&young) && old <= young);
        }
    }
}
