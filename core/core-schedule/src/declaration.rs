//! The declaration of a job: the pack contract's handle for jobs (DESIGN.md 4.2 item 4, "What runs
//! when due, with the Setting that holds its cadence and what happens when it is late"). It is
//! data: Pack holds it in its bundle, and the Gate hands each notion the table of jobs as a value
//! (step 2, 4.1 rule 2, the last row). It holds no choice: a cadence or a window that someone may
//! change is a Setting key it names. What runs is not here: the body is the pack's, called by the
//! Gate through `call` (step 2, 4.4).

use crate::trigger::{RETRY_CAP_MS, RETRY_FIRST_MS, Trigger, retry_after};
use crate::{InForce, words};
use core_base::register::{Name, Refusal};
use core_setting::Value;
use serde::{Deserialize, Serialize};

/// When a job runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum When {
    /// A fixed interval, the same for every arming.
    Every { period_ms: u64 },
    /// A one-time deadline: each arming names its moment (a check-in rung that waits, a delay
    /// window, an erase that sweeps later, a retry: DESIGN.md 3.14 "Why core").
    Deadline,
    /// Each arming names its own trigger, once or repeating: a person's or an agent's own timer
    /// ("Post later, or on a cadence", step 3 part 4 row 18; ARCH-0086 `PerArming`).
    PerArming,
    /// The Setting key holds its cadence ("every cadence is a Setting, and a Schedule points at
    /// it", ARCH-0086 1.1). The job is armed from the key's value in force.
    Setting(Name),
}

/// How late is too late, for a job whose late occurrence makes no sense.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LapseAfter {
    Fixed { ms: u64 },
    /// ARCH-0086 1.3: "names a Setting for how late is too late". Its value is a whole number of ms.
    Setting(Name),
}

/// What happens to an occurrence that comes late (DESIGN.md 3.14 "After downtime or a restore").
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Late {
    /// It runs, late, once: a repeating job then counts on from now (SC-2); a one-time deadline
    /// still fires (SC-3).
    Run,
    /// Past the window it is dropped and never runs (SC-3).
    Lapse(LapseAfter),
}

/// Which machines hold a due row of the job. A due row stays on one machine (step 3 1.12).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunsOn {
    /// Each machine that arms it keeps its own row (upkeep of its own store, a retry it asked for).
    EveryMachine,
    /// A job wanted once in the vault: its row is on the home machine only (step 3 1.12).
    HomeMachine,
}

/// Who may arm the job, as the Gate judges it (step 3 1.12, "who" of the row "arm").
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArmBy {
    /// Only the core, from its own doors (the first commit, an install, a key's hook, a verb that
    /// starts a deadline).
    Core,
    /// Also a person or a pack whose Grant holds this power over the class of job. The same power
    /// lets its holder disarm and ask for a run now.
    Power(Name),
}

/// The back-off after a failure: `first_ms`, doubling, capped at `cap_ms`, or at the smaller of
/// the cadence and one hour when absent (ARCH-0086 1.3; "whose numbers are a job's own or a
/// Setting", step 3 1.12).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Backoff {
    pub first_ms: u64,
    pub cap_ms: Option<u64>,
}

impl Backoff {
    pub const DEFAULT: Backoff = Backoff { first_ms: RETRY_FIRST_MS, cap_ms: None };

    /// The wait after the `failures`-th failure in a row of a row armed with `trigger`.
    pub fn delay(&self, failures: u32, trigger: &Trigger) -> u64 {
        let cap = self.cap_ms.unwrap_or_else(|| trigger.period_ms().map_or(RETRY_CAP_MS, |p| p.min(RETRY_CAP_MS)));
        retry_after(failures, self.first_ms, cap)
    }
}

/// The declaration of one job.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobDecl {
    /// The job's name, under its owner's prefix (`memory.erase_sweep`, `replica.retry_exchange`).
    pub name: Name,
    pub when: When,
    pub late: Late,
    /// Whether a stopped vault is started for it, through the host's idle call (N104; ARCH-0086
    /// `wakes_host`).
    pub wakes_stopped_vault: bool,
    pub backoff: Backoff,
    pub runs_on: RunsOn,
    /// "May be taken again": a next try needs no person (step 3 1.14). Run reads it when a lease
    /// runs out and at a take-over; the Schedule only checks it against `runs_on`.
    pub may_be_taken_again: bool,
    pub arm_by: ArmBy,
}

