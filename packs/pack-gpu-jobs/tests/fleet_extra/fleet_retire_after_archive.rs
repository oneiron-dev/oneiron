//! Retirement through a paired vault. Synthetic probes and digests stand in for real files.
use crate::laboratory::{self as lab, capacity, order, pin, reading, switch};
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::BlobHash;
use pack_gpu_jobs::fleet::retire::*;
use pack_gpu_jobs::fleet::snapshot::{Mount, Probe};
use pack_gpu_jobs::fleet::{self, HEAD, WRONG_MACHINE, disk};
use pack_gpu_jobs::forms::{CancelArgs, OrderOutcome, OrderRef, OrderSeen, OrderState, ScopeState};
use pack_gpu_jobs::{jobs, verbs, words};
use proofs_host::{decode, done, refused};

const DAY: u64 = 86_400_000;

fn id(name: &str) -> Id {
    Id::of(Purpose::new("gpu.test_retire"), &[name.as_bytes()])
}

fn lane(name: &str) -> Place {
    Place::whole_world(id(name))
}

struct Rig {
    pair: lab::Rig,
    probes: Vec<Probe>,
}

fn probe(name: &str, role: Name, volume: &str, lane: Place) -> Probe {
    Probe {
        mount: Mount {
            id: id(name),
            role,
            volume: id(volume),
            lane,
            floor: 0,
            booked: 0,
            quota: None,
        },
        elapsed_ms: 1,
        result: Some(reading(200_000, 150_000)),
    }
}

impl Rig {
    fn open() -> Rig {
        let powers = [fleet::REPORT, REPORT, WORK, jobs::LOOP_SERVE];
        let mut pair = lab::Rig::manual(&powers);
        switch(&mut pair.home, "on");
        pair.home
            .put_setting(fleet::DEFAULT_RESERVE_MIB, Value::Int(51_200));
        pair.sync();
        for machine in [pair.home_id, pair.node_id] {
            pair.scope
                .tell(machine, |facts| facts.bounds.push(disk::BOUND));
        }
        let probes = vec![
            probe("data", Name::new("data"), "disk", lane("a")),
            probe("other", Name::new("data"), "disk", lane("b")),
            probe("kept", ROLE_ARCHIVE, "vault", lane("a")),
        ];
        Rig { pair, probes }
    }

    fn may(&mut self, all: &[(&str, &[&str])]) {
        let list = |what: &[&str]| what.iter().map(|w| Value::Text((*w).into())).collect();
        let entry = |(name, what): &(&str, &[&str])| (id(name).to_hex(), Value::List(list(what)));
        let map = Value::Map(all.iter().map(entry).collect());
        self.pair.home.put_setting(MAY, map);
        self.pair.sync();
    }

    fn beat(&mut self) {
        let mut sample = self.pair.sample(&[]);
        sample.load.ram = capacity(64_000, 64_000);
        sample.load.unheld_mib = Some(0);
        sample.load.load_milli = Some(0);
        sample.load.pressure = Some(0);
        sample.probes = self.probes.clone();
        let sent = self
            .pair
            .node
            .as_this_machine(fleet::REPORT, &sample, lane("a"));
        done(sent, &fleet::REPORT);
        self.pair.sync();
    }

    fn opens(&mut self) {
        self.beat();
        self.pair.home.tick_after(31_000);
        self.pair.sync();
        self.serve();
    }

    fn regular(&mut self) {
        let mut passed = false;
        for _ in 0..2 {
            self.beat();
            let tick = self.pair.home.tick_after(31_000);
            passed |= tick.receipts.iter().any(|r| r.verb == PASS);
        }
        assert!(passed, "the regular pass runs within a minute");
        self.beat();
    }

    fn retire(&mut self) -> Id {
        self.pair.home.owner(RETIRE, &Ask::default(), lane("a"))
    }

    fn read(&mut self, request: Option<Id>, lane: Place) -> Vec<Standing> {
        let page = Page {
            request,
            offset: 0,
            limit: 100,
        };
        self.pair.home.owner(READ, &page, lane)
    }

    fn standing(&mut self, request: Id) -> Standing {
        let mut seen = self.read(Some(request), lane("a"));
        seen.pop().expect("the request stands")
    }

