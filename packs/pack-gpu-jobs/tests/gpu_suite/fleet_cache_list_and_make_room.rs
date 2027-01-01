//! The list of a machine's warm trees and the request to make room, through the real Gate: the home machine and one
//! paired machine that holds the trees.

use crate::laboratory::{Scope, order, pin, serving};
use core_gate::core_body::part_b::grant;
use core_grant::{Reach, fold::TakeBack};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, pack_holder};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place};
use core_vault::log::log_place as vault_place;
use pack_gpu_jobs::fleet::cache::{self, *};
use pack_gpu_jobs::fleet::snapshot::Stamp;
use pack_gpu_jobs::fleet::{OLD_SAMPLE, WRONG_MACHINE};
use pack_gpu_jobs::forms::{CancelArgs, OrderRef, OrderSeen, OrderState, WarmInput};
use pack_gpu_jobs::{PACK, body, declaration, jobs, verbs, words};
use proofs_host::calling_pack::{self, Called};
use proofs_host::{Build, Vault, decode, done, refused};
use proptest::prelude::*;
use std::collections::BTreeSet;

const MIB: u64 = 1 << 20;
const HOUR: u64 = 3_600_000;
const DAY: u64 = 24 * HOUR;
const LOOPS: u64 = 31_000;

fn id(name: &str) -> Id {
    Id::of(Purpose::new("gpu.test_cache"), &[name.as_bytes()])
}

fn lane(name: &str) -> Place {
    Place::whole_world(id(name))
}

fn tree(name: &str, mib: u64, last_use: u64) -> Tree {
    Tree {
        key: cache::key(name),
        generation: 1,
        stage: Stage::Ready,
        charge: Some(mib * MIB),
        made_at: Moment(0),
        last_use: Moment(last_use),
        uses: 3,
        live: 0,
        bookings: 0,
        kept: false,
    }
}

fn root(name: &str, volume: &str, lane: Place, trees: Vec<Tree>) -> Root {
    Root {
        id: id(name),
        volume: id(volume),
        lane,
        trees: Some(trees),
    }
}

struct Rig {
    home: Vault,
    node: Vault,
    machine: Id,
    stamp: Stamp,
}

impl Rig {
    fn open(cap_mib: i64) -> Rig {
        let stand_in = Scope::default();
        stand_in.known().home = Some(id("the home machine"));
        let (scope, scope_body) = stand_in.pack_with_launch_host(false, None, false);
        let (caller, relay) = calling_pack::calling(INVENTORY);
        let build = Build::default()
            .with_pack(declaration(), body())
            .with_pack(scope.clone(), scope_body)
            .with_pack(caller.clone(), relay);
        let mut home = Vault::open(build);
        home.machine.at(10 * DAY);
        for pack in [declaration(), scope, caller] {
            home.install(&pack);
        }
        home.never_ask_for_reversible_work();
        serving(&mut home);
        home.put_setting(CAP_MIB, Value::Int(cap_mib));
        let mut node = home.pair_a_second_machine();
        let holder = node.this_machine();
        home.give(holder, None, &[REPORT, jobs::LOOP_SERVE], Reach::Vault);
        home.give(holder, None, &[INVENTORY], Reach::Vault);
        home.give_a_full_copy(&mut node);
        Rig {
            stamp: Stamp {
                machine: holder.id,
                membership: 1,
                boot: 1,
                seq: 0,
                at: Moment(0),
            },
            home,
            node,
            machine: holder.id,
        }
    }

    fn sync(&mut self) {
        self.home.exchange_after_an_erase_with(&mut self.node);
    }

    fn next_sample(&mut self, roots: Vec<Root>) -> Sample {
        self.stamp.seq += 1;
        self.stamp.at = Moment(self.node.now());
        Sample {
            stamp: self.stamp.clone(),
            roots,
            served: None,
        }
    }

    fn report(&mut self, roots: Vec<Root>) {
        let sample = self.next_sample(roots);
        let told = self.node.as_this_machine(REPORT, &sample, vault_place());
        done(told, &REPORT);
        self.sync();
    }

    fn list(&mut self) -> Option<Inventory> {
        let whole = (self.machine, 0u32, u32::MAX);
        self.home.owner(INVENTORY, &whole, vault_place())
    }

