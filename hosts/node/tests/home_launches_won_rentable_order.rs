//! Who launches an order that may also rent, at a home with the real local scope: the placing and the serving loop, the
//! claim, the Gate's meter and the scope's own door. The machine's unit manager, the provider of boxes and every other
//! machine are stand-ins that keep what they were asked for.

#[path = "../../../packs/pack-gpu-jobs/tests/laboratory/mod.rs"]
mod laboratory;
#[path = "../../../packs/pack-gpu-jobs/tests/laboratory/seats.rs"]
#[allow(dead_code)]
mod seats;

use core_gate::effect::{LookUp, OutsidePort, RequestFrame, SendOutcome, WireRequest};
use core_gate::types::{CallId, ReadState};
use core_grant::{GrantId, Reach};
use core_pack_api::ContentHash;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::decls::setting::{Value, place_key};
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::View;
use host_job_unit::Cause;
use host_node::native_job::attempt_key_for;
use host_node::outside::local_scope::{self, LocalScope, UNIT, UnitSpec};
use host_node::rental::{self, Admitted};
use laboratory::{RATE, STAND_IN, bytes, id};
use pack_budget_presets::policy;
use pack_gpu_jobs::declaration::UNIT_OF_PAYER;
use pack_gpu_jobs::forms::all_in::Offer;
use pack_gpu_jobs::forms::*;
use pack_gpu_jobs::{keys, verbs, words};
use proofs_host::seats::Unit as Units;
use proofs_host::{LineId, Unit, UnitClass};
use seats::{Seats, lead_grant_on, place};
use std::collections::BTreeMap;
use std::fs::DirBuilder;
use std::os::unix::fs::DirBuilderExt;
use std::sync::{Arc, Mutex};

const SECOND: u64 = 1_000;
/// The most a run takes, far more than any test lets pass.
const RUN: u64 = 1_800 * SECOND;
/// More than every run and box of a test costs, on either line.
const PLENTY: u64 = 10_000;
const WORKER: &[u8] = b"#!/bin/sh\nexit 0\n";
const LAUNCH: Name = Name::new("linux-scope.host.launch");

/// A launch the home is asked for out of turn, and what it said: to what the run may cost, and at its own door.
#[derive(Default)]
struct Question {
    launch: Option<ScopeLaunch>,
    answer: Option<(Result<(), Refusal>, SendOutcome)>,
}

/// Asks the home's own scope, at the next tick and with what the vault holds then, as the Gate asks it for a launch.
struct Asker {
    scope: Arc<dyn OutsidePort + Send + Sync>,
    lead: Id,
    question: Arc<Mutex<Question>>,
}

impl OutsidePort for Asker {
    fn send(&self, _: Id, _: &[u8]) -> SendOutcome {
        SendOutcome::Unknown
    }

    fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
        LookUp::CannotTell
    }

    fn observes_vault(&self) -> bool {
        true
    }

    fn on_tick(&self, read: &ReadState) {
        let mut question = self.question.lock().unwrap();
        let Some(launch) = question.launch.take() else {
            return;
        };
        let frame = RequestFrame {
            host: pack_linux_scope::HOST.into(),
            method: "POST".into(),
            path: "/scope/launch".into(),
            body: bytes(&launch),
            ..RequestFrame::default()
        };
        let quoted = self.scope.meter_quote(
            read,
            CallId::of(&[b"what may this run cost"]),
            self.lead,
            place(),
            Some(&LAUNCH),
            &frame.encode(),
            read.times.authority,
        );
        let act = id("a launch at the home's own door");
        let wire = WireRequest {
            act,
            number: 0,
            destination: frame.host,
            method: frame.method,
            path: frame.path,
            query: frame.query,
            headers: frame.headers,
            header: None,
            payload: frame.body,
            is_look_up: false,
            within_ms: None,
        };
        let sent = self.scope.send(act, &bytes(&wire));
        question.answer = Some((quoted.map(drop), sent));
    }
}

/// The seats' vault on a home whose scope is the real one. The lead may spend its seconds, and from the other line the
/// carrier may rent a box for the lead.
struct Home {
    s: Seats,
    here: Id,
    unit: Arc<Units>,
    question: Arc<Mutex<Question>>,
    cash: LineId,
}