    fn at(&mut self, request: Id, machine: Id) -> Step {
        let boxes = self.standing(request).boxes;
        let (_, progress) = boxes.into_iter().find(|(id, _)| *id == machine).unwrap();
        progress.expect("a pass looked at the box").step
    }

    fn step(&mut self, request: Id) -> Step {
        self.at(request, self.pair.node_id)
    }

    fn work(&mut self) -> Vec<Work> {
        let asked = self.pair.node.as_this_machine(WORK, &(), lane("a"));
        decode(&done(asked, &WORK).0)
    }

    fn says(&mut self, request: Id, said: Said) {
        let word = self.word(request, said);
        let told = self.pair.node.as_this_machine(REPORT, &word, lane("a"));
        done(told, &REPORT);
        self.pair.sync();
    }

    fn word(&self, request: Id, said: Said) -> Word {
        Word {
            request,
            machine: self.pair.node_id,
            said,
            warm: None,
        }
    }

    fn proves(&mut self, request: Id, change: impl FnOnce(&mut Proof)) {
        let mut proof = proof_of(&self.ordered(), files(3));
        change(&mut proof);
        self.says(request, Said::Archived(proof));
        self.regular();
    }

    fn ordered(&mut self) -> Order {
        match self.work().pop() {
            Some(Work::Archive(order)) => order,
            other => panic!("the box is asked to copy: {other:?}"),
        }
    }

    fn permitted(&mut self) -> Permit {
        match self.work().pop() {
            Some(Work::Remove(permit)) => permit,
            other => panic!("the box may remove: {other:?}"),
        }
    }

    fn serve(&mut self) {
        let served = self
            .pair
            .node
            .as_this_machine(jobs::LOOP_SERVE, &(), lane("a"));
        done(served, &jobs::LOOP_SERVE);
        self.pair.sync();
    }

    fn place(&mut self) {
        let placed = self
            .pair
            .home
            .owner_answer(jobs::LOOP_PLACE, &(), lane("a"));
        done(placed, &jobs::LOOP_PLACE);
        self.pair.sync();
    }

    fn order(&mut self, name: &str, require: Vec<Name>) -> Id {
        let mut work = pin(name);
        work.require = require;
        let node = self.pair.node_id;
        order(&mut self.pair.home, &work, lane("a"), |o| {
            o.limits.machines.push(node)
        })
    }

    fn running(&self) -> Vec<Id> {
        self.pair
            .scope
            .known()
            .runs
            .iter()
            .filter_map(|((_, key), state)| {
                matches!(state, ScopeState::Running { .. }).then_some(*key)
            })
            .collect()
    }

    fn state(&mut self, order: Id) -> OrderState {
        let order = OrderRef { order };
        let seen: OrderSeen = self.pair.home.owner(verbs::ORDER_READ, &order, lane("a"));
        seen.state.state
    }

    fn expect_waiter_blocked(&mut self, order: Id) {
        self.opens();
        for _ in 0..3 {
            self.place();
            self.serve();
        }
        let state = self.state(order);
        let OrderState::Open { blocked, .. } = &state else {
            panic!("the order waits: {state:?}");
        };
        let node = Some(self.pair.node_id);
        assert!(
            blocked
                .iter()
                .any(|b| b.word == words::LANE_CLOSED && b.machine == node),
            "{state:?}"
        );
        assert!(self.running().is_empty());
    }

    fn expect_waiter_started(&mut self) {
        self.opens();
        self.place();
        self.serve();
        assert_eq!(self.running().len(), 1);
    }

    fn cancel(&mut self, order: Id) {
        let args = CancelArgs {
            order,
            why: words::STOPPED,
            key: None,
        };
        let _: OrderOutcome = self.pair.home.owner(verbs::ORDER_CANCEL, &args, lane("a"));
        self.pair.sync();
        self.serve();
        self.serve();
    }
}

fn files(n: u8) -> FileSet {
    let file = |n: u8| ((id("data"), vec![b'f', n]), (1, BlobHash::of(&[n])));
    FileSet::of(&(0..n).map(file).collect())
}

#[test]
fn a_set_tells_every_name_mount_length_and_content_apart() {
    let one = |mount, name, len, content| {
        let file = (
            (id(mount), vec![b'f', name]),
            (len, BlobHash::of(&[content])),
        );
        FileSet::of(&[file].into())
    };
    let base = files(1);
    assert_eq!(base, one("data", 0, 1, 0));
    for other in [
        one("other", 0, 1, 0),
        one("data", 1, 1, 0),
        one("data", 0, 2, 0),
        one("data", 0, 1, 1),
        files(0),
    ] {
        assert_ne!(base, other);
    }
}

