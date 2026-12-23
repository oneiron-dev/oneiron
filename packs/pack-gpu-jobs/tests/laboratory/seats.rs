//! A lead and a carrier at one place of work: the lead gives a task and authorises one order for it with a ticket,
//! the carrier redeems the ticket, and the machine tells the result.

use super::laboratory::{self as lab, *};
use core_gate::types::{CallAnswer, Receipt};
use core_grant::{GrantId, Reach};
use core_pack_api::base::fingerprint::{Id, file_hash};
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, pack_holder, powers};
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_pack_api::{CompiledBody, Declaration};
use pack_gpu_jobs::forms::*;
use pack_gpu_jobs::{self as gpu, jobs, verbs, words};
use pack_talk as talk;
use pack_tasks::{self as tasks, forms as task};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;
use std::sync::Arc;

/// The place of the work, and one beside it where the lead has nothing.
pub fn place() -> Place {
    Place {
        relationship: Axis::One(id("relationship")),
        ..world()
    }
}

pub fn elsewhere() -> Place {
    Place {
        relationship: Axis::One(id("another relationship")),
        ..world()
    }
}

pub type Pack = (Declaration, Arc<dyn CompiledBody + Send + Sync>);

pub struct Seats {
    pub v: Vault,
    pub scope: Scope,
    pub lead: LetIn,
    pub carrier: LetIn,
    pub room: Id,
    /// The Grant the lead authorises under, and the one the carrier redeems under.
    pub grant: Id,
    pub intake: GrantId,
}

/// The packs of the seats' vault with these two as they are now or as they were before an upgrade.
pub fn build(scope: &Scope, gpu: Pack, talk: Pack) -> (Build, Vec<Declaration>) {
    build_with_launch_host(scope, gpu, talk, true)
}

/// Same as [`build`], choosing whether the stand-in scope filler declares `(linux-scope.host, linux-scope.host.launch)`.
pub fn build_with_launch_host(
    scope: &Scope,
    gpu: Pack,
    talk: Pack,
    launch_host: bool,
) -> (Build, Vec<Declaration>) {
    let (stand_in, its_body) = scope.pack_with_launch_host(false, None, launch_host);
    let mut build = Build::default()
        .with_pack(tasks::declaration(), tasks::body())
        .with_pack(pack_notes::declaration(), pack_notes::body());
    let mut all = vec![tasks::declaration(), pack_notes::declaration()];
    for (declaration, body) in [talk, gpu] {
        build.compiled.push(declaration.clone());
        build.bodies.push(body);
        all.push(declaration);
    }
    all.push(stand_in.clone());
    (build.with_pack(stand_in, its_body), all)
}

pub fn now() -> (Pack, Pack) {
    let gpu: Pack = (gpu::declaration(), Arc::new(gpu::body()));
    (gpu, (talk::declaration(), Arc::new(talk::body())))
}

/// A lead's ticket for one order of `pin`, not authorised yet.
pub struct Job {
    pub ticket: JobTicket,
    pub task: Id,
}

impl Seats {
    pub fn open() -> Seats {
        let (gpu, talk) = now();
        Seats::of(gpu, talk)
    }

    #[allow(dead_code)]
    pub fn open_without_launch_host() -> Seats {
        let (gpu, talk) = now();
        Seats::of_with_launch_host(gpu, talk, false)
    }

    pub fn of(gpu: Pack, talk: Pack) -> Seats {
        Seats::of_with_launch_host(gpu, talk, true)
    }

    fn of_with_launch_host(gpu: Pack, talk: Pack, launch_host: bool) -> Seats {
        let scope = Scope::default();
        let (build, packs) = build_with_launch_host(&scope, gpu, talk, launch_host);
        let mut v = Vault::open(build);
        for pack in &packs {
            v.install(pack);
        }
        v.never_ask_for_reversible_work();
        let machine = v.this_machine();
        scope.known().home = Some(machine.id);
        serving(&mut v);
        let reads = [powers::READ, tasks::verbs::GET, tasks::verbs::BRIEF];
        let reach = Reach::At(place());
        v.give(pack_holder(&gpu::PACK), None, &reads, reach);
        let (lead, carrier) = (v.let_in("Lead", None), v.let_in("Carrier", None));
        let grant = lead_grant(&mut v, lead);
        let may = [
            verbs::ORDER_PLACE_BOUND,
            verbs::ORDER_BY_KEY,
            tasks::verbs::ACCEPT,
        ];
        let intake = [&reads[..], &may[..]].concat();
        let intake = v.grant(Holder::person(carrier.person), None, &intake, reach);
        let room = v.make_room(place(), &[lead.person, carrier.person]);
        Seats {
            v,
            scope,
            lead,
            carrier,
            room,
            grant,
            intake,
        }
    }

