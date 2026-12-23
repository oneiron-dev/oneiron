//! Integration tests for `fleet-change-who-takes-work`:
//! - `pause_and_resume_seen`: delegated operator (`setting.key.gpu.machine.execution` only),
//!   optional reason visible to eligible pickers (and hidden from ineligible ones),
//!   immediate pause fence while running work continues undisturbed, `on` ineffective
//!   before fresh acknowledgement, stale revision refusals, and standing overrides
//!   (retirement `draining`, readiness, Owner direct pause).
//! - `clear_matches_incident`: `gpu.machine.drained` (list + per-id for home machines &
//!   leased box `Id`s, missing/clear/drained distinction, place scoping), conditional
//!   `gpu.machine.clear_incident` reusing `clear_drain`, stale/equal/future stamp refusals
//!   (`gpu.incident_stale`), toggling execution never clears a safety incident, and newer
//!   trips never absolved by prior clears.
//! - `paired_machine_role_launch_under_rule_a`: paired machine's own `setting.set` +
//!   person-signed `gpu.machine.switch` + `gpu.machine.switch_ack` launches role-bearing
//!   orders when Home itself stays off.
//! - `machine_acting_alone_and_foreign_slot_refused`: machine alone proves nothing (even
//!   with `setting.key.gpu.machine.execution`), foreign slot refused, and replay after
//!   Owner direct pause refused.

use core_gate::core_body::part_a::setting::{SET, SlotValue};
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::decls::setting::{SettingPlace, Value};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, KindDecl, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
};
use pack_gpu_jobs::declaration::UNIT_OF_PAYER;
use pack_gpu_jobs::fleet::switch::incident::{
    ClearIncidentArgs, ClearIncidentOutcome, DrainedAsk, DrainedSeen, IncidentTarget,
    TargetDrainState,
};
use pack_gpu_jobs::fleet::switch::{
    CLEAR_INCIDENT, DRAINED, EXECUTION_KEY_POWER, INCIDENT_STALE, SWITCH, SWITCH_ACK, SWITCH_STALE,
    SwitchAckArgs, SwitchMode, SwitchRequest, SwitchStatus,
};
use pack_gpu_jobs::forms::{names as form, *};
use pack_gpu_jobs::{body, declaration, fleet, jobs, keys, ports, scope_bounds, verbs, words};
use proofs_host::{Build, Unit, UnitClass, Vault, decode, done, refused, setting_key_power};
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const FILLER: Name = Name::new("test-switch-scope");
const EFFECT: Name = Name::new("test-switch-scope.run");
const RENTAL: Name = Name::new("test-switch-scope.rental");
const ROLE: &str = "training";

fn id(tag: &str) -> Id {
    Id::of(Purpose::new("test-switch.id"), &[tag.as_bytes()])
}

fn world(tag: &str) -> Place {
    Place::whole_world(id(tag))
}

fn vault_place() -> Place {
    core_vault::log::log_place()
}

fn bytes(value: &impl Serialize) -> Vec<u8> {
    postcard::to_allocvec(value).unwrap()
}

