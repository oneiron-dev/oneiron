//! One key, one box: how it is made, how it ends, and what is never sent.

use crate::bench::Bench;
use crate::service::{Fault, On, WS_A, token_of};
use core_pack_api::rows::scope::Moment;
use forms_compute::names::{op, words as said};
use forms_compute::rent::*;
use forms_compute::{NetworkEgress, TerminationMode};
use pack_provider_modal::words;
use proofs_host::models::id;
use serde_json::json;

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
    assert!(matches!(found.state, RentState::Up { resource: up, .. } if up == resource));
    for _ in 0..2 {
        assert_eq!(b.up(&ask), RentState::Requested);
    }
    assert_eq!(
        (b.far.asked(On::Create), b.far.far().of(WS_A).creates),
        (1, 1)
    );
    assert_eq!(b.heard().ups.len(), 1);

    let accept_by = forms_compute::kit::moment::write(ask.offer.latest_accept);
    let expected = json!({
        "expected_ctl_digest": pack_provider_modal::wire::control_app(), "key": b.label_of("a box"), "vault": resource.owner_tag, "image": "", "cpu": 8,
        "memory_mib": 16_384, "gpu": null, "timeout_s": 3_610, "idle_timeout_s": 900,
        "accept_by": accept_by, "volumes": [], "owner_cap_bytes": 1u64 << 40, "margin_bytes": 1u64 << 34,
        "pending_bytes": {}, "block_network": true, "cidr_allowlist": null,
    });
    assert_eq!(b.far.bodies(On::Create), [expected]);
    // The token stands in its header alone: in no address, no body, and no row.
    let token = token_of(WS_A);
    for seen in b.far.seen() {
        let bearer = seen.header("Authorization");
        assert_eq!(bearer, Some(format!("Bearer {token}").as_str()));
        assert!(!seen.path.contains(token));
        assert!(!String::from_utf8_lossy(&seen.body).contains(token));
    }
    b.v.close();
    assert!(!b.v.machine.a_stored_row_holds(token.as_bytes()));
}

#[test]
fn an_offer_that_is_not_exactly_this_packs_own_makes_nothing() {
    let mut b = Bench::new();
    let good = b.up_ask("a box");
    let changes: [fn(&mut Up); 13] = [
        |up| up.offer.provider_pin = id("an older pack"),
        |up| up.offer.latest_accept.0 += 1,
        |up| up.offer.expires.0 += 1,
        // A whole offer of a moment that has not come.
        |up| {
            let offer = &mut up.offer;
            for at in [
                &mut offer.quoted_at,
                &mut offer.expires,
                &mut offer.latest_accept,
                &mut offer.ends_at,
                &mut offer.facts.tariff_as_of,
            ] {
                at.0 += 60_000;
            }
        },
        |up| up.offer.maximum += 1,
        |up| up.offer.facts.run_max -= 1,
        |up| up.spec.ext.run_ms += 1,
        |up| up.offer.capacity.threads = 2,
        |up| up.offer.class = "h100".into(),
        |up| up.offer.egress = NetworkEgress::Direct,
        |up| up.offer.ends_at.0 += 60_000,
        |up| up.offer.termination = TerminationMode::ProviderHardEnd { run_ms: 86_400_000 },
        |up| up.link = vec![1],
    ];
    for (at, change) in changes.into_iter().enumerate() {
        let mut ask = good.clone();
        change(&mut ask);
        let word = said::OFFER_CHANGED;
        assert_eq!(b.up(&ask), RentState::Refused { word }, "{at}");
    }
    let other = Up {
        create_key: id("a key of its own"),
        ..good.clone()
    };
    assert_eq!(b.ask::<RentState>(op::UP, &other), Err(words::WRONG_KEYS));

    // The prices moved between the quote and the create.
    b.far.far().of(WS_A).tariff["cpu_per_vcpu_hour_usd"] = json!("0.0501");
    let word = said::OFFER_CHANGED;
    assert_eq!(b.up(&good), RentState::Refused { word });
    b.far.far().of(WS_A).tariff = crate::service::tariff();

    // A create that no hold stands for does not leave, and the scheduler is told so.
    assert_eq!(b.ask::<RentState>(op::UP, &good), Ok(RentState::Requested));
    b.ticks();
    assert_eq!(b.told().outcome, UpOutcome::DefinitelyUnsent);
    assert_eq!(b.look_up("a box").state, RentState::NeverCreated);
    assert_eq!(b.far.asked(On::Create), 0);

    b.later(600_000);
    let mut late = good;
    (late.effect, late.create_key) = {
        let effect = id("another effect");
        (effect, forms_compute::kit::idem::create_key(&effect))
    };
    let word = said::OFFER_EXPIRED;
    assert_eq!(b.up(&late), RentState::Refused { word });
}

/// The workspace got another control app after the act: it does nothing for a request that was made for this one.
#[test]
fn a_create_for_another_version_of_the_control_app_makes_nothing() {
    let mut b = Bench::new();
    let ask = b.up_with_volume("a box", "a volume", 1);
    b.up_then(&ask, |far| far.of(WS_A).digest = "blake3:00".into());
    b.later(60_000);
    b.ticks();
    let mut far = b.far.far();
    let one = far.of(WS_A);
    assert!(one.creates == 0 && one.boxes.is_empty() && one.volumes.is_empty());
}

