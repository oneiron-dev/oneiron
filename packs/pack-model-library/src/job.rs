//! What the library asks of the house's GPU queue: held until an operator approves it, returned
//! once.
//!
//! Nothing runs from here. The host makes the ordinary bound ticket of the GPU jobs pack from an
//! APPROVED row, and that pack places and runs it under its own checks. A row holds ids, digests
//! and moments, never the words of a goal, a rule or a result. What was asked for is never written
//! again: a step of a job replaces its stage alone. Each limit is the Owner's Setting on the vault;
//! one he did not set reads "not set", and no figure of the pack's stands in for it.

use crate::catalogue::{args, cap, encode, literal, scoped_read, unreadable};
use crate::forms::{Entry, Hub, Read};
use crate::{
    ACTIVE_JOBS, ENTRY_DIGEST, FACTS_PER_DAY, GPU_MACHINES, GPU_MS_PER_DAY, JOB, JOB_APPROVE,
    JOB_CONFLICT, JOB_HELD, JOB_INVALID, JOB_OVER_LIMIT, JOB_REQUEST, JOB_RETURN, JOB_SNAPSHOT,
    JOB_UNKNOWN, OWNER_REQUIRED, RUN_MS_PER_JOB, STALE_REVISION,
};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::schedule::DAY_MS;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls, FormWalker};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const ASK: Name = Name::new("library.form.job_ask");
pub const APPROVE: Name = Name::new("library.form.job_approve");
pub const RETURN: Name = Name::new("library.form.job_return");
pub const MOVED: Name = Name::new("library.form.job_moved");
pub const QUERY: Name = Name::new("library.form.job_query");
pub const JOBS: Name = Name::new("library.form.jobs");

/// The hash of a file's bytes, as a ticket's inputs carry it.
pub type Digest = [u8; 32];

/// One thing a design rests on: what it is for, and what it hashes to. Its words stay where they
/// are kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    pub role: String,
    pub digest: Digest,
}

/// What a run is judged by, complete before the run is asked for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Design {
    /// The revision of this place's plan it was drawn from.
    pub plan: Id,
    /// The plan entry under study, by its [`entry_digest`].
    pub entry: Id,
    /// The rule the verdict follows.
    pub rule: Digest,
    pub evidence: Vec<Evidence>,
}

/// The two presets. Each names an existing pin; neither is a kind of work.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Preset {
    /// A run on this many GPUs of the one named machine.
    Gpu { gpus: u32 },
    /// A run that takes at most this many facts and claims no GPU.
    Facts { facts: u32 },
}

/// A job as it is asked for. The whole of it is frozen under `ticket`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ask {
    /// The ticket's own id: a call made again under it is the same call.
    pub ticket: Id,
    pub preset: Preset,
    /// The pinned workload.
    pub pin: Id,
    pub design: Design,
    /// The request note, and its version when the design was frozen.
    pub request: Id,
    pub revision: Id,
    /// The one machine it may run on.
    pub machine: Id,
    /// The dispatched goal.
    pub goal: Digest,
    /// The longest it may run, in milliseconds.
    pub run_ms: u64,
    /// The ticket's return path.
    pub returns_to: Id,
}

/// An operator's yes, for exactly the job it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Approve {
    pub ticket: Id,
    pub snapshot: Id,
}

/// How a job ends for the library.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum End {
    /// The queue's published result, by reference. What it says stays under the queue's own reads.
    Result { handle: Id, digest: Digest },
    /// There is no result, and the word it ended in.
    Negative { why: Name },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Return {
    pub ticket: Id,
    pub end: End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Approval {
    pub by: Id,
    pub at: Moment,
}

/// Where a job stands. A result can stand only on an approval: there is no other way to write one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stage {
    /// No operator has decided. It is counted, and nothing is booked for it.
    Held,
    /// The hold ended without a run.
    Withdrawn {
        by: Id,
        at: Moment,
        why: Name,
    },
    Approved(Approval),
    Returned {
        approval: Approval,
        by: Id,
        at: Moment,
        end: End,
    },
}

