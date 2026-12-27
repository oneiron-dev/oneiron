//! Carries the jobs that are booked on the pool's cards. The pack decides which job has which card, whether it may
//! start and what it used ([`card`]). This module asks it what is due, starts and watches through the worker's port
//! by the rules of [`pool_io`], brings the files home, and lets go of a runtime its own job is done with.
//!
//! The order is what makes a crash safe: the start is written down, and then the worker is told. From there on a job
//! is only watched, by the next process of this host too, and none is started twice.

use super::{Carrier, row};
use crate::outside::local_scope::measure::{CapacityReport, Footprint, Supply};
use crate::outside::pool_worker::{Site, Worker};
use crate::pool_io::{self, Bytes, Card, Device, Member, PortError, Runtime, Settings};
use crate::pool_io::{Status, Storage, Turn};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_gate::Gate;
use core_gate::types::Times;
use core_pack_api::decls::grant::Holder;
use core_rows::scope::{Moment, Place};
use core_rows::store::{RowKey, View};
use pack_gpu_jobs::fleet::card::{
    self, Begun, Exit, Facts, Files, How, Missed, Next, Run, Stage, Word,
};
use pack_gpu_jobs::fleet::pool;
use pack_gpu_jobs::forms::StopKind;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::mem::discriminant;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// A job this process has in hand.
struct InHand {
    card: Id,
    booking: pool_io::Booking,
    /// The strongest stop its worker was asked for.
    stop: Option<StopKind>,
}

/// The worker's port and the home of what comes back, for the machine that carries the pool.
pub struct Desk {
    worker: Arc<dyn Worker>,
    home: Mutex<Box<dyn Storage + Send>>,
    settings: Settings,
    /// By order. Whether one was started is the pack's row alone.
    watched: Mutex<BTreeMap<Id, InHand>>,
}

impl Desk {
    /// A job's files come to `home` under the id of its order.
    pub fn new(worker: Arc<dyn Worker>, home: Box<dyn Storage + Send>) -> Desk {
        Desk {
            worker,
            home: Mutex::new(home),
            settings: Settings::default(),
            watched: Mutex::new(BTreeMap::new()),
        }
    }

    fn watched(&self) -> MutexGuard<'_, BTreeMap<Id, InHand>> {
        self.watched.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The job as this process has it in hand on this card.
    fn take(&self, order: Id, on: Id) -> Option<InHand> {
        self.watched().remove(&order).filter(|job| job.card == on)
    }
}

fn seconds(now: Times) -> u64 {
    now.recording.0 / 1_000
}

fn mode(next: &Next) -> pool_io::Mode {
    match next.booking.how {
        How::Direct { .. } => pool_io::Mode::Direct,
        How::Named { .. } | How::Shared { .. } => pool_io::Mode::Held,
    }
}

fn device(next: &Next) -> Device {
    if next.booking.gpu {
        Device::Gpu
    } else {
        Device::CpuOnly
    }
}

/// What the vault said to the start of a job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Said {
    /// It is written down. Whatever the worker answers after that, the job counts as started.
    Go,
    /// Something is missing, and that is written down.
    Held,
    /// It did not take the call.
    Barred,
}

/// One job on one runtime, as the rules of `pool_io` reach it.
struct Port<'a> {
    carrier: &'a Carrier,
    desk: &'a Desk,
    gate: &'a mut Gate,
    now: Times,
    next: &'a Next,
    card: Id,
    site: Site,
    /// The provider confirmed that the runtime is gone.
    gone: bool,
    /// What the worker showed with its last status.
    facts: Option<Facts>,
    /// None: the vault was not asked to start it.
    said: Option<Said>,
}

