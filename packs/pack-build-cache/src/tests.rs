//! The pure parts: the declaration, and the rules ported from the old `build_cache.rs` and `build_cache/reapi.rs`,
//! as properties.

use crate::body::{ResultRow, admitted, fields_of, key_text};
use crate::forms::{Fence, InputValue, NamedInput, ReapiDigest, Step, StoredOutput};
use crate::reapi::{StepFault, command_bytes, declared_outputs, key_of, output_path_valid};
use crate::{declaration, keys, kinds, verbs};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::memory::{RecordBody, Source, TABLE_RECORD, Writer, WriterClass};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{BlobHash, Row, RowKey, Stamp};
use std::collections::BTreeMap;
use proptest::prelude::*;

fn step(inputs: Vec<NamedInput>, outputs: Vec<String>) -> Step {
    Step { argv: vec!["cc".into()], env: Default::default(), platform: Default::default(), declared_outputs: outputs, inputs }
}

fn digest_input(name: &str, bytes: &[u8]) -> NamedInput {
    NamedInput { name: name.into(), value: InputValue::Digest(ReapiDigest::of(bytes)) }
}

/// Sentence 6, first half, is NOT PASSED (sharing wider than one vault comes with the pack `vault-federation`): what
/// holds today is that no key promises it. The one key declared is the one the body reads, and none is risky.
#[test]
fn the_declaration_is_stable_and_declares_no_key_that_no_code_reads() {
    assert_eq!(declaration().pin(), declaration().pin());
    let d = declaration();
    assert_eq!(d.keys.iter().map(|k| k.name.clone()).collect::<Vec<_>>(), vec![keys::REUSE]);
    assert!(d.keys.iter().all(|k| k.set_by != core_pack_api::decls::setting::SetBy::Risky));
    assert_eq!(d.words.receipt_words, crate::words::RECEIPTS.to_vec());
    assert_eq!(d.kinds.iter().map(|k| k.name.clone()).collect::<Vec<_>>(), vec![kinds::RESULT, kinds::RESULT_IDS]);
    assert_eq!(d.verbs.len(), 4);
    assert!(d.verbs.iter().any(|v| v.name == verbs::KEY));
}

/// What the declaration says of `buildcache.remove` is what the core's delete of a record makes it (the guide's
/// mistake 7): the class of a delete, one-way, and a store is undone by it as the core's put of a record is undone
/// by `memory.delete_own`. The pack asks for itself that power alone: no wide delete of Memory's.
#[test]
fn remove_is_declared_as_the_cores_delete_makes_it_and_the_pack_asks_only_the_delete_of_ones_own() {
    use core_pack_api::{Access, Undo};
    use core_pack_api::decls::checkin::classes::{DELETE_ITEMS, REVERSIBLE_WORK};
    use core_pack_api::decls::grant::powers::DELETE_OWN;
    let d = declaration();
    let access = |name| d.verbs.iter().find(|v| v.name == name).expect("declared").access.clone();
    assert_eq!(access(verbs::REMOVE), Access::Write { class: DELETE_ITEMS, undo: Undo::OneWay });
    assert_eq!(access(verbs::STORE), Access::Write { class: REVERSIBLE_WORK, undo: Undo::ByVerb { verb: verbs::REMOVE } });
    assert_eq!(d.grant_asked.powers.iter().collect::<Vec<_>>(), vec![&DELETE_OWN]);
    // The remove declares no loss of its own; the road it rides on, the core's `memory.delete_own`, declares
    // `Loss::DataWithNoCopy`. What that delete takes here is made again by the step: sentence 8's door test proves it.
    assert!(d.verbs.iter().find(|v| v.name == verbs::REMOVE).expect("declared").losses.is_empty());
    // A record's row of ids goes with the record's delete and erase.
    assert!(d.kinds.iter().find(|k| k.name == kinds::RESULT).expect("declared").erased_with.contains(&kinds::RESULT_IDS));
}

/// The REAPI Command of one plain step, spelt byte by byte: argv (field 1), env pairs (field 2), the platform
/// (field 5, properties as field 1 pairs), outputs sorted (field 7).
#[test]
fn the_command_is_the_reapi_protobuf_spelt_by_hand() {
    let s = Step {
        argv: vec!["cc".into()],
        env: vec![("A".to_string(), "b".to_string())],
        platform: vec![("os".to_string(), "x".to_string())],
        declared_outputs: vec!["z".into(), "y".into()],
        inputs: Vec::new(),
    };
    let expected = [
        &[0x0a, 2, b'c', b'c'][..],
        &[0x12, 6, 0x0a, 1, b'A', 0x12, 1, b'b'],
        &[0x2a, 9, 0x0a, 7, 0x0a, 2, b'o', b's', 0x12, 1, b'x'],
        &[0x3a, 1, b'y', 0x3a, 1, b'z'],
    ]
    .concat();
    assert_eq!(command_bytes(&s).unwrap(), expected);
}

