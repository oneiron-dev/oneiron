//! Which of two plans answers better: `recall.question.put`, by which somebody keeps the questions that are to show it,
//! and the three entries by which the pack `experiment` takes, runs and compares the versions of a saved plan (its port
//! `experiment.target`; the campaign, the cases and the verdict are its own).
//!
//! A kept question is a record written from the rows that bear on it: it goes when one of them goes, and is given to
//! nobody who is not given them all. Those rows are all a right answer holds, and fixed code here measures an answer by
//! them. A plan, and a program in it, is handed the words of the question and nothing of the rows. No entry puts a
//! version in use: the Setting `recall.effort.plans` does.

use super::ask::{SEEDS_AT_MOST, ask, check_named, over};
use super::plan_of::legs_of;
use super::plan_versions::{Found, answer, find, no_such_plan, of_hash, put_own};
use super::refused;
use super::step::reference_of;
use crate::declaration::{declaration, question_kind};
use crate::effort_plan::Effort;
use crate::forms::{AskArgs, QuestionKept, QuestionPutArgs, Reply, Why, axes};
use crate::plan::{NotRun, Plan, PlanAsked};
use crate::{kinds, words};
use core_pack_api::base::Id;
use core_pack_api::base::fingerprint::file_hash;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{RecordBody, SourcesOf, TABLE_RECORD};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls, SettingsInForce};
use forms_experiment_loop::{
    CompareBytes, CompareRequest, Made, MakeRequest, Ran, RunMeasure, RunRequest,
};
use std::borrow::Cow;
use std::collections::BTreeSet;

/// `recall.question.put`. A row that is not given here is refused: the question would be given to nobody.
pub(super) fn keep_question(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: QuestionPutArgs,
) -> Result<Answer, Refusal> {
    let QuestionPutArgs { question, rows } = args;
    check_named(&question, &[], &[])?;
    if rows.len() > SEEDS_AT_MOST {
        return over("the rows named", SEEDS_AT_MOST);
    }
    if question.trim().is_empty() || rows.is_empty() {
        let why = "a kept question asks something and names the rows that bear on it";
        return Err(refused(words::INPUT_REFUSED, why));
    }
    let given = |row: &RowKey| core.memory().read_row(view, row).is_some();
    if let Some(row) = rows.iter().find(|row| !given(row)) {
        let why = format!(
            "{} is no row of Memory that is given here: never written, erased or not shown",
            reference_of(row)
        );
        return Err(refused(words::INPUT_REFUSED, why));
    }
    let (kind, origin) = (question_kind(kinds::QUESTION), of_this_act(cx));
    let (question, batch) = put_own(cx, view, core, &kind, question, rows, origin)?;
    answer(&QuestionKept { question }, batch)
}

/// What a record that each act writes anew is made from.
fn of_this_act(cx: &ActContext) -> Vec<u8> {
    cx.act.to_stored().to_vec()
}

/// The version of a saved plan whose record `row` is.
fn version_at(view: &dyn View, core: &dyn CoreCalls, row: &RowKey) -> Result<Found, Refusal> {
    let id = Id::from_stored(&row.key).filter(|_| row.table == TABLE_RECORD);
    let found = id.map(|id| find(view, core, id)).transpose()?;
    let found = found.filter(|found| found.kept.version.row == *row);
    found.ok_or_else(|| no_such_plan(&reference_of(row)))
}

/// The plan a campaign is over. It names the record of the plan's first version, of which a plan has one.
fn plan_named(view: &dyn View, core: &dyn CoreCalls, thing: &RowKey) -> Result<Id, Refusal> {
    let version = version_at(view, core, thing)?.kept.version;
    if version.number != 1 {
        let why =
            "a campaign over a plan names the record of the plan's first version as its thing";
        return Err(refused(words::NO_SUCH_PLAN, why));
    }
    Ok(version.plan)
}

