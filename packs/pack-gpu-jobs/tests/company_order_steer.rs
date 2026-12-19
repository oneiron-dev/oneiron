//! The public demonstration of `gpu.order.steer`. The amended declaration, the Grant and the Owner's enrollment
//! go through a real vault that is reopened; then the pack's own writes, reads and placing passes run on a fresh
//! local Store with no execution. Only a machine's offer is supplied (and an attempt row, where a serving machine
//! would write one): no serving pass runs, and any port or device call fails the test.
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, pack_holder};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, Change, Draft, RowKey, Stamp, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BoundEnvelope, CompiledBody, CoreCalls, InnerCall, PortAnswer,
    PortCall,
};
use core_store::{Store, WriteHandle};
use pack_gpu_jobs::forms::{SteerAction::*, SteerLevel::*, *};
use pack_gpu_jobs::{PACK, body, declaration, jobs, keys, kinds, rank, scope_bounds, verbs, words};
use proofs_host::{Build, Vault, decode, refused};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;

fn id(label: &str) -> Id {
    Id::of(Purpose::new("gpu.test_company"), &[label.as_bytes()])
}

fn company(label: &str) -> Place {
    Place::whole_world(id(label))
}

/// The Owner's enrollment: the two companies' worlds, by id in hex (one as text, one as a name).
fn worlds() -> Value {
    let b = Name::parse(&id("b").to_hex()).unwrap();
    Value::List(vec![Value::Text(id("a").to_hex()), Value::Name(b)])
}

fn pin() -> WorkloadPin {
    WorkloadPin {
        spec: b"no execution".to_vec(),
        scope_form: Name::new("test.local"),
        request: Request {
            threads: 1,
            ..Request::default()
        },
        network: NETWORK_NONE,
        args: vec![],
        require: vec![],
        outputs: vec![],
        retry_safe: false,
        resumable: false,
    }
}

/// A home order bounded to the one card for `ms`: its proved machine and time bounds.
fn local(workload: Id, ms: u64) -> PlaceArgs {
    PlaceArgs {
        workload,
        request: None,
        cutoff_ms: Some(ms),
        limits: Limits {
            machines: vec![id("card")],
            ..Limits::default()
        },
        wishes: Wishes::default(),
        class: OrderClass::Normal,
        wait: Wait::Open,
        retry_on: vec![],
        rent_from: None,
        after: None,
        output_to: Some(id("return")),
    }
}

fn steer(key: &str, action: SteerAction) -> SteerArgs {
    SteerArgs {
        key: key.as_bytes().to_vec(),
        action,
    }
}

fn has(state: &OrderState, word: Name) -> bool {
    matches!(state, OrderState::Open { blocked, .. } if blocked.iter().any(|b| b.word == word))
}

fn grant_and_reopen() {
    let d = declaration();
    core_pack::validate(&d).unwrap();
    // The amended declaration: a side kind erased with its order (the dispatch kinds as before), a RISKY Setting
    // that is empty by default, a separately granted write that reaches no port and moves no money, its words.
    assert!(kinds::ALL.contains(&kinds::STEER) && kinds::OF_AN_ORDER.contains(&kinds::STEER));
    let declared: Vec<Name> = d.kinds.iter().map(|k| k.name.clone()).collect();
    assert!(kinds::ALL.iter().all(|kind| declared.contains(kind)));
    assert!(kinds::ALL.contains(&kinds::TICKET) && kinds::ALL.contains(&kinds::BINDING));
    let order = d.kinds.iter().find(|k| k.name == kinds::ORDER).unwrap();
    assert_eq!(order.erased_with, [kinds::OF_AN_ORDER, waits::ALL].concat());
    assert!(order.erased_with.contains(&kinds::BINDING));
    let key = d
        .keys
        .iter()
        .find(|k| k.name == keys::STEER_WORLDS)
        .unwrap();
    assert!(!key.set_by.is_normal() && keys::RISKY.contains(&keys::STEER_WORLDS));
    assert_eq!(key.default, Value::List(vec![]));
    let verb = d
        .verbs
        .iter()
        .find(|v| v.name == verbs::ORDER_STEER)
        .unwrap();
    assert!(verb.is_write() && verb.ports.is_empty() && !verb.can_make_money_leave());
    assert_eq!(
        (&verb.input, &verb.power),
        (&names::STEER_ARGS, &verbs::ORDER_STEER)
    );
    let presets = &d.words.role_presets;
    assert!(
        presets
            .iter()
            .all(|preset| !preset.powers.contains(&verbs::ORDER_STEER))
    );
    for word in [
        words::ORDER_HELD,
        words::ORDER_NOT_HELD,
        words::ORDER_CLAIMED,
        words::ORDER_STEER_CRITICAL,
        words::ORDER_STEER_MIDDLE,
    ] {
        assert!(d.words.error_words.contains(&word));
    }
    let mut v = Vault::open(Build::default().with_pack(d.clone(), body()));
    v.install(&d);
    let here = company("a");
    let member = v.let_in("Lead", Some(here));
    let lead = Some(member.key);
    let set = Name::new("setting.set");
    let other = v.let_in("Operator", Some(company("b")));
    v.give(
        Holder::person(other.person),
        None,
        &[set.clone()],
        Reach::Vault,
    );
    // Only the Owner enrolls a cohort: the Setting is RISKY.
    let denied = refused(v.set(Some(other.key), keys::STEER_WORLDS, worlds()));
    assert_eq!(denied.word.as_str(), "setting.risky_needs_owner");
    let enrollment = v.set(None, keys::STEER_WORLDS, worlds());
    v.done_or_confirmed(enrollment, &set);
    let WorkloadRef { workload } = v.done_by(lead, verbs::WORKLOAD_PIN, &pin(), here);
    let keyed = (local(workload, 80), b"mine".to_vec());
    let first: OrderOutcome = v.done_by(lead, verbs::ORDER_PLACE, &keyed, here);
    // The other company places under the same key bytes, at its own place: an order of its own.
    let (operator, there) = (Some(other.key), company("b"));
    let WorkloadRef { workload: pinned } = v.done_by(operator, verbs::WORKLOAD_PIN, &pin(), there);
    let same_key = (local(pinned, 80), keyed.1.clone());
    let theirs: OrderOutcome = v.done_by(operator, verbs::ORDER_PLACE, &same_key, there);
    assert_ne!(theirs.order, first.order);
    // Enrolled, an order never steered reads exactly as before (its level is the initial Middle): no word is added
    // and no side row is written for it.
    let initial: OrderFound = v.done_by(lead, verbs::ORDER_BY_KEY, &keyed.1, here);
    let open = OrderState::Open {
        blocked: Vec::new(),
        earliest: None,
    };
    assert_eq!(initial.unwrap().state.state, open);
    // The lead's member preset does not carry the power: it is granted on its own.
    let hold = steer("mine", Withdraw("needs review".into()));
    let denied = refused(v.call_as(&member.key, verbs::ORDER_STEER, &hold, here));
    assert_eq!(denied.word, core_grant::words::MISSING_POWER);
    v.give(
        Holder::person(member.person),
        Some(core_pack_api::decls::grant::roles::MEMBER),
        &[verbs::ORDER_STEER],
        Reach::At(here),
    );
    // Even with the power at that very place, another principal's same key names no order of theirs.
    let missing = refused(v.owner_answer(verbs::ORDER_STEER, &hold, here));
    assert_eq!(missing.word, words::NO_ORDER_UNDER_KEY);
    let outcome: SteerOutcome = v.done_by(lead, verbs::ORDER_STEER, &hold, here);
    assert_eq!(
        outcome,
        SteerOutcome {
            order: first.order,
            held: true,
            level: Middle
        }
    );
    // One side row at that place, with the reason; the order's own row is as it was placed.
    let rows: Vec<SteerRow> = v
        .stored_rows()
        .into_iter()
        .filter(|(key, _)| key.table == kinds::STEER)
        .map(|(_, r)| {
            assert_eq!(r.place, here);
            r.read_in_form().unwrap()
        })
        .collect();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].reason, "needs review");
    v.reopen();
    let report = v.tick_after(31_000);
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    let lead_state = |key: &RowKey| {
        key.table == kinds::ORDER_STATE && key.key.starts_with(&first.order.to_stored())
    };
    let states: Vec<OrderStateRow> = v
        .stored_rows()
        .into_iter()
        .filter(|(key, _)| lead_state(key))
        .map(|(_, row)| row.read_in_form().unwrap())
        .collect();
    v.reopen();
    // The hold survives a reopen and the placing pass: the pass records it, and nothing is placed.
    assert_eq!(states.len(), 1);
    assert!(has(&states[0].state, words::ORDER_HELD));
    assert!(has(&states[0].state, words::ORDER_STEER_MIDDLE));
    let found: OrderFound = v.done_by(lead, verbs::ORDER_BY_KEY, &keyed.1, here);
    let seen = found.unwrap();
    assert_eq!(seen.order, first.order);
    assert!(seen.placements.is_empty());
    assert!(has(&seen.state.state, words::ORDER_HELD));
    assert!(has(&seen.state.state, words::ORDER_STEER_MIDDLE));
    // The other company reads its own order under the same key, never steered, and nothing of the lead's: it lists
    // its own order alone and cannot read the lead's.
    let found: OrderFound = v.done_by(operator, verbs::ORDER_BY_KEY, &keyed.1, there);
    let seen_there = found.unwrap();
    assert_eq!(seen_there.order, theirs.order);
    assert!(!has(&seen_there.state.state, words::ORDER_HELD));
    assert!(!has(&seen_there.state.state, words::ORDER_STEER_MIDDLE));
    let listed: Vec<OrderListed> = v.done_by(operator, verbs::ORDER_LIST, &(), there);
    assert_eq!(
        listed.iter().map(|l| l.order).collect::<Vec<_>>(),
        [theirs.order]
    );
    let read = OrderRef { order: first.order };
    let hidden = refused(v.call_as(&other.key, verbs::ORDER_READ, &read, there));
    assert_eq!(hidden.word, words::NO_SUCH_ORDER);
    // Replaying the place changes nothing: it answers the order as it stands.
    let replay: OrderOutcome = v.done_by(lead, verbs::ORDER_PLACE, &keyed, here);
    assert_eq!(replay.state, seen.state.state);
    let release = steer("mine", Release(Low));
    let back: SteerOutcome = v.done_by(lead, verbs::ORDER_STEER, &release, here);
    assert_eq!(
        back,
        SteerOutcome {
            order: first.order,
            held: false,
            level: Low
        }
    );
    let list: Vec<OrderListed> = v.done_by(lead, verbs::ORDER_LIST, &(), here);
    assert_eq!(list.len(), 1);
    assert!(has(&list[0].state, words::ORDER_STEER_LOW));
    assert!(!has(&list[0].state, words::ORDER_HELD));
}

