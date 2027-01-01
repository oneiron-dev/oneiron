//! One key, one box: how it is made, how it ends, and what is never sent.

use crate::bench::Bench;
use crate::service::{Fault, ORG_A, On, key_of};
use core_pack_api::rows::scope::Moment;
use forms_compute::kit::{idem, label};
use forms_compute::names::{op, words as said};
use forms_compute::rent::*;
use forms_compute::{NetworkEgress, SettleBasis, TerminationMode, V1};
use pack_provider_daytona::words;
use proofs_host::models::id;
use serde_json::{Value, json};

#[test]
fn one_key_makes_one_box_with_every_bound_in_its_create() {
    let mut b = Bench::new();
    assert_eq!(b.look_up("a box").state, RentState::NeverCreated);
    let ask = b.up_ask("a box");
    assert_eq!(b.up(&ask), RentState::Requested);
    let told = b.told();
    assert_eq!((told.outcome, told.word), (UpOutcome::Sent, None));
    assert_eq!((told.create_key, told.effect), (ask.create_key, ask.effect));
    let resource = told.resource.expect("the box");
    let found = b.look_up("a box");
    assert!(found.whole);
    assert!(matches!(found.state, RentState::Up { resource: up, .. } if up == resource));

    for _ in 0..2 {
        assert_eq!(b.up(&ask), RentState::Requested);
    }
    assert_eq!(b.far.asked(On::Create), 1);
    assert_eq!(b.far.far().of(ORG_A).creates, 1);
    assert_eq!(b.heard().ups.len(), 1);

    let seen = b.far.seen();
    let create = seen.iter().find(|seen| seen.method == "POST").unwrap();
    let asked: Value = serde_json::from_slice(&create.body).unwrap();
    let name = b.label_of("a box");
    let expected = json!({
        "name": name, "target": "us", "public": false, "autoStopInterval": 15,
        "autoDeleteInterval": 0, "networkBlockAll": true,
        "labels": { label::VAULT: resource.owner_tag, label::LEASE: name },
        "cpu": 4, "memory": 8, "disk": 10,
    });
    assert_eq!(asked, expected);
    // The act's id stands in the host's own header, and the key in no row.
    assert!(create.header("Idempotency-Key").is_some());
    b.v.close();
    assert!(!b.v.machine.a_stored_row_holds(key_of(ORG_A).as_bytes()));
}

#[test]
fn a_network_that_is_asked_for_and_a_known_image_are_sent() {
    let mut b = Bench::new();
    let mut ask = b.quote_ask();
    ask.spec.ext.network_egress = NetworkEgress::Direct;
    ask.spec.ext.image = "rust-1.93".into();
    let offer = b.quote(&ask).offers.remove(0);
    let mut up = b.up_ask("a box");
    (up.offer, up.spec) = (offer, ask.spec);
    b.up(&up);
    let seen = b.far.seen();
    let create = seen.iter().find(|seen| seen.method == "POST").unwrap();
    let asked: Value = serde_json::from_slice(&create.body).unwrap();
    assert_eq!(asked["networkBlockAll"], false);
    assert_eq!(asked["snapshot"], "oneiron-rust-1.93");
}

#[test]
fn an_offer_that_is_not_exactly_this_packs_own_makes_nothing() {
    let mut b = Bench::new();
    let good = b.up_ask("a box");
    let end = |idle_stop_ms, delete_after_stop_ms| TerminationMode::IdleStopPlusArmedGuard {
        idle_stop_ms,
        delete_after_stop_ms,
    };
    let change = |work: fn(&mut Up)| {
        let mut one = good.clone();
        work(&mut one);
        one
    };
    let changed = said::OFFER_CHANGED;
    let mut asks = vec![
        (change(|up| up.offer.maximum += 1), changed.clone()),
        (change(|up| up.spec.ext.run_ms += 1), changed.clone()),
        (change(|up| up.offer.capacity.threads = 2), changed.clone()),
        (change(|up| up.offer.region = "eu".into()), changed.clone()),
        (
            change(|up| up.offer.egress = NetworkEgress::Direct),
            changed.clone(),
        ),
        // Another pin of this pack, other times, and a unit, a class and a basis it does not offer.
        (
            change(|up| up.offer.provider_pin = id("an older pack")),
            changed.clone(),
        ),
        (change(|up| up.offer.ends_at.0 += 60_000), changed.clone()),
        (change(|up| up.offer.latest_accept.0 += 1), changed.clone()),
        (change(|up| up.offer.expires.0 += 1), changed.clone()),
        (change(|up| up.offer.quoted_at.0 += 60_000), changed.clone()),
        (
            change(|up| up.offer.class = "large".into()),
            changed.clone(),
        ),
        (
            change(|up| up.offer.settle = SettleBasis::TariffTimesProviderClock),
            changed.clone(),
        ),
        (change(|up| up.offer.facts.storage_max = 0), changed.clone()),
        (
            change(|up| up.spec.ext.cold_start_ms_max = Some(1)),
            changed.clone(),
        ),
        (change(|up| up.link = vec![1]), changed),
    ];
    // No idle stop, one that is too short or no whole minute, and another bound on the disk than the priced one.
    const DAY: u64 = 86_400_000;
    for (idle, kept) in [(0, DAY), (60_000, DAY), (900_001, DAY), (900_000, 0)] {
        let mut one = good.clone();
        one.offer.termination = end(idle, kept);
        asks.push((one, words::NO_IDLE_STOP));
    }
    for (at, (ask, word)) in asks.into_iter().enumerate() {
        assert_eq!(b.up(&ask), RentState::Refused { word }, "{at}");
    }
    let other = Up {
        create_key: id("a key of its own"),
        ..good.clone()
    };
    assert_eq!(b.ask::<RentState>(op::UP, &other), Err(words::WRONG_KEYS));

    // A create that no hold stands for does not leave, and the scheduler is told so.
    assert_eq!(b.ask::<RentState>(op::UP, &good), Ok(RentState::Requested));
    b.ticks();
    assert_eq!(b.told().outcome, UpOutcome::DefinitelyUnsent);
    assert_eq!(b.look_up("a box").state, RentState::NeverCreated);

    // So near the offer's last moment that the create may leave after it.
    b.later(good.offer.latest_accept.0 - 60_000 - b.v.now());
    let effect = id("a late one");
    let late = Up {
        create_key: idem::create_key(&effect),
        effect,
        ..good
    };
    let word = said::OFFER_EXPIRED;
    assert_eq!(b.up(&late), RentState::Refused { word });
    assert_eq!(b.far.asked(On::Create), 0);
}

