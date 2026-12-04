// PORTED FROM crates/oneiron/src/team/solo.rs @ fc850abbb26
//! FIX 11532: a solo run's receipt, in the SAME shape as a team run's, keyed by the run, so the readers of team
//! receipts (the payoff table, the choice folds, the planner's evidence) see solo rows with no change of theirs.
//! The rule self-gates: a receipt only for a run whose bound attribution carries the single `solo` role, or, where
//! nothing is bound, for an agent dispatch with no team that ran. Anywhere else it is a truthful no receipt: team
//! members, wrappers, other kinds and runs that never ran write nothing. Reading the run, its attribution, its seal,
//! its replay record and its scope is the spine's: this module takes their facts and answers the receipt's values.
//!
//! NOT ported: the walk of the retry chain for the run's first try (old `earliest_try_created_at`, at most 256
//! hops): the spine hands in `first_try_at`. The receipt's own contract check is the reader's form, not this one.

use crate::team_observations::MemberFacts;
use crate::team_shape::TeamShape;

/// The run's bound attribution, as the spine read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundAttribution {
    /// It carries the single `solo` role.
    pub solo: bool,
    pub project: Option<String>,
    pub type_node: String,
    /// Already `id@revision`.
    pub executor: String,
    pub decider: String,
}

/// The run's agent-dispatch input, when the run is an agent dispatch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DispatchInput {
    /// The dispatch names a team.
    pub team: bool,
    pub project: Option<String>,
    pub type_node: String,
    /// The target's agent definition; `None` for a workflow target with no agent actor.
    pub agent_def: Option<String>,
}

/// What the spine read of one finished run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoloRunFacts {
    /// The run's id, in lower-case hex.
    pub run_hex: String,
    /// A team start is bound to the run: it is a team's member, never solo.
    pub team_started: bool,
    pub attribution: Option<BoundAttribution>,
    pub dispatch: Option<DispatchInput>,
    /// The executor stamped the try or the try left a result.
    pub ran: bool,
    /// A receipt under this run's team reference already stands.
    pub receipt_stands: bool,
    /// Its seal, replay record, scope and the model its try loaded under (else the seat its run was born on).
    pub run: MemberFacts,
    /// The hard cap read at the run's scope, when it has one.
    pub cap_units: u64,
    /// When the run's first try was made (the spine walks the retries), and the close's time.
    pub first_try_at: u64,
    pub now: u64,
}

/// A solo run's receipt: the team receipt's values for a team of one.
#[derive(Debug, Clone, PartialEq)]
pub struct SoloReceipt {
    /// `solo:<run in hex>`.
    pub team_ref: String,
    pub project: Option<String>,
    pub type_node: String,
    /// Width one, pattern solo, its one role `solo`; no pattern skill, the converging axis, no campaign grid.
    pub shape: TeamShape,
    pub models: Vec<String>,
    /// The leader that decided.
    pub decided_by: String,
    /// The one sealed try's flaw count, 1 or 0; `None` with no seal.
    pub confessions: Option<u32>,
    /// What the run's scope spent once it closed; `None` while open or with no scope.
    pub spend: Option<f64>,
    /// The scope's hard cap; `None` with no scope.
    pub spend_cap: Option<f64>,
    pub elapsed_secs: u64,
    pub calls: Option<u64>,
    pub at: u64,
}

/// The receipt's one role.
pub const SOLO_ROLE: &str = "solo";

/// A solo run's dispatch names a workflow target with no agent actor: no leader to name (the old error). The
/// close logs it and goes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoAgentActor;

