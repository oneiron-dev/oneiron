//! Execution needs a person's signed switch and the target machine's fresh acknowledgement.

use crate::laboratory::{Rig, capacity, every, id, order_of, pin, reading, rent, scratch, world};
use core_gate::core_body::part_a::setting::{SET, SlotValue};
use core_grant::Reach;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::{SettingPlace, Value};
use core_pack_api::rows::scope::{Moment, Place};
use core_vault::log::log_place;
use pack_gpu_jobs::fleet::switch::incident::*;
use pack_gpu_jobs::fleet::switch::{
    CLEAR_INCIDENT, DRAINED, EXECUTION_KEY_POWER, FenceInput, INCIDENT_STALE, SWITCH, SWITCH_ACK,
    SWITCH_STALE, SwitchAckArgs, SwitchAckRow,
    SwitchMode::{self, On, Paused},
    SwitchRequest, SwitchRequestRow, SwitchStatus, evaluate_fence,
};
use pack_gpu_jobs::fleet::{self, boxes, snapshot::Probe};
use pack_gpu_jobs::forms::*;
use pack_gpu_jobs::{jobs, keys, verbs, words};
use proofs_host::{LetIn, decode, done, refused, setting_key_power};
use proptest::prelude::*;

const ROLE: &str = "training";

fn switch(machine: Id, mode: SwitchMode, expected_revision: Option<Id>) -> SwitchRequest {
    SwitchRequest {
        machine,
        mode,
        expected_revision,
        reason: None,
    }
}

fn execution(machine: Id, value: Name) -> SlotValue {
    SlotValue {
        key: keys::MACHINE_EXECUTION,
        place: SettingPlace::Machine(machine),
        value: Value::Name(value),
    }
}

fn paired() -> Rig {
    assert_eq!(
        setting_key_power(&keys::MACHINE_EXECUTION),
        Some(EXECUTION_KEY_POWER)
    );
    let mut r = Rig::manual(&[SET, EXECUTION_KEY_POWER, SWITCH_ACK, jobs::LOOP_SERVE]);
    r.home.put_setting(fleet::EVERY, every(1_000));
    r.serve_node();
    r
}

impl Rig {
    fn operator(&mut self) -> LetIn {
        let bob = self.home.let_in("bob", Some(world()));
        self.home.give(
            Holder::person(bob.person),
            None,
            &[EXECUTION_KEY_POWER],
            Reach::Vault,
        );
        bob
    }

    fn node_execution(&mut self, value: Name) {
        let slot = execution(self.node_id, value);
        done(self.node.as_this_machine(SET, &slot, log_place()), &SET);
    }

    fn acknowledge(&mut self, status: &SwitchStatus) -> Id {
        self.sync();
        self.node_execution(status.mode.as_setting_name());
        let args = SwitchAckArgs {
            machine: self.node_id,
            request: status.request,
            mode: status.mode,
        };
        let reply = self.node.as_this_machine(SWITCH_ACK, &args, log_place());
        let (out, receipt) = done(reply, &SWITCH_ACK);
        assert_eq!(receipt.actor, Holder::machine(self.node_id));
        let ack: SwitchStatus = decode(&out);
        assert!(ack.acked);
        assert_eq!(ack.applied_revision, Some(ack.revision));
        ack.revision
    }

    fn workload(&mut self, role: &str) -> Id {
        let mut job = pin("test work");
        job.request.threads = 1;
        job.retry_safe = false;
        let WorkloadRef { workload } = self.home.owner(verbs::WORKLOAD_PIN, &job, world());
        if !role.is_empty() {
            self.home.put_setting(
                keys::MACHINE_WORK_ROLES,
                Value::List(vec![Value::Text(role.into())]),
            );
            let lane = format!("{}/{role}", self.node_id.to_hex());
            let entries = Value::List(vec![Value::Text(workload.to_hex())]);
            self.home
                .put_setting(keys::LANE_ENTRIES, Value::Map([(lane, entries)].into()));
        }
        workload
    }

    fn submit(&mut self, workload: Id, role: &str) -> Id {
        let mut args = order_of(workload);
        args.wishes.role = role.into();
        let order: OrderOutcome = self.home.owner(verbs::ORDER_PLACE, &args, world());
        order.order
    }