impl Home {
    fn open() -> Home {
        let mut s = Seats::open();
        let (here, owner) = (s.v.this_machine().id, s.v.owner_person());
        let mut line = |class, unit| {
            let unit = Unit::new(class, unit);
            s.v.open_line_with_cap(owner, unit, place(), PLENTY as i64)
        };
        let seconds = line(UnitClass::ComputeSeconds, Name::new("second"));
        let cash = line(UnitClass::Cash, UNIT_OF_PAYER);
        s.v.take_back(GrantId(s.grant));
        s.grant = lead_grant_on(&mut s.v, s.lead, BTreeMap::from([(seconds.0, PLENTY)]));
        let rents = [verbs::BOX_QUOTE, verbs::BOX_RENT];
        s.may(Holder::person(s.lead.person), &rents);
        let (carrier, pays) = (s.carrier.person, BTreeMap::from([(cash.0, PLENTY)]));
        let reach = Reach::At(place());
        s.v.give_with_line_maxima(Holder::person(carrier), None, &rents, reach, pays);

        let [mirror, state, scratch] = ["mirror", "state", "scratch"].map(|name| {
            let folder = s.v.machine.folder().join(name);
            let made = DirBuilder::new().mode(0o700).create(&folder);
            made.expect("a private folder");
            folder
        });
        std::fs::write(mirror.join("score"), WORKER).expect("the worker lies in the mirror");
        let scope = LocalScope {
            machine: here,
            place: place(),
            room: s.room,
            lead: s.lead.person.0,
            mirror,
            state,
            scratch,
            account: "worker-acct".into(),
            line: seconds.0,
            unit: Name::new("second"),
        };
        let (unit, question) = (Arc::<Units>::default(), Arc::<Mutex<Question>>::default());
        let (backend, asked) = (unit.clone(), question.clone());
        let added = [
            pack_linux_scope::declaration(),
            pack_budget_presets::declaration(),
        ];
        let [linux_scope, budget] = added.clone();
        let build = s.v.build.clone();
        s.v.build = build
            .with_pack(linux_scope, pack_linux_scope::body())
            .with_pack(budget, pack_budget_presets::body())
            .opening_with(move |opening| {
                let installed = local_scope::install(opening, scope.clone(), backend.clone());
                installed.expect("the local scope");
                let outside = &mut opening.ports.outside;
                let asker = Asker {
                    scope: outside[&Name::new(pack_linux_scope::HOST)].clone(),
                    lead: scope.lead,
                    question: asked.clone(),
                };
                outside.insert(Name::new("test.asker"), Arc::new(asker));
            });
        s.v.reopen();
        for pack in &added {
            s.v.install(pack);
        }
        let mut home = Home {
            s,
            here,
            unit,
            question,
            cash,
        };
        home.signs(owner.0);
        home.settles();
        home
    }

    /// The Owner's limits of both lines, and his word that the work of the place goes on.
    fn signs(&mut self, owner: Id) {
        let limit = |provider: Name, class, unit| policy::Limit {
            scope: policy::Scope {
                line: policy::LineKey {
                    provider: provider.to_string(),
                    payer: owner,
                    class,
                    unit,
                },
                place: place(),
                account: None,
                person: None,
                tree: None,
                project: None,
                purpose: None,
            },
            aliases: Vec::new(),
            owner,
            kind: policy::Kind::Authority,
            from: Moment(0),
            until: Moment(u64::MAX / 4),
            zone: "UTC".into(),
            windows: Vec::new(),
            cap: PLENTY,
            max_price: None,
            slots: None,
            permission: id("the Owner's word"),
        };
        let seconds = (policy::Class::ComputeSeconds, Name::new("second"));
        let limits = vec![
            limit(pack_linux_scope::PACK, seconds.0, seconds.1),
            limit(STAND_IN, policy::Class::Cash, UNIT_OF_PAYER),
        ];
        let v = &mut self.s.v;
        let change = policy::Change {
            source: "both lines".into(),
            place: place(),
            revision: 1,
            replaces: None,
            words: "Enough for the home and for a box.".into(),
            spoken_at: Moment(v.now()),
            limits,
        };
        let verb = pack_budget_presets::verbs::LIMITS_CHANGE;
        let _: policy::Entry = v.owner(verb, &change, place());
        let resumed = pack_notes::forms::CreateArgs {
            kind: "observation".into(),
            title: "resumed".into(),
            text: "resumed".into(),
            tags: vec!["wake-pause".into()],
            about: Vec::new(),
            overrides: Default::default(),
            source: Source::UserStated,
            written_from: Vec::new(),
            origin: None,
        };
        let verb = pack_notes::verbs::CREATE;
        let _: pack_notes::forms::Created = v.owner(verb, &resumed, place());
    }

