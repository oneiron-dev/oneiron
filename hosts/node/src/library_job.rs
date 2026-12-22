//! A library job as the ordinary bound order it runs under.
//!
//! The library pack keeps what was asked for as digests and waits for an operator; the GPU jobs
//! pack runs bound orders. This is the step between them, values in and values out: [`freeze`]
//! makes a preset the library's ask, [`prepare`] makes an APPROVED job the ordinary [`JobTicket`],
//! and [`filing`] makes the queue's published result the library's one return. Nothing here places
//! an order, calls a model or carries the words of the research: the ticket names its goal and its
//! frozen job by digest.

use crate::detached::is_plain_rel;
use crate::native_job::order_id_for_ticket;
use core_base::Id;
use core_base::fingerprint::{Purpose, file_hash};
use core_base::hex;
use core_memory::shapes::TABLE_DOCUMENT;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_rows::scope::Moment;
use core_rows::store::{RowKey, View};
use pack_gpu_jobs::forms::{
    Difficulty, DispatchSeen, JobTicket, Limits, NETWORK_NONE, OrderClass, OrderState, PlaceArgs,
    ResultRecord, ReturnPath, Wait, Wishes, WorkloadPin,
};
use pack_gpu_jobs::{pin::digest as pin_digest, purposes, words};
use pack_model_library::forms::{Build, Hub, PlanRevision};
use pack_model_library::job::{self, Ask, Design, End, Evidence, JobSeen, Return, Stage};
use serde::Serialize;

const REQUEST: Purpose = Purpose::new("host.library_request_note");
const RETURN_PATH: Purpose = Purpose::new("host.library_return_path");
/// The unit a home run is metered in: seconds of compute, whether it claims a GPU or none.
const UNIT: &str = "gpu.compute_seconds";

/// The first thing that does not agree. Nothing was prepared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The pinned workload is another one, or pins more or less than the frozen design.
    Pin,
    /// The plan's entry, the rule, the evidence or a facts job's limit.
    Design,
    /// The request note is not there as it was.
    Revision,
    Host,
    Who,
    Goal,
    Estimate,
    Return,
    /// No operator has approved the job.
    Held,
    /// The job has ended: nothing runs under it again.
    Ended,
    /// The queue has not ended the order: there is nothing to return.
    Open,
}

/// A library job with everything it is judged against, as the reads of the three packs show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preset {
    pub ticket: Id,
    pub takes: job::Preset,
    /// The head of the place's plan, and the choice in it that is studied.
    pub plan: PlanRevision,
    pub choice: String,
    pub rule: [u8; 32],
    pub evidence: Vec<Evidence>,
    /// The pinned workload. Its first output is the verdict's file.
    pub workload: Id,
    pub pin: WorkloadPin,
    /// The request note as it stands, by [`request_revision`].
    pub revision: Id,
    pub machine: Id,
    pub run_ms: u64,
    pub target: ReturnPath,
    pub assignment: DispatchSeen,
}

fn encode(value: &impl Serialize) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

/// The lead's own request note at the return path's place, as it stands: its row and each row of its
/// text, for an edit of the words leaves the note's row alone.
pub fn request_revision(view: &dyn View, path: &ReturnPath) -> Result<Id, Error> {
    let note = view
        .get(&RowKey::by_id(TABLE_ENTITY, path.request))
        .filter(|note| note.kind.as_str() == "notes.note")
        .filter(|note| note.place == path.place && note.stamp.who == path.lead)
        .ok_or(Error::Revision)?;
    let text = view.scan(&TABLE_DOCUMENT, &path.request.to_stored());
    let text: Vec<(Vec<u8>, Id)> = text
        .into_iter()
        .map(|(key, row)| (key, row.version()))
        .collect();
    Ok(Id::of(REQUEST, &[&encode(&(note.version(), text))]))
}

/// What a library job's pin hands to its program: the program, the model and its revision, the
/// rule, each piece of evidence as its role and its digest, and last, for a facts job, the most
/// facts it may take. A pin with one word more or less is refused.
pub fn pinned_args(
    program: &str,
    build: &Build,
    rule: &[u8; 32],
    proof: &[Evidence],
    takes: job::Preset,
) -> Vec<String> {
    let mut args = vec![
        program.to_string(),
        build.repo.clone(),
        build.revision.clone(),
        hex::encode(rule),
    ];
    for piece in proof {
        args.extend([piece.role.clone(), hex::encode(&piece.digest)]);
    }
    match takes {
        // The devices the pin claims say how many GPUs.
        job::Preset::Gpu { .. } => {}
        job::Preset::Facts { facts } => args.extend(["facts".to_string(), facts.to_string()]),
    }
    args
}