    fn admission(&mut self) -> LaneAdmission {
        let args = AdmissionArgs {
            machine: self.node_id,
            role: ROLE.into(),
            place: world(),
        };
        self.home.owner(verbs::MACHINE_ADMISSION, &args, world())
    }

    fn expect_blocked(&mut self, order: Id, machine: Id, reason: Name) {
        // Deliberately don't sync. A pause must apply before the machine even hears about it.
        let _: PassReport = self.home.owner(jobs::LOOP_PLACE, &(), world());
        let state = self.state(order);
        assert!(
            matches!(&state, OrderState::Open {blocked,..} if blocked.iter().any(|b| b.word == reason && b.machine==Some(machine))),
            "expected {reason}, got {state:?}"
        );
    }

    fn picker_view(&mut self, who: &LetIn, at: Place, target: IncidentTarget) -> DrainedEntry {
        let ask = DrainedAsk {
            targets: vec![target],
        };
        let answer = self.home.call_as(&who.key, DRAINED, &ask, at);
        let mut seen: DrainedSeen = decode(&done(answer, &DRAINED).0);
        assert_eq!(seen.entries.len(), 1);
        seen.entries.pop().unwrap()
    }

    fn report_mount(&mut self) {
        self.home.give(
            Holder::machine(self.node_id),
            None,
            &[fleet::REPORT],
            Reach::Vault,
        );
        self.sync();
        let mut sample = self.sample(&[]);
        sample.load.threads = capacity(4, 4);
        sample.load.ram = capacity(1024, 900);
        sample.load.pressure = Some(100);
        sample.load.load_milli = Some(100);
        sample.load.unheld_mib = Some(0);
        sample.probes.push(Probe {
            mount: fleet::snapshot::Mount {
                lane: world(),
                role: Name::new("scratch"),
                ..scratch("p")
            },
            elapsed_ms: 5,
            result: Some(reading(1000, 900)),
        });
        done(
            self.node.as_this_machine(fleet::REPORT, &sample, world()),
            &fleet::REPORT,
        );
        self.sync();
        self.home
            .put_setting(fleet::STALE_AFTER_MS, Value::Int(3_600_000));
        self.advance(2_000);
    }

    fn advance(&mut self, ms: u64) {
        self.home.tick_after(ms);
        self.node.tick_after(ms);
        self.sync();
    }
}

