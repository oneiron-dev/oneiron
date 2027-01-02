//! `gpu.order.steer`: a lead holds, frees and ranks the orders of their own company that still wait, and the orders of
//! the companies the Owner enrolled are woven on each card by the weight each company has there.

use crate::laboratory::*;
use core_grant::Reach;
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, pack_holder};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, Row, RowKey};
use pack_gpu_jobs::forms::{SteerAction::*, SteerLevel::*, *};
use pack_gpu_jobs::{PACK, jobs, keys, kinds, rank, verbs, words};
use proofs_host::{decode, refused};
use proptest::prelude::*;
use std::collections::BTreeMap;

fn company(label: &str) -> Place {
    Place::whole_world(id(label))
}

fn worlds(of: &[&str]) -> Value {
    Value::List(of.iter().map(|one| Value::Text(id(one).to_hex())).collect())
}

fn steer(key: &str, action: SteerAction) -> SteerArgs {
    let key = key.as_bytes().to_vec();
    SteerArgs { key, action }
}

/// Two enrolled companies and one machine on rows alone. No machine serves: a pass places, and nothing starts.
struct Local {
    rows: Rows,
    workload: WorkloadPin,
}

impl Local {
    fn on(cards: &[&str]) -> Local {
        let mut rows = Rows::new([]);
        rows.settings
            .insert(keys::STEER_WORLDS, worlds(&["a", "b"]));
        let mut workload = pin("no execution");
        workload.request.threads = 1;
        if !cards.is_empty() {
            workload.request.devices.push(exclusive_gpu(1_000));
        }
        let mut local = Local { rows, workload };
        local.offer(
            id("card"),
            cards.iter().map(|name| card(name, None)).collect(),
        );
        local
    }

    fn offer(&mut self, machine: Id, devices: Vec<DeviceFacts>) {
        let offer = offered(
            ScopeFacts {
                devices,
                ..facts(machine)
            },
            Moment(1),
        );
        self.put(
            RowKey::by_id(kinds::OFFER, machine),
            company("home"),
            &offer,
        );
    }

    fn put(&mut self, key: RowKey, at: Place, form: &impl serde::Serialize) {
        let kind = key.table.clone();
        let draft = Draft::in_form(key, kind, at, form).unwrap();
        self.rows.apply(Batch::new().put(draft)).unwrap();
    }

    fn order(
        &mut self,
        world: &str,
        key: &str,
        ms: u64,
        change: impl FnOnce(&mut PlaceArgs),
    ) -> Id {
        let (who, at) = (Holder::person(id("lead")), company(world));
        let WorkloadRef { workload } = self.rows.run(who, at, verbs::WORKLOAD_PIN, &self.workload);
        let mut args = order_of(workload);
        args.cutoff_ms = Some(ms);
        args.limits.machines = vec![id("card")];
        change(&mut args);
        let keyed = (args, key.as_bytes().to_vec());
        let placed: OrderOutcome = self.rows.run(who, at, verbs::ORDER_PLACE, &keyed);
        self.rows.at += 1;
        placed.order
    }

    fn read(&self, world: &str, order: Id) -> OrderSeen {
        let who = Holder::person(id("lead"));
        let read = self
            .rows
            .call(who, company(world), verbs::ORDER_READ, &OrderRef { order });
        decode(&read.unwrap().output)
    }

    fn state(&self, world: &str, order: Id) -> OrderState {
        self.read(world, order).state.state
    }

    fn plan(&self, world: &str, key: &str, action: SteerAction) -> Result<Answer, Refusal> {
        let who = Holder::person(id("lead"));
        self.rows
            .call(who, company(world), verbs::ORDER_STEER, &steer(key, action))
    }

    fn steer(&mut self, key: &str, action: SteerAction) -> SteerOutcome {
        let answer = self.plan("a", key, action).unwrap();
        self.rows.apply(answer.batch).unwrap();
        decode(&answer.output)
    }

    fn refuses(&self, key: &str, action: SteerAction) -> Name {
        self.plan("a", key, action).unwrap_err().word
    }

