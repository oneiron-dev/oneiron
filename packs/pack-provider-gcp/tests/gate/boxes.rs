//! One key, one machine: its create, which names its own end, and its end.

use crate::bench::{Bench, IMAGE, RUN_MS};
use crate::google::{PROJECTS, query};
use core_gate::meter::Stage;
use core_pack_api::rows::scope::Moment;
use forms_compute::kit::{idem, label};
use forms_compute::names::{op, words as said};
use forms_compute::rent::*;
use pack_provider_gcp::{wire, words};
use proofs_host::models::id;
use serde_json::{Value, json};

#[test]
fn a_create_carries_its_own_end_and_is_sent_once() {
    let mut b = Bench::new();
    let ask = b.up_ask("a box");
    assert_eq!(b.up(&ask), RentState::Requested);

    let creates = b.far.creates();
    assert_eq!(creates.len(), 1);
    let sent: Value = serde_json::from_slice(&creates[0].body).unwrap();
    let (name, tag) = (
        b.label_of("a box"),
        label::vault_tag(&b.ctx.scope, &b.ctx.account),
    );
    let labels = json!({ label::VAULT: tag, label::LEASE: name });
    let mut disk_labels = labels.clone();
    disk_labels[wire::SCRATCH] = json!("true");
    assert_eq!((&sent["name"], &sent["labels"]), (&json!(name), &labels));
    assert_eq!(
        sent["scheduling"],
        json!({
            "provisioningModel": "STANDARD", "maxRunDuration": { "seconds": "600" },
            "instanceTerminationAction": "DELETE", "onHostMaintenance": "TERMINATE",
            "automaticRestart": false,
        })
    );
    let disk = &sent["disks"][0];
    assert_eq!(
        (&disk["autoDelete"], &disk["boot"]),
        (&json!(true), &json!(true))
    );
    assert_eq!(
        disk["initializeParams"],
        json!({ "sourceImage": IMAGE, "diskSizeGb": "20", "labels": disk_labels })
    );
    assert!(sent.get("metadata").is_none());
    assert_eq!(
        query(&creates[0], "requestId"),
        wire::request_id(&ask.create_key)
    );

    let told = b.told();
    assert_eq!((told.outcome, told.word), (UpOutcome::Sent, None));
    assert_eq!(told.offer_digest, idem::offer_digest(&ask.offer));
    let resource = told.resource.expect("the machine");
    assert_eq!(resource.id, format!("us-central1-a.{name}"));
    let state = b.look_up("a box").state;
    let RentState::Up {
        resource: up,
        address,
        started_at,
    } = state
    else {
        panic!("{state:?}");
    };
    assert_eq!((up, address.as_str()), (resource, "192.0.2.7"));
    assert!(started_at > Moment(0));

    for _ in 0..2 {
        assert_eq!(b.up(&ask), RentState::Requested);
    }
    assert_eq!((b.far.creates().len(), b.heard().ups.len()), (1, 1));
    assert_eq!(b.stage("a box"), Stage::Accepted);
    // The logins were renewed over TLS by their client, and none stands in a row.
    assert!(b.far.far().renewed >= 1);
    assert!(!b.rows_hold(&LOGINS));
}

const LOGINS: [&str; 3] = [
    crate::google::CLIENT_SECRET,
    "stand-in-refresh-",
    "stand-in-access-",
];

/// A create that waits to leave, and one read again after the vault was closed, hold no login and no pairing link: one with
/// a link is refused before anything is written.
#[test]
fn no_row_of_a_waiting_create_holds_a_secret() {
    let mut b = Bench::new();
    let good = b.up_ask("a box");
    let mut linked = b.up_ask("a linked box");
    linked.link = b"oneiron:pair:made-up".to_vec();
    let word = said::UNSUPPORTED;
    assert_eq!(b.up(&linked), RentState::Refused { word });
    assert_eq!(b.not_after(linked.create_key), None);

    assert_eq!(b.up_held(&good), RentState::Requested);
    assert_eq!(b.far.creates().len(), 0);
    let cutoff = good.offer.expires.min(good.offer.latest_accept);
    assert_eq!(b.not_after(good.create_key), Some(cutoff));
    let secrets = [LOGINS[0], LOGINS[1], LOGINS[2], "oneiron:pair:made-up"];
    assert!(!b.rows_hold(&secrets));
    // The vault was opened again, and the one create leaves.
    b.ticks();
    assert_eq!(
        (b.far.creates().len(), b.stage("a box")),
        (1, Stage::Accepted)
    );
    assert!(!b.rows_hold(&secrets));
    assert_eq!(b.up(&good), RentState::Requested);
    assert_eq!(b.far.creates().len(), 1);
}

