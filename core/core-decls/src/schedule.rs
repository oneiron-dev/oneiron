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
    /// it", ARCH-0086 1.1). The job is armed from the key's value in force, and armed again when it changes: an Int
    /// is the period in milliseconds (one or more); a map is `{every_ms, first_at_ms?}`, `{at_ms}` or a wall time.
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
    /// One period of the trigger the row is armed with (need COACH-LAPSE-CADENCE): a job whose cadence is a key
    /// lapses after one cadence, whatever the key holds. An arming whose trigger fires once has no cadence and is
    /// refused. Added last, so the bytes of the two above do not move.
    Cadence,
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

/// What a firing of a declarative job does (need G22): the core calls `verb` and builds its input from `args`, so a
/// pack with no body can declare a job. A job without one is run as the verb of its own name (its pack's body).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum JobAction {
    /// One call of `verb` (a verb of the core's or of another pack's in force), judged where any caller's call of
    /// that verb is judged: its own power, class, place and line, under the job's Grant at the firing. Its input's
    /// `args` are the bytes of `args`, one after another, each in the positional stored form a verb's input is read
    /// in: a source per field of the verb's input, in the field order. It can NOT name a verb only the core calls,
    /// carry a caller's words or a source the declaration does not pin.
    Call { verb: Name, args: Vec<ArgSource> },
}

