//! `gpu.machine.admission`: what a lane may start on a machine now, and what still stands on it. A machine leaves
//! when it drains, its scope said so under the present Setting, and nothing it ran, owes or rents is open.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_gate::core_body::part_b::machine::{self, MachineArgs, MachineSeen, ShowLinkArgs};
use core_gate::open::Start;
use core_grant::Reach;
use core_line::{LineId, Unit, UnitClass};
use core_machine::TemporaryUse;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use laboratory::*;
use pack_gpu_jobs::declaration::UNIT_OF_PAYER;
use pack_gpu_jobs::forms::*;
use pack_gpu_jobs::{jobs, keys, verbs, words};
use proofs_host::{Host, Machine, Vault, done, refused};
use std::process::Command;

const ROLE: &str = "training";
const FILE: (&str, &[u8]) = ("result", b"finished");
type Pass = core_pack_api::base::register::Name;
const SERVE: Pass = jobs::LOOP_SERVE;
const PLACE: Pass = jobs::LOOP_PLACE;

/// Home, and a machine that joined it for a while: the Owner's calls run its passes.
struct Lane {
    v: Vault,
    scope: Scope,
    m: Id,
    peer: Option<Host>,
    _folder: Machine,
    line: Option<LineId>,
}

impl Lane {
    fn open(rents: bool, asks: Option<&str>) -> Lane {
        let (mut v, scope) = vault(rents, asks);
        let folder = Machine::new();
        let mut opening = folder.opening();
        opening.start = Start::Joining;
        let mut peer = proofs_host::open(opening);
        let at = core_vault::log::log_place();
        let link = ShowLinkArgs {
            reach: Reach::At(world()),
            answer: None,
            temporary: Some(TemporaryUse {
                job: Some(id("lane")),
                cutoff: Moment(v.now() + 3_600_000),
            }),
        };
        let offer = v.owner(machine::SHOW_LINK, &link, at);
        let m: Id = v.owner(machine::REDEEM, &peer.answer_pairing(&offer).unwrap(), at);
        scope.known().home = Some(m);
        let peer = Some(peer);
        let (_folder, line) = (folder, None);
        Lane {
            v,
            scope,
            m,
            peer,
            _folder,
            line,
        }
    }

    /// The lane's role is open on the machine, which serves.
    fn working() -> (Lane, Id) {
        let mut lane = Lane::open(false, None);
        serving(&mut lane.v);
        lane.roles(&[ROLE]);
        lane.pass(SERVE);
        let workload = lane.pin("train", 1);
        lane.entries(&[workload]);
        (lane, workload)
    }

    fn told(&mut self) -> LaneAdmission {
        let ask = (self.m, ROLE, world());
        self.v.owner(verbs::MACHINE_ADMISSION, &ask, world())
    }

    fn allowed(&mut self) -> Vec<Id> {
        self.told().allowed
    }

    /// What stands on the machine: runs, runs whose end is not sure, outputs and bills.
    fn open_work(&mut self) -> [u64; 4] {
        let a = self.told();
        [
            a.active,
            a.unconfirmed,
            a.outputs_pending,
            a.accounting_pending,
        ]
        .map(|n| n as u64)
    }

    fn pass(&mut self, pass: Pass) -> PassReport {
        self.v.owner(pass, &(), world())
    }

    fn pin(&mut self, tag: &str, threads: u32) -> Id {
        let mut workload = pin(tag);
        workload.request.threads = threads;
        workload.outputs = vec![FILE.0.into()];
        workload.retry_safe = false;
        let pinned: WorkloadRef = self.v.owner(verbs::WORKLOAD_PIN, &workload, world());
        pinned.workload
    }

    fn roles(&mut self, roles: &[&str]) {
        let roles = roles.iter().map(|role| Value::Text(role.to_string()));
        self.v
            .put_setting(keys::MACHINE_WORK_ROLES, Value::List(roles.collect()));
    }