    pub fn may(&mut self, who: Holder, powers: &[Name]) {
        self.v.give(who, None, powers, Reach::At(place()));
    }

    /// A call that is done, at the place of the work.
    pub fn call<T: Serialize, O: DeserializeOwned>(
        &mut self,
        who: LetIn,
        verb: Name,
        args: &T,
    ) -> O {
        self.v.done_by(Some(who.key), verb, args, place())
    }

    /// The word a call there is refused with.
    pub fn no<T: Serialize>(&mut self, who: LetIn, verb: Name, args: &T) -> Name {
        refused(self.v.call_as(&who.key, verb, args, place())).word
    }

    /// The task as the lead dispatched it: what its dispatch view adds to the plain read.
    pub fn dispatched(&mut self, lead: LetIn, task: Id) -> Option<DispatchSeen> {
        let query = DispatchQuery {
            task,
            dispatch_view: true,
        };
        let read = frame(bytes(&query));
        let read = self
            .v
            .call(Some(lead.key), tasks::verbs::GET, read, place());
        let read = done(read, &tasks::verbs::GET).0;
        let (front, len) = read.split_last_chunk::<4>().unwrap();
        decode(&front[front.len() - u32::from_le_bytes(*len) as usize..])
    }

    /// A task of the Owner's that `lead` gives to the carrier, and the ticket for one order of its workload.
    pub fn job(&mut self, tag: &str) -> Job {
        let (lead, grant) = (self.lead, self.grant);
        self.job_of(lead, grant, tag, false)
    }

    /// `taken`: the carrier accepts the task before the ticket names its try.
    pub fn job_of(&mut self, lead: LetIn, grant: Id, tag: &str, taken: bool) -> Job {
        self.job_with(lead, grant, tag, taken, |_| {})
    }

    /// The same, with what the test changes in the workload before the lead pins it.
    pub fn job_with(
        &mut self,
        lead: LetIn,
        grant: Id,
        tag: &str,
        taken: bool,
        change: impl FnOnce(&mut WorkloadPin),
    ) -> Job {
        let create = task::CreateArgs::line(tag);
        let task::Created { task, .. } = self.v.owner(tasks::verbs::CREATE, &create, place());
        let to = self.carrier.person.0;
        let gives = vec![task::AssignArgs { task, to }];
        let gives = task::DispatchArgs { gives };
        let _: task::Dispatched = self.call(lead, tasks::verbs::DISPATCH, &gives);
        if taken {
            let accept = task::TaskRef { task };
            let _: task::Moved = self.call(self.carrier, tasks::verbs::ACCEPT, &accept);
        }
        let assignment = self.dispatched(lead, task).unwrap();
        let ticket = id(tag);
        let text = format!("ticket:{}", ticket.to_hex());
        let note = pack_notes::forms::CreateArgs {
            kind: "observation".into(),
            title: format!("request job: {text}"),
            text,
            tags: vec!["request".into(), "request-job".into()],
            about: Vec::new(),
            overrides: Default::default(),
            source: Source::UserStated,
            written_from: Vec::new(),
            origin: None,
        };
        let note: pack_notes::forms::Created = self.call(lead, pack_notes::verbs::CREATE, &note);
        let input = ("data.bin".to_string(), file_hash(tag.as_bytes()));
        let mut pin = lab::pin(tag);
        let args = ["score", "scorer", "rev-1", "exact", "data.bin"];
        pin.args = args.map(String::from).to_vec();
        pin.args.push(hex::encode(&input.1));
        pin.outputs = vec!["verdict.txt".into()];
        pin.retry_safe = false;
        change(&mut pin);
        let WorkloadRef { workload } = self.call(lead, verbs::WORKLOAD_PIN, &pin);
        let now = self.v.now();
        let ticket = JobTicket {
            ticket,
            target: ReturnPath {
                place: place(),
                lead: lead.person.0,
                carrier: to,
                room: self.room,
                request: note.note,
                task,
                dispatch: assignment.given,
                attempt: assignment.attempt,
                grant,
            },
            assignment,
            need: format!("the need of {tag}"),
            prompt: format!("the prompt of {tag}"),
            difficulty: Difficulty::Easy,
            deliverable: "verdict.txt".into(),
            budget: 60,
            unit: "gpu.compute_seconds".into(),
            deadline: Moment(now + 600_000),
            entry: "score".into(),
            inputs: vec![input],
            model: "scorer".into(),
            revision: "rev-1".into(),
            rule: "exact".into(),
            verdict_file: "verdict.txt".into(),
            recipient: lead.person.0,
            order: PlaceArgs {
                cutoff_ms: Some(60_000),
                wait: Wait::Until(Moment(now + 120_000)),
                output_to: Some(note.note),
                ..order_of(workload)
            },
        };
        Job { ticket, task }
    }