/// A steer and a placing pass call no port and no device: any call fails the test.
struct NoCalls;

impl CoreCalls for NoCalls {
    fn call_verb(&self, _: &Name, _: &[u8]) -> InnerCall {
        unreachable!()
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        unreachable!()
    }
    fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        panic!("no port or device in this fixture")
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        unreachable!()
    }
    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
        _: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        unreachable!()
    }
    fn memory(&self) -> &dyn core_pack_api::rows::memory::MemoryCalls {
        unreachable!()
    }
}

fn offer(machine: Id) -> Draft {
    offer_with(machine, vec![])
}

/// A home machine with one card, `gpu0`, which the job of key `by` holds while it runs.
fn one_card(machine: Id, by: Option<Id>) -> Draft {
    offer_with(machine, vec![gpu("gpu0", by)])
}

fn gpu(name: &str, by: Option<Id>) -> DeviceFacts {
    DeviceFacts {
        id: name.into(),
        kind: Name::new("gpu"),
        memory_mib: 24_000,
        features: vec![],
        held_by: by,
        busy_until: None,
    }
}

/// A pin whose request takes one whole card.
fn card_pin() -> WorkloadPin {
    let card = DeviceClaim {
        kind: Name::new("gpu"),
        count: 1,
        memory_mib: 1_000,
        features: vec![],
        sharing: Sharing::Exclusive,
    };
    let request = Request {
        threads: 1,
        devices: vec![card],
        ..Request::default()
    };
    WorkloadPin { request, ..pin() }
}

fn offer_with(machine: Id, devices: Vec<DeviceFacts>) -> Draft {
    let facts = ScopeFacts {
        machine,
        scopes: vec![pin().scope_form],
        bounds: [scope_bounds::MINIMUM_CONTRACT, REQUIRE_DEFAULT].concat(),
        tools: vec![],
        warm: vec![],
        devices,
        threads_total: 16,
        threads_free: 16,
        memory_total_mib: 0,
        memory_free_mib: 0,
        disk_free_mib: 100,
        running: vec![],
        ended: vec![],
        ready: true,
        drained_since: None,
    };
    let offer = OfferRow {
        facts,
        execution: Name::new("on"),
        network: vec![],
        roles: vec![],
        accepts: Name::new("any"),
        keep_free: KeepFree::default(),
        drain_cleared_at: None,
        rented: None,
        seen_at: Moment(1),
    };
    Draft::in_form(
        RowKey::by_id(kinds::OFFER, machine),
        kinds::OFFER,
        company("home"),
        &offer,
    )
    .unwrap()
}

struct Local {
    store: Store,
    write: WriteHandle,
    at: u64,
    /// The value of `gpu.order.steer.worlds` in force for every call.
    worlds: Value,
    caps: BTreeMap<String, Value>,
    serial: u64,
}