#[test]
fn pause_and_resume_seen() {
    let mut r = paired();
    let node = r.node_id;
    let other = Place::whole_world(id("other"));
    let bob = r.operator();
    r.home.give(
        Holder::person(bob.person),
        None,
        &[DRAINED],
        Reach::At(world()),
    );
    let carol = r.member("carol", other, &[DRAINED]);
    let dave = r.member("dave", other, &[EXECUTION_KEY_POWER]);
    let on = switch(node, On, None);
    for (who, at, word) in [
        (&carol, log_place(), core_grant::words::MISSING_POWER),
        (&dave, other, Name::new("gate.outside_the_place")),
    ] {
        assert_eq!(
            refused(r.home.call_as(&who.key, SWITCH, &on, at)).word,
            word
        );
    }

    r.report_mount();
    let answer = r.home.call_as(&bob.key, SWITCH, &on, log_place());
    let pending: SwitchStatus = decode(&done(answer, &SWITCH).0);
    assert_eq!(
        (pending.mode, &pending.reason, pending.acked),
        (On, &None, false)
    );
    let work = r.workload("");
    let first = r.submit(work, "");
    let _: PassReport = r.home.owner(jobs::LOOP_PLACE, &(), world());
    assert!(matches!(r.state(first), OrderState::Open { .. }));
    assert!(r.scope.asked("launch", node).is_empty());

    let rev = r.acknowledge(&pending);
    r.serve_node();
    r.place();
    r.serve_node();
    let launches = r.scope.asked("launch", node);
    assert_eq!(launches.len(), 1);

    let mut pause = switch(node, Paused, None);
    pause.reason = Some("stale try".into());
    assert_eq!(
        refused(r.home.owner_answer(SWITCH, &pause, log_place())).word,
        SWITCH_STALE
    );
    pause.expected_revision = Some(rev);
    pause.reason = Some("updating driver".into());
    let pending: SwitchStatus = r.home.owner(SWITCH, &pause, log_place());
    assert_eq!(
        (pending.mode, &pending.reason, pending.acked),
        (Paused, &pause.reason, false)
    );
    let target = IncidentTarget::machine(node);
    assert_eq!(
        r.picker_view(&bob, world(), target).switch,
        Some(pending.clone())
    );
    let hidden = r.picker_view(&carol, other, target);
    assert_eq!(
        (hidden.state, hidden.switch),
        (TargetDrainState::Missing, None)
    );

    let second = r.submit(work, "");
    r.expect_blocked(second, node, words::EXECUTION_OFF);
    assert!(r.scope.asked("stop", node).is_empty());
    let paused = r.acknowledge(&pending);
    r.scope
        .end(node, launches[0], words::EXITED, Some(0), 1_000);
    r.serve_node();
    r.place();
    assert_eq!(r.state(first), OrderState::Done);
    assert!(r.scope.asked("stop", node).is_empty());

    let resume = switch(node, On, Some(paused));
    let pending: SwitchStatus = r.home.owner(SWITCH, &resume, log_place());
    assert!(!pending.acked);
    let race = switch(node, Paused, Some(paused));
    assert_eq!(
        refused(r.home.owner_answer(SWITCH, &race, log_place())).word,
        SWITCH_STALE
    );
    r.place();
    assert!(matches!(r.state(second), OrderState::Open { .. }));
    r.acknowledge(&pending);
    r.serve_node();
    r.place();
    r.serve_node();
    assert_eq!(r.scope.asked("launch", node).len(), 2);

    r.scope.tell(node, |f| f.ready = false);
    r.serve_node();
    let third = r.submit(work, "");
    r.expect_blocked(third, node, words::MACHINE_NOT_READY);
    r.scope.tell(node, |f| f.ready = true);
    r.node_execution(Name::new("draining"));
    r.serve_node();
    r.expect_blocked(third, node, words::MACHINE_DRAINING);

    let home = r.home_id;
    r.home.give(
        Holder::machine(home),
        None,
        &[SET, EXECUTION_KEY_POWER, SWITCH_ACK],
        Reach::Vault,
    );
    let _: SwitchStatus = r.home.owner(SWITCH, &switch(home, On, None), log_place());
    let _ = r.home.host().drive_machine_switch();
    let _: PassReport = r.home.owner(jobs::LOOP_SERVE, &(), world());
    r.home.put_setting_at(
        keys::MACHINE_EXECUTION,
        SettingPlace::Machine(home),
        Value::Name(Name::new("paused")),
    );
    r.expect_blocked(third, home, words::EXECUTION_OFF);
    let _: PassReport = r.home.owner(jobs::LOOP_SERVE, &(), world());
    r.expect_blocked(third, home, words::EXECUTION_OFF);
}

impl Rig {
    fn trip(&mut self) -> Moment {
        let at = Moment(self.home.now());
        self.scope
            .tell(self.node_id, |f| f.drained_since = Some(at));
        self.serve_node();
        at
    }

    fn incidents(&mut self, targets: &[IncidentTarget], place: Place) -> Vec<DrainedEntry> {
        let ask = DrainedAsk {
            targets: targets.to_vec(),
        };
        let seen: DrainedSeen = self.home.owner(DRAINED, &ask, place);
        seen.entries
    }

    fn clear(&mut self, args: &ClearIncidentArgs) -> ClearIncidentOutcome {
        let cleared: ClearIncidentOutcome = self.home.owner(CLEAR_INCIDENT, args, world());
        assert_eq!(cleared.target, args.target);
        assert_eq!(cleared.incident, args.incident);
        assert!(cleared.cleared_at > args.tripped_at);
        let entries = self.incidents(&[args.target], world());
        assert!(matches!(
            entries[0].state,
            TargetDrainState::Clear {
                last_cleared: Some(_)
            }
        ));
        cleared
    }

    fn rent_node(&mut self) -> IncidentTarget {
        let account = id("account");
        let line = rent::line(&mut self.home, world(), 200_000);
        rent::accounts(&mut self.home, &[line], &[account]);
        let order = crate::laboratory::order(&mut self.home, &pin("rental"), world(), |o| {
            o.rent_from = Some(line.0);
            o.cutoff_ms = Some(600_000);
        });
        let rent = rent::first(order, account, "small", "us");
        let quote: BoxQuote = self.home.owner(verbs::BOX_QUOTE, &rent, world());
        self.scope.known().next_box = Some(rent::up("box-res", Some(self.node_id)));
        let ask = rent::payment(&rent, line, quote.amount);
        let answer = self.home.owner_frame(verbs::BOX_RENT, ask, world());
        self.home.done_or_confirmed(answer, &verbs::BOX_RENT);
        let query = boxes::HistoryAsk {
            since: None,
            offset: 0,
            limit: 100,
        };
        let page: boxes::BoxPage = self.home.owner(boxes::HISTORY, &query, world());
        assert_eq!(page.accounts.len(), 1);
        let boxes = &page.accounts[0].boxes;
        assert_eq!(boxes.len(), 1);
        assert_eq!(boxes[0].machine, Some(self.node_id));
        IncidentTarget::leased(boxes[0].key)
    }
}

