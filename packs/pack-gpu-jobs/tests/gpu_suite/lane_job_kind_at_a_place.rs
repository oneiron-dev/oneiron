//! The five kinds of lane job on one rooted vault, each from the Owner's typed entry through the real binder, the
//! lead's ticket and the carrier's redemption. The catalogue, the tasks, the notes, the meter and the Gate are the
//! real ones. Only the machine's scope is a stand-in.

use super::catalogue::{Catalogue, Frozen, OFFERS, prefer, texts, unit};
use crate::laboratory::{bytes, end, frame, id, lane_script, switch};
use crate::meter::{Booking, SECONDS, reserve, settled};
use crate::seats::{Job, Seats, place};
use core_gate::core_body::part_a::scope;
use core_gate::types::CallAnswer;
use core_line::{Unit, UnitClass};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, file_hash};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use pack_gpu_jobs::{forms::*, jobs, keys, verbs, words};
use pack_tasks::{self as tasks, forms as task};
use proofs_host::{decode, done, refused};
use std::collections::{BTreeMap, BTreeSet};

const MACHINE_ONLY: &str = "machine-only";
const SOURCE: &str = "9b1f3c7ad0e24c5f8a6b2d3e4f5061728394a5b6";
const CEILING_MS: u64 = 5_000;

/// A missing tier means machine-only work.
const KINDS: [(&str, Option<Difficulty>); 5] = [
    ("build", Some(Difficulty::Hard)),
    ("tester", Some(Difficulty::Medium)),
    ("work", Some(Difficulty::Easy)),
    ("reprove", None),
    ("ahead", None),
];

fn denied(answer: CallAnswer, word: Name, case: &str) {
    assert_eq!(refused(answer).word, word, "{case}");
}

fn as_kind(ticket: &mut JobTicket, kind: &str) {
    let epoch = ticket.rule.rsplit(':').next().unwrap().to_string();
    ticket.rule = format!("{}{LANE_V1}{kind}:{epoch}", route_of(&ticket.rule));
    ticket.order.wishes.role = kind.into();
}

/// The binder of `hosts/node/lane`, run as it is on the four typed values. Its refusal is its own text.
fn bind(
    request: &JobTicket,
    kind: &str,
    pin: &WorkloadSeen,
    admission: &LaneAdmission,
) -> Result<JobTicket, String> {
    const SCRIPT: &str = "
import json, sys
from runpy import run_path
bind = run_path('../../hosts/node/lane/day_ticket.py')['bind']
given = json.load(sys.stdin)
before = json.dumps(given)
try:
    out = {'Ok': bind(*given)}
except ValueError as no:
    out = {'Err': str(no)}
assert json.dumps(given) == before
print(json.dumps(out))
";
    lane_script(SCRIPT, &(request, kind, pin, admission))
}

/// The Owner's entry of a kind. One that asks a model is the unit its plan wants, with nothing beside it. A
/// machine-only one says so in its own arguments.
fn entry(kind: &str, machine_only: bool) -> WorkloadPin {
    let input = ("source.tar", file_hash(kind.as_bytes()));
    let mut job = unit(&format!("bin/{kind}"), [7; 32], input, 1_000);
    if machine_only {
        job.args.splice(1..1, [SOURCE.into(), MACHINE_ONLY.into()]);
        job.outputs = vec!["VERDICT".into()];
    }
    job
}

struct Lane {
    s: Seats,
    machine: Id,
    catalogue: Catalogue,
    pins: BTreeMap<&'static str, WorkloadSeen>,
    drafts: u32,
}

fn role_keys() -> [String; 5] {
    KINDS.map(|(kind, tier)| role_key(kind, &tier))
}

impl Lane {
    fn open() -> Lane {
        let (mut s, catalogue) = Catalogue::open(role_keys());
        let machine = s.v.this_machine().id;
        let mut lane = Lane {
            machine,
            catalogue,
            s,
            pins: BTreeMap::new(),
            drafts: 0,
        };
        let roles = texts(&KINDS.map(|(kind, _)| kind));
        lane.s.v.put_setting(keys::MACHINE_WORK_ROLES, roles);
        for (kind, tier) in KINDS {
            lane.pin(kind, &entry(kind, tier.is_none()));
        }
        lane.enter(&KINDS.map(|(kind, _)| (kind, kind)));
        lane.pass(jobs::LOOP_SERVE);
        lane
    }

