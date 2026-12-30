// PORTED FROM crates/oneiron/src/schedule/run.rs @ fc850abbb26
//! The moves of step 3's table 1.12. Each takes a view, the values the Gate hands down and the
//! moment, and gives a `Batch`; none writes (step 2, 4.1 rule 1). Each checks its row of
//! [`DUE_ROW_LIFE`](crate::DUE_ROW_LIFE) before it builds the batch.

use crate::trigger::TriggerRules;
use crate::declaration::BackoffRules;
use crate::declaration::JobDeclArming;
use crate::declaration::JobDeclRules;
use core_decls::schedule::{JobDecl, LapseAfter, Late, RunsOn, When};
use crate::declaration::{armable, window_from_value};
use crate::row::{Arming, DueKey, DueRow, Found, Retry, find, find_armed, index_draft, job_prefix, write};
use crate::civil::KnownZones;
use crate::trigger::{NO_ZONE, Trigger, zone_of};
use crate::{InForce, Move, State, TABLE_DUE, TABLE_DUE_INDEX, WORK_NOTICE_FIRING_REFUSED, words};
use core_base::fingerprint::Id;
use core_base::register::{Name, Register, Refusal};
use core_rows::scope::{Moment, Place};
use core_decls::setting::Value;
use core_rows::store::{Batch, Expected, RowKey, View};
use std::collections::{BTreeMap, BTreeSet};

/// Arms `job` about `subject`, or arms it again (the row "arm"). `given` is the trigger an arming
/// names (a deadline's moment, an actor's own timer); a job with a fixed interval or a cadence key
/// takes none, and a cadence key's value comes from `in_force`.
///
/// Arming again keeps one due row: the same key, its index entry moved. A row armed by one armer
/// is armed again only by the same one; another disarms it first, under the power the Gate judges. `zones`: the zone
/// rules known here; a wall time in a zone not among them is refused.
pub fn arm_with_zones(
    view: &dyn View,
    job: &JobDecl,
    subject: Option<Id>,
    given: Option<Trigger>,
    in_force: &InForce,
    arming: &Arming,
    zones: &KnownZones,
) -> Result<Batch, Refusal> {
    let (trigger, lapse) = armed_with(job, given, in_force, zones)?;
    let key = DueKey::new(job.name.clone(), subject);
    match find(view, &key)? {
        None => arm_new(&key, job, trigger, lapse, arming, None, zones),
        Some(found) => {
            if found.due.armed_by != arming.armed_by {
                return Err(Refusal::new(
                    words::ARMED_BY_ANOTHER,
                    format!("the due row of {} carries another armer's authority", job.name),
                ));
            }
            arm_again(&found, &key, job, trigger, lapse, arming.now, zones)
        }
    }
}

/// Arms without civil zone rules. A wall time requires [`arm_with_zones`].
pub fn arm(view: &dyn View, job: &JobDecl, subject: Option<Id>, given: Option<Trigger>, in_force: &InForce, arming: &Arming) -> Result<Batch, Refusal> {
    arm_with_zones(view, job, subject, given, in_force, arming, &NO_ZONE)
}
pub fn arm_jobs_in_force(view: &dyn View, jobs: &Register<JobDecl>, in_force: &InForce, arming: &Arming, home_machine: bool) -> Result<Batch, Refusal> {
    arm_jobs_in_force_with_zones(view, jobs, in_force, arming, home_machine, &NO_ZONE)
}
pub fn first_due_rows(jobs: &[JobDecl], in_force: &InForce, arming: &Arming, home_machine: bool) -> Result<Batch, Refusal> {
    first_due_rows_with_zones(jobs, in_force, arming, home_machine, &NO_ZONE)
}
pub fn arm_again_from_changed_key(view: &dyn View, jobs: &Register<JobDecl>, key: &Name, value: &Value, now: Moment) -> Result<Batch, Refusal> {
    arm_again_from_changed_key_with_zones(view, jobs, key, value, now, &NO_ZONE)
}
pub fn finish(view: &dyn View, key: &DueKey, now: Moment) -> Result<Batch, Refusal> {
    finish_with_zones(view, key, now, &NO_ZONE)
}
pub fn lapse(view: &dyn View, key: &DueKey, now: Moment) -> Result<Batch, Refusal> {
    lapse_with_zones(view, key, now, &NO_ZONE)
}
pub fn rebase(view: &dyn View, now: Moment) -> Result<Batch, Refusal> {
    rebase_with_zones(view, now, &NO_ZONE)
}