    fn own_list(&mut self) -> Inventory {
        let whole = (self.machine, 0u32, u32::MAX);
        let list = self.node.as_this_machine(INVENTORY, &whole, vault_place());
        decode::<Option<Inventory>>(&done(list, &INVENTORY).0).expect("its own report")
    }

    fn ask(&mut self, ask: Ask) -> Option<Pruned> {
        let machine = self.machine;
        self.home
            .owner(PRUNE, &Prune { machine, ask }, vault_place())
    }

    fn ask_refused(&mut self, ask: Ask) -> Name {
        let machine = self.machine;
        let ask = Prune { machine, ask };
        refused(self.home.owner_answer(PRUNE, &ask, vault_place())).word
    }

    fn order(&mut self, place: Place, name: &str, is_cache: bool) -> Id {
        order(&mut self.home, &pin("work"), place, |args| {
            args.wishes.warm.push(WarmInput {
                name: name.into(),
                is_cache,
            });
        })
    }

    fn cancel(&mut self, order: Id, place: Place) {
        let args = CancelArgs {
            order,
            why: words::STOPPED,
            key: None,
        };
        let cancelled = self.home.owner_answer(verbs::ORDER_CANCEL, &args, place);
        done(cancelled, &verbs::ORDER_CANCEL);
    }

    /// `n` passes of the home machine's two loops. The Schedule runs them, over every lane.
    fn passes(&mut self, n: usize) {
        for _ in 0..n {
            self.home.tick_after(LOOPS);
        }
        self.sync();
    }

    fn serve(&mut self, place: Place) {
        let serve = jobs::LOOP_SERVE;
        done(self.node.as_this_machine(serve.clone(), &(), place), &serve);
        self.sync();
    }

    fn read(&mut self, order: Id, place: Place) -> OrderSeen {
        self.home
            .owner(verbs::ORDER_READ, &OrderRef { order }, place)
    }

    fn waits_for(&mut self, order: Id, place: Place) -> Vec<Name> {
        match self.read(order, place).state.state {
            OrderState::Open { blocked, .. } => blocked.into_iter().map(|b| b.word).collect(),
            other => panic!("the order waits: {other:?}"),
        }
    }
}

fn take_back_reads(home: &mut Vault, machine: Holder, reach: Reach) {
    let shown: grant::Shown = home.owner(grant::SHOW, &(), vault_place());
    let mut grants = shown.grants.into_iter().map(|(grant, _)| grant);
    let grant = grants
        .find(|g| (g.holder, g.reach) == (machine, reach) && g.powers.contains(&INVENTORY))
        .expect("it was given");
    let taken = TakeBack { grant: grant.id };
    let taken = home.owner_answer(grant::TAKE_BACK, &taken, vault_place());
    home.done_or_confirmed(taken, &grant::TAKE_BACK);
}

fn fate_of(trees: &[Listed], name: &str) -> Fate {
    let key = cache::key(name);
    let listed: Vec<_> = trees.iter().filter(|t| t.tree.key == key).collect();
    assert_eq!(listed.len(), 1, "{name} is listed once");
    listed[0].fate
}

fn volume<'a>(volumes: &'a [Volume], name: &str) -> &'a Volume {
    let id = id(name);
    volumes.iter().find(|volume| volume.id == id).unwrap()
}