    fn entries(&mut self, pins: &[Id]) {
        let pins = pins.iter().map(|pin| Value::Text(pin.to_hex())).collect();
        let entry = (format!("{}/{ROLE}", self.m.to_hex()), Value::List(pins));
        self.v
            .put_setting(keys::LANE_ENTRIES, Value::Map([entry].into()));
    }

    fn filler(&mut self, name: &str) {
        self.v
            .put_setting(keys::SCOPE_FILLED_BY, Value::Text(name.into()));
    }

    fn order(&mut self, workload: Id, change: impl FnOnce(&mut PlaceArgs)) -> Id {
        let mut args = order_of(workload);
        args.wishes.role = ROLE.into();
        change(&mut args);
        let placed: OrderOutcome = self.v.owner(verbs::ORDER_PLACE, &args, world());
        placed.order
    }

    /// An order the placing pass gave the machine, and the key it would run under.
    fn placed(&mut self, workload: Id, change: impl FnOnce(&mut PlaceArgs)) -> (Id, Id) {
        let order = self.order(workload, change);
        assert_eq!(self.pass(PLACE).placed, [(order, 1, self.m)]);
        (order, key_of(&seen(&mut self.v, order), 1))
    }

    fn run(&mut self, key: Id, state: ScopeState) {
        self.scope.known().runs.insert((self.m, key), state);
    }

    fn drained(&mut self) -> bool {
        let told = self.told();
        drained(&told)
    }

    /// The run under `key` ends with its file, which stays owed until the machine gives it.
    fn ends(&mut self, order: Id, key: Id) {
        self.scope.known().refuses.insert("output");
        let how = end(words::EXITED, Some(0), 77);
        self.scope.ended(self.m, key, how.clone(), &[FILE]);
        self.pass(SERVE);
        assert_eq!(self.open_work(), [0, 0, 1, 0]);
        assert!(!self.drained());
        self.scope.known().refuses.clear();
        self.pass(SERVE);
        self.pass(PLACE);
        let read = seen(&mut self.v, order);
        assert_eq!(read.state.state, OrderState::Done);
        assert_eq!(
            (&read.attempts[0].1.end, read.outputs.len()),
            (&Some(how), 1)
        );
        assert_eq!(self.open_work(), [0; 4]);
    }

    /// An order whose box is rented on the Owner's line.
    fn rent(&mut self, workload: Id) -> Id {
        let owner = self.v.owner_person();
        let unit = Unit::new(UnitClass::Cash, UNIT_OF_PAYER);
        let line = match self.line {
            Some(line) => line,
            None => self.v.open_line_with_cap(owner, unit, world(), 1_000_000),
        };
        self.line = Some(line);
        let account = format!("{STAND_IN}/{}", id("account").to_hex());
        let lines = Value::List(vec![Value::Text(line.0.to_hex())]);
        self.v
            .put_setting(keys::RENT_ACCOUNTS, Value::Map([(account, lines)].into()));
        let order = self.order(workload, |o| {
            (o.rent_from, o.cutoff_ms) = (Some(line.0), Some(600_000));
        });
        let args = RentArgs {
            order,
            n: 1,
            provider: STAND_IN,
            account: id("account"),
            class: String::new(),
            region: String::new(),
        };
        let quote: BoxQuote = self.v.owner(verbs::BOX_QUOTE, &args, world());
        let told = ActInput {
            payer: Some(line.0),
            amount: Some(quote.amount),
            ..frame(bytes(&args))
        };
        done(
            self.v.owner_frame(verbs::BOX_RENT, told, world()),
            &verbs::BOX_RENT,
        );
        order
    }

    /// What the provider tells of its boxes that are not gone.
    fn boxes(&self, state: RentState, term: Option<(bool, u64, Moment)>) {
        for one in self.scope.known().boxes.values_mut() {
            if !matches!(one.state, RentState::Gone { .. }) {
                (one.state, one.term) = (state.clone(), term);
            }
        }
    }

    fn up(&self, term: Option<(bool, u64, Moment)>) {
        let (resource, rate, machine) = ("box-1".into(), RATE, Some(self.m));
        self.boxes(
            RentState::Up {
                resource,
                rate,
                machine,
            },
            term,
        );
    }