    /// Both loops at every tick, a box after a minute with every home busy, and this home as its own scope.
    fn settles(&mut self) {
        let every = Trigger::Every {
            period_ms: SECOND / 2,
            first: None,
        };
        let map = |entries: Vec<(String, Value)>| Value::Map(entries.into_iter().collect());
        let clock = ["gap_s", "per_hour", "deadline_s"];
        let clock = map(clock.map(|name| (name.to_string(), Value::Int(60))).into());
        let account = format!("{STAND_IN}/{}", id("the account").to_hex());
        let pays = Value::List(vec![Value::Text(self.cash.0.to_hex())]);
        let settings = [
            (keys::LOOP_PLACE_EVERY, every.to_value()),
            (keys::LOOP_SERVE_EVERY, every.to_value()),
            (keys::RENT_OVERFLOW_AFTER_SECS, Value::Int(60)),
            (keys::RENT_ACCOUNTS, map(vec![(account, pays)])),
            (
                pack_talk::keys::WAKE_CLOCK,
                map(vec![(place_key(&place()), clock)]),
            ),
        ];
        for (key, value) in settings {
            self.s.v.put_setting(key, value);
        }
        self.serves(pack_linux_scope::PACK);
    }

    /// The scope that fills the serving loop's port from now on.
    fn serves(&mut self, filler: Name) {
        let filler = Value::Text(filler.to_string());
        self.s.v.put_setting(keys::SCOPE_FILLED_BY, filler);
    }

    /// The loop serves another machine now, whose scope is the stand-in: it takes what this home takes.
    fn another_serves(&mut self, machine: Id) {
        let scope = &self.s.scope;
        scope.tell(machine, |facts| facts.scopes = vec![UNIT]);
        scope.known().home = Some(machine);
        self.serves(STAND_IN);
        self.passes(2);
    }

    /// So many seconds, with a pass of both loops in each.
    fn passes(&mut self, seconds: usize) {
        for _ in 0..seconds {
            self.s.v.tick_after(SECOND);
        }
    }

    /// The passes until `there` finds something.
    fn until<T>(&mut self, what: &str, there: impl Fn(&mut Home) -> Option<T>) -> T {
        for _ in 0..200 {
            if let Some(found) = there(self) {
                return found;
            }
            self.passes(1);
        }
        panic!("{what} did not come")
    }

    /// An order of the lead's that the carrier placed, and the key of its first attempt. One that may rent wants a
    /// machine to itself: the home is busy for it while anything runs there.
    fn ordered(&mut self, tag: &str, rents: bool, machines: Vec<Id>) -> (BoundOrder, Id) {
        let s = &mut self.s;
        let (lead, grant, now) = (s.lead, s.grant, s.v.now());
        let mut job = s.job_with(lead, grant, tag, false, |pin| {
            pin.scope_form = UNIT;
            pin.spec = bytes(&UnitSpec {
                entry: "score".into(),
                pin: ContentHash::of(WORKER),
                inputs: Vec::new(),
                tasks: 16,
                grace_ms: SECOND,
            });
            pin.request = Request {
                threads: 1,
                memory_mib: 64,
                disk_mib: 128,
                whole_machine: rents,
                ..Request::default()
            };
        });
        let ticket = &mut job.ticket;
        ticket.deadline = Moment(now + 4 * RUN);
        ticket.order.wait = Wait::Until(Moment(now + RUN));
        ticket.order.cutoff_ms = Some(RUN);
        ticket.order.limits.machines = machines;
        if rents {
            ticket.order.rent_from = Some(self.cash.0);
            ticket.unit = UNIT_OF_PAYER.to_string();
            ticket.budget = PLENTY;
        }
        s.authorize(lead, &job);
        let order = s.redeemed(&job).0;
        let bound = s.call(lead, verbs::ORDER_BOUND, &OrderRef { order });
        (bound, attempt_key_for(order, 1))
    }