fn observed(entry: &DrainedEntry, at: Moment) -> ClearIncidentArgs {
    let TargetDrainState::Drained(rec) = &entry.state else {
        panic!("{entry:?}")
    };
    assert_eq!(rec.tripped_at, at);
    assert_eq!(rec.target, entry.target);
    ClearIncidentArgs {
        target: rec.target,
        incident: rec.incident,
        tripped_at: at,
        clear_at: None,
    }
}

#[test]
fn clear_matches_incident() {
    let mut r = paired();
    let node = r.node_id;
    let target = IncidentTarget::machine(node);
    let req = r.home.owner(SWITCH, &switch(node, On, None), log_place());
    let mut rev = r.acknowledge(&req);
    r.serve_node();

    let first = r.trip();
    let listed = r.incidents(&[], log_place());
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].target, target);
    let clear = observed(&listed[0], first);
    let missing = IncidentTarget::machine(id("unknown"));
    let named = r.incidents(&[target, missing], log_place());
    assert_eq!(named.len(), 2);
    assert_eq!(named[0], listed[0]);
    assert_eq!(named[1].state, TargetDrainState::Missing);

    for mode in [Paused, On] {
        let req = r
            .home
            .owner(SWITCH, &switch(node, mode, Some(rev)), log_place());
        rev = r.acknowledge(&req);
        r.sync();
    }
    r.serve_node();
    let work = r.workload("");
    let order = r.submit(work, "");
    r.expect_blocked(order, node, words::MACHINE_DRAINING);

    for at in [
        first,
        Moment(first.0.saturating_sub(1)),
        Moment(r.home.now() + 60_000),
    ] {
        let stale = ClearIncidentArgs {
            clear_at: Some(at),
            ..clear.clone()
        };
        assert_eq!(
            refused(r.home.owner_answer(CLEAR_INCIDENT, &stale, world())).word,
            INCIDENT_STALE
        );
    }
    let wrong = ClearIncidentArgs {
        incident: id("wrong"),
        ..clear.clone()
    };
    assert_eq!(
        refused(r.home.owner_answer(CLEAR_INCIDENT, &wrong, world())).word,
        INCIDENT_STALE
    );
    r.advance(5_000);
    let cleared = r.clear(&clear);
    r.serve_node();
    r.place();
    r.serve_node();
    assert_eq!(r.scope.asked("launch", node).len(), 1);

    r.advance(10_000);
    let second = r.trip();
    assert!(second > cleared.cleared_at);
    let latest = observed(&r.incidents(&[], log_place())[0], second);
    assert_ne!(latest.incident, clear.incident);
    r.advance(10_000);
    assert_eq!(
        refused(r.home.owner_answer(CLEAR_INCIDENT, &clear, world())).word,
        INCIDENT_STALE
    );
    r.clear(&latest);

    let leased = r.rent_node();
    r.advance(5_000);
    let third = r.trip();
    let clear = observed(&r.incidents(&[leased], world())[0], third);
    assert_eq!(clear.target, leased);
    let other = Place::whole_world(id("other"));
    let member = r.member("member", other, &[DRAINED]);
    assert_eq!(
        r.picker_view(&member, other, leased).state,
        TargetDrainState::Missing
    );
    r.advance(5_000);
    r.clear(&clear);
}

