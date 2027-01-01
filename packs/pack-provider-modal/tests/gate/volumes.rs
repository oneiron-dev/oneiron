//! Scratch volumes: made with a box under the cap, and deleted once no box holds them.

use crate::bench::{Bench, mount};
use crate::service::{Fault, On, Volume, WS_A};
use forms_compute::names::{op, words as said};
use forms_compute::rent::*;
use forms_compute::{MountMode, VolumeMount};
use pack_provider_modal::{wire, words};
use proofs_host::models::id;
use serde_json::json;

const CAP: u64 = 1 << 40;
const MIB: u64 = 1 << 20;
/// What the pack keeps free for what it does not see.
const MARGIN: u64 = 1 << 34;

fn other(size: Option<u64>) -> Volume {
    Volume {
        id: "vo-another".into(),
        size,
        most: 0,
        made_for: None,
    }
}

fn volume_of(b: &Bench, name: &str) -> ResourceRef {
    let of_box = b.told().resource.unwrap();
    let id = wire::volume_name(&id(name));
    let made = b
        .far
        .far()
        .of(WS_A)
        .volumes
        .get(&id)
        .map(|one| one.id.clone());
    ResourceRef {
        kind: ResourceKind::Volume,
        incarnation: made.unwrap_or_else(|| "vo-none".into()),
        id,
        ..of_box
    }
}

#[test]
fn a_scratch_volume_is_made_with_its_box_and_deleted_after_it() {
    let mut b = Bench::new();
    let ask = b.up_with_volume("a box", "a volume", 2_048);
    b.up(&ask);
    let volume = volume_of(&b, "a volume");
    let expected = json!([{ "name": volume.id, "path": "/scratch", "create": true,
        "growth_bytes": 2_048 * MIB }]);
    assert_eq!(b.far.bodies(On::Create)[0]["volumes"], expected);
    let page = b.meter();
    let [seen] = page.volumes.as_slice() else {
        panic!("one volume");
    };
    // It counts as the most it may grow to, at which the control app ends its box.
    let most = 2_048 * MIB;
    assert_eq!((seen.bytes, seen.bytes_max), (most, Some(most)));
    assert_eq!(
        (&seen.id, &seen.incarnation),
        (&volume.id, &volume.incarnation)
    );
    assert_eq!((seen.scratch, seen.mounted), (true, Some(true)));
    assert_eq!(seen.vault_tag, volume.owner_tag);

    // The same volume for a second box.
    let mut again = b.quote_ask();
    again.spec.ext.volume_mounts = vec![mount("a volume", 1)];
    assert_eq!(b.quote(&again).denials[0].word, said::VOLUME_HELD);

    let delete = b.down_ask(&volume, DownAction::DeleteVolume, "its end");
    let word = said::VOLUME_HELD;
    assert_eq!(b.down(&delete), RentState::Refused { word });
    let of_box = b.told().resource.unwrap();
    let end = b.down_ask(&of_box, DownAction::DeleteBox, "the end of the box");
    b.down(&end);
    let mut look_up = b.look_up_ask("a box");
    look_up.resource = Some(volume.clone());
    let state = |b: &mut Bench| {
        let reply: LookupReply = b.ask(op::LOOK_UP, &look_up).unwrap();
        reply.state
    };
    assert!(matches!(state(&mut b), RentState::Up { .. }));
    assert!(matches!(b.down(&delete), RentState::Stopping { .. }));
    b.far.far().of(WS_A).whole = false;
    let word = said::PARTIAL_READING;
    assert_eq!(state(&mut b), RentState::CannotTell { word });
    b.far.far().of(WS_A).whole = true;
    assert!(matches!(state(&mut b), RentState::Gone { .. }));
    assert!(matches!(b.down(&delete), RentState::Gone { .. }));
    assert_eq!(b.far.asked(On::EndVolume), 1);
}

/// What another made, or is no scratch, is not deleted: the request does not even leave.
#[test]
fn a_volume_that_is_no_scratch_of_ours_is_never_deleted() {
    let mut b = Bench::new();
    b.a_box("a box");
    let mut far = b.far.far();
    let volumes = &mut far.of(WS_A).volumes;
    volumes.insert("model-cache".into(), other(Some(412_000 * MIB)));
    let theirs = Volume {
        made_for: Some(("vanother".into(), "lanother".into())),
        ..other(Some(1))
    };
    volumes.insert("oneiron-scratch-theirs".into(), theirs);
    drop(far);
    for (name, word) in [
        ("model-cache", words::NOT_SCRATCH),
        ("oneiron-scratch-theirs", words::NOT_ITS_OWN),
    ] {
        let volume = ResourceRef {
            id: name.into(),
            incarnation: "vo-another".into(),
            ..volume_of(&b, "any")
        };
        let ask = b.down_ask(&volume, DownAction::DeleteVolume, name);
        assert_eq!(b.down(&ask), RentState::Refused { word });
    }
    assert_eq!(b.far.asked(On::EndVolume), 0);
    assert_eq!(b.far.far().of(WS_A).volumes.len(), 2);
}

