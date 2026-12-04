// PORTED FROM crates/oneiron/src/team/observations.rs @ fc850abbb26
//! What the host measured of a team run, for its row: over the members, each on its newest try, the confessions
//! their sealed receipts name, the calls their runs made and what their scopes spent. A value that cannot be
//! measured in full is `None`, never a guess or a zero. A tally of choices is known only when every participant's
//! current try chose. Reading the tries, seals, runs and scopes is the spine's: this module takes their facts.

use std::collections::{BTreeMap, BTreeSet};

/// The spend scope a member ran under, as the line reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberScope {
    pub scope: String,
    pub closed: bool,
    pub unit: String,
    pub spent_units: u64,
}

/// One member's newest try, as the spine read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberFacts {
    /// `None`: no sealed receipt; `Some(true)`: the seal confesses a flaw.
    pub sealed_confesses_flaw: Option<bool>,
    /// The calls its run's replay record holds; `None` with no record.
    pub calls: Option<u64>,
    pub scope: Option<MemberScope>,
    /// The try's executor, else the seat its run was born on; none adds none.
    pub model: Option<String>,
}

/// The host's measurements over a team's members.
#[derive(Debug, Clone, PartialEq)]
pub struct TeamRunObservations {
    pub sealed: u32,
    /// Members whose seal confesses a flaw; `None` unless every member is sealed.
    pub confessions: Option<u32>,
    /// `None` unless every member's run has a replay record.
    pub calls: Option<u64>,
    /// `None` unless every member's scope is closed and metered in the cap's unit; each scope counted once.
    pub spend: Option<f64>,
    /// The hard cap binding the lead's scope; `None` when unmetered.
    pub spend_cap: Option<f64>,
    /// Sorted, each once.
    pub models: Vec<String>,
}

/// Measures a team's members against the lead's cap `(unit, cap_units)`, `None` when the lead is unmetered.
#[allow(clippy::cast_precision_loss)]
#[must_use]
pub fn observe_team_run(members: &[MemberFacts], lead_cap: Option<(&str, u64)>) -> TeamRunObservations {
    let models: BTreeSet<&String> = members.iter().filter_map(|member| member.model.as_ref()).collect();
    let sealed = u32::try_from(members.iter().filter(|member| member.sealed_confesses_flaw.is_some()).count()).unwrap_or(u32::MAX);
    let flawed = u32::try_from(members.iter().filter(|member| member.sealed_confesses_flaw == Some(true)).count()).unwrap_or(u32::MAX);
    let all_sealed = !members.is_empty() && usize::try_from(sealed).is_ok_and(|n| n == members.len());
    let calls = members.iter().try_fold(0_u64, |sum, member| member.calls.map(|calls| sum.saturating_add(calls)));
    let spend = lead_cap.and_then(|(unit, _)| member_spend(members, unit));
    TeamRunObservations {
        sealed,
        confessions: all_sealed.then_some(flawed),
        calls: calls.filter(|_| !members.is_empty()),
        spend: spend.map(|units| units as f64),
        spend_cap: lead_cap.map(|(_, units)| units as f64),
        models: models.into_iter().cloned().collect(),
    }
}

/// The units the members' closed scopes spent, each scope once; `None` when a member is unmetered, open, or
/// metered in another unit, or there is no member.
fn member_spend(members: &[MemberFacts], unit: &str) -> Option<u64> {
    let mut seen = BTreeSet::new();
    let mut total = 0_u64;
    for member in members {
        let scope = member.scope.as_ref()?;
        if !seen.insert(scope.scope.as_str()) {
            continue;
        }
        if !scope.closed || scope.unit != unit {
            return None;
        }
        total = total.saturating_add(scope.spent_units);
    }
    (!members.is_empty()).then_some(total)
}

/// The tally of explicit choices by the lead and each member's current try, `(try, its choice)`, each try once:
/// `None` when a participant has no current try (`try` is `None`) or no choice; never zero or inherited.
#[must_use]
pub fn tally_choices(participants: &[(Option<&str>, Option<&str>)]) -> Option<BTreeMap<String, u32>> {
    let mut seen = BTreeSet::new();
    let mut tally = BTreeMap::new();
    for (current_try, choice) in participants {
        let current_try = (*current_try)?;
        if !seen.insert(current_try) {
            continue;
        }
        let choice = (*choice)?;
        *tally.entry(choice.to_owned()).or_insert(0_u32) += 1;
    }
    Some(tally)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(seal: Option<bool>, calls: Option<u64>, scope: &str, closed: bool, model: Option<&str>) -> MemberFacts {
        MemberFacts {
            sealed_confesses_flaw: seal,
            calls,
            scope: Some(MemberScope { scope: scope.into(), closed, unit: "tokens".into(), spent_units: 10 }),
            model: model.map(str::to_owned),
        }
    }

    #[test]
    fn a_measure_is_known_only_when_every_member_gives_it() {
        let full = [member(Some(true), Some(2), "s1", true, Some("m-b")), member(Some(false), Some(3), "s1", true, Some("m-a"))];
        let seen = observe_team_run(&full, Some(("tokens", 100)));
        assert_eq!((seen.sealed, seen.confessions, seen.calls, seen.spend, seen.spend_cap), (2, Some(1), Some(5), Some(10.0), Some(100.0)));
        assert_eq!(seen.models, vec!["m-a".to_owned(), "m-b".to_owned()]);
        let partial = [member(None, None, "s1", false, None), member(Some(false), Some(3), "s2", true, None)];
        let seen = observe_team_run(&partial, Some(("tokens", 100)));
        assert_eq!((seen.sealed, seen.confessions, seen.calls, seen.spend), (1, None, None, None));
        assert_eq!(observe_team_run(&full, Some(("gpu_seconds", 100))).spend, None);
        let none = observe_team_run(&[], None);
        assert_eq!((none.confessions, none.calls, none.spend, none.spend_cap), (None, None, None, None));
    }

    #[test]
    fn a_tally_is_unknown_when_a_participant_has_no_try_or_no_choice() {
        let tally = tally_choices(&[(Some("lead"), Some("b")), (Some("t1"), Some("a")), (Some("t1"), None), (Some("t2"), Some("b"))]).unwrap();
        assert_eq!(tally, BTreeMap::from([("a".to_owned(), 1), ("b".to_owned(), 2)]));
        assert_eq!(tally_choices(&[(Some("lead"), Some("a")), (None, Some("a"))]), None);
        assert_eq!(tally_choices(&[(Some("lead"), None)]), None);
    }
}
