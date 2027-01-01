//! A signed route change, its revision, and its removal survive sync and reopen.
use super::{at, done_as, frame, id, level};
use crate::Gate;
use crate::core_body::part_a::setting::{CLEAR, Change, READ, SET, Slot, SlotValue, ValueInForce};
use crate::open::{OpenRequest, Start};
use crate::receive::exchange_until_quiet;
use crate::walk::bench::owner;
use crate::walk::paired::{disk, pair};
use core_base::register::Name;
use core_decls::setting::{SetBy, Value};
use core_gate_read::model_routes::{self, Destination, Endpoint, KEY_MODEL_ROUTES};
use core_rows::scope::Place;
use core_scope::route::{Carry, Route};
use core_setting::{SettingPlace, Source};

fn sync(primary: &mut Gate, peer: &mut Gate, ms: u64) {
    let result = exchange_until_quiet(primary, peer, at(ms), 8);
    assert!(result.quiet);
    for (a, b) in &result.reports {
        assert!(a.refused.is_empty(), "{:?}", a.refused);
        assert!(b.refused.is_empty(), "{:?}", b.refused);
    }
}

#[test]
fn model_routes_signed_sync_and_clear_in_reopened_vault() {
    let dir = tempfile::tempdir().unwrap();
    let peer_dir = tempfile::tempdir().unwrap();
    let reopen = |ms| {
        let args = disk(dir.path(), Start::NoRootYet, ms);
        Gate::open_existing(OpenRequest::from(args)).unwrap()
    };
    let mut primary = disk(dir.path(), Start::OwnersKey, 1000).open().unwrap();
    let mut peer = disk(peer_dir.path(), Start::Joining, 1050).open().unwrap();
    pair(&mut primary, &mut peer, None, 1100);
    sync(&mut primary, &mut peer, 1110);

    let route = Name::new("model.route.alpha");
    let endpoint = Endpoint {
        provider: "provider-one",
        filler: "filler-one",
        codec: "codec-one",
        scheme: "https",
        host: "models.example.test",
        port: 443,
        base_path: "/v1",
        account: Some("acct-one"),
        custody: Some("custody-one"),
        server: Some(("srv-key-1", "srv-one", id("server-entry-1"))),
    };
    let target = model_routes::target(&route, &endpoint);
    let world = Place::whole_world(id("model route world a"));
    let read = |gate: &Gate| {
        model_routes::read(
            &gate.store.snapshot(),
            &gate.tables.keys,
            &route,
            Destination::External(target),
            &[world],
        )
    };
    let empty = Value::Map(Default::default());
    let (value, _) = model_routes::preview(
        &empty,
        &route,
        target,
        &[(world, Some(level::PRIVATE))],
        &[],
    )
    .unwrap();
    let set = SlotValue {
        key: KEY_MODEL_ROUTES,
        place: SettingPlace::Vault,
        value,
    };
    assert!(done_as::<Change>(owner(&mut primary, SET, frame(&set), 1200)).signed);
    sync(&mut primary, &mut peer, 1250);
    assert_eq!(primary.folded.setting, peer.folded.setting);
    let expected = Route {
        name: route.clone(),
        carries: vec![Carry {
            bound: world,
            floor: level::PRIVATE,
        }],
    };
    for gate in [&primary, &peer] {
        let (actual, revision) = read(gate);
        assert_eq!(actual, expected);
        assert!(revision.is_some());
    }
    let before = read(&primary);
    drop(primary);
    let mut primary = reopen(1300);
    assert_eq!(read(&primary), before);

    let clear = Slot {
        key: KEY_MODEL_ROUTES,
        place: SettingPlace::Vault,
    };
    assert!(done_as::<Change>(owner(&mut primary, CLEAR, frame(&clear), 1350)).signed);
    let cleared = (
        Route {
            name: route.clone(),
            carries: vec![],
        },
        None,
    );
    assert_eq!(read(&primary), cleared);
    let after: ValueInForce = done_as(owner(&mut primary, READ, frame(&KEY_MODEL_ROUTES), 1360));
    assert_eq!(after.value, empty);
    assert_eq!(after.source, Source::Default);
    assert_eq!(after.mark, Some(SetBy::Risky));
    sync(&mut primary, &mut peer, 1400);
    assert_eq!(primary.folded.setting, peer.folded.setting);
    assert_eq!(read(&peer), cleared);
    drop(primary);
    assert_eq!(read(&reopen(1500)), cleared);
}
