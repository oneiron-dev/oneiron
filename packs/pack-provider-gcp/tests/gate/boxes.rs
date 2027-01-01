//! One key, one machine: its create, which names its own end, and its end.

use crate::bench::{Bench, IMAGE, RUN_MS};
use crate::google::{PROJECTS, query};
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
    let mut ask = b.up_ask("a box");
    ask.link = b"oneiron:pair:made-up".to_vec();
    assert_eq!(b.up(&ask), RentState::Requested);

    let creates = b.far.creates();
    assert_eq!(creates.len(), 1);
    let sent: Value = serde_json::from_slice(&creates[0].body).unwrap();
    let (name, tag) = (
        b.label_of("a box"),
        label::vault_tag(&b.ctx.scope, &b.ctx.account),
    );
    let labels = json!({ label::VAULT: tag, label::LEASE: name });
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
        json!({ "sourceImage": IMAGE, "diskSizeGb": "20", "labels": labels })
    );
    assert_eq!(
        sent["metadata"]["items"],
        json!([{ "key": wire::PAIRING_LINK, "value": "oneiron:pair:made-up" }])
    );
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
    // The logins were renewed over TLS by their client, and none stands in a row.
    assert!(b.far.far().renewed >= 1);
    b.v.close();
    for secret in [
        crate::google::CLIENT_SECRET,
        "stand-in-refresh-",
        "stand-in-access-",
    ] {
        assert!(
            !b.v.machine.a_stored_row_holds(secret.as_bytes()),
            "{secret}"
        );
    }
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
    for changed in [dearer, longer, elsewhere] {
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
    late.not_after = Moment(b.v.now() - 1);
    let word = words::TOO_LATE;
    assert_eq!(b.down(&late), RentState::Refused { word });
    assert_eq!(b.far.asked("DELETE "), 0);

    b.later(120_000);
    let delete = b.down_ask(&resource, DownAction::DeleteBox, "a delete");
    assert!(matches!(b.down(&delete), RentState::Stopping { .. }));
    let gone = b.look_up("a box").state;
    assert!(
        matches!(gone, RentState::Gone { billed_ms: Some(ms), .. } if ms >= 120_000),
        "{gone:?}"
    );
    assert_eq!(b.down(&delete), gone);
    assert_eq!(b.far.asked("DELETE "), 1);
}

/// A disk that outlived its machine is deleted by its own number; a snapshot is not made here.
#[test]
fn an_orphaned_disk_is_deleted() {
    let mut b = Bench::new();
    let machine = b.a_box("a box");
    let name = b.label_of("a box");
    b.far.far().first().machines.clear();
    let page = b.whole_meter();
    assert_eq!((page.boxes.len(), page.volumes.len()), (0, 1));
    let disk = &page.volumes[0];
    assert_eq!(
        (&disk.lease_tag, &disk.vault_tag),
        (&name, &machine.owner_tag)
    );
    let volume = ResourceRef {
        kind: ResourceKind::Volume,
        id: disk.id.clone(),
        incarnation: disk.incarnation.clone(),
        ..machine
    };
    let delete = b.down_ask(&volume, DownAction::DeleteVolume, "a disk's end");
    assert!(matches!(b.down(&delete), RentState::Stopping { .. }));
    assert!(b.far.far().first().disks.is_empty());
    assert!(matches!(b.down(&delete), RentState::Gone { .. }));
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
