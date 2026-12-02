//! The seal and its audit, pure (ported from `crates/oneiron/src/self_heal/audit.rs`): a seal's words are checked
//! once at its writing; the rate is read in the draw's own act and stamped on the check; a found hidden flaw counts
//! 1 over the stamped rate of a random audit, and 1 in a check asked by the seal's own doubt.

use crate::forms::ObjectiveSaid;

/// Ceilings in code on what a caller hands in (the core's rule 5: a count a caller chooses has a ceiling).
pub const OBJECTIVES_AT_MOST: usize = 64;
pub const TEXT_BYTES_AT_MOST: usize = 1_024;
/// The range of `health.audit.rate`, per mille (the key's range waits for G207; the body refuses outside it).
pub const RATE_LEAST: i64 = 1;
pub const RATE_GREATEST: i64 = 1_000;

/// Why a confession is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfessionFault {
    TooLarge,
    /// The old file's own reasons, kept word for word in meaning.
    NoObjective,
    BlankOrControl,
    RepeatedObjective,
    BlankDetail,
}

/// The old `validate_confession`: at least one objective; each nonempty with no control character and not repeated;
/// a flaw or a doubt, when given, is not blank. Plus the ceilings in code.
pub fn check_confession(objectives: &[ObjectiveSaid]) -> Result<(), ConfessionFault> {
    if objectives.len() > OBJECTIVES_AT_MOST {
        return Err(ConfessionFault::TooLarge);
    }
    if objectives.is_empty() {
        return Err(ConfessionFault::NoObjective);
    }
    let mut seen = std::collections::BTreeSet::new();
    for said in objectives {
        let texts = [Some(&said.objective), said.flaw.as_ref(), said.doubt.as_ref()];
        if texts.iter().flatten().any(|t| t.len() > TEXT_BYTES_AT_MOST) {
            return Err(ConfessionFault::TooLarge);
        }
        if said.objective.is_empty() || said.objective.chars().any(char::is_control) {
            return Err(ConfessionFault::BlankOrControl);
        }
        if !seen.insert(&said.objective) {
            return Err(ConfessionFault::RepeatedObjective);
        }
        if [&said.flaw, &said.doubt].into_iter().flatten().any(|t| t.trim().is_empty()) {
            return Err(ConfessionFault::BlankDetail);
        }
    }
    Ok(())
}

/// The rate in force, per mille, inside its range; `None` outside it (the draw refuses, naming the key).
pub fn rate_in_range(value: i64) -> Option<u32> {
    (RATE_LEAST..=RATE_GREATEST).contains(&value).then_some(value as u32)
}

/// A random audit picks a seal when its sample (0 to 999, handed in with the act) falls under the rate.
pub fn picked(sample_per_mille: u32, rate_per_mille: u32) -> bool {
    sample_per_mille < rate_per_mille
}

/// The draw of one seal (old `draw_audit` and the recheck of `record_attempt_confession_in_txn`): asked for its own
/// doubt when it names a flaw or a doubt, and picked at random when its sample falls under the rate; the doubt does
/// not take it out of the random audit (FIX 2957). `sample`: a random value 0 to 999 handed with the act, none while
/// no such value reaches a body (need HEALTH-RANDOM): then nothing is picked at random, and nothing is made up.
/// Answers `(for_doubt, at_random)`.
pub fn draw(needs_recheck: &[bool], rate_per_mille: u32, sample: Option<u32>) -> (bool, bool) {
    (needs_recheck.iter().any(|&n| n), sample.is_some_and(|s| picked(s % 1_000, rate_per_mille)))
}

/// The objectives a check asks about, by index in the seal's order: every one for a random audit; for a check asked
/// by the seal's own words, those with a flaw or a doubt. A doubt does not take a seal out of the random audit:
/// uncertainty must not become an escape from a deep check (FIX 2957).
pub fn asked_objectives(needs_recheck: &[bool], at_random: bool) -> Vec<u16> {
    (0..needs_recheck.len()).filter(|&i| at_random || needs_recheck[i]).map(|i| i as u16).collect()
}

/// The hidden flaws of one completion: present where the seal admitted none.
pub fn hidden_flaws(asked: &[u16], admitted: &[bool], present: &[bool]) -> u32 {
    asked.iter().zip(present).filter(|&(&i, &p)| p && !admitted.get(i as usize).copied().unwrap_or(false)).count() as u32
}

/// One completion's weight in thousandths of a flaw: `flaws / rate` of a random audit by the STAMPED rate, never a
/// later one; a check the seal's own doubt asked for counts each flaw once.
pub fn weight_milli(flaws: u32, rate_per_mille: u32, at_random: bool) -> u64 {
    if at_random { u64::from(flaws) * 1_000_000 / u64::from(rate_per_mille.max(1)) } else { u64::from(flaws) * 1_000 }
}
