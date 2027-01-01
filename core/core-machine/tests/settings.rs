//! Round trips through the declared Setting keys and the installation's real store.

use core_decls::setting::{CompareRule, PlaceKind, SetBy, Sync, Value};
use core_machine::settings::*;
use core_machine::{AgentReachDefault, MachineId, words};
use core_rows::scope::Moment;
use core_rows::store::{Batch, Change, Draft, Stamp};
use core_secret::signing::MlDsa87ProviderId;
use core_setting::{KeyTable, ReadAt, SettingPlace, set, value_in_force};
use core_store::{Store, WriteHandle};
use std::path::PathBuf;

fn commit(handle: &mut WriteHandle, batch: Batch) {
    let id = MachineId::of(&[b"gate"]).0;
    let stamp = Stamp { who: id, when: Moment(1), basis: id, machine: id };
    handle.apply(Change::from_batch(batch, &stamp)).unwrap();
}

fn installation() -> (Store, WriteHandle, KeyTable) {
    let (store, mut handle) = Store::open_in_memory();
    let keys = key_table();
    commit(&mut handle, core_setting::first_commit(&keys));
    (store, handle, keys)
}

fn text(value: &str) -> Value {
    Value::Text(value.into())
}

#[test]
fn install_settings_only_change_the_machine_the_owner_named() {
    use SetBy::{Normal, Risky};
    use Value::{Bool, Int, List};
    let (store, mut handle, keys) = installation();
    let home = MachineId::of(&[b"home"]);
    let other = MachineId::of(&[b"peer"]);
    let declarations = setting_keys();
    let slot = SettingPlace::Machine(home.0);
    let paths = List(vec![text("/srv/shared")]);
    let cases = [
        (KEY_WS_LISTEN, Risky, text("127.0.0.1:0"), text("0.0.0.0:9000")),
        (KEY_WS_ADDRESS, Risky, text(""), text("127.0.0.1:9000")),
        (KEY_WS_PLAIN_BEYOND_LOOPBACK, Risky, Bool(false), Bool(true)),
        (KEY_PEER_REDIAL_MS, Normal, Int(500), Int(150)),
        (KEY_MCP_HTTP_LISTEN, Risky, text(""), text("[::1]:41234")),
        (KEY_STEP_PROFILE, Normal, text("off"), text("all")),
        (KEY_MLDSA87_PROVIDER, Risky, text("fastpq"), text("ml-dsa")),
        (KEY_UNIT_READABLE_PATHS, Risky, List(vec![]), paths),
    ];
    assert!(unit_readable_paths_in_force(&store.snapshot(), &keys, &home).is_empty());
    for (key, access, default, custom) in cases {
        let decl = declarations.iter().find(|k| k.name == key).unwrap();
        let strictest = if key == KEY_MLDSA87_PROVIDER { text("ml-dsa") } else { default.clone() };
        assert_eq!(decl.places, [PlaceKind::Machine], "{key}");
        assert_eq!(decl.sync, Sync::Install, "{key}");
        assert_eq!(decl.set_by, access, "{key}");
        assert_eq!(decl.rule, CompareRule::NotComparable, "{key}");
        assert_eq!(decl.default, default, "{key}");
        assert_eq!(decl.strictest, strictest, "{key}");
        let read = |machine| {
            let at = ReadAt { machine: Some(machine), ..ReadAt::vault() };
            value_in_force(&store.snapshot(), &keys, &key, &at).unwrap().value
        };
        assert_eq!(read(home.0), default, "{key}");
        let batch = set(&store.snapshot(), &keys, &key, slot.clone(), custom.clone()).unwrap();
        commit(&mut handle, batch);
        assert_eq!(read(home.0), custom, "{key}");
        assert_eq!(read(other.0), default, "{key}");
        assert!(set(&store.snapshot(), &keys, &key, SettingPlace::Vault, custom).is_err(), "{key}");
    }

    let paths = |keys: &KeyTable, machine: &MachineId| {
        unit_readable_paths_in_force(&store.snapshot(), keys, machine)
    };
    assert_eq!(paths(&keys, &home), [PathBuf::from("/srv/shared")]);
    assert!(paths(&keys, &other).is_empty());
    assert!(paths(&KeyTable::build([]).unwrap(), &home).is_empty());
    let corrupt = Draft::new(
        core_setting::value_row_key(&KEY_UNIT_READABLE_PATHS, &slot),
        core_setting::KIND_VALUE,
        core_setting::store_place(&slot),
        vec![0xff, 0xff],
    );
    commit(&mut handle, Batch::new().put(corrupt));
    assert!(paths(&keys, &home).is_empty());
}