/// A job's row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Job {
    pub ask: Ask,
    pub who: Id,
    pub at: Moment,
    pub stage: Stage,
}

/// What each step of a job answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Moved {
    pub snapshot: Id,
    pub stage: Stage,
}

/// One job of this place, or all of them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Query {
    pub ticket: Option<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobSeen {
    /// What an operator approves.
    pub snapshot: Id,
    pub job: Job,
}

/// A limit as the Owner left it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Limit {
    #[serde(rename = "not set")]
    NotSet,
    AtMost(u64),
}

/// The machines a GPU job may name, as the Owner left them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Machines {
    #[serde(rename = "not set")]
    NotSet,
    Only(Vec<Id>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub gpu_ms_per_day: Limit,
    pub active: Limit,
    pub run_ms_per_job: Limit,
    pub facts_per_day: Limit,
    pub gpu_machines: Machines,
}

/// What jobs take up at one moment. An approved job counts against the day in full from its
/// approval until 24 hours after it came back: the pack sees no measured use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Counted {
    pub held: u64,
    pub held_gpu_ms: u64,
    pub held_facts: u64,
    pub active: u64,
    pub day_gpu_ms: u64,
    pub day_facts: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Jobs {
    pub policy: Policy,
    /// This place's own jobs. The limits are judged over the whole vault.
    pub counted: Counted,
    pub jobs: Vec<JobSeen>,
}

pub(crate) fn forms(w: &mut impl FormWalker) {
    w.form::<Ask>(ASK);
    w.form::<Approve>(APPROVE);
    w.form::<Return>(RETURN);
    w.form::<Moved>(MOVED);
    w.form::<Query>(QUERY);
    w.form::<Jobs>(JOBS);
}

/// A plan entry by its exact content: an edited entry is another one.
pub fn entry_digest(entry: &Entry) -> Id {
    Id::of(ENTRY_DIGEST, &[&encode(entry)])
}

/// What an operator approves: the ask, who made it and where. No step of the job moves it.
pub fn snapshot(place: &Place, job: &Job) -> Id {
    Id::of(
        JOB_SNAPSHOT,
        &[&encode(place), &encode(&job.who), &encode(&job.ask)],
    )
}

fn invalid(why: &str) -> Refusal {
    Refusal::new(JOB_INVALID, why)
}

fn conflict(why: &str) -> Refusal {
    Refusal::new(JOB_CONFLICT, why)
}

fn over(key: &Name) -> Refusal {
    let why = format!("the Owner's Setting {key} does not let this library job through");
    Refusal::new(JOB_OVER_LIMIT, why)
}

impl Ask {
    /// The GPU time and the facts it may take at the most.
    pub fn takes(&self) -> (u64, u64) {
        match self.preset {
            Preset::Gpu { gpus } => (self.run_ms.saturating_mul(gpus.into()), 0),
            Preset::Facts { facts } => (0, facts.into()),
        }
    }

    fn check(&self) -> Result<(), Refusal> {
        if self.takes() == (0, 0) || self.run_ms == 0 {
            return Err(invalid("a job says how long it may run and what it takes"));
        }
        let mut roles = BTreeSet::new();
        let plain = |role: &str| literal(role, "").is_ok() && !role.contains('/');
        let evidence = &self.design.evidence;
        if evidence.is_empty()
            || !evidence
                .iter()
                .all(|e| plain(&e.role) && roles.insert(&e.role))
        {
            return Err(invalid("evidence is one digest under each plain role"));
        }
        Ok(())
    }
}

impl Job {
    /// Whether its estimate still counts against the day.
    fn in_the_day(&self, now: Moment) -> bool {
        match self.stage {
            Stage::Held | Stage::Withdrawn { .. } => false,
            Stage::Approved(_) => true,
            Stage::Returned { at, .. } => now.0.saturating_sub(at.0) < DAY_MS,
        }
    }
}

