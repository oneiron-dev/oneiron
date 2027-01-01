//! One key, one instance: its create, which names the most it may cost and takes its volume along, and its end.

use crate::aws::KEYS;
use crate::bench::{Bench, IMAGE};
use core_pack_api::rows::scope::Moment;
use forms_compute::Preemptible;
use forms_compute::kit::{idem, label};
use forms_compute::names::{op, words as said};
use forms_compute::rent::*;
use pack_provider_aws::{wire, words};
use proofs_host::models::id;

#[test]
fn a_spot_create_names_its_highest_price_and_is_sent_once() {
    let mut b = Bench::new();
    let mut ask = b.up_ask("a box");
    ask.link = b"oneiron:pair:made-up".to_vec();
    assert_eq!(ask.offer.class, "c7i.2xlarge/spot");
    assert_eq!(b.up(&ask), RentState::Requested);
    let creates = b.far.creates();
    assert_eq!(creates.len(), 1);
    let name = b.label_of("a box");
    let tag = label::vault_tag(&b.ctx.scope, &b.ctx.account);
    let token = wire::client_token(&ask.create_key);
    let spot = "InstanceMarketOptions.SpotOptions";
    let mut expected: Vec<(String, &str)> = [
        ("Action", "RunInstances"),
        ("Version", "2016-11-15"),
        ("ClientToken", token.as_str()),
        ("ImageId", IMAGE),
        ("InstanceType", "c7i.2xlarge"),
        ("MinCount", "1"),
        ("MaxCount", "1"),
        ("InstanceInitiatedShutdownBehavior", "terminate"),
        ("BlockDeviceMapping.1.DeviceName", "/dev/sda1"),
        ("BlockDeviceMapping.1.Ebs.VolumeSize", "40"),
        ("BlockDeviceMapping.1.Ebs.DeleteOnTermination", "true"),
        ("InstanceMarketOptions.MarketType", "spot"),
        ("UserData", "b25laXJvbjpwYWlyOm1hZGUtdXA="),
    ]
    .map(|(name, value)| (name.to_owned(), value))
    .into();
    expected.extend([
        (format!("{spot}.MaxPrice"), "0.152000"),
        (format!("{spot}.SpotInstanceType"), "one-time"),
        (format!("{spot}.InstanceInterruptionBehavior"), "terminate"),
    ]);
    for (at, kind) in [(1, "instance"), (2, "volume")] {
        let of = format!("TagSpecification.{at}");
        expected.extend([
            (format!("{of}.ResourceType"), kind),
            (format!("{of}.Tag.1.Key"), label::VAULT),
            (format!("{of}.Tag.1.Value"), tag.as_str()),
            (format!("{of}.Tag.2.Key"), label::LEASE),
            (format!("{of}.Tag.2.Value"), name.as_str()),
        ]);
    }
    let expected = expected
        .into_iter()
        .map(|(name, value)| (name, value.to_owned()));
    assert_eq!(creates[0], expected.collect());

    let told = b.told();
    assert_eq!((told.outcome, told.word), (UpOutcome::Sent, None));
    assert_eq!(told.offer_digest, idem::offer_digest(&ask.offer));
    let resource = told.resource.expect("the instance");
    let state = b.look_up("a box").state;
    let RentState::Up {
        resource: up,
        address,
        ..
    } = state
    else {
        panic!("{state:?}");
    };
    assert_eq!((up, address.as_str()), (resource, "192.0.2.7"));
    for _ in 0..2 {
        assert_eq!(b.up(&ask), RentState::Requested);
    }
    assert_eq!((b.far.creates().len(), b.heard().ups.len()), (1, 1));
    assert_eq!(b.far.far().crossed, 0);
    b.v.close();
    assert!(!b.v.machine.a_stored_row_holds(KEYS[0].as_bytes()));
}

/// On demand it is asked for with no word of Spot.
#[test]
fn an_instance_on_demand_is_asked_for_without_a_bid() {
    let mut b = Bench::new();
    let mut quote = b.quote_ask();
    quote.spec.ext.preemptible = Preemptible::Forbidden;
    let offer = b.quote(&quote).offers.remove(0);
    assert_eq!(
        (offer.class.as_str(), offer.preemptible),
        ("c7i.2xlarge", false)
    );
    let ask = Up {
        offer,
        spec: quote.spec,
        ..b.up_ask("a box")
    };
    assert_eq!(b.up(&ask), RentState::Requested);
    let sent = b.far.creates().remove(0);
    assert!(
        !sent
            .keys()
            .any(|name| name.starts_with("InstanceMarketOptions"))
    );
    assert_eq!(b.whole_meter().boxes[0].class, "c7i.2xlarge");
}