/// What stands for a key is answered to the very offer and enrolment it was made under.
#[test]
fn a_key_is_answered_for_its_own_offer_alone() {
    let mut b = Bench::new();
    let good = b.up_ask("a box");
    b.up(&good);
    let mut another = good.clone();
    another.offer.quoted_at = Moment(another.offer.quoted_at.0 + 1);
    assert_eq!(b.ask::<RentState>(op::UP, &another), Err(words::WRONG_KEYS));
    assert_eq!(b.up(&good), RentState::Requested);
    assert_eq!(b.far.creates().len(), 1);
}

#[test]
fn a_changed_offer_an_old_one_and_a_strange_key_make_nothing() {
    let mut b = Bench::new();
    let good = b.up_ask("a box");
    let mut dearer = good.clone();
    dearer.offer.maximum += 1;
    let mut longer = good.clone();
    longer.spec.ext.run_ms += 1_000;
    let mut elsewhere = good.clone();
    elsewhere.offer.region = "europe-west1".into();
    let mut another_build = good.clone();
    another_build.offer.provider_pin = id("another build of this pack");
    let mut another_image = good.clone();
    another_image.offer.image.push('x');
    let mut part = good.clone();
    part.spec.ext.run_ms += 500;
    for changed in [
        dearer,
        longer,
        elsewhere,
        another_build,
        another_image,
        part,
    ] {
        let word = said::OFFER_CHANGED;
        assert_eq!(b.up(&changed), RentState::Refused { word });
    }
    let other = Up {
        create_key: id("a key of its own"),
        ..good.clone()
    };
    assert_eq!(b.ask::<RentState>(op::UP, &other), Err(words::WRONG_KEYS));
    b.later(600_000);
    let word = said::OFFER_EXPIRED;
    assert_eq!(b.up(&good), RentState::Refused { word });
    assert_eq!(b.far.creates().len(), 0);
}

#[test]
fn a_machine_is_stopped_and_deleted_and_its_time_is_googles_own() {
    let mut b = Bench::new();
    let resource = b.a_box("a box");
    let stop = b.down_ask(&resource, DownAction::Stop, "a stop");
    assert!(matches!(b.down(&stop), RentState::Stopping { .. }));
    assert!(matches!(
        b.look_up("a box").state,
        RentState::Stopped { .. }
    ));

    let mut theirs = b.down_ask(&resource, DownAction::DeleteBox, "theirs");
    theirs.resource.owner_tag = "vanother".into();
    let mut reborn = b.down_ask(&resource, DownAction::DeleteBox, "reborn");
    reborn.resource.incarnation = "1".into();
    for not_ours in [theirs, reborn] {
        let word = words::NOT_ITS_OWN;
        assert_eq!(b.down(&not_ours), RentState::Refused { word });
    }
    let mut late = b.down_ask(&resource, DownAction::DeleteBox, "late");
    late.not_after = Moment(b.v.now());
    let word = words::TOO_LATE;
    assert_eq!(b.down(&late), RentState::Refused { word });
    assert_eq!(b.far.asked("DELETE "), 0);

    b.later(120_000);
    let delete = b.down_ask(&resource, DownAction::DeleteBox, "a delete");
    let last = Some(delete.not_after);
    assert!(matches!(b.down(&delete), RentState::Stopping { .. }));
    assert_eq!(b.not_after(delete.op_id), last);
    let gone = b.look_up("a box").state;
    assert!(
        matches!(gone, RentState::Gone { billed_ms: Some(ms), .. } if ms >= 120_000),
        "{gone:?}"
    );
    assert_eq!(b.down(&delete), gone);
    assert_eq!(b.far.asked("DELETE "), 1);
}