impl JobDecl {
    /// A job that runs late once, wakes nothing, backs off by the default, runs on every machine
    /// that arms it, is not taken again without a person, and is armed by the core alone.
    pub fn new(name: Name, when: When) -> JobDecl {
        JobDecl {
            name,
            when,
            late: Late::Run,
            wakes_stopped_vault: false,
            backoff: Backoff::DEFAULT,
            runs_on: RunsOn::EveryMachine,
            may_be_taken_again: false,
            arm_by: ArmBy::Core,
        }
    }
    pub fn lapse_after(mut self, after: LapseAfter) -> JobDecl {
        self.late = Late::Lapse(after);
        self
    }
    pub fn waking_a_stopped_vault(mut self) -> JobDecl {
        self.wakes_stopped_vault = true;
        self
    }
    pub fn on_the_home_machine(mut self) -> JobDecl {
        self.runs_on = RunsOn::HomeMachine;
        self
    }
    pub fn may_be_taken_again(mut self) -> JobDecl {
        self.may_be_taken_again = true;
        self
    }
    pub fn armed_under(mut self, power: Name) -> JobDecl {
        self.arm_by = ArmBy::Power(power);
        self
    }
    pub fn with_backoff(mut self, backoff: Backoff) -> JobDecl {
        self.backoff = backoff;
        self
    }

    /// The rules a declaration must keep. Checked when it is armed; Pack may check it at install.
    pub fn check(&self) -> Result<(), Refusal> {
        let bad = |why: &str| Err(Refusal::new(words::BAD_DECLARATION, format!("the job {}: {why}", self.name)));
        if self.when == (When::Every { period_ms: 0 }) {
            return bad("an interval is at least one millisecond");
        }
        // CHOICE[C12]: a job wanted once in the vault starts on the home machine and must allow automatic takeover.
        if self.runs_on == RunsOn::HomeMachine && !self.may_be_taken_again {
            return bad("a job wanted once in the vault is declared \"may be taken again\"");
        }
        // SC-9: a back-off of zero would make a failing job fire in a loop.
        if self.backoff.first_ms == 0 || self.backoff.cap_ms == Some(0) {
            return bad("a back-off waits at least one millisecond");
        }
        Ok(())
    }

    /// True for a job the core arms by itself when its declaration comes into force (an interval
    /// or a cadence key, about nothing): the first commit, an install, `open` (step 2, 4.5).
    pub fn repeats_by_itself(&self) -> bool {
        matches!(self.when, When::Every { .. } | When::Setting(_))
    }

    /// The Setting keys this job names: its cadence and its lapse window.
    pub fn keys(&self) -> Vec<Name> {
        let mut keys = Vec::new();
        if let When::Setting(key) = &self.when {
            keys.push(key.clone());
        }
        if let Late::Lapse(LapseAfter::Setting(key)) = &self.late {
            keys.push(key.clone());
        }
        keys
    }

    /// The trigger an arming of this job is armed with.
    pub(crate) fn trigger_for(&self, given: Option<Trigger>, in_force: &InForce) -> Result<Trigger, Refusal> {
        let trigger = match (&self.when, given) {
            (When::Every { period_ms }, None) => Trigger::Every { period_ms: *period_ms, first: None },
            (When::Deadline, Some(at @ Trigger::At(_))) => at,
            (When::PerArming, Some(trigger)) => trigger,
            (When::Setting(key), None) => Trigger::from_value(value_in_force(in_force, key)?)?,
            (when, given) => {
                return Err(Refusal::new(
                    words::WRONG_TRIGGER,
                    format!("the job {} ({when:?}) is not armed with {given:?}", self.name),
                ));
            }
        };
        match trigger.refusal() {
            Some(refusal) => Err(refusal),
            None => Ok(trigger),
        }
    }

    /// The lapse window copied into the row; `None`: it never lapses.
    /// TRIAL[schedule-6]: a window that is a Setting is copied into the row like the trigger, since firing reads no Setting.
    pub(crate) fn lapse_for(&self, in_force: &InForce) -> Result<Option<u64>, Refusal> {
        match &self.late {
            Late::Run => Ok(None),
            Late::Lapse(LapseAfter::Fixed { ms }) => Ok(Some(*ms)),
            Late::Lapse(LapseAfter::Setting(key)) => window_from_value(value_in_force(in_force, key)?).map(Some),
        }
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