impl Local {
    fn new() -> Self {
        let (store, write) = Store::open_in_memory();
        let mut local = Self {
            store,
            write,
            at: 1,
            worlds: worlds(),
            caps: BTreeMap::new(),
            serial: 0,
        };
        local.apply(Batch::new().put(offer(id("card")))).unwrap();
        local
    }

    fn apply(&mut self, batch: Batch) -> Result<(), Refusal> {
        self.serial += 1;
        let stamp = Stamp {
            who: id("writer"),
            when: Moment(self.at),
            basis: id(&self.serial.to_string()),
            machine: id("card"),
        };
        self.write
            .apply(Change::from_batch(batch, &stamp))
            .map(|_| ())
    }

    fn plan(&self, world: &str, verb: Name, args: &impl Serialize) -> Result<Answer, Refusal> {
        let actor = if verb == jobs::LOOP_PLACE {
            pack_holder(&PACK)
        } else {
            Holder::person(id("lead"))
        };
        let mut cx = ActContext {
            actor,
            for_whom: actor,
            place: company(world),
            at: Moment(self.at),
            act: id(&format!("act {}", self.serial)),
            settings: declaration()
                .keys
                .into_iter()
                .map(|k| (k.name, k.default))
                .collect(),
            scope: ScopeValue::nothing(actor.id, Moment(self.at)),
        };
        cx.settings.insert(keys::STEER_WORLDS, self.worlds.clone());
        cx.settings
            .insert(keys::CAPS, Value::Map(self.caps.clone()));
        let frame = ActInput {
            args: postcard::to_allocvec(args).unwrap(),
            ..ActInput::default()
        };
        body().call(
            &verb,
            &cx,
            &self.store.snapshot(),
            &frame.encode(),
            &NoCalls,
        )
    }

    fn run<T: DeserializeOwned>(&mut self, world: &str, verb: Name, args: &impl Serialize) -> T {
        let answer = self.plan(world, verb, args).unwrap();
        self.apply(answer.batch).unwrap();
        decode(&answer.output)
    }

    fn order(&mut self, world: &str, key: &str, ms: u64, edit: impl FnOnce(&mut PlaceArgs)) -> Id {
        let WorkloadRef { workload } = self.run(world, verbs::WORKLOAD_PIN, &pin());
        let mut args = local(workload, ms);
        edit(&mut args);
        let keyed = (args, key.as_bytes().to_vec());
        let result: OrderOutcome = self.run(world, verbs::ORDER_PLACE, &keyed);
        result.order
    }

    /// A single-card order bounded to `machine` for `ms`.
    fn card_order(&mut self, world: &str, key: &str, ms: u64, machine: Id) -> Id {
        self.gpu_order(world, key, ms, |args| args.limits.machines = vec![machine])
    }

    fn gpu_order(
        &mut self,
        world: &str,
        key: &str,
        ms: u64,
        edit: impl FnOnce(&mut PlaceArgs),
    ) -> Id {
        let WorkloadRef { workload } = self.run(world, verbs::WORKLOAD_PIN, &card_pin());
        let mut args = local(workload, ms);
        edit(&mut args);
        let result: OrderOutcome =
            self.run(world, verbs::ORDER_PLACE, &(args, key.as_bytes().to_vec()));
        result.order
    }

    fn read(&self, world: &str, order: Id) -> OrderSeen {
        decode(
            &self
                .plan(world, verbs::ORDER_READ, &OrderRef { order })
                .unwrap()
                .output,
        )
    }

    fn change(&mut self, key: &str, action: SteerAction) -> SteerOutcome {
        self.run("a", verbs::ORDER_STEER, &steer(key, action))
    }

    fn refuses(&self, key: &str, action: SteerAction, word: Name) {
        let refused = self
            .plan("a", verbs::ORDER_STEER, &steer(key, action))
            .unwrap_err();
        assert_eq!(refused.word, word);
    }

    /// Every stored row, by its key and version.
    fn stored(&self) -> Vec<(RowKey, Id)> {
        let snapshot = self.store.snapshot();
        let rows = snapshot
            .raw_rows()
            .map(|(key, row)| (key.clone(), row.version()));
        rows.collect()
    }

    fn pass(&self) -> Answer {
        self.plan("home", jobs::LOOP_PLACE, &()).unwrap()
    }

    /// The row a serving machine writes for attempt `n` of an order of company A, at the order's place.
    fn attempt(&mut self, order: Id, n: u16, phase: AttemptPhase, end: Option<End>) {
        let seen = self.read("a", order);
        let (_, placement) = seen.placements.into_iter().find(|(m, _)| *m == n).unwrap();
        let mut key = order.to_stored().to_vec();
        key.push(b'/');
        key.extend_from_slice(&n.to_be_bytes());
        let row = AttemptRow {
            phase,
            key: placement.key,
            machine: placement.machine,
            try_number: u32::from(n),
            cutoff_at: None,
            started_at: Moment(self.at),
            end,
            unconfirmed_since: None,
            launch_not_asked: false,
            lookup_erred_since: None,
            output_owed_since: None,
        };
        let key = RowKey::new(kinds::ATTEMPT, key);
        let draft = Draft::in_form(key, kinds::ATTEMPT, company("a"), &row).unwrap();
        self.apply(Batch::new().put(draft)).unwrap();
    }
}

fn placed(pass: &Answer) -> Vec<Id> {
    let report: PassReport = decode(&pass.output);
    assert!(report.launched.is_empty());
    report.placed.into_iter().map(|(id, _, _)| id).collect()
}

