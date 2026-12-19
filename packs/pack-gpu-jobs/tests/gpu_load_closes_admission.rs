//! End-to-end integration tests for GPU load admission closing and reopening.

use core_gate::core_body::part_a::setting::{CLEAR as SETTING_CLEAR, SET as SETTING_SET, Slot};
use core_grant::{Reach, setting_key_power};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::decls::setting::{SettingPlace, Value};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome,
    HookPoint, Pin, Undo, VerbDecl, Version,
};
use pack_gpu_jobs::declaration::retry_entry;
use pack_gpu_jobs::fleet::admission::{self, READER_BOUND};
use pack_gpu_jobs::fleet::snapshot::{Capacity, Load, Sample, Stamp};
use pack_gpu_jobs::fleet::{self, REPORT};
use pack_gpu_jobs::forms::{
    AttemptPhase, CancelArgs, End, Limits, NETWORK_NONE, OrderClass, OrderOutcome, OrderRef,
    OrderSeen, OrderState, PassReport, PlaceArgs, REQUIRE_DEFAULT, Request, RunningHere,
    ScopeFacts, ScopeKey, ScopeLaunch, ScopeSignal, ScopeState, SlotAnswer, SlotAsk, Wait, Wishes,
    WorkloadPin, WorkloadRef, names as form,
};
use pack_gpu_jobs::{body, declaration, jobs, keys, ports, scope_bounds, verbs, words};
use proofs_host::{Build, Vault, decode, done};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

const SCOPE_PACK: &str = "adm-scope";
const DECIDER_PACK: &str = "adm-decider";
const SCOPE_FORM: Name = Name::new("adm-scope.form");

fn test_id(tag: &str) -> Id {
    Id::of(Purpose::new("gpu.test_admission_e2e"), &[tag.as_bytes()])
}

fn world() -> Place {
    Place::whole_world(test_id("world"))
}

fn vault_place() -> Place {
    core_vault::log::log_place()
}

#[derive(Clone, Default)]
struct MachineScopeState {
    machine_id: Option<Id>,
    with_reader: bool,
    warm: Vec<String>,
    memory_total_mib: u64,
    memory_free_mib: u64,
    running: Vec<RunningHere>,
    launches: Vec<(Id, Id)>, // (machine, attempt_key)
    stops: Vec<(Id, Id)>,
    signals: Vec<(Id, Id)>,
    states: BTreeMap<Id, ScopeState>,
}

#[derive(Clone, Default)]
struct SharedScope {
    inner: Arc<Mutex<SharedScopeInner>>,
}

#[derive(Default)]
struct SharedScopeInner {
    home_id: Option<Id>,
    node_id: Option<Id>,
    forced_machine: Option<Id>,
    by_machine: BTreeMap<Id, MachineScopeState>,
}

impl SharedScope {
    fn configure(&self, machine: Id, mem_mib: u64, with_reader: bool) {
        let mut g = self.inner.lock().unwrap();
        let entry = g.by_machine.entry(machine).or_default();
        entry.machine_id = Some(machine);
        entry.memory_total_mib = mem_mib;
        entry.memory_free_mib = mem_mib;
        entry.with_reader = with_reader;
    }

    fn set_ids(&self, home: Id, node: Id) {
        let mut g = self.inner.lock().unwrap();
        g.home_id = Some(home);
        g.node_id = Some(node);
    }

    fn set_reader(&self, machine: Id, with_reader: bool) {
        self.inner
            .lock()
            .unwrap()
            .by_machine
            .entry(machine)
            .or_default()
            .with_reader = with_reader;
    }

    fn set_warm(&self, machine: Id, warm: Vec<String>) {
        self.inner
            .lock()
            .unwrap()
            .by_machine
            .entry(machine)
            .or_default()
            .warm = warm;
    }

    fn set_free_mem(&self, machine: Id, free_mib: u64) {
        self.inner
            .lock()
            .unwrap()
            .by_machine
            .entry(machine)
            .or_default()
            .memory_free_mib = free_mib;
    }

    fn add_running(&self, machine: Id, key: Id, cutoff_at: Option<Moment>) {
        let mut g = self.inner.lock().unwrap();
        let entry = g.by_machine.entry(machine).or_default();
        entry.running.push(RunningHere { key, cutoff_at });
        entry.states.insert(key, ScopeState::Running { cutoff_at });
    }

    fn launches_on(&self, machine: Id) -> Vec<Id> {
        self.inner
            .lock()
            .unwrap()
            .by_machine
            .get(&machine)
            .map(|s| s.launches.iter().map(|(_, k)| *k).collect())
            .unwrap_or_default()
    }

    fn stops_on(&self, machine: Id) -> Vec<Id> {
        self.inner
            .lock()
            .unwrap()
            .by_machine
            .get(&machine)
            .map(|s| s.stops.iter().map(|(_, k)| *k).collect())
            .unwrap_or_default()
    }

    fn signals_on(&self, machine: Id) -> Vec<Id> {
        self.inner
            .lock()
            .unwrap()
            .by_machine
            .get(&machine)
            .map(|s| s.signals.iter().map(|(_, k)| *k).collect())
            .unwrap_or_default()
    }

    fn force_machine(&self, machine: Option<Id>) {
        self.inner.lock().unwrap().forced_machine = machine;
    }

    fn machine_for_actor(&self, actor: Holder) -> Id {
        let g = self.inner.lock().unwrap();
        let default = if actor.kind == core_pack_api::decls::grant::HolderKind::Machine {
            actor.id
        } else {
            g.home_id.expect("home id set")
        };
        g.forced_machine.unwrap_or(default)
    }
}

struct ScopeBody {
    decl: Declaration,
    shared: SharedScope,
}

fn scope_pack(shared: SharedScope) -> (Declaration, ScopeBody) {
    let entry = |s: &str| Name::parse(&format!("{SCOPE_PACK}.{s}")).unwrap();
    let fx = entry("rows");
    let mut d = Declaration::new(Name::new(SCOPE_PACK), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: fx.clone(),
        guarded: false,
    }];
    let read = |s: &str, op: Name, req: Name, ans: Name| {
        VerbDecl::read(entry(s), req, ans).filling(ports::SCOPE, op)
    };
    let write = |s: &str, op: Name, req: Name| {
        VerbDecl::write(
            entry(s),
            req,
            form::SCOPE_STATE,
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
            std::slice::from_ref(&fx),
        )
        .filling(ports::SCOPE, op)
    };
    d.verbs = vec![
        read(
            "describe",
            ports::SCOPE_DESCRIBE,
            form::NOTHING,
            form::SCOPE_FACTS,
        ),
        write("launch", ports::SCOPE_LAUNCH, form::SCOPE_LAUNCH),
        write("stop", ports::SCOPE_STOP, form::SCOPE_KEY),
        read(
            "look_up",
            ports::SCOPE_LOOK_UP,
            form::SCOPE_KEY,
            form::SCOPE_STATE,
        ),
        read(
            "output",
            ports::SCOPE_OUTPUT,
            form::SCOPE_OUTPUT_ASK,
            form::SCOPE_OUTPUT_BYTES,
        ),
        write("signal", ports::SCOPE_SIGNAL, form::SCOPE_SIGNAL),
        write("forget", ports::SCOPE_FORGET, form::SCOPE_KEY),
    ];
    d.ports_filled = vec![ports::SCOPE];
    d.grant_asked.powers = d.verbs.iter().map(|v| v.power.clone()).collect();
    let body = ScopeBody {
        decl: d.clone(),
        shared,
    };
    (d, body)
}

fn enc<T: Serialize>(v: &T) -> Vec<u8> {
    postcard::to_allocvec(v).unwrap()
}