    fn pass(&self) -> (Vec<Id>, Batch) {
        let pass = self
            .rows
            .call(pack_holder(&PACK), company("home"), jobs::LOOP_PLACE, &());
        let pass = pass.unwrap();
        let report: PassReport = decode(&pass.output);
        (
            report
                .placed
                .into_iter()
                .map(|(order, _, _)| order)
                .collect(),
            pass.batch,
        )
    }

    fn places(&mut self) -> Vec<Id> {
        let (placed, batch) = self.pass();
        self.rows.apply(batch).unwrap();
        placed
    }

    fn attempt(
        &mut self,
        order: Id,
        phase: AttemptPhase,
        end: Option<End>,
        unconfirmed_since: Option<Moment>,
    ) {
        let row = AttemptRow {
            phase,
            key: key_of(&self.read("a", order), 1),
            machine: id("card"),
            try_number: 1,
            cutoff_at: None,
            started_at: Moment(self.rows.at),
            end,
            unconfirmed_since,
            launch_not_asked: false,
            lookup_erred_since: None,
            output_owed_since: None,
            scope_not_known: false,
        };
        let key = [&order.to_stored()[..], b"/", &1u16.to_be_bytes()].concat();
        self.put(RowKey::new(kinds::ATTEMPT, key), company("a"), &row);
    }

    fn rows(&self) -> Vec<(RowKey, Row)> {
        self.rows.store.snapshot().raw_rows().collect()
    }
}

#[test]
fn company_order_steer() {
    let (mut v, _) = vault(false, None);
    let (here, there) = (company("a"), company("b"));
    let (lead, other) = (v.let_in("Lead", Some(here)), v.let_in("Other", Some(there)));
    let set = Name::new("setting.set");
    v.give(Holder::person(other.person), None, &[set], Reach::Vault);
    let enrols = v.set(Some(other.key), keys::STEER_WORLDS, worlds(&["a", "b"]));
    assert!(
        matches!(enrols, core_gate::CallAnswer::Held { .. }),
        "the Owner is asked: {enrols:?}"
    );
    v.put_setting(keys::STEER_WORLDS, worlds(&["a", "b"]));
    let key: CallerKey = b"mine".to_vec();
    let [mine, theirs] = [(lead, here), (other, there)].map(|(who, at)| {
        let who = Some(who.key);
        let WorkloadRef { workload } = v.done_by(who, verbs::WORKLOAD_PIN, &pin("one"), at);
        let keyed = (order_of(workload), key.clone());
        let placed: OrderOutcome = v.done_by(who, verbs::ORDER_PLACE, &keyed, at);
        placed.order
    });
    let hold = steer("mine", Withdraw("needs review".into()));
    let closed = refused(v.call_as(&lead.key, verbs::ORDER_STEER, &hold, here));
    assert_eq!(closed.word, core_grant::words::MISSING_POWER);
    v.give(
        Holder::person(lead.person),
        None,
        &[verbs::ORDER_STEER],
        Reach::At(here),
    );
    let owners = refused(v.owner_answer(verbs::ORDER_STEER, &hold, here));
    assert_eq!(owners.word, words::NO_ORDER_UNDER_KEY);
    let (order, level) = (mine, Middle);
    let held: SteerOutcome = v.done_by(Some(lead.key), verbs::ORDER_STEER, &hold, here);
    assert_eq!(
        held,
        SteerOutcome {
            order,
            held: true,
            level
        }
    );
    v.reopen();
    passes(&mut v, 1);
    let found: OrderFound = v.done_by(Some(lead.key), verbs::ORDER_BY_KEY, &key, here);
    assert!(has(&found.unwrap().state.state, words::ORDER_HELD));
    let found: OrderFound = v.done_by(Some(other.key), verbs::ORDER_BY_KEY, &key, there);
    let found = found.unwrap();
    assert!(found.order == theirs && !has(&found.state.state, words::ORDER_HELD));
    let release = steer("mine", Release(Low));
    let _: SteerOutcome = v.done_by(Some(lead.key), verbs::ORDER_STEER, &release, here);
    let list: Vec<OrderListed> = v.done_by(Some(lead.key), verbs::ORDER_LIST, &(), here);
    assert!(has(&list[0].state, words::ORDER_STEER_LOW) && !has(&list[0].state, words::ORDER_HELD));
}