/// Two companies use the same caller keys on one card with unequal lengths. Enrolled, their waiting jobs are woven
/// by each company's cumulative reserved weight on the card (ms through the candidate), smaller first; a lead's
/// levels reorder only its own company's jobs; jobs with no finite single-card bound follow their finite peers.
fn weighted_rank() {
    let mut f = Local::new();
    let unknown = f.order("a", "unknown", 1, |o| o.cutoff_ms = None);
    let any = f.order("b", "any", 1, |o| o.limits.machines.clear());
    f.at = 2;
    let a = f.order("a", "first", 9, |_| {});
    f.at = 3;
    let b = f.order("b", "first", 5, |_| {});
    f.at = 4;
    let short = f.order("a", "short", 3, |_| {});
    f.at = 5;
    let next = f.order("b", "next", 7, |_| {});
    assert_ne!(a, b);
    // Before priority: A's weights are 9 and 12, B's 5 and 12; the tie at 12 goes to the older order.
    assert_eq!(&placed(&f.pass())[..4], &[b, a, short, next]);
    f.change("unknown", Priority(Critical));
    let early = f.change("short", Priority(High));
    assert_eq!(early.order, short);
    // Off for every order with no enrollment: RANK as it is, levels change nothing.
    f.worlds = Value::List(vec![]);
    let mut missing = [unknown, any];
    missing.sort();
    let mut baseline = missing.to_vec();
    baseline.extend([a, b, short, next]);
    assert_eq!(placed(&f.pass()), baseline);
    f.worlds = worlds();
    // A within itself: 3, then 12; B keeps 5 and 12. The equal 12s still go to the older order, not the level,
    // and the Critical order with no finite bound buys no place among the finite ones.
    let mut expected = vec![short, b, a, next];
    expected.extend(missing);
    let pass = f.pass();
    assert_eq!(placed(&pass), expected);
    f.apply(pass.batch).unwrap();
    let seen = f.read("a", short);
    let decision = &seen.placements[0].1.ranked;
    assert_eq!(decision.pick, short.to_hex());
    // The choice keeps the default rule's words over its own company's part of the woven line and says the weave in
    // its reason. No order of the other company is named in what either lead reads.
    let part = |company: [Id; 3]| -> Vec<String> {
        let mine = expected.iter().filter(|id| company.contains(id));
        mine.map(Id::to_hex).collect()
    };
    assert_eq!(decision.options, part([short, a, unknown]));
    let shown = format!("{seen:?}");
    assert!(
        [b, next, any]
            .iter()
            .all(|other| !shown.contains(&other.to_hex())),
        "{shown}"
    );
    let theirs = f.read("b", b);
    assert_eq!(theirs.placements[0].1.ranked.options, part([b, next, any]));
    let shown = format!("{theirs:?}");
    assert!(
        [a, short, unknown]
            .iter()
            .all(|other| !shown.contains(&other.to_hex())),
        "{shown}"
    );
    let why = &decision.why;
    assert!(why.starts_with(rank::RANK_RULE), "{why}");
    let weave = "gpu.order.steer company_weight_then_level@1";
    assert!(why.contains(weave), "{why}");
    assert!(why.contains("(3 ms)") && why.contains("High"), "{why}");
    // No duplicate placement.
    assert!(placed(&f.pass()).is_empty());
}

/// The Owner's enrollment reads as a list of world ids in hex (as texts, in any case or spacing, or as names) or as a
/// map from a world id to `true` or to a label. A world mapped to `false`, or not named at all, is in no cohort: the
/// default RANK orders its jobs.
fn enrollment_encodings() {
    let (a, b) = (id("a").to_hex(), id("b").to_hex());
    let name = |hex: &String| Value::Name(Name::parse(hex).unwrap());
    let map = |on: [Value; 2]| {
        Value::Map(BTreeMap::from([
            (a.clone(), on[0].clone()),
            (b.clone(), on[1].clone()),
        ]))
    };
    let label = |text: &str| Value::Text(text.into());
    let woven = [
        Value::List(vec![
            Value::Text(a.to_uppercase()),
            Value::Text(format!(" {b} ")),
        ]),
        Value::List(vec![name(&a), name(&b)]),
        map([Value::Bool(true), Value::Bool(true)]),
        map([label("Company A"), label("Company B")]),
    ];
    let ranked = [
        Value::List(vec![]),
        Value::Map(BTreeMap::new()),
        map([Value::Bool(false), Value::Bool(false)]),
        Value::List(vec![Value::Text(id("c").to_hex())]),
    ];
    let cases = woven.into_iter().map(|w| (w, true));
    for (worlds, weave) in cases.chain(ranked.into_iter().map(|w| (w, false))) {
        let mut f = Local::new();
        f.worlds = worlds.clone();
        let long = f.order("a", "long", 9, |_| {});
        f.at = 2;
        let short = f.order("b", "short", 1, |_| {});
        let expected = if weave { [short, long] } else { [long, short] };
        assert_eq!(placed(&f.pass()), expected, "{worlds:?}");
    }
}

/// No world enrolled (the default): the default RANK orders the jobs, each placement keeps the default rule's
/// decision as before, and an order that was never steered reads as before.
fn baseline_ranking_off() {
    let mut f = Local::new();
    f.worlds = Value::List(vec![]);
    let a = f.order("a", "same", 9, |_| {});
    f.at = 2;
    let b = f.order("b", "same", 1, |_| {});
    let fresh = OrderState::Open {
        blocked: vec![],
        earliest: None,
    };
    assert_eq!(f.read("b", b).state.state, fresh);
    // A level is the lead's to set, and it shows, but outside a cohort it reorders nothing.
    f.change("same", Priority(Low));
    assert!(has(&f.read("a", a).state.state, words::ORDER_STEER_LOW));
    let pass = f.pass();
    assert_eq!(placed(&pass), [a, b]);
    f.apply(pass.batch).unwrap();
    assert_eq!(
        f.read("a", a).placements[0].1.ranked,
        rank::rank_decision(&[a, b], 0, 8)
    );
    // Enrolled, the same two would be woven by weight: B's 1 ms before A's 9.
    let mut g = Local::new();
    let a = g.order("a", "same", 9, |_| {});
    g.at = 2;
    let b = g.order("b", "same", 1, |_| {});
    assert_eq!(placed(&g.pass()), [b, a]);
}

/// Equal weights tie on the older order, then the id: a level never breaks a tie with another company. A running
/// job counts in its company's weight on its card, so a Critical job cannot pass the other company's share.
fn equal_and_running() {
    let mut f = Local::new();
    let a = f.order("a", "tie", 50, |_| {});
    let b = f.order("b", "tie", 50, |_| {});
    f.change("tie", Priority(Critical));
    assert_eq!(placed(&f.pass()), [a.min(b), a.max(b)]);
    let mut f = Local::new();
    let running = f.order("a", "running", 10, |_| {});
    let first = f.pass();
    assert_eq!(placed(&first), [running]);
    f.apply(first.batch).unwrap();
    let short = f.order("a", "short", 1, |_| {});
    let other = f.order("b", "other", 9, |_| {});
    f.change("short", Priority(Critical));
    // B's 9 comes before A's 10 + 1, even though A's new job is Critical.
    assert_eq!(placed(&f.pass()), [other, short]);
    // A higher class is still served first, whatever the weights.
    let prior = f.order("a", "class", 30, |o| o.class = OrderClass::Interactive);
    assert_eq!(placed(&f.pass()), [prior, other, short]);
}

/// One card that one job holds at a time: each pass starts the job the weave puts first, and the others wait on the
/// busy card with their reasons and levels. A started job counts in its company's weight on the card.
fn one_card_in_turn() {
    let mut f = Local::new();
    let machine = id("one card");
    f.apply(Batch::new().put(one_card(machine, None))).unwrap();
    let long = f.card_order("a", "long", 30, machine);
    f.at = 2;
    let other = f.card_order("b", "other", 20, machine);
    f.at = 3;
    let short = f.card_order("a", "short", 10, machine);
    f.change("short", Priority(Critical));
    // A's own line is 10 (its Critical job), then 40; B's is 20.
    let first = f.pass();
    assert_eq!(placed(&first), [short]);
    f.apply(first.batch).unwrap();
    for (world, waits) in [("b", other), ("a", long)] {
        let seen = f.read(world, waits);
        assert!(has(&seen.state.state, words::DEVICE_BUSY), "{seen:?}");
        assert!(seen.placements.is_empty());
    }
    // While its job holds the card nothing starts there.
    let key = f.read("a", short).placements[0].1.key;
    f.apply(Batch::new().put(one_card(machine, Some(key))))
        .unwrap();
    assert!(placed(&f.pass()).is_empty());
    // The card free again, B's 20 comes before A's 10 + 30, and then A's.
    f.apply(Batch::new().put(one_card(machine, None))).unwrap();
    let second = f.pass();
    assert_eq!(placed(&second), [other]);
    f.apply(second.batch).unwrap();
    assert_eq!(placed(&f.pass()), [long]);
}

