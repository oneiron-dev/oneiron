//! The five kinds of lane job on one rooted vault, each from the Owner's typed entry through the real binder, the
//! lead's ticket and the carrier's redemption. The catalogue, the tasks, the notes, the meter and the Gate are the
//! real ones. Only the machine's scope is a stand-in.

#[path = "../laboratory/mod.rs"]
mod laboratory;
#[path = "../laboratory/seats.rs"]
mod seats;

use core_gate::Gate;
use core_gate::core_body::part_a::{scope, setting};
use core_gate::meter::{self, Admission};
use core_gate::open::{OpenArgs, Start, StoreAt};
use core_gate::types::{CallAnswer, CallId, CallReq, Times};
use core_line::{HeldFor, HoldRequest, IssuerRequest, Unit, UnitClass};
use core_machine::MachineId;
use core_pack_api::base::fingerprint::{Id, file_hash};
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, pack_holder};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use core_pack_api::{ActInput, ContentHash};
use core_secret::Keystore;
use laboratory::{bytes, end, frame, id, pin, switch};
use pack_gpu_jobs::{self as gpu, forms::*, jobs, keys, verbs, words};
use pack_model_routing::{self as routing, forms as model};
use pack_tasks::{self as tasks, forms as task};
use proofs_host::{decode, done, refused};
use seats::{Job, Seats, place};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::process::{Command, Stdio};

const UNIT_FORM: Name = Name::new("linux-scope.form.unit");
const MACHINE_ONLY: &str = "machine-only";
const OFFERS: [&str; 2] = ["primary", "backup"];
/// The commit a machine-only entry works at.
const SOURCE: &str = "9b1f3c7ad0e24c5f8a6b2d3e4f5061728394a5b6";
/// The ceiling of a job: its plan's maximum and its order's cutoff.
const CEILING_MS: u64 = 5_000;

/// Every kind with the difficulty of the model work it is entered for. None is machine-only work.
const KINDS: [(&str, Option<Difficulty>); 5] = [
    ("build", Some(Difficulty::Hard)),
    ("tester", Some(Difficulty::Medium)),
    ("work", Some(Difficulty::Easy)),
    ("reprove", None),
    ("ahead", None),
];

fn texts<S: ToString>(list: &[S]) -> Value {
    Value::List(
        list.iter()
            .map(|text| Value::Text(text.to_string()))
            .collect(),
    )
}

fn denied(answer: CallAnswer, word: Name, case: &str) {
    assert_eq!(refused(answer).word, word, "{case}");
}

/// A frozen `plan-v1:` selection in its wire order. No offer is skipped in these lists.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Frozen {
    role: String,
    person: Id,
    rule_revision: Id,
    revision: Id,
    skips: Vec<()>,
    selected: model::OfferAble,
    route: model::OfferRoute,
    auto: String,
    requested: Option<String>,
    effort: Option<String>,
    account: String,
    maximum_ms: u64,
    at: Moment,
}

impl Frozen {
    fn of(ticket: &JobTicket) -> Frozen {
        let plan = route_of(&ticket.rule)
            .strip_prefix("plan-v1:")
            .expect("a frozen plan");
        decode(&hex::decode_vec(plan).unwrap())
    }

    /// Puts this plan in the ticket, in place of the route that stands there.
    fn put_in(&self, ticket: &mut JobTicket) {
        let lane = ticket.rule[route_of(&ticket.rule).len()..].to_string();
        ticket.rule = format!("plan-v1:{}{lane}", hex::encode(&bytes(self)));
        ticket.model = self.selected.model.clone();
        ticket.revision = self.revision.to_hex();
    }
}

/// Changes the lane part of a ticket: its kind and its role together.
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
    let mut python = Command::new("python3")
        .args(["-I", "-B", "-c", SCRIPT])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let given = serde_json::to_vec(&(request, kind, pin, admission)).unwrap();
    python.stdin.take().unwrap().write_all(&given).unwrap();
    let out = python.wait_with_output().unwrap();
    assert!(out.status.success(), "the binder ran to its end");
    serde_json::from_slice(&out.stdout).unwrap()
}