#[test]
fn cache_plan_and_prune() {
    let (a, b) = (lane("a"), lane("b"));
    let mut rig = Rig::open(100);

    // Missing, unreadable and empty are three answers.
    assert_eq!(rig.list(), None);
    let unread = Root {
        trees: None,
        ..root("a1", "one", a, Vec::new())
    };
    rig.report(vec![unread]);
    let list = rig.list().unwrap();
    assert!(!list.stale && !volume(&list.volumes, "one").whole);
    rig.report(vec![root("a1", "one", a, Vec::new())]);
    let list = rig.list().unwrap();
    let empty = volume(&list.volumes, "one");
    assert!(empty.whole && empty.charge == 0 && list.count == 0);

    let ago = |ms: u64| 10 * DAY - ms;
    let roots = vec![
        root(
            "a1",
            "one",
            a,
            vec![
                tree("mid", 40, ago(DAY)),
                tree("old", 40, ago(2 * DAY)),
                tree("idle", 10, ago(4 * DAY)),
            ],
        ),
        root(
            "b1",
            "one",
            b,
            vec![tree("old too", 30, ago(2 * DAY)), tree("fresh", 50, ago(0))],
        ),
        root(
            "a2",
            "two",
            a,
            vec![tree("big", 120, ago(0)), tree("small", 5, ago(DAY))],
        ),
    ];
    rig.report(roots.clone());
    let list = rig.list().unwrap();
    let dry = rig.ask(Ask::DryRun).unwrap();
    assert_eq!((dry.scoped, dry.stale), (false, false));
    let now = Moment(rig.home.now());
    let pure = cache::plan(&roots, Some(&BTreeSet::new()), &list.policy, now);
    assert_eq!(dry.plan, pure);
    assert_eq!((&list.volumes, &list.trees), (&pure.volumes, &pure.trees));
    let picks_on = |plan: &Plan, volume: &str| -> Vec<(Id, Why)> {
        let on: BTreeSet<Id> = roots
            .iter()
            .filter(|root| root.volume == id(volume))
            .map(|root| root.id)
            .collect();
        let picks = plan.picks.iter().filter(|pick| on.contains(&pick.root));
        picks.map(|pick| (pick.key, pick.why)).collect()
    };
    // The idle one first, then the least recently used: two of the same moment go by key.
    let mut tied = [cache::key("old"), cache::key("old too")];
    tied.sort();
    let first = [
        (cache::key("idle"), Why::Idle),
        (tied[0], Why::Pressure),
        (tied[1], Why::Pressure),
    ];
    assert_eq!(picks_on(&dry.plan, "one"), first);
    assert_eq!(fate_of(&list.trees, "mid"), Fate::Stays(Keep::Room));
    let one = volume(&list.volumes, "one");
    assert_eq!((one.charge, one.goes), (170 * MIB, 80 * MIB));
    assert_eq!((one.cap, one.shortfall), (100 * MIB, 0));
    // What is protected keeps the second volume over the cap, and the list says by how much.
    let small = [(cache::key("small"), Why::Pressure)];
    assert_eq!(picks_on(&dry.plan, "two"), small);
    let two = volume(&list.volumes, "two");
    assert_eq!((two.goes, two.shortfall), (5 * MIB, 20 * MIB));

    // A dry run leaves nothing behind. The Schedule then asks for the very same picks.
    assert_eq!(rig.list().unwrap().request, None);
    rig.home.tick_after(HOUR);
    let request = rig.list().unwrap().request.expect("the Schedule asked");
    assert_eq!(request.picks, dry.plan.picks);
    assert_eq!(request.by, pack_holder(&PACK));
    assert_eq!(request.base, rig.stamp);
    rig.sync();
    assert_eq!(rig.own_list().request, Some(request.clone()));

    // A page is cut from the whole list: the sums stay those of the machine.
    let page: Option<Inventory> =
        rig.home
            .owner(INVENTORY, &(rig.machine, 1u32, 2u32), vault_place());
    let page = page.unwrap();
    assert_eq!(page.trees, list.trees[1..3]);
    assert_eq!((page.count, &page.volumes), (7, &list.volumes));

    // Someone let in at one lane is shown that lane's roots, counted by themselves, and makes no request.
    let bea = rig.home.let_in("Bea", Some(a));
    let holder = Holder::person(bea.person);
    let (whole, dry) = ((rig.machine, 0u32, u32::MAX), Ask::DryRun);
    rig.home
        .give(holder, None, &[INVENTORY, PRUNE], Reach::Vault);
    let hers: Option<Inventory> = rig.home.done_by(Some(bea.key), INVENTORY, &whole, a);
    let hers = hers.unwrap();
    assert!(hers.scoped && hers.count == 5 && hers.request.is_none());
    let one = volume(&hers.volumes, "one");
    assert_eq!((one.charge, one.goes), (90 * MIB, 10 * MIB));
    assert_eq!(fate_of(&hers.trees, "old"), Fate::Stays(Keep::Room));
    let prune = |ask| Prune {
        machine: whole.0,
        ask,
    };
    let hers: Option<Pruned> = rig.home.done_by(Some(bea.key), PRUNE, &prune(dry), a);
    let hers = hers.unwrap();
    assert!(hers.scoped && hers.plan.trees.len() == 5);
    for ask in [Ask::MakeRoom, Ask::Withdraw] {
        let no = refused(rig.home.call_as(&bea.key, PRUNE, &prune(ask), a));
        assert_eq!(no.word, words::NOT_ISSUER);
    }
    let elsewhere = lane("c");
    let none: Option<Inventory> = rig
        .home
        .done_by(Some(bea.key), INVENTORY, &whole, elsewhere);
    assert_eq!(none, None);
    let relayed: Called = rig.home.owner(calling_pack::CALL, &whole, b);
    let relayed: Option<Inventory> = decode(&relayed.done.unwrap());
    let relayed = relayed.unwrap();
    assert!(relayed.scoped && relayed.count == 2);

    rig.ask(Ask::Withdraw).unwrap();
    assert_eq!(rig.list().unwrap().request, None);
    rig.ask(Ask::MakeRoom).unwrap();
    let his = rig.list().unwrap().request.expect("the Owner asked");
    assert!(his.by.person_id().is_some() && his.id != request.id);
    assert_eq!(his.picks, request.picks);

    // A report two cadences old is stale: it is still shown, nothing would go by it, and no request stands.
    rig.home.machine.later(HOUR + 1);
    let old = rig.list().unwrap();
    assert!(old.stale && old.age_ms > 2 * HOUR && old.count == 7);
    let unseen = Fate::Stays(Keep::Unseen);
    assert!(old.trees.iter().all(|listed| listed.fate == unseen));
    assert_eq!(rig.ask_refused(Ask::MakeRoom), OLD_SAMPLE);
    rig.home.tick_after(HOUR);
    rig.report(roots);
    assert_eq!(rig.list().unwrap().request, None);

    // The same facts place the work. An input that must be there keeps the order waiting until the machine's
    // report holds it, in a lane the order lies in, ready to use.
    let (here, there) = (
        rig.order(a, "toolchain", false),
        rig.order(b, "toolchain", false),
    );
    let absent = words::WARM_INPUT_ABSENT;
    let pass = |rig: &mut Rig| {
        rig.serve(a);
        rig.passes(1);
        rig.serve(a);
    };
    pass(&mut rig);
    assert!(rig.waits_for(here, a).contains(&absent));
    let now = rig.home.now();
    let filling = Tree {
        stage: Stage::Filling,
        ..tree("toolchain", 1, now)
    };
    rig.report(vec![root("a1", "one", a, vec![filling])]);
    pass(&mut rig);
    assert!(rig.waits_for(here, a).contains(&absent));
    let ready = tree("toolchain", 1, now);
    rig.report(vec![root("a1", "one", a, vec![ready])]);
    pass(&mut rig);
    let placed = rig.read(here, a);
    assert_eq!(placed.placements[0].1.machine, rig.machine);
    let (_, attempt) = &placed.attempts[0];
    assert_eq!((attempt.machine, &attempt.end), (rig.machine, &None));
    assert!(rig.waits_for(there, b).contains(&absent));
    // An input that may be absent does not keep it waiting, and still leads it to where it is.
    let wished = rig.order(a, "toolchain", true);
    pass(&mut rig);
    let (_, placement) = &rig.read(wished, a).placements[0];
    assert_eq!(placement.machine, rig.machine);
    let why = &placement.placed.why;
    assert!(why.contains("already holds toolchain"), "{why}");
}