impl Runtime for Port<'_> {
    fn status(&mut self, _booking: &str) -> Status {
        let worker = &self.desk.worker;
        let mut seen = worker.status(&self.site, self.next.order, self.now.recording);
        if self.said.is_none() {
            // A worker that does not say what it holds a job to is not ready for one.
            self.facts = worker.facts(&self.site);
            seen.ready &= self.facts.is_some();
        }
        if self.gone {
            seen.card = Card::Gone;
            seen.stream = false;
        }
        seen
    }

    fn start(&mut self, _booking: &str) -> Result<(), PortError> {
        let facts = self.facts.take().ok_or(PortError)?;
        let start = card::Start {
            generation: self.carrier.generation,
            order: self.next.order,
            card: self.card,
            facts,
        };
        let booker = Some(Holder::person(self.next.booking.booker));
        let place = self.next.place;
        let gate = &mut *self.gate;
        let said = self
            .carrier
            .call_at(gate, card::START, &start, booker, place, self.now);
        let begun = said.and_then(|out| postcard::from_bytes(&out).ok());
        self.said = Some(match begun {
            Some(Begun::Go(_)) => Said::Go,
            Some(Begun::Held(_)) => Said::Held,
            None => Said::Barred,
        });
        match begun {
            Some(Begun::Go(job)) => {
                let start = || self.desk.worker.start(&self.site, &job);
                match core_gate::effect::SendPermit::current() {
                    Some(permit) => permit.present(start).ok_or(PortError)?,
                    // Local pump of a card already booked by the vault, never a purchase.
                    None => start(),
                }
            }
            _ => Err(PortError),
        }
    }

    fn attach(&mut self, _booking: &str, out: u64, err: u64) -> Result<(), PortError> {
        let worker = &self.desk.worker;
        worker.attach(&self.site, self.next.order, out, err)
    }

    fn replace_dispatcher(&mut self, _booking: &str) -> Result<(), PortError> {
        let worker = &self.desk.worker;
        worker.replace_dispatcher(&self.site, self.next.order)
    }
}

/// The parts of one job's files, read from its worker.
struct Parts<'a> {
    worker: &'a dyn Worker,
    site: &'a Site,
    job: Id,
}

impl Bytes for Parts<'_> {
    fn read(&mut self, part: &str) -> Result<Vec<u8>, PortError> {
        self.worker.read(self.site, self.job, part)
    }
}

/// The runtime of a card, and whether its provider confirmed that it is gone.
fn site(gate: &Gate, card: Id) -> Option<(Site, bool)> {
    let key = RowKey::by_id(pool::ASSIGNMENT, card);
    let there: pool::Assignment = row(&gate.store_snapshot(), &key)?;
    let site = Site {
        account: there.intent.choice.account,
        runtime: there.runtime,
    };
    Some((site, there.ended.is_some()))
}

impl Carrier {
    /// Moves every booking that the rows alone move, and answers what is to be done for each: a job that needs a
    /// runtime of its own has its want with the pool after this.
    pub(super) fn look_at_jobs(&self, gate: &mut Gate, now: Times) -> Vec<Next> {
        let booked = gate.store_snapshot().scan(&card::BOOKING, &[]);
        if self.desk.is_none() || booked.is_empty() {
            return Vec::new();
        }
        let due = self.call(gate, card::DUE, &self.generation, now);
        let due: Option<Vec<Next>> = due.and_then(|out| postcard::from_bytes(&out).ok());
        let mut jobs = Vec::new();
        for next in due.unwrap_or_default() {
            if next.moves {
                jobs.extend(self.turn(gate, &next, Word::Look, now));
            } else {
                jobs.push(next);
            }
        }
        jobs
    }

    /// Starts, watches, stops, brings home and lets go. A pass sees to a booking once at each stage it reaches, and
    /// once more when it is next on its card, so a card that comes free has its next job in the same pass.
    pub(super) fn see_to_jobs(&self, gate: &mut Gate, now: Times) {
        let Some(desk) = &self.desk else { return };
        let mut seen = HashSet::new();
        let mut learned = true;
        while learned {
            let mut jobs = self.look_at_jobs(gate, now);
            let stands = |order: &Id| jobs.iter().any(|next| next.order == *order);
            desk.watched().retain(|order, _| stands(order));
            jobs.retain(|next| seen.insert((next.order, discriminant(&next.stage), next.first)));
            learned = false;
            for next in &jobs {
                learned |= self.learn(desk, gate, next, now);
            }
        }
    }

    /// Sees to one booking, and tells the vault what was learned of it. Whether anything was.
    fn learn(&self, desk: &Desk, gate: &mut Gate, next: &Next, now: Times) -> bool {
        for card in &next.let_go {
            if let Some((site, false)) = site(gate, *card) {
                desk.worker.let_go(&site);
            }
        }
        let word = self.see_to(desk, gate, next, now);
        word.is_some_and(|word| self.turn(gate, next, word, now).is_some())
    }