/// A box that the control app shows under another vault's tag, or with none, may be ours and may bill: no word says
/// that it is not there, and nobody is given it.
#[test]
fn a_box_under_another_tag_stays_in_doubt() {
    for tag in [json!("vanother"), json!(null)] {
        let mut b = Bench::new();
        b.a_box("a box");
        let key = b.label_of("a box");
        let mut one = b.far.far().of(WS_A).boxes[&key].clone();
        one["tags"]["oneiron-vault"] = tag;
        b.far.far().lay(On::OneBox, Fault::Says(one.clone()));
        let word = words::NOT_ITS_OWN;
        assert_eq!(b.look_up("a box").state, RentState::CannotTell { word });

        let ask = b.up_ask("another box");
        one["tags"]["oneiron-lease"] = json!(b.label_of("another box"));
        b.far.far().lay(On::Create, Fault::Says(one));
        b.up(&ask);
        let told = b.told();
        assert_eq!(
            (told.outcome, told.resource),
            (UpOutcome::NotConfirmed, None)
        );
    }
}

/// Modal ends a box at its time and one that nobody uses. Neither is "taken away", and each is gone by Modal's word.
#[test]
fn a_box_ends_by_itself_and_is_gone() {
    let mut b = Bench::new();
    b.a_box("idle");
    b.a_box("used");
    let made = b.v.now();
    let used = b.label_of("used");
    for _ in 0..6 {
        b.later(600_000);
        let now = b.v.now();
        b.far.far().of(WS_A).boxes.get_mut(&used).unwrap()["_touched"] = json!(now);
    }
    let RentState::Gone { at, billed_ms } = b.look_up("idle").state else {
        panic!("nobody used it for an hour");
    };
    assert!(
        at.0 < made + 910_000 && billed_ms == Some(900_000),
        "{at:?}"
    );
    assert!(matches!(b.look_up("used").state, RentState::Up { .. }));
    b.later(60_000);
    let RentState::Gone { billed_ms, .. } = b.look_up("used").state else {
        panic!("its time is over");
    };
    assert_eq!(billed_ms, Some(3_610_000));
    assert_eq!(b.far.far().of(WS_A).ends, 0);

    // The control app forgot both, long after their end: what stood is gone, and nothing says it never was.
    b.far.far().of(WS_A).boxes.clear();
    b.later(600_000);
    assert!(matches!(b.look_up("used").state, RentState::Gone { .. }));
}

#[test]
fn an_end_is_this_vaults_own_and_is_proved() {
    let mut b = Bench::new();
    let resource = b.a_box("a box");
    let changes: [fn(&mut Down); 3] = [
        |ask| ask.resource.owner_tag = "vanother".into(),
        |ask| ask.resource.incarnation = "an older one".into(),
        |ask| {
            ask.resource.id = "sb-9999".into();
            ask.resource.incarnation = "sb-9999".into();
        },
    ];
    for change in changes {
        let mut ask = b.down_ask(&resource, DownAction::DeleteBox, "an end");
        change(&mut ask);
        let word = words::NOT_ITS_OWN;
        assert_eq!(b.down(&ask), RentState::Refused { word });
    }
    let mut late = b.down_ask(&resource, DownAction::DeleteBox, "late");
    late.not_after = Moment(b.v.now() - 1);
    let word = words::TOO_LATE;
    assert_eq!(b.down(&late), RentState::Refused { word });
    let snapshot = b.down_ask(&resource, DownAction::DeleteSnapshot, "no such thing");
    let word = said::UNSUPPORTED;
    assert_eq!(b.down(&snapshot), RentState::Refused { word });

    // Not found is not gone while its time runs.
    b.far.far().lay(On::OneBox, Fault::Status(404));
    let delete = b.down_ask(&resource, DownAction::DeleteBox, "a delete");
    let word = said::IN_DOUBT;
    assert_eq!(b.down(&delete), RentState::CannotTell { word });
    assert_eq!(b.far.far().of(WS_A).ends, 0);

    // The control app is an older one: what stands is ended all the same.
    b.far.far().of(WS_A).digest = "blake3:0".into();
    assert!(matches!(b.down(&delete), RentState::Stopping { .. }));
    assert!(matches!(b.down(&delete), RentState::Gone { .. }));
    assert!(matches!(b.look_up("a box").state, RentState::Gone { .. }));
    assert_eq!(b.far.far().of(WS_A).ends, 1);
}

/// The reply to a stop is lost: the sandbox itself says that it ended, and no second request leaves.
#[test]
fn an_end_whose_reply_is_lost_is_looked_up() {
    let mut b = Bench::new();
    let resource = b.a_box("a box");
    b.far.far().lay(On::EndBox, Fault::ReplyLost);
    let stop = b.down_ask(&resource, DownAction::Stop, "a stop");
    assert!(matches!(b.down(&stop), RentState::Stopping { .. }));
    b.later(120_000);
    b.ticks();
    assert!(matches!(b.down(&stop), RentState::Gone { .. }));
    assert_eq!(b.far.asked(On::EndBox), 1);
}