#[test]
fn live_cache_survives() {
    let (a, b) = (lane("a"), lane("b"));
    let mut rig = Rig::open(0);
    let now = rig.home.now();
    let old = |name| tree(name, 10, now - 2 * DAY);
    let (first, second) = (
        rig.order(a, "wanted here", true),
        rig.order(b, "wanted there", true),
    );
    let trees = vec![
        Tree {
            live: 1,
            ..old("live")
        },
        Tree {
            bookings: 1,
            ..old("booked")
        },
        Tree {
            stage: Stage::Filling,
            ..old("filling")
        },
        tree("used lately", 10, now - HOUR),
        Tree {
            made_at: Moment(now - HOUR),
            ..old("made lately")
        },
        Tree {
            kept: true,
            ..old("model")
        },
        Tree {
            charge: None,
            ..old("unmeasured")
        },
        old("wanted here"),
        old("wanted there"),
        old("free"),
    ];
    let roots = |trees: &[Tree]| vec![root("a1", "one", a, trees.to_vec())];
    rig.report(roots(&trees));

    // No room at all is allowed, and still nothing goes that anyone holds, in this lane or another.
    let plan = rig.ask(Ask::MakeRoom).unwrap().plan;
    for (name, keep) in [
        ("live", Keep::Live),
        ("booked", Keep::Booked),
        ("filling", Keep::Filling),
        ("used lately", Keep::Protected),
        ("made lately", Keep::Protected),
        ("model", Keep::Protected),
        ("unmeasured", Keep::Unmeasured),
        ("wanted here", Keep::Wanted),
        ("wanted there", Keep::Wanted),
    ] {
        assert_eq!(fate_of(&plan.trees, name), Fate::Stays(keep), "{name}");
    }
    let [free] = plan.picks.as_slice() else {
        panic!("one tree is free: {:?}", plan.picks);
    };
    assert_eq!(free.key, cache::key("free"));
    let one = volume(&plan.volumes, "one");
    assert_eq!((one.goes, one.shortfall), (10 * MIB, 80 * MIB));
    assert!(!one.whole);

    // The machine asks again before it acts. The request names the orders the picks were made over.
    rig.sync();
    let mine = rig.own_list();
    let request = mine.request.clone().expect("the request stands");
    let cut: BTreeSet<Id> = request.cut.iter().copied().collect();
    assert_eq!(cut, BTreeSet::from([first, second]));
    let cleared = checked_prune(request.id, free, Some(&mine)).unwrap();
    assert_eq!((cleared.request(), cleared.pick()), (request.id, free));
    let check = |rig: &mut Rig, request: &Request| {
        let now = rig.own_list();
        checked_prune(request.id, free, Some(&now)).map(|_| ())
    };

    // A copy that is not whole clears nothing.
    let unseen = Skip::Held(Keep::Unseen);
    assert_eq!(
        checked_prune(request.id, free, None).map(|_| ()),
        Err(unseen)
    );
    let scoped = Inventory {
        scoped: true,
        ..mine.clone()
    };
    let scoped = checked_prune(request.id, free, Some(&scoped)).map(|_| ());
    assert_eq!(scoped, Err(unseen));

    let late = rig.order(b, "free", true);
    rig.sync();
    let wanted = Err(Skip::Held(Keep::Wanted));
    assert_eq!(check(&mut rig, &request), wanted);
    rig.cancel(late, b);
    rig.passes(1);
    assert_eq!(check(&mut rig, &request), Ok(()));
    let running = rig.order(b, "free", true);
    rig.passes(3);
    let seen = rig.read(running, b);
    assert!(seen.attempts[0].1.end.is_none());
    assert_eq!(check(&mut rig, &request), wanted);
}

