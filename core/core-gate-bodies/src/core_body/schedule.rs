//! Schedule's verbs (DESIGN.md 3.14; step 3, 1.12; "What a bare node can do", item 8: "Keep what is
//! due, fire it once on one machine"): read what is due on this copy, and ask for a run now.
//!
//! Firing is not a verb: `tick` starts a due row and claims it as a Run (Schedule's `start`, Run's
//! claim, then `call`). A person asks for a run now with Schedule's own move; it makes the row due,
//! and the firing that follows is judged under the armer's power as any other.

use super::{answer, args, inside_act_place, read_answer};
use crate::types::{CoreAnswer, CoreFacts, CoreVerb};
use core_checkin::classes;
use core_base::fingerprint::Id;
use core_decls::grant::powers;
use core_pack_api::{ActContext, PlaceFrom, Undo, VerbDecl};
use core_base::register::{Name, Refusal};
use core_schedule::{DueKey, ThisCopy, Verdict};
use core_rows::scope::{Moment, Place};
use core_rows::store::View;
use serde::{Deserialize, Serialize};

/// The effect of a change of a due row.
pub const EFFECT_DUE: Name = Name::new("schedule.due");

pub const READ_DUE: Name = Name::new("schedule.read_due");
pub const RUN_NOW: Name = Name::new("schedule.run_now");

const F_NOTHING: Name = Name::new("schedule.nothing");
const F_DUE_LIST: Name = Name::new("schedule.due_list");
const F_JOB_REF: Name = Name::new("schedule.job_ref");

pub(crate) fn verbs() -> Vec<CoreVerb> {
    vec![CoreVerb { decl: read_due_decl(), run: read_due }, CoreVerb { decl: run_now_decl(), run: run_now }]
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

/// One due row as the reader is shown it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DueShown {
    pub job: Name,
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
    let due: Vec<DueShown> = core_schedule::due(&reach, facts.times.recording, &this_copy(facts))
        .into_iter()
        .map(|d| DueShown {
            job: d.key.job,
            subject: d.key.subject,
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

    /// A read door of the core (gate G1, the twin vaults): a due job at a place beyond the caller's reach is not
    /// listed, and the answer is, byte for byte, the one of a vault in which nothing was armed. Within reach it is
    /// listed: at its own place, and from anywhere for the Owner.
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