    /// The home runs something else when an order comes that may rent, until its provider's offer is in hand: what
    /// the home runs, the order with its key, and the offer.
    fn offered(&mut self) -> (Id, (BoundOrder, Id), Offer) {
        let here = self.here;
        let running = self.ordered("what the home runs", false, vec![here]).1;
        self.launched_here(running);
        let (bound, key) = self.ordered("may rent", true, Vec::new());
        self.until("the proposal of a box", |home| {
            (home.claim(&bound)? == ClaimState::Proposed).then_some(())
        });
        let args = RentArgs {
            order: bound.order.order,
            n: 1,
            provider: STAND_IN,
            account: id("the account"),
            class: String::new(),
            region: String::new(),
        };
        let v = &mut self.s.v;
        let prove = v.signer(self.s.carrier.key);
        let offer = rental::quote(v.host(), &bound, &args, &prove).expect("an offer for a box");
        (running, (bound, key), offer)
    }

    fn admit(&mut self, bound: &BoundOrder, offer: &Offer) -> Admitted {
        let v = &mut self.s.v;
        let prove = v.signer(self.s.carrier.key);
        rental::admit(v.host(), bound, 1, offer, &prove)
    }

    /// Who has the first attempt of the order.
    fn claim(&mut self, bound: &BoundOrder) -> Option<ClaimState> {
        let view = self.s.v.host().gate().store_snapshot();
        let row = view.get(&ClaimRow::key(bound.order.order, 1))?;
        let row: ClaimRow = row.read_in_form().ok()?;
        Some(row.state)
    }

    /// How often this home's unit manager was handed the attempt, and how often another machine was.
    fn launches(&self, key: Id) -> (usize, usize) {
        let here = self.unit.launches();
        let here = here.iter().filter(|plan| plan.request.key == key);
        let known = self.s.scope.known();
        let elsewhere = known.launches.iter().filter(|launch| launch.key == key);
        (here.count(), elsewhere.count())
    }

    fn launched_here(&mut self, key: Id) {
        self.until("the launch at home", |home| {
            (home.launches(key).0 > 0).then_some(())
        });
    }

    /// The launch as the other machine was asked for it. The loop serves this home again after it.
    fn launched_elsewhere(&mut self, key: Id) -> ScopeLaunch {
        let launch = self.until("the launch on the other machine", |home| {
            let known = home.s.scope.known();
            let asked = known.launches.iter().find(|launch| launch.key == key);
            asked.cloned()
        });
        self.serves(pack_linux_scope::PACK);
        launch
    }

    /// What this home runs ends, and it has room for an order that wants it whole.
    fn ends(&mut self, key: Id) {
        self.unit.end(key, Cause::Exited, Some(0), SECOND);
    }

    /// The word this home refuses the launch with. Its own door lets it in no more than its meter does.
    fn refuses(&mut self, launch: ScopeLaunch) -> Name {
        self.question.lock().unwrap().launch = Some(launch);
        self.passes(1);
        let answer = self.question.lock().unwrap().answer.take();
        let (quoted, sent) = answer.expect("the home was asked");
        assert!(matches!(sent, SendOutcome::Failed { .. }), "{sent:?}");
        quoted.expect_err("the home refuses it").word
    }

    /// The boxes that were asked for.
    fn boxes(&self) -> usize {
        self.s.scope.known().boxes.len()
    }
}

/// The home is free when the order comes: it wins the attempt and launches it, and nobody asks for a box.
#[test]
fn a_home_launches_the_order_it_won_though_it_may_rent() {
    let mut home = Home::open();
    let (bound, key) = home.ordered("may rent", true, Vec::new());
    home.launched_here(key);
    home.passes(4);
    let machine = home.here;
    assert_eq!(home.claim(&bound), Some(ClaimState::Home { machine }));
    assert_eq!((home.launches(key), home.boxes()), ((1, 0), 0));
}

/// A box won the same order and runs it: the home refuses the attempt, though it has room for it by then.
#[test]
fn a_home_refuses_the_order_a_rented_box_won() {
    let mut home = Home::open();
    let (running, (bound, key), offer) = home.offered();
    let Admitted::Claimed(attempt) = home.admit(&bound, &offer) else {
        panic!("the box takes the attempt")
    };
    let machine = id("the machine the box is");
    let up = RentState::Up {
        resource: "box-0017".into(),
        rate: RATE,
        machine: Some(machine),
    };
    let provider = &home.s.scope;
    let mut known = provider.known();
    known.boxes.get_mut(&attempt.box_id).unwrap().state = up;
    drop(known);
    home.passes(2);
    home.another_serves(machine);
    let launch = home.launched_elsewhere(key);
    home.ends(running);
    home.passes(4);
    assert_eq!(home.refuses(launch), words::INVALID_BINDING);
    assert_eq!((home.launches(key), home.boxes()), ((0, 1), 1));
}