#[test]
fn paired_machine_role_launch_under_rule_a() {
    let mut r = paired();
    let work = r.workload(ROLE);
    let bob = r.operator();
    let mut on = switch(r.node_id, On, None);
    on.reason = Some("enable training lane".into());
    let answer = r.home.call_as(&bob.key, SWITCH, &on, log_place());
    let req = decode(&done(answer, &SWITCH).0);
    let rev = r.acknowledge(&req);
    r.serve_node();
    let admission = r.admission();
    assert_eq!((admission.epoch, admission.ack), (Some(rev), Some(rev)));
    assert_eq!(admission.allowed, [work]);
    assert!(admission.blockers.is_empty(), "{:?}", admission.blockers);
    let order = r.submit(work, ROLE);
    r.place();
    r.serve_node();
    assert_eq!(r.scope.asked("launch", r.node_id).len(), 1);
    assert_eq!(r.state(order), OrderState::Placed { n: 1 });
}

#[test]
fn machine_acting_alone_and_foreign_slot_refused() {
    let mut r = paired();
    let node = r.node_id;
    let work = r.workload(ROLE);
    r.sync();
    let on = switch(node, On, None);
    let answer = r.node.as_this_machine(SWITCH, &on, log_place());
    assert_eq!(refused(answer).word, fleet::WRONG_MACHINE);
    let foreign = execution(r.home_id, Name::new("on"));
    let answer = r.node.as_this_machine(SET, &foreign, log_place());
    assert_eq!(refused(answer).word, Name::new("gate.outside_the_place"));
    for (machine, word) in [(r.home_id, fleet::WRONG_MACHINE), (node, SWITCH_STALE)] {
        let ack = SwitchAckArgs {
            machine,
            request: id("fake"),
            mode: On,
        };
        let answer = r.node.as_this_machine(SWITCH_ACK, &ack, log_place());
        assert_eq!(refused(answer).word, word);
    }
    r.node_execution(Name::new("on"));
    r.serve_node();
    let admission = r.admission();
    assert_eq!((admission.epoch, admission.ack), (None, None));
    assert!(admission.allowed.is_empty());
    let orders = [r.submit(work, ROLE), r.submit(work, "")];
    r.place();
    r.serve_node();
    assert!(r.scope.asked("launch", node).is_empty());
    for order in orders {
        assert!(matches!(r.state(order), OrderState::Open { .. }));
    }

    let req = r.home.owner(SWITCH, &on, log_place());
    r.acknowledge(&req);
    for mode in ["paused", "on"] {
        r.node_execution(Name::new(mode));
    }
    let stale = SwitchAckArgs {
        machine: node,
        request: req.request,
        mode: On,
    };
    let answer = r.node.as_this_machine(SWITCH_ACK, &stale, log_place());
    assert_eq!(refused(answer).word, SWITCH_STALE);
    r.serve_node();
    r.place();
    r.serve_node();
    assert!(r.scope.asked("launch", node).is_empty());
}

fn incident(target: IncidentTarget, at: u64, salt: &[u8]) -> IncidentRecord {
    let cause = words::MACHINE_DRAINING;
    IncidentRecord {
        target,
        incident: incident_id(target, Moment(at), &cause, salt),
        tripped_at: Moment(at),
        cause,
        reason: None,
        attempts: vec![],
        cleared: None,
    }
}

fn fence<'a>(
    request: Option<&'a SwitchRequestRow>,
    ack: Option<&'a SwitchAckRow>,
) -> FenceInput<'a> {
    FenceInput {
        machine: id("machine"),
        request,
        request_ok: true,
        ack,
        ack_ok: true,
        offer_execution: "on",
        observed_drain_ack: ack.map(|a| a.setting_act),
        drain_ack_version: Some(id("drain-v1")),
        live_setting_value: None,
        live_setting_act: None,
        is_live: false,
        machine_incident_active: false,
        machine_incident_ok: true,
        box_incident_active: false,
        box_incident_ok: true,
    }
}

fn requested(mode: SwitchMode) -> (SwitchRequestRow, SwitchAckRow) {
    let machine = id("machine");
    let revision = id("revision");
    let request = SwitchRequestRow {
        machine,
        revision,
        expected_revision: None,
        mode,
        reason: Some("upgrade".into()),
        requested_by: id("owner"),
        requested_at: Moment(10),
        base_setting_act: Some(id("setting")),
    };
    let ack = SwitchAckRow {
        machine,
        request: revision,
        mode,
        setting_act: id("setting"),
        acked_at: Moment(20),
        drain_ack_version_at_ack: Some(id("drain-v1")),
    };
    (request, ack)
}