/// The trigger and the lapse window an arming of `job` copies into its row, once the declaration keeps its rules.
fn armed_with(job: &JobDecl, given: Option<Trigger>, in_force: &InForce, zones: &KnownZones) -> Result<(Trigger, Option<u64>), Refusal> {
    job.check()?;
    if !switched_on(job, in_force) {
        return Err(Refusal::new(words::SWITCHED_OFF, format!("the job {} is switched off by {:?}: it is not armed", job.name, job.switch)));
    }
    let trigger = job.trigger_for(given, in_force, zones)?;
    let lapse = job.lapse_for(in_force, &trigger)?;
    Ok((trigger, lapse))
}

/// True for a job the core arms by itself when its declaration comes into force on this machine: it repeats by
/// itself (an interval or a cadence key, about nothing), and a job wanted once in the vault only on the home machine.
fn armed_when_in_force(job: &JobDecl, home_machine: bool, in_force: &InForce) -> bool {
    job.repeats_by_itself() && (job.runs_on != RunsOn::HomeMachine || home_machine) && switched_on(job, in_force)
}

/// Need COACH-JOB-SWITCH: a job with no switch is on; a switched job is on only while its key's value in force is
/// `true`. A value not handed in reads as off, so a job is never armed on a switch nobody read.
pub fn switched_on(job: &JobDecl, in_force: &InForce) -> bool {
    job.switch.as_ref().is_none_or(|key| in_force.get(key) == Some(&Value::Bool(true)))
}

/// Follow switches on a machine with no civil zone rules.
pub fn follow_switches(
    view: &dyn View,
    jobs: &Register<JobDecl>,
    in_force: &InForce,
    arming: &Arming,
    home_machine: bool,
) -> (Batch, Vec<Refusal>) {
    follow_switches_with_zones(view, jobs, in_force, arming, home_machine, &NO_ZONE)
}

/// Need COACH-JOB-SWITCH, once a tick: every due row of a job whose switch is off in force is disarmed, and a job
/// the core arms by itself whose switch is on and that has no row here is armed (as [`arm_jobs_in_force`] would at
/// `open`). Jobs without a switch are not looked at. Nothing fires and no body is called to learn a switch. Each job
/// stands alone: a job whose arming is refused (its refusal is in the list) keeps no other job from being disarmed.
pub fn follow_switches_with_zones(
    view: &dyn View,
    jobs: &Register<JobDecl>,
    in_force: &InForce,
    arming: &Arming,
    home_machine: bool,
    zones: &KnownZones,
) -> (Batch, Vec<Refusal>) {
    let mut batch = Batch::new();
    let mut refused = Vec::new();
    for job in jobs.iter().map(|d| &d.what).filter(|job| job.switch.is_some()) {
        let followed = if switched_on(job, in_force) {
            match find(view, &DueKey::new(job.name.clone(), None)) {
                Ok(None) if armed_when_in_force(job, home_machine, in_force) => arm_with_zones(view, job, None, None, in_force, arming, zones),
                Ok(_) => Ok(Batch::new()),
                Err(r) => Err(r),
            }
        } else {
            view.scan(&TABLE_DUE, &job_prefix(&job.name)).into_iter().try_fold(Batch::new(), |b, (bytes, _)| {
                let key = DueKey::parse(&bytes).ok_or_else(unreadable)?;
                Ok(b.and(disarm(view, &key, arming.now)?))
            })
        };
        match followed {
            Ok(part) => batch = batch.and(part),
            Err(r) => refused.push(r),
        }
    }
    (batch, refused)
}

fn arm_new(
    key: &DueKey,
    job: &JobDecl,
    trigger: Trigger,
    lapse: Option<u64>,
    arming: &Arming,
    retry: Option<Retry>,
    zones: &KnownZones,
) -> Result<Batch, Refusal> {
    crate::DUE_ROW_LIFE.go(State::Absent, Move::Arm, State::Armed)?;
    let mut row = DueRow::armed(key, job, trigger, lapse, arming, zones)
        .ok_or_else(|| Refusal::new(words::NEVER_FIRES, format!("the job {} has no due time", job.name)))?;
    row.retry = retry;
    Ok(write(None, key, Some(&row), arming.place))
}