    fn expiry(&mut self) -> Option<(u64, Moment)> {
        let told = self.told().expiry;
        told.map(|told| (told.revision, told.expires_at))
    }

    fn close(mut self) {
        self.peer.take().unwrap().close();
    }
}

/// What the tool that retires a machine makes of the answer.
fn drained(a: &LaneAdmission) -> bool {
    let check = "from runpy import run_path; from sys import argv; import json; \
        print(run_path('../../tools/lane/day_retire.py')['drained'](json.loads(argv[1])))";
    let hex = |id: Option<Id>| id.map_or("null".into(), |id| format!("\"{}\"", id.to_hex()));
    let told = format!(
        r#"{{"draining":{},"epoch":{},"ack":{},"allowed":{:?},"blockers":[],"active":{},"unconfirmed":{},"outputs_pending":{},"accounting_pending":{}}}"#,
        a.draining,
        hex(a.epoch),
        hex(a.ack),
        a.allowed.iter().map(Id::to_hex).collect::<Vec<_>>(),
        a.active,
        a.unconfirmed,
        a.outputs_pending,
        a.accounting_pending,
    );
    let out = Command::new("python3")
        .args(["-I", "-B", "-c", check, &told])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    out.stdout == b"True\n"
}

/// The lane's list is what the Owner entered and the machine can take now: its role, its room, its scope. The Owner
/// alone reads it, for the place he asks at; an entry he takes back closes a start that was placed already.
#[test]
fn lane_piece() {
    let mut l = Lane::open(false, None);
    switch(&mut l.v, "off");
    let first = l.told();
    for word in [words::EXECUTION_OFF, words::NO_SCOPE] {
        assert!(first.blockers.contains(&word));
    }
    serving(&mut l.v);
    let (w, full, big) = (
        l.pin("train", 1),
        l.pin("all threads", 16),
        l.pin("too big", 17),
    );
    l.entries(&[full, w, big]);
    for roles in [&["inference"][..], &[]] {
        l.roles(roles);
        l.pass(SERVE);
        assert!(l.allowed().is_empty());
    }
    l.roles(&[ROLE]);
    l.pass(SERVE);
    let told = l.told();
    assert!(told.epoch.is_some() && told.ack == told.epoch);
    assert_eq!(told.allowed, [full, w], "in the Owner's order");
    for (threads, left) in [(1, vec![w]), (i64::from(u32::MAX) + 1, vec![])] {
        let free = Value::Map([("threads".into(), Value::Int(threads))].into());
        l.v.put_setting(keys::MACHINE_KEEP_FREE, free);
        assert_eq!(l.allowed(), left);
    }
    l.v.clear_setting(keys::MACHINE_KEEP_FREE);
    for other in ["", "another-scope"] {
        l.filler(other);
        assert!(l.allowed().is_empty());
    }
    let ask = (l.m, ROLE, world());
    let bea = l.v.let_in("Bea", Some(world()));
    let read = verbs::MACHINE_ADMISSION;
    let no = refused(l.v.call_as(&bea.key, read.clone(), &ask, world()));
    assert_eq!(no.word, core_grant::words::MISSING_POWER);
    l.v.give(
        Holder::person(bea.person),
        None,
        &[read.clone()],
        Reach::At(world()),
    );
    let no = refused(l.v.call_as(&bea.key, read.clone(), &ask, world()));
    assert_eq!(no.word, words::NOT_ISSUER);
    refused(l.v.owner_answer(read.clone(), &(l.m, ROLE, facet("a")), world()));
    refused(l.v.owner_answer(read, &(ask, 1u8), world()));

    l.filler("");
    // Placed by the machine's last word while it does not serve; the entry is gone when it serves again.
    let (order, _) = l.placed(w, |_| {});
    l.entries(&[]);
    l.filler(STAND_IN.as_str());
    assert!(l.pass(SERVE).launched.is_empty());
    let ended = seen(&mut l.v, order).attempts[0].1.end.clone();
    assert_eq!(ended.unwrap().occupied_ms, 0);
    assert!(l.pass(PLACE).placed.is_empty());
    assert!(matches!(
        seen(&mut l.v, order).state.state,
        OrderState::Open { .. }
    ));
    cancel(&mut l.v, order);
    // Two orders for all of the machine: both placed by one offer, one started.
    l.entries(&[full]);
    l.placed(full, |_| {});
    l.placed(full, |_| {});
    assert_eq!(l.pass(SERVE).launched.len(), 1);
    l.close();
}