    fn pin(&mut self, name: &'static str, pin: &WorkloadPin) {
        let v = &mut self.s.v;
        let pinned: WorkloadRef = v.owner(verbs::WORKLOAD_PIN, pin, place());
        let seen = v.owner(verbs::WORKLOAD_READ, &pinned, place());
        self.pins.insert(name, seen);
    }

    fn enter(&mut self, listed: &[(&str, &str)]) {
        let under = |(kind, of): &(&str, &str)| {
            let digest = self.pins[of].workload.to_hex();
            (
                format!("{}/{kind}", self.machine.to_hex()),
                texts(&[digest]),
            )
        };
        let entries = listed.iter().map(under).collect();
        self.s
            .v
            .put_setting(keys::LANE_ENTRIES, Value::Map(entries));
    }

    fn pass(&mut self, job: Name) -> PassReport {
        self.s.v.owner(job, &(), place())
    }

    fn lead_leaves(&mut self) {
        let member = scope::RoomMember {
            room: self.s.room,
            who: self.s.lead.person.0,
        };
        let frame = ActInput {
            place: Some(place()),
            ..frame(bytes(&member))
        };
        let verb = scope::REMOVE_FROM_ROOM;
        done(self.s.v.owner_frame(verb.clone(), frame, place()), &verb);
    }

    fn prefer(&mut self, order: [&str; 2]) {
        self.catalogue.rules = prefer(&mut self.s.v, role_keys(), order);
    }

    fn plan(&mut self, kind: &str, rank: usize) -> Frozen {
        self.catalogue.select(
            &mut self.s,
            kind,
            role_key(kind, &tier_of(kind)),
            rank,
            CEILING_MS,
        )
    }

    /// The lead's draft of a job on this kind's entry: an ordinary job of the lead's, asked by a note that names its
    /// ticket and nothing of its kind, turned to that entry. It has a route and no kind yet.
    fn draft(&mut self, kind: &str) -> JobTicket {
        self.drafts += 1;
        let job = self.s.job(&format!("ticket {}", self.drafts)).ticket;
        let (tier, entry) = (tier_of(kind), &self.pins[kind]);
        let until = Moment(self.s.v.now() + 600_000);
        let mut draft = JobTicket {
            difficulty: tier.clone().unwrap_or(Difficulty::Easy),
            deliverable: entry.row.pin.outputs[0].clone(),
            budget: CEILING_MS.div_ceil(1_000),
            deadline: Moment(until.0 + CEILING_MS),
            entry: format!("bin/{kind}"),
            inputs: vec![("source.tar".into(), file_hash(kind.as_bytes()))],
            model: String::new(),
            revision: SOURCE.into(),
            rule: MACHINE_ONLY.into(),
            verdict_file: "VERDICT".into(),
            order: PlaceArgs {
                workload: entry.workload,
                cutoff_ms: Some(CEILING_MS),
                limits: Limits {
                    machines: vec![self.machine],
                    ..Default::default()
                },
                wait: Wait::Until(until),
                ..job.order
            },
            ..job
        };
        if tier.is_some() {
            self.plan(kind, 0).put_in(&mut draft);
        }
        draft
    }

    fn admission(&mut self, kind: &str) -> LaneAdmission {
        let asked = AdmissionArgs {
            machine: self.machine,
            role: kind.into(),
            place: place(),
        };
        let verb = verbs::MACHINE_ADMISSION;
        self.s.v.owner(verb, &asked, place())
    }

    fn bound(&mut self, kind: &str) -> JobTicket {
        let request = self.draft(kind);
        let admission = self.admission(kind);
        bind(&request, kind, &self.pins[kind], &admission).unwrap()
    }

    fn authorize(&mut self, ticket: &JobTicket) -> CallAnswer {
        let (lead, verb) = (self.s.lead.key, verbs::ORDER_AUTHORIZE);
        self.s.v.call_as(&lead, verb, ticket, place())
    }

    fn authorized(&mut self, ticket: &JobTicket) {
        let (out, receipt) = done(self.authorize(ticket), &verbs::ORDER_AUTHORIZE);
        assert_eq!(decode::<Id>(&out), ticket.ticket);
        assert!(receipt.under.contains(&self.s.grant));
    }

