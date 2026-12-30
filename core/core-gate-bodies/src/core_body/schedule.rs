//! Schedule's verbs (DESIGN.md 3.14; step 3, 1.12; "What a bare node can do", item 8: "Keep what is
//! due, fire it once on one machine"): read what is due on this copy, and ask for a run now.
//!
//! Firing is not a verb: `tick` starts a due row and claims it as a Run (Schedule's `start`, Run's
//! claim, then `call`). A person asks for a run now with Schedule's own move; it makes the row due,
//! and the firing that follows is judged under the armer's power as any other.
//!
//! Need G22: a person arms and disarms a job its pack declares `ArmBy::Power`, while they hold that power where the
//! job fires (`schedule.arm`, `schedule.disarm`). The row keeps the armer; each firing asks again that the armer
//! holds it, and the firing is the pack's act under the pack's own Grant, never under the armer's other powers.
//!
//! The one stated exception: a job its pack declares as running its armer's program (`runs_armers_program`) fires
//! that pinned program as the armer, through the code-mode door with nobody present, reading the armer's Grants at
//! the firing. Only that program runs as the armer; the pack's own code at that firing (its rows, its wake) stays
//! the pack's act under the pack's own Grant alone, and every other job fires under its pack's own Grant only.

use super::{answer, args, inside_act_place, read_answer};
use crate::types::{CoreAnswer, CoreFacts, CoreVerb};
use core_checkin::classes;
use core_base::fingerprint::Id;
use core_decls::grant::powers;
use core_pack_api::{ActContext, PlaceFrom, Undo, VerbDecl};
use core_base::register::{Name, Refusal};
use core_decls::schedule::{JobDecl, JobPlace};
use core_schedule::{DueKey, ThisCopy, Verdict};
use core_rows::scope::{Moment, Place};
use core_rows::store::View;
use serde::{Deserialize, Serialize};

/// The effect of a change of a due row.
pub const EFFECT_DUE: Name = Name::new("schedule.due");

pub const READ_DUE: Name = Name::new("schedule.read_due");
pub const RUN_NOW: Name = Name::new("schedule.run_now");
/// Need G22: a person arms a job of a pack's, under the power the job names in `ArmBy::Power`.
pub const ARM: Name = Name::new("schedule.arm");
/// Need G22: the holder of that same power ends an arming at the act's place.
pub const DISARM: Name = Name::new("schedule.disarm");
const F_ARMING: Name = Name::new("schedule.arming");
/// The shortest period of a cadence a person arms a job with (`schedule.arm`): one second.
pub const SHORTEST_PERIOD_A_PERSON_ARMS_MS: u64 = 1_000;

const F_NOTHING: Name = Name::new("schedule.nothing");
const F_DUE_LIST: Name = Name::new("schedule.due_list");
const F_JOB_REF: Name = Name::new("schedule.job_ref");

pub(crate) fn verbs() -> Vec<CoreVerb> {
    vec![
        CoreVerb { decl: read_due_decl(), run: read_due },
        CoreVerb { decl: run_now_decl(), run: run_now },
        CoreVerb { decl: arm_decl(), run: arm },
        CoreVerb { decl: disarm_decl(), run: disarm },
    ]
}

// CHOICE[G22]: the door asks for the power any member writes with; the job's own `ArmBy::Power` is judged inside, where the job is known.
fn arm_decl() -> VerbDecl {
    VerbDecl {
        place: PlaceFrom::Input,
        power: powers::WORK,
        ..VerbDecl::write(ARM, F_ARMING, F_JOB_REF, classes::REVERSIBLE_WORK, Undo::ByVerb { verb: DISARM }, &[EFFECT_DUE])
    }
}
fn disarm_decl() -> VerbDecl {
    VerbDecl { place: PlaceFrom::Input, power: powers::WORK, ..VerbDecl::write(DISARM, F_JOB_REF, F_JOB_REF, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT_DUE]) }
}

fn read_due_decl() -> VerbDecl {
    VerbDecl { power: powers::READ, ..VerbDecl::read(READ_DUE, F_NOTHING, F_DUE_LIST) }
}
// TRIAL[verbs-a-22]: "an Owner, or a holder of the power over the class of job" asks for a run now; the power is the job's (`ArmBy::Power`), and a `VerbDecl` names one; built as the verb's own name, which only an Owner holds until a role lists it.
fn run_now_decl() -> VerbDecl {
    VerbDecl {
        place: PlaceFrom::Input,
        ..VerbDecl::write(RUN_NOW, F_JOB_REF, F_JOB_REF, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT_DUE])
    }
}

