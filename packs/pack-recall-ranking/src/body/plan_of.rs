//! Which plan an ask runs by (`plan_of`), and what a plan its caller handed in is held to before anything is read.

use super::arms::own_words_hold;
use super::ask::{check_named, check_places};
use super::refused;
use crate::effort_plan::Effort;
use crate::forms::AskArgs;
use crate::plan::{self, Decision, Leg, Next, Plan, PlanAsked, PlanRan, Process};
use crate::words;
use core_pack_api::base::register::Refusal;

/// The plan the caller of an ask handed in or named, where there is one of it here.
pub(super) fn plan_handed_in(args: &AskArgs) -> Option<&Plan> {
    match args.plan.as_ref()? {
        PlanAsked::Written(plan) => Some(plan),
        PlanAsked::Shipped { name } => plan::shipped(name),
        PlanAsked::Saved { .. } => None,
    }
}

/// The plan an ask runs by, and what the reply is to say of it: the plan its caller handed in or named, or the effort's
/// own, of which the reply says nothing. A saved plan, and a Setting that names one, are chosen here once a vault keeps
/// plans.
pub(super) fn plan_of(args: &AskArgs, effort: Effort) -> Result<(&Plan, Option<PlanRan>), Refusal> {
    let Some(asked) = &args.plan else {
        return Ok((plan::of_effort(effort), None));
    };
    let plan = plan_handed_in(args).ok_or_else(|| {
        let why = match asked {
            PlanAsked::Shipped { name } => {
                format!("no plan is shipped under the name {name:?}: exact is one")
            }
            _ => "no vault keeps plans yet: write the plan out in the call (`Written`)".into(),
        };
        refused(words::INPUT_REFUSED, why)
    })?;
    check_plan(plan)?;
    let ran = PlanRan {
        name: plan.name.clone(),
        version: None,
        legs: Vec::new(),
        not_run: Vec::new(),
    };
    Ok((plan, Some(ran)))
}

/// Refuses a plan that does not hold together, with the round and the reason, before anything is read.
fn check_plan(plan: &Plan) -> Result<(), Refusal> {
    let unfit = |why: String| {
        let why = format!("the plan {:?} does not hold together: {why}", plan.name);
        refused(words::PLAN_UNFIT, why)
    };
    plan.check().map_err(unfit)?;
    for (n, round) in (1..).zip(&plan.rounds) {
        let again = match &round.process {
            Process::Fixed(Decision {
                next: Next::Again { gather: Some(legs) },
                ..
            }) => legs.as_slice(),
            _ => &[],
        };
        for leg in round.gather.iter().chain(again) {
            check_leg(leg).map_err(|refusal| {
                if refusal.word != words::PLAN_UNFIT {
                    return refusal;
                }
                unfit(format!("round {n}: {}", refusal.why))
            })?;
        }
    }
    Ok(())
}

/// What a leg is held to before it is made, whoever asked for it: the ceilings an ask stands under, and the words only its
/// read understands.
pub(super) fn check_leg(leg: &Leg) -> Result<(), Refusal> {
    let question = leg.question.as_deref().unwrap_or_default();
    check_named(question, &leg.kinds, &leg.seeds)?;
    check_places(&leg.inside)?;
    own_words_hold(leg).map_err(|why| {
        let why = format!("the leg {}: {why}", leg.name());
        refused(words::PLAN_UNFIT, why)
    })
}