/// The receipt to write for one closed run (old `record_solo_receipt`), in the old order: a team's run, the solo
/// gate, a receipt that stands, then the receipt's values. `Ok(None)`: write nothing.
///
/// # Errors
///
/// [`NoAgentActor`], as the old file did.
#[allow(clippy::cast_precision_loss)]
pub fn solo_receipt(facts: &SoloRunFacts) -> Result<Option<SoloReceipt>, NoAgentActor> {
    if facts.team_started {
        return Ok(None);
    }
    let solo = match (&facts.attribution, &facts.dispatch) {
        (Some(bound), _) => bound.solo,
        (None, dispatch) => dispatch.as_ref().is_some_and(|input| !input.team && facts.ran),
    };
    if !solo || facts.receipt_stands {
        return Ok(None);
    }
    let (project, type_node, models, decided_by) = match (&facts.attribution, &facts.dispatch) {
        (Some(bound), _) => (bound.project.clone(), bound.type_node.clone(), vec![bound.executor.clone()], bound.decider.clone()),
        (None, Some(input)) => (input.project.clone(), input.type_node.clone(), facts.run.model.iter().cloned().collect(), input.agent_def.clone().ok_or(NoAgentActor)?),
        // Unreached: the gate passed with neither; writing nothing is the safe direction, as the old file did.
        (None, None) => return Ok(None),
    };
    let scope = facts.run.scope.as_ref();
    Ok(Some(SoloReceipt {
        team_ref: format!("solo:{}", facts.run_hex),
        project,
        type_node,
        shape: TeamShape::SOLO,
        models,
        decided_by,
        confessions: facts.run.sealed_confesses_flaw.map(u32::from),
        spend: scope.filter(|scope| scope.closed).map(|scope| scope.spent_units as f64),
        spend_cap: scope.map(|_| facts.cap_units as f64),
        elapsed_secs: facts.now.saturating_sub(facts.first_try_at),
        calls: facts.run.calls,
        at: facts.now,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::team_observations::MemberScope;

    fn dispatch_facts() -> SoloRunFacts {
        SoloRunFacts {
            run_hex: "0a1b".into(),
            team_started: false,
            attribution: None,
            dispatch: Some(DispatchInput { team: false, project: Some("project-1".into()), type_node: "type-review".into(), agent_def: Some("def-a".into()) }),
            ran: true,
            receipt_stands: false,
            run: MemberFacts { sealed_confesses_flaw: Some(true), calls: Some(4), scope: Some(MemberScope { scope: "scope-1".into(), closed: true, unit: "tokens".into(), spent_units: 120 }), model: Some("model-a@3".into()) },
            cap_units: 500,
            first_try_at: 100,
            now: 160,
        }
    }

    #[test]
    fn a_dispatch_with_no_team_that_ran_gets_one_receipt_of_a_team_of_one_with_its_measures() {
        let receipt = solo_receipt(&dispatch_facts()).unwrap().unwrap();
        assert_eq!(receipt.team_ref, "solo:0a1b");
        assert_eq!(receipt.shape, TeamShape::SOLO);
        assert_eq!((receipt.project.as_deref(), receipt.type_node.as_str(), receipt.decided_by.as_str()), (Some("project-1"), "type-review", "def-a"));
        assert_eq!(receipt.models, vec!["model-a@3".to_owned()]);
        assert_eq!((receipt.confessions, receipt.calls, receipt.spend, receipt.spend_cap), (Some(1), Some(4), Some(120.0), Some(500.0)));
        assert_eq!((receipt.elapsed_secs, receipt.at), (60, 160));
    }

    #[test]
    fn a_bound_solo_attribution_names_the_receipt_and_a_bound_one_that_is_not_solo_writes_nothing() {
        let mut facts = dispatch_facts();
        facts.ran = false;
        facts.attribution = Some(BoundAttribution { solo: true, project: None, type_node: "type-bound".into(), executor: "model-b@1".into(), decider: "leader-1".into() });
        let receipt = solo_receipt(&facts).unwrap().unwrap();
        assert_eq!((receipt.project, receipt.type_node.as_str(), receipt.decided_by.as_str()), (None, "type-bound", "leader-1"));
        assert_eq!(receipt.models, vec!["model-b@1".to_owned()]);
        facts.attribution.as_mut().unwrap().solo = false;
        assert_eq!(solo_receipt(&facts), Ok(None), "a bound attribution decides even when the dispatch would pass");
    }

    #[test]
    fn a_teams_run_a_dispatch_with_a_team_one_that_never_ran_one_that_has_its_receipt_and_another_kind_write_nothing_and_a_workflow_with_no_actor_is_refused() {
        let cases: [fn(&mut SoloRunFacts); 5] = [
            |facts| facts.team_started = true,
            |facts| facts.dispatch.as_mut().unwrap().team = true,
            |facts| facts.ran = false,
            |facts| facts.receipt_stands = true,
            |facts| facts.dispatch = None,
        ];
        for case in cases {
            let mut facts = dispatch_facts();
            case(&mut facts);
            assert_eq!(solo_receipt(&facts), Ok(None));
        }
        let mut workflow = dispatch_facts();
        workflow.dispatch.as_mut().unwrap().agent_def = None;
        assert_eq!(solo_receipt(&workflow), Err(NoAgentActor));
        workflow.team_started = true;
        assert_eq!(solo_receipt(&workflow), Ok(None), "a team's run is let go before the actor is looked for");
    }

    #[test]
    fn an_open_scope_states_its_cap_but_no_spend_and_what_was_not_measured_is_none_never_zero() {
        let mut facts = dispatch_facts();
        facts.run.scope.as_mut().unwrap().closed = false;
        facts.run.sealed_confesses_flaw = Some(false);
        let receipt = solo_receipt(&facts).unwrap().unwrap();
        assert_eq!((receipt.spend, receipt.spend_cap, receipt.confessions), (None, Some(500.0), Some(0)));
        facts.run = MemberFacts { sealed_confesses_flaw: None, calls: None, scope: None, model: None };
        facts.now = 50;
        let receipt = solo_receipt(&facts).unwrap().unwrap();
        assert_eq!((receipt.spend, receipt.spend_cap, receipt.confessions, receipt.calls), (None, None, None, None));
        assert!(receipt.models.is_empty(), "an unknown model is no model, never a refusal (FIX 10192)");
        assert_eq!(receipt.elapsed_secs, 0, "a first try after the close counts no time");
    }
}
