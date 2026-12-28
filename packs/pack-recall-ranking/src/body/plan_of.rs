//! Which plan an ask runs by (`plan_of`), and what a plan is held to before anything is read.

use super::arms::own_words_hold;
use super::ask::{check_named, check_places};
use super::plan_versions::{Found, SHIPPED_PREFIX, find, of_entry};
use super::program_step::may_run_programs;
use super::{Keys, refused};
use crate::blocks;
use crate::effort_plan::Effort;
use crate::forms::{AskArgs, Reply, VersionNamed};
use crate::plan::{
    self, Decision, Leg, Next, NotRun, Plan, PlanAsked, PlanRan, PlanVersion, Process, Round,
};
use crate::{keys, words};
use core_pack_api::CoreCalls;
use core_pack_api::base::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

/// Who chooses the plan of an ask whose caller names none.
#[derive(Clone)]
pub(super) enum ChosenBy {
    /// `recall.effort.plans`, as it is in force for the act: of an ask, and of the search a loop starts with.
    Setting,
    /// The search a later step goes on from, whatever that Setting says by now. `None`: the effort's own plan made it.
    Search(Option<OfSetting>),
}

/// The plan held for later steps when the caller named none, including a shipped default.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(super) enum OfSetting {
    /// The version the search ran by.
    Ran(Id),
    /// The entry whose plan the asker was not given, and why: the effort's own answered.
    NotGiven(String, Name),
    /// The shipped plan the search ran by, which has no saved version.
    Shipped(String),
}

impl OfSetting {
    /// As the reply of that search tells it. `None`: the effort answered on its own.
    pub(super) fn told_by(reply: &Reply) -> Option<OfSetting> {
        if let Some(version) = reply.plan_version {
            return Some(OfSetting::Ran(version));
        }
        let told = reply.plan.as_ref()?;
        if let Some(why) = told.not_run.iter().find(|not_run| not_run.round == 0) {
            return Some(OfSetting::NotGiven(told.name.clone(), why.word.clone()));
        }
        plan::shipped(&told.name).map(|_| OfSetting::Shipped(told.name.clone()))
    }
}

/// The plan the caller of an ask handed in or named, where no vault has to keep it: written out in the call, or shipped.
pub(super) fn plan_handed_in(args: &AskArgs) -> Option<&Plan> {
    match args.plan.as_ref()? {
        PlanAsked::Written(plan) => Some(plan),
        PlanAsked::Shipped { name } => plan::shipped(name),
        PlanAsked::Saved { .. } => None,
    }
}

/// A plan to run, and what the reply is to say of it. No plan: the effort's own answers.
type Chosen<'a> = (Option<Cow<'a, Plan>>, Option<PlanRan>);

/// The plan an ask runs by: the one its caller hands in or names, else the one `chosen_by` says, else the one shipped for
/// an ask that reads by no vector ([`by_default`]), else the effort's own, of which the reply says nothing. What a caller
/// names and is not given is refused. A Setting stops nobody: where the asker is not given the plan it names, the effort's
/// own answers and the reply says which entry it was, and why.
pub(super) fn plan_of<'a>(
    view: &dyn View,
    core: &dyn CoreCalls,
    args: &'a AskArgs,
    (keys, effort): (&Keys, Effort),
    chosen_by: &ChosenBy,
) -> Result<Chosen<'a>, Refusal> {
    let (entry, found) = match (&args.plan, chosen_by) {
        (Some(PlanAsked::Saved { plan, version }), _) => {
            if let Some(number) = version {
                let why = format!(
                    "{number} is what people call a version by, and two may share it: name the version by its id, as `plan`"
                );
                return Err(refused(words::INPUT_REFUSED, why));
            }
            return find(view, core, *plan).and_then(saved);
        }
        (Some(asked), _) => {
            let plan = plan_handed_in(args).ok_or_else(|| {
                let (last, others) = plan::SHIPPED_NAMES.split_last().expect("shipped plans");
                let why = format!(
                    "{asked:?}: no plan is shipped under this name: {} and {last} are",
                    others.join(", ")
                );
                refused(words::INPUT_REFUSED, why)
            })?;
            return to_run(Cow::Borrowed(plan), None);
        }
        (None, ChosenBy::Setting) => match keys.saved_plan(effort) {
            Some(entry) if entry.starts_with(SHIPPED_PREFIX) => {
                let name = &entry[SHIPPED_PREFIX.len()..];
                return shipped_by_setting(name);
            }
            Some(entry) => (entry.to_owned(), of_entry(view, core, entry)),
            None => {
                let plan = by_default(core, args, effort).map(Cow::Borrowed);
                return plan.map_or(Ok((None, None)), |plan| to_run(plan, None));
            }
        },
        (None, ChosenBy::Search(Some(OfSetting::Shipped(name)))) => {
            return shipped_by_setting(name);
        }
        (None, ChosenBy::Search(Some(OfSetting::Ran(version)))) => {
            (version.to_hex(), find(view, core, *version))
        }
        (None, ChosenBy::Search(Some(OfSetting::NotGiven(entry, word)))) => {
            return Ok((None, Some(not_given(entry.clone(), word.clone()))));
        }
        (None, ChosenBy::Search(None)) => return Ok((None, None)),
    };
    let not_given = |refusal: Refusal| (None, Some(not_given(entry, refusal.word)));
    Ok(found.and_then(saved).unwrap_or_else(not_given))
}