fn arm_again(
    found: &Found,
    key: &DueKey,
    job: &JobDecl,
    trigger: Trigger,
    lapse: Option<u64>,
    now: Moment,
    zones: &KnownZones,
) -> Result<Batch, Refusal> {
    let Some(row) = found.due.armed_again(job, trigger, lapse, now, zones) else {
        return Ok(Batch::new());
    };
    let to = if found.due.started_at.is_some() { State::Started } else { State::Armed };
    found.go(now, Move::Arm, to)?;
    Ok(write(Some(found), key, Some(&row), found.stored.place))
}

/// Arms every job of `jobs` that the core arms by itself (an interval or a cadence key, about
/// nothing), when its declaration comes into force: the first commit for the core's own jobs, an
/// install for a pack's, and `open` for both (step 2, 4.5; ARCH-0086 1.3: "armed by the engine
/// from the key's value in force, at open and from the key's `on_change` hook"). A job wanted once
/// in the vault is armed only when `home_machine` says this is the home machine. A job armed
/// already with the same trigger is left as it is, so `open` may call this every time.
pub fn arm_jobs_in_force_with_zones(
    view: &dyn View,
    jobs: &Register<JobDecl>,
    in_force: &InForce,
    arming: &Arming,
    home_machine: bool,
    zones: &KnownZones,
) -> Result<Batch, Refusal> {
    let mut batch = Batch::new();
    for declared in jobs.iter() {
        let job = &declared.what;
        if armed_when_in_force(job, home_machine, in_force) {
            batch = batch.and(arm_with_zones(view, job, None, None, in_force, arming, zones)?);
        }
    }
    Ok(batch)
}

/// Best-effort variant of [`arm_jobs_in_force_with_zones`]: arms every job in force that can be
/// armed on this machine and collects refusals for jobs that cannot (for example a civil-zone job
/// whose zone rules are unknown here) without stopping sibling jobs from arming.
pub fn arm_jobs_in_force_best_effort_with_zones(
    view: &dyn View,
    jobs: &Register<JobDecl>,
    in_force: &InForce,
    arming: &Arming,
    home_machine: bool,
    zones: &KnownZones,
) -> (Batch, Vec<Refusal>) {
    let mut batch = Batch::new();
    let mut refused = Vec::new();
    for declared in jobs.iter() {
        let job = &declared.what;
        if armed_when_in_force(job, home_machine, in_force) {
            match arm_with_zones(view, job, None, None, in_force, arming, zones) {
                Ok(part) => batch = batch.and(part),
                Err(r) => refused.push(r),
            }
        }
    }
    (batch, refused)
}

/// The first due rows of the jobs a pack declares, as a part of its install's one batch (card T17): values in,
/// a batch part out, no view. Every job the core arms by itself (an interval or a cadence key, about nothing; a
/// job wanted once in the vault only when `home_machine`) gets its due row and its index entry, due at its first
/// occurrence: at `arming.now` for an interval with no first moment, so the first tick at or after the install
/// runs it, with no Grant given by hand and no reopen. The core arms them: the row names no armer, and a run is
/// judged under the power the job declares from its pack's own Grant, at the job's `Location`. A deadline or a
/// job armed per arming waits for the verb that arms it. Each row is expected absent: an install over rows that
/// exist is refused as stale, and [`arm_jobs_in_force`] (with a view) is the door at `open`.
pub fn first_due_rows_with_zones(jobs: &[JobDecl], in_force: &InForce, arming: &Arming, home_machine: bool, zones: &KnownZones) -> Result<Batch, Refusal> {
    let by_the_core = Arming { armed_by: None, ..*arming };
    let mut batch = Batch::new();
    for job in jobs.iter().filter(|job| armed_when_in_force(job, home_machine, in_force)) {
        let (trigger, lapse) = armed_with(job, None, in_force, zones)?;
        batch = batch.and(arm_new(&DueKey::new(job.name.clone(), None), job, trigger, lapse, &by_the_core, None, zones)?);
    }
    Ok(batch)
}

