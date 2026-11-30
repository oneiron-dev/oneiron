//! Schedule's declared forms: the declaration of a job (the pack contract's handle for jobs; DESIGN.md 4.2 item 4).
//!
//! Owner: Schedule (`core-schedule`). Data: Pack holds it in its bundle, and the Gate hands each notion the table of
//! jobs as a value. It holds no choice: a cadence or a window that someone may change is a Setting key it names.
//! Whether a declaration keeps the rules, which trigger an arming gets, the wait after a failure and the lapse
//! window are rules, and stay in `core-schedule`.

use crate::setting::Value;
use core_base::register::Name;
use core_rows::scope::Moment;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The first wait after a failure when a job names none: one minute (ARCH-0086 1.3).
pub const RETRY_FIRST_MS: u64 = 60_000;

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

}

/// When a job fires. A due row keeps a copy of the trigger it was armed with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Trigger {
    /// Once, at this moment.
    At(Moment),
    /// Every `period_ms`, the first time at `first`, or at the arming when it is absent.
    Every { period_ms: u64, first: Option<Moment> },
}

impl Trigger {
    pub fn is_once(&self) -> bool {
        matches!(self, Trigger::At(_))
    }

    /// Its interval, for the back-off cap; none for a deadline.
    pub fn period_ms(&self) -> Option<u64> {
        match self {
            Trigger::At(_) => None,
            Trigger::Every { period_ms, .. } => Some(*period_ms),
        }
    }

    /// The Setting value of this trigger, in the form `core_schedule::TriggerRules::from_value` reads (for a key's default).
    pub fn to_value(&self) -> Value {
        let mut map = BTreeMap::new();
        let int = |m: u64| Value::Int(i64::try_from(m).unwrap_or(i64::MAX));
        match self {
            Trigger::At(at) => {
                map.insert("at_ms".to_string(), int(at.0));
            }
            Trigger::Every { period_ms, first } => {
                map.insert("every_ms".to_string(), int(*period_ms));
                if let Some(first) = first {
                    map.insert("first_at_ms".to_string(), int(first.0));
                }
            }
        }
        Value::Map(map)
    }
}
