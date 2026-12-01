//! The pure parts: the declaration, and the rules ported from the old `build_cache.rs` and `build_cache/reapi.rs`,
//! as properties.

use crate::forms::{InputValue, NamedInput, ReapiDigest, Step};
use crate::reapi::{StepFault, command_bytes, declared_outputs, key_of, output_path_valid};
use crate::{declaration, keys, kinds, verbs};
use proptest::prelude::*;

fn step(inputs: Vec<NamedInput>, outputs: Vec<String>) -> Step {
    Step { argv: vec!["cc".into()], env: Default::default(), platform: Default::default(), declared_outputs: outputs, inputs }
}

fn digest_input(name: &str, bytes: &[u8]) -> NamedInput {
    NamedInput { name: name.into(), value: InputValue::Digest(ReapiDigest::of(bytes)) }
}

#[test]
fn the_declaration_is_stable_and_marks_only_share_risky() {
    assert_eq!(declaration().pin(), declaration().pin());
    let d = declaration();
    let risky: Vec<_> = d.keys.iter().filter(|k| k.set_by == core_pack_api::decls::setting::SetBy::Risky).map(|k| k.name.clone()).collect();
    assert_eq!(risky, vec![keys::SHARE]);
    assert_eq!(d.kinds.iter().map(|k| k.name.clone()).collect::<Vec<_>>(), vec![kinds::RESULT]);
    assert_eq!(d.verbs.len(), 4);
    assert!(d.verbs.iter().any(|v| v.name == verbs::KEY));
}

/// The REAPI Command of one plain step, spelt byte by byte: argv (field 1), env pairs (field 2), the platform
/// (field 5, properties as field 1 pairs), outputs sorted (field 7).
#[test]
fn the_command_is_the_reapi_protobuf_spelt_by_hand() {
    let s = Step {
        argv: vec!["cc".into()],
        env: [("A".to_string(), "b".to_string())].into_iter().collect(),
        platform: [("os".to_string(), "x".to_string())].into_iter().collect(),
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
        platform.platform.insert("device_class".into(), "gpu".into());
        prop_assert_ne!(base, key_of(&platform).unwrap());
    }
}