/// The input of a verb that takes nothing but its frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Nothing;

/// A due row by its job and what it is about.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobRef {
    pub job: Name,
    pub subject: Option<Id>,
}

/// The input of `schedule.arm`: the job, the subject it is about (a job declared at its subject fires at the act's
/// place, where the armer's power was judged), and the trigger a job armed per arming names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArmJob {
    pub job: Name,
    pub subject: Option<Id>,
    pub trigger: Option<core_schedule::Trigger>,
}

/// One due row as the reader is shown it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DueShown {
    pub job: Name,
    /// What the row is about, when the reader is shown that Memory entity; `None` otherwise.
    pub subject: Option<Id>,
    pub place: Place,
    pub occurrence: Moment,
    pub due_at: Moment,
    pub requested: bool,
    pub failures: u32,
    /// Later than its job allows: it lapses and never runs (SC-3).
    pub lapses: bool,
}

/// This copy, as Schedule needs it: its storage id and whether it has joined (Replica's answer).
fn this_copy(facts: &CoreFacts<'_>) -> ThisCopy {
    ThisCopy { id: facts.copy.storage, joined: facts.copy.joined }
}

fn read_due(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let Nothing = args(&read_due_decl(), cx, input)?;
    // A due job at a place beyond the caller's reach is not listed (`WithinReach`): the list is the one a vault without it gives.
    let reach = crate::core_body::within_reach(cx, view, facts, powers::READ);
    // Need G22: a row's subject is listed only to a reader shown that entity; to any other it is `None`.
    let shown = |subject: Option<Id>| subject.filter(|s| core_gate_read::judge::subject_shown(view, &cx.scope, *s));
    let due: Vec<DueShown> = core_schedule::due(&reach, facts.times.recording, &this_copy(facts))
        .into_iter()
        .map(|d| DueShown {
            job: d.key.job,
            subject: shown(d.key.subject),
            place: d.place,
            occurrence: d.occurrence,
            due_at: d.due_at,
            requested: d.requested,
            failures: d.failures,
            lapses: d.verdict == Verdict::Lapse,
        })
        .collect();
    Ok(read_answer(&due))
}

/// A run now: the row's own move makes it due at the act's moment. The row sits at the place of
/// what the job is about (schedule-9); it must sit inside the act's place.
fn run_now(cx: &ActContext, view: &dyn View, input: &[u8], _facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let a: JobRef = args(&run_now_decl(), cx, input)?;
    let key = DueKey::new(a.job.clone(), a.subject);
    if let Some(row) = view.get(&key.row_key()) {
        inside_act_place(cx, &row.place)?;
    }
    let batch = core_schedule::ask_for_run_now(view, &key, cx.at)?;
    Ok(answer(&a, batch))
}

/// The job, when the caller holds the power that arms it where it fires (the act's place for a job at its subject,
/// the vault's level for one about nothing), with the Grant that gives it. A job only the core arms, a job no pack
/// declares and a caller without the power get one word and one answer: whether the job exists is not told.
fn not_armable(job: &Name) -> Refusal {
    Refusal::new(core_schedule::words::NOT_ARMABLE, format!("no job {job} is armed by a holder of a power here"))
}