#[test]
fn weighted_rank() {
    let mut f = Local::on(&[]);
    let unknown = f.order("a", "unknown", 1, |o| o.cutoff_ms = None);
    let any = f.order("b", "any", 1, |o| o.limits.machines.clear());
    let a = f.order("a", "first", 9, |_| {});
    let b = f.order("b", "first", 5, |_| {});
    let short = f.order("a", "short", 3, |_| {});
    let next = f.order("b", "next", 7, |_| {});
    assert_eq!(f.pass().0[..4], [b, a, short, next]);
    f.steer("unknown", Priority(Critical));
    f.steer("short", Priority(High));
    let enrolled = f
        .rows
        .settings
        .insert(keys::STEER_WORLDS, worlds(&[]))
        .unwrap();
    let mut unbounded = [unknown, any];
    assert_eq!(
        f.pass().0[2..],
        [a, b, short, next],
        "not enrolled: the older first"
    );
    f.rows.settings.insert(keys::STEER_WORLDS, enrolled);
    unbounded.sort();
    let expected = [&[short, b, a, next][..], &unbounded].concat();
    assert_eq!(f.places(), expected);
    let seen = f.read("a", short);
    let choice = &seen.placements[0].1.ranked;
    let own = expected
        .iter()
        .filter(|one| [short, a, unknown].contains(one));
    assert_eq!(choice.options, own.map(Id::to_hex).collect::<Vec<_>>());
    assert!(choice.why.starts_with(rank::RANK_RULE) && choice.why.contains("(3 ms)"));
    let shown = format!("{seen:?}");
    assert!(
        [b, next, any]
            .iter()
            .all(|other| !shown.contains(&other.to_hex()))
    );
    assert!(f.pass().0.is_empty());

    // What runs counts in its company's weight, on its own machine alone; a higher class is still first.
    let mut f = Local::on(&[]);
    f.offer(id("second"), Vec::new());
    f.order("a", "running", 10, |_| {});
    f.places();
    let more = f.order("a", "more", 1, |_| {});
    let other = f.order("b", "other", 9, |_| {});
    let on_second = |o: &mut PlaceArgs| o.limits.machines = vec![id("second")];
    let a2 = f.order("a", "second", 2, on_second);
    let b2 = f.order("b", "second", 4, on_second);
    f.steer("more", Priority(Critical));
    let class = f.order("a", "class", 30, |o| o.class = OrderClass::Interactive);
    let placed = f.pass().0;
    let at = |order| placed.iter().position(|one| *one == order).unwrap();
    assert!(at(class) == 0 && at(other) < at(more) && at(a2) < at(b2));
}

#[test]
fn a_choice_names_its_whole_line_until_the_owner_sets_how_many() {
    for (set, named) in [(None, 9), (Some(8), 8)] {
        let mut f = Local::on(&[]);
        let most = set.map(|most| (keys::RANK_OPTIONS_MAX, Value::Int(most)));
        f.rows.settings.extend(most);
        let line = (0..9).map(|n| f.order("a", &format!("order {n}"), 1, |_| {}));
        let line: Vec<Id> = line.collect();
        f.places();
        let seen = f.read("a", line[0]);
        let whole: Vec<String> = line.iter().map(Id::to_hex).collect();
        assert_eq!(seen.placements[0].1.ranked.options, whole[..named]);
    }
}

#[test]
fn enrollment_encodings() {
    let [a, b] = ["a", "b"].map(|one| id(one).to_hex());
    let map = |on: Value| Value::Map([(a.clone(), on.clone()), (b.clone(), on)].into());
    let names = [&a, &b].map(|hex| Value::Name(Name::parse(hex).unwrap()));
    let loose = [a.to_uppercase(), format!(" {b} ")].map(Value::Text);
    for (enrolled, woven) in [
        (Value::List(loose.into()), true),
        (Value::List(names.into()), true),
        (map(Value::Bool(true)), true),
        (map(Value::Text("A company".into())), true),
        (map(Value::Bool(false)), false),
        (worlds(&["c"]), false),
    ] {
        let mut f = Local::on(&[]);
        f.rows.settings.insert(keys::STEER_WORLDS, enrolled.clone());
        let long = f.order("a", "long", 9, |_| {});
        let short = f.order("b", "short", 1, |_| {});
        let expected = if woven { [short, long] } else { [long, short] };
        assert_eq!(f.pass().0, expected, "{enrolled:?}");
    }
}