impl CompiledBody for ScopeBody {
    fn pin(&self) -> Pin {
        self.decl.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        _core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let verb = self.decl.verbs.iter().find(|v| &v.name == name).unwrap();
        let read = core_pack_api::read_input(verb, &cx.place, input)?;
        let machine = self.shared.machine_for_actor(cx.actor);
        let suffix = name.as_str().rsplit('.').next().unwrap();
        match suffix {
            "describe" => {
                let g = self.shared.inner.lock().unwrap();
                let st = g.by_machine.get(&machine).cloned().unwrap_or_default();
                let mut bounds = [REQUIRE_DEFAULT, scope_bounds::MINIMUM_CONTRACT].concat();
                if st.with_reader {
                    bounds.push(READER_BOUND);
                }
                let facts = ScopeFacts {
                    machine,
                    scopes: vec![SCOPE_FORM],
                    bounds,
                    tools: Vec::new(),
                    warm: st.warm,
                    devices: Vec::new(),
                    threads_total: 16,
                    threads_free: 16,
                    memory_total_mib: st.memory_total_mib,
                    memory_free_mib: st.memory_free_mib,
                    disk_free_mib: 100_000,
                    running: st.running,
                    ended: Vec::new(),
                    ready: true,
                    drained_since: None,
                };
                Ok(Answer {
                    output: enc(&facts),
                    ..Answer::default()
                })
            }
            "launch" => {
                let ask: ScopeLaunch = postcard::from_bytes(&read.args).unwrap();
                let mut g = self.shared.inner.lock().unwrap();
                let st = g.by_machine.entry(machine).or_default();
                st.launches.push((machine, ask.key));
                let state = ScopeState::Running {
                    cutoff_at: ask.cutoff_at,
                };
                st.states.insert(ask.key, state.clone());
                st.running.push(RunningHere {
                    key: ask.key,
                    cutoff_at: ask.cutoff_at,
                });
                Ok(Answer {
                    output: enc(&state),
                    ..Answer::default()
                })
            }
            "stop" => {
                let ask: ScopeKey = postcard::from_bytes(&read.args).unwrap();
                let mut g = self.shared.inner.lock().unwrap();
                let st = g.by_machine.entry(machine).or_default();
                st.stops.push((machine, ask.key));
                st.running.retain(|r| r.key != ask.key);
                let state = ScopeState::Ended {
                    end: End {
                        cause: words::STOPPED,
                        occupied_ms: 10,
                        exit: None,
                        checkpoint: None,
                    },
                    outputs: Vec::new(),
                };
                st.states.insert(ask.key, state.clone());
                Ok(Answer {
                    output: enc(&state),
                    ..Answer::default()
                })
            }
            "signal" => {
                let ask: ScopeSignal = postcard::from_bytes(&read.args).unwrap();
                let mut g = self.shared.inner.lock().unwrap();
                let st = g.by_machine.entry(machine).or_default();
                st.signals.push((machine, ask.key));
                let state = st
                    .states
                    .get(&ask.key)
                    .cloned()
                    .unwrap_or(ScopeState::NotKnown);
                Ok(Answer {
                    output: enc(&state),
                    ..Answer::default()
                })
            }
            "look_up" => {
                let ask: ScopeKey = postcard::from_bytes(&read.args).unwrap();
                let g = self.shared.inner.lock().unwrap();
                let state = g
                    .by_machine
                    .get(&machine)
                    .and_then(|s| s.states.get(&ask.key))
                    .cloned()
                    .unwrap_or(ScopeState::NotKnown);
                Ok(Answer {
                    output: enc(&state),
                    ..Answer::default()
                })
            }
            "forget" => {
                let state = ScopeState::NotKnown;
                Ok(Answer {
                    output: enc(&state),
                    ..Answer::default()
                })
            }
            "output" => Ok(Answer {
                output: enc(&Vec::<u8>::new()),
                ..Answer::default()
            }),
            _ => Err(Refusal::new(words::NO_SUCH_ENTRY, "unknown op")),
        }
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

#[derive(Clone, Default)]
struct SharedDecider {
    forced_pick: Arc<Mutex<Option<String>>>,
    seen_options: Arc<Mutex<Vec<Vec<String>>>>,
}

impl SharedDecider {
    fn force_pick(&self, pick: Option<Id>) {
        *self.forced_pick.lock().unwrap() = pick.map(|m| m.to_hex());
    }

    fn take_seen(&self) -> Vec<Vec<String>> {
        std::mem::take(&mut *self.seen_options.lock().unwrap())
    }
}

struct DeciderBody {
    decl: Declaration,
    shared: SharedDecider,
}

fn decider_pack(shared: SharedDecider) -> (Declaration, DeciderBody) {
    let mut d = Declaration::new(Name::new(DECIDER_PACK), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let choose = VerbDecl::read(
        Name::parse(&format!("{DECIDER_PACK}.choose")).unwrap(),
        form::SLOT_ASK,
        form::SLOT_ANSWER,
    )
    .filling(ports::DECIDE, ports::DECIDE_CHOOSE);
    d.grant_asked.powers.insert(choose.power.clone());
    d.verbs = vec![choose];
    d.ports_filled = vec![ports::DECIDE];
    let body = DeciderBody {
        decl: d.clone(),
        shared,
    };
    (d, body)
}

impl CompiledBody for DeciderBody {
    fn pin(&self) -> Pin {
        self.decl.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        _core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let verb = self.decl.verbs.iter().find(|v| &v.name == name).unwrap();
        let read = core_pack_api::read_input(verb, &cx.place, input)?;
        let ask: SlotAsk = postcard::from_bytes(&read.args).unwrap();
        self.shared
            .seen_options
            .lock()
            .unwrap()
            .push(ask.options.iter().map(|o| o.id.clone()).collect());
        let pick = self
            .shared
            .forced_pick
            .lock()
            .unwrap()
            .clone()
            .unwrap_or(ask.default);
        let ans = SlotAnswer {
            pick,
            why: "forced test decider pick".into(),
        };
        Ok(Answer {
            output: enc(&ans),
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

struct Rig {
    home: Vault,
    node: Vault,
    home_id: Id,
    node_id: Id,
    scope: SharedScope,
    decider: SharedDecider,
    seq: u64,
    boot: u64,
}

impl Rig {
    fn open(home_reader: bool, node_reader: bool) -> Self {
        let scope = SharedScope::default();
        let decider = SharedDecider::default();
        let (s_decl, s_body) = scope_pack(scope.clone());
        let (d_decl, d_body) = decider_pack(decider.clone());
        let build = Build::default()
            .with_pack(declaration(), body())
            .with_pack(s_decl.clone(), s_body)
            .with_pack(d_decl.clone(), d_body);
        let mut home = Vault::open(build);
        home.install(&declaration());
        home.install(&s_decl);
        home.install(&d_decl);
        home.never_ask_for_reversible_work();

        // Keep background loops quiet so tests drive LOOP_PLACE / LOOP_SERVE explicitly
        // while `gpu.machine.observe` runs on short home ticks.
        let slow = Trigger::Every {
            period_ms: 3_600_000,
            first: None,
        }
        .to_value();
        let fast_obs = Trigger::Every {
            period_ms: 1_000,
            first: None,
        }
        .to_value();
        set_vault(&mut home, keys::LOOP_PLACE_EVERY, slow.clone());
        set_vault(&mut home, keys::LOOP_SERVE_EVERY, slow);
        set_vault(&mut home, fleet::EVERY, fast_obs);
        set_vault(
            &mut home,
            keys::SCOPE_FILLED_BY,
            Value::Text(SCOPE_PACK.into()),
        );
        set_vault(
            &mut home,
            keys::DECIDE_FILLED_BY,
            Value::Text(DECIDER_PACK.into()),
        );
        set_vault(
            &mut home,
            keys::MACHINE_EXECUTION,
            Value::Name(Name::new("on")),
        );

        let mut node = home.pair_a_second_machine();
        let home_id = home.this_machine().id;
        let node_id = node.this_machine().id;
        scope.set_ids(home_id, node_id);
        scope.configure(home_id, 64_000, home_reader);
        scope.configure(node_id, 64_000, node_reader);

        home.give(
            node.this_machine(),
            None,
            &[REPORT, jobs::LOOP_SERVE],
            Reach::Vault,
        );
        home.give_a_full_copy(&mut node);

        Self {
            home,
            node,
            home_id,
            node_id,
            scope,
            decider,
            seq: 0,
            boot: 1,
        }
    }

    fn serve_home(&mut self) -> PassReport {
        let (bytes, _) = done(
            self.home.owner_answer(jobs::LOOP_SERVE, &(), world()),
            &jobs::LOOP_SERVE,
        );
        decode(&bytes)
    }

    fn serve_node(&mut self) -> PassReport {
        let (bytes, _) = done(
            self.node.as_this_machine(jobs::LOOP_SERVE, &(), world()),
            &jobs::LOOP_SERVE,
        );
        decode(&bytes)
    }

    fn serve_both(&mut self) {
        self.serve_home();
        self.serve_node();
        self.sync();
    }

    fn place_pass(&mut self) -> PassReport {
        let (bytes, _) = done(
            self.home.owner_answer(jobs::LOOP_PLACE, &(), world()),
            &jobs::LOOP_PLACE,
        );
        decode(&bytes)
    }

    fn sync(&mut self) {
        // Placing consumes and deletes transient wait-change rows written by serving.
        self.home.exchange_after_an_erase_with(&mut self.node);
    }

    fn report_node_only(&mut self, pressure: Option<u32>, ram: Option<Capacity>) {
        self.seq += 1;
        let sample = Sample {
            stamp: Stamp {
                machine: self.node_id,
                membership: 1,
                boot: self.boot,
                seq: self.seq,
                at: Moment(self.node.now()),
            },
            load: Load {
                threads: Some(Capacity {
                    total: 16,
                    free: 16,
                    leased: 0,
                    ceiling: 16,
                }),
                ram,
                unheld_mib: Some(0),
                load_milli: Some(50_000),
                pressure,
                cards: Vec::new(),
                running: Vec::new(),
                strengths: Vec::new(),
            },
            probes: Vec::new(),
        };
        done(self.node.as_this_machine(REPORT, &sample, world()), &REPORT);
    }

    fn report_and_observe(&mut self, pressure: Option<u32>, ram: Option<Capacity>) {
        self.report_node_only(pressure, ram);
        self.sync();
        let report = self.home.tick_after(1_500);
        assert!(
            report.refused.is_empty(),
            "observe tick refused: {:?}",
            report.refused
        );
        self.sync();
    }

    fn pin_workload(&mut self, tag: &str, request: Request, retry_safe: bool) -> Id {
        let pin = WorkloadPin {
            spec: tag.as_bytes().to_vec(),
            scope_form: SCOPE_FORM,
            args: Vec::new(),
            request,
            network: NETWORK_NONE,
            require: Vec::new(),
            outputs: Vec::new(),
            retry_safe,
            resumable: false,
        };
        let WorkloadRef { workload } = self.home.owner(verbs::WORKLOAD_PIN, &pin, world());
        workload
    }

    fn place_order(&mut self, workload: Id, limits: Limits, wishes: Wishes, wait: Wait) -> Id {
        let args = PlaceArgs {
            workload,
            request: None,
            cutoff_ms: None,
            limits,
            wishes,
            class: OrderClass::Normal,
            wait,
            retry_on: Vec::new(),
            rent_from: None,
            after: None,
            output_to: None,
        };
        let OrderOutcome { order, .. } = self.home.owner(verbs::ORDER_PLACE, &args, world());
        order
    }

    fn read_order(&mut self, order: Id) -> OrderSeen {
        self.home
            .owner(verbs::ORDER_READ, &OrderRef { order }, world())
    }
}

fn set_vault(vault: &mut Vault, key: Name, value: Value) {
    let ans = vault.set(None, key, value);
    vault.done_or_confirmed(ans, &SETTING_SET);
}

fn clear_vault(vault: &mut Vault, key: Name) {
    let slot = Slot {
        key,
        place: SettingPlace::Vault,
    };
    let ans = vault.owner_answer(SETTING_CLEAR, &slot, vault_place());
    vault.done_or_confirmed(ans, &SETTING_CLEAR);
}

fn ram_cap(total: u64, free: u64, leased: u64) -> Capacity {
    Capacity {
        total,
        free,
        leased,
        ceiling: total,
    }
}

#[test]
fn measured_veto_changes_the_winner() {
    let mut rig = Rig::open(false, false);
    rig.serve_both();

    // First verify exact equality (900 pressure, 100/1000 free RAM, even with high leased/load_milli)
    // is ALLOWED and node wins when wished for.
    rig.report_and_observe(Some(900), Some(ram_cap(1_000, 100, 900)));
    let wl_eq = rig.pin_workload("eq", Request::default(), true);
    let wishes_node = Wishes {
        machine: Some(rig.node_id),
        ..Wishes::default()
    };
    let ord_eq = rig.place_order(wl_eq, Limits::default(), wishes_node.clone(), Wait::Open);
    rig.decider.force_pick(Some(rig.node_id));
    rig.place_pass();
    let seen_eq = rig.read_order(ord_eq);
    assert_eq!(seen_eq.placements.len(), 1);
    assert_eq!(seen_eq.placements[0].1.machine, rig.node_id);

    // Pressure over mark (901 > 900) vetoes node BEFORE scoring & decider even with leases free,
    // a wish for node, and a decider attempting to pick node out-of-set.
    rig.report_and_observe(Some(901), Some(ram_cap(1_000, 500, 0)));
    let wl_p = rig.pin_workload("high-pressure", Request::default(), true);
    let ord_p = rig.place_order(wl_p, Limits::default(), wishes_node.clone(), Wait::Open);
    rig.decider.force_pick(Some(rig.node_id));
    rig.decider.take_seen();
    rig.place_pass();
    let seen_p = rig.read_order(ord_p);
    assert_eq!(seen_p.state.state, OrderState::Placed { n: 1 });
    assert_eq!(
        seen_p.placements[0].1.machine, rig.home_id,
        "home wins once node is vetoed"
    );
    assert!(
        rig.decider
            .take_seen()
            .iter()
            .all(|opts| !opts.contains(&rig.node_id.to_hex())),
        "vetoed node is filtered before slot options"
    );

    // Launch on home; verify home launched and node launched nothing for ord_p.
    rig.sync();
    rig.serve_home();
    rig.serve_node();
    rig.sync();
    assert_eq!(rig.scope.launches_on(rig.home_id).len(), 1);
    assert!(
        !rig.scope
            .launches_on(rig.node_id)
            .contains(&seen_p.placements[0].1.key)
    );

    // Free memory below floor (99/1000 < 100/1000) also vetoes node, and a named limit
    // narrows only (never admits the vetoed machine).
    rig.report_and_observe(Some(100), Some(ram_cap(1_000, 99, 0)));
    let wl_m = rig.pin_workload("low-mem", Request::default(), true);
    let only_node = Limits {
        machines: vec![rig.node_id],
        ..Limits::default()
    };
    let ord_m = rig.place_order(wl_m, only_node, wishes_node, Wait::Open);
    rig.place_pass();
    let seen_m = rig.read_order(ord_m);
    assert!(
        seen_m.placements.is_empty(),
        "named limit narrows only, no placement"
    );
    match &seen_m.state.state {
        OrderState::Open { blocked, earliest } => {
            assert_eq!(*earliest, None);
            let mem_blocker = blocked
                .iter()
                .find(|b| b.word == words::FREE_MEMORY_LOW)
                .expect("free_memory_low blocker present");
            assert_eq!(mem_blocker.machine, Some(rig.node_id));
            assert_eq!(mem_blocker.key, Some(keys::MACHINE_FREE_FLOOR_PERMILLE));
            assert_eq!(mem_blocker.clears_at, None);
        }
        other => panic!("expected Open with free_memory_low, got {other:?}"),
    }
}

#[test]
fn fresh_room_reopens_a_wait() {
    let mut rig = Rig::open(false, false);
    rig.serve_both();

    // Close node on BOTH pressure and free memory while leases stay completely free.
    rig.report_and_observe(Some(950), Some(ram_cap(1_000, 50, 0)));

    let wl = rig.pin_workload("wait-then-recover", Request::default(), true);
    let only_node = Limits {
        machines: vec![rig.node_id],
        ..Limits::default()
    };
    let ord = rig.place_order(wl, only_node, Wishes::default(), Wait::Open);
    rig.place_pass();

    let waiting = rig.read_order(ord);
    assert!(waiting.placements.is_empty());
    assert!(waiting.attempts.is_empty());
    match &waiting.state.state {
        OrderState::Open { blocked, earliest } => {
            assert_eq!(*earliest, None);
            let node_words: Vec<Name> = blocked
                .iter()
                .filter(|b| b.machine == Some(rig.node_id))
                .map(|b| b.word.clone())
                .collect();
            assert_eq!(
                node_words,
                vec![words::PRESSURE_HIGH, words::FREE_MEMORY_LOW],
                "pressure then memory, once each"
            );
        }
        other => panic!("expected durable Open wait, got {other:?}"),
    }
    assert!(rig.scope.launches_on(rig.node_id).is_empty());

    // Report fresh room and observe; recover at the VERY NEXT placing with no stop or extra order.
    rig.report_and_observe(Some(200), Some(ram_cap(1_000, 500, 0)));
    rig.place_pass();
    let placed = rig.read_order(ord);
    assert_eq!(placed.state.state, OrderState::Placed { n: 1 });
    assert_eq!(placed.placements.len(), 1);
    assert_eq!(placed.placements[0].1.machine, rig.node_id);

    rig.sync();
    let served = rig.serve_node();
    rig.sync();
    assert_eq!(served.launched, vec![(ord, 1)]);
    assert_eq!(
        rig.scope.launches_on(rig.node_id),
        vec![placed.placements[0].1.key]
    );
    assert!(rig.scope.stops_on(rig.node_id).is_empty());
}

#[test]
fn unmeasured_machine_without_reader_places_by_leases() {
    // Demo 1: a machine with no reader and no reading yet places by leases as before.
    let mut rig = Rig::open(false, false);
    rig.serve_both();

    let wl = rig.pin_workload("legacy-unmeasured", Request::default(), true);
    let only_node = Limits {
        machines: vec![rig.node_id],
        ..Limits::default()
    };
    let ord = rig.place_order(wl, only_node.clone(), Wishes::default(), Wait::Open);
    rig.place_pass();
    let seen = rig.read_order(ord);
    assert_eq!(seen.state.state, OrderState::Placed { n: 1 });
    assert_eq!(seen.placements[0].1.machine, rig.node_id);
    rig.sync();
    rig.serve_node();
    rig.sync();
    assert_eq!(rig.scope.launches_on(rig.node_id).len(), 1);

    // Reader installation closes admission immediately (no free first launch),
    // and removing the reader later does NOT escape measured status.
    let mut reader_rig = Rig::open(false, true);
    reader_rig.serve_both();
    let wl2 = reader_rig.pin_workload("reader-no-free-launch", Request::default(), true);
    let only_reader = Limits {
        machines: vec![reader_rig.node_id],
        ..Limits::default()
    };
    let ord2 = reader_rig.place_order(wl2, only_reader, Wishes::default(), Wait::Open);
    reader_rig.place_pass();
    match &reader_rig.read_order(ord2).state.state {
        OrderState::Open { blocked, .. } => {
            let ws: Vec<Name> = blocked
                .iter()
                .filter(|b| b.machine == Some(reader_rig.node_id))
                .map(|b| b.word.clone())
                .collect();
            assert_eq!(
                ws,
                vec![words::PRESSURE_UNKNOWN, words::FREE_MEMORY_UNKNOWN]
            );
        }
        other => panic!("reader must block before first reading: {other:?}"),
    }

    // Even if scope drops READER_BOUND and serves again, measured status stays latched.
    reader_rig.scope.set_reader(reader_rig.node_id, false);
    reader_rig.serve_node();
    reader_rig.sync();
    reader_rig.place_pass();
    assert!(
        matches!(
            reader_rig.read_order(ord2).state.state,
            OrderState::Open { .. }
        ),
        "removing reader never escapes measured status"
    );
}

#[test]
fn after_first_reading_missing_or_stale_reading_closes_admission() {
    // Demo 2: after first published reading, stale or missing reading closes admission,
    // and restart / role change / warm removal / sample deletion cannot escape.
    let mut rig = Rig::open(false, false);
    rig.scope.set_warm(rig.node_id, vec!["weights".into()]);
    rig.serve_both();

    // First published reading establishes measured status.
    rig.report_and_observe(Some(100), Some(ram_cap(1_000, 500, 0)));

    // Advance past `gpu.snapshot.stale_after_ms` (default 60_000 ms).
    rig.home.machine.later(61_000);
    let wl = rig.pin_workload("stale-check", Request::default(), true);
    let only_node = Limits {
        machines: vec![rig.node_id],
        ..Limits::default()
    };
    let ord = rig.place_order(wl, only_node, Wishes::default(), Wait::Open);
    rig.place_pass();
    match &rig.read_order(ord).state.state {
        OrderState::Open { blocked, .. } => {
            let node_b: Vec<_> = blocked
                .iter()
                .filter(|b| b.machine == Some(rig.node_id))
                .collect();
            assert_eq!(node_b.len(), 2);
            assert_eq!(node_b[0].word, words::PRESSURE_UNKNOWN);
            assert_eq!(node_b[0].key, Some(fleet::STALE_AFTER_MS));
            assert_eq!(node_b[1].word, words::FREE_MEMORY_UNKNOWN);
            assert_eq!(node_b[1].key, Some(fleet::STALE_AFTER_MS));
        }
        other => panic!("expected stale unknown blockers, got {other:?}"),
    }

    // Missing pressure & invalid zero total (unknown, Standing — NOT permanent Capability!).
    rig.report_and_observe(None, Some(ram_cap(0, 0, 0)));
    rig.place_pass();
    match &rig.read_order(ord).state.state {
        OrderState::Open { blocked, .. } => {
            let node_b: Vec<_> = blocked
                .iter()
                .filter(|b| b.machine == Some(rig.node_id))
                .collect();
            assert_eq!(node_b.len(), 2);
            assert_eq!(
                (node_b[0].word.clone(), node_b[0].key.clone()),
                (
                    words::PRESSURE_UNKNOWN,
                    Some(keys::MACHINE_PRESSURE_HIGH_PERMILLE)
                )
            );
            assert_eq!(
                (node_b[1].word.clone(), node_b[1].key.clone()),
                (
                    words::FREE_MEMORY_UNKNOWN,
                    Some(keys::MACHINE_FREE_FLOOR_PERMILLE)
                )
            );
        }
        other => panic!("expected Standing Open for missing/zero-total, got {other:?}"),
    }

    // Real zero available memory is a measurement (`gpu.free_memory_low`, NOT unknown).
    rig.report_and_observe(Some(100), Some(ram_cap(1_000, 0, 0)));
    rig.place_pass();
    match &rig.read_order(ord).state.state {
        OrderState::Open { blocked, .. } => {
            let node_words: Vec<Name> = blocked
                .iter()
                .filter(|b| b.machine == Some(rig.node_id))
                .map(|b| b.word.clone())
                .collect();
            assert_eq!(node_words, vec![words::FREE_MEMORY_LOW]);
        }
        other => panic!("expected free_memory_low for zero available RAM, got {other:?}"),
    }

    // Escape checks: change roles, drop warm key, restart both vaults, delete sample & snapshot rows.
    set_vault(
        &mut rig.home,
        keys::MACHINE_WORK_ROLES,
        Value::List(vec![Value::Text("spill".into())]),
    );
    rig.scope.set_warm(rig.node_id, Vec::new());
    rig.sync();
    rig.serve_node();
    rig.sync();

    rig.home.reopen();
    rig.node.reopen();
    let head_key = RowKey::by_id(fleet::HEAD, rig.node_id);
    let pend_key = RowKey::by_id(fleet::PENDING, rig.node_id);
    let stored = rig.home.stored_rows();
    let head_place = stored.iter().find(|(k, _)| *k == head_key).unwrap().1.place;
    let pend_place = stored.iter().find(|(k, _)| *k == pend_key).unwrap().1.place;
    rig.home.reopen();
    rig.home.erase(&pend_key, pend_place);
    rig.home.erase(&head_key, head_place);
    rig.home.exchange_after_an_erase_with(&mut rig.node);
    assert!(
        !rig.home
            .stored_rows()
            .iter()
            .any(|(k, _)| *k == head_key || *k == pend_key),
        "both sample and snapshot rows are actually erased"
    );
    rig.home.reopen();

    rig.place_pass();
    match &rig.read_order(ord).state.state {
        OrderState::Open { blocked, .. } => {
            let node_words: Vec<Name> = blocked
                .iter()
                .filter(|b| b.machine == Some(rig.node_id))
                .map(|b| b.word.clone())
                .collect();
            assert_eq!(
                node_words,
                vec![words::PRESSURE_UNKNOWN, words::FREE_MEMORY_UNKNOWN],
                "deleting samples, changing roles, dropping warm keys or restarting never escapes"
            );
        }
        other => panic!("expected Open after sample deletion, got {other:?}"),
    }
}

#[test]
fn owners_widest_mark_opens_missing_reading_and_nothing_else_does() {
    // Demo 3: Owner's widest mark opens a machine whose platform gives no figure,
    // and nothing else (default, delegate, wish, role, order, or stretched freshness) does.
    let mut rig = Rig::open(false, false);
    rig.serve_both();
    rig.report_and_observe(None, None);

    let wl = rig.pin_workload(
        "needs-widest",
        Request {
            memory_mib: 512,
            threads: 2,
            ..Request::default()
        },
        true,
    );
    // Open the lane for role "builds" on node so the test proves even an authorized lane role
    // cannot bypass missing readings, and Owner's widest mark genuinely opens launch.
    set_vault(
        &mut rig.home,
        keys::MACHINE_WORK_ROLES,
        Value::List(vec![Value::Text("builds".into())]),
    );
    let mut lane_entries = BTreeMap::new();
    lane_entries.insert(
        format!("{}/builds", rig.node_id.to_hex()),
        Value::List(vec![Value::Text(wl.to_hex())]),
    );
    set_vault(&mut rig.home, keys::LANE_ENTRIES, Value::Map(lane_entries));
    rig.sync();
    rig.serve_node();
    rig.sync();
    let only_node = Limits {
        machines: vec![rig.node_id],
        ..Limits::default()
    };
    let wish_node = Wishes {
        machine: Some(rig.node_id),
        role: "builds".into(),
        ..Wishes::default()
    };
    let ord = rig.place_order(wl, only_node, wish_node, Wait::Open);
    rig.place_pass();
    assert!(matches!(
        rig.read_order(ord).state.state,
        OrderState::Open { .. }
    ));

    // A named delegate (non-Owner holding setting.set + setting.key.<risky>) CANNOT open it!
    let delegate = rig.home.let_in("Bea", None);
    let powers = [
        SETTING_SET,
        setting_key_power(&keys::MACHINE_PRESSURE_HIGH_PERMILLE).unwrap(),
        setting_key_power(&keys::MACHINE_FREE_FLOOR_PERMILLE).unwrap(),
    ];
    rig.home
        .give(Holder::person(delegate.person), None, &powers, Reach::Vault);
    for (k, v) in [
        (keys::MACHINE_PRESSURE_HIGH_PERMILLE, Value::Int(1_000)),
        (keys::MACHINE_FREE_FLOOR_PERMILLE, Value::Int(0)),
    ] {
        let ans = rig.home.set_signed(Some(delegate.key), k, v);
        rig.home.done_or_confirmed(ans, &SETTING_SET);
    }
    rig.sync();
    rig.serve_node();
    rig.sync();
    rig.place_pass();
    match &rig.read_order(ord).state.state {
        OrderState::Open { blocked, .. } => {
            let ws: Vec<Name> = blocked
                .iter()
                .filter(|b| b.machine == Some(rig.node_id))
                .map(|b| b.word.clone())
                .collect();
            assert_eq!(
                ws,
                vec![words::PRESSURE_UNKNOWN, words::FREE_MEMORY_UNKNOWN],
                "delegated widest mark must never open admission"
            );
        }
        other => panic!("delegate must not open machine: {other:?}"),
    }

    // Owner sets pressure widest mark ONLY: pressure opens, memory stays closed.
    set_vault(
        &mut rig.home,
        keys::MACHINE_PRESSURE_HIGH_PERMILLE,
        Value::Int(1_000),
    );
    clear_vault(&mut rig.home, keys::MACHINE_FREE_FLOOR_PERMILLE);
    rig.sync();
    rig.serve_node();
    rig.sync();
    rig.place_pass();
    match &rig.read_order(ord).state.state {
        OrderState::Open { blocked, .. } => {
            let ws: Vec<Name> = blocked
                .iter()
                .filter(|b| b.machine == Some(rig.node_id))
                .map(|b| b.word.clone())
                .collect();
            assert_eq!(ws, vec![words::FREE_MEMORY_UNKNOWN]);
        }
        other => panic!("only pressure opened; memory must still block: {other:?}"),
    }

    // Non-Owner stretching `gpu.snapshot.stale_after_ms` closes admission even with Owner's widest marks!
    set_vault(
        &mut rig.home,
        keys::MACHINE_FREE_FLOOR_PERMILLE,
        Value::Int(0),
    );
    let stretch = rig.home.set_signed(
        Some(delegate.key),
        fleet::STALE_AFTER_MS,
        Value::Int(3_600_000),
    );
    rig.home.done_or_confirmed(stretch, &SETTING_SET);
    rig.sync();
    rig.serve_node();
    rig.sync();
    rig.place_pass();
    match &rig.read_order(ord).state.state {
        OrderState::Open { blocked, .. } => {
            let node_b: Vec<_> = blocked
                .iter()
                .filter(|b| b.machine == Some(rig.node_id))
                .collect();
            assert_eq!(node_b.len(), 2);
            assert_eq!(node_b[0].key, Some(fleet::STALE_AFTER_MS));
            assert_eq!(node_b[1].key, Some(fleet::STALE_AFTER_MS));
        }
        other => panic!("non-Owner stretched freshness must fail closed: {other:?}"),
    }

    // Owner clears the non-Owner's freshness change -> Owner's widest marks now open the machine!
    clear_vault(&mut rig.home, fleet::STALE_AFTER_MS);
    rig.sync();
    rig.serve_node();
    rig.sync();
    rig.place_pass();
    let placed = rig.read_order(ord);
    assert_eq!(placed.state.state, OrderState::Placed { n: 1 });
    assert_eq!(placed.placements[0].1.machine, rig.node_id);
    rig.sync();
    rig.serve_node();
    rig.sync();
    assert_eq!(
        rig.scope.launches_on(rig.node_id),
        vec![placed.placements[0].1.key]
    );

    // Clearing Owner's widest mark closes the machine again for the next order.
    clear_vault(&mut rig.home, keys::MACHINE_PRESSURE_HIGH_PERMILLE);
    rig.sync();
    rig.serve_node();
    rig.sync();
    let wl2 = rig.pin_workload("after-clear", Request::default(), true);
    let ord2 = rig.place_order(
        wl2,
        Limits {
            machines: vec![rig.node_id],
            ..Limits::default()
        },
        Wishes::default(),
        Wait::Open,
    );
    rig.place_pass();
    match &rig.read_order(ord2).state.state {
        OrderState::Open { blocked, .. } => {
            let ws: Vec<Name> = blocked
                .iter()
                .filter(|b| b.machine == Some(rig.node_id))
                .map(|b| b.word.clone())
                .collect();
            assert_eq!(ws, vec![words::PRESSURE_UNKNOWN]);
        }
        other => panic!("expected pressure_unknown after Owner cleared widest mark: {other:?}"),
    }
}

#[test]
fn post_assignment_load_spike_refuses_before_launch_without_consuming_retry() {
    let mut rig = Rig::open(false, false);

    // Zero `never_started` retries + long backoff to prove measured pre-send veto
    // neither consumes retries nor triggers backoff nor strands `retry_safe = false`.
    let mut retry_map = BTreeMap::new();
    retry_map.insert(
        words::NEVER_STARTED.as_str().to_string(),
        retry_entry(0, 60_000),
    );
    set_vault(&mut rig.home, keys::RETRY, Value::Map(retry_map));

    // Pre-existing running workload on node must NOT be stopped or signalled on spike.
    let existing_key = test_id("already-running");
    rig.scope.add_running(
        rig.node_id,
        existing_key,
        Some(Moment(rig.home.now() + 999_999)),
    );

    rig.serve_both();
    rig.report_and_observe(Some(100), Some(ram_cap(1_000, 500, 0)));

    // Place a non-retry-safe order wishing for node.
    let wl = rig.pin_workload("not-retry-safe", Request::default(), false);
    let wishes_node = Wishes {
        machine: Some(rig.node_id),
        ..Wishes::default()
    };
    let ord = rig.place_order(wl, Limits::default(), wishes_node, Wait::Open);
    rig.decider.force_pick(Some(rig.node_id));
    rig.place_pass();
    let p1 = rig.read_order(ord);
    assert_eq!(p1.state.state, OrderState::Placed { n: 1 });
    assert_eq!(p1.placements[0].1.machine, rig.node_id);
    rig.sync();

    // Load spikes on node AFTER placement, BEFORE launch!
    rig.report_node_only(Some(950), Some(ram_cap(1_000, 500, 0)));
    let serve_report = rig.serve_node();
    rig.sync();

    assert!(
        serve_report.launched.is_empty(),
        "pre-send veto must not be labelled a start"
    );
    assert!(
        rig.scope.launches_on(rig.node_id).is_empty(),
        "refused before SCOPE_LAUNCH"
    );
    assert!(
        rig.scope.stops_on(rig.node_id).is_empty(),
        "existing running work is never stopped"
    );
    assert!(
        rig.scope.signals_on(rig.node_id).is_empty(),
        "existing running work is never signalled"
    );

    let after_veto = rig.read_order(ord);
    assert_eq!(after_veto.attempts.len(), 1);
    let (_, att1) = &after_veto.attempts[0];
    assert_eq!(att1.phase, AttemptPhase::Ended);
    assert!(att1.launch_not_asked, "proved zero-use non-start");
    assert_eq!(
        att1.end,
        Some(End {
            cause: words::PRESSURE_HIGH,
            occupied_ms: 0,
            exit: None,
            checkpoint: None,
        })
    );

    // Next placing pass returns the order immediately to the normal pass:
    // immutable placement 1 stays, tries_by_cause is untouched, retry_safe=false is not stranded,
    // and attempt 2 is placed on healthy home immediately!
    rig.place_pass();
    let after_re = rig.read_order(ord);
    assert_eq!(after_re.state.state, OrderState::Placed { n: 2 });
    assert!(
        after_re.state.tries_by_cause.is_empty(),
        "after-retry count not consumed"
    );
    assert_eq!(after_re.state.retry_not_before, None, "no blind backoff");
    assert_eq!(
        after_re.placements.len(),
        2,
        "immutable placement history kept"
    );
    assert_eq!(after_re.placements[0].1.machine, rig.node_id);
    assert_eq!(after_re.placements[1].1.machine, rig.home_id);

    rig.serve_home();
    assert_eq!(
        rig.scope.launches_on(rig.home_id),
        vec![after_re.placements[1].1.key]
    );
}

#[test]
fn peer_isolation_unincorporated_report_mismatched_generation_and_wait_semantics() {
    let mut rig = Rig::open(false, false);

    // 1. Issuer sets Vault=1000 and its OWN machine setting Machine(home)=500:
    //    home's tighter 500 must NOT project onto peer node!
    set_vault(
        &mut rig.home,
        keys::MACHINE_PRESSURE_HIGH_PERMILLE,
        Value::Int(1_000),
    );
    let tighten_home = rig.home.set_signed_at(
        None,
        keys::MACHINE_PRESSURE_HIGH_PERMILLE,
        SettingPlace::Machine(rig.home_id),
        Value::Int(500),
    );
    rig.home.done_or_confirmed(tighten_home, &SETTING_SET);
    rig.sync();
    rig.serve_both();

    // Node reports pressure 700 (above home's 500, below node's effective 1000).
    rig.report_and_observe(Some(700), Some(ram_cap(1_000, 500, 0)));
    let wl1 = rig.pin_workload("peer-isolation", Request::default(), true);
    let only_node = Limits {
        machines: vec![rig.node_id],
        ..Limits::default()
    };
    let ord1 = rig.place_order(wl1, only_node.clone(), Wishes::default(), Wait::Open);
    rig.place_pass();
    assert_eq!(
        rig.read_order(ord1).state.state,
        OrderState::Placed { n: 1 },
        "issuer's machine setting must not project onto peer"
    );

    // Even when home sets Machine(home)=950 (above default 900, below Vault 1000) AFTER node
    // served under Vault=1000, home's 950 must NOT project onto peer node at pressure 980!
    let tighten_home_950 = rig.home.set_signed_at(
        None,
        keys::MACHINE_PRESSURE_HIGH_PERMILLE,
        SettingPlace::Machine(rig.home_id),
        Value::Int(950),
    );
    rig.home.done_or_confirmed(tighten_home_950, &SETTING_SET);
    rig.report_and_observe(Some(980), Some(ram_cap(1_000, 500, 0)));
    let wl1b = rig.pin_workload("peer-isolation-950", Request::default(), true);
    let ord1b = rig.place_order(wl1b, only_node.clone(), Wishes::default(), Wait::Open);
    rig.place_pass();
    assert_eq!(
        rig.read_order(ord1b).state.state,
        OrderState::Placed { n: 1 },
        "newer Machine(home)=950 must never project onto peer node with Vault=1000"
    );

    // Reset Vault threshold back to default 900.
    clear_vault(&mut rig.home, keys::MACHINE_PRESSURE_HIGH_PERMILLE);
    rig.sync();
    rig.serve_both();

    // 2. Unincorporated newer report is NOT a green light:
    //    HEAD is hot (950); node reports healthy (100) into PENDING without observe ticking.
    rig.report_and_observe(Some(950), Some(ram_cap(1_000, 500, 0)));
    rig.report_node_only(Some(100), Some(ram_cap(1_000, 500, 0)));
    rig.sync();
    let wl2 = rig.pin_workload("unincorporated", Request::default(), true);
    let ord2 = rig.place_order(wl2, only_node.clone(), Wishes::default(), Wait::Open);
    rig.place_pass();
    assert!(
        matches!(rig.read_order(ord2).state.state, OrderState::Open { .. }),
        "unincorporated newer healthy report must not be a green light"
    );

    // Now observe incorporates it -> node opens!
    let tick = rig.home.tick_after(1_500);
    assert!(tick.refused.is_empty());
    rig.sync();
    rig.serve_node(); // record generation (1, 1) on policy observation
    rig.sync();

    // 3. Reboot bumps boot from 1 -> 2 without node running LOOP_SERVE in boot 2:
    //    mismatched generation must NOT be a green light!
    rig.boot = 2;
    rig.seq = 0;
    rig.report_and_observe(Some(100), Some(ram_cap(1_000, 500, 0)));
    rig.place_pass();
    match &rig.read_order(ord2).state.state {
        OrderState::Open { blocked, .. } => {
            let ws: BTreeSet<Name> = blocked
                .iter()
                .filter(|b| b.machine == Some(rig.node_id))
                .map(|b| b.word.clone())
                .collect();
            assert!(ws.contains(&words::PRESSURE_UNKNOWN));
            assert!(ws.contains(&words::FREE_MEMORY_UNKNOWN));
        }
        other => panic!("mismatched boot generation must not admit: {other:?}"),
    }

    // Node serves in boot 2 -> policy observation refreshes -> order places!
    rig.serve_node();
    rig.sync();
    rig.place_pass();
    assert_eq!(
        rig.read_order(ord2).state.state,
        OrderState::Placed { n: 1 }
    );

    // 4. Preserve Wait::No, timed earliest, and ORDER_CANCEL.
    rig.report_and_observe(Some(950), Some(ram_cap(1_000, 500, 0)));
    let wl_nowait = rig.pin_workload("no-wait", Request::default(), true);
    let ord_nowait = rig.place_order(wl_nowait, only_node.clone(), Wishes::default(), Wait::No);
    rig.place_pass();
    assert!(
        matches!(
            rig.read_order(ord_nowait).state.state,
            OrderState::GivenUp { .. }
        ),
        "Wait::No gives up immediately when no allowed machine fits"
    );

    // Timed scalar blocker preserves `earliest` alongside pressure_high.
    let cutoff = Moment(rig.home.now() + 25_000);
    rig.scope
        .add_running(rig.node_id, test_id("mem-holder"), Some(cutoff));
    rig.scope.set_free_mem(rig.node_id, 100);
    rig.serve_node();
    rig.sync();
    let wl_mem = rig.pin_workload(
        "timed-and-pressure",
        Request {
            memory_mib: 1_000,
            ..Request::default()
        },
        true,
    );
    let ord_mem = rig.place_order(wl_mem, only_node, Wishes::default(), Wait::Open);
    rig.place_pass();
    match &rig.read_order(ord_mem).state.state {
        OrderState::Open { blocked, earliest } => {
            assert_eq!(
                *earliest,
                Some(cutoff),
                "earliest from timed blocker preserved"
            );
            let ws: Vec<Name> = blocked
                .iter()
                .filter(|b| b.machine == Some(rig.node_id))
                .map(|b| b.word.clone())
                .collect();
            assert_eq!(ws, vec![words::MEMORY_BUSY, words::PRESSURE_HIGH]);
        }
        other => panic!("expected Open with MEMORY_BUSY + PRESSURE_HIGH, got {other:?}"),
    }

    // Cancel clears the waiting order cleanly.
    let cancel: OrderOutcome = rig.home.owner(
        verbs::ORDER_CANCEL,
        &CancelArgs {
            order: ord_mem,
            why: words::STOPPED,
            key: None,
        },
        world(),
    );
    assert_eq!(cancel.state, OrderState::Cancelled);
}

#[test]
fn stale_placing_evaluation_loses_on_concurrent_sample_update() {
    let mut rig = Rig::open(false, false);
    rig.serve_both();
    rig.report_and_observe(Some(100), Some(ram_cap(1_000, 500, 0)));

    let wl = rig.pin_workload("stale-slot", Request::default(), true);
    let ord = rig.place_order(
        wl,
        Limits {
            machines: vec![rig.node_id],
            ..Limits::default()
        },
        Wishes::default(),
        Wait::Open,
    );
    let _ = ord;

    // Inspect stored rows on a real core_store::Store: running LOOP_PLACE produces
    // expectations on OFFER, ADMISSION, HEAD, PENDING, and enrolled for the winning machine.
    let rows = rig.home.stored_rows();
    rig.home.reopen();
    let (store, mut write) = core_store::Store::open_in_memory();
    let mut seed = core_pack_api::rows::store::Batch::new();
    for (k, r) in &rows {
        if k.table.as_str().starts_with("gpu.") {
            seed = seed.put(core_pack_api::rows::store::Draft::new(
                k.clone(),
                r.kind.clone(),
                r.place,
                r.body.clone(),
            ));
        }
    }
    let stamp = core_pack_api::rows::store::Stamp {
        who: rig.node_id,
        when: Moment(1),
        basis: test_id("seed"),
        machine: rig.node_id,
    };
    write
        .apply(core_pack_api::rows::store::Change::from_batch(seed, &stamp))
        .unwrap();

    // Update OFFER and ADMISSION with the same stamp so they are paired on the in-memory store,
    // and keep a snapshot before a concurrent PENDING update.
    let snap = store.snapshot();
    let actor = core_pack_api::decls::grant::pack_holder(&pack_gpu_jobs::PACK);
    let settings = declaration()
        .keys
        .into_iter()
        .map(|k| (k.name, k.default))
        .collect();
    let cx = ActContext {
        actor,
        for_whom: actor,
        place: world(),
        settings,
        at: Moment(rig.home.now()),
        act: test_id("place-pass"),
        scope: core_pack_api::rows::scope::ScopeValue::nothing(actor.id, Moment(rig.home.now())),
    };
    struct DummyCore;
    impl CoreCalls for DummyCore {
        fn call_verb(&self, _: &Name, _: &[u8]) -> core_pack_api::InnerCall {
            core_pack_api::InnerCall::Refused(Refusal::new(words::NO_SUCH_ENTRY, "unused"))
        }
        fn fill_outcome(&self, _: &core_pack_api::PortCall) -> Option<core_pack_api::PortAnswer> {
            None
        }
        fn call_port(
            &self,
            _: &core_pack_api::PortCall,
            _: &[u8],
            _: Option<&core_pack_api::BoundEnvelope>,
        ) -> core_pack_api::PortAnswer {
            core_pack_api::PortAnswer::Refused(Refusal::new(words::NO_SUCH_ENTRY, "unused"))
        }
        fn stage_blob(&self, _: &[u8]) -> Result<core_pack_api::rows::store::BlobHash, Refusal> {
            Err(Refusal::new(words::NO_SUCH_ENTRY, "unused"))
        }
        fn read_blob(
            &self,
            _: &dyn View,
            _: &RowKey,
            _: &core_pack_api::rows::store::BlobHash,
            _: core_pack_api::rows::store::ByteRange,
        ) -> Result<Vec<u8>, Refusal> {
            Err(Refusal::new(words::NO_SUCH_ENTRY, "unused"))
        }
        fn memory(&self) -> &dyn core_pack_api::rows::memory::MemoryCalls {
            unreachable!()
        }
    }
    let ans = body()
        .call(
            &jobs::LOOP_PLACE,
            &cx,
            &snap,
            &core_pack_api::ActInput::default().encode(),
            &DummyCore,
        )
        .unwrap();
    let placed_report: PassReport = decode(&ans.output);
    assert_eq!(placed_report.placed.len(), 1);
    assert_eq!(placed_report.placed[0].2, rig.node_id);

    // Concurrent report lands on PENDING before the placing batch commits!
    let spike = Sample {
        stamp: Stamp {
            machine: rig.node_id,
            membership: 1,
            boot: 1,
            seq: 99,
            at: Moment(rig.home.now()),
        },
        load: Load {
            threads: None,
            ram: Some(ram_cap(1_000, 500, 0)),
            unheld_mib: None,
            load_milli: None,
            pressure: Some(980),
            cards: Vec::new(),
            running: Vec::new(),
            strengths: Vec::new(),
        },
        probes: Vec::new(),
    };
    let concurrent = core_pack_api::rows::store::Batch::new().put(
        core_pack_api::rows::store::Draft::in_form(
            RowKey::by_id(fleet::PENDING, rig.node_id),
            fleet::PENDING,
            world(),
            &spike,
        )
        .unwrap(),
    );
    write
        .apply(core_pack_api::rows::store::Change::from_batch(
            concurrent,
            &core_pack_api::rows::store::Stamp {
                when: Moment(2),
                basis: test_id("concurrent-spike"),
                ..stamp
            },
        ))
        .unwrap();

    // Stale placing batch MUST be refused whole!
    assert!(
        write
            .apply(core_pack_api::rows::store::Change::from_batch(
                ans.batch,
                &core_pack_api::rows::store::Stamp {
                    when: Moment(3),
                    basis: test_id("stale-place"),
                    ..stamp
                },
            ))
            .is_err(),
        "stale placing batch must lose when sample changes concurrently"
    );

    // Recomputing on the fresh snapshot sees the spike and refuses to place on node!
    let fresh = store.snapshot();
    let recomputed = body()
        .call(
            &jobs::LOOP_PLACE,
            &cx,
            &fresh,
            &core_pack_api::ActInput::default().encode(),
            &DummyCore,
        )
        .unwrap();
    let fresh_report: PassReport = decode(&recomputed.output);
    assert!(fresh_report.placed.is_empty());
    assert_eq!(fresh_report.waiting, 1);
}

#[test]
fn declaration_registers_keys_risky_roster_and_words() {
    let decl = declaration();
    core_pack::validate(&decl).expect("declaration validates");
    for key in [
        keys::MACHINE_PRESSURE_HIGH_PERMILLE,
        keys::MACHINE_FREE_FLOOR_PERMILLE,
    ] {
        let kd = decl
            .keys
            .iter()
            .find(|k| k.name == key)
            .expect("key declared");
        assert!(!kd.set_by.is_normal(), "{key} is risky");
        assert!(keys::RISKY.contains(&key), "{key} in RISKY");
    }
    for word in [
        words::PRESSURE_HIGH,
        words::FREE_MEMORY_LOW,
        words::PRESSURE_UNKNOWN,
        words::FREE_MEMORY_UNKNOWN,
    ] {
        assert!(decl.words.error_words.contains(&word), "{word} declared");
        assert!(admission::is_admission_word(&word));
    }
    assert!(decl.kinds.iter().any(|k| k.name == fleet::ADMISSION));
}

#[test]
fn vault_widest_mark_opens_peer_at_next_placing_without_reserving() {
    let mut rig = Rig::open(false, false);
    rig.serve_both();
    let wl = rig.pin_workload("vault-widest-no-reserve", Request::default(), true);
    let node_only = Limits {
        machines: vec![rig.node_id],
        ..Limits::default()
    };

    // 1. Missing pressure closes admission after first published reading.
    rig.report_and_observe(None, Some(ram_cap(1_000, 500, 0)));
    let order1 = rig.place_order(wl, node_only.clone(), Wishes::default(), Wait::Open);
    rig.place_pass();
    assert!(matches!(
        rig.read_order(order1).state.state,
        OrderState::Open { .. }
    ));

    // 2. Owner sets widest pressure mark at Vault WITHOUT calling LOOP_SERVE on node first!
    set_vault(
        &mut rig.home,
        keys::MACHINE_PRESSURE_HIGH_PERMILLE,
        Value::Int(1_000),
    );
    rig.place_pass();
    assert_eq!(
        rig.read_order(order1).state.state,
        OrderState::Placed { n: 1 },
        "placing immediately honors Vault widest pressure mark without node re-serving"
    );
    rig.sync();
    rig.serve_node();
    assert_eq!(rig.scope.launches_on(rig.node_id).len(), 1);

    // 3. Clearing the widest pressure mark at Vault immediately closes admission again
    //    WITHOUT calling LOOP_SERVE on node first!
    clear_vault(&mut rig.home, keys::MACHINE_PRESSURE_HIGH_PERMILLE);
    let order_closed = rig.place_order(wl, node_only.clone(), Wishes::default(), Wait::Open);
    rig.place_pass();
    assert!(
        matches!(
            rig.read_order(order_closed).state.state,
            OrderState::Open { .. }
        ),
        "clearing Vault widest mark immediately re-closes admission without node re-serving"
    );

    // 4. Missing memory closes admission until Owner sets widest free floor at Vault,
    //    again WITHOUT calling LOOP_SERVE on node before LOOP_PLACE.
    rig.report_and_observe(Some(100), None);
    let order2 = rig.place_order(wl, node_only, Wishes::default(), Wait::Open);
    rig.place_pass();
    assert!(matches!(
        rig.read_order(order2).state.state,
        OrderState::Open { .. }
    ));

    set_vault(
        &mut rig.home,
        keys::MACHINE_FREE_FLOOR_PERMILLE,
        Value::Int(0),
    );
    rig.place_pass();
    assert_eq!(
        rig.read_order(order2).state.state,
        OrderState::Placed { n: 1 },
        "placing immediately honors Vault widest free-memory mark without node re-serving"
    );
    assert_eq!(
        rig.read_order(order_closed).state.state,
        OrderState::Placed { n: 1 },
        "earlier waiting order also reopens once both measures are satisfied"
    );
    rig.sync();
    rig.serve_node();
    assert_eq!(rig.scope.launches_on(rig.node_id).len(), 3);
}

#[test]
fn reboot_without_any_post_report_serve_still_requires_fresh_policy_generation() {
    let mut rig = Rig::open(false, false);
    // Node serves once BEFORE any report (so PolicyObservation.generation == None).
    rig.serve_both();
    // First boot report publishes (1, 1).
    rig.report_and_observe(Some(100), Some(ram_cap(1_000, 500, 0)));
    // Node reboots to boot 2 and reports WITHOUT ever having called LOOP_SERVE in boot 1 or 2.
    rig.boot = 2;
    rig.seq = 0;
    rig.report_and_observe(Some(100), Some(ram_cap(1_000, 500, 0)));

    let wl = rig.pin_workload("reboot-from-none", Request::default(), true);
    let only_node = Limits {
        machines: vec![rig.node_id],
        ..Limits::default()
    };
    let ord = rig.place_order(wl, only_node, Wishes::default(), Wait::Open);
    rig.place_pass();
    match &rig.read_order(ord).state.state {
        OrderState::Open { blocked, .. } => {
            let ws: BTreeSet<Name> = blocked
                .iter()
                .filter(|b| b.machine == Some(rig.node_id))
                .map(|b| b.word.clone())
                .collect();
            assert!(ws.contains(&words::PRESSURE_UNKNOWN));
            assert!(ws.contains(&words::FREE_MEMORY_UNKNOWN));
        }
        other => panic!("rebooted peer with generation=None must not admit: {other:?}"),
    }

    // Serving on node in boot 2 refreshes PolicyObservation.generation to (1, 2) and opens it.
    rig.serve_node();
    rig.sync();
    rig.place_pass();
    assert_eq!(rig.read_order(ord).state.state, OrderState::Placed { n: 1 });
}

proptest::proptest! {
    #[test]
    fn admission_check_matches_widened_spec_across_thresholds_and_readings(
        pressure in 0u32..=1200u32,
        total in 0u64..=100_000u64,
        free in 0u64..=110_000u64,
        high in 0u64..=1200u64,
        floor in 0u64..=1200u64,
        owner_p in proptest::bool::ANY,
        owner_m in proptest::bool::ANY,
    ) {
        use pack_gpu_jobs::blocker::{self, Clearing};
        use pack_gpu_jobs::fleet::admission::{
            EffectiveMarks, Generation, Observations, VerifiedMark,
        };
        use pack_gpu_jobs::fleet::snapshot::Snapshot;

        let m = test_id("prop-machine");
        let snapshot = Snapshot {
            stamp: Stamp {
                machine: m,
                membership: 1,
                boot: 1,
                seq: 1,
                at: Moment(1_000),
            },
            age_ms: 0,
            stale: false,
            load: Load {
                threads: None,
                ram: Some(ram_cap(total, free, total)),
                unheld_mib: Some(0),
                load_milli: Some(99_999),
                pressure: Some(pressure),
                cards: Vec::new(),
                running: Vec::new(),
                strengths: Vec::new(),
            },
            places: Vec::new(),
        };
        let marks = EffectiveMarks {
            pressure_high_permille: if owner_p {
                VerifiedMark::Owner(high)
            } else {
                VerifiedMark::Default(high)
            },
            free_floor_permille: if owner_m {
                VerifiedMark::Owner(floor)
            } else {
                VerifiedMark::Default(floor)
            },
            stale_after_ms: VerifiedMark::Default(60_000),
        };
        let obs = Observations {
            snapshot: Some(&snapshot),
            pending: None,
            reading_required: true,
            policy_paired: true,
            expected_generation: Some(Generation {
                membership: 1,
                boot: 1,
            }),
        };
        let result = admission::check(m, &obs, &marks, Moment(1_000));
        let mut expected = Vec::new();
        if !(owner_p && high >= 1_000) {
            if pressure > 1_000 {
                expected.push(words::PRESSURE_UNKNOWN);
            } else if u128::from(pressure) > u128::from(high) {
                expected.push(words::PRESSURE_HIGH);
            }
        }
        if !(owner_m && floor == 0) {
            if total == 0 || free > total {
                expected.push(words::FREE_MEMORY_UNKNOWN);
            } else if u128::from(free) * 1_000 < u128::from(total) * u128::from(floor) {
                expected.push(words::FREE_MEMORY_LOW);
            }
        }
        let got: Vec<Name> = result.iter().map(|b| b.word.clone()).collect();
        proptest::prop_assert_eq!(got, expected);
        for b in &result {
            proptest::prop_assert_eq!(b.machine, Some(m));
            proptest::prop_assert_eq!(b.clears_at, None);
            proptest::prop_assert_eq!(blocker::clearing(&b.word), Clearing::Standing);
        }
    }
}

#[test]
fn post_assignment_memory_spike_with_nonzero_request_preserves_admission_reason() {
    let mut rig = Rig::open(false, false);

    let mut retry_map = BTreeMap::new();
    retry_map.insert(
        words::NEVER_STARTED.as_str().to_string(),
        retry_entry(0, 60_000),
    );
    set_vault(&mut rig.home, keys::RETRY, Value::Map(retry_map));

    rig.serve_both();
    rig.report_and_observe(Some(100), Some(ram_cap(1_000, 900, 1_000)));

    // Non-zero memory request > spiked free memory (50 MiB), with retry_safe = false
    // and zero never_started retries: snapshot capacity must NOT shadow FREE_MEMORY_LOW.
    let req = Request {
        memory_mib: 256,
        ..Request::default()
    };
    let wl = rig.pin_workload("mem-spike-nonzero", req, false);
    let wishes_node = Wishes {
        machine: Some(rig.node_id),
        ..Wishes::default()
    };
    let ord = rig.place_order(wl, Limits::default(), wishes_node, Wait::Open);
    rig.decider.force_pick(Some(rig.node_id));
    rig.place_pass();
    let p1 = rig.read_order(ord);
    assert_eq!(p1.state.state, OrderState::Placed { n: 1 });
    assert_eq!(p1.placements[0].1.machine, rig.node_id);
    rig.sync();

    // Free memory drops below both the 10% floor AND the 256 MiB request, and is observed!
    rig.report_and_observe(Some(100), Some(ram_cap(1_000, 50, 1_000)));
    let serve_report = rig.serve_node();
    rig.sync();
    assert!(serve_report.launched.is_empty());
    assert!(rig.scope.launches_on(rig.node_id).is_empty());

    let after_veto = rig.read_order(ord);
    assert_eq!(after_veto.attempts.len(), 1);
    let (_, att1) = &after_veto.attempts[0];
    assert_eq!(att1.phase, AttemptPhase::Ended);
    assert!(att1.launch_not_asked);
    let end1 = att1.end.as_ref().expect("proved non-start end");
    assert_eq!(end1.cause, words::FREE_MEMORY_LOW);
    assert_eq!(end1.occupied_ms, 0);

    // Next placing pass re-places on home cleanly instead of giving up.
    rig.place_pass();
    let after_re = rig.read_order(ord);
    assert_eq!(after_re.state.state, OrderState::Placed { n: 2 });
    assert_eq!(after_re.placements.len(), 2);
    assert_eq!(after_re.placements[1].1.machine, rig.home_id);
    assert!(after_re.state.tries_by_cause.is_empty());

    rig.serve_home();
    assert_eq!(
        rig.scope.launches_on(rig.home_id),
        vec![after_re.placements[1].1.key]
    );
}

#[test]
fn vault_policy_changes_enforced_at_node_service_and_on_offer_refresh() {
    let mut rig = Rig::open(false, false);
    rig.serve_both();
    rig.report_and_observe(Some(600), Some(ram_cap(1_000, 200, 1_000)));

    let only_node = Limits {
        machines: vec![rig.node_id],
        ..Limits::default()
    };

    // 1. Owner tightens pressure_high_permille to 500 at Vault WITHOUT node re-serving first:
    //    even if placing uses node's last offer, node re-reads its LIVE Vault policy at LOOP_SERVE,
    //    refuses before launch (zero-use non-start), refreshes its policy observation, and the next
    //    placing pass sees PRESSURE_HIGH and holds the order Open with zero launches!
    set_vault(
        &mut rig.home,
        keys::MACHINE_PRESSURE_HIGH_PERMILLE,
        Value::Int(500),
    );
    let wl1 = rig.pin_workload("vault-tight-pressure", Request::default(), false);
    let ord1 = rig.place_order(wl1, only_node.clone(), Wishes::default(), Wait::Open);
    rig.place_pass();
    rig.sync();
    let served = rig.serve_node();
    assert!(
        served.launched.is_empty(),
        "node must refuse launch under live Vault=500"
    );
    assert!(rig.scope.launches_on(rig.node_id).is_empty());
    rig.sync();
    let after_decline = rig.read_order(ord1);
    assert_eq!(after_decline.attempts.len(), 1);
    assert_eq!(
        after_decline.attempts[0]
            .1
            .end
            .as_ref()
            .map(|e| e.cause.clone()),
        Some(words::PRESSURE_HIGH)
    );
    assert!(after_decline.attempts[0].1.launch_not_asked);

    rig.place_pass();
    match &rig.read_order(ord1).state.state {
        OrderState::Open { blocked, .. } => {
            let ws: Vec<Name> = blocked
                .iter()
                .filter(|b| b.machine == Some(rig.node_id))
                .map(|b| b.word.clone())
                .collect();
            assert_eq!(ws, vec![words::PRESSURE_HIGH]);
        }
        other => {
            panic!("expected PRESSURE_HIGH after node refreshed Vault tightening, got {other:?}")
        }
    }

    // 2. Owner tightens free_floor_permille to 300 at Vault and node refreshes its offer.
    clear_vault(&mut rig.home, keys::MACHINE_PRESSURE_HIGH_PERMILLE);
    set_vault(
        &mut rig.home,
        keys::MACHINE_FREE_FLOOR_PERMILLE,
        Value::Int(300),
    );
    rig.sync();
    rig.serve_node();
    rig.sync();
    rig.place_pass();
    match &rig.read_order(ord1).state.state {
        OrderState::Open { blocked, .. } => {
            let ws: Vec<Name> = blocked
                .iter()
                .filter(|b| b.machine == Some(rig.node_id))
                .map(|b| b.word.clone())
                .collect();
            assert_eq!(ws, vec![words::FREE_MEMORY_LOW]);
        }
        other => panic!("expected FREE_MEMORY_LOW from Vault tightening, got {other:?}"),
    }

    // 3. Owner tightens STALE_AFTER_MS to 5_000 at Vault and node refreshes its offer.
    clear_vault(&mut rig.home, keys::MACHINE_FREE_FLOOR_PERMILLE);
    set_vault(&mut rig.home, fleet::STALE_AFTER_MS, Value::Int(5_000));
    rig.sync();
    rig.serve_node();
    rig.sync();
    rig.home.machine.later(6_000);
    rig.place_pass();
    match &rig.read_order(ord1).state.state {
        OrderState::Open { blocked, .. } => {
            let node_b: Vec<_> = blocked
                .iter()
                .filter(|b| b.machine == Some(rig.node_id))
                .collect();
            assert_eq!(node_b.len(), 2);
            assert_eq!(node_b[0].word, words::PRESSURE_UNKNOWN);
            assert_eq!(node_b[0].key, Some(fleet::STALE_AFTER_MS));
            assert_eq!(node_b[1].word, words::FREE_MEMORY_UNKNOWN);
            assert_eq!(node_b[1].key, Some(fleet::STALE_AFTER_MS));
        }
        other => panic!("expected stale blockers from Vault stale_after_ms, got {other:?}"),
    }

    // 4. Owner sets widest marks, both serve, then Owner restores 900 via `setting.set`
    //    and refreshes node -> missing pressure closes admission again!
    clear_vault(&mut rig.home, fleet::STALE_AFTER_MS);
    set_vault(
        &mut rig.home,
        keys::MACHINE_PRESSURE_HIGH_PERMILLE,
        Value::Int(1_000),
    );
    rig.sync();
    rig.serve_both();
    rig.report_and_observe(None, Some(ram_cap(1_000, 900, 1_000)));
    set_vault(
        &mut rig.home,
        keys::MACHINE_PRESSURE_HIGH_PERMILLE,
        Value::Int(900),
    );
    rig.sync();
    rig.serve_node();
    rig.sync();
    rig.place_pass();
    match &rig.read_order(ord1).state.state {
        OrderState::Open { blocked, .. } => {
            let ws: Vec<Name> = blocked
                .iter()
                .filter(|b| b.machine == Some(rig.node_id))
                .map(|b| b.word.clone())
                .collect();
            assert_eq!(ws, vec![words::PRESSURE_UNKNOWN]);
        }
        other => panic!("expected PRESSURE_UNKNOWN after restoring 900 via set, got {other:?}"),
    }

    // 5. Delegate sets 1000 -> node serves (Unproved) -> Owner overrules with 1000
    //    WITHOUT node re-serving -> node opens and places!
    let delegate = rig.home.let_in("Cam", None);
    let powers = [
        SETTING_SET,
        setting_key_power(&keys::MACHINE_PRESSURE_HIGH_PERMILLE).unwrap(),
    ];
    rig.home
        .give(Holder::person(delegate.person), None, &powers, Reach::Vault);
    let del_set = rig.home.set_signed(
        Some(delegate.key),
        keys::MACHINE_PRESSURE_HIGH_PERMILLE,
        Value::Int(1_000),
    );
    rig.home.done_or_confirmed(del_set, &SETTING_SET);
    rig.sync();
    rig.serve_both();
    rig.place_pass();
    assert!(matches!(
        rig.read_order(ord1).state.state,
        OrderState::Open { .. }
    ));

    set_vault(
        &mut rig.home,
        keys::MACHINE_PRESSURE_HIGH_PERMILLE,
        Value::Int(1_000),
    );
    rig.place_pass();
    assert_eq!(
        rig.read_order(ord1).state.state,
        OrderState::Placed { n: 2 },
        "Owner overruling delegate at Vault opens peer without peer re-serving"
    );
}
#[test]
fn issuer_machine_settings_never_leak_to_peer_even_after_shared_serve_or_owner_served_peer() {
    // 1. Both machines serve under identical defaults, then Owner tightens Machine(home)
    //    WITHOUT re-serving home: home tightens, peer node stays completely unaffected.
    let mut rig = Rig::open(false, false);
    rig.serve_both();
    rig.report_and_observe(Some(700), Some(ram_cap(1_000, 300, 0)));

    for (key, val) in [
        (keys::MACHINE_PRESSURE_HIGH_PERMILLE, Value::Int(500)),
        (keys::MACHINE_FREE_FLOOR_PERMILLE, Value::Int(500)),
        (fleet::STALE_AFTER_MS, Value::Int(1_000)),
    ] {
        let ans = rig
            .home
            .set_signed_at(None, key, SettingPlace::Machine(rig.home_id), val);
        rig.home.done_or_confirmed(ans, &SETTING_SET);
    }
    rig.home.machine.later(2_000);

    let wl = rig.pin_workload("shared-serve-no-leak", Request::default(), true);
    let only_node = Limits {
        machines: vec![rig.node_id],
        ..Limits::default()
    };
    let ord1 = rig.place_order(wl, only_node.clone(), Wishes::default(), Wait::Open);
    rig.place_pass();
    assert_eq!(
        rig.read_order(ord1).state.state,
        OrderState::Placed { n: 1 },
        "Machine(home) settings set after serve_both must never leak onto peer node"
    );

    // 2. Even if Owner ran LOOP_SERVE directly on the paired node, Machine(home) must not leak!
    let (bytes, _) = done(
        rig.node.owner_answer(jobs::LOOP_SERVE, &(), world()),
        &jobs::LOOP_SERVE,
    );
    let _: PassReport = decode(&bytes);
    rig.sync();
    rig.report_and_observe(Some(700), Some(ram_cap(1_000, 300, 0)));
    rig.home.machine.later(2_000);
    let ord2 = rig.place_order(wl, only_node.clone(), Wishes::default(), Wait::Open);
    rig.place_pass();
    assert_eq!(
        rig.read_order(ord2).state.state,
        OrderState::Placed { n: 1 },
        "Machine(home) must never leak even when Owner called LOOP_SERVE on the peer"
    );

    // 3. Even when home has NEVER served (no home PolicyObservation at all), Vault=1000
    //    and Machine(home)=500 must never leak 500 onto peer node!
    let mut rig2 = Rig::open(false, false);
    set_vault(
        &mut rig2.home,
        keys::MACHINE_PRESSURE_HIGH_PERMILLE,
        Value::Int(1_000),
    );
    rig2.sync();
    rig2.serve_node();
    rig2.sync();
    let tight = rig2.home.set_signed_at(
        None,
        keys::MACHINE_PRESSURE_HIGH_PERMILLE,
        SettingPlace::Machine(rig2.home_id),
        Value::Int(500),
    );
    rig2.home.done_or_confirmed(tight, &SETTING_SET);
    rig2.report_and_observe(Some(950), Some(ram_cap(1_000, 500, 0)));
    let wl2 = rig2.pin_workload("home-never-served", Request::default(), true);
    let ord3 = rig2.place_order(
        wl2,
        Limits {
            machines: vec![rig2.node_id],
            ..Limits::default()
        },
        Wishes::default(),
        Wait::Open,
    );
    rig2.place_pass();
    assert_eq!(
        rig2.read_order(ord3).state.state,
        OrderState::Placed { n: 1 },
        "Machine(home)=500 must never leak onto peer when home never served"
    );
}

#[test]
fn peer_local_machine_override_and_delegate_taint_survive_vault_reconciliation() {
    // 1. Non-Owner machine delegate sets Machine(node) pressure=500:
    //    node serves (Unproved), home's Default and Vault=1000 MUST NEVER erase node's local taint!
    let mut rig2 = Rig::open(false, false);
    rig2.serve_both();
    let powers = [
        SETTING_SET,
        setting_key_power(&keys::MACHINE_PRESSURE_HIGH_PERMILLE).unwrap(),
    ];
    rig2.home
        .give(Holder::machine(rig2.node_id), None, &powers, Reach::Vault);
    rig2.sync();
    let del_pressure = rig2.node.set_signed_at(
        None,
        keys::MACHINE_PRESSURE_HIGH_PERMILLE,
        SettingPlace::Machine(rig2.node_id),
        Value::Int(500),
    );
    rig2.node.done_or_confirmed(del_pressure, &SETTING_SET);
    rig2.serve_node();
    rig2.sync();
    rig2.report_and_observe(Some(100), Some(ram_cap(1_000, 500, 0)));

    let wl2 = rig2.pin_workload("peer-delegate-taint", Request::default(), true);
    let only_node2 = Limits {
        machines: vec![rig2.node_id],
        ..Limits::default()
    };
    let ord2 = rig2.place_order(wl2, only_node2, Wishes::default(), Wait::Open);
    rig2.place_pass();
    match &rig2.read_order(ord2).state.state {
        OrderState::Open { blocked, .. } => {
            let ws: Vec<Name> = blocked
                .iter()
                .filter(|b| b.machine == Some(rig2.node_id))
                .map(|b| b.word.clone())
                .collect();
            assert_eq!(ws, vec![words::PRESSURE_UNKNOWN]);
        }
        other => {
            panic!("Machine(node) delegate taint must not be cleared by Default Vault: {other:?}")
        }
    }

    // Even setting Vault=1000 by Owner does NOT erase a Machine(node) delegate taint!
    set_vault(
        &mut rig2.home,
        keys::MACHINE_PRESSURE_HIGH_PERMILLE,
        Value::Int(1_000),
    );
    rig2.place_pass();
    assert!(
        matches!(rig2.read_order(ord2).state.state, OrderState::Open { .. }),
        "Vault=1000 must not erase Machine(node) delegate taint"
    );

    // 2. Non-Owner person delegate stretches Vault stale_after_ms=999_999 WITHOUT node re-serving:
    //    home immediately closes admission with STALE_AFTER_MS key (never admits stale stretch)!
    let mut rig3 = Rig::open(false, false);
    rig3.serve_both();
    let del3 = rig3.home.let_in("Eve", None);
    rig3.home.give(
        Holder::person(del3.person),
        None,
        &[SETTING_SET],
        Reach::Vault,
    );
    let del_stale =
        rig3.home
            .set_signed(Some(del3.key), fleet::STALE_AFTER_MS, Value::Int(999_999));
    rig3.home.done_or_confirmed(del_stale, &SETTING_SET);
    rig3.report_and_observe(Some(100), Some(ram_cap(1_000, 500, 0)));
    let wl3 = rig3.pin_workload("peer-stale-delegate", Request::default(), true);
    let ord3 = rig3.place_order(
        wl3,
        Limits {
            machines: vec![rig3.node_id],
            ..Limits::default()
        },
        Wishes::default(),
        Wait::Open,
    );
    rig3.place_pass();
    match &rig3.read_order(ord3).state.state {
        OrderState::Open { blocked, .. } => {
            let node_b: Vec<_> = blocked
                .iter()
                .filter(|b| b.machine == Some(rig3.node_id))
                .collect();
            assert_eq!(node_b.len(), 2);
            assert_eq!(node_b[0].word, words::PRESSURE_UNKNOWN);
            assert_eq!(node_b[0].key, Some(fleet::STALE_AFTER_MS));
            assert_eq!(node_b[1].word, words::FREE_MEMORY_UNKNOWN);
            assert_eq!(node_b[1].key, Some(fleet::STALE_AFTER_MS));
        }
        other => {
            panic!("Machine(node) stale_after_ms delegate taint must not be cleared: {other:?}")
        }
    }
}

struct NoopCore;

impl CoreCalls for NoopCore {
    fn call_verb(&self, _: &Name, _: &[u8]) -> core_pack_api::InnerCall {
        core_pack_api::InnerCall::Refused(Refusal::new(words::NO_SUCH_ENTRY, "unused"))
    }
    fn fill_outcome(&self, _: &core_pack_api::PortCall) -> Option<core_pack_api::PortAnswer> {
        None
    }
    fn call_port(
        &self,
        _: &core_pack_api::PortCall,
        _: &[u8],
        _: Option<&core_pack_api::BoundEnvelope>,
    ) -> core_pack_api::PortAnswer {
        core_pack_api::PortAnswer::Refused(Refusal::new(words::NO_SUCH_ENTRY, "unused"))
    }
    fn stage_blob(&self, _: &[u8]) -> Result<core_pack_api::rows::store::BlobHash, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, "unused"))
    }
    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &core_pack_api::rows::store::BlobHash,
        _: core_pack_api::rows::store::ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, "unused"))
    }
    fn memory(&self) -> &dyn core_pack_api::rows::memory::MemoryCalls {
        unreachable!()
    }
}

fn place_on_seeded_store(
    rows: &[(RowKey, core_pack_api::rows::store::Row)],
    node_id: Id,
    order_id: Id,
    now: u64,
    mutate_head: impl Fn(&mut fleet::Snapshot),
) -> (PassReport, pack_gpu_jobs::forms::OrderStateRow) {
    let head_key = RowKey::by_id(fleet::HEAD, node_id);
    let (store, mut write) = core_store::Store::open_in_memory();
    let mut seed = core_pack_api::rows::store::Batch::new();
    for (k, r) in rows {
        if !k.table.as_str().starts_with("gpu.") {
            continue;
        }
        let draft = if *k == head_key {
            let mut snap: fleet::Snapshot = r.read_in_form().expect("snapshot head decodes");
            mutate_head(&mut snap);
            core_pack_api::rows::store::Draft::in_form(k.clone(), r.kind.clone(), r.place, &snap)
                .expect("mutated snapshot encodes")
        } else {
            core_pack_api::rows::store::Draft::new(
                k.clone(),
                r.kind.clone(),
                r.place,
                r.body.clone(),
            )
        };
        seed = seed.put(draft);
    }
    let stamp = core_pack_api::rows::store::Stamp {
        who: node_id,
        when: Moment(1),
        basis: test_id("hold-seed"),
        machine: node_id,
    };
    write
        .apply(core_pack_api::rows::store::Change::from_batch(seed, &stamp))
        .expect("seed applies");
    let snap = store.snapshot();
    let actor = core_pack_api::decls::grant::pack_holder(&pack_gpu_jobs::PACK);
    let settings = declaration()
        .keys
        .into_iter()
        .map(|k| (k.name, k.default))
        .collect();
    let cx = ActContext {
        actor,
        for_whom: actor,
        place: world(),
        settings,
        at: Moment(now),
        act: test_id("hold-place-pass"),
        scope: core_pack_api::rows::scope::ScopeValue::nothing(actor.id, Moment(now)),
    };
    let ans = body()
        .call(
            &jobs::LOOP_PLACE,
            &cx,
            &snap,
            &core_pack_api::ActInput::default().encode(),
            &NoopCore,
        )
        .expect("LOOP_PLACE succeeds");
    let report: PassReport = decode(&ans.output);
    write
        .apply(core_pack_api::rows::store::Change::from_batch(
            ans.batch,
            &core_pack_api::rows::store::Stamp {
                when: Moment(2),
                basis: test_id("hold-place-commit"),
                ..stamp
            },
        ))
        .expect("place batch commits");
    let after = store.snapshot();
    let read_input = core_pack_api::ActInput {
        args: enc(&OrderRef { order: order_id }),
        ..core_pack_api::ActInput::default()
    };
    let read_ans = body()
        .call(
            &verbs::ORDER_READ,
            &cx,
            &after,
            &read_input.encode(),
            &NoopCore,
        )
        .expect("ORDER_READ succeeds");
    let seen: OrderSeen = decode(&read_ans.output);
    (report, seen.state)
}

fn make_second_owner(rig: &mut Rig, name: &str) -> proofs_host::LetIn {
    let second = rig.home.let_in(name, None);
    let make_owner = core_gate::core_body::part_b::grant::MAKE_OWNER;
    let made = rig.home.owner_answer(
        make_owner.clone(),
        &Holder::person(second.person),
        vault_place(),
    );
    rig.home.done_or_confirmed(made, &make_owner);
    second
}

fn assert_unmeasured_legacy_ignores_unproved_marks() {
    let mut rig = Rig::open(false, false);
    rig.serve_both();

    let member = rig.home.let_in("Dan", None);
    let powers = [
        SETTING_SET,
        setting_key_power(&keys::MACHINE_PRESSURE_HIGH_PERMILLE).unwrap(),
        setting_key_power(&keys::MACHINE_FREE_FLOOR_PERMILLE).unwrap(),
    ];
    rig.home
        .give(Holder::person(member.person), None, &powers, Reach::Vault);
    for (k, v) in [
        (fleet::STALE_AFTER_MS, Value::Int(120_000)),
        (keys::MACHINE_PRESSURE_HIGH_PERMILLE, Value::Int(1_000)),
        (keys::MACHINE_FREE_FLOOR_PERMILLE, Value::Int(0)),
    ] {
        let ans = rig.home.set_signed(Some(member.key), k, v);
        rig.home.done_or_confirmed(ans, &SETTING_SET);
    }

    let only_node = Limits {
        machines: vec![rig.node_id],
        ..Limits::default()
    };
    let wl1 = rig.pin_workload("legacy-unproved-before-serve", Request::default(), true);
    let ord1 = rig.place_order(wl1, only_node.clone(), Wishes::default(), Wait::Open);
    rig.place_pass();
    let seen1 = rig.read_order(ord1);
    assert_eq!(seen1.state.state, OrderState::Placed { n: 1 });
    assert_eq!(seen1.placements[0].1.machine, rig.node_id);
    rig.sync();
    rig.serve_node();
    rig.sync();
    assert_eq!(rig.scope.launches_on(rig.node_id).len(), 1);

    // Even after node re-serves with Unproved marks in its PolicyObservation, legacy node still places.
    let wl2 = rig.pin_workload("legacy-unproved-after-serve", Request::default(), true);
    let ord2 = rig.place_order(wl2, only_node, Wishes::default(), Wait::Open);
    rig.place_pass();
    let seen2 = rig.read_order(ord2);
    assert_eq!(seen2.state.state, OrderState::Placed { n: 1 });
    assert_eq!(seen2.placements[0].1.machine, rig.node_id);
    rig.sync();
    rig.serve_node();
    rig.sync();
    assert_eq!(rig.scope.launches_on(rig.node_id).len(), 2);

    // Contrast: a machine WITH a reader still refuses unproved stale_after_ms.
    let mut reader_rig = Rig::open(false, true);
    reader_rig.serve_both();
    let member2 = reader_rig.home.let_in("Fay", None);
    reader_rig.home.give(
        Holder::person(member2.person),
        None,
        &[SETTING_SET],
        Reach::Vault,
    );
    let stale_ans = reader_rig.home.set_signed(
        Some(member2.key),
        fleet::STALE_AFTER_MS,
        Value::Int(120_000),
    );
    reader_rig.home.done_or_confirmed(stale_ans, &SETTING_SET);
    let wl_r = reader_rig.pin_workload("reader-still-blocks", Request::default(), true);
    let ord_r = reader_rig.place_order(
        wl_r,
        Limits {
            machines: vec![reader_rig.node_id],
            ..Limits::default()
        },
        Wishes::default(),
        Wait::Open,
    );
    reader_rig.place_pass();
    match &reader_rig.read_order(ord_r).state.state {
        OrderState::Open { blocked, .. } => {
            let node_b: Vec<_> = blocked
                .iter()
                .filter(|b| b.machine == Some(reader_rig.node_id))
                .collect();
            assert_eq!(node_b.len(), 2);
            assert_eq!(node_b[0].word, words::PRESSURE_UNKNOWN);
            assert_eq!(node_b[0].key, Some(fleet::STALE_AFTER_MS));
            assert_eq!(node_b[1].word, words::FREE_MEMORY_UNKNOWN);
            assert_eq!(node_b[1].key, Some(fleet::STALE_AFTER_MS));
        }
        other => panic!("reader node must still refuse unproved stale_after_ms: {other:?}"),
    }
}

fn assert_widest_marks_preserve_snapshot_readiness_vetoes() {
    // 1. Stale head stays refused with MACHINE_NOT_READY keyed STALE_AFTER_MS even under widest marks.
    let mut rig = Rig::open(false, false);
    rig.serve_both();
    rig.report_and_observe(Some(100), Some(ram_cap(1_000, 500, 0)));
    set_vault(
        &mut rig.home,
        keys::MACHINE_PRESSURE_HIGH_PERMILLE,
        Value::Int(1_000),
    );
    set_vault(
        &mut rig.home,
        keys::MACHINE_FREE_FLOOR_PERMILLE,
        Value::Int(0),
    );
    rig.sync();
    rig.serve_node();
    rig.sync();

    rig.home.machine.later(61_000);
    let req = Request {
        threads: 2,
        memory_mib: 256,
        ..Request::default()
    };
    let wl = rig.pin_workload("widest-stale", req.clone(), true);
    let only_node = Limits {
        machines: vec![rig.node_id],
        ..Limits::default()
    };
    let ord = rig.place_order(wl, only_node, Wishes::default(), Wait::Open);
    rig.place_pass();
    match &rig.read_order(ord).state.state {
        OrderState::Open { blocked, .. } => {
            let node_b: Vec<_> = blocked
                .iter()
                .filter(|b| b.machine == Some(rig.node_id))
                .collect();
            assert_eq!(node_b.len(), 1);
            assert_eq!(node_b[0].word, words::MACHINE_NOT_READY);
            assert_eq!(node_b[0].key, Some(fleet::STALE_AFTER_MS));
        }
        other => panic!("stale head must refuse with machine_not_ready(stale_after_ms): {other:?}"),
    }

    // 2. Wrong-identity, future-dated, and threads-short heads stay refused under both widest marks.
    let mut rig2 = Rig::open(false, false);
    rig2.serve_both();
    rig2.report_and_observe(None, None);
    set_vault(
        &mut rig2.home,
        keys::MACHINE_PRESSURE_HIGH_PERMILLE,
        Value::Int(1_000),
    );
    set_vault(
        &mut rig2.home,
        keys::MACHINE_FREE_FLOOR_PERMILLE,
        Value::Int(0),
    );
    rig2.sync();
    rig2.serve_node();
    rig2.sync();
    let wl2 = rig2.pin_workload("widest-head-checks", req, true);
    let ord2 = rig2.place_order(
        wl2,
        Limits {
            machines: vec![rig2.node_id],
            ..Limits::default()
        },
        Wishes::default(),
        Wait::Open,
    );
    let now = rig2.home.now();
    let node_id = rig2.node_id;
    let rows = rig2.home.stored_rows();
    rig2.home.reopen();

    let (wrong_rep, wrong_state) = place_on_seeded_store(&rows, node_id, ord2, now, |snap| {
        snap.stamp.machine = test_id("wrong-machine");
    });
    assert!(wrong_rep.placed.is_empty());
    match wrong_state.state {
        OrderState::Open { blocked, .. } => {
            let b = blocked
                .iter()
                .find(|b| b.machine == Some(node_id))
                .expect("wrong-identity blocker");
            assert_eq!(b.word, words::MACHINE_NOT_READY);
            assert_eq!(b.key, None);
        }
        other => panic!("wrong-identity head must refuse with machine_not_ready(None): {other:?}"),
    }

    let (future_rep, future_state) = place_on_seeded_store(&rows, node_id, ord2, now, |snap| {
        snap.stamp.at = Moment(now + 30_000);
    });
    assert!(future_rep.placed.is_empty());
    match future_state.state {
        OrderState::Open { blocked, .. } => {
            let b = blocked
                .iter()
                .find(|b| b.machine == Some(node_id))
                .expect("future-dated blocker");
            assert_eq!(b.word, words::MACHINE_NOT_READY);
            assert_eq!(b.key, None);
        }
        other => panic!("future-dated head must refuse with machine_not_ready(None): {other:?}"),
    }

    let (threads_rep, threads_state) = place_on_seeded_store(&rows, node_id, ord2, now, |snap| {
        snap.load.threads = Some(Capacity {
            total: 16,
            free: 0,
            leased: 16,
            ceiling: 16,
        });
    });
    assert!(threads_rep.placed.is_empty());
    match threads_state.state {
        OrderState::Open { blocked, .. } => {
            let b = blocked
                .iter()
                .find(|b| b.machine == Some(node_id))
                .expect("threads shortage blocker");
            assert_eq!(b.word, words::MACHINE_NOT_READY);
            assert_eq!(b.key, None);
        }
        other => panic!("threads shortage must refuse with machine_not_ready(None): {other:?}"),
    }

    // Control: fresh valid head with missing pressure & RAM and sufficient threads places cleanly.
    let (ok_rep, ok_state) = place_on_seeded_store(&rows, node_id, ord2, now, |_| {});
    assert_eq!(ok_rep.placed, vec![(ord2, 1, node_id)]);
    assert_eq!(ok_state.state, OrderState::Placed { n: 1 });
}

fn assert_owner_served_peer_isolated_from_issuer_machine_settings() {
    // 1. Home never served, Second Owner runs LOOP_SERVE on node (the ONLY offer in view,
    //    stamped by an Owner), Vault=1000, Machine(home)=500, node reports 950 -> places cleanly.
    let mut rig = Rig::open(false, false);
    let second = make_second_owner(&mut rig, "Gil");
    set_vault(
        &mut rig.home,
        keys::MACHINE_PRESSURE_HIGH_PERMILLE,
        Value::Int(1_000),
    );
    let tight_home = rig.home.set_signed_at(
        None,
        keys::MACHINE_PRESSURE_HIGH_PERMILLE,
        SettingPlace::Machine(rig.home_id),
        Value::Int(500),
    );
    rig.home.done_or_confirmed(tight_home, &SETTING_SET);
    rig.sync();

    rig.scope.force_machine(Some(rig.node_id));
    let (bytes, _) = done(
        rig.node
            .call_signed(&second.key, jobs::LOOP_SERVE, &(), world()),
        &jobs::LOOP_SERVE,
    );
    let _: PassReport = decode(&bytes);
    rig.scope.force_machine(None);
    rig.sync();

    let offers: Vec<_> = rig
        .home
        .stored_rows()
        .into_iter()
        .filter(|(k, _)| k.table == pack_gpu_jobs::kinds::OFFER)
        .collect();
    rig.home.reopen();
    assert_eq!(offers.len(), 1);
    assert_eq!(
        offers[0].0,
        RowKey::by_id(pack_gpu_jobs::kinds::OFFER, rig.node_id)
    );
    assert_eq!(offers[0].1.stamp.who, second.person.into());

    rig.report_and_observe(Some(950), Some(ram_cap(1_000, 500, 0)));
    let wl = rig.pin_workload("owner-served-peer-vault-1000", Request::default(), true);
    let ord = rig.place_order(
        wl,
        Limits {
            machines: vec![rig.node_id],
            ..Limits::default()
        },
        Wishes::default(),
        Wait::Open,
    );
    rig.place_pass();
    let seen = rig.read_order(ord);
    assert_eq!(seen.state.state, OrderState::Placed { n: 1 });
    assert_eq!(seen.placements[0].1.machine, rig.node_id);

    // 2. Vice versa: Owner sets stricter Machine(node)=500 than Vault=1000, home never served,
    //    Second Owner runs LOOP_SERVE on node -> node is NOT opened by home's wider 1000!
    let mut rig2 = Rig::open(false, false);
    let second2 = make_second_owner(&mut rig2, "Hal");
    set_vault(
        &mut rig2.home,
        keys::MACHINE_PRESSURE_HIGH_PERMILLE,
        Value::Int(1_000),
    );
    let powers2 = [
        SETTING_SET,
        setting_key_power(&keys::MACHINE_PRESSURE_HIGH_PERMILLE).unwrap(),
    ];
    rig2.home
        .give(Holder::person(second2.person), None, &powers2, Reach::Vault);
    rig2.sync();
    let tight_node = rig2.node.set_signed_at(
        Some(second2.key),
        keys::MACHINE_PRESSURE_HIGH_PERMILLE,
        SettingPlace::Machine(rig2.node_id),
        Value::Int(500),
    );
    rig2.node.done_or_confirmed(tight_node, &SETTING_SET);

    rig2.scope.force_machine(Some(rig2.node_id));
    let (bytes2, _) = done(
        rig2.node
            .call_signed(&second2.key, jobs::LOOP_SERVE, &(), world()),
        &jobs::LOOP_SERVE,
    );
    let _: PassReport = decode(&bytes2);
    rig2.scope.force_machine(None);
    rig2.sync();

    rig2.report_and_observe(Some(700), Some(ram_cap(1_000, 500, 0)));
    let wl2 = rig2.pin_workload("owner-served-peer-strict-node", Request::default(), true);
    let ord2 = rig2.place_order(
        wl2,
        Limits {
            machines: vec![rig2.node_id],
            ..Limits::default()
        },
        Wishes::default(),
        Wait::Open,
    );
    rig2.place_pass();
    match &rig2.read_order(ord2).state.state {
        OrderState::Open { blocked, .. } => {
            let ws: Vec<Name> = blocked
                .iter()
                .filter(|b| b.machine == Some(rig2.node_id))
                .map(|b| b.word.clone())
                .collect();
            assert_eq!(ws, vec![words::PRESSURE_HIGH]);
        }
        other => panic!("stricter Machine(node)=500 must not be opened by Vault=1000: {other:?}"),
    }

    // 3. Delegate route: node's own machine writes Machine(node)=500, home never served,
    //    Second Owner runs LOOP_SERVE on node -> local delegate taint is NOT erased by Vault=1000!
    let mut rig3 = Rig::open(false, false);
    let second3 = make_second_owner(&mut rig3, "Ivy");
    set_vault(
        &mut rig3.home,
        keys::MACHINE_PRESSURE_HIGH_PERMILLE,
        Value::Int(1_000),
    );
    let powers = [
        SETTING_SET,
        setting_key_power(&keys::MACHINE_PRESSURE_HIGH_PERMILLE).unwrap(),
    ];
    rig3.home
        .give(Holder::machine(rig3.node_id), None, &powers, Reach::Vault);
    rig3.sync();
    let del = rig3.node.set_signed_at(
        None,
        keys::MACHINE_PRESSURE_HIGH_PERMILLE,
        SettingPlace::Machine(rig3.node_id),
        Value::Int(500),
    );
    rig3.node.done_or_confirmed(del, &SETTING_SET);

    rig3.scope.force_machine(Some(rig3.node_id));
    let (bytes3, _) = done(
        rig3.node
            .call_signed(&second3.key, jobs::LOOP_SERVE, &(), world()),
        &jobs::LOOP_SERVE,
    );
    let _: PassReport = decode(&bytes3);
    rig3.scope.force_machine(None);
    rig3.sync();

    rig3.report_and_observe(Some(100), Some(ram_cap(1_000, 500, 0)));
    let wl3 = rig3.pin_workload("owner-served-peer-delegate-node", Request::default(), true);
    let ord3 = rig3.place_order(
        wl3,
        Limits {
            machines: vec![rig3.node_id],
            ..Limits::default()
        },
        Wishes::default(),
        Wait::Open,
    );
    rig3.place_pass();
    match &rig3.read_order(ord3).state.state {
        OrderState::Open { blocked, .. } => {
            let ws: Vec<Name> = blocked
                .iter()
                .filter(|b| b.machine == Some(rig3.node_id))
                .map(|b| b.word.clone())
                .collect();
            assert_eq!(ws, vec![words::PRESSURE_UNKNOWN]);
        }
        other => panic!("Machine(node) delegate taint must not be opened by Vault=1000: {other:?}"),
    }
}

#[test]
fn admission_hold_three_defect_regressions() {
    assert_unmeasured_legacy_ignores_unproved_marks();
    assert_widest_marks_preserve_snapshot_readiness_vetoes();
    assert_owner_served_peer_isolated_from_issuer_machine_settings();
}
