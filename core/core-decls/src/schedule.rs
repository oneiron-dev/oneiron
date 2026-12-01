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
    /// When a kind its pack hears (the declaration's list `hears`) has committed changes the pack was not told yet
    /// (need G2). The core alone arms it, due at once, on the one machine that runs the jobs wanted once in the
    /// vault; a pack declares at most one such job, and the verb of its name is an entry only the core calls. Each
    /// run is handed one stretch of at most `at_most` changes, in commit order. Added last, so the bytes of every
    /// older declaration stay as they were.
    Heard { at_most: u32 },
}

/// The changes one run of a job that hears is handed at most, when its declaration names no other number.
pub const HEARD_STRETCH: u32 = 64;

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

// CHOICE[T17]: a job says the power its run needs, where it fires and whether a run can cost money; the vault's level is a place and gives the run no wider sight.
/// Where a job fires.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum JobPlace {
    /// At the level of the whole vault (`core_rows::scope::Location::Vault`): a job about nothing in particular.
    /// The run reads what the job's own Grant shows and no more.
    #[default]
    Vault,
    /// At the subject each arming names (`Location::At`): a subject's job fires at its subject, under its own Grant.
    Subject,
}

impl JobPlace {
    fn is_vault(&self) -> bool {
        matches!(self, JobPlace::Vault)
    }
}

fn is_false(flag: &bool) -> bool {
    !*flag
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
    /// The power a run of the job needs, by name: a power of the Grant its pack asks for itself. `None`: a job of
    /// the core, which runs under no pack's Grant. Grant owns the names; the build resolves this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub power: Option<Name>,
    /// Where it fires.
    #[serde(default, skip_serializing_if = "JobPlace::is_vault")]
    pub place: JobPlace,
    /// A run of the job can make money leave: the Gate holds the amount on a Line before the run, as for a verb
    /// that can make money leave.
    #[serde(default, skip_serializing_if = "is_false")]
    pub paid: bool,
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
            power: None,
            place: JobPlace::Vault,
            paid: false,
        }
    }
    /// The job that hears (need G2): armed by the core when a kind its pack hears has changes the pack was not told,
    /// run on one machine of the vault, taken again after a failure with the job's back-off, in stretches of
    /// [`HEARD_STRETCH`] changes. The verb of the same name is declared `Callers::CoreOnly`.
    pub fn hearing(name: Name) -> JobDecl {
        JobDecl { runs_on: RunsOn::HomeMachine, may_be_taken_again: true, ..JobDecl::new(name, When::Heard { at_most: HEARD_STRETCH }) }
    }
    /// A job that hears is handed at most this many changes in one run (at least one).
    pub fn in_stretches_of(mut self, at_most: u32) -> JobDecl {
        if let When::Heard { .. } = self.when {
            self.when = When::Heard { at_most: at_most.max(1) };
        }
        self
    }
    /// True for the job that hears.
    pub fn hears(&self) -> bool {
        matches!(self.when, When::Heard { .. })
    }
    /// A run needs this power of the pack's own Grant.
    pub fn under_power(mut self, power: Name) -> JobDecl {
        self.power = Some(power);
        self
    }
    /// It fires at the subject each arming names.
    pub fn at_its_subject(mut self) -> JobDecl {
        self.place = JobPlace::Subject;
        self
    }
    /// A run of it can make money leave.
    pub fn paid(mut self) -> JobDecl {
        self.paid = true;
        self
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

/// A day of the week, Monday first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Weekday {
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

impl Weekday {
    /// Monday first.
    pub const ALL: [Weekday; 7] = [
        Weekday::Monday,
        Weekday::Tuesday,
        Weekday::Wednesday,
        Weekday::Thursday,
        Weekday::Friday,
        Weekday::Saturday,
        Weekday::Sunday,
    ];

    /// Its word in a Setting's value (`monday` to `sunday`).
    pub fn word(self) -> &'static str {
        ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"][self as usize]
    }
}

/// The length of a day in milliseconds: the cadence of a wall-time trigger, for the back-off's cap.
pub const DAY_MS: u64 = 86_400_000;