    fn redeem(&mut self, ticket: &JobTicket) -> CallAnswer {
        self.s.redeem(&job(ticket), |_| {})
    }

    fn redeemed(&mut self, ticket: &JobTicket) -> BoundOrder {
        let (order, _) = self.s.redeemed(&job(ticket));
        let (lead, asked) = (self.s.lead, OrderRef { order });
        let seen: BoundOrder = self.s.call(lead, verbs::ORDER_BOUND, &asked);
        assert_eq!(&seen.ticket, ticket);
        assert_eq!(seen.order.row.workload, ticket.order.workload);
        assert_eq!(seen.order.row.wishes, ticket.order.wishes);
        assert_eq!(seen.order.row.limits, ticket.order.limits);
        seen
    }

    fn orders(&mut self) -> Vec<OrderListed> {
        self.s.v.owner(verbs::ORDER_LIST, &(), place())
    }

    #[track_caller]
    fn rejects(&mut self, ticket: &JobTicket, change: impl FnOnce(&mut JobTicket)) {
        let mut wrong = ticket.clone();
        change(&mut wrong);
        assert_ne!(&wrong, ticket);
        let before = self.orders();
        assert_eq!(refused(self.authorize(&wrong)).word, words::INVALID_BINDING);
        assert_eq!(self.orders(), before);
        assert_eq!(refused(self.redeem(&wrong)).word, words::INVALID_BINDING);
        assert_eq!(self.orders(), before);
    }

    fn accepts(&mut self, ticket: &JobTicket) -> BoundOrder {
        self.authorized(ticket);
        self.redeemed(ticket)
    }
}

fn job(ticket: &JobTicket) -> Job {
    Job {
        ticket: ticket.clone(),
        task: ticket.target.task,
    }
}

fn tier_of(kind: &str) -> Option<Difficulty> {
    let known = KINDS.into_iter().find(|(name, _)| *name == kind);
    known.expect("a kind of these").1
}

/// The key of a kind's list in `model.roles`. A machine-only kind has one too, which nothing may use.
fn role_key(kind: &str, tier: &Option<Difficulty>) -> String {
    let tier = match tier {
        Some(Difficulty::Hardest) => "hardest",
        Some(Difficulty::Hard) => "hard",
        Some(Difficulty::Medium) => "medium",
        Some(Difficulty::Easy) | None => "easy",
    };
    format!("{kind}.{tier}")
}

fn five_dispositions(lane: &mut Lane) {
    let mut started = BTreeSet::new();
    for (kind, tier) in KINDS {
        let ticket = lane.bound(kind);
        let seen = lane.accepts(&ticket);
        let epoch = lane.admission(kind).epoch.unwrap().to_hex();
        assert_eq!(
            ticket.rule[route_of(&ticket.rule).len()..],
            format!("{LANE_V1}{kind}:{epoch}")
        );
        assert_eq!(seen.order.row.wishes.role, kind);
        assert_eq!(seen.order.row.workload, lane.pins[kind].workload);
        assert_eq!(seen.order.row.limits.machines, [lane.machine]);
        assert_eq!(seen.order.row.output_to, Some(ticket.target.request));
        assert_eq!(seen.ticket.target.room, lane.s.room);
        if let Some(tier) = tier {
            let plan = Frozen::of(&ticket);
            assert_eq!((plan.role.as_str(), &ticket.difficulty), (kind, &tier));
            assert_eq!(plan.selected.offer, "primary");
            assert_eq!(ticket.model, "house/primary");
            assert_eq!(plan.account, id("account").to_hex());
            assert_eq!(seen.order.row.cutoff_ms, Some(plan.maximum_ms));
        } else {
            assert_eq!(route_of(&ticket.rule), MACHINE_ONLY);
            assert_eq!(ticket.model, "");
            assert!(seen.order.row.request.devices.is_empty());
        }
        started.insert((seen.order.order, 1));
    }
    assert_eq!(started.len(), KINDS.len());
    lane.pass(jobs::LOOP_PLACE);
    let launched = lane.pass(jobs::LOOP_SERVE).launched;
    assert_eq!(BTreeSet::from_iter(launched), started);
}