/// The hook of a changed key, as data (step 2, seam 9; ARCH-0086 1.2: "one hook: re-arm a
/// schedule"): every due row of every job whose cadence or lapse window is `key` is armed again
/// from `value`, in the commit of the change. A value that is not a cadence refuses the change.
/// It keeps one due row per job and subject (SC-1), and arms no job that is not armed here.
pub fn arm_again_from_changed_key_with_zones(
    view: &dyn View,
    jobs: &Register<JobDecl>,
    key: &Name,
    value: &Value,
    now: Moment,
    zones: &KnownZones,
) -> Result<Batch, Refusal> {
    let mut batch = Batch::new();
    for declared in jobs.iter() {
        let job = &declared.what;
        let cadence = matches!(&job.when, When::Setting(k) if k == key);
        let window = matches!(&job.late, Late::Lapse(LapseAfter::Setting(k)) if k == key);
        if !cadence && !window {
            continue;
        }
        let new_trigger = if cadence { Some(armable(Trigger::from_value(value)?, zones)?) } else { None };
        let new_window = if window { Some(window_from_value(value)?) } else { None };
        // Need COACH-LAPSE-CADENCE: a job that lapses after one cadence takes its window from the new cadence too.
        let window_is_the_cadence = cadence && job.late == Late::Lapse(LapseAfter::Cadence);
        for (bytes, stored) in view.scan(&TABLE_DUE, &job_prefix(&job.name)) {
            let row_key = DueKey::parse(&bytes).ok_or_else(unreadable)?;
            let found = Found::read(stored)?;
            let trigger = new_trigger.clone().unwrap_or_else(|| found.due.trigger.clone());
            let lapse = match trigger.period_ms() {
                Some(period) if window_is_the_cadence => Some(period),
                _ => new_window.map_or(found.due.lapse_after_ms, Some),
            };
            batch = batch.and(arm_again(&found, &row_key, job, trigger, lapse, now, zones)?);
        }
    }
    Ok(batch)
}

/// A retry as a due row (step 2, 4.2: "Replica → Schedule ... a retry is a due row"): a one-time
/// row of `job` (a deadline job of the notion that asks) about `subject`, due after the back-off of
/// its count of tries, with the reason. Asked again before it ran, it stays one row and counts one
/// more try. When the retried work fails as it fires, [`fail`] counts the try.
pub fn arm_retry(
    view: &dyn View,
    job: &JobDecl,
    subject: Option<Id>,
    reason: Name,
    in_force: &InForce,
    arming: &Arming,
) -> Result<Batch, Refusal> {
    job.check()?;
    if job.when != When::Deadline {
        return Err(Refusal::new(
            words::WRONG_TRIGGER,
            format!("a retry is a one-time due row; the job {} is not a deadline", job.name),
        ));
    }
    let key = DueKey::new(job.name.clone(), subject);
    let prior = find(view, &key)?;
    let tries = prior.as_ref().and_then(|f| f.due.retry.as_ref()).map_or(1, |r| r.tries.saturating_add(1));
    let wait = job.backoff.delay(tries, &Trigger::At(arming.now));
    let at = Moment(arming.now.0.saturating_add(wait));
    let lapse = job.lapse_for(in_force, &Trigger::At(at))?;
    let retry = Retry { reason, tries };
    let Some(found) = prior else {
        return arm_new(&key, job, Trigger::At(at), lapse, arming, Some(retry), &KnownZones::NONE);
    };
    if found.due.started_at.is_some() {
        return Err(Refusal::new(words::RUNNING, "a retry is asked again once the run of the one before has ended"));
    }
    if found.due.armed_by != arming.armed_by {
        return Err(Refusal::new(words::ARMED_BY_ANOTHER, "the retry's due row carries another armer's authority"));
    }
    found.go(arming.now, Move::Arm, State::Armed)?;
    let mut row = found.due.clone();
    row.trigger = Trigger::At(at);
    row.next_due = at;
    row.resume_at = None;
    row.requested_at = None;
    row.lapse_after_ms = lapse;
    row.retry = Some(retry);
    Ok(write(Some(&found), &key, Some(&row), found.stored.place))
}

/// The purpose of the id a due row about a row is keyed under ([`arm_about`]).
const PURPOSE_ABOUT: core_base::fingerprint::Purpose = core_base::fingerprint::Purpose::new("schedule.about_row");

/// The key of the due row of `job` about the row at `about` (need G81): one due row per job and row.
pub fn due_key_about(job: &Name, about: &RowKey) -> DueKey {
    DueKey::new(job.clone(), Some(Id::of(PURPOSE_ABOUT, &[about.table.as_str().as_bytes(), &about.key])))
}