#[test]
fn a_request_is_checked_again_at_service() {
    let a = lane("a");
    let mut rig = Rig::open(0);
    let long_ago = rig.home.now() - 2 * DAY;
    let roots = |tree: Tree| vec![root("a1", "one", a, vec![tree])];
    let free = tree("free", 10, long_ago);
    rig.report(roots(free.clone()));
    let ask = |rig: &mut Rig| {
        let picks = rig.ask(Ask::MakeRoom).unwrap().plan.picks;
        rig.sync();
        let request = rig.own_list().request.expect("it stands");
        assert_eq!(request.picks, picks);
        request
    };
    let check = |rig: &mut Rig, request: &Request| {
        let now = rig.own_list();
        checked_prune(request.id, &request.picks[0], Some(&now)).map(|_| ())
    };
    let request = ask(&mut rig);
    assert_eq!(check(&mut rig, &request), Ok(()));

    rig.ask(Ask::Withdraw).unwrap();
    rig.sync();
    assert_eq!(check(&mut rig, &request), Err(Skip::Withdrawn));
    let again = ask(&mut rig);
    assert_eq!(check(&mut rig, &request), Err(Skip::Withdrawn));
    assert_eq!(check(&mut rig, &again), Ok(()));

    let used = Tree {
        last_use: Moment(long_ago + 1),
        ..free.clone()
    };
    let made_again = Tree {
        generation: 2,
        ..free.clone()
    };
    for other in [used, made_again] {
        rig.report(roots(other));
        assert_eq!(check(&mut rig, &again), Err(Skip::Changed));
    }
    rig.report(roots(free.clone()));
    assert_eq!(check(&mut rig, &again), Ok(()));

    // The Owner's Settings of now hold, not those of the request.
    rig.home.put_setting(CAP_MIB, Value::Int(10));
    rig.sync();
    let room = Err(Skip::Held(Keep::Room));
    assert_eq!(check(&mut rig, &again), room);
    rig.home.put_setting(CAP_MIB, Value::Int(0));
    let execution = |rig: &mut Rig, value: &'static str| {
        crate::laboratory::switch(&mut rig.home, value);
        rig.sync();
    };
    for value in ["paused", "draining", "off"] {
        execution(&mut rig, value);
        assert_eq!(check(&mut rig, &again), Err(Skip::Paused), "{value}");
    }
    rig.report(roots(free.clone()));
    assert_eq!(rig.ask_refused(Ask::MakeRoom), words::EXECUTION_OFF);
    execution(&mut rig, "on");
    assert_eq!(check(&mut rig, &again), Ok(()));

    let before = rig.stamp.clone();
    rig.stamp.membership += 1;
    rig.report(roots(free.clone()));
    assert_eq!(check(&mut rig, &again), Err(Skip::Withdrawn));
    let last = ask(&mut rig);
    // A request does not outlive two cadences, however fresh the report.
    rig.home.machine.later(2 * HOUR);
    assert_eq!(check(&mut rig, &last), Err(Skip::Stale));
    rig.report(roots(free.clone()));
    assert_eq!(check(&mut rig, &last), Err(Skip::Withdrawn));

    // Only the machine reports, forwards, and nothing twice. Only the Schedule maintains.
    let sample = rig.next_sample(roots(free.clone()));
    let forged = refused(rig.home.owner_answer(REPORT, &sample, vault_place()));
    assert_eq!(forged.word, WRONG_MACHINE);
    let mut tell = |sample: &Sample| {
        let told = rig.node.as_this_machine(REPORT, sample, vault_place());
        refused(told).word
    };
    let twice = Sample {
        roots: [roots(free.clone()), roots(free.clone())].concat(),
        ..sample.clone()
    };
    assert_eq!(tell(&twice), words::INPUT_UNREADABLE);
    let back = Sample {
        stamp: before,
        ..sample.clone()
    };
    assert_eq!(tell(&back), OLD_SAMPLE);
    let maintain = refused(rig.home.owner_answer(MAINTAIN, &(), vault_place()));
    assert_eq!(maintain.word, WRONG_MACHINE);

    // The machine's own Grant is judged at every reading.
    let machine = Holder::machine(rig.machine);
    take_back_reads(&mut rig.home, machine, Reach::Vault);
    rig.sync();
    let whole = (rig.machine, 0u32, u32::MAX);
    refused(rig.node.as_this_machine(INVENTORY, &whole, vault_place()));
}