/// Each card keeps its own weights: A's running job on the first card counts there only.
fn independent_cards() {
    let mut f = Local::new();
    let second = id("second");
    f.apply(Batch::new().put(offer(second))).unwrap();
    f.order("a", "running", 30, |_| {});
    f.apply(f.pass().batch).unwrap();
    let a2 = f.order("a", "other", 2, |o| o.limits.machines = vec![second]);
    let b2 = f.order("b", "other", 4, |o| o.limits.machines = vec![second]);
    let a1 = f.order("a", "first", 1, |_| {});
    let b1 = f.order("b", "first", 10, |_| {});
    let jobs = placed(&f.pass());
    assert_eq!(jobs.len(), 4);
    let position = |job| jobs.iter().position(|id| *id == job).unwrap();
    assert!(position(b1) < position(a1));
    assert!(position(a2) < position(b2));
}

/// A level orders the checks, never the eligibility: a Critical job that does not fit is skipped, the next job
/// that fits starts, and the skipped one waits with its reasons and its level.
fn priority_does_not_authorise_a_start() {
    let mut f = Local::new();
    let ready = f.order("a", "ready", 10, |_| {});
    let blocked = f.order("a", "blocked", 1, |o| {
        o.wishes.warm.push(WarmInput {
            name: "required".into(),
            is_cache: false,
        });
    });
    f.change("blocked", Priority(Critical));
    let pass = f.pass();
    assert_eq!(placed(&pass), [ready]);
    f.apply(pass.batch).unwrap();
    let seen = f.read("a", blocked);
    assert!(seen.placements.is_empty());
    assert!(has(&seen.state.state, words::WARM_INPUT_ABSENT));
    assert!(has(&seen.state.state, words::ORDER_STEER_CRITICAL));
}

/// A held order is set aside: it is placed nowhere, counts in no company's weight and holds no capacity, so its
/// company's next job is woven as if it were not there. Released, it waits again under its same id.
fn held_takes_no_share() {
    let mut f = Local::new();
    let big = f.order("a", "big", 100, |_| {});
    f.at = 2;
    let small = f.order("a", "small", 5, |_| {});
    f.at = 3;
    let other = f.order("b", "other", 10, |_| {});
    // Unheld, A's 100 and 105 come after B's 10.
    assert_eq!(placed(&f.pass()), [other, big, small]);
    f.change("big", Withdraw("waits for its data".into()));
    let pass = f.pass();
    assert_eq!(placed(&pass), [small, other]);
    f.apply(pass.batch).unwrap();
    let seen = f.read("a", big);
    assert!(seen.placements.is_empty());
    assert!(has(&seen.state.state, words::ORDER_HELD));
    assert!(has(&seen.state.state, words::ORDER_STEER_MIDDLE));
    let back = f.change("big", Release(Middle));
    assert_eq!(
        back,
        SteerOutcome {
            order: big,
            held: false,
            level: Middle
        }
    );
    assert_eq!(placed(&f.pass()), [big]);
}

/// Same key bytes in two companies name two orders; refusals for an unknown or another's key, bad shapes and the
/// wrong action for a held or unheld order. A steer and a pass made from one read never both land: the later batch
/// is refused whole. A hold frees no `after` dependent; a release keeps the same id, the frozen row and its age.
fn hold_and_crossing() {
    let mut f = Local::new();
    let a = f.order("a", "same", 5, |_| {});
    let before = f.read("a", a);
    assert!(!has(&before.state.state, words::ORDER_STEER_MIDDLE));
    assert!(f.store.snapshot().scan(&kinds::STEER, &[]).is_empty());
    let child = f.order("a", "child", 1, |o| o.after = Some(a));
    let b = f.order("b", "same", 20, |_| {});
    let outside = f.plan("b", verbs::ORDER_READ, &OrderRef { order: a });
    assert_eq!(outside.unwrap_err().word, words::NO_SUCH_ORDER);
    let other = f.plan("b", verbs::ORDER_STEER, &steer("child", Priority(High)));
    assert_eq!(other.unwrap_err().word, words::NO_ORDER_UNDER_KEY);
    f.refuses("missing", Priority(High), words::NO_ORDER_UNDER_KEY);
    f.refuses("", Priority(High), words::INPUT_UNREADABLE);
    f.refuses("same", Withdraw(" ".into()), words::INPUT_UNREADABLE);
    f.refuses("same", Release(Middle), words::ORDER_NOT_HELD);
    let trailing = (steer("same", Priority(High)), 7u8);
    let bad = f.plan("a", verbs::ORDER_STEER, &trailing).unwrap_err();
    assert_eq!(bad.word, words::INPUT_UNREADABLE);

    let stale_priority = f
        .plan("a", verbs::ORDER_STEER, &steer("same", Priority(Critical)))
        .unwrap();
    let stale = f.pass();
    assert_eq!(placed(&stale), [a, b]);
    let held = f.change("same", Withdraw("review".into()));
    assert_eq!(held.order, a);
    assert!(f.apply(stale_priority.batch).is_err());
    assert!(f.apply(stale.batch).is_err());
    assert!(f.read("b", b).placements.is_empty());
    assert!(f.read("a", a).placements.is_empty());
    f.refuses("same", Priority(Critical), words::ORDER_HELD);
    f.refuses("same", Withdraw("again".into()), words::ORDER_HELD);
    let pass = f.pass();
    assert_eq!(placed(&pass), [b]);
    f.apply(pass.batch).unwrap();
    let after = f.read("a", child);
    assert!(has(&after.state.state, words::AFTER_ORDER));
    assert!(after.placements.is_empty());
    f.at = 100;
    let back = f.change("same", Release(High));
    assert_eq!(
        back,
        SteerOutcome {
            order: a,
            held: false,
            level: High
        }
    );
    let seen = f.read("a", a);
    assert_eq!(seen.row, before.row);
    assert_eq!(seen.row.placed_at, Moment(1));
    assert!(has(&seen.state.state, words::ORDER_STEER_HIGH));
    let stale = f
        .plan(
            "a",
            verbs::ORDER_STEER,
            &steer("same", Withdraw("late".into())),
        )
        .unwrap();
    let pass = f.pass();
    assert_eq!(placed(&pass), [a]);
    f.apply(pass.batch).unwrap();
    assert!(f.apply(stale.batch).is_err());
    f.refuses("same", Priority(Critical), words::ORDER_CLAIMED);
    assert_eq!(f.read("a", a).placements.len(), 1);
    // Placed is not done: the dependent still waits, and nothing is placed twice.
    assert!(placed(&f.pass()).is_empty());
    assert!(has(&f.read("a", child).state.state, words::AFTER_ORDER));
    let rows = f.store.snapshot().scan(&kinds::STEER, &[]);
    assert_eq!(rows.len(), 1);
    let kept: SteerRow = rows[0].1.read_in_form().unwrap();
    assert!(!kept.held);
}