/// Need G81: arms `job` for the row at `about`, due once at `due_at`, as the core arms a job for its pack: the
/// due row names no armer, so each firing is judged under the power the job declares from its pack's own Grant.
/// Armed again for the same job and row, it stays ONE due row with the new due time. A due time in the past is
/// kept as it is: the row is due at once and fires late (SC-3). `arming.place` is the place of the row at `about`.
/// The job must take a trigger from its arming (`When::PerArming` or `When::Deadline`); whose job it is and
/// whether the row may be named are the Gate's to judge. An arming for the very moment whose firing is in flight
/// is that occurrence: nothing more fires (need CHID-N3; the firing's own arming is [`arm_about_by_its_own_firing`]).
pub fn arm_about(view: &dyn View, job: &JobDecl, about: &RowKey, due_at: Moment, arming: &Arming) -> Result<Batch, Refusal> {
    arm_about_as(view, job, about, None, due_at, arming, false)
}

/// Need CHID-N3: [`arm_about`] as the firing in flight of `job` for the row at `about` arms its own job again,
/// passed by the Gate only on that firing's answer. Its arming for the very moment it serves is a new occurrence
/// after it, due at once, fired once. It can NOT make a second firing of a moment by any other act's arming.
pub fn arm_about_by_its_own_firing(view: &dyn View, job: &JobDecl, about: &RowKey, due_at: Moment, arming: &Arming) -> Result<Batch, Refusal> {
    arm_about_as(view, job, about, None, due_at, arming, true)
}

/// Arms a `runs_armers_program` job for the row at `about`, due once at `due_at`, pinning the
/// armer (from `arming.armed_by`) and the armer's program row `program` on the due row.
pub fn arm_about_program(
    view: &dyn View,
    job: &JobDecl,
    about: &RowKey,
    program: &RowKey,
    due_at: Moment,
    arming: &Arming,
) -> Result<Batch, Refusal> {
    arm_about_as(view, job, about, Some(program), due_at, arming, false)
}

/// [`arm_about_program`] as the firing in flight of `job` for the row at `about` arms its own job
/// again, keeping the same armer and pinned program row.
pub fn arm_about_program_by_its_own_firing(
    view: &dyn View,
    job: &JobDecl,
    about: &RowKey,
    program: &RowKey,
    due_at: Moment,
    arming: &Arming,
) -> Result<Batch, Refusal> {
    arm_about_as(view, job, about, Some(program), due_at, arming, true)
}

fn arm_about_as(
    view: &dyn View,
    job: &JobDecl,
    about: &RowKey,
    program: Option<&RowKey>,
    due_at: Moment,
    arming: &Arming,
    own_firing: bool,
) -> Result<Batch, Refusal> {
    if job.runs_armers_program {
        if arming.armed_by.is_none() || program.is_none() {
            return Err(Refusal::new(
                words::NOT_ARMABLE,
                format!("the job {} runs its armer's program and requires both an armer and a pinned program", job.name),
            ));
        }
    } else if program.is_some() {
        return Err(Refusal::new(
            words::NOT_ARMABLE,
            format!("the job {} is not declared to run its armer's program", job.name),
        ));
    }
    let key = due_key_about(&job.name, about);
    // Need COACH-JOB-SWITCH: a body's arming is handed no values in force, so it does not read the switch; the Gate
    // reads it at each firing where the job fires, and the tick's pass disarms a row whose switch is off.
    let unread: InForce = job.switch.iter().map(|key| (key.clone(), Value::Bool(true))).collect();
    let (trigger, lapse) = armed_with(job, Some(Trigger::At(due_at)), &unread, &NO_ZONE)?;
    match find(view, &key)? {
        Some(found) => {
            if job.runs_armers_program
                && (found.due.armed_by != arming.armed_by || found.due.program.as_ref() != program)
            {
                return Err(Refusal::new(
                    words::NOT_ARMABLE,
                    format!("the job {} cannot change armer or pinned program on an existing due row", job.name),
                ));
            }
            if found.due.started_at.is_none() {
                return arm_again(&found, &key, job, trigger, lapse, arming.now, &NO_ZONE);
            }
            // Armed again while its run is in flight (the firing arms its own job again, or another act arms it while
            // the firing waits for a person): the run's end keeps the row, due then at the time of this arming (need CHID-N3):
            // for the very moment in flight only the firing's own arming is a new occurrence; anyone else's is that occurrence.
            let in_flight = due_at == found.due.next_due;
            let unmoved = found.due.trigger == trigger;
            let (mut row, again) = match found.due.armed_again(job, trigger, lapse, arming.now, &NO_ZONE) {
                // Another act armed the moment in flight: what was armed meanwhile ends with it, unless it is that moment.
                Some(row) if in_flight && !own_firing => (row, unmoved && found.due.armed_again_in_flight),
                Some(row) => (row, true),
                None if in_flight && own_firing && !found.due.armed_again_in_flight => (found.due.clone(), true),
                // The same moment armed again after a disarm in flight forgot it (c-run-5's reading, MED 9); a moment at
                // or before the last run's end fired already.
                None if !in_flight && !found.due.armed_again_in_flight && found.due.finished_at.is_none_or(|ended| due_at > ended) => (found.due.clone(), true),
                None => return Ok(Batch::new()),
            };
            found.go(arming.now, Move::Arm, State::Started)?;
            row.armed_again_in_flight = again;
            Ok(write(Some(&found), &key, Some(&row), found.stored.place))
        }
        None => {
            crate::DUE_ROW_LIFE.go(State::Absent, Move::Arm, State::Armed)?;
            let mut row = DueRow::armed(&key, job, trigger, lapse, arming, &NO_ZONE).ok_or_else(|| Refusal::new(words::NEVER_FIRES, format!("the job {} has no due time", job.name)))?;
            row.about = Some(about.clone());
            row.program = program.cloned();
            Ok(write(None, &key, Some(&row), arming.place))
        }
    }
}