/// With nothing set the lane takes every role and every pinned workload, and has an epoch that a ticket can name. What
/// the Owner sets closes it: a list without the workload, a list without the role, execution off.
#[test]
fn a_lane_nobody_closed_takes_every_role_and_every_pinned_workload() {
    let mut l = Lane::open(false, None);
    l.filler(STAND_IN.as_str());
    let mut pins = [l.pin("one", 1), l.pin("two", 1)];
    pins.sort();
    l.pass(SERVE);
    let mut open = l.told();
    open.allowed.sort();
    assert!(open.blockers.is_empty() && open.allowed == pins, "{open:?}");
    assert!(open.epoch.is_some() && open.ack == open.epoch);
    l.placed(pins[0], |_| {});

    l.entries(&pins[1..]);
    assert_eq!(l.allowed(), pins[1..]);
    l.roles(&["inference"]);
    let closed = l.told();
    assert!(closed.allowed.is_empty() && closed.blockers == [words::LANE_CLOSED]);
    switch(&mut l.v, "off");
    let off = l.told();
    assert!(off.blockers.contains(&words::EXECUTION_OFF) && off.epoch != open.epoch);
    l.close();
}

/// A drain starts nothing and forgets nothing: a key whose start was cut off is looked up, by the lane's orders and
/// by one without a role; it counts until its end and its file are home, and what never started counts nothing.
#[test]
fn drain_resolves_interrupted_and_legacy_keys_before_end() {
    let running = ScopeState::Running { cutoff_at: None };
    let (mut l, w) = Lane::working();
    for (role, quiet, state, open) in [
        (ROLE, true, &running, [1, 0, 0, 0]),
        (ROLE, true, &ScopeState::CannotTell, [0, 1, 0, 0]),
        ("", false, &running, [1, 0, 0, 0]),
    ] {
        let (order, key) = l.placed(w, |o| o.wishes.role = role.into());
        l.scope.known().quiet = quiet;
        l.run(key, state.clone());
        switch(&mut l.v, "draining");
        let before = l.told();
        assert!(before.draining && before.allowed.is_empty() && before.ack.is_none());
        assert!(l.pass(SERVE).launched.is_empty());
        assert_eq!(l.told().ack, before.epoch);
        assert_eq!(l.open_work(), open);
        assert!(seen(&mut l.v, order).attempts[0].1.end.is_none() && !l.drained());
        l.run(key, running.clone());
        l.pass(SERVE);
        l.ends(order, key);
        assert!(l.drained());
        l.scope.known().quiet = false;
        switch(&mut l.v, "on");
        l.pass(SERVE);
    }
    assert!(l.scope.asked("launch", l.m).is_empty());

    let (order, _) = l.placed(w, |_| {});
    switch(&mut l.v, "draining");
    cancel(&mut l.v, order);
    l.pass(SERVE);
    l.pass(PLACE);
    assert_eq!(seen(&mut l.v, order).state.state, OrderState::Cancelled);
    assert_eq!(l.open_work(), [0; 4]);
    // An acknowledgement is of one revision, by the scope that fills the port; a payload with no end is owed too.
    l.filler("another-scope");
    assert!(l.told().ack.is_none());
    l.filler(STAND_IN.as_str());
    let old = l.told().epoch;
    switch(&mut l.v, "on");
    switch(&mut l.v, "draining");
    let new = l.told();
    assert!(new.epoch != old && new.ack.is_none() && !drained(&new));
    let m = l.m;
    l.scope.tell(m, |facts| facts.ended.push(id("no end")));
    l.pass(SERVE);
    assert_eq!(l.open_work(), [0, 0, 1, 0]);
    l.scope.tell(m, |facts| facts.ended.clear());
    l.pass(SERVE);
    assert!(l.drained());

    let at = core_vault::log::log_place();
    let machines: Vec<MachineSeen> = l.v.owner(machine::READ, &(), at);
    let machine = machines
        .iter()
        .find(|one| one.machine.0 == m)
        .unwrap()
        .machine;
    let removed =
        l.v.owner_answer(machine::REMOVE, &MachineArgs { machine }, at);
    l.v.done_or_confirmed(removed, &machine::REMOVE);
    let left: Vec<MachineSeen> = l.v.owner(machine::READ, &(), at);
    assert!(left.iter().all(|one| one.machine.0 != m));
    l.close();
}