/// A disk that outlived its machine is looked up and deleted by its own number: that the machine is gone says nothing of it.
#[test]
fn a_disk_that_outlived_its_machine_is_not_gone_with_it() {
    let mut b = Bench::new();
    let machine = b.a_box("a box");
    let name = b.label_of("a box");
    let disk = b.far.far().first().disks[&name].clone();
    let delete = b.down_ask(&machine, DownAction::DeleteBox, "a delete");
    b.down(&delete);
    b.far.far().first().disks.insert(name.clone(), disk);
    let page = b.whole_meter();
    assert_eq!((page.boxes.len(), page.volumes.len()), (0, 1));
    let disk = &page.volumes[0];
    assert_eq!(
        (&disk.lease_tag, &disk.vault_tag, disk.scratch),
        (&name, &machine.owner_tag, true)
    );
    let volume = ResourceRef {
        kind: ResourceKind::Volume,
        id: disk.id.clone(),
        incarnation: disk.incarnation.clone(),
        ..machine
    };
    let look_up = |b: &mut Bench, of: &ResourceRef| {
        let mut ask = b.look_up_ask("a box");
        ask.resource = Some(of.clone());
        b.ask::<LookupReply>(op::LOOK_UP, &ask).unwrap().state
    };
    assert!(matches!(b.look_up("a box").state, RentState::Gone { .. }));
    let stands = look_up(&mut b, &volume);
    assert!(
        matches!(&stands, RentState::Stopped { resource, .. } if *resource == volume),
        "{stands:?}"
    );

    // It hangs on a machine, it is not marked to be thrown away, and another number or lease is another disk.
    let end = |b: &mut Bench, of: &ResourceRef, op_id: &str| {
        let ask = b.down_ask(of, DownAction::DeleteVolume, op_id);
        b.down(&ask)
    };
    let word = said::BUSY;
    assert_eq!(end(&mut b, &volume, "one"), RentState::Refused { word });
    b.far.far().first().disks.get_mut(&name).unwrap()["users"] = json!([]);
    b.far.far().first().disks.get_mut(&name).unwrap()["labels"][wire::SCRATCH] = json!("no");
    let word = said::VOLUME_HELD;
    assert_eq!(end(&mut b, &volume, "two"), RentState::Refused { word });
    b.far.far().first().disks.get_mut(&name).unwrap()["labels"][wire::SCRATCH] = json!("true");
    let mut reborn = volume.clone();
    reborn.incarnation = "1".into();
    let mut unpaid = volume.clone();
    unpaid.original_effect = id("another effect");
    for other in [&reborn, &unpaid] {
        let word = words::NOT_ITS_OWN;
        assert_eq!(end(&mut b, other, "three"), RentState::Refused { word });
        let state = look_up(&mut b, other);
        assert!(matches!(state, RentState::CannotTell { .. }), "{state:?}");
    }
    let relabel = |b: &Bench, lease: &str| {
        let mut far = b.far.far();
        far.first().disks.get_mut(&name).unwrap()["labels"][label::LEASE] = json!(lease);
    };
    relabel(&b, "lanother");
    let word = words::NOT_ITS_OWN;
    let found = look_up(&mut b, &volume);
    assert_eq!(found, RentState::CannotTell { word });
    relabel(&b, &name);
    assert_eq!(b.far.asked("DELETE "), 1);

    let delete = b.down_ask(&volume, DownAction::DeleteVolume, "a disk's end");
    assert!(matches!(b.down(&delete), RentState::Stopping { .. }));
    assert!(b.far.far().first().disks.is_empty());
    assert!(matches!(b.down(&delete), RentState::Gone { .. }));
    assert!(matches!(look_up(&mut b, &volume), RentState::Gone { .. }));
    let snapshot = b.down_ask(&volume, DownAction::DeleteSnapshot, "a snapshot's end");
    let word = said::UNSUPPORTED;
    assert_eq!(b.down(&snapshot), RentState::Refused { word });
}

/// Nobody ends these: Google deletes one at the end of its run, and takes the other back.
#[test]
fn what_google_ends_by_itself_is_told_apart() {
    let mut b = Bench::new();
    b.a_box("a box");
    b.later(RUN_MS);
    let gone = b.look_up("a box").state;
    assert!(
        matches!(
            gone,
            RentState::Gone {
                billed_ms: Some(RUN_MS),
                ..
            }
        ),
        "{gone:?}"
    );
    assert!(b.far.far().first().disks.is_empty());

    let resource = b.a_box("another box");
    let (name, now) = (b.label_of("another box"), b.v.now());
    b.far
        .far()
        .ends(PROJECTS[0], &name, "compute.instances.preempted", now);
    let taken = b.look_up("another box").state;
    assert!(
        matches!(&taken, RentState::TakenAway { resource: of, .. } if *of == resource),
        "{taken:?}"
    );
}