impl Counted {
    fn of<'a>(jobs: impl Iterator<Item = &'a Job>, now: Moment) -> Counted {
        let mut sum = Counted::default();
        for job in jobs {
            let (gpu_ms, facts) = job.ask.takes();
            sum.active += u64::from(matches!(job.stage, Stage::Approved(_)));
            if job.stage == Stage::Held {
                sum.held += 1;
                sum.held_gpu_ms = sum.held_gpu_ms.saturating_add(gpu_ms);
                sum.held_facts = sum.held_facts.saturating_add(facts);
            }
            if job.in_the_day(now) {
                sum.day_gpu_ms = sum.day_gpu_ms.saturating_add(gpu_ms);
                sum.day_facts = sum.day_facts.saturating_add(facts);
            }
        }
        sum
    }
}

impl Limit {
    fn read(cx: &ActContext, key: &Name) -> Result<Limit, Refusal> {
        Ok(cap(cx, key)?.map_or(Limit::NotSet, Limit::AtMost))
    }

    fn holds(self, amount: u64, key: &Name) -> Result<(), Refusal> {
        match self {
            Limit::AtMost(most) if amount > most => Err(over(key)),
            _ => Ok(()),
        }
    }
}

impl Machines {
    fn read(cx: &ActContext) -> Result<Machines, Refusal> {
        let id = |value: &Value| Id::from_stored(&hex::decode::<33>(value.as_text()?)?);
        match cx.settings.get(&GPU_MACHINES) {
            None | Some(Value::Absent) => Ok(Machines::NotSet),
            Some(Value::List(ids)) => {
                let ids: Option<Vec<Id>> = ids.iter().map(id).collect();
                ids.map(Machines::Only).ok_or_else(unreadable)
            }
            _ => Err(unreadable()),
        }
    }
}

impl Policy {
    fn read(cx: &ActContext) -> Result<Policy, Refusal> {
        Ok(Policy {
            gpu_ms_per_day: Limit::read(cx, &GPU_MS_PER_DAY)?,
            active: Limit::read(cx, &ACTIVE_JOBS)?,
            run_ms_per_job: Limit::read(cx, &RUN_MS_PER_JOB)?,
            facts_per_day: Limit::read(cx, &FACTS_PER_DAY)?,
            gpu_machines: Machines::read(cx)?,
        })
    }
}

fn job_key(place: Place, ticket: Id) -> RowKey {
    RowKey::new(JOB, encode(&(place, ticket)))
}

/// A row as this act found it.
struct Stood {
    key: RowKey,
    version: Id,
    place: Place,
    job: Job,
}

/// Every library job of the vault with the limits in force. The limits are the vault's, so a
/// place's own rows are not enough to judge by. [`Book::shown`] alone answers rows, and it answers
/// this place's.
struct Book<'a> {
    cx: &'a ActContext,
    view: &'a dyn View,
    policy: Policy,
    rows: Vec<Stood>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Hold,
    Run,
}

pub(crate) fn call(
    verb: &Name,
    input: &[u8],
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
) -> Result<Answer, Refusal> {
    let book = Book::open(cx, view)?;
    if verb == &JOB_REQUEST {
        book.request(args(input)?)
    } else if verb == &JOB_APPROVE {
        book.approve(args(input)?)
    } else if verb == &JOB_RETURN {
        let owner = cx.actor_is_owner(&core.owners()?) && !core.called_by_a_body();
        book.give_back(args(input)?, owner)
    } else {
        Ok(book.shown(args(input)?))
    }
}

