//! Integration tests for `host_door_client::keys::call_from_folder` on disposable folders and
//! the real seats socket.

use core_people::PersonId;
use host_door_client::fresh_name;
use host_door_client::keys::{OWN_KEY_FILE, OwnKey, RECOVERY_KIT_HEAD, call_from_folder};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::path::Path;

const PROGRAM: &str = env!("CARGO_BIN_EXE_host-node");

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn hex<T: Serialize>(args: &T) -> String {
    core_base::hex::encode(&postcard::to_allocvec(args).expect("plain data"))
}

fn done<O: DeserializeOwned>(answer: &Value) -> O {
    assert_eq!(answer["result"]["answer"], "done", "{answer}");
    let hex_str = answer["result"]["output_raw"].as_str().expect("output_raw");
    let raw = core_base::hex::decode_vec_any_case(hex_str).expect("hex");
    postcard::from_bytes(&raw).expect("output decodes")
}

fn acted_as(result: &Value, person: PersonId) -> bool {
    let person = serde_json::to_value(person).expect("person id json");
    result["receipt"]["actor"]
        .to_string()
        .contains(person.as_str().expect("person id string"))
}

fn snapshot_folder(folder: &Path) -> Option<BTreeMap<String, Vec<u8>>> {
    if !folder.exists() {
        return None;
    }
    let mut entries = BTreeMap::new();
    for entry in fs::read_dir(folder).expect("read folder") {
        let entry = entry.expect("dir entry");
        let name = entry.file_name().to_string_lossy().into_owned();
        let bytes = fs::read(entry.path()).expect("read entry");
        entries.insert(name, bytes);
    }
    Some(entries)
}

fn assert_invalid_before_rpc(
    probe_path: &Path,
    listener: &UnixListener,
    folder: &Path,
    params: &str,
    forbidden: &[&str],
) {
    let before = snapshot_folder(folder);
    let err = call_from_folder(probe_path, folder, params).expect_err("must fail");
    assert_eq!(err.kind(), ErrorKind::InvalidInput, "got error: {err}");
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        ErrorKind::WouldBlock,
        "must not connect to door before opening folder"
    );
    let msg = err.to_string();
    assert!(!msg.trim().is_empty(), "error gives a safe reason");
    for secret in forbidden {
        assert!(
            !msg.contains(secret),
            "error leaked forbidden data {secret:?}: {msg}"
        );
    }
    assert_eq!(
        snapshot_folder(folder),
        before,
        "folder must not be created, repaired or modified"
    );
}