/// The shipped plan that is the default of an ask ([`plan::without_vectors`]): where the caller hands in no vector and no
/// embedder is bound that could make one, and Code Mode is there for the asker, so that they could be given a plan with a
/// program in this one's place. `None`: the effort's own plan answers as ever.
fn by_default(core: &dyn CoreCalls, args: &AskArgs, effort: Effort) -> Option<&'static Plan> {
    let plan = plan::without_vectors(effort)?;
    let reads_by_a_vector = args.vector.is_some() || core.has_embedder();
    (!reads_by_a_vector && may_run_programs(core)).then_some(plan)
}

/// A shipped choice at search time or on a later step, independent of the saved-plan index.
fn shipped_by_setting(name: &str) -> Result<Chosen<'static>, Refusal> {
    let Some(plan) = plan::shipped(name) else {
        let entry = format!("{SHIPPED_PREFIX}{name}");
        return Ok((None, Some(not_given(entry, words::NO_SUCH_PLAN))));
    };
    to_run(Cow::Borrowed(plan), None)
}

/// A saved plan, held to what one handed in with the call is held to.
fn saved(found: Found) -> Result<Chosen<'static>, Refusal> {
    to_run(Cow::Owned(found.plan), Some(found.kept.version))
}

/// A plan that holds together, and what the reply says of it before a leg is made.
fn to_run(plan: Cow<'_, Plan>, version: Option<VersionNamed>) -> Result<Chosen<'_>, Refusal> {
    check_plan(&plan)?;
    let ran = PlanRan {
        name: plan.name.clone(),
        version: version.map(|named| PlanVersion {
            plan: named.plan,
            version: named.number,
            row: named.row,
        }),
        legs: Vec::new(),
        not_run: Vec::new(),
    };
    Ok((Some(plan), Some(ran)))
}

/// What a reply says of an entry of `recall.effort.plans` whose plan is not given to the asker.
fn not_given(entry: String, word: Name) -> PlanRan {
    let step = keys::EFFORT_PLANS.as_str().into();
    PlanRan {
        name: entry,
        version: None,
        legs: Vec::new(),
        not_run: vec![NotRun {
            round: 0,
            step,
            word,
        }],
    }
}

/// The legs a round names: its own, and those a fixed process there has the next round make.
pub(super) fn legs_of(round: &Round) -> impl Iterator<Item = &Leg> {
    let again = match &round.process {
        Process::Fixed(Decision {
            next: Next::Again { gather: Some(legs) },
            ..
        }) => legs.as_slice(),
        _ => &[],
    };
    round.gather.iter().chain(again)
}

/// Refuses a plan that does not hold together, with the round and the reason, before anything is read.
pub(super) fn check_plan(plan: &Plan) -> Result<(), Refusal> {
    let unfit = |why: String| {
        let why = format!("the plan {:?} does not hold together: {why}", plan.name);
        refused(words::PLAN_UNFIT, why)
    };
    plan.check().map_err(unfit)?;
    for (n, round) in (1..).zip(&plan.rounds) {
        if let Process::Block(block) = &round.process {
            blocks::check(block).map_err(|why| unfit(format!("round {n}: {why}")))?;
        }
        for leg in legs_of(round) {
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