#[test]
fn a_changed_offer_an_old_one_and_a_strange_key_make_nothing() {
    let mut b = Bench::new();
    let good = b.up_ask("a box");
    let changed = |change: &dyn Fn(&mut Up)| {
        let mut ask = good.clone();
        change(&mut ask);
        ask
    };
    for ask in [
        changed(&|ask| ask.offer.maximum += 1),
        changed(&|ask| ask.offer.class = "c7i.2xlarge".into()),
        changed(&|ask| ask.offer.region = "us-west-2".into()),
        changed(&|ask| ask.spec.ext.run_ms += 1_000),
    ] {
        let word = said::OFFER_CHANGED;
        assert_eq!(b.up(&ask), RentState::Refused { word });
    }
    let strange = changed(&|ask| ask.create_key = id("a key of its own"));
    assert_eq!(b.ask::<RentState>(op::UP, &strange), Err(words::WRONG_KEYS));
    b.later(600_000);
    let word = said::OFFER_EXPIRED;
    assert_eq!(b.up(&good), RentState::Refused { word });
    assert_eq!(b.far.creates().len(), 0);
}

#[test]
fn an_instance_is_terminated_by_its_own_id_and_under_its_own_tags() {
    let mut b = Bench::new();
    let resource = b.a_box("a box");
    let good = b.down_ask(&resource, DownAction::DeleteBox, "an end");
    let changed = |change: &dyn Fn(&mut Down)| {
        let mut ask = good.clone();
        change(&mut ask);
        ask
    };
    let (late, not_ours) = (Moment(b.v.now() - 1), words::NOT_ITS_OWN);
    for (ask, word) in [
        (
            changed(&|ask| ask.resource.owner_tag = "v".into()),
            &not_ours,
        ),
        (
            changed(&|ask| ask.resource.create_key = id("other")),
            &not_ours,
        ),
        (
            changed(&|ask| ask.resource.incarnation = "i-1".into()),
            &not_ours,
        ),
        (
            changed(&|ask| ask.action = DownAction::Stop),
            &said::UNSUPPORTED,
        ),
        (changed(&|ask| ask.not_after = late), &words::TOO_LATE),
    ] {
        let word = word.clone();
        assert_eq!(b.down(&ask), RentState::Refused { word });
    }
    let strange = changed(&|ask| ask.resource.id = "vol-1&Action=RunInstances".into());
    let refused = b.ask::<RentState>(op::DOWN, &strange);
    assert_eq!(refused, Err(words::UNREADABLE));
    assert_eq!(b.far.ended().len(), 0);

    assert!(matches!(b.down(&good), RentState::Stopping { .. }));
    assert!(matches!(b.look_up("a box").state, RentState::Gone { .. }));
    assert!(matches!(b.down(&good), RentState::Gone { .. }));
    let ended = b.far.ended();
    assert_eq!(ended.len(), 1);
    assert_eq!(ended[0]["Action"], "TerminateInstances");
    assert_eq!(ended[0]["InstanceId.1"], resource.id);
    // Its volume went with it, and what ended is counted no more.
    let page = b.whole_meter();
    assert_eq!((page.boxes.len(), page.volumes.len()), (0, 0));
    assert_eq!(b.far.far().crossed, 0);
}

#[test]
fn an_instance_amazon_takes_back_is_told_apart_from_one_that_ended() {
    let mut b = Bench::new();
    let resource = b.a_box("a box");
    let reason = "Server.SpotInstanceTermination";
    b.far.far().ends(0, &resource.id, reason);
    let taken = b.look_up("a box").state;
    assert!(
        matches!(&taken, RentState::TakenAway { resource: of, .. } if *of == resource),
        "{taken:?}"
    );
    let end = b.down_ask(&resource, DownAction::DeleteBox, "an end");
    assert!(matches!(b.down(&end), RentState::TakenAway { .. }));
    assert_eq!(b.far.ended().len(), 0);
}

/// A volume that outlived its instance is found by the meter and deleted; one that an instance holds is not.
#[test]
fn a_volume_that_was_left_behind_is_found_and_deleted() {
    let mut b = Bench::new();
    let machine = b.a_box("a box");
    let id = b.far.far().first().volumes[0].id.clone();
    let volume = ResourceRef {
        kind: ResourceKind::Volume,
        id: id.clone(),
        incarnation: id.clone(),
        ..machine.clone()
    };
    let delete = b.down_ask(&volume, DownAction::DeleteVolume, "a volume's end");
    let word = said::BUSY;
    assert_eq!(b.down(&delete), RentState::Refused { word });
    assert_eq!(b.whole_meter().volumes.len(), 0);

    b.far.far().first().volumes[0].holder.clear();
    b.far.far().first().instances.clear();
    let page = b.whole_meter();
    assert_eq!((page.boxes.len(), page.volumes.len()), (0, 1));
    let found = &page.volumes[0];
    assert_eq!((&found.id, found.mounted), (&id, Some(false)));
    assert_eq!(found.lease_tag, b.label_of("a box"));
    assert_eq!(
        (&found.vault_tag, found.bytes),
        (&machine.owner_tag, 40 << 30)
    );

    assert!(matches!(b.down(&delete), RentState::Stopping { .. }));
    assert_eq!(b.far.ended()[0]["VolumeId"], id);
    assert!(b.far.far().first().volumes.is_empty());
    assert!(matches!(b.down(&delete), RentState::Gone { .. }));
}