/// `with_firing_power`: also the power the firing is judged under, for an arming; an end of an arming (`disarm`) asks
/// the arming power alone, so an armer who lost the target's power can still end the row that lapses.
fn armable_by(cx: &ActContext, view: &dyn View, facts: &CoreFacts<'_>, job: &Name, with_firing_power: bool) -> Result<(JobDecl, Option<Id>), Refusal> {
    let no = || not_armable(job);
    let decl = facts.tables.jobs.get(job).ok_or_else(no)?;
    let core_schedule::ArmBy::Power(power) = &decl.arm_by else { return Err(no()) };
    let reach = match decl.place {
        JobPlace::Subject => core_grant::Reach::At(cx.place),
        JobPlace::Vault => core_grant::Reach::Vault,
    };
    let f = facts.folded;
    let chain = crate::core_body::chain_at(view, &cx.place).unwrap_or_else(|_| core_scope::ParentChain::alone(cx.place));
    let judged = |power: &Name| {
        core_gate_read::judge::judge_with_table_max_hops_folded(
            f,
            &facts.tables.keys,
            &cx.actor,
            power,
            &reach,
            f.role_table(),
            &chain,
            facts.times.authority,
        )
        .into_result()
        .map_err(|_| no())
    };
    let allowed = judged(power)?;
    // A firing acts with no more than its armer could: the person also holds the power the firing is judged under
    // (a declared call's target's own), at the same reach and on the same chain.
    if with_firing_power {
        let target = facts.tables.verbs.get(decl.verb_called()).map(|entry| &entry.decl);
        let fires_under = core_gate_read::judge::power_a_firing_is_judged_under(decl, target).ok_or_else(no)?;
        if &fires_under != power {
            judged(&fires_under)?;
        }
    }
    let grant = allowed.under.first().and_then(|u| match u.basis {
        core_grant::Basis::Owner(g) | core_grant::Basis::Grant(g) | core_grant::Basis::OwnData(g) => Some(g.0),
        _ => None,
    });
    Ok((decl.clone(), grant))
}

/// Arms the job for the caller: the row is kept at the act's place and names the caller as its armer. A subject is
/// a Memory entity the caller is shown, judged by the caller's own proved scope (`subject_shown`); one the caller is
/// not shown gets the word and the answer of a job they may not arm, so whether it stands is not told. The tick asks
/// the same of the armer again at every firing.
fn arm(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    arm_with_zones(cx, view, input, facts, &core_schedule::NO_ZONE)
}

/// `schedule.arm` with the host's rules for wall times, on the act's own narrowed view.
pub fn arm_with_zones(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
    zones: &core_schedule::KnownZones,
) -> Result<CoreAnswer, Refusal> {
    let a: ArmJob = args(&arm_decl(), cx, input)?;
    // Each firing judges the armer as the person the row names; an agent or a machine would be refused at every one.
    if cx.actor.kind != core_decls::grant::HolderKind::Person {
        return Err(not_armable(&a.job));
    }
    let (job, grant) = armable_by(cx, view, facts, &a.job, true)?;
    if a.subject.is_some_and(|subject| !core_gate_read::judge::subject_shown(view, &cx.scope, subject)) {
        return Err(not_armable(&a.job));
    }
    // A paid job a person arms with a trigger of their own fires once per arming: a cadence of their choosing would
    // hold money at the tick's rate. A paid job that repeats takes the cadence its pack declares.
    if job.paid && a.trigger.as_ref().is_some_and(|t| !t.is_once()) {
        return Err(Refusal::new(core_schedule::words::WRONG_TRIGGER, format!("the job {} is paid: a person arms it for one moment", a.job)));
    }
    // An unpaid job's cadence of a person's choosing has a floor: a shorter one would call the pack's verb at the
    // tick's rate.
    if a.trigger.as_ref().and_then(|t| t.period_ms()).is_some_and(|ms| ms < SHORTEST_PERIOD_A_PERSON_ARMS_MS) {
        return Err(Refusal::new(core_schedule::words::WRONG_TRIGGER, format!("the job {}: a person arms a cadence of at least {SHORTEST_PERIOD_A_PERSON_ARMS_MS} ms", a.job)));
    }
    let mut in_force = core_schedule::InForce::new();
    for key in job.keys() {
        if facts.tables.keys.get(&key).is_some() {
            in_force.insert(key.clone(), core_setting::value_in_force(view, &facts.tables.keys, &key, &core_setting::ReadAt::vault())?.value);
        }
    }
    let armed_by = Some(core_schedule::ArmedBy { who: cx.actor.id, grant, by_arming_power: true });
    let arming = core_schedule::Arming { now: cx.at, place: cx.place, this_copy: facts.copy.storage, armed_by };
    let batch = core_schedule::arm_with_zones(
        view, &job, a.subject, a.trigger, &in_force, &arming, zones,
    )?;
    Ok(answer(&JobRef { job: a.job, subject: a.subject }, batch))
}

/// Ends an arming at the act's place, by a holder of the power that arms the job.
fn disarm(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let a: JobRef = args(&disarm_decl(), cx, input)?;
    armable_by(cx, view, facts, &a.job, false)?;
    let key = DueKey::new(a.job.clone(), a.subject);
    if let Some(row) = view.get(&key.row_key()) {
        inside_act_place(cx, &row.place)?;
    }
    let batch = core_schedule::disarm(view, &key, cx.at)?;
    Ok(answer(&a, batch))
}