/// Need G81: a disarm that meets a run in flight. The row is not taken away under its run (the run's end takes a
/// one-time row), but an arming made again while that run was in flight is forgotten, so the run's end leaves
/// nothing armed. Nothing to write for a row that is not there, is not started, or was not armed again.
pub fn forget_arming_in_flight(view: &dyn View, key: &DueKey, now: Moment) -> Result<Batch, Refusal> {
    let Some(found) = find(view, key)? else { return Ok(Batch::new()) };
    if found.due.started_at.is_none() || !found.due.armed_again_in_flight {
        return Ok(Batch::new());
    }
    found.go(now, Move::Arm, State::Started)?;
    let mut row = found.due.clone();
    row.armed_again_in_flight = false;
    Ok(write(Some(&found), key, Some(&row), found.stored.place))
}

/// "Ask for a run now" (an Owner, or a holder of the power over the class of job; the Gate judges).
/// A row whose time has come already is due: nothing to write.
pub fn ask_for_run_now(view: &dyn View, key: &DueKey, now: Moment) -> Result<Batch, Refusal> {
    let found = find_armed(view, key)?;
    if crate::state_of(Some(&found.due), now) == State::Due {
        return Ok(Batch::new());
    }
    found.go(now, Move::AskForRunNow, State::Due)?;
    let mut row = found.due.clone();
    row.requested_at = Some(now);
    Ok(write(Some(&found), key, Some(&row), found.stored.place))
}

/// Disarm: the row and its index entry go. A narrowing, so it never asks (the Gate's part). A row
/// whose run is in flight is not disarmed: its run is cancelled through Run first.
pub fn disarm(view: &dyn View, key: &DueKey, now: Moment) -> Result<Batch, Refusal> {
    let found = find_armed(view, key)?;
    found.go(now, Move::Disarm, State::Absent)?;
    Ok(write(Some(&found), key, None, found.stored.place))
}