/// `recall.plan.make`: the candidate is the version whose record the fork names as its change. None is made here.
pub(super) fn make(
    view: &dyn View,
    core: &dyn CoreCalls,
    request: &MakeRequest,
) -> Result<Answer, Refusal> {
    let plan = plan_named(view, core, &request.thing)?;
    let named = request.change.as_ref();
    let named = named.map(|row| version_at(view, core, row)).transpose()?;
    let version = named.map(|found| found.kept.version);
    let version = version.filter(|version| version.plan == plan);
    let version = version.ok_or_else(|| {
        let why = "name as the change the record of a version recall.plan.save kept of this plan";
        refused(words::NO_SUCH_PLAN, why)
    })?;
    let made = Made {
        hash: version.hash,
        version: version.row,
    };
    answer(&made, Batch::new())
}

/// `recall.plan.compare`: two versions are the same where their texts are.
pub(super) fn compare(
    view: &dyn View,
    core: &dyn CoreCalls,
    request: &CompareRequest,
) -> Result<Answer, Refusal> {
    let plan = plan_named(view, core, &request.thing)?;
    let version = of_hash(view, core, plan, &request.version)?;
    let bytes = version.text.into_bytes();
    answer(&CompareBytes { bytes }, Batch::new())
}

/// `recall.plan.run`: one version asked one kept question, as an ask of medium effort is where the question is kept.
/// What it served is kept as a record written from the question, the keys of the rows, and is measured.
pub(super) fn run(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    request: &RunRequest,
) -> Result<Answer, Refusal> {
    let plan = plan_named(view, core, &request.thing)?;
    let plan = of_hash(view, core, plan, &request.version)?.plan;
    let case = kept_question(view, core, &request.case)?;
    let at = at_place(cx, core, case.place)?;
    let args = AskArgs {
        question: case.question,
        effort: Some(Effort::Medium.name().into()),
        plan: Some(PlanAsked::Written(plan.clone())),
        ..AskArgs::default()
    };
    let began = core.act_spent_micros();
    let reply = ask(&at, view, core, &args, None)?;
    let ended = core.act_spent_micros();
    let served = Whole::of(reply, &plan)?;
    let mut measures = vec![served.found(&case.rows)];
    // A core that measures no time of an act says nothing of its speed, and a verdict by that axis is unknown.
    if let (Ok(began), Ok(ended)) = (began, ended) {
        let ms = ended.saturating_sub(began) / 1_000;
        measures.push(measure(axes::SPEED, 100, ms.saturating_add(100)));
    }
    let text: Vec<String> = served.0.iter().map(reference_of).collect();
    let text = text.join("\n");
    let digest = file_hash(text.as_bytes());
    let (kind, origin) = (question_kind(kinds::QUESTION_ANSWER), of_this_act(cx));
    let from = vec![request.case.clone()];
    let (output, batch) = put_own(cx, view, core, &kind, text, from, origin)?;
    let ran = Ran {
        output,
        digest,
        measures,
    };
    answer(&ran, batch)
}

/// A kept question as a run is given it, with the rows that bear on it.
struct Case {
    place: Place,
    question: String,
    rows: SourcesOf,
}

fn kept_question(view: &dyn View, core: &dyn CoreCalls, case: &RowKey) -> Result<Case, Refusal> {
    let read = || {
        let row = core.memory().read_row(view, case)?;
        let body = row.read::<RecordBody>();
        let question = body.filter(|_| row.kind == kinds::QUESTION)?.text;
        let rows = core.memory().sources_of(view, case)?;
        let place = row.place;
        Some(Case {
            place,
            question,
            rows,
        })
    };
    read().ok_or_else(|| {
        let why = format!(
            "{} is no question recall.question.put kept that is given here",
            reference_of(case)
        );
        refused(words::INPUT_REFUSED, why)
    })
}

/// The act as an ask at `place` would be: under the Settings in force there. The core reads them for no place outside
/// the act's own.
fn at_place<'a>(
    cx: &'a ActContext,
    core: &dyn CoreCalls,
    place: Place,
) -> Result<Cow<'a, ActContext>, Refusal> {
    if place == cx.place {
        return Ok(Cow::Borrowed(cx));
    }
    let mut settings = SettingsInForce::new();
    for key in declaration().keys {
        let value = core.setting_at(&key.name, &place)?;
        settings.insert(key.name, value);
    }
    Ok(Cow::Owned(ActContext {
        place,
        settings,
        ..cx.clone()
    }))
}