impl Preset {
    /// The build under study: the smaller one where the plan names one, as the plan counts it. An
    /// entry without weights has nothing to load on a GPU.
    fn build(&self) -> Result<(Id, &Build), Error> {
        let named = |id: &Option<String>| id.as_deref() == Some(self.choice.as_str());
        let mut found = self.plan.entries.iter().filter(|e| named(&e.choice_id));
        let entry = found.next().ok_or(Error::Design)?;
        let build = entry.smaller.as_ref().unwrap_or(&entry.original);
        let gpu = matches!(self.takes, job::Preset::Gpu { .. });
        if (gpu && entry.hub == Hub::NoWeights)
            || build.repo.is_empty()
            || build.revision.is_empty()
        {
            return Err(Error::Design);
        }
        Ok((job::entry_digest(entry), build))
    }

    /// The pin is the one named at this place and holds the frozen design, with the limit of a
    /// facts job, and nothing beside it.
    fn check_pin(&self, build: &Build) -> Result<(), Error> {
        let pin = &self.pin;
        let place = encode(&self.target.place);
        let id = Id::of(purposes::WORKLOAD, &[&place, pin_digest(pin).as_bytes()]);
        let program = pin.args.first().filter(|name| is_plain_rel(name));
        let program = program.ok_or(Error::Pin)?;
        if id != self.workload || pin.network != NETWORK_NONE || pin.outputs.is_empty() {
            return Err(Error::Pin);
        }
        if pin.args != pinned_args(program, build, &self.rule, &self.evidence, self.takes) {
            return Err(Error::Design);
        }
        Ok(())
    }

    /// The pin claims exactly the GPUs the estimate is made for, and no other device.
    fn check_estimate(&self) -> Result<(), Error> {
        let agrees = match (self.takes, self.pin.request.devices.as_slice()) {
            (job::Preset::Gpu { gpus }, [claim]) => {
                claim.kind.as_str() == "gpu" && claim.count == gpus && gpus > 0
            }
            (job::Preset::Facts { facts }, []) => facts > 0,
            _ => false,
        };
        (agrees && self.run_ms > 0)
            .then_some(())
            .ok_or(Error::Estimate)
    }

    /// The return path is the dispatch's own.
    fn check_return(&self) -> Result<(), Error> {
        let (path, seen) = (&self.target, &self.assignment);
        if (path.lead, path.carrier) != (seen.by, seen.to) {
            return Err(Error::Who);
        }
        let agrees = path.place == seen.place
            && path.task == seen.task
            && path.dispatch == seen.given
            && path.attempt == seen.attempt;
        agrees.then_some(()).ok_or(Error::Return)
    }
}

/// The library's ask for this preset. It is made of digests and ids: no word of the goal, the rule
/// or the evidence is in it.
pub fn freeze(preset: &Preset) -> Result<Ask, Error> {
    let (entry, build) = preset.build()?;
    preset.check_return()?;
    // The devices first: a pin made for the other preset differs in its args too, and what is wrong
    // with it is the estimate.
    preset.check_estimate()?;
    preset.check_pin(build)?;
    Ok(Ask {
        ticket: preset.ticket,
        preset: preset.takes,
        pin: preset.workload,
        design: Design {
            plan: preset.plan.digest,
            entry,
            rule: preset.rule,
            evidence: preset.evidence.clone(),
        },
        request: preset.target.request,
        revision: preset.revision,
        machine: preset.machine,
        goal: preset.assignment.digest,
        run_ms: preset.run_ms,
        returns_to: Id::of(RETURN_PATH, &[&encode(&preset.target)]),
    })
}