    pub fn authorize(&mut self, lead: LetIn, job: &Job) -> Receipt {
        let told = self
            .v
            .call_as(&lead.key, verbs::ORDER_AUTHORIZE, &job.ticket, place());
        done(told, &verbs::ORDER_AUTHORIZE).1
    }

    /// The carrier's telling of the ticket, with what the test changes in it.
    pub fn redeem(&mut self, job: &Job, change: impl FnOnce(&mut Redemption)) -> CallAnswer {
        let mut args = Redemption {
            ticket: job.ticket.ticket,
            request: job.ticket.target.request,
            expected: Some(job.ticket.clone()),
        };
        change(&mut args);
        self.v
            .call_as(&self.carrier.key, verbs::ORDER_PLACE_BOUND, &args, place())
    }

    pub fn redeemed(&mut self, job: &Job) -> (Id, Receipt) {
        let (out, receipt) = done(self.redeem(job, |_| {}), &verbs::ORDER_PLACE_BOUND);
        (decode::<OrderOutcome>(&out).order, receipt)
    }

    /// A job authorised and redeemed: its order stands.
    pub fn ordered(&mut self, tag: &str) -> (Job, Id) {
        let job = self.job(tag);
        self.authorize(self.lead, &job);
        let order = self.redeemed(&job).0;
        (job, order)
    }

    /// Both loops once: what was placed runs, and what ended is read.
    pub fn pass(&mut self) {
        for _ in 0..2 {
            let _: PassReport = self.v.owner(jobs::LOOP_SERVE, &(), place());
            let _: PassReport = self.v.owner(jobs::LOOP_PLACE, &(), place());
        }
        let _: PassReport = self.v.owner(jobs::LOOP_SERVE, &(), place());
    }

    pub fn seen(&mut self, order: Id) -> OrderSeen {
        self.call(self.lead, verbs::ORDER_READ, &OrderRef { order })
    }

    /// The machine's own call.
    pub fn machine<T: Serialize>(&mut self, verb: Name, args: &T) -> CallAnswer {
        self.v.as_the_machine(verb, args, place())
    }
}

/// The Grant a lead works under at the place, and its id.
pub fn lead_grant(v: &mut Vault, lead: LetIn) -> Id {
    lead_grant_on(v, lead, BTreeMap::new())
}

/// The same with the most it may spend on each line it names.
pub fn lead_grant_on(v: &mut Vault, lead: LetIn, maxima: BTreeMap<Id, u64>) -> Id {
    let powers = [
        powers::READ,
        tasks::verbs::GET,
        tasks::verbs::BRIEF,
        tasks::verbs::DISPATCH,
        pack_notes::verbs::CREATE,
        verbs::WORKLOAD_PIN,
        verbs::ORDER_AUTHORIZE,
        verbs::ORDER_READ,
        verbs::ORDER_BY_KEY,
        verbs::ORDER_BOUND,
        verbs::ORDER_CANCEL,
    ];
    let holder = Holder::person(lead.person);
    let reach = Reach::At(place());
    v.give_with_line_maxima(holder, None, &powers, reach, maxima)
        .0
}

/// The Owner accepts the upgrade of each of these packs to the build the vault is opened with now.
pub fn upgraded(v: &mut Vault, build: Build, packs: &[Declaration]) {
    v.build = build;
    v.reopen();
    for pack in packs {
        v.accept_upgrade(pack);
    }
}

pub fn denied(answer: CallAnswer) -> Name {
    refused(answer).word
}

pub const INVALID: Name = words::INVALID_BINDING;