#[test]
fn bad_folders_fail_before_rpc_without_repair_or_leak() {
    let dir = tempfile::tempdir().expect("tempdir");
    let probe = dir.path().join("probe.door");
    let listener = UnixListener::bind(&probe).expect("bind probe socket");
    listener.set_nonblocking(true).expect("nonblocking probe");
    let params = r#"{"verb":"people.read","args":null}"#;

    // 1. Missing folder.
    let missing = dir.path().join("missing-folder");
    assert_invalid_before_rpc(&probe, &listener, &missing, params, &[]);
    assert!(!missing.exists(), "missing folder must not be created");

    // 2. Empty existing folder.
    let empty = dir.path().join("empty-folder");
    fs::create_dir(&empty).expect("mkdir empty");
    assert_invalid_before_rpc(&probe, &listener, &empty, params, &[]);

    // 3. Broken key.public with JSON string sentinel (serde_json error would echo it if unguarded).
    let broken_json_str = dir.path().join("broken-json-str");
    OwnKey::make(&broken_json_str).expect("make folder");
    let secret_json = "SECRET-PUBLIC-JSON-LEAK-98765";
    fs::write(
        broken_json_str.join(OWN_KEY_FILE),
        format!("\"{secret_json}\"\n"),
    )
    .expect("corrupt key.public");
    assert_invalid_before_rpc(&probe, &listener, &broken_json_str, params, &[secret_json]);

    // 4. Broken key.public with non-JSON sentinel.
    let broken_text = dir.path().join("broken-text");
    OwnKey::make(&broken_text).expect("make folder");
    let secret_text = "NOT_JSON_SECRET_SENTINEL_4321";
    fs::write(broken_text.join(OWN_KEY_FILE), secret_text).expect("corrupt key.public");
    assert_invalid_before_rpc(&probe, &listener, &broken_text, params, &[secret_text]);

    // 5. Broken key.public with invalid UTF-8 bytes.
    let broken_utf8 = dir.path().join("broken-utf8");
    OwnKey::make(&broken_utf8).expect("make folder");
    fs::write(broken_utf8.join(OWN_KEY_FILE), b"\xff\xfeSECRET_BIN\x80").expect("write bytes");
    assert_invalid_before_rpc(&probe, &listener, &broken_utf8, params, &["SECRET_BIN"]);

    // 6. Public name from another folder (mismatched key.public).
    let folder_a = dir.path().join("folder-a");
    let folder_b = dir.path().join("folder-b");
    OwnKey::make(&folder_a).expect("make a");
    OwnKey::make(&folder_b).expect("make b");
    let other_public = fs::read_to_string(folder_b.join(OWN_KEY_FILE)).expect("read b public");
    let other_public_hex = other_public.trim().trim_matches('"').to_string();
    fs::write(folder_a.join(OWN_KEY_FILE), &other_public).expect("swap key.public");
    let a_machine_hex =
        core_base::hex::encode(&fs::read(folder_a.join("machine.key")).expect("read a key"));
    assert_invalid_before_rpc(
        &probe,
        &listener,
        &folder_a,
        params,
        &[&a_machine_hex, &other_public_hex],
    );

    // 7. Missing keystore.sealed and missing machine.key.
    let no_sealed = dir.path().join("no-sealed");
    OwnKey::make(&no_sealed).expect("make no-sealed");
    fs::remove_file(no_sealed.join("keystore.sealed")).expect("remove sealed");
    assert_invalid_before_rpc(&probe, &listener, &no_sealed, params, &[]);

    let no_machine = dir.path().join("no-machine");
    OwnKey::make(&no_machine).expect("make no-machine");
    fs::remove_file(no_machine.join("machine.key")).expect("remove machine.key");
    assert_invalid_before_rpc(&probe, &listener, &no_machine, params, &[]);

    // 8. Corrupt machine.key (wrong length and 32-byte wrong key) and corrupt keystore.sealed.
    let bad_machine_short = dir.path().join("bad-machine-short");
    OwnKey::make(&bad_machine_short).expect("make bad-machine-short");
    let secret_short = "SHORT_SECRET_KEY_2222";
    fs::write(bad_machine_short.join("machine.key"), secret_short).expect("write short key");
    assert_invalid_before_rpc(
        &probe,
        &listener,
        &bad_machine_short,
        params,
        &[secret_short],
    );

    let bad_machine_32 = dir.path().join("bad-machine-32");
    OwnKey::make(&bad_machine_32).expect("make bad-machine-32");
    let secret_32 = "SECRET_MACHINE_KEY_SENTINEL_1111";
    assert_eq!(secret_32.len(), 32);
    fs::write(bad_machine_32.join("machine.key"), secret_32).expect("write wrong 32B key");
    assert_invalid_before_rpc(&probe, &listener, &bad_machine_32, params, &[secret_32]);

    let bad_sealed = dir.path().join("bad-sealed");
    OwnKey::make(&bad_sealed).expect("make bad-sealed");
    let secret_sealed = "SECRET_SEALED_BLOB_SENTINEL_3333";
    fs::write(bad_sealed.join("keystore.sealed"), secret_sealed).expect("corrupt sealed");
    assert_invalid_before_rpc(&probe, &listener, &bad_sealed, params, &[secret_sealed]);

    // 9. Recovery kit file passed as folder: no kit fallback, no seed leak.
    let kit_file = dir.path().join("kit.txt");
    let kit_seed = fresh_name();
    fs::write(&kit_file, format!("{RECOVERY_KIT_HEAD}\n{kit_seed}\n")).expect("write kit");
    let kit_err = call_from_folder(&probe, &kit_file, params).expect_err("no kit fallback");
    assert_eq!(kit_err.kind(), ErrorKind::InvalidInput, "{kit_err}");
    assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    assert!(
        !kit_err.to_string().contains(&kit_seed),
        "must not leak kit seed: {kit_err}"
    );

    // 10. Unreadable key.public and unreadable machine.key (non-root unix permissions check).
    let unreadable_pub = dir.path().join("unreadable-pub");
    OwnKey::make(&unreadable_pub).expect("make unreadable-pub");
    let pub_path = unreadable_pub.join(OWN_KEY_FILE);
    fs::set_permissions(&pub_path, fs::Permissions::from_mode(0o000)).expect("chmod 000");
    if fs::read(&pub_path).is_err() {
        let err = call_from_folder(&probe, &unreadable_pub, params).expect_err("unreadable pub");
        assert_eq!(err.kind(), ErrorKind::InvalidInput, "{err}");
        assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    }
    fs::set_permissions(&pub_path, fs::Permissions::from_mode(0o600)).expect("restore pub mode");

    let unreadable_key = dir.path().join("unreadable-key");
    OwnKey::make(&unreadable_key).expect("make unreadable-key");
    let key_path = unreadable_key.join("machine.key");
    fs::set_permissions(&key_path, fs::Permissions::from_mode(0o000)).expect("chmod 000");
    if fs::read(&key_path).is_err() {
        let err = call_from_folder(&probe, &unreadable_key, params).expect_err("unreadable key");
        assert_eq!(err.kind(), ErrorKind::InvalidInput, "{err}");
        assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    }
    fs::set_permissions(&key_path, fs::Permissions::from_mode(0o600)).expect("restore key mode");

    let unreadable_sealed = dir.path().join("unreadable-sealed");
    OwnKey::make(&unreadable_sealed).expect("make unreadable-sealed");
    let sealed_path = unreadable_sealed.join("keystore.sealed");
    fs::set_permissions(&sealed_path, fs::Permissions::from_mode(0o000)).expect("chmod 000");
    if fs::read(&sealed_path).is_err() {
        let err =
            call_from_folder(&probe, &unreadable_sealed, params).expect_err("unreadable sealed");
        assert_eq!(err.kind(), ErrorKind::InvalidInput, "{err}");
        assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    }
    fs::set_permissions(&sealed_path, fs::Permissions::from_mode(0o600))
        .expect("restore sealed mode");
}