impl<'a> Book<'a> {
    fn open(cx: &'a ActContext, view: &'a dyn View) -> Result<Book<'a>, Refusal> {
        let stood = |(key, row): (Vec<u8>, core_pack_api::rows::store::Row)| {
            let job: Job = row.read_in_form().map_err(|_| unreadable())?;
            let key = RowKey::new(JOB, key);
            if row.kind != JOB || key != job_key(row.place, job.ask.ticket) {
                return Err(unreadable());
            }
            Ok(Stood {
                key,
                version: row.version(),
                place: row.place,
                job,
            })
        };
        Ok(Book {
            cx,
            view,
            policy: Policy::read(cx)?,
            rows: view
                .scan(&JOB, &[])
                .into_iter()
                .map(stood)
                .collect::<Result<_, _>>()?,
        })
    }

    /// The person who acts for themself, as a ticket's lead must.
    fn person(&self) -> Result<Id, Refusal> {
        let own = self.cx.actor == self.cx.for_whom;
        let person = self.cx.actor.person_id().filter(|_| own);
        person.ok_or_else(|| invalid("a step of a library job is a person's own act"))
    }

    fn find(&self, ticket: Id) -> Option<&Stood> {
        let key = job_key(self.cx.place, ticket);
        self.rows.iter().find(|stood| stood.key == key)
    }

    /// A job of another place reads as one that is not there.
    fn named(&self, ticket: Id) -> Result<&Stood, Refusal> {
        self.find(ticket).ok_or_else(|| {
            Refusal::new(JOB_UNKNOWN, "no library job stands here under this ticket")
        })
    }

    /// The entry under study stands in the head of the plan as the design saw it. A design is drawn
    /// from the head itself; the plan may move on around the entry after that.
    fn planned(&self, ask: &Ask, step: Step) -> Result<(), Refusal> {
        let plan = scoped_read(Read::default(), self.cx, self.view)?.plan;
        let plan = plan.ok_or_else(|| invalid("this place has no plan"))?;
        if step == Step::Hold && plan.digest != ask.design.plan {
            let why = "the design was not drawn from the head of this place's plan";
            return Err(Refusal::new(STALE_REVISION, why));
        }
        let gpu = matches!(ask.preset, Preset::Gpu { .. });
        let stands = |entry: &Entry| {
            entry_digest(entry) == ask.design.entry && !(gpu && entry.hub == Hub::NoWeights)
        };
        let here = plan.entries.iter().any(stands);
        here.then_some(())
            .ok_or_else(|| invalid("the plan of this place has no such entry to run now"))
    }

    /// Judges one more job against the limits in force, and pins each row it was counted beside.
    /// A hold is counted with the holds before it, so that asking cannot pile up past a day; it
    /// takes no active place, for nothing is booked. An approval counts what was approved.
    fn fits(&self, ask: &Ask, step: Step) -> Result<Batch, Refusal> {
        let now = self.cx.at;
        let mut used = Counted::of(self.rows.iter().map(|stood| &stood.job), now);
        if step == Step::Hold {
            used.day_gpu_ms = used.day_gpu_ms.saturating_add(used.held_gpu_ms);
            used.day_facts = used.day_facts.saturating_add(used.held_facts);
        } else {
            self.policy.active.holds(used.active + 1, &ACTIVE_JOBS)?;
        }
        let policy = &self.policy;
        policy.run_ms_per_job.holds(ask.run_ms, &RUN_MS_PER_JOB)?;
        match ask.takes() {
            (0, facts) => {
                let day = used.day_facts.saturating_add(facts);
                policy.facts_per_day.holds(day, &FACTS_PER_DAY)?;
            }
            (gpu_ms, _) => {
                if matches!(&policy.gpu_machines, Machines::Only(ids) if !ids.contains(&ask.machine))
                {
                    return Err(over(&GPU_MACHINES));
                }
                let day = used.day_gpu_ms.saturating_add(gpu_ms);
                policy.gpu_ms_per_day.holds(day, &GPU_MS_PER_DAY)?;
            }
        }
        let counted = |stood: &&Stood| stood.job.stage == Stage::Held || stood.job.in_the_day(now);
        let beside = self.rows.iter().filter(counted);
        Ok(beside
            .filter(|stood| stood.key != job_key(self.cx.place, ask.ticket))
            .fold(Batch::new(), |batch, stood| {
                batch.expect(stood.key.clone(), Expected::Version(stood.version))
            }))
    }

    /// Holds the job. The one who asks is its lead, and asking gives nobody leave to run it.
    fn request(&self, ask: Ask) -> Result<Answer, Refusal> {
        let who = self.person()?;
        if let Some(stood) = self.find(ask.ticket) {
            return if stood.job.ask == ask && stood.job.who == who {
                Ok(self.moved(&stood.job, Batch::new()))
            } else {
                Err(conflict("another library job stands under this ticket"))
            };
        }
        ask.check()?;
        self.planned(&ask, Step::Hold)?;
        let batch = self.fits(&ask, Step::Hold)?;
        let key = job_key(self.cx.place, ask.ticket);
        let job = Job {
            ask,
            who,
            at: self.cx.at,
            stage: Stage::Held,
        };
        self.write(key, Expected::Absent, job, batch)
    }

    /// The operator's yes: the plan, the scope and the limits are judged again as they are now, and
    /// the job is reserved in the same commit. The declaration lets no other body make this call.
    fn approve(&self, yes: Approve) -> Result<Answer, Refusal> {
        let by = self.person()?;
        let stood = self.named(yes.ticket)?;
        if snapshot(&self.cx.place, &stood.job) != yes.snapshot {
            return Err(conflict("this approval was given for another job"));
        }
        match stood.job.stage {
            Stage::Held => {}
            Stage::Approved(_) => return Ok(self.moved(&stood.job, Batch::new())),
            _ => return Err(conflict("this library job has ended")),
        }
        self.planned(&stood.job.ask, Step::Run)?;
        let batch = self.fits(&stood.job.ask, Step::Run)?;
        let at = self.cx.at;
        self.step(stood, Stage::Approved(Approval { by, at }), batch)
    }

    /// The one end of a job. The same end again is the same call.
    fn give_back(&self, back: Return, owner: bool) -> Result<Answer, Refusal> {
        let by = self.person()?;
        let stood = self.named(back.ticket)?;
        if by != stood.job.who && !owner {
            let why = "only the one who asked for a library job, or the Owner, returns it";
            return Err(Refusal::new(OWNER_REQUIRED, why));
        }
        let at = self.cx.at;
        let next = match (&stood.job.stage, back.end) {
            (Stage::Held, End::Negative { why }) => Stage::Withdrawn { by, at, why },
            (Stage::Held, End::Result { .. }) => {
                return Err(Refusal::new(JOB_HELD, "no operator has approved this job"));
            }
            (Stage::Approved(approval), end) => Stage::Returned {
                approval: *approval,
                by,
                at,
                end,
            },
            (Stage::Withdrawn { why, .. }, End::Negative { why: again }) if *why == again => {
                return Ok(self.moved(&stood.job, Batch::new()));
            }
            (Stage::Returned { end, .. }, again) if *end == again => {
                return Ok(self.moved(&stood.job, Batch::new()));
            }
            _ => return Err(conflict("this library job came back with another end")),
        };
        self.step(stood, next, Batch::new())
    }

    fn step(&self, stood: &Stood, stage: Stage, batch: Batch) -> Result<Answer, Refusal> {
        let job = Job {
            stage,
            ..stood.job.clone()
        };
        let is = Expected::Version(stood.version);
        self.write(stood.key.clone(), is, job, batch)
    }

    fn write(&self, key: RowKey, is: Expected, job: Job, batch: Batch) -> Result<Answer, Refusal> {
        let batch = batch.expect(key.clone(), is);
        let row = Draft::in_form(key, JOB, self.cx.place, &job).map_err(|_| unreadable())?;
        Ok(self.moved(&job, batch.put(row)))
    }

    fn moved(&self, job: &Job, batch: Batch) -> Answer {
        let output = encode(&Moved {
            snapshot: snapshot(&self.cx.place, job),
            stage: job.stage.clone(),
        });
        Answer {
            batch,
            output,
            ..Answer::default()
        }
    }

    /// The limits in force and this place's own jobs. A ticket of another place shows nothing.
    fn shown(&self, query: Query) -> Answer {
        let here = || {
            let jobs = self.rows.iter().filter(|s| s.place == self.cx.place);
            jobs.map(|stood| &stood.job)
        };
        let asked = |job: &&Job| query.ticket.is_none_or(|ticket| ticket == job.ask.ticket);
        let jobs = Jobs {
            policy: self.policy.clone(),
            counted: Counted::of(here(), self.cx.at),
            jobs: here()
                .filter(asked)
                .map(|job| JobSeen {
                    snapshot: snapshot(&self.cx.place, job),
                    job: job.clone(),
                })
                .collect(),
        };
        Answer {
            output: encode(&jobs),
            ..Answer::default()
        }
    }
}
