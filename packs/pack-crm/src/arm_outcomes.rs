// PORTED FROM crates/oneiron/src/campaign/enrollment/copy_arms.rs @ fc850abbb26
//! A campaign's copy arms (review, then send, with A/B arms: the owner, 15 Oct 2026): a step may carry an arm
//! label, each member's send records the arm it carried, and the campaign's outcome splits by arm. Which arms, which
//! members and when to stop are the campaign's own content: the author assigns arms by step and nothing splits
//! members. The measure is the stage ladder: a member with a live stage was moved by a reply or later evidence.

use std::collections::BTreeMap;

use core_pack_api::base::Id;

/// The arm one member's latest arm-tagged send carried.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArmSend {
    pub arm: String,
    pub program: Id,
    pub step: Id,
}

/// The row a send of `step` (with its `arm`, if any) records: `None` when the step carries no arm, or when the
/// member's row already says the same (a second try writes nothing new).
pub fn arm_send_to_record(stored: Option<&ArmSend>, arm: Option<&str>, program: Id, step: Id) -> Option<ArmSend> {
    let row = ArmSend { arm: arm?.to_owned(), program, step };
    (stored != Some(&row)).then_some(row)
}

/// One arm's outcome on a campaign.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ArmOutcome {
    pub arm: String,
    /// Members whose send carried this arm.
    pub members: u64,
    /// Of those, members with a live stage on the campaign.
    pub advanced: u64,
    /// Those advanced members by their live stage.
    pub stages: BTreeMap<String, u64>,
}

/// The outcome of each arm, in arm order, from one row per member: the arm its send carried and its live stage.
pub fn arm_outcomes<'a>(members: impl IntoIterator<Item = (&'a str, Option<&'a str>)>) -> Vec<ArmOutcome> {
    let mut outcomes: BTreeMap<&str, ArmOutcome> = BTreeMap::new();
    for (arm, stage) in members {
        let outcome = outcomes.entry(arm).or_insert_with(|| ArmOutcome { arm: arm.to_owned(), ..ArmOutcome::default() });
        outcome.members += 1;
        if let Some(stage) = stage {
            outcome.advanced += 1;
            *outcome.stages.entry(stage.to_owned()).or_insert(0) += 1;
        }
    }
    outcomes.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::Purpose;

    const TEST: Purpose = Purpose::new("crm.test");

    fn id(n: u8) -> Id {
        Id::of(TEST, &[&[n]])
    }

    #[test]
    fn each_arm_counts_its_members_and_those_a_stage_moved() {
        let rows = [("model", Some("replied")), ("human", None), ("model", None), ("model", Some("replied")), ("human", Some("call_held"))];
        let outcomes = arm_outcomes(rows);
        assert_eq!(outcomes.iter().map(|o| (o.arm.as_str(), o.members, o.advanced)).collect::<Vec<_>>(), vec![("human", 2, 1), ("model", 3, 2)]);
        assert_eq!(outcomes[1].stages.get("replied"), Some(&2));
    }

    #[test]
    fn a_send_records_its_arm_once_and_a_step_with_no_arm_records_nothing() {
        let row = arm_send_to_record(None, Some("model"), id(1), id(2)).unwrap();
        assert_eq!(arm_send_to_record(Some(&row), Some("model"), id(1), id(2)), None);
        assert!(arm_send_to_record(Some(&row), Some("model"), id(1), id(3)).is_some());
        assert_eq!(arm_send_to_record(None, None, id(1), id(2)), None);
    }
}