fn wrong_kind_or_entry(lane: &mut Lane) {
    let build = lane.bound("build");
    let mut for_a_tester = Frozen::of(&build);
    for_a_tester.role = "tester".into();
    let of_a_tester = lane.plan("tester", 0);
    let tester = lane.pins["tester"].workload;
    let elsewhere = id("another machine");
    lane.rejects(&build, |t| t.order.wishes.role.clear());
    lane.rejects(&build, |t| t.order.wishes.role = "tester".into());
    lane.rejects(&build, |t| {
        as_kind(t, "tester");
        t.order.wishes.role = "build".into();
    });
    lane.rejects(&build, |t| t.rule = route_of(&t.rule).into());
    lane.rejects(&build, |t| as_kind(t, "deploy"));
    lane.rejects(&build, |t| as_kind(t, "tester"));
    lane.rejects(&build, |t| for_a_tester.put_in(t));
    lane.rejects(&build, |t| {
        of_a_tester.put_in(t);
        t.difficulty = Difficulty::Medium;
    });
    lane.rejects(&build, |t| t.order.workload = tester);
    lane.rejects(&build, |t| {
        let from = t.rule.rfind(':').unwrap() + 1;
        t.rule.replace_range(from.., &id("another epoch").to_hex());
    });
    lane.rejects(&build, |t| t.order.limits.machines = vec![elsewhere]);
    lane.rejects(&build, |t| t.order.limits.machines.push(elsewhere));
    lane.accepts(&build);
}

fn neither_route_stands_in(lane: &mut Lane) {
    let reprove = lane.bound("reprove");
    let plan = lane.plan("reprove", 0);
    let ahead = lane.pins["ahead"].workload;
    lane.rejects(&reprove, |t| t.model = "house/primary".into());
    lane.rejects(&reprove, |t| t.model = " ".into());
    lane.rejects(&reprove, |t| plan.put_in(t));
    lane.rejects(&reprove, |t| {
        t.order.wishes.role.clear();
        t.model = SOURCE.into();
        t.rule = "source.tar".into();
    });
    lane.rejects(&reprove, |t| {
        t.order.wishes.role.clear();
        t.rule = MACHINE_ONLY.into();
    });
    lane.rejects(&reprove, |t| as_kind(t, "ahead"));
    lane.rejects(&reprove, |t| t.revision = SOURCE.replace('9', "8"));
    lane.rejects(&reprove, |t| {
        t.order.limits.machines.push(id("another machine"))
    });
    lane.rejects(&reprove, |t| t.order.limits.machines.clear());
    lane.rejects(&reprove, |t| t.order.workload = ahead);
    lane.accepts(&reprove);

    let work = lane.bound("work");
    lane.rejects(&work, |t| {
        let lane = &t.rule[route_of(&t.rule).len()..];
        t.rule = format!("{MACHINE_ONLY}{lane}");
        t.model.clear();
    });
    lane.accepts(&work);

    // Two kinds can share an entry without making their roles interchangeable.
    lane.enter(&[("reprove", "reprove"), ("ahead", "reprove")]);
    let reprove = lane.bound("reprove");
    lane.rejects(&reprove, |t| t.order.wishes.role = "ahead".into());
    lane.accepts(&reprove);

    // The Owner may even list an entry that claims a device. Machine-only work is work on the CPU.
    let mut pin = lane.pins["reprove"].row.pin.clone();
    pin.request
        .devices
        .push(crate::laboratory::exclusive_gpu(512));
    lane.pin("with a device", &pin);
    let mut claims = lane.bound("reprove");
    lane.enter(&[("reprove", "with a device")]);
    claims.order.workload = lane.pins["with a device"].workload;
    let case = "a device beside machine-only";
    denied(lane.authorize(&claims), words::INVALID_BINDING, case);
    lane.enter(&KINDS.map(|(kind, _)| (kind, kind)));
}