#[test]
fn a_digest_encodes_its_hash_as_lower_hex_and_leaves_a_zero_size_out() {
    let empty = ReapiDigest::of(b"");
    assert_eq!(empty.to_hex(), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    assert_eq!(empty.size_bytes, 0);
}

#[test]
fn a_step_with_no_command_a_repeated_input_or_a_repeated_output_cannot_be_keyed() {
    let mut empty = step(vec![], vec![]);
    empty.argv.clear();
    assert_eq!(key_of(&empty), Err(StepFault::EmptyArgv));
    assert_eq!(key_of(&step(vec![digest_input("a", b"1"), digest_input("a", b"2")], vec![])), Err(StepFault::InputNameRepeated("a".into())));
    assert_eq!(key_of(&step(vec![digest_input("", b"1")], vec![])), Err(StepFault::InputNameEmpty));
    assert_eq!(key_of(&step(vec![], vec!["o".into(), "o".into()])), Err(StepFault::OutputRepeated("o".into())));
}

/// Old `canonical_map`: an environment variable or a platform property named twice is refused, and the wire form of
/// the two lists is the wire form of the map they were (a caller that encodes a map is read unchanged).
#[test]
fn a_repeated_env_or_platform_name_is_refused_and_a_list_of_pairs_is_a_map_on_the_wire() {
    let twice = vec![("A".to_string(), "1".to_string()), ("A".to_string(), "2".to_string())];
    let mut env = step(vec![], vec![]);
    env.env = twice.clone();
    assert_eq!(key_of(&env), Err(StepFault::EnvNameRepeated("A".into())));
    let mut platform = step(vec![], vec![]);
    platform.platform = twice;
    assert_eq!(key_of(&platform), Err(StepFault::PlatformNameRepeated("A".into())));
    let pairs = vec![("A".to_string(), "1".to_string()), ("B".to_string(), "2".to_string())];
    let map: std::collections::BTreeMap<String, String> = pairs.iter().cloned().collect();
    assert_eq!(postcard::to_allocvec(&pairs).unwrap(), postcard::to_allocvec(&map).unwrap());
    let mut turned = step(vec![], vec![]);
    turned.env = pairs.iter().rev().cloned().collect();
    let mut sorted = step(vec![], vec![]);
    sorted.env = pairs;
    assert_eq!(key_of(&turned), key_of(&sorted));
}

/// Old `with_reapi_input_root`: a real REAPI Directory's digest IS the Action's input root, so the key is the
/// Action digest spelt by hand from the Command's digest and that root; beside another input it is refused.
#[test]
fn a_real_directory_is_the_actions_input_root_and_stands_alone() {
    let root = ReapiDigest::of(b"a real REAPI Directory");
    let rooted = step(vec![NamedInput { name: "root".into(), value: InputValue::Root(root) }], vec![]);
    let digest = |d: &ReapiDigest| [&[0x0a, 64][..], d.to_hex().as_bytes(), &[0x10, d.size_bytes as u8]].concat();
    let command = ReapiDigest::of(&command_bytes(&rooted).unwrap());
    let action = [&[0x0a, 68][..], &digest(&command), &[0x12, 68], &digest(&root)].concat();
    assert_eq!(key_of(&rooted), Ok(ReapiDigest::of(&action)));
    let mut beside = rooted.clone();
    beside.inputs.push(digest_input("more", b"1"));
    assert_eq!(key_of(&beside), Err(StepFault::RootNotAlone));
}

/// Old `BuildCache::get` ("only an absent row is a miss") and `verify_action_key`: a record that does not read, that
/// names no key, whose result does not read or is of another key than its field says, or whose outputs are out of
/// order is answered as corrupt, never as a miss. Only a record listed under the key asked is checked at all (the
/// old get read the one row under its key): one that names another key than the one it is listed under is corrupt.
#[test]
fn a_record_that_does_not_read_or_is_of_another_key_or_holds_outputs_out_of_order_is_corrupt_not_a_miss() {
    let place = Place::whole_world(Id::of(Purpose::new("buildcache.unit_test"), &[b"a place"]));
    let who = Id::of(Purpose::new("buildcache.unit_test"), &[b"a writer"]);
    let stamp = Stamp { who, when: Moment(1), basis: who, machine: who };
    let at = RowKey::by_id(TABLE_RECORD, who);
    let key = ReapiDigest::of(b"a step");
    let output = |path: &str| StoredOutput { path: path.into(), sha256: [0; 32], size_bytes: 0, blob: BlobHash([0; 32]) };
    let result = |key: ReapiDigest, outputs: Vec<StoredOutput>| ResultRow { key, outputs, exit_code: 0, log: None, run: who, run_tree: who, fence: Fence { name: "f".into(), proved: false } };
    let record = |fields: BTreeMap<String, String>| {
        let body = RecordBody { text: String::new(), fields, writer: Writer { id: who, class: WriterClass::Outside }, source: Source::ToolOutput, level: 1 };
        Row::new(kinds::RESULT, place, stamp, postcard::to_allocvec(&body).unwrap())
    };
    let good = result(key, vec![output("a"), output("b")]);
    assert_eq!(admitted(&key, &at, &record(fields_of(&good).unwrap())), Ok(good.clone()));
    let mut of_another_key = fields_of(&result(ReapiDigest::of(b"another step"), vec![output("a")])).unwrap();
    of_another_key.insert("key".into(), key_text(&key));
    let mut unreadable_result = fields_of(&good).unwrap();
    unreadable_result.insert("result".into(), "00".into());
    let corrupt = [
        Row::new(kinds::RESULT, place, stamp, b"not a record".to_vec()),
        record(BTreeMap::new()),
        record(unreadable_result),
        record(of_another_key),
        record(fields_of(&result(ReapiDigest::of(b"another step"), vec![output("a")])).unwrap()),
        record(fields_of(&result(key, vec![output("b"), output("a")])).unwrap()),
    ];
    for row in corrupt {
        let refusal = admitted(&key, &at, &row).expect_err("a corrupt record is answered");
        assert_eq!(refusal.word, crate::words::RESULT_CORRUPT);
    }
}

fn segment() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,8}"
}