#[test]
fn record_trip_preserves_prior_clear_on_duplicate_incident_id() {
    let trip = incident(IncidentTarget::machine(id("node")), 100, b"one");
    let proof = IncidentClear {
        incident: trip.incident,
        cleared_at: Moment(200),
        clear_act: id("clear"),
        cleared_by: id("owner"),
    };
    let cleared = apply_clear(&trip, trip.tripped_at, proof, Moment(250)).unwrap();
    assert!(!is_active(&cleared));
    let duplicate = record_trip(Some(&cleared), trip);
    assert!(!is_active(&duplicate));
    assert_eq!(duplicate.cleared, cleared.cleared);
}

proptest! {
    #[test]
    fn prop_incident_stale_or_equal_stamp_never_clears(
        t1 in 1u64..100_000, stamp in 0u64..200_000, now in 0u64..200_000,
        wrong_id in any::<bool>(), wrong_trip_at in any::<bool>(), is_box in any::<bool>(),
    ) {
        let target = if is_box {
            IncidentTarget::leased(id("box"))
        } else {
            IncidentTarget::machine(id("node"))
        };
        let trip = incident(target, t1, b"one");
        prop_assert!(is_active(&trip));
        let expected = if wrong_id { id("other") } else { trip.incident };
        let observed = Moment(t1 - u64::from(wrong_trip_at));
        let action = validate_clear(&trip, expected, observed, Moment(stamp), Moment(now));
        if wrong_id || wrong_trip_at || stamp <= t1 || stamp > now {
            prop_assert_eq!(action, Err(INCIDENT_STALE));
        } else {
            prop_assert_eq!(action, Ok(()));
            let proof = IncidentClear {
                incident: expected,
                cleared_at: Moment(stamp),
                clear_act: id("clear"),
                cleared_by: id("owner"),
            };
            let cleared = apply_clear(&trip, observed, proof, Moment(now)).unwrap();
            prop_assert!(!is_active(&cleared));
            let newer = record_trip(Some(&cleared), incident(target, t1 + 1, b"two"));
            prop_assert!(is_active(&newer));
            let ceiling = stamp.max(t1 + 1);
            let later = Moment(now.max(ceiling) + 1);
            prop_assert_eq!(
                validate_clear(&newer, expected, observed, later, later),
                Err(INCIDENT_STALE)
            );
            let stale = validate_clear(
                &newer,
                newer.incident,
                newer.tripped_at,
                Moment(ceiling),
                Moment(ceiling + 10),
            );
            prop_assert_eq!(stale, Err(INCIDENT_STALE));
        }
    }

    #[test]
    fn prop_fence_law_blocks_unacked_on_pending_pause_machine_alone_and_incident(
        flags in any::<[bool; 6]>(),
    ) {
        let [sent, received, live, alone, machine, leased] = flags;
        for mode in [On, Paused] {
            let (request, ack) = requested(mode);
            let matching = sent && received;
            let mut input = fence(sent.then_some(&request), matching.then_some(&ack));
            let signer = if alone || matching {
                Holder::machine(request.machine)
            } else {
                Holder::person(request.requested_by)
            };
            input.live_setting_act = Some((if alone { id("rogue") } else { ack.setting_act }, signer));
            input.live_setting_value = Some("on");
            input.is_live = live;
            input.machine_incident_active = machine;
            input.box_incident_active = leased;
            let reasons = evaluate_fence(&input);
            let draining = machine || leased;
            let fenced = alone || sent && (!received || mode == Paused);
            let present = |word| reasons.iter().any(|b| b.word == word);
            prop_assert_eq!(present(words::MACHINE_DRAINING), draining);
            prop_assert_eq!(present(words::EXECUTION_OFF), fenced);
            prop_assert_eq!(reasons.len(), usize::from(draining) + usize::from(fenced));
            prop_assert!(reasons.iter().all(|b| b.machine == Some(request.machine)));
        }
    }
}

#[test]
fn acknowledged_pause_stays_fenced_while_drain_ack_version_is_stale() {
    let (mut request, ack) = requested(Paused);
    request.base_setting_act = None;
    let mut input = fence(Some(&request), Some(&ack));
    input.observed_drain_ack = Some(id("old on"));
    assert!(
        evaluate_fence(&input)
            .iter()
            .any(|b| b.word == words::EXECUTION_OFF)
    );
    input.observed_drain_ack = Some(id("owner direct"));
    input.drain_ack_version = Some(id("drain-v2"));
    assert!(evaluate_fence(&input).is_empty());
}