fn redemption_asks_again(lane: &mut Lane) {
    let before = lane.orders().len();
    let ticket = lane.bound("reprove");
    lane.authorized(&ticket);
    lane.enter(&[("ahead", "reprove")]);
    let moved = "an entry the Owner moved to another kind";
    denied(lane.redeem(&ticket), words::INVALID_BINDING, moved);
    lane.enter(&KINDS.map(|(kind, _)| (kind, kind)));
    lane.lead_leaves();
    let out = "a lead who left the room of the result";
    denied(lane.redeem(&ticket), words::INVALID_BINDING, out);
    let (room, lead) = (lane.s.room, lane.s.lead.person);
    lane.s.v.add_to_room(place(), room, lead);
    lane.s.v.machine.later(61_000);
    let silent = "a machine that went silent";
    denied(lane.redeem(&ticket), words::LANE_CLOSED, silent);
    assert_eq!(lane.orders().len(), before);
    lane.pass(jobs::LOOP_SERVE);
    lane.redeemed(&ticket);

    let planned = lane.bound("work");
    lane.authorized(&planned);
    lane.catalogue
        .revise(&mut lane.s.v, "primary", "primary, revised");
    let revised = "an offer that changed under its plan";
    denied(lane.redeem(&planned), words::INVALID_BINDING, revised);

    let early = lane.bound("ahead");
    lane.authorized(&early);
    switch(&mut lane.s.v, "draining");
    lane.pass(jobs::LOOP_SERVE);
    let draining = "a drain since the authorising";
    denied(lane.redeem(&early), words::INVALID_BINDING, draining);
    let request = lane.draft("ahead");
    let closed = lane.admission("ahead");
    let refusal = bind(&request, "ahead", &lane.pins["ahead"], &closed).unwrap_err();
    assert!(refusal.contains("gpu.machine_draining"), "{refusal}");
    let mut forced = request.clone();
    let epoch = closed.epoch.unwrap().to_hex();
    forced.order.wishes.role = "ahead".into();
    forced.rule = format!("{MACHINE_ONLY}{LANE_V1}ahead:{epoch}");
    let shut = "a lane that drains";
    denied(lane.authorize(&forced), words::LANE_CLOSED, shut);
    switch(&mut lane.s.v, "on");
    lane.pass(jobs::LOOP_SERVE);
    let again = "an admission from before the drain";
    denied(lane.redeem(&early), words::INVALID_BINDING, again);
    let admission = lane.admission("ahead");
    let fresh = bind(&request, "ahead", &lane.pins["ahead"], &admission).unwrap();
    lane.accepts(&fresh);
    assert_eq!(lane.orders().len(), before + 2);
}

/// The first authorising freezes the route. Nothing after it chooses again.
fn first_authorising_freezes(lane: &mut Lane) {
    let ticket = lane.bound("build");
    lane.authorized(&ticket);
    let late = lane.draft("build");
    lane.prefer(["backup", "primary"]);
    lane.authorized(&ticket);
    let admission = lane.admission("build");
    let late = bind(&late, "build", &lane.pins["build"], &admission).unwrap();
    let stale = "a first authorising of a plan from an earlier list";
    denied(lane.authorize(&late), words::INVALID_BINDING, stale);
    let mut again = ticket.clone();
    lane.plan("build", 0).put_in(&mut again);
    assert_eq!(Frozen::of(&again).selected.offer, "backup");
    let chosen = "a second route for one ticket";
    denied(lane.authorize(&again), words::KEY_OF_ANOTHER_ORDER, chosen);
    denied(lane.redeem(&again), words::INVALID_BINDING, chosen);
    let seen = lane.redeemed(&ticket);
    assert_eq!(Frozen::of(&seen.ticket).selected.offer, "primary");
    lane.prefer(OFFERS);
}

/// A machine-only job holds and settles compute seconds as any other, and its cost names no model.
fn machine_only_is_metered(lane: &mut Lane) {
    let ticket = lane.bound("ahead");
    let order = lane.accepts(&ticket).order.order;
    lane.pass(jobs::LOOP_PLACE);
    let placement = lane.s.seen(order).placements[0].1.clone();

    let home = lane.s.v.this_machine();
    lane.s.may(home, &[verbs::RESULT_OBSERVE]);
    let owner = lane.s.v.owner_person();
    let unit = Unit::new(UnitClass::ComputeSeconds, SECONDS);
    let line = lane
        .s
        .v
        .open_line_with_cap(owner, unit.clone(), place(), 100);
    let create = task::CreateArgs::line("The metered start");
    let held = reserve(
        &mut lane.s,
        line,
        tasks::verbs::CREATE,
        placement.key,
        ticket.budget,
        Booking::Owner(bytes(&create)),
    )
    .unwrap();

    assert!(lane.pass(jobs::LOOP_SERVE).launched.contains(&(order, 1)));
    lane.s.v.machine.later(2_500);
    let exited = end(words::EXITED, Some(0), 2_500);
    let mut seen = crate::results::measured(
        &mut lane.s,
        &job(&ticket),
        order,
        exited,
        &[("VERDICT", b"stands\n")],
    );
    lane.pass(jobs::LOOP_SERVE);
    let attempt = &lane.s.seen(order).attempts[0].1;
    assert_eq!(attempt.end.as_ref(), Some(&seen.end));
    assert_eq!(attempt.started_at, seen.start);
    seen.charge = Some(settled(&mut lane.s, &held, &seen));
    seen.evaluated_model = "house/primary".into();
    let observe = verbs::RESULT_OBSERVE;
    let named = lane.s.machine(observe.clone(), &seen);
    denied(named, words::RESULT_INVALID, "a cost that names a model");
    seen.evaluated_model.clear();
    let cost: Cost = decode(&done(lane.s.machine(observe.clone(), &seen), &observe).0);
    assert_eq!((cost.seconds, cost.observed), (3, seen));
}

