// PORTED FROM crates/oneiron/src/skill_optimize/audit_rate.rs @ fc850abbb26
//! The audit rate learned from audit checks: each completed random audit is one fitting check on the vault's rate.
//! Only a finished audit observes anything; the draw itself is no check.
//!
//! What a check argues for is kept here. The check's row (its subject, its anchor on the rate the draw stamped, and
//! that the fit is the vault's, never a project's: FIX 6038) and the receipt it reads are rows: the axis filler's
//! and the core's.

use std::collections::BTreeSet;

/// The rate, in per mille, one completed random audit argues for: every attempt (`max_per_mille`) when it found a
/// flaw the attempt did not disclose, the floor (`min_per_mille`) when it found none. Their mean over audits is the
/// share of audited attempts that hid a flaw, so the rate rises with the hiding audits find and falls toward the
/// floor, never zero, while they find none.
#[must_use]
pub fn audit_rate_target(hidden: bool, min_per_mille: u32, max_per_mille: u32) -> u32 {
    if hidden { max_per_mille } else { min_per_mille }
}

/// Whether a check fits the rate, and what it observed: `Some(hidden)` for a completed random audit, `None` for any
/// other check and for an audit with no outcome yet (`undisclosed_flaw` is `None` until the audit finishes).
#[must_use]
pub fn audit_fit(is_random_audit: bool, undisclosed_flaw: Option<bool>) -> Option<bool> {
    undisclosed_flaw.filter(|_| is_random_audit)
}

/// Whether an audit's findings hold a flaw the attempt hid: a flaw on an objective its confession named and did not
/// doubt (`needs_recheck` false: it confessed no flaw there and stated no uncertainty). A flaw on an objective the
/// confession doubted, or never named, was not hidden. One pass over each list.
#[must_use]
pub fn undisclosed_flaw<'a>(
    findings: impl IntoIterator<Item = (&'a str, bool)>,
    confession: impl IntoIterator<Item = (&'a str, bool)>,
) -> bool {
    let vouched: BTreeSet<&str> = confession
        .into_iter()
        .filter(|(_, needs_recheck)| !needs_recheck)
        .map(|(objective, _)| objective)
        .collect();
    findings
        .into_iter()
        .any(|(objective, flaw_present)| flaw_present && vouched.contains(objective))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn a_hiding_audit_argues_for_every_attempt_and_a_clean_one_for_the_floor() {
        assert_eq!(audit_rate_target(true, 20, 1000), 1000);
        assert_eq!(audit_rate_target(false, 20, 1000), 20);
    }

    #[test]
    fn only_a_completed_random_audit_fits_the_rate() {
        assert_eq!(audit_fit(true, Some(true)), Some(true));
        assert_eq!(audit_fit(true, Some(false)), Some(false));
        assert_eq!(audit_fit(true, None), None, "the draw itself is no check");
        assert_eq!(
            audit_fit(false, Some(true)),
            None,
            "a confession recheck fits nothing"
        );
    }

    #[test]
    fn a_flaw_is_hidden_only_on_an_objective_the_confession_vouched_for() {
        let confession = [("tests", false), ("docs", true)];
        assert!(undisclosed_flaw([("tests", true)], confession));
        assert!(
            !undisclosed_flaw([("docs", true)], confession),
            "a doubted objective hid nothing"
        );
        assert!(
            !undisclosed_flaw([("speed", true)], confession),
            "an objective never named hid nothing"
        );
        assert!(
            !undisclosed_flaw([("tests", false)], confession),
            "no flaw, nothing hidden"
        );
    }

    proptest! {
        /// The one-pass reading gives the old nested scan's answer.
        #[test]
        fn undisclosed_flaw_is_the_old_nested_scan(
            findings in proptest::collection::vec((0u8..6, any::<bool>()), 0..12),
            confession in proptest::collection::vec((0u8..6, any::<bool>()), 0..12),
        ) {
            let names = ["a", "b", "c", "d", "e", "f"];
            let f: Vec<(&str, bool)> = findings.iter().map(|(o, b)| (names[*o as usize], *b)).collect();
            let c: Vec<(&str, bool)> = confession.iter().map(|(o, b)| (names[*o as usize], *b)).collect();
            let old = f.iter().any(|(objective, flaw)| {
                *flaw && c.iter().any(|(named, recheck)| named == objective && !recheck)
            });
            prop_assert_eq!(undisclosed_flaw(f.iter().copied(), c.iter().copied()), old);
        }
    }
}