/// Start: the start marker, in a batch of its own, before the work (the row "start"). The Gate's
/// `tick` then claims the work as a Run and passes it through `call`, where the armer's power is
/// looked up again (SC-6, SC-7). Refused before the due time (SC-8), for a row that came with an
/// image on a copy that has not joined (SC-5), and past its window (then [`lapse`] is the move).
// CHOICE[C12]: every scheduled firing claims a Run and passes the Gate; the claim is Run's, so nothing of it is here.
pub fn start(view: &dyn View, key: &DueKey, now: Moment, copy: &crate::ThisCopy) -> Result<Batch, Refusal> {
    let found = find_armed(view, key)?;
    if crate::state_of(Some(&found.due), now) == State::Armed {
        return Err(Refusal::new(words::NOT_DUE, format!("{} is not due before {:?}", key.job, found.due.due_at())));
    }
    if !found.due.may_start_on(copy) {
        return Err(Refusal::new(
            words::WAITS_FOR_JOIN,
            format!("{} came with the image and waits until this copy joins", key.job),
        ));
    }
    if found.due.past_its_window(now) {
        return Err(Refusal::new(words::PAST_ITS_WINDOW, format!("{} is later than its job allows", key.job)));
    }
    found.go(now, Move::Start, State::Started)?;
    let mut row = found.due.clone();
    row.started_at = Some(now);
    row.requested_at = None;
    Ok(write(Some(&found), key, Some(&row), found.stored.place))
}

/// Refuse: the armer no longer holds the power, as the Gate found when it looked it up again
/// (SC-7). One failure, so the next due time is later (SC-9); the row stays until someone disarms
/// it; and a notice to the armer and to the project's lead is owed once.
/// CHOICE[C35]: refuse with a receipt, count a failure, tell the armer and the lead once, keep the row.
pub fn refuse(view: &dyn View, key: &DueKey, now: Moment) -> Result<Batch, Refusal> {
    let found = find_armed(view, key)?;
    found.go(now, Move::Refuse, State::Armed)?;
    let mut row = found.due.clone();
    row.failed_once(found.due.floor(now));
    let notice = !row.refusal_noticed;
    row.refusal_noticed = true;
    let batch = write(Some(&found), key, Some(&row), found.stored.place);
    Ok(if notice { batch.owe(WORK_NOTICE_FIRING_REFUSED, key.bytes()) } else { batch })
}

/// Finish: the run ended done. A repeating job is next due at the first occurrence after now, so
/// a job that was late ran once and counts on from now (SC-2); a one-time row is removed. A wall time whose zone is
/// not among `zones` is refused and its row stays as it is.
pub fn finish_with_zones(view: &dyn View, key: &DueKey, now: Moment, zones: &KnownZones) -> Result<Batch, Refusal> {
    let found = find_armed(view, key)?;
    let floor = found.due.floor(now);
    // A one-time row is removed even when a run asked for now came before its moment (the table's row "finish"),
    // unless it was armed again for another moment while this run was in flight: then it stays, due at that moment,
    // which its trigger kept while `next_due` stayed the occurrence in flight (need TAG-N7). An arming at or before the
    // occurrence in flight is a new occurrence after it, due at once: its own piece of work, fired once (need CHID-N3).
    let next = if found.due.armed_again_in_flight {
        let after = Moment(floor.0.max(found.due.next_due.0.saturating_add(1)));
        found.due.trigger.first_due(floor, zone_of(&found.due.trigger, zones)?).map(|at| if at <= found.due.next_due { after } else { at })
    } else if found.due.trigger.is_once() {
        None
    } else {
        found.due.next_occurrence(floor, zones)?
    };
    let Some(next_due) = next else {
        found.go(now, Move::Finish, State::Absent)?;
        return Ok(write(Some(&found), key, None, found.stored.place));
    };
    found.go(now, Move::Finish, State::Armed)?;
    let mut row = found.due.clone();
    row.next_due = next_due;
    row.started_at = None;
    row.resume_at = None;
    row.requested_at = None;
    row.cursor = None;
    row.failures = 0;
    row.finished_at = Some(floor);
    row.refusal_noticed = false;
    row.armed_again_in_flight = false;
    Ok(write(Some(&found), key, Some(&row), found.stored.place))
}

/// Stop at its budget: "due again at once and keeps its cursor" (ARCH-0086 1.3).
pub fn stop_at_budget(view: &dyn View, key: &DueKey, now: Moment, cursor: Vec<u8>) -> Result<Batch, Refusal> {
    let found = find_armed(view, key)?;
    found.go(now, Move::StopAtBudget, State::Due)?;
    let mut row = found.due.clone();
    row.started_at = None;
    row.cursor = Some(cursor);
    row.resume_at = Some(found.due.floor(now));
    Ok(write(Some(&found), key, Some(&row), found.stored.place))
}