/// Both writes compare the revision they read, not mere presence: a side row changed under its same key makes a
/// pass made before it stale, and a state a pass rewrote makes a steer made before it stale. Neither lands any part.
fn revisions_protect_both_writes() {
    let mut f = Local::new();
    let id = f.order("a", "rev", 3, |_| {});
    f.change("rev", Priority(High));
    let pass = f.pass();
    assert_eq!(placed(&pass), [id]);
    f.change("rev", Priority(Low));
    let stored = f.stored();
    assert!(f.apply(pass.batch).is_err());
    assert_eq!(f.stored(), stored, "a stale pass writes no part of itself");
    assert!(f.read("a", id).placements.is_empty());
    let critical = steer("rev", Priority(Critical));
    let late = f.plan("a", verbs::ORDER_STEER, &critical).unwrap();
    f.apply(f.pass().batch).unwrap();
    let stored = f.stored();
    assert!(f.apply(late.batch).is_err());
    assert_eq!(f.stored(), stored, "a stale steer writes no part of itself");
    let rows = f.store.snapshot().scan(&kinds::STEER, &[]);
    let kept: SteerRow = rows[0].1.read_in_form().unwrap();
    assert_eq!(kept.level, Low);
    assert_eq!(f.read("a", id).placements.len(), 1);
}

/// Only an order that waits for placement is steered: a placement no machine took yet, an attempt that runs or
/// stops, and a cancel asked while it runs each refuse as claimed, and nothing is written.
fn claims_and_stops() {
    let mut f = Local::new();
    let order = f.order("a", "run", 5, |_| {});
    f.apply(f.pass().batch).unwrap();
    f.refuses("run", Priority(High), words::ORDER_CLAIMED);
    f.attempt(order, 1, AttemptPhase::Running, None);
    f.refuses("run", Withdraw("late".into()), words::ORDER_CLAIMED);
    f.attempt(order, 1, AttemptPhase::Stopping, None);
    f.refuses("run", Priority(Low), words::ORDER_CLAIMED);
    let cancel = CancelArgs {
        order,
        key: None,
        why: words::STOPPED,
    };
    let _: OrderOutcome = f.run("a", verbs::ORDER_CANCEL, &cancel);
    assert_eq!(f.read("a", order).state.state, OrderState::Placed { n: 1 });
    f.refuses("run", Withdraw("stop".into()), words::ORDER_CLAIMED);
    assert!(f.store.snapshot().scan(&kinds::STEER, &[]).is_empty());
}

/// An attempt whose end is not confirmed keeps its order claimed.
fn unconfirmed_is_not_waiting() {
    let mut f = Local::new();
    let order = f.order("a", "claimed", 5, |_| {});
    f.apply(f.pass().batch).unwrap();
    // No serving machine takes the placement. The placing loop marks the attempt,
    // then reopens the state for an answer, not for another placement.
    f.at = 100_000;
    f.apply(f.pass().batch).unwrap();
    f.apply(f.pass().batch).unwrap();
    let seen = f.read("a", order);
    assert!(has(&seen.state.state, words::ATTEMPT_UNCONFIRMED));
    f.refuses("claimed", Withdraw("late".into()), words::ORDER_CLAIMED);
    assert!(f.store.snapshot().scan(&kinds::STEER, &[]).is_empty());
}

/// An attempt that ended (its machine never started it) leaves a retry waiting under the same id: steerable again.
/// Held past its retry wait it is skipped; released, its next attempt is placed under its same id, with its row,
/// its age and its wait as they were.
fn retry_set_aside_and_returned() {
    let mut f = Local::new();
    // Its `Until` passes after its first attempt: as for any order, that gives up no retry, held or not.
    let order = f.order("a", "again", 5, |o| o.wait = Wait::Until(Moment(8)));
    f.apply(f.pass().batch).unwrap();
    let end = End {
        cause: words::NEVER_STARTED,
        occupied_ms: 0,
        exit: None,
        checkpoint: None,
    };
    f.attempt(order, 1, AttemptPhase::Ended, Some(end));
    f.at = 10;
    f.apply(f.pass().batch).unwrap();
    let before = f.read("a", order);
    let wait = before.state.retry_not_before.expect("a retry waits");
    assert!(has(&before.state.state, words::RETRY_NOT_BEFORE));
    let held = f.change("again", Withdraw("hold the retry".into()));
    assert_eq!(
        held,
        SteerOutcome {
            order,
            held: true,
            level: Middle
        }
    );
    f.at = wait.0 + 1;
    let pass = f.pass();
    assert!(placed(&pass).is_empty());
    f.apply(pass.batch).unwrap();
    let skipped = f.read("a", order);
    assert_eq!(skipped.state.retry_not_before, Some(wait));
    assert!(has(&skipped.state.state, words::ORDER_HELD));
    f.change("again", Release(Middle));
    let pass = f.pass();
    assert_eq!(placed(&pass), [order]);
    f.apply(pass.batch).unwrap();
    let after = f.read("a", order);
    assert_eq!(after.placements.len(), 2);
    assert_eq!(after.row, before.row);
    assert_eq!(after.state.state, OrderState::Placed { n: 2 });
}

/// A hold masks neither a cancel nor expiry; an order that may rent is no home job.
fn terminal_wins() {
    let mut f = Local::new();
    let expires = f.order("a", "expires", 5, |o| o.wait = Wait::Until(Moment(5)));
    let order = f.order("a", "cancel", 6, |_| {});
    f.order("a", "paid", 7, |o| o.rent_from = Some(id("line")));
    f.refuses("paid", Priority(Low), words::ORDER_NOT_LOCAL);
    f.change("expires", Withdraw("later".into()));
    f.change("cancel", Withdraw("not yet".into()));
    let cancel = CancelArgs {
        order,
        key: None,
        why: words::STOPPED,
    };
    let _: OrderOutcome = f.run("a", verbs::ORDER_CANCEL, &cancel);
    f.refuses("cancel", Release(High), words::ORDER_CLOSED);
    f.at = 5;
    f.refuses("expires", Release(High), words::WAIT_OVER);
    f.apply(f.pass().batch).unwrap();
    assert_eq!(f.read("a", order).state.state, OrderState::Cancelled);
    let expired = OrderState::GivenUp {
        why: words::WAIT_OVER,
    };
    assert_eq!(f.read("a", expires).state.state, expired);
}