/// On a card one job holds at a time: each pass starts the first of the weave that can start. A job that cannot, held
/// or blocked for whatever reason and level, takes none of its company's share, and lends its turn to no other.
#[test]
fn one_card_in_turn() {
    let mut f = Local::on(&["gpu0"]);
    let long = f.order("a", "long", 30, |_| {});
    let other = f.order("b", "other", 20, |_| {});
    let short = f.order("a", "short", 10, |_| {});
    f.steer("short", Priority(Critical));
    assert_eq!(f.places(), [short]);
    assert!(has(&f.state("a", long), words::DEVICE_BUSY));
    let key = key_of(&f.read("a", short), 1);
    f.offer(id("card"), vec![card("gpu0", Some(key))]);
    assert!(f.pass().0.is_empty());
    f.offer(id("card"), vec![card("gpu0", None)]);
    assert_eq!(f.places(), [other]);
    assert_eq!(f.places(), [long]);

    type Block = fn(&mut PlaceArgs);
    let blocks: [(Name, Block); 4] = [
        (words::ORDER_HELD, |_| {}),
        (words::AFTER_ORDER, |o| o.after = Some(id("parent"))),
        (words::LANE_CLOSED, |o| o.wishes.role = "train".into()),
        (words::WARM_INPUT_ABSENT, |o| {
            o.class = OrderClass::Interactive;
            o.wishes.warm.push(WarmInput {
                name: "data".into(),
                is_cache: false,
            });
        }),
    ];
    for (word, block) in blocks {
        let mut f = Local::on(&["gpu0"]);
        let parent = f.order("a", "parent", 50, |_| {});
        f.steer("parent", Withdraw("review".into()));
        let blocked = f.order("a", "blocked", 10, |o| {
            block(o);
            o.after = o.after.map(|_| parent);
        });
        let hold = word == words::ORDER_HELD;
        f.steer(
            "blocked",
            if hold {
                Withdraw("later".into())
            } else {
                Priority(Critical)
            },
        );
        let outside = f.order("u", "of no company", 100, |_| {});
        let later = f.order("a", "later", 10, |_| {});
        assert_eq!(f.places(), [outside], "{word}");
        assert!(has(&f.state("a", blocked), word));
        assert!(has(&f.state("a", later), words::DEVICE_BUSY));
        f.offer(id("card"), vec![card("gpu0", None)]);
        let theirs = f.order("b", "theirs", 11, |_| {});
        assert_eq!(
            f.pass().0,
            [later],
            "before {theirs:?}: the blocked one weighs nothing"
        );
    }
}

/// Every card has weights of its own, for an order that names it and for one that would take it; a shared cap goes to
/// the older order, whatever the level on another card.
#[test]
fn multi_device_cards_keep_separate_shares() {
    let on = |device: &'static str| move |o: &mut PlaceArgs| o.limits.devices.push(device.into());
    let mut f = Local::on(&["gpu0", "gpu1"]);
    f.order("a", "running", 100, on("gpu0"));
    f.places();
    f.order("a", "a0", 5, on("gpu0"));
    let b0 = f.order("b", "b0", 50, on("gpu0"));
    let a1 = f.order("a", "a1", 5, on("gpu1"));
    f.order("b", "b1", 50, on("gpu1"));
    let mut placed = f.pass().0;
    placed.sort();
    let mut expected = [b0, a1];
    expected.sort();
    assert_eq!(placed, expected);

    let mut f = Local::on(&["gpu0", "gpu1"]);
    let anywhere = f.order("a", "any", 100, |_| {});
    let first = f.order("b", "first", 5, on("gpu0"));
    let second = f.order("b", "second", 10, on("gpu1"));
    assert_eq!(f.places(), [first, second]);
    assert!(has(&f.state("a", anywhere), words::DEVICE_BUSY));

    let mut f = Local::on(&["gpu0", "gpu1"]);
    f.rows.settings.insert(
        keys::CAPS,
        Value::Map([("shared".into(), Value::Int(1))].into()),
    );
    let capped = |device: &'static str| {
        move |o: &mut PlaceArgs| {
            o.limits.devices.push(device.into());
            o.limits.caps.push("shared".into());
        }
    };
    let older = f.order("a", "x", 10, capped("gpu0"));
    let urgent = f.order("a", "y", 10, capped("gpu1"));
    f.steer("y", Priority(Critical));
    assert_eq!(f.places(), [older]);
    let options = &f.read("a", older).placements[0].1.ranked.options;
    assert_eq!(*options, [older.to_hex(), urgent.to_hex()]);
    assert!(has(&f.state("a", urgent), words::CAP_FULL));
}

