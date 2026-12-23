//! Which plan an ask runs by (`plan_of`), and what a plan its caller wrote is held to before anything is read.

use super::ask::{PLACES_AT_MOST, check_named, over};
use super::refused;
use super::run_plan::LINKS;
use crate::effort_plan::Effort;
use crate::forms::{AskArgs, Read};
use crate::plan::{self, Decision, Leg, Next, Plan, PlanAsked, PlanRan, Process};
use crate::{arms, words};
use core_pack_api::base::register::{Name, Refusal};

/// The plan an ask runs by, and what the reply is to say of it: the plan its caller handed in, or the effort's own, of
/// which the reply says nothing. A saved plan, and a Setting that names one, are chosen here once a vault keeps plans.
pub(super) fn plan_of(args: &AskArgs, effort: Effort) -> Result<(&Plan, Option<PlanRan>), Refusal> {
    let plan = match &args.plan {
        None => return Ok((plan::of_effort(effort), None)),
        Some(PlanAsked::Written(plan)) => plan,
        Some(PlanAsked::Saved { .. }) => {
            let why = "no vault keeps plans yet: write the plan out in the call (`Written`)";
            return Err(refused(words::INPUT_REFUSED, why));
        }
    };
    check_plan(plan)?;
    let ran = PlanRan {
        name: plan.name.clone(),
        version: None,
        legs: Vec::new(),
        not_run: Vec::new(),
    };
    Ok((plan, Some(ran)))
}

/// Refuses a plan that does not hold together, with the round and the reason, before anything is read. Its legs stand
/// under the ceilings an ask stands under.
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
            let question = leg.question.as_deref().unwrap_or_default();
            check_named(question, &leg.kinds, &leg.seeds)?;
            if leg.inside.len() > PLACES_AT_MOST {
                return over("the places named", PLACES_AT_MOST);
            }
            own_words_hold(leg)
                .map_err(|why| unfit(format!("round {n}: the leg {}: {why}", leg.name())))?;
        }
    }
    Ok(())
}

/// This body's reads, by the name a leg calls each. Any other name is another pack's read, which no plan reaches yet.
pub(super) fn own_read(name: &Name) -> Option<Read> {
    let own = [
        (arms::WORDS, Read::Words),
        (arms::VECTOR, Read::Vector),
        (arms::TIME, Read::Time),
        (arms::WALK, Read::Walk),
    ];
    own.into_iter()
        .find_map(|(arm, read)| (arm == *name).then_some(read))
}

/// Whether what a leg says in words only its read understands (`Leg::with`) is understood, where the read is this
/// body's own: the walk reads `links`, a whole number, and no other read has a word of its own.
fn own_words_hold(leg: &Leg) -> Result<(), String> {
    let Some(read) = own_read(&leg.read) else {
        return Ok(());
    };
    for (word, value) in &leg.with {
        if read != Read::Walk || word != LINKS {
            return Err(format!("{} understands no word {word:?}", leg.read));
        }
        if value.parse::<u32>().is_err() {
            return Err(format!("{LINKS} is a whole number, not {value:?}"));
        }
    }
    Ok(())
}