#[test]
fn machine_readers_reject_malformed_values_and_keep_path_order() {
    use MlDsa87ProviderId::{FastPq, RustCrypto};
    assert_eq!(mldsa87_provider_of_value(&text("fastpq")), FastPq);
    for bad in [text("ml-dsa"), text("unknown"), Value::Int(1)] {
        assert_eq!(mldsa87_provider_of_value(&bad), RustCrypto);
    }
    for bad in [Value::Int(1), text("/data"), Value::List(vec![text("/data"), Value::Int(2)])] {
        assert!(unit_readable_paths_of_value(&bad).is_empty());
    }
    let paths = Value::List(vec![text("/data/b"), text("/data/a"), text("/data/b")]);
    assert_eq!(unit_readable_paths_of_value(&paths), [PathBuf::from("/data/b"), PathBuf::from("/data/a")]);
    for off in [text("off"), text(" "), Value::Int(1)] {
        assert_eq!(StepProfile::of_value(&off), StepProfile::Off);
    }
    assert_eq!(StepProfile::of_value(&text("all")), StepProfile::All);
    let named = ["memory.search".to_owned(), "recall.ask".to_owned()];
    assert_eq!(StepProfile::of_value(&text("memory.search, recall.ask")), StepProfile::Verbs(named.into()));
}

#[test]
fn http_listen_accepts_only_literal_loopback_addresses_or_empty() {
    assert_eq!(LoopbackListen::parse("").unwrap(), None);
    for address in ["127.0.0.1:41234", "[::1]:41234", "127.0.0.1:0"] {
        let listen = LoopbackListen::parse(address).unwrap().unwrap();
        assert_eq!(listen.addr().to_string(), address);
    }
    for bad in [
        "0.0.0.0:41234", "[::]:41234", "192.0.2.1:41234", "10.0.0.1:41234",
        "[::ffff:127.0.0.1]:41234", "localhost:41234", "example.com:41234",
        "/tmp/mcp.sock", "unix:/tmp/mcp.sock", "http://127.0.0.1:41234",
        " 127.0.0.1:41234", "127.0.0.1:41234 ",
    ] {
        assert_eq!(LoopbackListen::parse(bad).unwrap_err().word, words::MCP_HTTP_NOT_LOOPBACK, "{bad}");
    }
    let bad_type = LoopbackListen::of_value(&Value::Int(1)).unwrap_err();
    assert_eq!(bad_type.word, words::MCP_HTTP_NOT_LOOPBACK);
}

#[test]
fn the_agent_reach_default_is_a_risky_vault_key_that_refuses_any_other_word() {
    let key = KEY_AGENT_REACH_DEFAULT;
    let decl = setting_keys().into_iter().find(|k| k.name == key).unwrap();
    assert_eq!(decl.places, [PlaceKind::Vault]);
    assert_eq!(decl.set_by, SetBy::Risky);
    assert_eq!(decl.rule, CompareRule::NotComparable);
    assert_eq!(decl.default, text("any_admitted_machine"));
    assert_eq!(decl.strictest, text("named_only"));
    let (store, _, keys) = installation();
    let write = |place, value| set(&store.snapshot(), &keys, &key, place, value);
    for mode in [AgentReachDefault::AnyAdmittedMachine, AgentReachDefault::NamedOnly] {
        assert_eq!(AgentReachDefault::from_setting(mode.setting()), Some(mode));
        write(SettingPlace::Vault, text(mode.setting())).unwrap();
    }
    let machine = SettingPlace::Machine(MachineId::of(&[b"home"]).0);
    assert!(write(machine, text("named_only")).is_err());
    for bad in ["everywhere", "Named_Only", ""] {
        assert_eq!(AgentReachDefault::from_setting(bad), None);
        let err = write(SettingPlace::Vault, text(bad)).unwrap_err();
        assert_eq!(err.word, words::AGENT_REACH_DEFAULT_UNKNOWN);
    }
    let err = write(SettingPlace::Vault, Value::Bool(true)).unwrap_err();
    assert_eq!(err.word, core_setting::words::WRONG_TYPE);
}