fn proof_of(order: &Order, set: FileSet) -> Proof {
    let at = order.sources.iter().chain([&order.archive]);
    Proof {
        order: order.id(),
        generation: order.generation,
        volumes: at.map(|at| (at.mount, at.volume)).collect(),
        source: set,
        archive: set,
        newest: None,
    }
}

fn receipt_of(permit: &Permit, at: u64) -> Receipt {
    Receipt {
        permit: permit.id(),
        removed: *permit.files(),
        at: Moment(at),
    }
}

fn waits(step: &Step) -> Name {
    match step {
        Step::Pending { why, .. } => why.clone(),
        other => panic!("the box waits: {other:?}"),
    }
}

const ALL_MAY: &[(&str, &[&str])] = &[("data", &["read", "destroy"]), ("kept", &["archive"])];

#[test]
fn requested_retirement_verified() {
    let mut rig = Rig::open();
    let node = rig.pair.node_id;
    let down = rig.pair.home.this_machine().id;
    let served = rig.pair.home.owner_answer(jobs::LOOP_SERVE, &(), lane("a"));
    done(served, &jobs::LOOP_SERVE);
    rig.beat();
    rig.pair.home.tick_after(120_000);

    let nobody = Ask::default();
    let nobody = rig.pair.home.owner_answer(RETIRE, &nobody, lane("nowhere"));
    assert_eq!(refused(nobody).word, why::NO_BOX);
    let boxes = vec![id("strange")];
    let strange = rig
        .pair
        .home
        .owner_answer(RETIRE, &Ask { boxes }, lane("a"));
    assert_eq!(refused(strange).word, words::NO_SUCH_MACHINE);
    let boxes = vec![down, node];
    let request: Id = rig.pair.home.owner(RETIRE, &Ask { boxes }, lane("a"));
    let made = rig.standing(request);
    assert_eq!(made.request.lane, lane("a"));
    let kept = made.request.until.0 - made.request.asked_at.0;
    assert_eq!(kept, 14 * DAY, "a request is kept for fourteen days");
    for target in &made.request.boxes {
        let own = [id("data")];
        let mapped = if target.machine == node {
            &own[..]
        } else {
            &[]
        };
        assert_eq!(target.mounts, mapped, "only the lane's own mount");
    }
    assert_eq!(made.request.boxes.len(), 2);
    let tick = rig.pair.home.tick_after(10);
    assert!(tick.receipts.iter().any(|r| r.verb == TARGETED));
    assert!(tick.receipts.iter().all(|r| r.verb != PASS));
    assert_eq!(waits(&rig.at(request, down)), why::BOX_DOWN);
    assert_eq!(waits(&rig.step(request)), why::BOX_DOWN);
    rig.regular();
    assert_eq!(waits(&rig.step(request)), why::MAY_NOT_READ);
    assert_eq!(waits(&rig.at(request, down)), why::BOX_DOWN);

    rig.may(&[("data", &["read"]), ("kept", &["read", "destroy"])]);
    rig.regular();
    assert_eq!(waits(&rig.step(request)), why::MAY_NOT_ARCHIVE);
    rig.may(&[("data", &["read"]), ("kept", &["archive"])]);

    let mut blocked = |change: fn(&mut Vec<Probe>), why| {
        let normal = rig.probes.clone();
        change(&mut rig.probes);
        rig.regular();
        rig.probes = normal;
        assert_eq!(waits(&rig.step(request)), why);
    };
    blocked(|p| drop(p.remove(0)), why::MOUNT_MISSING);
    blocked(|p| p[0].elapsed_ms = 9_000, why::MOUNT_UNKNOWN);
    blocked(|p| p[2].elapsed_ms = 9_000, why::MOUNT_UNKNOWN);
    blocked(
        |p| p[2].result = Some(reading(200_000, 9)),
        why::ARCHIVE_LOW,
    );
    blocked(|p| p[2].mount.lane = lane("b"), why::NO_ARCHIVE);
    rig.regular();
    let order = rig.ordered();
    assert_eq!((order.request, order.machine), (request, node));
    assert_eq!(order.archive.mount, id("kept"));
    assert_eq!(order.sources.len(), 1);

    let truth = Said::Archived(proof_of(&order, files(3)));
    let word = rig.word(request, truth);
    let not_the_box = refused(rig.pair.home.owner_answer(REPORT, &word, lane("a")));
    assert_eq!(not_the_box.word, WRONG_MACHINE);
    let old = rig.word(
        request,
        Said::Held {
            step: id("another step"),
            why: why::CHANGED,
        },
    );
    let old = refused(rig.pair.node.as_this_machine(REPORT, &old, lane("a")));
    assert_eq!(old.word, why::OLD_WORD);

    let mut rejected = |change: fn(&mut Proof), why| {
        rig.proves(request, change);
        assert_eq!(waits(&rig.step(request)), why);
        assert!(rig.work().is_empty());
        // Failed attempts back off exponentially.
        rig.pair.home.tick_after(240_000);
        rig.regular();
    };
    rejected(|p| p.archive = files(2), why::PARTIAL);
    rejected(|p| p.volumes[1].1 = id("another disk"), why::CHANGED);
    rejected(|p| p.generation.boot += 1, why::CHANGED);
    let before = rig.ordered();
    rig.pair.boot += 1;
    rig.beat();
    assert_eq!(rig.work(), vec![], "the box is not the one that was asked");
    rig.regular();
    let order = rig.ordered();
    assert_eq!(order.generation.boot, before.generation.boot + 1);

    rig.proves(request, |_| {});
    assert_eq!(waits(&rig.step(request)), why::MAY_NOT_DESTROY);
    assert_eq!(rig.work(), vec![]);
    rig.may(ALL_MAY);
    rig.regular();
    let permit = rig.permitted();
    assert_eq!((permit.order(), permit.files()), (&order, &files(3)));

    let mut wrong = receipt_of(&permit, rig.pair.node.now());
    wrong.removed = files(2);
    rig.says(request, Said::Removed(wrong));
    rig.regular();
    assert_eq!(rig.step(request), Step::Remove(permit.clone()));
    let receipt = receipt_of(&permit, rig.pair.node.now());
    rig.says(request, Said::Removed(receipt.clone()));
    rig.regular();
    let Step::Retired(retired) = rig.step(request) else {
        panic!("the box is retired: {:?}", rig.step(request));
    };
    assert_eq!((retired.permit(), retired.receipt()), (&permit, &receipt));
    assert_eq!(rig.work(), vec![]);

    assert_eq!(waits(&rig.at(request, down)), why::BOX_DOWN);
    rig.pair.home.tick_after(14 * DAY);
    rig.pair.home.tick_after(61_000);
    assert_eq!(rig.at(request, down), Step::Lapsed(why::BOX_DOWN));
    let whole = rig.standing(request);
    assert_eq!(whole.request, made.request, "word for word");
    rig.pair.home.reopen();
    assert_eq!(rig.standing(request), whole, "after a restart");
    let elsewhere = rig.read(Some(request), lane("b"));
    assert_eq!(elsewhere, vec![], "a lane is read where it lies");
    let heads = rig.pair.home.stored_rows();
    let heads = heads.iter().filter(|(key, _)| key.table == HEAD).count();
    assert_eq!(heads, 1);
}