/// The ordinary ticket of an approved job, or the first thing that is no longer what the operator
/// approved. The lead still authorises it at the queue under their own Grant, and the carrier
/// redeems it: this gives neither.
pub fn prepare(preset: &Preset, seen: &JobSeen, start_by: Moment) -> Result<JobTicket, Error> {
    let now = freeze(preset)?;
    let ask = &seen.job.ask;
    let here = job::snapshot(&preset.target.place, &seen.job);
    let agreed = [
        (now.pin == ask.pin, Error::Pin),
        (now.design == ask.design, Error::Design),
        (now.request == ask.request, Error::Revision),
        (now.revision == ask.revision, Error::Revision),
        (now.machine == ask.machine, Error::Host),
        (preset.target.lead == seen.job.who, Error::Who),
        (now.goal == ask.goal, Error::Goal),
        (now.preset == ask.preset, Error::Estimate),
        (now.run_ms == ask.run_ms, Error::Estimate),
        (now.returns_to == ask.returns_to, Error::Return),
        (now.ticket == ask.ticket, Error::Return),
        (here == seen.snapshot, Error::Return),
    ];
    if let Some((_, error)) = agreed.into_iter().find(|(agrees, _)| !agrees) {
        return Err(error);
    }
    match seen.job.stage {
        Stage::Approved(_) => {}
        Stage::Held => return Err(Error::Held),
        Stage::Withdrawn { .. } | Stage::Returned { .. } => return Err(Error::Ended),
    }
    Ok(ticket(preset, preset.build()?.1, seen.snapshot, start_by))
}

fn ticket(preset: &Preset, build: &Build, snapshot: Id, start_by: Moment) -> JobTicket {
    let verdict = preset.pin.outputs[0].clone();
    let gpus = match preset.takes {
        job::Preset::Gpu { gpus } => u64::from(gpus),
        job::Preset::Facts { .. } => 1,
    };
    let inputs = preset.evidence.iter();
    JobTicket {
        ticket: preset.ticket,
        target: preset.target.clone(),
        assignment: preset.assignment.clone(),
        need: format!("library goal {}", hex::encode(&preset.assignment.digest)),
        prompt: format!("library job {}", snapshot.to_hex()),
        // The pin names what runs: no model is chosen by how hard the job is.
        difficulty: Difficulty::Easy,
        deliverable: verdict.clone(),
        budget: preset.run_ms.saturating_mul(gpus).div_ceil(1_000),
        unit: UNIT.into(),
        deadline: Moment(start_by.0.saturating_add(preset.run_ms)),
        entry: preset.pin.args[0].clone(),
        inputs: inputs.map(|e| (e.role.clone(), e.digest)).collect(),
        model: build.repo.clone(),
        revision: build.revision.clone(),
        rule: hex::encode(&preset.rule),
        verdict_file: verdict,
        recipient: preset.target.lead,
        order: PlaceArgs {
            workload: preset.workload,
            request: None,
            cutoff_ms: Some(preset.run_ms),
            limits: Limits {
                machines: vec![preset.machine],
                ..Limits::default()
            },
            wishes: Wishes::default(),
            class: OrderClass::Normal,
            wait: Wait::Until(start_by),
            retry_on: Vec::new(),
            rent_from: None,
            after: None,
            output_to: Some(preset.target.request),
        },
    }
}

/// Whether the queue's order is the run the operator approved. A lead can bind another workload,
/// machine or length to the same request note, and what that gives is not this job's result.
fn is_the_approved(ask: &Ask, bound: &JobTicket) -> bool {
    let order = &bound.order;
    bound.ticket == ask.ticket
        && order.workload == ask.pin
        && order.limits.machines == [ask.machine]
        && order.cutoff_ms == Some(ask.run_ms)
        && order.retry_on.is_empty()
        && Id::of(RETURN_PATH, &[&encode(&bound.target)]) == ask.returns_to
}

/// The library's return for a published result of this very job: a reference to it, or the word
/// the order ended in when it has none. `bound` is the ticket as the queue holds it. What the result
/// says is not read here and not carried.
pub fn filing(seen: &JobSeen, bound: &JobTicket, record: &ResultRecord) -> Result<Return, Error> {
    let ask = &seen.job.ask;
    if !is_the_approved(ask, bound)
        || record.target != bound.target
        || record.order != order_id_for_ticket(bound)
    {
        return Err(Error::Return);
    }
    let end = match &record.state {
        OrderState::Done => End::Result {
            handle: record.handle,
            digest: file_hash(&encode(record)),
        },
        OrderState::GivenUp { why } => End::Negative { why: why.clone() },
        OrderState::Cancelled => End::Negative {
            why: words::CANCELLED,
        },
        OrderState::Open { .. } | OrderState::Placed { .. } => return Err(Error::Open),
    };
    Ok(Return {
        ticket: ask.ticket,
        end,
    })
}