#[cfg(test)]
mod tests {
    use super::super::testing::{Bench, id, output, world};
    use super::*;
    use core_people::PersonKind;
    use core_decls::schedule::{JobDecl, When};
    use core_decls::schedule::Trigger;
    use core_schedule::Arming;
    use std::collections::BTreeMap;

    fn arm(b: &mut Bench, job: &JobDecl, given: Option<Trigger>) {
        let arming = Arming { now: b.now(), place: world(), this_copy: b.copy, armed_by: None };
        let batch = core_schedule::arm(&b.view(), job, None, given, &BTreeMap::new(), &arming).unwrap();
        b.apply(id("core"), batch).unwrap();
    }

    #[test]
    fn what_is_due_is_read_and_a_run_now_makes_a_row_due() {
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        let every = JobDecl::new(Name::new("schedule.trial_tidy"), When::Every { period_ms: 1 });
        arm(&mut b, &every, None);
        let later = JobDecl::new(Name::new("schedule.trial_report"), When::PerArming);
        arm(&mut b, &later, Some(Trigger::Every { period_ms: 1_000, first: Some(Moment(5_000)) }));

        let due: Vec<DueShown> = output(&b.call(&READ_DUE, ana, world(), &Nothing).unwrap());
        assert_eq!(due.iter().map(|d| d.job.clone()).collect::<Vec<_>>(), vec![every.name.clone()]);
        assert!(!due[0].requested);

        let report = JobRef { job: later.name.clone(), subject: None };
        b.call(&RUN_NOW, ana, world(), &report).unwrap();
        let due: Vec<DueShown> = output(&b.call(&READ_DUE, ana, world(), &Nothing).unwrap());
        let asked = due.iter().find(|d| d.job == later.name).expect("the report is due now");
        assert!(asked.requested);
        assert!(core_schedule::index_faults(&b.view()).is_empty(), "the row and its index entry moved together (SC-1)");
    }

    #[test]
    fn a_run_now_of_a_job_not_armed_or_outside_the_place_is_refused() {
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        let missing = JobRef { job: Name::new("schedule.trial_nothing"), subject: None };
        assert_eq!(b.call(&RUN_NOW, ana, world(), &missing).unwrap_err().word, core_schedule::words::NOT_ARMED);
        let later = JobDecl::new(Name::new("schedule.trial_report"), When::PerArming);
        arm(&mut b, &later, Some(Trigger::At(Moment(9_000))));
        let elsewhere = Place::whole_world(id("another world"));
        let report = JobRef { job: later.name, subject: None };
        assert_eq!(b.call(&RUN_NOW, ana, elsewhere, &report).unwrap_err().word, super::super::words::OUTSIDE_THE_PLACE);
    }

    // Guards against listing due work armed beyond the caller's reach.
    #[test]
    fn a_due_job_out_of_reach_is_listed_exactly_as_one_that_is_not_there() {
        let mut b = Bench::new();
        let owner = b.person("owner", PersonKind::Human);
        b.owner(owner);
        let reader = b.person("reader", PersonKind::Human);
        let elsewhere = Place::whole_world(id("another world"));
        let nothing_armed = b.call(&READ_DUE, reader, elsewhere, &Nothing).map(|a| a.output);
        arm(&mut b, &JobDecl::new(Name::new("schedule.trial_tidy"), When::Every { period_ms: 1 }), None);
        assert_eq!(b.call(&READ_DUE, reader, elsewhere, &Nothing).map(|a| a.output), nothing_armed, "out of reach equals not armed");
        for (who, place) in [(reader, world()), (owner, elsewhere)] {
            let due: Vec<DueShown> = output(&b.call(&READ_DUE, who, place, &Nothing).unwrap());
            assert_eq!(due.len(), 1, "within reach the job is listed");
        }
    }
}

/// The forms of this notion's verbs, once each (the FormWalker seam, `crate::forms`).
pub(crate) fn forms(w: &mut impl core_pack_api::forms::FormWalker) {
    w.form::<Nothing>(F_NOTHING);
    w.form::<Vec<DueShown>>(F_DUE_LIST);
    w.form::<JobRef>(F_JOB_REF);
    w.form::<ArmJob>(F_ARMING);
}
