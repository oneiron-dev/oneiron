// PORTED FROM crates/oneiron/src/task_verb/refusal.rs and crates/oneiron/src/agent_def/refusal.rs @ fc850abbb26
//! The refusal dial: what an agent that runs a task may do when it objects to it. Voice records one objection and
//! the task goes on; veto or full gives it back; only the agent that runs a task refuses it. Pure.
//!
//! The dial is the agent's own disposition, never a wall: both ends are settable, neither is a default. It keys
//! nothing by counterpart, counts no offences and escalates nothing; a refusal stops the holder's own act only.

use serde::{Deserialize, Serialize};

/// The dial's four values, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum RefusalLevel {
    None,
    Voice,
    Veto,
    Full,
}

/// The dial's words, in the order of its values.
const WORDS: [(&str, RefusalLevel); 4] =
    [("none", RefusalLevel::None), ("voice", RefusalLevel::Voice), ("veto", RefusalLevel::Veto), ("full", RefusalLevel::Full)];

impl RefusalLevel {
    /// The level's word, as the key `tasks.refusal` holds it (`none`, `voice`, `veto`, `full`).
    pub fn word(self) -> &'static str {
        WORDS[self as usize].0
    }
    /// The level a word names, matched exactly as the old register did (no case folding, no trimming).
    pub fn from_word(word: &str) -> Option<RefusalLevel> {
        WORDS.iter().find(|(known, _)| *known == word).map(|(_, level)| *level)
    }
}

/// The kind of vault, for the dial's default.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VaultKind {
    Work,
    Personal,
}

/// What the task is about, for the dial's default.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RefusalDomain {
    Logistics,
    Bond,
}

/// The level a domain takes when the dial is not set: never `None` or `Full`.
pub fn default_refusal(vault: VaultKind, domain: RefusalDomain) -> RefusalLevel {
    match (vault, domain) {
        (VaultKind::Personal, RefusalDomain::Bond) => RefusalLevel::Veto,
        (VaultKind::Personal, RefusalDomain::Logistics) | (VaultKind::Work, _) => RefusalLevel::Voice,
    }
}

/// Where the dial sits: a set level wins; else the default of the vault's kind.
pub fn resolve(set: Option<RefusalLevel>, vault: VaultKind, domain: RefusalDomain) -> RefusalLevel {
    set.unwrap_or_else(|| default_refusal(vault, domain))
}

/// What `tasks.refuse` does at a level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefusalOutcome {
    /// The dial does not let the holder object: the move is refused.
    NotAllowed,
    /// One objection is recorded and the task goes on (a second objection records nothing new).
    Objected,
    /// The task is given back: the try is closed, the promise stands.
    GivenBack,
}

/// What a refusal by the holder of a task's open try does. `already_objected`: a report "objected" of this try
/// exists.
///
/// A try carries one refusal: once it holds an objection, the first decision stands whatever the dial reads now
/// (the old rule: a later dial edit never rewrites it, and a second refusal records nothing).
pub fn judge(level: RefusalLevel, already_objected: bool) -> RefusalOutcome {
    if already_objected {
        return RefusalOutcome::Objected;
    }
    match level {
        RefusalLevel::None => RefusalOutcome::NotAllowed,
        RefusalLevel::Voice => RefusalOutcome::Objected,
        RefusalLevel::Veto | RefusalLevel::Full => RefusalOutcome::GivenBack,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEVELS: [RefusalLevel; 4] = [RefusalLevel::None, RefusalLevel::Voice, RefusalLevel::Veto, RefusalLevel::Full];
    const VAULTS: [VaultKind; 2] = [VaultKind::Work, VaultKind::Personal];
    const DOMAINS: [RefusalDomain; 2] = [RefusalDomain::Logistics, RefusalDomain::Bond];

    /// The key holds the dial as a word: each level reads back as itself, and only its exact word names it.
    #[test]
    fn refusal_word_names_each_level_exactly() {
        for level in LEVELS {
            assert_eq!(RefusalLevel::from_word(level.word()), Some(level));
        }
        assert_eq!(LEVELS.map(RefusalLevel::word), ["none", "voice", "veto", "full"]);
        for stranger in ["", "Voice", " veto", "veto ", "refuse", "fulll"] {
            assert_eq!(RefusalLevel::from_word(stranger), None, "{stranger:?}");
        }
    }

    /// Owner ruling of the old dial: a personal vault vetoes on the bond, every other place gives voice; neither
    /// end is ever a default.
    #[test]
    fn refusal_default_is_veto_on_a_personal_bond_and_voice_elsewhere_never_an_end() {
        for vault in VAULTS {
            for domain in DOMAINS {
                let level = default_refusal(vault, domain);
                assert!(level != RefusalLevel::None && level != RefusalLevel::Full);
                let want = if (vault, domain) == (VaultKind::Personal, RefusalDomain::Bond) { RefusalLevel::Veto } else { RefusalLevel::Voice };
                assert_eq!(level, want, "{vault:?} {domain:?}");
            }
        }
    }

    /// A set level wins, both ends included; an unset dial takes the vault's default.
    #[test]
    fn refusal_resolve_takes_a_set_level_over_the_default() {
        for vault in VAULTS {
            for domain in DOMAINS {
                assert_eq!(resolve(None, vault, domain), default_refusal(vault, domain));
                for level in LEVELS {
                    assert_eq!(resolve(Some(level), vault, domain), level);
                }
            }
        }
    }

    /// None refuses the move, voice objects once and the task goes on, veto and full give it back.
    #[test]
    fn refusal_judge_maps_each_level_to_its_outcome() {
        let outcomes = LEVELS.map(|level| judge(level, false));
        assert_eq!(outcomes, [RefusalOutcome::NotAllowed, RefusalOutcome::Objected, RefusalOutcome::GivenBack, RefusalOutcome::GivenBack]);
    }

    /// One refusal per try: after an objection a second refusal records nothing new at any level, so a dial
    /// turned up (or down) since never rewrites the first decision.
    #[test]
    fn refusal_after_an_objection_stands_at_every_level() {
        for level in LEVELS {
            assert_eq!(judge(level, true), RefusalOutcome::Objected, "{level:?}");
        }
    }
}