const NOW: u64 = 100;

fn any_tree() -> impl Strategy<Value = Tree> {
    let stage = prop_oneof![
        1 => Just(Stage::Filling),
        8 => Just(Stage::Ready),
        1 => Just(Stage::Left),
    ];
    let held = prop_oneof![4 => Just(0u32), 1 => Just(1u32)];
    let charge = proptest::option::weighted(0.9, 0..6u64);
    (
        (0..5u8, 0..3u64, stage, charge),
        (0..NOW, 0..NOW, held.clone(), held),
        proptest::bool::weighted(0.1),
    )
        .prop_map(
            |((key, generation, stage, mib), (made, used, live, bookings), kept)| Tree {
                generation,
                stage,
                charge: mib.map(|mib| mib * MIB),
                made_at: Moment(made),
                live,
                bookings,
                kept,
                ..tree(&key.to_string(), 0, used)
            },
        )
}

/// Three roots on two volumes, no tree of a root told twice.
fn any_roots() -> impl Strategy<Value = Vec<Root>> {
    let trees = || {
        proptest::collection::vec(any_tree(), 0..6).prop_map(|mut trees: Vec<Tree>| {
            trees.sort_by_key(|tree| (tree.key, tree.generation));
            trees.dedup_by_key(|tree| (tree.key, tree.generation));
            trees
        })
    };
    (trees(), trees(), trees()).prop_map(|(x, y, z)| {
        let place = lane("a");
        vec![
            root("x", "one", place, x),
            root("y", "one", place, y),
            root("z", "two", place, z),
        ]
    })
}