/// Where one field of a declarative job's call comes from, pinned in the declaration (need G22). Each is read at the
/// firing, never at the arming, and none is stored in the due row: a reader of the due rows sees no recipe and no
/// value of a Setting. A source can NOT reach a row, a file or a key of another pack, nor a caller's words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArgSource {
    /// Bytes the declaration fixes, already in the positional form (one field or more, an option's tag included).
    Literal(#[serde(with = "core_rows::form::bytes")] Vec<u8>),
    /// The subject the arming named and the Gate judged visible to the armer (an `Id`); a firing with none is refused.
    Subject,
    /// The place the firing is judged at (a `Place`).
    Place,
    /// The pinned hash (`ContentHash`) of the file the pack itself declares at this path in its `files`.
    FilePin(String),
    /// The value in force of the pack's own Setting key, at the firing's place, as its plain type: a Bool, an Int
    /// (`i64`), a Text or a Name (a string). The key is NORMAL and of one of those four types (need
    /// DREAM-MODEL-FROM-KEY: the one switch of a pack reaches the call). The value reaches the call UNCHANGED: the
    /// key holds the target field's own unit (a share in thousandths where the verb takes thousandths); the core
    /// converts nothing.
    Setting(Name),
    /// The id (`Id`) of the agent the pack brings under this name, while admitted (need G30).
    Agent(Name),
    /// The Run work row of this occurrence, the same on a retry and distinct at the next firing.
    FiringRow,
    /// A row under the pack's own prefix, keyed by the hash of its declared file in force.
    FilePinRow { table: Name, path: String },
    /// The recording moment plus nonnegative milliseconds from a normal Int key.
    FiringMomentPlusSetting(Name),
    /// A normal Int key in range, encoded as an unsigned `u32` rather than a signed `i64`.
    SettingU32(Name),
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
    /// Need G22: the call a firing makes. `None`: the verb of the job's name, in its pack's body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<JobAction>,
    /// Need COACH-JOB-SWITCH: a Bool key of the pack's own that switches the job. While its value in force is false
    /// the job is not armed and nothing fires; switched on, it is armed as its declaration says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub switch: Option<Name>,
    /// The one stated exception to the rule that a firing runs under its pack's own Grant alone:
    /// a firing of this job runs the program its armer pinned at the arming as the armer, through
    /// the code-mode door with nobody present, while the pack's own code at the firing stays under
    /// the pack's own Grant alone.
    #[serde(default, skip_serializing_if = "is_false")]
    pub runs_armers_program: bool,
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
            action: None,
            switch: None,
            runs_armers_program: false,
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
    /// Need G22: a firing calls `verb` with the input built from `args`, in place of a body's verb of the job's name.
    pub fn calls(mut self, verb: Name, args: Vec<ArgSource>) -> JobDecl {
        self.action = Some(JobAction::Call { verb, args });
        self
    }
    /// Need COACH-JOB-SWITCH: armed only while the pack's own Bool key `key` is true in force.
    pub fn switched_by(mut self, key: Name) -> JobDecl {
        self.switch = Some(key);
        self
    }
    /// The verb a firing calls: the declared call's, or the job's own name.
    pub fn verb_called(&self) -> &Name {
        match &self.action {
            Some(JobAction::Call { verb, .. }) => verb,
            None => &self.name,
        }
    }
    /// A run of it can make money leave.
    pub fn paid(mut self) -> JobDecl {
        self.paid = true;
        self
    }
    /// A firing runs the program its armer pinned at the arming as the armer, through the
    /// code-mode door with nobody present; the pack's own code stays under the pack's own Grant.
    pub fn runs_armers_program(mut self) -> JobDecl {
        self.runs_armers_program = true;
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

    /// The Setting keys this job names: its cadence, its lapse window, its switch and the keys its call reads.
    pub fn keys(&self) -> Vec<Name> {
        let mut keys = Vec::new();
        if let When::Setting(key) = &self.when {
            keys.push(key.clone());
        }
        if let Late::Lapse(LapseAfter::Setting(key)) = &self.late {
            keys.push(key.clone());
        }
        keys.extend(self.switch.iter().cloned());
        if let Some(JobAction::Call { args, .. }) = &self.action {
            keys.extend(args.iter().filter_map(|a| match a {
                ArgSource::Setting(key)
                | ArgSource::FiringMomentPlusSetting(key)
                | ArgSource::SettingU32(key) => Some(key.clone()),
                _ => None,
            }));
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
    ///
    /// # Panics
    /// Panics if a moment or period does not fit a Setting integer. For caller-supplied
    /// triggers use [`Self::try_to_value`].
    pub fn to_value(&self) -> Value {
        self.try_to_value().expect("trigger milliseconds must fit in an i64")
    }

    /// Returns `None` if a moment or period cannot be represented without changing it.
    pub fn try_to_value(&self) -> Option<Value> {
        let mut map = BTreeMap::new();
        let int = |m: u64| i64::try_from(m).ok().map(Value::Int);
        match self {
            Trigger::At(at) => {
                map.insert("at_ms".to_string(), int(at.0)?);
            }
            Trigger::Every { period_ms, first } => {
                map.insert("every_ms".to_string(), int(*period_ms)?);
                if let Some(first) = first {
                    map.insert("first_at_ms".to_string(), int(first.0)?);
                }
            }
            Trigger::Civil { hour, minute, zone, days } => {
                map.insert("hour".to_string(), Value::Int(i64::from(*hour)));
                map.insert("minute".to_string(), Value::Int(i64::from(*minute)));
                map.insert("zone".to_string(), Value::Text(zone.clone()));
                map.insert("days".to_string(), Value::List(days.iter().map(|d| Value::Text(d.word().to_string())).collect()));
            }
        }
        Some(Value::Map(map))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_rows::form;

    const DIGEST: Name = Name::new("notes.digest");
    const POWER: Name = Name::new("notes.digest.run");

    #[test]
    fn trigger_try_to_value_rejects_u64_above_i64_max_without_saturating() {
        let max = i64::MAX as u64;
        let at = Trigger::At(Moment(max)).try_to_value().unwrap();
        assert_eq!(at.as_map().unwrap()["at_ms"], Value::Int(i64::MAX));
        for trigger in [
            Trigger::At(Moment(max + 1)),
            Trigger::Every { period_ms: max + 1, first: None },
            Trigger::Every { period_ms: 1, first: Some(Moment(max + 1)) },
        ] {
            assert_eq!(trigger.try_to_value(), None);
        }
    }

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

    /// Need G22: a declarative job with every source, its switch and the cadence lapse reads back from its stored
    /// form (a literal is one binary), and a job without them keeps the bytes it had.
    #[test]
    fn g22_a_job_that_declares_its_call_reads_back_and_an_old_job_keeps_its_bytes() {
        let sources = vec![
            ArgSource::Literal(vec![1, 0, 7]),
            ArgSource::Subject,
            ArgSource::Place,
            ArgSource::FilePin("recipes/issues.md".into()),
            ArgSource::Setting(Name::new("notes.model")),
            ArgSource::Agent(Name::new("notes.coach")),
        ];
        let declared = JobDecl::new(DIGEST, When::PerArming).calls(Name::new("dispatch.wake"), sources).switched_by(Name::new("notes.digest.on")).lapse_after(LapseAfter::Cadence);
        assert_eq!(form::decode::<JobDecl>(&form::encode(&declared).unwrap()), Ok(declared.clone()));
        assert_eq!(declared.verb_called(), &Name::new("dispatch.wake"));
        assert_eq!(declared.keys(), [Name::new("notes.digest.on"), Name::new("notes.model")]);
        let old = form::encode(&JobDecl::new(DIGEST, When::Every { period_ms: 60_000 })).unwrap();
        for field in ["action", "switch", "runs_armers_program"] {
            assert!(!old.windows(field.len()).any(|w| w == field.as_bytes()), "{field} is not in the bytes of an old job");
        }
        let watch = JobDecl::new(DIGEST, When::PerArming).at_its_subject().runs_armers_program();
        assert!(watch.runs_armers_program);
        assert_eq!(form::decode::<JobDecl>(&form::encode(&watch).unwrap()), Ok(watch));
    }

    #[test]
    fn job_agent_b1_wake_sources_round_trip_and_name_their_setting_keys() {
        const MODEL: Name = Name::new("notes.model");
        const WRAP: Name = Name::new("notes.wrap_ms");
        const SHARE: Name = Name::new("notes.share");
        let args = vec![
            ArgSource::FiringRow,
            ArgSource::FilePinRow {
                table: Name::new("notes.recipe"),
                path: "recipes/issues.md".into(),
            },
            ArgSource::FiringMomentPlusSetting(WRAP),
            ArgSource::Setting(MODEL),
            ArgSource::SettingU32(SHARE),
        ];
        for source in &args {
            let stored = form::encode(source).unwrap();
            assert_eq!(form::decode::<ArgSource>(&stored).unwrap(), *source);
        }
        let job = JobDecl::new(DIGEST, When::PerArming).calls(Name::new("dispatch.wake"), args);
        assert_eq!(job.keys(), [WRAP, MODEL, SHARE]);
    }

    #[test]
    fn stored_jobs_and_their_individual_fields_agree() {
        for n in 0..5_000u64 {
            // Cover both sides of MessagePack integer widths, including the full u64 range.
            let period = match n / 5 {
                0 => u64::MAX,
                1 => u64::from(u32::MAX),
                2 => u64::from(u32::MAX) + 1,
                3 => 65_535,
                4 => 65_536,
                n => n - 4,
            };
            let mut job = match n % 5 {
                0 => JobDecl::new(DIGEST, When::Every { period_ms: period }),
                1 => JobDecl::new(DIGEST, When::Deadline),
                2 => JobDecl::new(DIGEST, When::PerArming),
                3 => JobDecl::new(DIGEST, When::Setting(Name::new("notes.cadence"))),
                _ => JobDecl::hearing(DIGEST).in_stretches_of(n as u32),
            };
            if n & 1 != 0 {
                let args = vec![ArgSource::Literal(period.to_le_bytes().to_vec()), ArgSource::Place];
                job = job.calls(Name::new("dispatch.wake"), args);
            }
            if n & 2 != 0 {
                job = job.switched_by(Name::new("notes.digest.on"));
            }
            if n & 4 != 0 {
                job = job.at_its_subject();
            }
            let mut stored = form::encode(&job).unwrap();
            let decoded = form::decode::<JobDecl>(&stored).unwrap();
            assert_eq!(decoded, job);
            assert_eq!(form::encode(&decoded).unwrap(), stored);
            assert_eq!(form::field::<When>(&stored, "when").unwrap(), job.when);
            stored.push(0);
            assert_eq!(form::decode::<JobDecl>(&stored), Err(form::FormError::NotCanonical));
            assert!(form::field::<When>(&stored, "when").is_err());
        }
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
}