    fn turn(&self, gate: &mut Gate, next: &Next, word: Word, now: Times) -> Option<Next> {
        let turn = card::Turn {
            generation: self.generation,
            order: next.order,
            word,
        };
        let out = self.call_at(gate, card::TURN, &turn, None, next.place, now)?;
        postcard::from_bytes(&out).ok()
    }

    /// Does what the booking needs where it stands. It answers what was learned of it, if anything was.
    fn see_to(&self, desk: &Desk, gate: &mut Gate, next: &Next, now: Times) -> Option<Word> {
        match &next.stage {
            Stage::Queued { card } if next.first => self.begin(desk, gate, next, *card, now),
            Stage::Started(run) => self.watch(desk, gate, next, run, now),
            Stage::Returning { run, files, .. } => {
                let came = bring_home(desk, gate, next, run)?;
                (files.as_ref() != Some(&came)).then_some(Word::Returned(came))
            }
            Stage::Waiting | Stage::Queued { .. } | Stage::Over { .. } => None,
        }
    }

    /// Starts the job when the worker is ready. The time in which it must be ready counts from the moment the job
    /// was next on its card.
    fn begin(
        &self,
        desk: &Desk,
        gate: &mut Gate,
        next: &Next,
        card: Id,
        now: Times,
    ) -> Option<Word> {
        let (site, gone) = site(gate, card)?;
        let name = next.order.to_hex();
        let fresh = || InHand {
            card,
            booking: pool_io::Booking::new(&name, mode(next), device(next), seconds(now)),
            stop: None,
        };
        let mut job = desk.take(next.order, card).unwrap_or_else(fresh);
        let mut port = Port {
            carrier: self,
            desk,
            gate,
            now,
            next,
            card,
            site,
            gone,
            facts: None,
            said: None,
        };
        let missed = |why| Some(Word::Missed { card, why });
        match pool_io::recover(&mut job.booking, &desk.settings, seconds(now), &mut port) {
            Turn::Requeue => return missed(Missed::NotReady),
            Turn::NoGpu => return missed(Missed::NoGpu),
            _ => {}
        }
        match port.said {
            Some(Said::Go) | None => {
                desk.watched().insert(next.order, job);
                None
            }
            // Nothing runs there, and the next time it is offered anew. A card that others may want is theirs now.
            Some(Said::Held) => (mode(next) == pool_io::Mode::Held).then_some(Word::Look),
            Some(Said::Barred) => Some(Word::Barred { card }),
        }
    }

    fn watch(
        &self,
        desk: &Desk,
        gate: &mut Gate,
        next: &Next,
        run: &Run,
        now: Times,
    ) -> Option<Word> {
        let (site, gone) = site(gate, run.card)?;
        let name = next.order.to_hex();
        let since = run.at.0 / 1_000;
        // The process that had it in hand before asked for the stop that stands, as far as this one can tell.
        let known = || InHand {
            card: run.card,
            booking: pool_io::Booking::resumed(
                &name,
                mode(next),
                device(next),
                since,
                seconds(now),
            ),
            stop: next.stop,
        };
        let mut job = desk.take(next.order, run.card).unwrap_or_else(known);
        let (out, err) = desk.worker.received(&site, next.order);
        job.booking.received(out, err);
        let mut port = Port {
            carrier: self,
            desk,
            gate,
            now,
            next,
            card: run.card,
            site,
            gone,
            facts: None,
            said: Some(Said::Go),
        };
        let turn = pool_io::recover(&mut job.booking, &desk.settings, seconds(now), &mut port);
        let exit = match turn {
            Turn::Ended(code) => Exit::Code(code),
            Turn::RunnerError => {
                // Whatever is left of it must not run beside the next job on the card.
                let worker = &desk.worker;
                worker.stop(&port.site, next.order, StopKind::Force);
                Exit::RunnerError
            }
            Turn::Lost => Exit::Lost,
            Turn::Waiting | Turn::Requeue | Turn::NoGpu | Turn::Running => {
                // Only now, so that a job that had ended by itself is not told as stopped.
                job.stop = job.stop.max(next.stop);
                if let Some(kind) = job.stop {
                    desk.worker.stop(&port.site, next.order, kind);
                }
                desk.watched().insert(next.order, job);
                return None;
            }
        };
        Some(Word::Ended {
            exit,
            held_ms: job.booking.usage_s().saturating_mul(1_000),
            stopped: job.stop,
        })
    }
}