proptest! {
    #[test]
    fn the_plan_takes_what_is_free_and_no_more_than_it_must(
        roots in any_roots(),
        wanted in proptest::collection::btree_set(0..5u8, 0..3),
        (cap_mib, idle_ms, protect_ms) in (0..20u64, 0..NOW, 0..NOW),
    ) {
        let policy = Policy { cap_mib, idle_ms, protect_ms, every_ms: 1, reclaims: true };
        let wanted: BTreeSet<Id> = wanted.iter().map(|n| cache::key(&n.to_string())).collect();
        let now = Moment(NOW);
        let plan = cache::plan(&roots, Some(&wanted), &policy, now);
        let all = roots.iter().flat_map(|root| root.trees.iter().flatten().map(move |t| (root, t)));
        prop_assert_eq!(plan.trees.len(), all.clone().count());
        for pick in &plan.picks {
            let (_, tree) = all.clone().find(|(root, tree)| {
                (root.id, tree.key, tree.generation) == (pick.root, pick.key, pick.generation)
            }).unwrap();
            prop_assert!(tree.live == 0 && tree.bookings == 0 && !tree.kept);
            prop_assert!(tree.stage != Stage::Filling && !wanted.contains(&tree.key));
            prop_assert!(tree.last_use.max(tree.made_at).0 + protect_ms <= NOW);
            prop_assert_eq!(tree.charge, Some(pick.charge));
        }
        for volume in &plan.volumes {
            let listed = || plan.trees.iter().filter(|listed| listed.volume == volume.id);
            let with = |fate| listed().filter(move |listed| listed.fate == fate).map(|l| &l.tree);
            let left = volume.charge - volume.goes;
            prop_assert_eq!(volume.shortfall, left.saturating_sub(volume.cap));
            // Over the cap only when nothing free is left.
            let room = || with(Fate::Stays(Keep::Room));
            prop_assert!(volume.shortfall == 0 || room().next().is_none());
            prop_assert!(room().all(|t| t.last_use.0 + idle_ms > NOW && t.stage == Stage::Ready));
            // Pressure takes the least recently used, and its last pick was still needed.
            let pressed = || with(Fate::Goes(Why::Pressure));
            if let Some(last) = pressed().map(|tree| tree.last_use).max() {
                prop_assert!(room().all(|tree| tree.last_use >= last));
                let on = |pick: &&Pick| listed().any(|l| l.root == pick.root);
                let last = plan.picks.iter().rfind(on).unwrap();
                prop_assert_eq!(last.why, Why::Pressure);
                prop_assert!(left + last.charge > volume.cap);
            }
            // A volume's plan is the same with no other volume beside it.
            let own = roots.iter().filter(|root| root.volume == volume.id);
            let alone: Vec<Root> = own.cloned().collect();
            let alone = cache::plan(&alone, Some(&wanted), &policy, now);
            prop_assert_eq!(&alone.volumes[0], volume);
            prop_assert!(alone.trees.iter().eq(listed()));
        }
        // The order in which the trees were told decides nothing.
        let mut turned = roots.clone();
        turned.reverse();
        turned.iter_mut().flat_map(|root| &mut root.trees).for_each(|trees| trees.reverse());
        prop_assert_eq!(&cache::plan(&turned, Some(&wanted), &policy, now), &plan);
        // A queue that is not seen whole lets nothing go.
        prop_assert!(cache::plan(&roots, None, &policy, now).picks.is_empty());
    }
}