/// Blocked jobs (`after`, missing warm input, J3 `LANE_CLOSED`, or a blocked higher-class job) never consume their
/// company's share or starve a ready peer behind another company's heavier job.
fn blocked_jobs_take_no_share() {
    // 1. An `after`-blocked job on an exclusive card cannot steal share from its company's ready job.
    let mut f = Local::new();
    let machine = id("one card");
    f.apply(Batch::new().put(one_card(machine, None))).unwrap();
    let parent = f.card_order("a", "parent", 50, machine);
    f.change("parent", Withdraw("waiting".into()));
    let WorkloadRef { workload } = f.run("a", verbs::WORKLOAD_PIN, &card_pin());
    let mut dep = local(workload, 200);
    dep.limits.machines = vec![machine];
    dep.after = Some(parent);
    let dep_res: OrderOutcome = f.run("a", verbs::ORDER_PLACE, &(dep, b"dep".to_vec()));
    let dep_id = dep_res.order;
    f.change("dep", Priority(Critical));
    f.at = 2;
    let ready_a = f.card_order("a", "ready", 40, machine);
    let ready_b = f.card_order("b", "other", 60, machine);
    let pass = f.pass();
    assert_eq!(placed(&pass), [ready_a]);
    f.apply(pass.batch).unwrap();
    let dep_seen = f.read("a", dep_id);
    assert!(has(&dep_seen.state.state, words::AFTER_ORDER));
    assert!(has(&dep_seen.state.state, words::ORDER_STEER_CRITICAL));
    assert!(has(&f.read("b", ready_b).state.state, words::DEVICE_BUSY));

    // 2. A J3 lane-closed order (even Critical) is skipped without charging share, letting its company's ready job win.
    let mut f = Local::new();
    let machine = id("j3 card");
    f.apply(Batch::new().put(one_card(machine, None))).unwrap();
    let WorkloadRef { workload } = f.run("a", verbs::WORKLOAD_PIN, &card_pin());
    let mut j3 = local(workload, 300);
    j3.limits.machines = vec![machine];
    j3.wishes.role = "train".into();
    let j3_res: OrderOutcome = f.run("a", verbs::ORDER_PLACE, &(j3, b"j3".to_vec()));
    let j3_id = j3_res.order;
    f.change("j3", Priority(Critical));
    let ready_a = f.card_order("a", "ready", 25, machine);
    let ready_b = f.card_order("b", "other", 50, machine);
    let pass = f.pass();
    assert_eq!(placed(&pass), [ready_a]);
    f.apply(pass.batch).unwrap();
    let j3_seen = f.read("a", j3_id);
    assert!(has(&j3_seen.state.state, words::LANE_CLOSED));
    assert!(has(&j3_seen.state.state, words::ORDER_STEER_CRITICAL));
    assert!(has(&f.read("b", ready_b).state.state, words::DEVICE_BUSY));

    // 3. A blocked Interactive job does not poison its company's Normal share.
    let mut f = Local::new();
    let machine = id("class card");
    f.apply(Batch::new().put(one_card(machine, None))).unwrap();
    let WorkloadRef { workload } = f.run("a", verbs::WORKLOAD_PIN, &card_pin());
    let mut inter = local(workload, 500);
    inter.limits.machines = vec![machine];
    inter.class = OrderClass::Interactive;
    inter.wishes.warm.push(WarmInput {
        name: "missing".into(),
        is_cache: false,
    });
    let inter_res: OrderOutcome = f.run("a", verbs::ORDER_PLACE, &(inter, b"inter".to_vec()));
    let ready_a = f.card_order("a", "norm", 20, machine);
    let ready_b = f.card_order("b", "norm", 40, machine);
    let pass = f.pass();
    assert_eq!(placed(&pass), [ready_a]);
    f.apply(pass.batch).unwrap();
    assert!(has(
        &f.read("a", inter_res.order).state.state,
        words::WARM_INPUT_ABSENT
    ));
    assert!(has(&f.read("b", ready_b).state.state, words::DEVICE_BUSY));
}

/// Direct placement/attempt injection and uncertain attempt markers all refuse steering and trigger CAS refusal.
fn uncertain_and_direct_placement_cas() {
    let mut f = Local::new();
    let order = f.order("a", "direct", 10, |_| {});
    let planned_steer = f
        .plan(
            "a",
            verbs::ORDER_STEER,
            &steer("direct", Withdraw("race".into())),
        )
        .unwrap();
    // Inject a placement row directly (before ORDER_STATE changes): both stale steer and fresh steer must fail.
    let mut key = order.to_stored().to_vec();
    key.push(b'/');
    key.extend_from_slice(&1u16.to_be_bytes());
    let placement = PlacementRow {
        machine: id("card"),
        devices: vec![],
        box_id: None,
        hold: None,
        key: id("attempt-key"),
        ranked: rank::rank_decision(&[order], 0, 8),
        placed: Decision {
            options: vec![id("card").to_hex()],
            pick: id("card").to_hex(),
            by: DECIDED_BY_DEFAULT,
            why: "test".into(),
        },
        at: Moment(f.at),
    };
    let draft = Draft::in_form(
        RowKey::new(kinds::PLACEMENT, key.clone()),
        kinds::PLACEMENT,
        company("a"),
        &placement,
    )
    .unwrap();
    f.apply(Batch::new().put(draft)).unwrap();
    let snapshot_before = f.stored();
    assert!(f.apply(planned_steer.batch).is_err());
    assert_eq!(f.stored(), snapshot_before);
    f.refuses("direct", Priority(Critical), words::ORDER_CLAIMED);

    // An attempt carrying uncertainty flags (`lookup_erred_since` / `unconfirmed_since`) also refuses as claimed.
    let uncertain = AttemptRow {
        phase: AttemptPhase::Ended,
        key: placement.key,
        machine: placement.machine,
        try_number: 1,
        cutoff_at: None,
        started_at: Moment(1),
        end: Some(End {
            cause: words::NEVER_STARTED,
            occupied_ms: 0,
            exit: None,
            checkpoint: None,
        }),
        unconfirmed_since: Some(Moment(2)),
        launch_not_asked: false,
        lookup_erred_since: None,
        output_owed_since: None,
    };
    let draft = Draft::in_form(
        RowKey::new(kinds::ATTEMPT, key),
        kinds::ATTEMPT,
        company("a"),
        &uncertain,
    )
    .unwrap();
    f.apply(Batch::new().put(draft)).unwrap();
    f.refuses("direct", Priority(High), words::ORDER_CLAIMED);
}