/// Fail: the run failed, or its start marker was found with no end. One failure, and a later next
/// due time by the back-off; never a loop (SC-9). The cursor is kept.
/// TRIAL[schedule-4]: a marker found at the next pass is a failure only once Run says the try closed without a result.
pub fn fail(view: &dyn View, key: &DueKey, now: Moment) -> Result<Batch, Refusal> {
    let found = find_armed(view, key)?;
    found.go(now, Move::Fail, State::Armed)?;
    let floor = found.due.floor(now);
    let mut row = found.due.clone();
    row.failed_once(floor);
    row.finished_at = Some(floor);
    Ok(write(Some(&found), key, Some(&row), found.stored.place))
}

/// Lapse: the occurrence came later than its job allows; it does not run (SC-3). A repeating job
/// keeps its row for the next occurrence after now; a one-time row is removed. The line in the
/// run's report is the Gate's. A wall time whose zone is not among `zones` is refused and its row stays as it is.
pub fn lapse_with_zones(view: &dyn View, key: &DueKey, now: Moment, zones: &KnownZones) -> Result<Batch, Refusal> {
    let found = find_armed(view, key)?;
    if !found.due.past_its_window(now) {
        return Err(Refusal::new(words::WITHIN_ITS_WINDOW, format!("{} is still inside its window", key.job)));
    }
    let zone = zone_of(&found.due.trigger, zones)?;
    // A row armed again under its marker keeps that arming in its trigger while `next_due` stays the occurrence in
    // flight (need TAG-N7): only that occurrence lapses, and the row stays, due at the arming, as after `finish`.
    let next = if found.due.armed_again_in_flight {
        found.due.trigger.first_due(found.due.floor(now), zone)
    } else {
        found.due.trigger.next_after(found.due.next_due, now, zone)
    };
    let Some(next_due) = next else {
        found.go(now, Move::Lapse, State::Absent)?;
        return Ok(write(Some(&found), key, None, found.stored.place));
    };
    found.go(now, Move::Lapse, State::Armed)?;
    let mut row = found.due.clone();
    row.next_due = next_due;
    row.resume_at = None;
    row.requested_at = None;
    if row.armed_again_in_flight {
        // The arming made again is another occurrence: nothing of the lapsed one goes with it, as after `finish`.
        (row.cursor, row.failures, row.refusal_noticed, row.armed_again_in_flight) = (None, 0, false, false);
    }
    Ok(write(Some(&found), key, Some(&row), found.stored.place))
}

/// Rebase, when an owner's restore lands, before the vault opens (SC-4; ARCH-0086 1.3, "After an
/// owner restore"): every repeating job is next due after `now`, its marker, failures, request and
/// cursor cleared, so no missed occurrence runs, not even once; a one-time deadline stands. The due
/// index is built again from the rows (it is `not_imaged`), so no stale due time comes back. A stored wall time whose
/// zone is not among `zones` refuses the whole rebase, so nothing is written.
pub fn rebase_with_zones(view: &dyn View, now: Moment, zones: &KnownZones) -> Result<Batch, Refusal> {
    let mut batch = Batch::new();
    let mut wanted: BTreeMap<Vec<u8>, Place> = BTreeMap::new();
    for (bytes, stored) in view.scan(&TABLE_DUE, &[]) {
        let key = DueKey::parse(&bytes).ok_or_else(unreadable)?;
        let found = Found::read(stored)?;
        let after = match found.due.rebased(now, zones)? {
            Some(row) => {
                found.go(now, Move::Rebase, State::Armed)?;
                batch = batch
                    .expect(key.row_key(), Expected::Version(found.stored.version()))
                    .put(row.draft(&key, found.stored.place));
                row
            }
            None => found.due.clone(),
        };
        wanted.insert(key.index_key(after.due_at()).key, found.stored.place);
    }
    let present: BTreeSet<Vec<u8>> = view.scan(&TABLE_DUE_INDEX, &[]).into_iter().map(|(k, _)| k).collect();
    for stale in present.iter().filter(|k| !wanted.contains_key(*k)) {
        batch = batch.delete(RowKey::new(TABLE_DUE_INDEX, stale.clone()));
    }
    for (missing, place) in wanted.iter().filter(|(k, _)| !present.contains(*k)) {
        batch = batch.put(index_draft(RowKey::new(TABLE_DUE_INDEX, missing.clone()), *place));
    }
    Ok(batch)
}

fn unreadable() -> Refusal {
    Refusal::new(words::UNREADABLE_ROW, "a due row's key could not be read")
}