#[test]
fn leased_work_stays() {
    let mut rig = Rig::open();
    rig.may(ALL_MAY);
    rig.opens();
    let order = rig.order("held", vec![]);
    rig.place();
    let request = rig.retire();
    rig.pair.home.tick_after(10);
    assert_eq!(waits(&rig.step(request)), why::LEASED);
    rig.serve();
    assert_eq!(rig.running().len(), 1, "{:?}", rig.state(order));
    let unasked: &[&str] = &["read", "destroy", "regular"];
    rig.may(&[("data", unasked), ("kept", &["archive"])]);
    rig.regular();
    assert_eq!(waits(&rig.step(request)), why::LEASED);
    assert_eq!(rig.work(), vec![]);
    let taken = rig.read(None, lane("a"));
    let taken: Vec<_> = taken.iter().map(|standing| standing.id).collect();
    assert_eq!(taken, [request], "the regular pass takes no leased lane");

    rig.may(ALL_MAY);
    rig.cancel(order);
    assert_eq!(rig.running(), vec![]);
    rig.regular();
    let first = rig.ordered();
    rig.probes[0].mount.booked = 5;
    rig.beat();
    assert_eq!(rig.work(), vec![]);
    rig.regular();
    assert_eq!(waits(&rig.step(request)), why::LEASED);
    rig.probes[0].mount.booked = 0;
    rig.regular();
    assert_eq!(rig.ordered(), first, "the same facts give the same order");
    rig.proves(request, |_| {});
    let permit = rig.permitted();

    let late = rig.order("late", vec![]);
    rig.expect_waiter_blocked(late);

    // This unit has no corresponding lease in the vault.
    let stray = ScopeState::Running { cutoff_at: None };
    let outsider = (rig.pair.node_id, id("stray"));
    rig.pair.scope.known().runs.insert(outsider, stray);
    rig.serve();
    assert_eq!(rig.work(), vec![Work::Stop(permit.clone())]);
    let step = permit.id();
    let why = why::WITHDRAWN;
    rig.says(request, Said::Held { step, why });
    rig.pair.scope.known().runs.remove(&outsider);
    rig.serve();
    rig.regular();
    assert_eq!(waits(&rig.step(request)), why::WITHDRAWN);

    rig.expect_waiter_started();
    for _ in 0..4 {
        rig.regular();
    }
    assert_eq!(waits(&rig.step(request)), why::LEASED);
    assert_eq!(rig.work(), vec![]);
}