/// A multi-device machine keeps independent shares per pinned device card.
fn multi_device_cards_keep_separate_shares() {
    let mut f = Local::new();
    let machine = id("dual");
    f.apply(Batch::new().put(offer_with(
        machine,
        vec![gpu("gpu0", None), gpu("gpu1", None)],
    )))
    .unwrap();
    let pin_dev = |f: &mut Local, world: &str, key: &str, ms: u64, gpu: &str| {
        f.gpu_order(world, key, ms, |args| {
            args.limits.machines = vec![machine];
            args.limits.devices = vec![gpu.into()];
        })
    };
    // Company A has a running 100ms order on gpu0.
    let run_a0 = pin_dev(&mut f, "a", "run0", 100, "gpu0");
    let first = f.pass();
    assert_eq!(placed(&first), [run_a0]);
    f.apply(first.batch).unwrap();
    // Now gpu0 is free again in the offer, while run_a0 still counts against A on gpu0 only.
    let a0 = pin_dev(&mut f, "a", "a0", 5, "gpu0");
    let b0 = pin_dev(&mut f, "b", "b0", 50, "gpu0");
    let a1 = pin_dev(&mut f, "a", "a1", 5, "gpu1");
    let b1 = pin_dev(&mut f, "b", "b1", 50, "gpu1");
    let pass = f.pass();
    let order = placed(&pass);
    // On gpu0, B's 50ms beats A's 100 + 5 = 105ms; on gpu1, A's 5ms beats B's 50ms!
    assert!(order.contains(&b0) && !order.contains(&a0));
    assert!(order.contains(&a1) && !order.contains(&b1));
}

/// Omission of a device limit cannot avoid a lighter peer on the physical card.
fn unpinned_competes_on_the_card_it_would_take() {
    for busy in [true, false] {
        let mut f = Local::new();
        let cards = vec![gpu("gpu0", None), gpu("gpu1", busy.then(|| id("busy")))];
        f.apply(Batch::new().put(offer_with(id("card"), cards)))
            .unwrap();
        let long = f.gpu_order("a", "any", 100, |_| {});
        f.at = 2;
        let short = f.gpu_order("b", "first", 5, |o| o.limits.devices.push("gpu0".into()));
        let mut expected = vec![short];
        if !busy {
            // Once gpu0 is taken, the unpinned job must compete again, now on gpu1.
            f.at = 3;
            expected.push(f.gpu_order("b", "second", 10, |o| o.limits.devices.push("gpu1".into())));
        }
        let pass = f.pass();
        assert_eq!(placed(&pass), expected);
        f.apply(pass.batch).unwrap();
        assert_eq!(f.read("b", short).placements[0].1.devices, ["gpu0"]);
        assert!(has(&f.read("a", long).state.state, words::DEVICE_BUSY));
    }
}

/// A blocked A1 in [A1, U, A2] does not lend its position to A2.
fn ordinary_keeps_its_turn() {
    for reason in [
        words::AFTER_ORDER,
        words::WARM_INPUT_ABSENT,
        words::LANE_CLOSED,
    ] {
        let mut f = Local::new();
        f.worlds = Value::List(vec![Value::Text(id("a").to_hex())]);
        f.apply(Batch::new().put(one_card(id("card"), None)))
            .unwrap();
        let parent = f.gpu_order("a", "parent", 50, |_| {});
        f.change("parent", Withdraw("review".into()));
        f.at = 2;
        let blocked = f.gpu_order("a", "a1", 10, |o| {
            if reason == words::AFTER_ORDER {
                o.after = Some(parent);
            } else if reason == words::WARM_INPUT_ABSENT {
                o.wishes.warm.push(WarmInput {
                    name: "data".into(),
                    is_cache: false,
                });
            } else {
                o.wishes.role = "train".into();
            }
        });
        f.at = 3;
        let ordinary = f.gpu_order("u", "ordinary", 10, |_| {});
        f.at = 4;
        let later = f.gpu_order("a", "a2", 10, |_| {});
        let pass = f.pass();
        assert_eq!(placed(&pass), [ordinary], "{reason}");
        f.apply(pass.batch).unwrap();
        assert!(has(&f.read("a", blocked).state.state, reason));
        assert!(has(&f.read("a", later).state.state, words::DEVICE_BUSY));
    }
}

fn ordinary_decision_is_scoped() {
    let mut f = Local::new();
    let ordinary = f.order("u", "first", 100, |_| {});
    f.at = 2;
    let peer = f.order("a", "other", 5, |_| {});
    let pass = f.pass();
    assert_eq!(placed(&pass), [ordinary, peer]);
    f.apply(pass.batch).unwrap();
    let seen = f.read("u", ordinary);
    let rank = &seen.placements[0].1.ranked;
    assert_eq!(rank.pick, ordinary.to_hex());
    assert_eq!(rank.options, [ordinary.to_hex()]);
    assert!(!format!("{seen:?}").contains(&peer.to_hex()));
    let rows = f
        .store
        .snapshot()
        .scan(&kinds::PLACEMENT, &ordinary.to_stored());
    let saved: PlacementRow = rows[0].1.read_in_form().unwrap();
    assert_eq!(saved.ranked, *rank);
}

/// Prior rank chooses between cards. A higher level elsewhere cannot claim the shared cap.
fn explanation_follows_card_slots() {
    let mut f = Local::new();
    let cards = vec![gpu("gpu0", None), gpu("gpu1", None)];
    f.apply(Batch::new().put(offer_with(id("card"), cards)))
        .unwrap();
    f.caps.insert("shared".into(), Value::Int(1));
    let on = |device: &str, o: &mut PlaceArgs| {
        o.limits.devices.push(device.into());
        o.limits.caps.push("shared".into());
    };
    let older = f.gpu_order("a", "x", 10, |o| on("gpu0", o));
    f.at = 2;
    let urgent = f.gpu_order("a", "y", 10, |o| on("gpu1", o));
    f.change("y", Priority(Critical));
    let pass = f.pass();
    assert_eq!(placed(&pass), [older]);
    f.apply(pass.batch).unwrap();
    let seen = f.read("a", older);
    let rank = &seen.placements[0].1.ranked;
    assert_eq!(rank.pick, older.to_hex());
    assert_eq!(rank.options, [older.to_hex(), urgent.to_hex()]);
    assert!(has(&f.read("a", urgent).state.state, words::CAP_FULL));
}

#[test]
fn company_order_steer() {
    unpinned_competes_on_the_card_it_would_take();
    ordinary_keeps_its_turn();
    ordinary_decision_is_scoped();
    explanation_follows_card_slots();
    grant_and_reopen();
    weighted_rank();
    enrollment_encodings();
    baseline_ranking_off();
    equal_and_running();
    one_card_in_turn();
    independent_cards();
    priority_does_not_authorise_a_start();
    held_takes_no_share();
    blocked_jobs_take_no_share();
    hold_and_crossing();
    revisions_protect_both_writes();
    uncertain_and_direct_placement_cas();
    multi_device_cards_keep_separate_shares();
    claims_and_stops();
    unconfirmed_is_not_waiting();
    retry_set_aside_and_returned();
    terminal_wins();
}