/// An order for another machine alone is refused here, and one for this machine alone, which never rents, runs.
#[test]
fn a_home_takes_the_machines_of_an_order_as_they_are_written() {
    let mut home = Home::open();
    let (here, other) = (home.here, id("another machine"));
    home.another_serves(other);
    let key = home.ordered("for the other one", false, vec![other]).1;
    let launch = home.launched_elsewhere(key);
    assert_eq!(home.refuses(launch), words::INVALID_BINDING);
    assert_eq!(home.launches(key), (0, 1));
    let key = home.ordered("for this one", false, vec![here]).1;
    home.launched_here(key);
    assert_eq!(home.launches(key), (1, 0));
}

/// The home becomes free with the offer of a box in hand, and both go for the attempt: the home has launched it when the
/// rent is tried, which gets nothing, and it is launched that one time.
#[test]
fn an_attempt_both_go_for_is_launched_once() {
    let mut home = Home::open();
    let (running, (bound, key), offer) = home.offered();
    home.ends(running);
    home.launched_here(key);
    let told = home.admit(&bound, &offer);
    let taken = |why: &Refusal| why.word == words::ORDER_CLAIMED;
    assert!(
        matches!(&told, Admitted::Held { why, .. } if taken(why)),
        "{told:?}"
    );
    home.passes(4);
    assert_eq!((home.launches(key), home.boxes()), ((1, 0), 0));
}

/// A signed Pause limit over this launch refuses its quote, so no hold is taken while paused.
#[test]
fn a_signed_pause_limit_refuses_the_meter_quote() {
    let mut home = Home::open();
    let here = home.here;
    let (_, key) = home.ordered("paused at home", false, vec![here]);
    home.launched_here(key);
    let owner = home.s.v.owner_person().0;
    let pause = policy::Limit {
        scope: policy::Scope {
            line: policy::LineKey {
                provider: pack_linux_scope::PACK.to_string(),
                payer: owner,
                class: policy::Class::ComputeSeconds,
                unit: Name::new("second"),
            },
            place: place(),
            account: None,
            person: None,
            tree: None,
            project: None,
            purpose: None,
        },
        aliases: Vec::new(),
        owner,
        kind: policy::Kind::Pause,
        from: Moment(0),
        until: Moment(u64::MAX / 4),
        zone: "UTC".into(),
        windows: Vec::new(),
        cap: PLENTY,
        max_price: None,
        slots: None,
        permission: id("the Owner's word"),
    };
    let change = policy::Change {
        source: "pause the home".into(),
        place: place(),
        revision: 1,
        replaces: None,
        words: "Compute spend is paused.".into(),
        spoken_at: Moment(home.s.v.now()),
        limits: vec![pause],
    };
    let verb = pack_budget_presets::verbs::LIMITS_CHANGE;
    let _: policy::Entry = home.s.v.owner(verb, &change, place());
    let launch = ScopeLaunch {
        key,
        scope_form: UNIT,
        spec: bytes(&UnitSpec {
            entry: "score".into(),
            pin: ContentHash::of(WORKER),
            inputs: Vec::new(),
            tasks: 16,
            grace_ms: SECOND,
        }),
        args: Vec::new(),
        request: Request {
            threads: 1,
            memory_mib: 64,
            disk_mib: 128,
            ..Request::default()
        },
        devices: Vec::new(),
        cutoff_at: Some(Moment(home.s.v.now() + RUN)),
        require: REQUIRE_DEFAULT.to_vec(),
        network: NETWORK_NONE,
        outputs: Vec::new(),
    };
    home.question.lock().unwrap().launch = Some(launch);
    home.passes(1);
    let answer = home.question.lock().unwrap().answer.take();
    let (quoted, _) = answer.expect("the home was asked");
    let refused = quoted.expect_err("a signed pause limit refuses the quote");
    assert_eq!(
        refused.word,
        Name::new("gate.meter_unavailable"),
        "{refused:?}"
    );
    assert!(refused.why.contains("pause"), "{refused:?}");
}