/// The Owner's entry of a kind. One that asks a model is the unit its plan wants, with nothing beside it. A
/// machine-only one says so in its own arguments.
fn entry(kind: &str, machine_only: bool) -> WorkloadPin {
    let (file, input) = (format!("bin/{kind}"), file_hash(kind.as_bytes()));
    let mut args = vec![file.clone()];
    if machine_only {
        args.extend([SOURCE.into(), MACHINE_ONLY.into()]);
    }
    args.extend(["source.tar".into(), hex::encode(&input)]);
    let source = vec![("source.tar", ContentHash(input))];
    let unit = (file, ContentHash([7; 32]), source, 1u32, 1_000u64);
    let outputs = if machine_only {
        vec!["VERDICT".into()]
    } else {
        ["RESULT", "VERDICT", "COMPLETE"].map(String::from).to_vec()
    };
    WorkloadPin {
        spec: bytes(&unit),
        scope_form: UNIT_FORM,
        args,
        request: Request {
            threads: 1,
            memory_mib: 512,
            disk_mib: 128,
            ..Default::default()
        },
        outputs,
        retry_safe: false,
        ..pin(kind)
    }
}

/// The seats of the laboratory with two paid offers in the real catalogue, and their machine as the one lane.
struct Lane {
    s: Seats,
    machine: Id,
    /// The signed act that set `model.roles` last.
    rules: Id,
    /// The version of each offer's row.
    offers: BTreeMap<String, Id>,
    /// The Owner's entry of each kind.
    pins: BTreeMap<&'static str, WorkloadSeen>,
    drafts: u32,
}

impl Lane {
    fn open() -> Lane {
        let mut s = Seats::open();
        let build = s.v.build.clone();
        s.v.build = build.with_pack(routing::declaration(), routing::body());
        s.v.reopen();
        s.v.install(&routing::declaration());
        let lead = Holder::person(s.lead.person);
        for who in [pack_holder(&gpu::PACK), lead] {
            s.may(who, &[routing::verbs::OFFERS]);
        }
        let machine = s.v.this_machine().id;
        s.scope.tell(machine, |facts| facts.scopes.push(UNIT_FORM));
        let mut lane = Lane {
            machine,
            rules: s.room,
            s,
            offers: BTreeMap::new(),
            pins: BTreeMap::new(),
            drafts: 0,
        };
        lane.stock_the_catalogue();
        let roles = texts(&KINDS.map(|(kind, _)| kind));
        lane.s.v.put_setting(keys::MACHINE_WORK_ROLES, roles);
        for (kind, tier) in KINDS {
            lane.pin(kind, &entry(kind, tier.is_none()));
        }
        lane.enter(&KINDS.map(|(kind, _)| (kind, kind)));
        lane.pass(jobs::LOOP_SERVE);
        lane
    }

    /// The Owner pins an entry, kept under this name with what the read of it shows.
    fn pin(&mut self, name: &'static str, pin: &WorkloadPin) {
        let v = &mut self.s.v;
        let pinned: WorkloadRef = v.owner(verbs::WORKLOAD_PIN, pin, place());
        let seen = v.owner(verbs::WORKLOAD_READ, &pinned, place());
        self.pins.insert(name, seen);
    }

    /// The Owner lists, under each kind, the entry pinned under the second name.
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