/// A steer and a pass made from one read never both land, and neither lands in part. A released order is the order it
/// was, with its age.
#[test]
fn hold_and_crossing() {
    let mut f = Local::on(&[]);
    let a = f.order("a", "same", 5, |_| {});
    let row = f.read("a", a).row;
    let b = f.order("b", "same", 20, |_| {});
    f.order("a", "child", 1, |o| o.after = Some(a));
    let unknown = f.plan("b", "child", Priority(High)).unwrap_err();
    assert_eq!(unknown.word, words::NO_ORDER_UNDER_KEY);
    for (key, action, word) in [
        ("missing", Priority(High), words::NO_ORDER_UNDER_KEY),
        ("", Priority(High), words::INPUT_UNREADABLE),
        ("same", Withdraw(" ".into()), words::INPUT_UNREADABLE),
        ("same", Release(Middle), words::ORDER_NOT_HELD),
    ] {
        assert_eq!(f.refuses(key, action), word);
    }
    let late = f.plan("a", "same", Priority(Critical)).unwrap().batch;
    let (placed, pass) = f.pass();
    assert_eq!(placed, [a, b]);
    f.steer("same", Withdraw("review".into()));
    let before = f.rows();
    for stale in [late, pass] {
        assert!(f.rows.apply(stale).is_err());
    }
    assert_eq!(f.rows(), before);
    for action in [Priority(Critical), Withdraw("again".into())] {
        assert_eq!(f.refuses("same", action), words::ORDER_HELD);
    }
    assert_eq!(
        f.places(),
        [b],
        "the held one frees no order that waits on it"
    );
    let released = f.steer("same", Release(High));
    let (held, level) = (false, High);
    assert_eq!(
        released,
        SteerOutcome {
            order: a,
            held,
            level
        }
    );
    assert_eq!(f.read("a", a).row, row);
    let late = f.plan("a", "same", Withdraw("late".into())).unwrap().batch;
    let (_, stale) = f.pass();
    f.steer("same", Priority(Low));
    assert!(f.rows.apply(stale).is_err());
    assert_eq!(f.places(), [a]);
    assert!(f.rows.apply(late).is_err());
    assert_eq!(f.refuses("same", Priority(Critical)), words::ORDER_CLAIMED);
    assert!(f.pass().0.is_empty(), "placed is not done");
}