#[test]
fn a_lane_waits_for_what_ended_work_left_on_its_disk() {
    let mut rig = Rig::open();
    rig.probes
        .push(probe("scratch", disk::SCRATCH, "disk", lane("a")));
    let originals: &[&str] = &["read", "destroy"];
    rig.may(&[
        ("data", originals),
        ("scratch", originals),
        ("kept", &["archive"]),
    ]);
    rig.opens();
    let on_the_lane = Name::parse(&format!("{}.data", disk::BOUND)).unwrap();
    let order = rig.order("writes", vec![on_the_lane]);
    rig.place();
    rig.serve();
    let running = rig.running();
    let [key] = running[..] else {
        panic!("it runs: {:?}", rig.state(order));
    };
    let request = rig.retire();
    rig.cancel(order);
    assert_eq!(rig.running(), vec![]);
    let probe_folders = |rig: &mut Rig, folders| {
        rig.probes[0].result.as_mut().unwrap().folders = folders;
        for _ in 0..2 {
            rig.regular();
            rig.serve();
            rig.place();
        }
    };
    probe_folders(&mut rig, vec![(key, 5)]);
    assert_eq!(waits(&rig.step(request)), why::LEASED);
    assert!(rig.work().is_empty());
    probe_folders(&mut rig, vec![]);
    let sources: Vec<Id> = rig.ordered().sources.iter().map(|s| s.mount).collect();
    assert_eq!(sources, [id("data"), id("scratch")]);
}