fn ordinary_jobs_stand(lane: &mut Lane) {
    let plain = lane.s.job("an ordinary job").ticket;
    let planned = lane.draft("tester");
    for ticket in [plain, planned] {
        assert_eq!(lane.accepts(&ticket).order.row.wishes, Wishes::default());
    }
}

fn the_binder_refuses(lane: &mut Lane) {
    let (model, machine_only) = (lane.draft("build"), lane.draft("reprove"));
    let (pin, alone) = (lane.pins["build"].clone(), lane.pins["reprove"].clone());
    let (open, open_alone) = (lane.admission("build"), lane.admission("reprove"));
    let bound = bind(&model, "build", &pin, &open).unwrap();
    let change = |ticket: &JobTicket, change: fn(&mut JobTicket)| {
        let mut changed = ticket.clone();
        change(&mut changed);
        changed
    };
    let mut withdrawn = pin.clone();
    withdrawn.row.withdrawn = true;
    let nowhere = LaneAdmission {
        epoch: None,
        ..open.clone()
    };
    let to_none = change(&model, |t| t.order.limits.machines.clear());
    let to_another = change(&model, |t| t.order.wishes.role = "tester".into());
    let named = change(&machine_only, |t| t.model = "house/primary".into());
    let unplanned = change(&model, |t| t.rule = MACHINE_ONLY.into());
    let unnamed = change(&model, |t| t.model.clear());
    for (case, request, kind, pin, admission) in [
        ("no such kind", &model, "deploy", &pin, &open),
        ("another role", &to_another, "build", &pin, &open),
        ("no machine", &to_none, "build", &pin, &open),
        ("another entry", &model, "build", &alone, &open),
        ("a withdrawn pin", &model, "build", &withdrawn, &open),
        ("no admission", &model, "build", &pin, &nowhere),
        ("another kind's lane", &model, "build", &pin, &open_alone),
        ("a bound ticket", &bound, "build", &pin, &open),
        ("no plan", &unplanned, "build", &pin, &open),
        ("no model", &unnamed, "build", &pin, &open),
        ("a model", &named, "reprove", &alone, &open_alone),
    ] {
        assert!(bind(request, kind, pin, admission).is_err(), "{case}");
    }
}

#[test]
fn a_lane_nobody_set_up_takes_a_job_of_every_kind() {
    let mut lane = Lane::open();
    for key in [
        keys::MACHINE_EXECUTION,
        keys::MACHINE_WORK_ROLES,
        keys::LANE_ENTRIES,
    ] {
        lane.s.v.clear_setting(key);
    }
    lane.pass(jobs::LOOP_SERVE);
    for (kind, _) in KINDS {
        let ticket = lane.bound(kind);
        lane.accepts(&ticket);
    }
    let early = lane.bound("reprove");
    lane.authorized(&early);
    switch(&mut lane.s.v, "on");
    lane.pass(jobs::LOOP_SERVE);
    let before = "an admission from before the Owner's switch";
    denied(lane.redeem(&early), words::INVALID_BINDING, before);
}

#[test]
fn lane_piece() {
    let mut lane = Lane::open();
    five_dispositions(&mut lane);
    wrong_kind_or_entry(&mut lane);
    neither_route_stands_in(&mut lane);
    redemption_asks_again(&mut lane);
    first_authorising_freezes(&mut lane);
    machine_only_is_metered(&mut lane);
    ordinary_jobs_stand(&mut lane);
    the_binder_refuses(&mut lane);
}
