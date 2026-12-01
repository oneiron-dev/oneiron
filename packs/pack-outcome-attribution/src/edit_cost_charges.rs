// PORTED FROM crates/oneiron/src/edit_distance/attribution/cells.rs @ fc850abbb26
//! What one judged amendment lands on the edit-cost cells: each share that charges someone lands on that subject's
//! cell with its share as the weight; the agent's own cell and the skill's cell at the drafting executor also count
//! the outcome, with no weight, where no share charges them. A planner over plain values: the cells and the writes
//! are the spine's.

use crate::labels::{Charged, LabelShare, OutcomeLabel};

/// Whose execution a cell measures: an agent is its own executor; a skill is measured at the executor that drafted.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum CellExecutor<Id> {
    Itself(Id),
    Drafter(String),
}

/// One edit-cost cell of a judgment's place: its subject, its executor, and whether it is kept by the judgment's
/// type of task (the agent's own count is not).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct EditCostCell<Id> {
    pub subject: Id,
    pub executor: CellExecutor<Id>,
    pub by_task_type: bool,
}

/// How a piece of work was settled, as a cell records it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditOutcome {
    Amended,
    Rejected,
}

impl EditOutcome {
    /// The outcome's word.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Amended => "amended",
            Self::Rejected => "rejected",
        }
    }
}

/// One landing: a weighed observation of the edit mass (`Some(weight)`), or a count of the outcome alone (`None`).
#[derive(Debug, Clone, PartialEq)]
pub struct CellLanding<Id> {
    pub cell: EditCostCell<Id>,
    pub weight: Option<f64>,
}

/// The landings of one judgment, in the split's order and then the agent's and the skill's counts. `executor_key`
/// is the judgment's frozen stamp or the unknown key (FIX 9812). A discovery, the surroundings, a changed
/// preference and an unclear share charge no cell; a share of zero charges nothing.
#[must_use]
pub fn edit_cost_landings<Id: Ord + Copy>(
    shares: &[(LabelShare, Option<Id>)],
    agent: Option<Id>,
    skill: Option<Id>,
    executor_key: &str,
) -> Vec<CellLanding<Id>> {
    let mut landings: Vec<CellLanding<Id>> = shares
        .iter()
        .filter(|(share, _)| share.share > 0.0 && share.label.charges_edit_cost())
        .filter_map(|(share, subject)| {
            let subject = (*subject)?;
            let executor = match share.label.charged() {
                Charged::Agent => CellExecutor::Itself(subject),
                Charged::Skill if share.label == OutcomeLabel::SkillDefect => CellExecutor::Drafter(executor_key.to_owned()),
                Charged::Skill | Charged::Nobody => return None,
            };
            Some(CellLanding {
                cell: EditCostCell { subject, executor, by_task_type: true },
                weight: Some(f64::from(share.share)),
            })
        })
        .collect();
    let counted = [
        agent.map(|agent| EditCostCell { subject: agent, executor: CellExecutor::Itself(agent), by_task_type: false }),
        skill.map(|skill| EditCostCell {
            subject: skill,
            executor: CellExecutor::Drafter(executor_key.to_owned()),
            by_task_type: true,
        }),
    ];
    for cell in counted.into_iter().flatten() {
        if !landings.iter().any(|landing| landing.cell == cell) {
            landings.push(CellLanding { cell, weight: None });
        }
    }
    landings
}

/// Whether a judgment's shares charge `subject` any weight.
#[must_use]
pub fn charges_subject<Id: Ord + Copy>(shares: &[(LabelShare, Option<Id>)], subject: Id, executor_key: &str) -> bool {
    edit_cost_landings(shares, None, None, executor_key)
        .iter()
        .any(|landing| landing.cell.subject == subject && landing.weight.is_some())
}

/// The outcome a judged piece of work records: rejected, or amended (FIX 7823: a rejection is judged too).
#[must_use]
pub const fn edit_outcome(rejected: bool) -> EditOutcome {
    if rejected { EditOutcome::Rejected } else { EditOutcome::Amended }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn share(label: OutcomeLabel, share: f32) -> LabelShare {
        LabelShare { label, share }
    }

    #[test]
    fn a_share_lands_on_its_own_subject_and_the_counts_fill_the_rest() {
        let (agent, skill) = (1u8, 2u8);
        let shares = [
            (share(OutcomeLabel::SkillDefect, 0.5), Some(skill)),
            (share(OutcomeLabel::ExecutionLapse, 0.25), Some(agent)),
            (share(OutcomeLabel::Discovery, 0.25), Some(skill)),
        ];
        let landings = edit_cost_landings(&shares, Some(agent), Some(skill), "drafter@1");
        let skill_cell = EditCostCell { subject: skill, executor: CellExecutor::Drafter("drafter@1".into()), by_task_type: true };
        let agent_cell = EditCostCell { subject: agent, executor: CellExecutor::Itself(agent), by_task_type: true };
        let agent_count = EditCostCell { by_task_type: false, ..agent_cell.clone() };
        assert_eq!(
            landings,
            vec![
                CellLanding { cell: skill_cell, weight: Some(0.5) },
                CellLanding { cell: agent_cell, weight: Some(0.25) },
                CellLanding { cell: agent_count, weight: None },
            ]
        );
        assert!(charges_subject(&shares, agent, "drafter@1"));
        assert!(!charges_subject(&[(share(OutcomeLabel::Discovery, 1.0), Some(skill))], skill, "drafter@1"));
    }

    /// FIX 7823: a rejection is judged like an amendment, and an outcome that charges no one still counts.
    #[test]
    fn fix_7823_a_rejection_records_its_outcome_and_a_preference_charges_no_cell() {
        assert_eq!(edit_outcome(true).word(), "rejected");
        assert_eq!(edit_outcome(false).word(), "amended");
        let landings = edit_cost_landings(&[(share(OutcomeLabel::PreferenceShift, 1.0), None)], Some(1u8), None, "unknown");
        assert_eq!(landings.len(), 1);
        assert_eq!(landings[0].weight, None);
    }
}