    /// Two offers on one account's plan, and both in the list of every kind.
    fn stock_the_catalogue(&mut self) {
        let provider = model::Provider {
            name: "house".into(),
            filler: Name::new("offline"),
            locality: model::Locality::ThirdParty,
            host: Some("house.invalid".into()),
            base_path: "/v1".into(),
            login: Some(model::LoginHandle {
                login: id("login"),
                account: id("account"),
            }),
            codecs: BTreeMap::from([(model::CallKind::Generate, "openai.chat".into())]),
            requests_a_minute: 0,
            cache: Default::default(),
            prepaid: false,
            sends_output_cap: false,
            max_output_tokens: 0,
        };
        let put = routing::verbs::PROVIDER_PUT;
        let _: model::RowsChanged = self.s.v.owner(put, &provider, place());
        for name in OFFERS {
            let row = model::Model {
                id: format!("house/{name}"),
                kinds: vec![model::CallKind::Generate],
                takes_images: false,
                takes_audio: false,
                context_tokens: 4096,
                max_output_tokens: 512,
                prices: Default::default(),
                descriptions: [name.into(), String::new(), String::new(), String::new()],
                scores: vec![],
                retires_at: None,
                abilities: vec![],
            };
            let put = routing::verbs::MODEL_PUT;
            let _: model::RowsChanged = self.s.v.owner(put, &row, place());
            self.put_offer(name, name);
        }
        self.prefer(OFFERS);
    }

    fn put_offer(&mut self, name: &str, wire_model: &str) {
        let offer = model::Offer {
            name: name.into(),
            model: format!("house/{name}"),
            provider: "house".into(),
            wire_model: wire_model.into(),
            kinds: vec![model::CallKind::Generate],
            paid: model::PaidBy::Plan,
        };
        let put = routing::verbs::OFFER_PUT;
        let _: model::RowsChanged = self.s.v.owner(put, &offer, place());
        // No verb shows the version of a row.
        let rows = self.s.v.rows_and_reopen();
        let versions = rows.iter().filter_map(|(key, row)| {
            let offer = (key.table == routing::kinds::OFFER).then(|| row.read_in_form());
            let offer: model::OfferRow = offer?.unwrap();
            Some((offer.name, row.version()))
        });
        self.offers = versions.collect();
    }

    /// The Owner orders the offers in the list of every kind, the machine-only ones too.
    fn prefer(&mut self, order: [&str; 2]) {
        let list =
            |(kind, tier): (&str, Option<Difficulty>)| (role_key(kind, &tier), texts(&order));
        let lists = Value::Map(KINDS.into_iter().map(list).collect());
        let set = self.s.v.set(None, routing::keys::ROLES, lists);
        let (_, receipt) = done(set, &setting::SET);
        self.rules = receipt.acts[0].id();
    }