/// The rows a plan served for a question, best first, EVERY STEP OF IT RUN. A measure is taken of nothing else, so none
/// is ever taken of half a plan.
struct Whole(Vec<RowKey>);

/// What a reply says of a step that ran all the same: it found no row that holds the question to the letter, or it
/// named a part of a row that is none, and only the part was left out.
const OF_A_STEP_THAT_RAN: [Name; 2] = [words::NO_EXACT_HIT, words::SPAN_UNFIT];

impl Whole {
    /// `Err`: a step of `plan` did not run. The refusal names it with its word.
    fn of(reply: Reply, plan: &Plan) -> Result<Whole, Refusal> {
        let missing = match &reply.plan {
            // The reader's budget is `none`.
            None => Some(format!("no search was made ({})", words::SKIPPED)),
            Some(ran) => {
                let mut steps = ran.not_run.iter();
                let step = steps.find(|step| !OF_A_STEP_THAT_RAN.contains(&step.word));
                step.map(|step| not_run(step, plan))
            }
        };
        let not_started = |why: &Why| match why {
            Why::StageNotStarted { stage, why } => Some(format!("{stage:?} did not ({why})")),
            _ => None,
        };
        let missing = missing.or_else(|| reply.why.iter().find_map(not_started));
        if let Some(missing) = missing {
            let why = format!("a version is measured only where every step of it ran: {missing}");
            return Err(refused(words::STEP_NOT_RUN, why));
        }
        let rows = reply.rows.into_iter().map(|row| row.key);
        Ok(Whole(rows.collect()))
    }

    /// The share of the rows that bear on the question.
    fn found(&self, bearing: &SourcesOf) -> RunMeasure {
        let served: BTreeSet<&RowKey> = self.0.iter().collect();
        let found = bearing.shown.iter().filter(|row| served.contains(row));
        let all = bearing.shown.len() + bearing.not_shown;
        measure(axes::FOUND, found.count() as u64, all as u64)
    }
}

/// A step that did not run, with its word. Of a leg with a name of its own the read is named too: that is what an Owner
/// gives.
fn not_run(step: &NotRun, plan: &Plan) -> String {
    let NotRun { round, step, word } = step;
    let legs = plan.rounds.iter().flat_map(legs_of);
    let of_that_name = legs.filter(|leg| !leg.named.is_empty() && leg.named == *step);
    let reads = BTreeSet::from_iter(of_that_name.map(|leg| format!(" ({})", leg.read)));
    let read = String::from_iter(reads);
    format!("in round {round} the step {step:?}{read} did not ({word})")
}

/// An axis in parts of a million.
fn measure(axis: &str, part: u64, whole: u64) -> RunMeasure {
    let value = 1_000_000 * part / whole.max(1);
    RunMeasure {
        axis: axis.into(),
        value: value as u32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::ModelStage;
    use crate::plan::{PlanRan, of_effort};

    /// What a plan found out of the rows is no step left out. A step that was refused or failed is one, and so are a
    /// model stage nobody started and a search nobody made.
    #[test]
    fn a_reply_is_measured_only_where_every_step_of_its_plan_ran() {
        let plan = of_effort(Effort::Medium);
        let of = |word: Option<Name>, why: Vec<Why>| {
            let (round, step) = (1, "process".to_owned());
            let ran = PlanRan {
                name: plan.name.clone(),
                version: None,
                legs: Vec::new(),
                not_run: Vec::from_iter(word.map(|word| NotRun { round, step, word })),
            };
            Reply {
                plan: Some(ran),
                why,
                ..Reply::default()
            }
        };
        let measured = |reply| Whole::of(reply, plan).is_ok();
        for word in [None, Some(words::NO_EXACT_HIT), Some(words::SPAN_UNFIT)] {
            assert!(measured(of(word.clone(), Vec::new())), "{word:?}");
        }
        assert!(!measured(of(Some(words::PLAN_UNFIT), Vec::new())));
        let rerank = Why::StageNotStarted {
            stage: ModelStage::Rerank,
            why: "G41".into(),
        };
        assert!(!measured(of(None, vec![rerank])));
        assert!(!measured(Reply::default()));
    }
}