fn filler_decl() -> Declaration {
    let mut d = Declaration::new(FILLER, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.ports_filled = vec![ports::SCOPE, ports::RENT];
    d.kinds = vec![KindDecl::new(RENTAL, RENTAL, Shape::Table)];
    d.effects = vec![EffectDecl {
        name: EFFECT,
        guarded: false,
    }];
    let write = |name, input, output| {
        VerbDecl::write(
            name,
            input,
            output,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[EFFECT],
        )
    };
    d.verbs = vec![
        VerbDecl::read(
            Name::new("test-switch-scope.describe"),
            form::NOTHING,
            form::SCOPE_FACTS,
        )
        .filling(ports::SCOPE, ports::SCOPE_DESCRIBE),
        write(
            Name::new("test-switch-scope.launch"),
            form::SCOPE_LAUNCH,
            form::SCOPE_STATE,
        )
        .filling(ports::SCOPE, ports::SCOPE_LAUNCH),
        VerbDecl::read(
            Name::new("test-switch-scope.status"),
            form::SCOPE_KEY,
            form::SCOPE_STATE,
        )
        .filling(ports::SCOPE, ports::SCOPE_LOOK_UP),
        write(
            Name::new("test-switch-scope.stop"),
            form::SCOPE_KEY,
            form::SCOPE_STATE,
        )
        .filling(ports::SCOPE, ports::SCOPE_STOP),
        VerbDecl::read(
            Name::new("test-switch-scope.output"),
            form::SCOPE_OUTPUT_ASK,
            form::SCOPE_OUTPUT_BYTES,
        )
        .filling(ports::SCOPE, ports::SCOPE_OUTPUT),
        write(
            Name::new("test-switch-scope.forget"),
            form::SCOPE_KEY,
            form::SCOPE_STATE,
        )
        .filling(ports::SCOPE, ports::SCOPE_FORGET),
        VerbDecl::read(
            Name::new("test-switch-scope.quote"),
            form::RENT_QUOTE_ASK,
            form::RENT_TERMS,
        )
        .filling(ports::RENT, ports::RENT_QUOTE),
        write(
            Name::new("test-switch-scope.up"),
            form::RENT_UP,
            form::RENT_STATE,
        )
        .filling(ports::RENT, ports::RENT_UP),
        VerbDecl::read(
            Name::new("test-switch-scope.lookup"),
            form::RENT_LOOK_UP,
            form::RENT_STATE,
        )
        .filling(ports::RENT, ports::RENT_LOOK_UP),
        write(
            Name::new("test-switch-scope.down"),
            form::RENT_DOWN,
            form::RENT_STATE,
        )
        .filling(ports::RENT, ports::RENT_DOWN),
    ];
    d.grant_asked.powers = d.verbs.iter().map(|v| v.name.clone()).collect();
    d
}

#[derive(Default)]
struct ScopeStateMock {
    machine: Option<Id>,
    node_id: Option<Id>,
    ready: bool,
    drained_since: Option<Moment>,
    launches: Vec<Id>,
    stops: Vec<Id>,
    states: BTreeMap<Id, ScopeState>,
    rented_machine: Option<Id>,
}

impl ScopeStateMock {
    fn describe(&self) -> ScopeFacts {
        let machine = self.machine.expect("machine id set");
        let is_node = self.node_id == Some(machine);
        let running: Vec<RunningHere> = if is_node {
            self.states
                .iter()
                .filter_map(|(&key, st)| match st {
                    ScopeState::Running { cutoff_at } => Some(RunningHere {
                        key,
                        cutoff_at: *cutoff_at,
                    }),
                    _ => None,
                })
                .collect()
        } else {
            Vec::new()
        };
        ScopeFacts {
            machine,
            scopes: vec![FILLER],
            bounds: REQUIRE_DEFAULT
                .iter()
                .chain(scope_bounds::MINIMUM_CONTRACT)
                .cloned()
                .collect(),
            tools: vec![],
            warm: vec![],
            devices: vec![],
            threads_total: 4,
            threads_free: 4u32.saturating_sub(running.len() as u32),
            memory_total_mib: 1024,
            memory_free_mib: 1024,
            disk_free_mib: 4096,
            running,
            ended: vec![],
            ready: if is_node { self.ready } else { true },
            drained_since: if is_node { self.drained_since } else { None },
        }
    }
}

struct MockFiller(Arc<Mutex<ScopeStateMock>>);

impl CompiledBody for MockFiller {
    fn pin(&self) -> Pin {
        filler_decl().pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        _core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let data = decode::<ActInput>(input).args;
        let mut s = self.0.lock().unwrap();
        let output = match name.as_str() {
            "test-switch-scope.describe" => bytes(&s.describe()),
            "test-switch-scope.launch" => {
                let ask = decode::<ScopeLaunch>(&data);
                s.launches.push(ask.key);
                let running = ScopeState::Running { cutoff_at: None };
                s.states.insert(ask.key, running.clone());
                bytes(&running)
            }
            "test-switch-scope.status" => {
                let ask = decode::<ScopeKey>(&data);
                let st = s
                    .states
                    .get(&ask.key)
                    .cloned()
                    .unwrap_or(ScopeState::NotKnown);
                bytes(&st)
            }
            "test-switch-scope.stop" => {
                let ask = decode::<ScopeKey>(&data);
                s.stops.push(ask.key);
                let ended = ScopeState::Ended {
                    end: End {
                        cause: words::STOPPED,
                        occupied_ms: 10,
                        exit: None,
                        checkpoint: None,
                    },
                    outputs: vec![],
                };
                s.states.insert(ask.key, ended.clone());
                bytes(&ended)
            }
            "test-switch-scope.output" => b"ok".to_vec(),
            "test-switch-scope.forget" => bytes(&ScopeState::NotKnown),
            "test-switch-scope.quote" => bytes(&RentTerms {
                class: "small".into(),
                region: "us".into(),
                rate: 1,
                startup_ms: 1_000,
                teardown_ms: 1_000,
                rounding_ms: 1_000,
                provider_ends_box: true,
                quoted_at: cx.at,
                kept_disk_rate: None,
            }),
            "test-switch-scope.up" => bytes(&RentState::Up {
                resource: "box-res".into(),
                rate: 1,
                machine: s.rented_machine,
            }),
            "test-switch-scope.lookup" => bytes(&RentState::Up {
                resource: "box-res".into(),
                rate: 1,
                machine: s.rented_machine,
            }),
            "test-switch-scope.down" => bytes(&RentState::Gone {
                billed_ms: Some(1_000),
            }),
            other => panic!("unexpected mock filler call {other}"),
        };
        Ok(Answer {
            batch: Batch::new(),
            output,
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn set_vault_setting(v: &mut Vault, key: Name, value: Value) {
    let ans = v.set(None, key, value);
    v.done_or_confirmed(ans, &SET);
}

fn pin_workload(v: &mut Vault, at: Place, spec: &[u8]) -> Id {
    let pin = WorkloadPin {
        spec: spec.to_vec(),
        scope_form: FILLER,
        args: vec![],
        request: Request {
            threads: 1,
            ..Default::default()
        },
        network: NETWORK_NONE,
        require: vec![],
        outputs: vec![],
        retry_safe: false,
        resumable: false,
    };
    let r: WorkloadRef = v.owner(verbs::WORKLOAD_PIN, &pin, at);
    r.workload
}

fn place_order(v: &mut Vault, workload: Id, at: Place, role: &str) -> Id {
    let args = PlaceArgs {
        workload,
        request: None,
        cutoff_ms: None,
        limits: Limits::default(),
        wishes: Wishes {
            role: role.into(),
            ..Default::default()
        },
        class: OrderClass::Normal,
        wait: Wait::Open,
        retry_on: vec![],
        rent_from: None,
        after: None,
        output_to: None,
    };
    let out: OrderOutcome = v.owner(verbs::ORDER_PLACE, &args, at);
    out.order
}

fn read_order(v: &mut Vault, order: Id, at: Place) -> OrderSeen {
    v.owner(verbs::ORDER_READ, &OrderRef { order }, at)
}

fn apply_switch_on_machine(node: &mut Vault, machine_id: Id, req: &SwitchStatus) -> SwitchStatus {
    let set_args = SlotValue {
        key: keys::MACHINE_EXECUTION,
        place: SettingPlace::Machine(machine_id),
        value: Value::Name(req.mode.as_setting_name()),
    };
    done(node.as_this_machine(SET, &set_args, vault_place()), &SET);
    let ack_args = SwitchAckArgs {
        machine: machine_id,
        request: req.request,
        mode: req.mode,
    };
    let (out, receipt) = done(
        node.as_this_machine(SWITCH_ACK, &ack_args, vault_place()),
        &SWITCH_ACK,
    );
    assert_eq!(receipt.actor, Holder::machine(machine_id));
    decode(&out)
}

fn serve_node(node: &mut Vault, at: Place) -> PassReport {
    let (out, _) = done(
        node.as_this_machine(jobs::LOOP_SERVE, &(), at),
        &jobs::LOOP_SERVE,
    );
    decode(&out)
}

fn place_home(home: &mut Vault, at: Place) -> PassReport {
    let (out, _) = done(
        home.owner_answer(jobs::LOOP_PLACE, &(), at),
        &jobs::LOOP_PLACE,
    );
    decode(&out)
}

fn sync(home: &mut Vault, node: &mut Vault) {
    home.exchange_after_an_erase_with(node);
}

fn advance_both(home: &mut Vault, node: &mut Vault, ms: u64) {
    home.tick_after(ms);
    node.tick_after(ms);
    sync(home, node);
}

fn setup_two_machines(at: Place) -> (Vault, Vault, Arc<Mutex<ScopeStateMock>>, Id) {
    let mock = Arc::new(Mutex::new(ScopeStateMock::default()));
    let build = Build::default()
        .with_pack(declaration(), body())
        .with_pack(filler_decl(), MockFiller(mock.clone()));
    let mut home = Vault::open(build);
    home.install(&declaration());
    home.install(&filler_decl());
    home.never_ask_for_reversible_work();

    // Keep placing/serving loops quiet so tests drive them explicitly while `gpu.machine.observe`
    // publishes reported fleet samples on short ticks.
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
    set_vault_setting(&mut home, keys::LOOP_PLACE_EVERY, slow.clone());
    set_vault_setting(&mut home, keys::LOOP_SERVE_EVERY, slow);
    set_vault_setting(&mut home, fleet::EVERY, fast_obs);
    set_vault_setting(
        &mut home,
        keys::SCOPE_FILLED_BY,
        Value::Text(FILLER.as_str().into()),
    );

    let mut node = home.pair_a_second_machine();
    let node_holder = node.this_machine();
    let node_id = node_holder.id;
    mock.lock().unwrap().machine = Some(node_id);
    mock.lock().unwrap().node_id = Some(node_id);
    mock.lock().unwrap().ready = true;
    mock.lock().unwrap().rented_machine = Some(node_id);

    // Grant the paired node ONLY the powers it needs to serve, set its own execution slot, and ack.
    home.give(
        node_holder,
        None,
        &[
            SET,
            setting_key_power(&keys::MACHINE_EXECUTION).expect("setting key power"),
            SWITCH_ACK,
            jobs::LOOP_SERVE,
        ],
        Reach::Vault,
    );
    home.give_a_full_copy(&mut node);

    // Initial serving pass publishes node's offer (with execution = off) at `at`.
    serve_node(&mut node, at);
    sync(&mut home, &mut node);

    (home, node, mock, node_id)
}

#[test]
fn pause_and_resume_seen() {
    let p = world("work");
    let (mut home, mut node, mock, node_id) = setup_two_machines(p);
    let other_place = world("other");

    // 1. Delegated operator Bob holds ONLY `setting.key.gpu.machine.execution` — NO second power.
    let bob = home.let_in("bob", Some(p));
    let carol = home.let_in("carol", Some(other_place));
    let exec_power = setting_key_power(&keys::MACHINE_EXECUTION).unwrap();
    assert_eq!(exec_power, EXECUTION_KEY_POWER);
    home.give(
        Holder::person(bob.person),
        None,
        &[exec_power.clone()],
        Reach::Vault,
    );
    // Eligible picker at `p` gets `gpu.machine.drained`; carol at `other_place` also gets `gpu.machine.drained`.
    home.give(Holder::person(bob.person), None, &[DRAINED], Reach::At(p));
    home.give(
        Holder::person(carol.person),
        None,
        &[DRAINED],
        Reach::At(other_place),
    );

    // Unprivileged member Carol (without `setting.key.gpu.machine.execution`) is refused.
    let unauth = refused(home.call_as(
        &carol.key,
        SWITCH,
        &SwitchRequest {
            machine: node_id,
            expected_revision: None,
            mode: SwitchMode::On,
            reason: None,
        },
        vault_place(),
    ));
    assert_eq!(unauth.word, core_grant::words::MISSING_POWER);

    // Narrow-place operator (holding `setting.key.gpu.machine.execution` only at `other_place`,
    // not vault-wide) cannot hijack a machine's vault-level switch row into `other_place`.
    let dave = home.let_in("dave", Some(other_place));
    home.give(
        Holder::person(dave.person),
        None,
        &[exec_power],
        Reach::At(other_place),
    );
    let narrow_refusal = refused(home.call_as(
        &dave.key,
        SWITCH,
        &SwitchRequest {
            machine: node_id,
            expected_revision: None,
            mode: SwitchMode::On,
            reason: None,
        },
        other_place,
    ));
    assert_eq!(narrow_refusal.word, Name::new("gate.outside_the_place"));

    // Publish a snapshot with a mount in `p` so `bob` at `p` is an eligible picker for `node_id`
    // while `carol` at `other_place` is NOT.
    home.give(
        Holder::machine(node_id),
        None,
        &[fleet::REPORT],
        Reach::Vault,
    );
    sync(&mut home, &mut node);
    let sample = fleet::snapshot::Sample {
        stamp: fleet::snapshot::Stamp {
            machine: node_id,
            membership: 1,
            boot: 1,
            seq: 1,
            at: Moment(node.now()),
        },
        load: fleet::snapshot::Load {
            threads: Some(fleet::snapshot::Capacity {
                total: 4,
                free: 4,
                leased: 0,
                ceiling: 4,
            }),
            ram: Some(fleet::snapshot::Capacity {
                total: 1024,
                free: 900,
                leased: 0,
                ceiling: 1024,
            }),
            unheld_mib: Some(0),
            load_milli: Some(100),
            pressure: Some(100),
            cards: vec![],
            running: vec![],
            strengths: vec![],
        },
        probes: vec![fleet::snapshot::Probe {
            mount: fleet::snapshot::Mount {
                id: id("mnt-p"),
                role: Name::new("scratch"),
                volume: id("vol-p"),
                lane: p,
                floor: 0,
                booked: 0,
                quota: None,
            },
            elapsed_ms: 5,
            result: Some(fleet::snapshot::Reading {
                total: 1000,
                free: 900,
                used: 100,
                folders: vec![],
            }),
        }],
    };
    done(
        node.as_this_machine(fleet::REPORT, &sample, p),
        &fleet::REPORT,
    );
    sync(&mut home, &mut node);
    // Keep snapshot fresh through subsequent ticks and run `gpu.machine.observe` to publish HEAD.
    set_vault_setting(&mut home, fleet::STALE_AFTER_MS, Value::Int(3_600_000));
    advance_both(&mut home, &mut node, 2_000);

    // 2. Delegated operator Bob requests `On` with NO reason (optional reason!).
    let (out, _) = done(
        home.call_as(
            &bob.key,
            SWITCH,
            &SwitchRequest {
                machine: node_id,
                expected_revision: None,
                mode: SwitchMode::On,
                reason: None,
            },
            vault_place(),
        ),
        &SWITCH,
    );
    let req_on: SwitchStatus = decode(&out);
    assert_eq!(req_on.mode, SwitchMode::On);
    assert_eq!(req_on.reason, None);
    assert!(!req_on.acked);

    // Place order 1 BEFORE acknowledgement: `on` is NOT effective before fresh ack!
    let w = pin_workload(&mut home, p, b"job-1");
    let order1 = place_order(&mut home, w, p, "");
    place_home(&mut home, p);
    let seen1_before = read_order(&mut home, order1, p);
    assert!(
        matches!(seen1_before.state.state, OrderState::Open { .. }),
        "unacked On must not place work: {:?}",
        seen1_before.state.state
    );

    // 3. Target machine applies `setting.set` at its own slot and acknowledges `req_on`.
    sync(&mut home, &mut node);
    let acked_on = apply_switch_on_machine(&mut node, node_id, &req_on);
    assert!(acked_on.acked);
    let rev_on = acked_on.applied_revision.expect("applied setting act id");
    assert_eq!(acked_on.revision, rev_on);
    serve_node(&mut node, p); // publishes offer with execution=on
    sync(&mut home, &mut node);

    // Now home places order 1 and node launches it.
    place_home(&mut home, p);
    sync(&mut home, &mut node);
    serve_node(&mut node, p);
    sync(&mut home, &mut node);
    assert_eq!(mock.lock().unwrap().launches.len(), 1);
    let running_key = mock.lock().unwrap().launches[0];

    // 4. Stale expected revision (`None`) is refused with `gpu.switch_stale`.
    let stale = refused(home.owner_answer(
        SWITCH,
        &SwitchRequest {
            machine: node_id,
            expected_revision: None,
            mode: SwitchMode::Paused,
            reason: Some("stale try".into()),
        },
        vault_place(),
    ));
    assert_eq!(stale.word, SWITCH_STALE);

    // 5. Pause with optional reason fences NEW placement immediately while running work continues undisturbed!
    let req_pause: SwitchStatus = home.owner(
        SWITCH,
        &SwitchRequest {
            machine: node_id,
            expected_revision: Some(rev_on),
            mode: SwitchMode::Paused,
            reason: Some("updating driver".into()),
        },
        vault_place(),
    );
    assert_eq!(req_pause.mode, SwitchMode::Paused);
    assert_eq!(req_pause.reason.as_deref(), Some("updating driver"));
    assert!(!req_pause.acked);

    // Eligible picker Bob at `p` sees the optional reason; ineligible Carol at `other_place` sees Missing/None!
    let bob_view: DrainedSeen = decode(
        &done(
            home.call_as(
                &bob.key,
                DRAINED,
                &DrainedAsk {
                    targets: vec![IncidentTarget::machine(node_id)],
                },
                p,
            ),
            &DRAINED,
        )
        .0,
    );
    assert_eq!(bob_view.entries.len(), 1);
    assert_eq!(
        bob_view.entries[0]
            .switch
            .as_ref()
            .and_then(|s| s.reason.as_deref()),
        Some("updating driver")
    );
    let carol_view: DrainedSeen = decode(
        &done(
            home.call_as(
                &carol.key,
                DRAINED,
                &DrainedAsk {
                    targets: vec![IncidentTarget::machine(node_id)],
                },
                other_place,
            ),
            &DRAINED,
        )
        .0,
    );
    assert_eq!(carol_view.entries.len(), 1);
    assert_eq!(carol_view.entries[0].state, TargetDrainState::Missing);
    assert!(carol_view.entries[0].switch.is_none());

    // Place order 2 BEFORE node even hears about the pause -> fenced immediately!
    let order2 = place_order(&mut home, w, p, "");
    place_home(&mut home, p);
    let seen2_fenced = read_order(&mut home, order2, p);
    assert!(
        matches!(
            &seen2_fenced.state.state,
            OrderState::Open { blocked, .. } if blocked.iter().any(|b| b.word == words::EXECUTION_OFF)
        ),
        "pending pause must fence new placement immediately: {:?}",
        seen2_fenced.state.state
    );
    // Existing running work continues undisturbed (never stopped!).
    assert!(mock.lock().unwrap().stops.is_empty());

    // Node receives pause, applies `paused`, acks, and existing work completes undisturbed!
    sync(&mut home, &mut node);
    let acked_pause = apply_switch_on_machine(&mut node, node_id, &req_pause);
    let rev_paused = acked_pause.applied_revision.unwrap();
    mock.lock().unwrap().states.insert(
        running_key,
        ScopeState::Ended {
            end: End {
                cause: words::EXITED,
                occupied_ms: 1_000,
                exit: Some(0),
                checkpoint: None,
            },
            outputs: vec![],
        },
    );
    serve_node(&mut node, p);
    sync(&mut home, &mut node);
    place_home(&mut home, p);
    assert_eq!(
        read_order(&mut home, order1, p).state.state,
        OrderState::Done
    );
    assert!(mock.lock().unwrap().stops.is_empty());

    // 6. Resume (`On`) with no reason: not effective before fresh ack, then takes order 2 after ack!
    let req_resume: SwitchStatus = home.owner(
        SWITCH,
        &SwitchRequest {
            machine: node_id,
            expected_revision: Some(rev_paused),
            mode: SwitchMode::On,
            reason: None,
        },
        vault_place(),
    );
    assert!(!req_resume.acked);
    // Competing switch with stale `rev_paused` while `req_resume` is pending is refused!
    let race = refused(home.owner_answer(
        SWITCH,
        &SwitchRequest {
            machine: node_id,
            expected_revision: Some(rev_paused),
            mode: SwitchMode::Paused,
            reason: None,
        },
        vault_place(),
    ));
    assert_eq!(race.word, SWITCH_STALE);

    // Before ack, order 2 still waits!
    place_home(&mut home, p);
    assert!(matches!(
        read_order(&mut home, order2, p).state.state,
        OrderState::Open { .. }
    ));

    // After fresh ack + serve, order 2 is placed and launched!
    sync(&mut home, &mut node);
    let acked_resume = apply_switch_on_machine(&mut node, node_id, &req_resume);
    assert!(acked_resume.acked);
    serve_node(&mut node, p);
    sync(&mut home, &mut node);
    place_home(&mut home, p);
    sync(&mut home, &mut node);
    serve_node(&mut node, p);
    assert_eq!(mock.lock().unwrap().launches.len(), 2);

    // 7. Independent readiness (`!ready`), Owner pause (`paused`), and retirement (`draining`) STILL WIN!
    mock.lock().unwrap().ready = false;
    serve_node(&mut node, p);
    sync(&mut home, &mut node);
    let order3 = place_order(&mut home, w, p, "");
    place_home(&mut home, p);
    assert!(
        matches!(
            read_order(&mut home, order3, p).state.state,
            OrderState::Open { ref blocked, .. } if blocked.iter().any(|b| b.word == words::MACHINE_NOT_READY)
        ),
        "readiness must still win"
    );

    mock.lock().unwrap().ready = true;
    // Independent retirement fence (`draining`) wins even when switch row still holds acked `On`!
    done(
        node.as_this_machine(
            SET,
            &SlotValue {
                key: keys::MACHINE_EXECUTION,
                place: SettingPlace::Machine(node_id),
                value: Value::Name(Name::new("draining")),
            },
            vault_place(),
        ),
        &SET,
    );
    serve_node(&mut node, p);
    sync(&mut home, &mut node);
    place_home(&mut home, p);
    assert!(
        matches!(
            read_order(&mut home, order3, p).state.state,
            OrderState::Open { ref blocked, .. } if blocked.iter().any(|b| b.word == words::MACHINE_DRAINING)
        ),
        "independent retirement fence must still win"
    );

    // Owner direct pause at `Machine(home_id)` wins over an acknowledged `SwitchMode::On` on home!
    let home_id = home.this_machine().id;
    let home_holder = home.this_machine();
    home.give(
        home_holder,
        None,
        &[SET, EXECUTION_KEY_POWER, SWITCH_ACK],
        Reach::Vault,
    );
    mock.lock().unwrap().machine = Some(home_id);
    let _req_home_on: SwitchStatus = home.owner(
        SWITCH,
        &SwitchRequest {
            machine: home_id,
            expected_revision: None,
            mode: SwitchMode::On,
            reason: None,
        },
        vault_place(),
    );
    let _ = home.host().drive_machine_switch();
    // Publish home's `on` offer first, then Owner directly pauses `home_id`:
    // direct Owner pause MUST fence immediately even BEFORE `home` runs `LOOP_SERVE` again!
    done(
        home.owner_answer(jobs::LOOP_SERVE, &(), p),
        &jobs::LOOP_SERVE,
    );
    let owner_pause = home.set_signed_at(
        None,
        keys::MACHINE_EXECUTION,
        SettingPlace::Machine(home_id),
        Value::Name(Name::new("paused")),
    );
    home.done_or_confirmed(owner_pause, &SET);
    place_home(&mut home, p);
    assert!(
        matches!(
            read_order(&mut home, order3, p).state.state,
            OrderState::Open { ref blocked, .. } if blocked.iter().any(|b| b.word == words::EXECUTION_OFF)
        ),
        "owner direct pause must fence immediately before LOOP_SERVE refreshes offer"
    );
    done(
        home.owner_answer(jobs::LOOP_SERVE, &(), p),
        &jobs::LOOP_SERVE,
    );
    place_home(&mut home, p);
    assert!(
        matches!(
            read_order(&mut home, order3, p).state.state,
            OrderState::Open { ref blocked, .. } if blocked.iter().any(|b| b.word == words::EXECUTION_OFF)
        ),
        "owner direct pause must still win after LOOP_SERVE"
    );
}

#[test]
fn clear_matches_incident() {
    let p = world("work-inc");
    let (mut home, mut node, mock, node_id) = setup_two_machines(p);
    let other_world = world("other-inc");

    // Bring node online cleanly via switch + ack.
    let req_on: SwitchStatus = home.owner(
        SWITCH,
        &SwitchRequest {
            machine: node_id,
            expected_revision: None,
            mode: SwitchMode::On,
            reason: None,
        },
        vault_place(),
    );
    sync(&mut home, &mut node);
    let acked_on = apply_switch_on_machine(&mut node, node_id, &req_on);
    let rev_on = acked_on.applied_revision.unwrap();
    serve_node(&mut node, p);
    sync(&mut home, &mut node);

    // 1. Trip a safety drain at t1.
    let t1 = Moment(home.now());
    mock.lock().unwrap().drained_since = Some(t1);
    serve_node(&mut node, p);
    sync(&mut home, &mut node);

    // `gpu.machine.drained` with empty targets lists the drained machine.
    let listed: DrainedSeen = home.owner(DRAINED, &DrainedAsk::default(), vault_place());
    assert_eq!(listed.entries.len(), 1);
    assert_eq!(listed.entries[0].target, IncidentTarget::machine(node_id));
    let inc1 = match &listed.entries[0].state {
        TargetDrainState::Drained(rec) => rec.clone(),
        other => panic!("expected Drained, got {other:?}"),
    };
    assert_eq!(inc1.tripped_at, t1);

    // Named query returns per-id results distinguishing Missing, Clear, and Drained.
    let unknown_id = id("no-such-machine");
    let per_id: DrainedSeen = home.owner(
        DRAINED,
        &DrainedAsk {
            targets: vec![
                IncidentTarget::machine(node_id),
                IncidentTarget::machine(unknown_id),
            ],
        },
        vault_place(),
    );
    assert_eq!(per_id.entries.len(), 2);
    assert!(matches!(
        per_id.entries[0].state,
        TargetDrainState::Drained(_)
    ));
    assert_eq!(per_id.entries[1].state, TargetDrainState::Missing);

    // 2. Toggling execution (`Paused` -> `On`) NEVER clears a safety incident!
    let req_p: SwitchStatus = home.owner(
        SWITCH,
        &SwitchRequest {
            machine: node_id,
            expected_revision: Some(rev_on),
            mode: SwitchMode::Paused,
            reason: None,
        },
        vault_place(),
    );
    sync(&mut home, &mut node);
    let ack_p = apply_switch_on_machine(&mut node, node_id, &req_p);
    sync(&mut home, &mut node);
    let req_r: SwitchStatus = home.owner(
        SWITCH,
        &SwitchRequest {
            machine: node_id,
            expected_revision: ack_p.applied_revision,
            mode: SwitchMode::On,
            reason: None,
        },
        vault_place(),
    );
    sync(&mut home, &mut node);
    let _ack_r = apply_switch_on_machine(&mut node, node_id, &req_r);
    serve_node(&mut node, p);
    sync(&mut home, &mut node);

    let w = pin_workload(&mut home, p, b"inc-job");
    let order1 = place_order(&mut home, w, p, "");
    place_home(&mut home, p);
    assert!(
        matches!(
            read_order(&mut home, order1, p).state.state,
            OrderState::Open { ref blocked, .. } if blocked.iter().any(|b| b.word == words::MACHINE_DRAINING)
        ),
        "toggling execution must never clear a safety incident"
    );

    // 3. Stale, equal, future, or mismatched incident clear -> refused `gpu.incident_stale`!
    let equal_stamp = refused(home.owner_answer(
        CLEAR_INCIDENT,
        &ClearIncidentArgs {
            target: IncidentTarget::machine(node_id),
            incident: inc1.incident,
            tripped_at: inc1.tripped_at,
            clear_at: Some(t1),
        },
        p,
    ));
    assert_eq!(equal_stamp.word, INCIDENT_STALE);

    let stale_stamp = refused(home.owner_answer(
        CLEAR_INCIDENT,
        &ClearIncidentArgs {
            target: IncidentTarget::machine(node_id),
            incident: inc1.incident,
            tripped_at: inc1.tripped_at,
            clear_at: Some(Moment(t1.0.saturating_sub(1))),
        },
        p,
    ));
    assert_eq!(stale_stamp.word, INCIDENT_STALE);

    let future_stamp = refused(home.owner_answer(
        CLEAR_INCIDENT,
        &ClearIncidentArgs {
            target: IncidentTarget::machine(node_id),
            incident: inc1.incident,
            tripped_at: inc1.tripped_at,
            clear_at: Some(Moment(home.now() + 60_000)),
        },
        p,
    ));
    assert_eq!(future_stamp.word, INCIDENT_STALE);

    let wrong_id = refused(home.owner_answer(
        CLEAR_INCIDENT,
        &ClearIncidentArgs {
            target: IncidentTarget::machine(node_id),
            incident: id("wrong-incident"),
            tripped_at: inc1.tripped_at,
            clear_at: None,
        },
        p,
    ));
    assert_eq!(wrong_id.word, INCIDENT_STALE);

    // 4. Matching clear at strictly later stamp succeeds (reusing `clear_drain` -> writes `gpu.drain_clear`).
    advance_both(&mut home, &mut node, 5_000);
    let cleared1: ClearIncidentOutcome = home.owner(
        CLEAR_INCIDENT,
        &ClearIncidentArgs {
            target: IncidentTarget::machine(node_id),
            incident: inc1.incident,
            tripped_at: inc1.tripped_at,
            clear_at: None,
        },
        p,
    );
    assert_eq!(cleared1.incident, inc1.incident);
    assert!(cleared1.cleared_at > t1);

    // Sync clear to node -> node refreshes offer -> order1 now places and launches!
    sync(&mut home, &mut node);
    serve_node(&mut node, p);
    sync(&mut home, &mut node);
    let after_clear: DrainedSeen = home.owner(
        DRAINED,
        &DrainedAsk {
            targets: vec![IncidentTarget::machine(node_id)],
        },
        vault_place(),
    );
    assert!(matches!(
        after_clear.entries[0].state,
        TargetDrainState::Clear {
            last_cleared: Some(_)
        }
    ));
    place_home(&mut home, p);
    sync(&mut home, &mut node);
    serve_node(&mut node, p);
    sync(&mut home, &mut node);
    assert_eq!(mock.lock().unwrap().launches.len(), 1);

    // 5. Newer trip `inc2` at `t2 > cleared1.cleared_at`: replaying `inc1`'s clear NEVER absolves `inc2`!
    advance_both(&mut home, &mut node, 10_000);
    let t2 = Moment(home.now());
    assert!(t2 > cleared1.cleared_at);
    mock.lock().unwrap().drained_since = Some(t2);
    serve_node(&mut node, p);
    sync(&mut home, &mut node);
    let listed2: DrainedSeen = home.owner(DRAINED, &DrainedAsk::default(), vault_place());
    let inc2 = match &listed2.entries[0].state {
        TargetDrainState::Drained(rec) => rec.clone(),
        other => panic!("expected newer Drained, got {other:?}"),
    };
    assert_ne!(inc2.incident, inc1.incident);
    assert_eq!(inc2.tripped_at, t2);

    // Advance clocks past t2, then replay old inc1 -> STILL refused `gpu.incident_stale`!
    advance_both(&mut home, &mut node, 10_000);
    let replay_old = refused(home.owner_answer(
        CLEAR_INCIDENT,
        &ClearIncidentArgs {
            target: IncidentTarget::machine(node_id),
            incident: inc1.incident,
            tripped_at: inc1.tripped_at,
            clear_at: None,
        },
        p,
    ));
    assert_eq!(replay_old.word, INCIDENT_STALE);

    // Clear matching `inc2` at strictly later stamp succeeds.
    let cleared2: ClearIncidentOutcome = home.owner(
        CLEAR_INCIDENT,
        &ClearIncidentArgs {
            target: IncidentTarget::machine(node_id),
            incident: inc2.incident,
            tripped_at: inc2.tripped_at,
            clear_at: None,
        },
        p,
    );
    assert!(cleared2.cleared_at > t2);

    // 6. Leased incarnation keyed by box `Id`: rent a box in `p`, trip drain, verify `gpu.machine.drained`
    //    and `gpu.machine.clear_incident` by box `Id` + place scoping!
    let account = id("rent-acct");
    let owner = home.owner_person();
    let line =
        home.open_line_with_cap(owner, Unit::new(UnitClass::Cash, UNIT_OF_PAYER), p, 100_000);
    let mut accounts = BTreeMap::new();
    accounts.insert(
        format!("{FILLER}/{}", account.to_hex()),
        Value::List(vec![Value::Text(line.0.to_hex())]),
    );
    set_vault_setting(&mut home, keys::RENT_ACCOUNTS, Value::Map(accounts));
    let w_rent = pin_workload(&mut home, p, b"rent-job");
    let rent_order: OrderOutcome = home.owner(
        verbs::ORDER_PLACE,
        &PlaceArgs {
            workload: w_rent,
            request: None,
            cutoff_ms: Some(600_000),
            limits: Limits::default(),
            wishes: Wishes::default(),
            class: OrderClass::Normal,
            wait: Wait::Open,
            retry_on: vec![],
            rent_from: Some(line.0),
            after: None,
            output_to: None,
        },
        p,
    );
    let rent_args = RentArgs {
        order: rent_order.order,
        n: 1,
        provider: FILLER,
        account,
        class: "small".into(),
        region: "us".into(),
    };
    let quote: BoxQuote = home.owner(verbs::BOX_QUOTE, &rent_args, p);
    let frame = ActInput {
        payer: Some(line.0),
        amount: Some(quote.amount),
        args: bytes(&rent_args),
        ..ActInput::default()
    };
    let rent_ans = home.owner_frame(verbs::BOX_RENT, frame, p);
    home.done_or_confirmed(rent_ans, &verbs::BOX_RENT);
    let box_rows: Vec<(Vec<u8>, BoxRow)> = home
        .host()
        .gate()
        .store_snapshot()
        .scan(&pack_gpu_jobs::kinds::BOX, &[])
        .into_iter()
        .filter_map(|(k, row)| Some((k, row.read_in_form::<BoxRow>().ok()?)))
        .collect();
    assert_eq!(box_rows.len(), 1);
    let box_id = Id::from_stored(&box_rows[0].0).expect("box id");

    // Trip a newer drain t3 on the leased box's machine.
    advance_both(&mut home, &mut node, 5_000);
    let t3 = Moment(home.now());
    mock.lock().unwrap().drained_since = Some(t3);
    serve_node(&mut node, p);
    sync(&mut home, &mut node);

    // Named query by box `Id` at `p` returns Drained; at `other_world` returns Missing (scoped!).
    let leased_in_p: DrainedSeen = home.owner(
        DRAINED,
        &DrainedAsk {
            targets: vec![IncidentTarget::leased(box_id)],
        },
        p,
    );
    let box_inc = match &leased_in_p.entries[0].state {
        TargetDrainState::Drained(rec) => rec.clone(),
        other => panic!("expected leased box Drained in p, got {other:?}"),
    };
    assert_eq!(box_inc.target, IncidentTarget::leased(box_id));

    let bob_other = home.let_in("bob-other", Some(other_world));
    home.give(
        Holder::person(bob_other.person),
        None,
        &[DRAINED],
        Reach::At(other_world),
    );
    let leased_other: DrainedSeen = decode(
        &done(
            home.call_as(
                &bob_other.key,
                DRAINED,
                &DrainedAsk {
                    targets: vec![IncidentTarget::leased(box_id)],
                },
                other_world,
            ),
            &DRAINED,
        )
        .0,
    );
    assert_eq!(leased_other.entries[0].state, TargetDrainState::Missing);

    // Clear the leased incarnation incident by box `Id` at a strictly later stamp in `p`.
    advance_both(&mut home, &mut node, 5_000);
    let cleared_box: ClearIncidentOutcome = home.owner(
        CLEAR_INCIDENT,
        &ClearIncidentArgs {
            target: IncidentTarget::leased(box_id),
            incident: box_inc.incident,
            tripped_at: box_inc.tripped_at,
            clear_at: None,
        },
        p,
    );
    assert_eq!(cleared_box.target, IncidentTarget::leased(box_id));
    assert!(cleared_box.cleared_at > t3);
    let after_box_clear: DrainedSeen = home.owner(
        DRAINED,
        &DrainedAsk {
            targets: vec![IncidentTarget::leased(box_id)],
        },
        p,
    );
    assert!(matches!(
        after_box_clear.entries[0].state,
        TargetDrainState::Clear {
            last_cleared: Some(_)
        }
    ));
}

#[test]
fn paired_machine_role_launch_under_rule_a() {
    let p = world("role-lane");
    let (mut home, mut node, mock, node_id) = setup_two_machines(p);

    // Home machine stays OFF; configure work role + lane entry strictly for paired machine `node_id`.
    let w = pin_workload(&mut home, p, b"role-workload");
    set_vault_setting(
        &mut home,
        keys::MACHINE_WORK_ROLES,
        Value::List(vec![Value::Text(ROLE.into())]),
    );
    let mut lane_entries = BTreeMap::new();
    lane_entries.insert(
        format!("{}/{ROLE}", node_id.to_hex()),
        Value::List(vec![Value::Text(w.to_hex())]),
    );
    set_vault_setting(&mut home, keys::LANE_ENTRIES, Value::Map(lane_entries));

    // Delegated operator Bob (with ONLY `setting.key.gpu.machine.execution`) switches `node_id` On.
    let bob = home.let_in("bob-role", Some(p));
    home.give(
        Holder::person(bob.person),
        None,
        &[EXECUTION_KEY_POWER],
        Reach::Vault,
    );
    let (out, _) = done(
        home.call_as(
            &bob.key,
            SWITCH,
            &SwitchRequest {
                machine: node_id,
                expected_revision: None,
                mode: SwitchMode::On,
                reason: Some("enable training lane".into()),
            },
            vault_place(),
        ),
        &SWITCH,
    );
    let req: SwitchStatus = decode(&out);

    // Paired machine applies `setting.set` at its own slot and acks `req`.
    sync(&mut home, &mut node);
    let acked = apply_switch_on_machine(&mut node, node_id, &req);
    let rev = acked.applied_revision.unwrap();
    serve_node(&mut node, p);
    sync(&mut home, &mut node);

    // Owner checks `gpu.machine.admission` for `node_id`: Rule A proves epoch + ack + allowed!
    let adm: LaneAdmission = home.owner(
        verbs::MACHINE_ADMISSION,
        &AdmissionArgs {
            machine: node_id,
            role: ROLE.into(),
            place: p,
        },
        p,
    );
    assert_eq!(adm.epoch, Some(rev));
    assert_eq!(adm.ack, Some(rev));
    assert_eq!(adm.allowed, vec![w]);
    assert!(adm.blockers.is_empty(), "{:?}", adm.blockers);

    // Role-bearing order places onto `node_id` and LAUNCHES on `node_id`!
    let order = place_order(&mut home, w, p, ROLE);
    place_home(&mut home, p);
    sync(&mut home, &mut node);
    serve_node(&mut node, p);
    sync(&mut home, &mut node);
    assert_eq!(
        mock.lock().unwrap().launches.len(),
        1,
        "paired machine must launch role-bearing order under Rule A"
    );
    assert!(matches!(
        read_order(&mut home, order, p).state.state,
        OrderState::Placed { n: 1 }
    ));
}

#[test]
fn machine_acting_alone_and_foreign_slot_refused() {
    let p = world("alone-lane");
    let (mut home, mut node, mock, node_id) = setup_two_machines(p);
    let home_id = home.this_machine().id;

    let w = pin_workload(&mut home, p, b"alone-workload");
    set_vault_setting(
        &mut home,
        keys::MACHINE_WORK_ROLES,
        Value::List(vec![Value::Text(ROLE.into())]),
    );
    let mut lane_entries = BTreeMap::new();
    lane_entries.insert(
        format!("{}/{ROLE}", node_id.to_hex()),
        Value::List(vec![Value::Text(w.to_hex())]),
    );
    set_vault_setting(&mut home, keys::LANE_ENTRIES, Value::Map(lane_entries));
    sync(&mut home, &mut node);

    // 1. Machine cannot call `gpu.machine.switch` itself (even though it holds `setting.key.gpu.machine.execution`!).
    let machine_switch = refused(node.as_this_machine(
        SWITCH,
        &SwitchRequest {
            machine: node_id,
            expected_revision: None,
            mode: SwitchMode::On,
            reason: None,
        },
        vault_place(),
    ));
    assert_eq!(machine_switch.word, fleet::WRONG_MACHINE);

    // 2. Machine cannot forge a foreign machine's Setting slot!
    let forge_foreign = refused(node.as_this_machine(
        SET,
        &SlotValue {
            key: keys::MACHINE_EXECUTION,
            place: SettingPlace::Machine(home_id),
            value: Value::Name(Name::new("on")),
        },
        vault_place(),
    ));
    assert_eq!(forge_foreign.word, Name::new("gate.outside_the_place"));

    // 3. Machine cannot acknowledge another machine or a nonexistent request!
    let ack_foreign = refused(node.as_this_machine(
        SWITCH_ACK,
        &SwitchAckArgs {
            machine: home_id,
            request: id("fake-req"),
            mode: SwitchMode::On,
        },
        vault_place(),
    ));
    assert_eq!(ack_foreign.word, fleet::WRONG_MACHINE);

    let ack_no_req = refused(node.as_this_machine(
        SWITCH_ACK,
        &SwitchAckArgs {
            machine: node_id,
            request: id("fake-req"),
            mode: SwitchMode::On,
        },
        vault_place(),
    ));
    assert_eq!(ack_no_req.word, SWITCH_STALE);

    // 4. Machine sets its OWN `gpu.machine.execution = on` ALONE (no person-signed switch request):
    //    proves nothing -> admission has no epoch, role-bearing and plain orders MUST NOT launch!
    done(
        node.as_this_machine(
            SET,
            &SlotValue {
                key: keys::MACHINE_EXECUTION,
                place: SettingPlace::Machine(node_id),
                value: Value::Name(Name::new("on")),
            },
            vault_place(),
        ),
        &SET,
    );
    serve_node(&mut node, p);
    sync(&mut home, &mut node);

    let adm: LaneAdmission = home.owner(
        verbs::MACHINE_ADMISSION,
        &AdmissionArgs {
            machine: node_id,
            role: ROLE.into(),
            place: p,
        },
        p,
    );
    assert_eq!(adm.epoch, None);
    assert_eq!(adm.ack, None);
    assert!(adm.allowed.is_empty());

    let role_order = place_order(&mut home, w, p, ROLE);
    let plain_order = place_order(&mut home, w, p, "");
    place_home(&mut home, p);
    sync(&mut home, &mut node);
    serve_node(&mut node, p);
    sync(&mut home, &mut node);
    assert!(
        mock.lock().unwrap().launches.is_empty(),
        "machine acting alone must NEVER launch work"
    );
    assert!(matches!(
        read_order(&mut home, role_order, p).state.state,
        OrderState::Open { .. }
    ));
    assert!(matches!(
        read_order(&mut home, plain_order, p).state.state,
        OrderState::Open { .. }
    ));

    // 5. Replay attack after pause:
    //    Valid switch On -> machine becomes paused (`S2`) -> rogue machine sets On alone (`S3 != S1`)
    //    -> cannot re-ack `req_on` (`gpu.switch_stale`), and serving pass refuses launch because `S3 != ack.setting_act`!
    let req_on: SwitchStatus = home.owner(
        SWITCH,
        &SwitchRequest {
            machine: node_id,
            expected_revision: None,
            mode: SwitchMode::On,
            reason: None,
        },
        vault_place(),
    );
    sync(&mut home, &mut node);
    let acked = apply_switch_on_machine(&mut node, node_id, &req_on);
    assert!(acked.acked);

    // Machine transitions to `paused` (`S2`), then rogue machine sets `on` alone (`S3 != ack.setting_act`).
    done(
        node.as_this_machine(
            SET,
            &SlotValue {
                key: keys::MACHINE_EXECUTION,
                place: SettingPlace::Machine(node_id),
                value: Value::Name(Name::new("paused")),
            },
            vault_place(),
        ),
        &SET,
    );
    done(
        node.as_this_machine(
            SET,
            &SlotValue {
                key: keys::MACHINE_EXECUTION,
                place: SettingPlace::Machine(node_id),
                value: Value::Name(Name::new("on")),
            },
            vault_place(),
        ),
        &SET,
    );
    // Attempting to re-ack the already-acknowledged request is refused `gpu.switch_stale`!
    let reack = refused(node.as_this_machine(
        SWITCH_ACK,
        &SwitchAckArgs {
            machine: node_id,
            request: req_on.request,
            mode: SwitchMode::On,
        },
        vault_place(),
    ));
    assert_eq!(reack.word, SWITCH_STALE);

    serve_node(&mut node, p);
    sync(&mut home, &mut node);
    place_home(&mut home, p);
    sync(&mut home, &mut node);
    serve_node(&mut node, p);
    assert!(
        mock.lock().unwrap().launches.is_empty(),
        "rogue replay of old switch request after pause must NEVER launch"
    );
}