/// Only an order that waits is steered: not one that is placed, runs, stops or whose end is not sure. One that ended
/// unstarted waits again under its id, and a hold then outlasts its wait; no hold keeps a cancel or an expiry away.
#[test]
fn claims_and_stops() {
    let mut f = Local::on(&[]);
    let order = f.order("a", "run", 5, |_| {});
    f.places();
    let claimed = |f: &Local| assert_eq!(f.refuses("run", Priority(High)), words::ORDER_CLAIMED);
    claimed(&f);
    let never = || Some(end(words::NEVER_STARTED, None, 0));
    let sure = None;
    for (phase, end, unconfirmed) in [
        (AttemptPhase::Running, None, sure),
        (AttemptPhase::Stopping, None, sure),
        (AttemptPhase::Ended, never(), Some(Moment(2))),
    ] {
        f.attempt(order, phase, end, unconfirmed);
        claimed(&f);
    }
    f.attempt(order, AttemptPhase::Ended, never(), sure);
    f.rows.at = 10;
    f.places();
    let wait = f.read("a", order).state.retry_not_before.unwrap();
    f.steer("run", Withdraw("hold the retry".into()));
    f.rows.at = wait.0 + 1;
    assert!(f.places().is_empty());
    f.steer("run", Release(Middle));
    assert_eq!(f.places(), [order]);
    assert_eq!(f.state("a", order), OrderState::Placed { n: 2 });

    // Nobody takes a placement: its attempt is not sure, and the order is claimed though its state is open.
    let mut f = Local::on(&[]);
    let order = f.order("a", "run", 5, |_| {});
    f.places();
    f.rows.at = 100_000;
    f.places();
    f.places();
    assert!(has(&f.state("a", order), words::ATTEMPT_UNCONFIRMED));
    claimed(&f);

    let mut f = Local::on(&[]);
    let expires = f.order("a", "expires", 5, |o| o.wait = Wait::Until(Moment(9)));
    let order = f.order("a", "cancel", 6, |_| {});
    f.order("a", "paid", 7, |o| o.rent_from = Some(id("line")));
    assert_eq!(f.refuses("paid", Priority(Low)), words::ORDER_NOT_LOCAL);
    for key in ["expires", "cancel"] {
        f.steer(key, Withdraw("later".into()));
    }
    let (why, key) = (words::STOPPED, None);
    let cancel = CancelArgs { order, why, key };
    let who = Holder::person(id("lead"));
    let _: OrderOutcome = f.rows.run(who, company("a"), verbs::ORDER_CANCEL, &cancel);
    assert_eq!(f.refuses("cancel", Release(High)), words::ORDER_CLOSED);
    f.rows.at = 9;
    assert_eq!(f.refuses("expires", Release(High)), words::WAIT_OVER);
    f.places();
    assert_eq!(f.state("a", order), OrderState::Cancelled);
    let why = words::WAIT_OVER;
    assert_eq!(f.state("a", expires), OrderState::GivenUp { why });
}

/// Rank runnable work by priority and enqueue order in each company. Other companies
/// see only its cumulative occupied time. A missing input cannot spend that time.
fn cohort(a: &[(u64, u8)], blocked: &[(u64, u8)], b: &[(u64, u8)]) -> Vec<Id> {
    let mut f = Local::on(&[]);
    let mut weights = BTreeMap::new();
    for (world, at, ready, waiting) in [("a", 10, a, blocked), ("b", 50, b, &[][..])] {
        f.rows.at = at;
        let mut run = Vec::new();
        for (i, &(ms, priority)) in ready.iter().chain(waiting).enumerate() {
            let key = format!("k-{i}");
            let level = [Critical, High, Middle, Low][priority as usize];
            let order = f.order(world, &key, ms, |args| {
                if i >= ready.len() {
                    args.wishes.warm.push(WarmInput {
                        name: "missing".into(),
                        is_cache: false,
                    });
                }
            });
            if level != Middle {
                let answer = f.plan(world, &key, Priority(level)).unwrap();
                f.rows.apply(answer.batch).unwrap();
            }
            if i < ready.len() {
                run.push((priority, ms, order));
            }
        }
        run.sort_by_key(|&(priority, _, _)| priority);
        let mut sum = 0;
        for (_, ms, order) in run {
            sum += ms;
            assert!(weights.insert(order, sum).is_none());
        }
    }
    f.rows.at = 100;
    let placed = f.pass().0;
    let totals: Vec<_> = placed
        .iter()
        .map(|id| weights.remove(id).expect("exactly once and runnable"))
        .collect();
    assert!(weights.is_empty(), "unplaced {weights:?}");
    assert!(totals.is_sorted(), "out of turn {totals:?}");
    placed
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn cohort_share_and_blocked_zero_weight_laws(
        a in prop::collection::vec((1u64..100, 0u8..4), 1..5),
        waiting in prop::collection::vec((1u64..500, 0u8..4), 0..3),
        b in prop::collection::vec((1u64..100, 0u8..4), 1..5),
    ) {
        prop_assert_eq!(cohort(&a,&[],&b),cohort(&a,&waiting,&b));
    }
}