#[test]
fn a_regular_pass_takes_idle_lanes_and_cold_logs_where_it_may() {
    let mut rig = Rig::open();
    rig.pair.home.tick_after(30 * DAY);
    let shelf = probe("kept-b", ROLE_ARCHIVE, "vault", lane("b"));
    let logs = probe("logs", ROLE_LOGS, "disk", lane("b"));
    rig.probes.extend([shelf, logs]);
    let permissions = |rig: &mut Rig, rights: &[&str]| {
        rig.may(&[
            ("data", rights),
            ("logs", rights),
            ("kept", &["archive"]),
            ("kept-b", &["archive"]),
        ]);
    };
    let seen = |rig: &mut Rig| {
        let mut all = rig.read(None, lane("a"));
        all.extend(rig.read(None, lane("b")));
        all
    };
    let untouched = |rig: &mut Rig, rights| {
        permissions(rig, &["read", rights]);
        rig.serve();
        rig.regular();
        assert_eq!(seen(rig), vec![]);
    };
    untouched(&mut rig, "destroy");
    switch(&mut rig.pair.home, "paused");
    untouched(&mut rig, "regular");
    permissions(&mut rig, &["read", "regular", "disabled"]);
    rig.regular();
    let made = seen(&mut rig);
    let [data, logs] = &made[..] else {
        panic!("one request for each mount: {made:?}");
    };
    for (standing, mount) in [(data, "data"), (logs, "logs")] {
        assert_eq!(standing.request.boxes.len(), 1);
        assert_eq!(standing.request.boxes[0].mounts, [id(mount)]);
    }
    let cold = |standing: &Standing| Moment(standing.request.asked_at.0 - 7 * DAY);
    assert_eq!(
        data.request.files,
        Files::AllUnchangedSince(cold(data)),
        "a lane goes whole, when nothing of it changed for seven days"
    );
    assert_eq!(logs.request.files, Files::UnchangedSince(cold(logs)));
    rig.regular();
    assert_eq!(seen(&mut rig).len(), 2, "one request at a time");

    let request = data.id;
    let order = rig
        .work()
        .into_iter()
        .find_map(|work| match work {
            Work::Archive(order) if order.request == request => Some(order),
            _ => None,
        })
        .expect("the lane is to be copied");
    let now = Moment(rig.pair.node.now());
    for standing in [data, logs] {
        let order = Order {
            files: standing.request.files,
            ..order.clone()
        };
        let mut proof = proof_of(&order, files(3));
        proof.newest = Some(Moment(cold(standing).0 + 1));
        assert_eq!(order.clone().proved(&proof, now), Err(why::WARM));
        proof.newest = Some(cold(standing));
        assert!(order.proved(&proof, now).is_ok());
    }

    let warm = Moment(now.0 - DAY);
    let (step, why) = (order.id(), why::WARM);
    let mut word = rig.word(request, Said::Held { step, why });
    word.warm = Some(warm);
    let told = rig.pair.node.as_this_machine(REPORT, &word, lane("a"));
    done(told, &REPORT);
    rig.pair.sync();
    rig.regular();
    assert_eq!(rig.step(request), Step::Lapsed(why::WARM));
    rig.pair.home.tick_after(5 * DAY);
    rig.regular();
    assert_eq!(rig.read(None, lane("a")).len(), 1);
    rig.pair.home.tick_after(DAY);
    rig.regular();
    assert_eq!(rig.read(None, lane("a")).len(), 2);
}

#[test]
fn a_request_made_at_another_machine_is_taken_at_home() {
    let mut rig = Rig::open();
    let node = rig.pair.node.this_machine();
    rig.pair.home.give(node, None, &[RETIRE], Reach::Vault);
    rig.may(ALL_MAY);
    rig.beat();
    rig.pair.home.tick_after(31_000);
    rig.pair.sync();
    let made = rig
        .pair
        .node
        .as_this_machine(RETIRE, &Ask::default(), lane("a"));
    let request: Id = decode(&done(made, &RETIRE).0);
    rig.pair.home.tick_after(61_000);
    let (_, refused) = rig.pair.node.ticks_and_refusals(1);
    let stored = rig.pair.node.stored_rows();
    assert!(stored.iter().all(|(key, _)| key.table != PROGRESS));
    rig.pair.node.reopen();
    let [dropped] = &refused[..] else {
        panic!("one pass is dropped: {refused:?}");
    };
    assert_eq!(dropped.word, Name::new("schedule.past_its_window"));
    assert!(dropped.why.contains(TARGETED.as_str()), "{dropped:?}");
    rig.regular();
    assert_eq!(rig.ordered().request, request);
    assert_eq!(rig.standing(request).request.by, node);
}

#[test]
fn a_lane_stays_closed_until_the_box_says_how_its_permit_ended() {
    let mut rig = Rig::open();
    rig.may(ALL_MAY);
    rig.beat();
    let request = rig.retire();
    rig.regular();
    rig.proves(request, |_| {});
    let permit = rig.permitted();
    // A silent box may already have moved files aside when its request expires.
    rig.pair.home.tick_after(14 * DAY);
    rig.regular();
    assert_eq!(rig.step(request), Step::Remove(permit.clone()));
    assert_eq!(rig.work(), [Work::Stop(permit.clone())]);
    rig.opens();
    let late = rig.order("late", vec![]);
    rig.expect_waiter_blocked(late);
    let too_late = receipt_of(&permit, rig.pair.node.now());
    rig.says(request, Said::Removed(too_late));
    rig.regular();
    assert_eq!(rig.step(request), Step::Remove(permit.clone()));

    let (step, why) = (permit.id(), why::WITHDRAWN);
    rig.says(request, Said::Held { step, why });
    rig.regular();
    assert_eq!(rig.step(request), Step::Lapsed(why::WITHDRAWN));
    rig.expect_waiter_started();
}