/// Another volume stands under the name now. The one that was made for the lease is gone, and this one is nobody's here
/// to delete.
#[test]
fn another_volume_of_the_same_name_is_not_deleted() {
    let mut b = Bench::new();
    let ask = b.up_with_volume("a box", "a volume", 1);
    b.up(&ask);
    let volume = volume_of(&b, "a volume");
    let of_box = b.told().resource.unwrap();
    let end = b.down_ask(&of_box, DownAction::DeleteBox, "the end of the box");
    b.down(&end);
    let mut look_up = b.look_up_ask("a box");
    look_up.resource = Some(volume.clone());
    let word = words::NOT_ITS_OWN;
    // By its name alone, or under an id that it never had.
    for incarnation in [volume.id.clone(), "vo-none".into()] {
        let wrong = ResourceRef {
            incarnation,
            ..volume.clone()
        };
        let ask = b.down_ask(&wrong, DownAction::DeleteVolume, "a wrong one");
        let word = word.clone();
        assert_eq!(b.down(&ask), RentState::Refused { word });
    }
    let name = volume.id.clone();
    b.far.far().of(WS_A).volumes.get_mut(&name).unwrap().id = "vo-later".into();
    let delete = b.down_ask(&volume, DownAction::DeleteVolume, "its end");
    assert_eq!(b.down(&delete), RentState::Refused { word });
    let reply: LookupReply = b.ask(op::LOOK_UP, &look_up).unwrap();
    assert!(matches!(reply.state, RentState::Gone { .. }));
    assert_eq!(b.far.asked(On::EndVolume), 0);

    // It is replaced after the act: the request names the id, and the app refuses it.
    let now_there = ResourceRef {
        incarnation: "vo-later".into(),
        ..volume
    };
    let delete = b.down_ask(&now_there, DownAction::DeleteVolume, "the end of that one");
    b.far.far().lay(On::EndVolume, Fault::Status(409));
    b.down(&delete);
    let seen = b.far.seen();
    let mut ends = seen.iter().filter(|seen| seen.method == "DELETE");
    assert!(ends.any(|seen| seen.path == format!("/v1/volumes/{name}?incarnation=vo-later")));
    assert!(b.far.far().of(WS_A).volumes.contains_key(&name));
}

/// The cap is strict to the byte: what stands, what is asked for and the margin come to one under it, or nothing is
/// made.
#[test]
fn volumes_stay_strictly_under_the_cap() {
    let mut b = Bench::new();
    let mut ask = b.quote_ask();
    ask.spec.ext.volume_mounts = vec![mount("a volume", 1_024)];
    let growth = 1_024 * MIB;
    let stands = |b: &Bench, size| {
        let mut far = b.far.far();
        let volumes = &mut far.of(WS_A).volumes;
        volumes.insert("model-cache".into(), other(size));
    };
    for (total, fits) in [
        (CAP - MARGIN - 1, true),
        (CAP - MARGIN, false),
        (CAP, false),
    ] {
        stands(&b, Some(total - growth));
        let reply = b.quote(&ask);
        assert_eq!(!reply.offers.is_empty(), fits, "{total}");
        if !fits {
            let why = &reply.denials[0];
            assert_eq!((&why.word, why.has), (&words::VOLUME_CAP, Some(CAP)));
        }
        assert!(b.meter().flags.is_empty());
    }
    // A box without a volume adds nothing to them.
    let plain = b.quote_ask();
    assert_eq!(b.quote(&plain).offers.len(), 1);
    stands(&b, Some(CAP));
    assert_eq!(b.meter().flags, [said::VOLUME_OVER_CAP]);
    // One whose size was not read now may be any, also when the app calls its reading whole.
    stands(&b, None);
    assert_eq!(b.quote(&ask).denials[0].word, said::PARTIAL_READING);
    let page = b.meter();
    assert!(!page.whole && page.flags == [said::PARTIAL_READING]);
}

/// The volumes grew between the act and its request: the control app adds up the same again, refuses the create, and
/// the pack finds its word.
#[test]
fn the_control_app_refuses_at_the_cap_too() {
    let rest = CAP - MARGIN - 1_024 * MIB;
    for (stands, made) in [(rest - 1, 1), (rest, 0), (CAP, 0)] {
        let mut b = Bench::new();
        let ask = b.up_with_volume("a box", "a volume", 1_024);
        let state = b.up_then(&ask, |far| {
            let volumes = &mut far.of(WS_A).volumes;
            volumes.insert("model-cache".into(), other(Some(stands)));
        });
        assert_eq!(state, RentState::Requested);
        b.later(60_000);
        b.ticks();
        assert_eq!(b.far.far().of(WS_A).creates, made, "{stands}");
        let state = b.look_up("a box").state;
        let word = words::VOLUME_CAP;
        match made {
            1 => assert!(matches!(state, RentState::Up { .. })),
            _ => assert_eq!(state, RentState::Refused { word }),
        }
        assert_eq!(b.far.asked(On::Create), 1);
        let sent = b.far.bodies(On::Create).remove(0);
        assert_eq!(
            (&sent["owner_cap_bytes"], &sent["margin_bytes"]),
            (&json!(CAP), &json!(MARGIN))
        );
    }
}