proptest! {
    /// Old `DeclaredOutputPath::parse`: plain `/`-separated segments pass.
    #[test]
    fn a_path_of_plain_segments_is_a_valid_output(segments in prop::collection::vec(segment(), 1..5)) {
        prop_assert!(output_path_valid(&segments.join("/")));
    }

    /// Old `DeclaredOutputPath::parse`: an empty, `.` or `..` segment (an absolute path, a trailing `/`), a NUL, a
    /// backslash or a `:` in the first segment is refused, wherever it stands.
    #[test]
    fn a_path_with_a_bad_segment_or_character_is_refused(segments in prop::collection::vec(segment(), 1..5), at in 0usize..5, bad in prop::sample::select(vec!["", ".", "..", "a\0b", "a\\b"])) {
        let mut segments = segments;
        let at = at.min(segments.len());
        segments.insert(at, bad.to_string());
        prop_assert!(!output_path_valid(&segments.join("/")));
        let first = format!("c:{}", segments.join("/"));
        prop_assert!(!output_path_valid(&first));
    }

    /// The key does not depend on the order the inputs or the outputs are handed in (sorted, as the old code did).
    #[test]
    fn the_key_does_not_depend_on_the_order_of_inputs_or_outputs(names in prop::collection::btree_set(segment(), 1..6), seed in any::<u64>()) {
        let inputs: Vec<_> = names.iter().map(|n| digest_input(n, n.as_bytes())).collect();
        let outputs: Vec<String> = names.iter().map(|n| format!("out/{n}")).collect();
        let mut shuffled_inputs = inputs.clone();
        let mut shuffled_outputs = outputs.clone();
        let len = shuffled_inputs.len();
        shuffled_inputs.rotate_left((seed as usize) % len);
        shuffled_outputs.reverse();
        prop_assert_eq!(key_of(&step(inputs, outputs)), key_of(&step(shuffled_inputs, shuffled_outputs)));
        prop_assert!(declared_outputs(&step(vec![], vec!["b".into(), "a".into()])).unwrap() == vec!["a", "b"]);
    }

    /// One input changed, one input more, or one platform property changed: another key (BCACHE-I1).
    #[test]
    fn any_change_of_an_input_or_the_platform_gives_another_key(names in prop::collection::btree_set(segment(), 1..6), which in any::<prop::sample::Index>()) {
        let inputs: Vec<_> = names.iter().map(|n| digest_input(n, n.as_bytes())).collect();
        let base = key_of(&step(inputs.clone(), vec![])).unwrap();
        let mut changed = inputs.clone();
        let i = which.index(changed.len());
        changed[i] = digest_input(&changed[i].name.clone(), b"changed bytes");
        prop_assert_ne!(base, key_of(&step(changed, vec![])).unwrap());
        let mut more = inputs.clone();
        more.push(digest_input("~another", b"x"));
        prop_assert_ne!(base, key_of(&step(more, vec![])).unwrap());
        let mut platform = step(inputs, vec![]);
        platform.platform.push(("device_class".into(), "gpu".into()));
        prop_assert_ne!(base, key_of(&platform).unwrap());
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.0 f1b2eaed11d1690a93b3d21d7716f2e1e3040cb14eccad417024d836602dd0fd");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