/// Brings the job's files home. A file its workload does not name stays where it is. None: the worker did not say
/// what there is, or offered something that is not what it says.
fn bring_home(desk: &Desk, gate: &Gate, next: &Next, run: &Run) -> Option<Files> {
    let (site, _) = site(gate, run.card)?;
    let offered = desk.worker.members(&site, next.order)?.into_iter();
    let members: Vec<Member> = offered
        .filter(|member| next.outputs.contains(&member.name))
        .collect();
    let mut parts = Parts {
        worker: &*desk.worker,
        site: &site,
        job: next.order,
    };
    let mut home = desk.home.lock().unwrap_or_else(PoisonError::into_inner);
    let to = next.order.to_hex();
    let came = pool_io::return_files(&to, &members, &desk.settings, &mut parts, &mut **home);
    let receipt = came.ok()?;
    Some(Files {
        home_bytes: receipt.home,
        left: receipt.retained,
    })
}

pub const QUEUED: Name = Name::new("program.admit_queued");
pub const STALE: Name = Name::new("program.admit_stale_facts");
pub const FUNDING: Name = Name::new("program.paid_funding_required");
pub const FENCED: Name = Name::new("program.fence_stale_authority");
pub const WEDGED: Name = Name::new("program.stall_wedged");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ranking {
    HomePrepaidWarmFirst,
    WarmFirst,
    HeadroomFirst,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StalePolicy {
    Reprobe,
    Degraded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Recovery {
    InspectCheckpointTerminate,
    CheckpointOnly,
    ObserveOnly,
}

/// The pack's resolved envelope, separate from any placement or retry proposal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Policy {
    #[serde(rename = "program.funding.max_new_spend")]
    pub spend: u64,
    #[serde(rename = "program.admit.min_disk_headroom_bytes")]
    pub disk: u64,
    #[serde(rename = "program.admit.min_ram_headroom_bytes")]
    pub ram: u64,
    #[serde(rename = "program.admit.stale_report_ms")]
    pub stale_ms: u64,
    #[serde(rename = "program.admit.stale_policy")]
    pub stale: StalePolicy,
    #[serde(rename = "program.admit.rank_order")]
    pub rank: Ranking,
    #[serde(rename = "program.stall.policy")]
    pub recovery: Recovery,
    #[serde(rename = "program.stall.zero_progress_ms")]
    pub zero_ms: u64,
}

impl Default for Policy {
    /// Standalone sandbox calls have no vault and cannot authorize new spend.
    fn default() -> Self {
        Self {
            spend: 0,
            disk: 2 << 30,
            ram: 1 << 30,
            stale_ms: 60_000,
            stale: StalePolicy::Reprobe,
            rank: Ranking::HomePrepaidWarmFirst,
            recovery: Recovery::InspectCheckpointTerminate,
            zero_ms: 300_000,
        }
    }
}

/// A Decision Point can request a specific member of the authorized fleet,
/// or tighten the gates. It cannot write its own grant or relax a margin.
#[derive(Clone, Copy, Debug)]
pub struct Decision {
    pub limits: Policy,
    pub concurrency: u32,
    pub prefer: Option<Id>,
}

impl Decision {
    pub(crate) fn validate(&self, allowed: Policy, concurrency: u32) -> Result<(), Refusal> {
        let p = self.limits;
        if p.rank != allowed.rank
            || p.recovery != allowed.recovery
            || (p.stale != allowed.stale && p.stale != StalePolicy::Reprobe)
            || p.disk < allowed.disk
            || p.ram < allowed.ram
            || p.spend > allowed.spend
            || p.stale_ms > allowed.stale_ms
            || p.stale_ms < 1_000
            || p.zero_ms < allowed.zero_ms
            || p.zero_ms == 0
            || self.concurrency == 0
            || self.concurrency > concurrency
        {
            return Err(Refusal::new(
                QUEUED,
                "decision outside the scoped admission grant",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StartKind {
    Shell,
    Pack,
    Test,
    Scheduled,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Compile {
    pub order: Id,
    pub kind: StartKind,
    pub need: Footprint,
    pub requires: Vec<String>,
    pub affinity: Option<Id>,
}

/// A grant is issued by the booking desk, not by the provider reporting free
/// resources. A second decision (including a retry) uses the same checks.
pub struct Admission {
    pub(crate) place: Place,
    pub(crate) limits: Policy,
    pub(crate) concurrency: u32,
    pub(crate) peers: Vec<Id>,
}

impl Admission {
    pub fn at(
        read: &core_gate::types::ReadState,
        place: Place,
        peers: Vec<Id>,
        concurrency: u32,
    ) -> Result<Self, Refusal> {
        use core_pack_api::decls::setting::Value;
        let invalid = || Refusal::new(QUEUED, "unsettled program admission settings");
        let mut fields = serde_json::to_value(Policy::default()).expect("policy");
        for (name, value) in fields.as_object_mut().expect("settings") {
            let key = Name::parse(name).map_err(|_| invalid())?;
            *value = match core_gate::effective_setting_value(read, &key, place, None) {
                Some((Value::Int(n), _)) => n.into(),
                Some((Value::Text(s), _)) => s.into(),
                _ => return Err(invalid()),
            };
        }
        let limits = serde_json::from_value(fields).map_err(|_| invalid())?;
        Ok(Self {
            place,
            limits,
            concurrency,
            peers,
        })
    }

    pub fn decision(&self) -> Decision {
        Decision {
            limits: self.limits,
            concurrency: self.concurrency,
            prefer: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placement {
    pub report: CapacityReport,
    pub age_ms: u64,
    pub degraded: bool,
    pub limits: Policy,
    pub concurrency: u32,
}

impl Placement {
    fn rank(&self, decision: Decision, affinity: Option<Id>) -> (bool, bool, bool, u64, Id, Id) {
        let r = &self.report;
        let paid = matches!(r.supply, Supply::Paid(_));
        let cold = affinity.is_none() || r.warm != affinity;
        let less_ram = u64::MAX - (r.quota.ram - r.reserved.ram);
        let (first, second, last) = match decision.limits.rank {
            Ranking::HomePrepaidWarmFirst => (paid, cold, less_ram),
            Ranking::WarmFirst => (cold, paid, less_ram),
            Ranking::HeadroomFirst => (false, false, less_ram),
        };
        (
            decision.prefer.is_some_and(|peer| peer != r.peer),
            first,
            second,
            last,
            r.peer,
            r.slot,
        )
    }
}

pub(crate) fn place_compile(
    job: &Compile,
    decision: Decision,
    now: Moment,
    offers: Vec<CapacityReport>,
    funded: impl Fn(&CapacityReport) -> bool,
) -> Result<Placement, Refusal> {
    let limits = decision.limits;
    let mut refusal = Refusal::new(
        QUEUED,
        "no compatible compile slot or insufficient headroom",
    );
    let need = job.need;
    if need.tokens == 0 || need.tokens > decision.concurrency {
        return Err(Refusal::new(QUEUED, "jobserver demand exceeds grant"));
    }
    let fitting = offers.into_iter().filter_map(|r| {
        let fits = |free: u64, held, request, margin| {
            free.checked_sub(held)?
                .checked_sub(request)?
                .checked_sub(margin)
        };
        if !job
            .requires
            .iter()
            .all(|tool| r.capabilities.contains(tool))
            || r.quota
                .tokens
                .min(decision.concurrency)
                .saturating_sub(r.reserved.tokens)
                < need.tokens
            || fits(r.quota.ram, r.reserved.ram, need.ram, limits.ram).is_none()
            || fits(r.quota.disk, r.reserved.disk, need.disk, limits.disk).is_none()
        {
            return None;
        }
        let age_ms = now.0.checked_sub(r.measured.0);
        if age_ms.is_none() || (age_ms? > limits.stale_ms && limits.stale == StalePolicy::Reprobe) {
            refusal = Refusal::new(STALE, format!("reprobe slot {}", r.slot));
            return None;
        }
        if matches!(r.supply, Supply::Paid(_)) && (limits.spend == 0 || !funded(&r)) {
            refusal = Refusal::new(
                FUNDING,
                "no authorized quote and Line reservation for this slot",
            );
            return None;
        }
        Some(Placement {
            report: r,
            age_ms: age_ms?,
            degraded: age_ms? > limits.stale_ms,
            limits,
            concurrency: decision.concurrency,
        })
    });
    fitting
        .min_by_key(|p| p.rank(decision, job.affinity))
        .ok_or(refusal)
}