/// A create that nobody heard the end of holds its volume's room. The time its box would have ended by lets nothing go:
/// only the app's word does, that it made it, that it refused it, or that it knows of none and none stands.
#[test]
fn what_was_asked_for_is_held_until_it_is_proved() {
    let half_mib = CAP / MIB / 2;
    let asks_again = |b: &mut Bench| {
        let mut ask = b.quote_ask();
        let rest = half_mib - MARGIN / MIB;
        ask.spec.ext.volume_mounts = vec![mount("another volume", rest)];
        b.quote(&ask).denials.first().map(|why| why.word.clone())
    };
    let held = Some(words::VOLUME_CAP);
    let mut b = Bench::new();
    let first = b.up_with_volume("a box", "a volume", half_mib);
    let (key, name) = (b.label_of("a box"), wire::volume_name(&id("a volume")));
    b.far.far().lay(On::Create, Fault::Dropped);
    b.up(&first);
    // It may still arrive.
    assert_eq!(asks_again(&mut b), held);
    // What is sent with the next create names it.
    let second = b.up_with_volume("a second box", "a small volume", 1);
    b.up(&second);
    let sent = b.far.bodies(On::Create).remove(1);
    assert_eq!(sent["pending_bytes"], json!({ &name: half_mib * MIB }));

    b.later(30 * 86_400_000);
    // The app took it, and nobody knows what became of it.
    let asked = json!({ "state": "asked" });
    b.far.far().of(WS_A).boxes.insert(key.clone(), asked);
    assert_eq!(asks_again(&mut b), held);
    b.far.far().of(WS_A).boxes.remove(&key);
    // The app does not answer.
    b.far.far().lay(On::OneBox, Fault::Status(500));
    assert_eq!(asks_again(&mut b), held);
    // A volume of the name stands and nobody says whose it is: both count.
    b.far
        .far()
        .of(WS_A)
        .volumes
        .insert(name.clone(), other(Some(0)));
    assert_eq!(asks_again(&mut b), held);
    b.far.far().of(WS_A).volumes.remove(&name);
    // The app holds it itself.
    let bytes = half_mib * MIB;
    b.far.far().of(WS_A).pending.insert(name.clone(), bytes);
    assert_eq!(asks_again(&mut b), held);
    b.far.far().of(WS_A).pending.clear();
    // It knows of no such create, takes none that comes this late, and no volume has the name.
    assert_eq!(asks_again(&mut b), None);
}

/// The reply was lost and the box stands. What was held goes only when the app names each volume by its own id.
#[test]
fn what_was_held_goes_when_its_volume_is_confirmed() {
    let mut b = Bench::new();
    let ask = b.up_with_volume("a box", "a volume", CAP / MIB / 2);
    b.far.far().lay(On::Create, Fault::ReplyLost);
    b.far.far().lay(On::OneBox, Fault::Status(404));
    for _ in 0..40 {
        b.far.far().lay(On::OneBox, Fault::Status(500));
    }
    b.up(&ask);
    let (key, name) = (b.label_of("a box"), wire::volume_name(&id("a volume")));
    b.far.far().calm();
    let good = b.far.far().of(WS_A).boxes[&key].clone();
    let mut again = b.quote_ask();
    again.spec.ext.volume_mounts = vec![mount("another volume", 1)];
    let mut named = good.clone();
    named["volumes"] = json!({});
    b.far.far().of(WS_A).boxes.insert(key.clone(), named);
    let twice = b.quote(&again).denials;
    assert_eq!(twice[0].word, words::VOLUME_CAP);
    b.far.far().of(WS_A).boxes.insert(key, good);
    assert_eq!(b.quote(&again).offers.len(), 1);
    assert!(b.far.far().of(WS_A).volumes.contains_key(&name));
}

#[test]
fn only_a_scratch_volume_in_a_place_of_its_own_is_mounted() {
    let mut b = Bench::new();
    let good = mount("a volume", 1);
    let change = |work: fn(&mut VolumeMount)| {
        let mut one = good.clone();
        work(&mut one);
        one
    };
    let second = VolumeMount {
        target: "/scratch/inner".into(),
        ..mount("another", 1)
    };
    for mounts in [
        vec![change(|one| one.scratch = false)],
        vec![change(|one| one.mode = MountMode::ReadOnly)],
        // Nothing bounds what it may be written.
        vec![change(|one| one.write_growth_mib = 0)],
        vec![change(|one| one.write_growth_mib = u64::MAX)],
        vec![change(|one| one.target = "/etc".into())],
        vec![good.clone(), second],
        vec![good.clone(), change(|one| one.target = "/elsewhere".into())],
    ] {
        let mut ask = b.quote_ask();
        ask.spec.ext.volume_mounts = mounts;
        assert_eq!(b.quote(&ask).denials[0].word, said::MOUNT);
    }
}