    /// The plan the lead can freeze now for this kind, with the offer that stands at this rank of its list.
    fn plan(&mut self, kind: &str, rank: usize) -> Frozen {
        let asked = model::OffersAsked {
            bind: model::Bind::Role(role_key(kind, &tier_of(kind))),
            kind: model::CallKind::Generate,
        };
        let lead = self.s.lead;
        let shown: model::OffersShownOnRoutes = self.s.call(lead, routing::verbs::OFFERS, &asked);
        let selected = shown.offers.able[rank].clone();
        Frozen {
            role: kind.into(),
            person: lead.person.0,
            rule_revision: self.rules,
            revision: self.offers[&selected.offer],
            skips: vec![],
            route: shown.routes[rank].clone(),
            auto: shown.offers.able[0].offer.clone(),
            requested: (rank > 0).then(|| selected.offer.clone()),
            selected,
            effort: Some("high".into()),
            account: id("account").to_hex(),
            maximum_ms: CEILING_MS,
            at: Moment(self.s.v.now()),
        }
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

    /// A ticket of this kind, as the binder makes it from what the lead and the Owner read now.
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

    /// The carrier's redemption, and the order it placed as the lead reads it.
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

    fn orders(&mut self) -> usize {
        let listed: Vec<OrderListed> = self.s.v.owner(verbs::ORDER_LIST, &(), place());
        listed.len()
    }

    /// One act on the Gate itself, which a host's meter works on. The vault is closed around it.
    fn on_the_gate<R>(&mut self, act: impl FnOnce(&mut Gate, Times) -> R) -> R {
        let v = &mut self.s.v;
        let now = Moment(v.now());
        let times = Times {
            recording: now,
            authority: now,
        };
        let (store, build) = (StoreAt::Folder(v.machine.data()), v.build.clone());
        v.close();
        let keystore = Keystore::open(&v.machine.keys()).unwrap();
        let args = OpenArgs::new(store, keystore, times)
            .compiled(build.compiled)
            .bodies(build.bodies)
            .start(Start::OwnersKey);
        let mut gate = Gate::open_existing(args.into()).expect("the vault opens again");
        let out = act(&mut gate, times);
        drop(gate);
        v.reopen();
        out
    }
}

/// The ticket as the seats of the laboratory hand it on.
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

/// Each kind goes its own way, from the Owner's entry to a start on the lane's machine.
fn five_dispositions(lane: &mut Lane) {
    let mut started = BTreeSet::new();
    for (kind, tier) in KINDS {
        let ticket = lane.bound(kind);
        lane.authorized(&ticket);
        let seen = lane.redeemed(&ticket);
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

type Change<'a> = Box<dyn Fn(&mut JobTicket) + 'a>;

/// Refuses each changed ticket at its authorising. None of them reserves a thing: the ticket as it was bound is
/// authorised and redeemed after them, under the same id.
fn refuses_each(lane: &mut Lane, ticket: &JobTicket, cases: Vec<(&str, Change)>) {
    let before = lane.orders();
    for (case, change) in cases {
        let mut wrong = ticket.clone();
        change(&mut wrong);
        assert_ne!(&wrong, ticket, "{case}");
        denied(lane.authorize(&wrong), words::INVALID_BINDING, case);
        denied(lane.redeem(&wrong), words::INVALID_BINDING, case);
    }
    assert_eq!(lane.orders(), before);
    lane.authorized(ticket);
    lane.redeemed(ticket);
}

/// No ticket says one kind and is another, and none takes an entry the Owner did not list for its kind there.
fn wrong_kind_or_entry(lane: &mut Lane) {
    let build = lane.bound("build");
    let mut for_a_tester = Frozen::of(&build);
    for_a_tester.role = "tester".into();
    let of_a_tester = lane.plan("tester", 0);
    let tester = lane.pins["tester"].workload;
    let elsewhere = id("another machine");
    let cases: Vec<(&str, Change)> = vec![
        ("no role", Box::new(|t| t.order.wishes.role.clear())),
        (
            "the role of another kind",
            Box::new(|t| t.order.wishes.role = "tester".into()),
        ),
        (
            "another kind than the role",
            Box::new(|t| {
                as_kind(t, "tester");
                t.order.wishes.role = "build".into();
            }),
        ),
        (
            "a kind with no admission",
            Box::new(|t| t.rule = route_of(&t.rule).into()),
        ),
        ("a word that is no kind", Box::new(|t| as_kind(t, "deploy"))),
        (
            "another kind than the plan's",
            Box::new(|t| as_kind(t, "tester")),
        ),
        (
            "a plan that calls itself another kind's",
            Box::new(|t| for_a_tester.put_in(t)),
        ),
        (
            "a plan of another kind",
            Box::new(|t| {
                of_a_tester.put_in(t);
                t.difficulty = Difficulty::Medium;
            }),
        ),
        (
            "another kind's entry",
            Box::new(|t| t.order.workload = tester),
        ),
        (
            "another admission",
            Box::new(|t| {
                let from = t.rule.rfind(':').unwrap() + 1;
                t.rule.replace_range(from.., &id("another epoch").to_hex());
            }),
        ),
        (
            "another machine",
            Box::new(|t| t.order.limits.machines = vec![elsewhere]),
        ),
        (
            "a choice of machines",
            Box::new(|t| t.order.limits.machines.push(elsewhere)),
        ),
    ];
    refuses_each(lane, &build, cases);
}

/// Machine-only work names no model and gets none, and work that asks a model has no machine-only way.
fn neither_route_stands_in(lane: &mut Lane) {
    let reprove = lane.bound("reprove");
    let plan = lane.plan("reprove", 0);
    let ahead = lane.pins["ahead"].workload;
    let cases: Vec<(&str, Change)> = vec![
        (
            "a model beside machine-only",
            Box::new(|t| t.model = "house/primary".into()),
        ),
        ("a model of blanks", Box::new(|t| t.model = " ".into())),
        (
            "a plan, though the Owner has a list for this role",
            Box::new(|t| plan.put_in(t)),
        ),
        (
            "an ordinary job whose words all stand in the entry",
            Box::new(|t| {
                t.order.wishes.role.clear();
                t.model = SOURCE.into();
                t.rule = "source.tar".into();
            }),
        ),
        (
            "machine-only of no kind",
            Box::new(|t| {
                t.order.wishes.role.clear();
                t.rule = MACHINE_ONLY.into();
            }),
        ),
        (
            "a machine-only kind this entry is not listed for",
            Box::new(|t| as_kind(t, "ahead")),
        ),
        (
            "another source revision",
            Box::new(|t| t.revision = SOURCE.replace('9', "8")),
        ),
        (
            "a choice of machines",
            Box::new(|t| t.order.limits.machines.push(id("another machine"))),
        ),
        ("no machine", Box::new(|t| t.order.limits.machines.clear())),
        (
            "another machine-only entry",
            Box::new(|t| t.order.workload = ahead),
        ),
    ];
    refuses_each(lane, &reprove, cases);

    let work = lane.bound("work");
    let cases: Vec<(&str, Change)> = vec![(
        "machine-only for an entry that asks a model",
        Box::new(|t| {
            let lane = t.rule[route_of(&t.rule).len()..].to_string();
            t.rule = format!("{MACHINE_ONLY}{lane}");
            t.model.clear();
        }),
    )];
    refuses_each(lane, &work, cases);

    // The Owner may list one entry for two kinds. A ticket is still of one of them, in its rule and its role.
    lane.enter(&[("reprove", "reprove"), ("ahead", "reprove")]);
    let reprove = lane.bound("reprove");
    let cases: Vec<(&str, Change)> = vec![(
        "the kind of one and the role of the other",
        Box::new(|t| t.order.wishes.role = "ahead".into()),
    )];
    refuses_each(lane, &reprove, cases);

    // The Owner may even list an entry that claims a device. Machine-only work is work on the CPU.
    let mut pin = lane.pins["reprove"].row.pin.clone();
    pin.request.devices.push(DeviceClaim {
        kind: Name::new("gpu"),
        count: 1,
        memory_mib: 512,
        features: vec![],
        sharing: Sharing::Exclusive,
    });
    lane.pin("with a device", &pin);
    let mut claims = lane.bound("reprove");
    lane.enter(&[("reprove", "with a device")]);
    claims.order.workload = lane.pins["with a device"].workload;
    let case = "a device beside machine-only";
    denied(lane.authorize(&claims), words::INVALID_BINDING, case);
    lane.enter(&KINDS.map(|(kind, _)| (kind, kind)));
}

/// What stood at the authorising is asked again at the redemption.
fn redemption_asks_again(lane: &mut Lane) {
    let before = lane.orders();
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
    assert_eq!(lane.orders(), before);
    lane.pass(jobs::LOOP_SERVE);
    lane.redeemed(&ticket);

    let planned = lane.bound("work");
    lane.authorized(&planned);
    lane.put_offer("primary", "primary, revised");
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
    lane.authorized(&fresh);
    lane.redeemed(&fresh);
    assert_eq!(lane.orders(), before + 2);
}

/// The first authorising freezes the route. Nothing after it chooses again.
fn first_authorising_freezes(lane: &mut Lane) {
    let ticket = lane.bound("build");
    lane.authorized(&ticket);
    let late = lane.draft("build");
    lane.prefer(["backup", "primary"]);
    // The same ticket stands, though its list is no longer the one its plan was made from.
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
    lane.authorized(&ticket);
    let order = lane.redeemed(&ticket).order.order;
    lane.pass(jobs::LOOP_PLACE);
    let placement = lane.s.seen(order).placements[0].1.clone();

    let home = lane.s.v.this_machine();
    lane.s.may(home, &[verbs::RESULT_OBSERVE]);
    let owner = lane.s.v.owner_person();
    let unit = Unit::new(UnitClass::ComputeSeconds, Name::new("gpu.compute_seconds"));
    let line = lane
        .s
        .v
        .open_line_with_cap(owner, unit.clone(), place(), 100);
    let home = MachineId(home.id);
    let started = lane.on_the_gate(|gate, times| {
        let call = CallId::of(&[b"the start the meter holds for"]);
        let create = task::CreateArgs::line("The metered start");
        let ask = CallReq {
            call,
            verb: tasks::verbs::CREATE,
            input: frame(bytes(&create)).encode(),
            presented: gate.present_signing_key(call, times).unwrap(),
            for_whom: None,
            place: place(),
        };
        let quote = meter::Quote {
            request: IssuerRequest {
                issuer: home,
                generation: 1,
                hold: HoldRequest {
                    line,
                    amount: ticket.budget,
                    unit: unit.clone(),
                    held_for: HeldFor::Act(call.0),
                },
            },
            effect: placement.key,
            client: home,
            person: owner.0,
            provider: "home".into(),
            account: "local".into(),
            parents: vec![],
            mode: meter::Mode::Measured,
            quantum_ms: 1_000,
            units: 1,
            restrictions: vec![],
        };
        let admission = gate.reserve_metered(&ask, &quote, times).unwrap();
        let answer = gate.call_metered(ask, &quote, &admission, times);
        done(answer, &tasks::verbs::CREATE);
        admission
    });
    let Admission { lease, .. } = started;

    assert!(lane.pass(jobs::LOOP_SERVE).launched.contains(&(order, 1)));
    lane.s.v.machine.later(2_500);
    let (exited, verdict) = (end(words::EXITED, Some(0), 2_500), &b"stands\n"[..]);
    let ended = [("VERDICT", verdict)];
    let scope = lane.s.scope.clone();
    let outputs = scope.ended(placement.machine, placement.key, exited, &ended);
    lane.pass(jobs::LOOP_SERVE);
    let attempt = lane.s.seen(order).attempts[0].1.clone();
    let (start, end) = (attempt.started_at, attempt.end.unwrap());
    let empty = Moment(start.0 + end.occupied_ms);
    let evidence = id("the measured end");
    let measured = meter::End::Measured {
        evidence,
        start,
        empty,
    };
    let settled = lane.on_the_gate(|gate, times| gate.finish_metered(&lease, &measured, times));
    let mut seen = EndEvidence {
        attempt: AttemptRef { order, n: 1 },
        key: placement.key,
        machine: placement.machine,
        devices: placement.devices,
        start,
        empty,
        end,
        evidence,
        evaluated_model: "house/primary".into(),
        worker_model: None,
        outputs,
        charge: Some(ChargeRef {
            line: lease.line.0,
            generation: lease.generation,
            hold: lease.hold.0,
            take: lease.take,
            effect: lease.effect,
            receipt: settled.unwrap().id.0,
            unit: unit.name.to_string(),
        }),
    };
    let observe = verbs::RESULT_OBSERVE;
    let named = lane.s.machine(observe.clone(), &seen);
    denied(named, words::RESULT_INVALID, "a cost that names a model");
    seen.evaluated_model.clear();
    let cost: Cost = decode(&done(lane.s.machine(observe.clone(), &seen), &observe).0);
    assert_eq!((cost.seconds, cost.observed), (3, seen));
}

/// A job of no lane is bound as it always was: one that names its model in its entry, and one on a frozen plan.
fn ordinary_jobs_stand(lane: &mut Lane) {
    let plain = lane.s.job("an ordinary job").ticket;
    let planned = lane.draft("tester");
    for ticket in [plain, planned] {
        lane.authorized(&ticket);
        assert_eq!(lane.redeemed(&ticket).order.row.wishes, Wishes::default());
    }
}

/// The binder refuses before the Gate is asked, and never turns to another route or kind.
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

/// Where the Owner set nothing the lane takes a job of every kind, and a ticket from before he set the switch is void.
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
        lane.authorized(&ticket);
        lane.redeemed(&ticket);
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