#[test]
fn an_end_is_no_proof_that_the_box_is_gone() {
    let mut b = Bench::new();
    let resource = b.a_box("a box");
    let mut theirs = b.down_ask(&resource, DownAction::DeleteBox, "theirs");
    theirs.resource.owner_tag = "vanother".into();
    let mut reborn = b.down_ask(&resource, DownAction::DeleteBox, "reborn");
    reborn.resource.incarnation = "an older one".into();
    for not_ours in [theirs, reborn] {
        let word = words::NOT_ITS_OWN;
        assert_eq!(b.down(&not_ours), RentState::Refused { word });
    }
    let mut late = b.down_ask(&resource, DownAction::DeleteBox, "late");
    late.not_after = Moment(b.v.now() - 1);
    let word = words::TOO_LATE;
    assert_eq!(b.down(&late), RentState::Refused { word });
    assert_eq!(b.far.far().of(ORG_A).ends, 0);

    // One box is not found, and the listing still shows it: nobody can tell.
    b.far.far().lay(On::OneBox, Fault::Status(404));
    let delete = b.down_ask(&resource, DownAction::DeleteBox, "a delete");
    let word = said::IN_DOUBT;
    assert_eq!(b.down(&delete), RentState::CannotTell { word });
    assert!(matches!(b.down(&delete), RentState::Stopping { .. }));
    assert!(matches!(b.down(&delete), RentState::Gone { .. }));
    assert!(matches!(b.look_up("a box").state, RentState::Gone { .. }));
    assert_eq!(b.far.far().of(ORG_A).ends, 1);

    // A stop deletes too: the box was made so.
    let resource = b.a_box("another box");
    let stop = b.down_ask(&resource, DownAction::Stop, "a stop");
    assert!(matches!(b.down(&stop), RentState::Stopping { .. }));
    assert!(matches!(
        b.look_up("another box").state,
        RentState::Gone { .. }
    ));
}

#[test]
fn a_box_nobody_touches_ends_by_itself_and_a_stopped_one_is_not_gone() {
    let mut b = Bench::new();
    let resource = b.a_box("a box");
    b.far.far().of(ORG_A).boxes.get_mut(&resource.id).unwrap()["state"] = json!("stopped");
    let state = b.look_up("a box").state;
    assert!(matches!(state, RentState::Stopped { resource: kept, .. } if kept == resource));
    assert!(b.meter("").flags.contains(&words::STOPPED_DISK_BILLS));
    b.far.far().of(ORG_A).boxes.get_mut(&resource.id).unwrap()["state"] = json!("started");
    assert!(b.meter("").flags.is_empty());

    b.later(14 * 60_000);
    assert!(matches!(b.look_up("a box").state, RentState::Up { .. }));
    b.later(2 * 60_000);
    assert!(matches!(b.look_up("a box").state, RentState::Gone { .. }));
    assert_eq!(b.far.far().of(ORG_A).ends, 0);
}

#[test]
fn what_is_not_held_here_is_refused_and_no_command_leaves() {
    let mut b = Bench::new();
    let resource = b.a_box("a box");
    let volume = ResourceRef {
        kind: ResourceKind::Volume,
        ..resource.clone()
    };
    for (resource, action) in [
        (&volume, DownAction::DeleteVolume),
        (&resource, DownAction::DeleteSnapshot),
        (&resource, DownAction::DeleteVolume),
    ] {
        let ask = b.down_ask(resource, action, "an end");
        let word = said::UNSUPPORTED;
        assert_eq!(b.down(&ask), RentState::Refused { word });
    }
    let exec = b.exec_ask(&resource, "a command");
    let read = ExecRead {
        v: V1,
        ctx: b.ctx.clone(),
        resource,
        exec_id: exec.op_id,
        from: 0,
        len: 1_000,
    };
    let unsupported = Err(said::UNSUPPORTED);
    assert_eq!(b.ask::<ExecSeen>(op::EXEC, &exec), unsupported);
    assert_eq!(b.ask::<ExecSeen>(op::EXEC_READ, &read), unsupported);
    b.ticks();
    assert!(b.far.proxy.seen().is_empty());
    let ask = b.quote_ask();
    assert!(!b.quote(&ask).capabilities.exec);
    // A key that two boxes carry, or a box of our lease that is another vault's, is nobody's to use.
    b.far.far().of(ORG_A).boxes.values_mut().next().unwrap()["labels"][label::VAULT] = json!("v");
    let word = words::NOT_ITS_OWN;
    assert_eq!(b.look_up("a box").state, RentState::CannotTell { word });
}
