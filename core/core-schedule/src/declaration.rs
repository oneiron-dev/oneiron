// PORTED FROM crates/oneiron/src/schedule/mod.rs @ fc850abbb26
//! The rules of a job's declaration. The declaration itself is data and lives in `core_decls::schedule`
//! (DESIGN.md 4.2 item 4). What runs is not here: the body is the pack's, called by the Gate through `call`
//! (step 2, 4.4).

use crate::trigger::TriggerRules;
use crate::civil::KnownZones;
use crate::trigger::{RETRY_CAP_MS, Trigger, retry_after, zone_of};
use crate::{InForce, words};
use core_base::register::{Name, Refusal};
use core_decls::schedule::{Backoff, JobDecl, JobPlace, LapseAfter, Late, RunsOn, When};
use core_decls::setting::Value;

/// The wait a back-off gives.
pub trait BackoffRules {
    /// The wait after the `failures`-th failure in a row of a row armed with `trigger`.
    fn delay(&self, failures: u32, trigger: &Trigger) -> u64;
}

impl BackoffRules for Backoff {
    fn delay(&self, failures: u32, trigger: &Trigger) -> u64 {
        let cap = self.cap_ms.unwrap_or_else(|| trigger.period_ms().map_or(RETRY_CAP_MS, |p| p.min(RETRY_CAP_MS)));
        retry_after(failures, self.first_ms, cap)
    }
}

/// The rules a job's declaration must keep.
pub trait JobDeclRules {
    /// Checked when the job is armed; Pack may check it at install.
    fn check(&self) -> Result<(), Refusal>;
}

impl JobDeclRules for JobDecl {
    fn check(&self) -> Result<(), Refusal> {
        let bad = |why: &str| Err(Refusal::new(words::BAD_DECLARATION, format!("the job {}: {why}", self.name)));
        if self.when == (When::Every { period_ms: 0 }) {
            return bad("an interval is at least one millisecond");
        }
        // CHOICE[C12]: a job wanted once in the vault starts on the home machine and must allow automatic takeover.
        if self.runs_on == RunsOn::HomeMachine && !self.may_be_taken_again {
            return bad("a job wanted once in the vault is declared \"may be taken again\"");
        }
        // TRIAL[schedule-11]: the core arms such a job about nothing (`first_due_rows`, `arm_jobs_in_force`), so it has no subject and no subject's place to fire at; refused until those callers can hand a real subject and its place.
        if self.repeats_by_itself() && self.place == JobPlace::Subject {
            return bad("a job the core arms by itself is about nothing, so it fires at the vault's level, not at its subject");
        }
        // Need G2: the job that hears is wanted once in the vault, about nothing, and armed by the core alone, so a
        // change is told on one machine and no arming carries a caller's word.
        if self.hears() && (self.runs_on != RunsOn::HomeMachine || self.place != JobPlace::Vault || self.arm_by != core_decls::schedule::ArmBy::Core) {
            return bad("the job that hears runs on one machine of the vault, at the vault's level, and only the core arms it");
        }
        // Need COACH-LAPSE-CADENCE: a job that only ever fires once has no cadence to lapse after.
        if self.late == Late::Lapse(LapseAfter::Cadence) && matches!(self.when, When::Deadline | When::Heard { .. }) {
            return bad("a job that fires once at a moment has no cadence to lapse after");
        }
        // A job that runs its armer's program needs an armer, fires at its subject, and runs
        // through its pack's body (not a declarative call).
        if self.runs_armers_program {
            if self.repeats_by_itself() || self.hears() {
                return bad(
                    "a job that runs its armer's program is armed per arming, not by the core",
                );
            }
            if self.place != JobPlace::Subject {
                return bad(
                    "a job that runs its armer's program fires at its subject, not at the vault",
                );
            }
            if self.action.is_some() {
                return bad(
                    "a job that runs its armer's program is run by its pack's body, not a call",
                );
            }
        }
        // SC-9: a back-off of zero would make a failing job fire in a loop.
        if self.backoff.first_ms == 0 || self.backoff.cap_ms == Some(0) {
            return bad("a back-off waits at least one millisecond");
        }
        Ok(())
    }
}

/// What an arming copies from the declaration into its row.
pub(crate) trait JobDeclArming {
    /// The trigger an arming of this job is armed with.
    fn trigger_for(&self, given: Option<Trigger>, in_force: &InForce, zones: &KnownZones) -> Result<Trigger, Refusal>;
    /// The lapse window copied into the row for an arming with `trigger`; `None`: it never lapses.
    fn lapse_for(&self, in_force: &InForce, trigger: &Trigger) -> Result<Option<u64>, Refusal>;
}

impl JobDeclArming for JobDecl {
    fn trigger_for(&self, given: Option<Trigger>, in_force: &InForce, zones: &KnownZones) -> Result<Trigger, Refusal> {
        let trigger = match (&self.when, given) {
            (When::Every { period_ms }, None) => Trigger::Every { period_ms: *period_ms, first: None },
            (When::Deadline | When::Heard { .. }, Some(at @ Trigger::At(_))) => at,
            (When::PerArming, Some(trigger)) => trigger,
            (When::Setting(key), None) => Trigger::from_value(value_in_force(in_force, key)?)?,
            (when, given) => {
                return Err(Refusal::new(
                    words::WRONG_TRIGGER,
                    format!("the job {} ({when:?}) is not armed with {given:?}", self.name),
                ));
            }
        };
        armable(trigger, zones)
    }

    /// A window that is a Setting is copied into the row like the trigger: firing reads no Setting (ARCH-0086 1.3, 1.4).
    fn lapse_for(&self, in_force: &InForce, trigger: &Trigger) -> Result<Option<u64>, Refusal> {
        match &self.late {
            Late::Run => Ok(None),
            Late::Lapse(LapseAfter::Fixed { ms }) => Ok(Some(*ms)),
            Late::Lapse(LapseAfter::Setting(key)) => window_from_value(value_in_force(in_force, key)?).map(Some),
            // Need COACH-LAPSE-CADENCE: one period of the trigger this arming copies into its row.
            Late::Lapse(LapseAfter::Cadence) => trigger.period_ms().map(Some).ok_or_else(|| {
                Refusal::new(words::NOT_A_CADENCE, format!("the job {} lapses after one cadence, and {trigger:?} fires once", self.name))
            }),
        }
    }
}

/// The trigger, when an arming can keep it: one that can fire, with the zone's rules an arming has.
pub(crate) fn armable(trigger: Trigger, zones: &KnownZones) -> Result<Trigger, Refusal> {
    match trigger.refusal(zone_of(&trigger, zones).is_ok()) {
        Some(refusal) => Err(refusal),
        None => Ok(trigger),
    }
}

fn value_in_force<'a>(in_force: &'a InForce, key: &Name) -> Result<&'a Value, Refusal> {
    in_force
        .get(key)
        .ok_or_else(|| Refusal::new(words::NO_VALUE_IN_FORCE, format!("no value in force was handed in for {key}")))
}

/// Reads a lapse window from a Setting's value: a whole number of milliseconds, zero or more.
pub(crate) fn window_from_value(value: &Value) -> Result<u64, Refusal> {
    value
        .as_int()
        .and_then(|i| u64::try_from(i).ok())
        .ok_or_else(|| Refusal::new(words::NOT_A_CADENCE, "a lapse window is a whole number of milliseconds"))
}
