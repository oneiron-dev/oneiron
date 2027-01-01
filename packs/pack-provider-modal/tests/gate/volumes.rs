//! Scratch volumes: made with a box under the cap, and deleted once no box holds them.

use crate::bench::{Bench, mount};
use crate::service::{On, Volume, WS_A};
use core_pack_api::rows::scope::Moment;
use forms_compute::names::words as said;
use forms_compute::rent::*;
use forms_compute::{MountMode, VolumeMount};
use pack_provider_modal::{wire, words};
use proofs_host::models::id;
use serde_json::json;

const CAP_MIB: u64 = 1 << 20;
/// What the pack keeps free for what it does not see.
const MARGIN_MIB: u64 = 1 << 14;

fn other(size_mib: Option<u64>) -> Volume {
    Volume {
        size_mib,
        peak_mib: 0,
        made_for: None,
    }
}

fn volume_of(b: &Bench, name: &str) -> ResourceRef {
    let of_box = b.told().resource.unwrap();
    let id = wire::volume_name(&id(name));
    ResourceRef {
        kind: ResourceKind::Volume,
        incarnation: id.clone(),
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
    let expected =
        json!([{ "name": volume.id, "path": "/scratch", "create": true, "growth_mib": 2_048 }]);
    assert_eq!(b.far.bodies(On::Create)[0]["volumes"], expected);
    let page = b.meter();
    let [seen] = page.volumes.as_slice() else {
        panic!("one volume");
    };
    // It counts as the most it may grow to, and Modal holds it to nothing.
    assert_eq!((seen.bytes, seen.bytes_max), (2_048 << 20, None));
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
        let reply: LookupReply = b.ask(forms_compute::names::op::LOOK_UP, &look_up).unwrap();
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
    volumes.insert("model-cache".into(), other(Some(412_000)));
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
            incarnation: name.into(),
            ..volume_of(&b, "any")
        };
        let ask = b.down_ask(&volume, DownAction::DeleteVolume, name);
        assert_eq!(b.down(&ask), RentState::Refused { word });
    }
    assert_eq!(b.far.asked(On::EndVolume), 0);
    assert_eq!(b.far.far().of(WS_A).volumes.len(), 2);
}

/// The cap is strict: with what stands, what is asked for and the margin one MiB under it fits, and exactly it does
/// not.
#[test]
fn volumes_stay_strictly_under_the_cap() {
    let mut b = Bench::new();
    let mut ask = b.quote_ask();
    ask.spec.ext.volume_mounts = vec![mount("a volume", 1_024)];
    let most = CAP_MIB - MARGIN_MIB - 1_024;
    for (stands, fits) in [(most - 1, true), (most, false), (most + 1, false)] {
        let mut far = b.far.far();
        far.of(WS_A)
            .volumes
            .insert("model-cache".into(), other(Some(stands)));
        drop(far);
        let reply = b.quote(&ask);
        assert_eq!(!reply.offers.is_empty(), fits, "{stands}");
        if !fits {
            let why = &reply.denials[0];
            assert_eq!((&why.word, why.has), (&words::VOLUME_CAP, Some(1 << 40)));
        }
        assert!(b.meter().flags.is_empty());
    }
    // A box without a volume adds nothing to them.
    let plain = b.quote_ask();
    assert_eq!(b.quote(&plain).offers.len(), 1);
    b.far
        .far()
        .of(WS_A)
        .volumes
        .insert("model-cache".into(), other(Some(CAP_MIB)));
    assert_eq!(b.meter().flags, [said::VOLUME_OVER_CAP]);
    // One whose size nobody read may be any.
    b.far
        .far()
        .of(WS_A)
        .volumes
        .insert("model-cache".into(), other(None));
    assert_eq!(b.quote(&ask).denials[0].word, said::PARTIAL_READING);
}

/// The volumes grew between the act and its request: the control app's own lock refuses the create, and the pack finds
/// its word.
#[test]
fn the_control_app_refuses_at_the_cap_too() {
    for (stands, made) in [(CAP_MIB - 1_025, 1), (CAP_MIB - 1_024, 0), (CAP_MIB, 0)] {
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
        match made {
            1 => assert!(matches!(state, RentState::Up { .. })),
            _ => assert_eq!(
                state,
                RentState::Refused {
                    word: words::VOLUME_CAP
                }
            ),
        }
        assert_eq!(b.far.asked(On::Create), 1);
    }
}

/// A create that nobody heard the end of holds its volume's room until the time its box would have ended.
#[test]
fn a_volume_that_was_asked_for_and_not_seen_counts() {
    let mut b = Bench::new();
    let half = CAP_MIB / 2;
    let first = b.up_with_volume("a box", "a volume", half);
    b.far.far().lay(On::Create, crate::service::Fault::Dropped);
    b.up(&first);
    let mut ask = b.quote_ask();
    ask.spec.ext.volume_mounts = vec![mount("another volume", half)];
    assert_eq!(b.quote(&ask).denials[0].word, words::VOLUME_CAP);
    b.later(first.offer.ends_at.0 - b.v.now());
    ask.spec.ext.deadline = Moment(b.v.now() + 36_000_000);
    ask.spec.ext.volume_mounts[0].write_growth_mib = half - MARGIN_MIB;
    assert_eq!(b.quote(&ask).offers.len(), 1);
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
        vec![change(|one| one.write_growth_mib = 0)],
        vec![change(|one| one.target = "/etc".into())],
        vec![good.clone(), second],
        vec![good.clone(), change(|one| one.target = "/elsewhere".into())],
    ] {
        let mut ask = b.quote_ask();
        ask.spec.ext.volume_mounts = mounts;
        assert_eq!(b.quote(&ask).denials[0].word, said::MOUNT);
    }
}