/// A rented machine is billed until its provider says the box is gone. Its term is the newest confirmed one, read
/// on while the box is being let go, or while that waits for the Owner; a box only a sweep shows is billed too.
#[test]
fn letting_go_preserves_confirmed_term_observer() {
    for asks in [None, Some("down")] {
        let mut l = Lane::open(true, asks);
        l.v.put_setting(keys::RENT_DOWN_AGAIN_AFTER_MS, Value::Int(400_000));
        let workload = l.pin("on a box", 1);
        let order = l.rent(workload);
        assert_eq!(l.open_work()[3], 1, "asked for, not up yet");
        l.boxes(RentState::Gone { billed_ms: None }, None);
        l.pass(PLACE);
        assert_eq!(l.open_work()[3], 1, "not seen before its create is told");
        l.scope
            .known()
            .boxes
            .values_mut()
            .for_each(|one| one.state = RentState::Asked);
        l.up(None);
        passes(&mut l.v, 1);
        assert_eq!((l.open_work()[3], l.expiry()), (1, None));
        let (long, short) = (Moment(l.v.now() + 500_000), Moment(l.v.now() + 200_000));
        let waits = RentState::Refused {
            word: words::NO_SCOPE,
        };
        l.scope
            .known()
            .boxes
            .values_mut()
            .for_each(|one| one.down_answers.push_back(waits.clone()));
        cancel(&mut l.v, order);
        passes(&mut l.v, 1);
        for (term, told) in [
            ((true, 2, long), (2, long)),
            ((false, 4, short), (2, long)),
            ((true, 3, short), (3, short)),
            ((true, 2, long), (3, short)),
            ((true, 3, long), (3, short)),
        ] {
            l.up(Some(term));
            passes(&mut l.v, 1);
            assert_eq!((l.expiry(), l.open_work()[3]), (Some(told), 1));
        }
        let downs = |l: &Lane| -> usize {
            let known = l.scope.known();
            known.boxes.values().map(|one| one.downs.len()).sum()
        };
        assert_eq!(downs(&l), usize::from(asks.is_none()));
        if asks.is_some() {
            let (_, no) = l.v.confirm_every_open_ask();
            assert!(no.is_empty() && downs(&l) == 1, "{no:?}");
        }
        l.boxes(
            RentState::Gone {
                billed_ms: Some(10_000),
            },
            None,
        );
        passes(&mut l.v, 2);
        assert_eq!((l.open_work()[3], l.expiry()), (0, None));
        let key_label = key_label(id("untracked"));
        let (resource, status) = ("unknown".into(), "up".into());
        let orphan = ReportedBox {
            resource,
            key_label,
            status,
        };
        for (whole, boxes, billed) in [
            (true, vec![orphan], 1),
            (false, vec![], 1),
            (true, vec![], 0),
        ] {
            let account = id("account");
            l.scope.known().sweep = Some(RentReport {
                account,
                whole,
                boxes,
            });
            passes(&mut l.v, 1);
            assert_eq!(l.open_work()[3], billed);
        }
        l.close();
    }
}