/// When a job fires. A due row keeps a copy of the trigger it was armed with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Trigger {
    /// Once, at this moment.
    At(Moment),
    /// Every `period_ms`, the first time at `first`, or at the arming when it is absent.
    Every { period_ms: u64, first: Option<Moment> },
    /// At the wall time `hour:minute` in the IANA zone `zone`, on `days` (every day when empty). The last variant, so
    /// the stored bytes of the two above do not move.
    Civil { hour: u8, minute: u8, zone: String, days: Vec<Weekday> },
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
            Trigger::Civil { .. } => Some(DAY_MS),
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
            Trigger::Civil { hour, minute, zone, days } => {
                map.insert("hour".to_string(), int(u64::from(*hour)));
                map.insert("minute".to_string(), int(u64::from(*minute)));
                map.insert("zone".to_string(), Value::Text(zone.clone()));
                map.insert("days".to_string(), Value::List(days.iter().map(|d| Value::Text(d.word().to_string())).collect()));
            }
        }
        Value::Map(map)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_rows::form;

    const DIGEST: Name = Name::new("notes.digest");
    const POWER: Name = Name::new("notes.digest.run");

    #[test]
    fn t17_a_job_declares_a_power_a_place_and_that_it_is_paid() {
        let plain = JobDecl::new(DIGEST, When::Every { period_ms: 60_000 });
        assert_eq!((plain.power.clone(), plain.place, plain.paid), (None, JobPlace::Vault, false));
        let declared = plain.clone().under_power(POWER).at_its_subject().paid();
        assert_eq!((declared.power.clone(), declared.place, declared.paid), (Some(POWER), JobPlace::Subject, true));
        let stored = form::encode(&declared).unwrap();
        assert_eq!(form::decode::<JobDecl>(&stored), Ok(declared));
        // A job that says none of the three is stored without them: bytes written before the three fields read
        // back, and are written again unchanged.
        let old = form::encode(&plain).unwrap();
        for field in ["power", "place", "paid"] {
            assert!(!old.windows(field.len()).any(|w| w == field.as_bytes()), "{field} is not in the bytes");
        }
        assert_eq!(form::decode::<JobDecl>(&old), Ok(plain));
    }

    #[test]
    fn a_wall_time_trigger_is_added_last_so_no_stored_byte_of_an_older_trigger_moves() {
        use core_rows::scope::Place;
        use core_rows::store::{Draft, RowKey};
        let positional = |t: &Trigger| Draft::of(RowKey::new(DIGEST, Vec::new()), DIGEST, Place::whole_world(core_base::fingerprint::Id::of(core_base::fingerprint::Purpose::new("test.decls"), &[])), t).body;
        // The positional form tags a variant by its number: the two older triggers keep 0 and 1.
        assert_eq!(positional(&Trigger::At(Moment(5))), [0, 5]);
        assert_eq!(positional(&Trigger::Every { period_ms: 7, first: None }), [1, 7, 0]);
        let civil = Trigger::Civil { hour: 9, minute: 30, zone: "Asia/Tokyo".to_string(), days: vec![Weekday::Monday, Weekday::Friday] };
        assert_eq!(positional(&civil)[0], 2);
        // The stored form names it, and reads it back.
        let stored = form::encode(&civil).unwrap();
        assert_eq!(form::decode::<Trigger>(&stored), Ok(civil.clone()));
        assert_eq!(civil.period_ms(), Some(DAY_MS));
        assert!(!civil.is_once());
    }

    #[test]
    fn t17_the_vault_level_is_where_a_job_fires_and_names_no_world() {
        // The declared place is a kind of location, never an id: no world's id can stand in for "the vault".
        assert_eq!(JobPlace::default(), JobPlace::Vault);
        assert_eq!(form::encode(&JobPlace::Vault).unwrap(), [&[form::FORM_V1, 0xa5][..], b"Vault"].concat());
        assert_eq!(form::encode(&JobPlace::Subject).unwrap(), [&[form::FORM_V1, 0xa7][..], b"Subject"].concat());
    }
}
