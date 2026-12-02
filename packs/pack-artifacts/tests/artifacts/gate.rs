//! The sentences of the pack's gate, one test each, named as the sentence.

use super::sketches;
use super::*;
use core_pack_api::decls::setting::Value;
use pack_artifacts::{PACK, keys, kinds, words};
use std::collections::BTreeMap;

/// Sentence 1.
#[test]
fn an_upload_writes_one_file_and_version_1_a_second_upload_is_version_2_and_after_an_archive_of_2_a_third_gives_3_not_2_again() {
    let mut vault = vault();
    let (file, first) = uploaded(&mut vault, None, "one");
    assert_eq!((first.version, first.new_version), (1, true));
    let (_, second) = uploaded(&mut vault, Some(first.file), "two");
    assert_eq!((second.file, second.version), (first.file, 2));
    let archived: FileVersion = vault.owner(verbs::VERSION_ARCHIVE, &FileVersion { file: first.file, version: 2 }, home());
    assert_eq!(archived, FileVersion { file: first.file, version: 2 });
    let (_, third) = uploaded(&mut vault, Some(first.file), "three");
    assert_eq!(third.version, 3, "a number is never used twice");
    let versions: Vec<VersionSeen> = vault.owner(verbs::VERSIONS, &ArtifactAsked { artifact: file.clone() }, home());
    assert_eq!(versions.iter().map(|version| (version.number, version.archived, version.before)).collect::<Vec<_>>(), vec![(1, false, None), (2, true, Some(1)), (3, false, Some(1))]);
    assert_eq!(read_whole(&mut vault, &file, None).bytes, b"three", "the head is version 3");
    assert_eq!(word(vault.owner_answer(verbs::READ, &ReadAsked { artifact: file.clone(), version: Some(2), from: 0, len: None }, home())), words::NO_SUCH_VERSION, "an archived version is read by nobody");
    let rows = vault.stored_rows();
    assert_eq!(rows.iter().filter(|(_, row)| row.kind == kinds::FILE).count(), 1, "one file");
    assert_eq!(rows.iter().filter(|(_, row)| row.kind == kinds::VERSION).count(), 3, "three versions, the archived one kept");
}

/// Sentence 2.
#[test]
fn an_export_of_a_plain_file_and_of_a_test_kind_each_reach_their_own_filler_and_a_third_kind_answers_no_filler() {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(sketches::declaration(), sketches::body()));
    vault.install(&declaration());
    vault.install(&sketches::declaration());
    let fillers = Value::Map(BTreeMap::from([(kinds::FILE.as_str().to_owned(), Value::Name(PACK)), (sketches::SKETCH.as_str().to_owned(), Value::Name(sketches::PACK))]));
    proofs_host::done(vault.set(None, keys::KIND_FILLERS, fillers), &Name::new("setting.set"));
    let (file, _) = uploaded(&mut vault, None, "a plain file");
    let sketch = sketches::key_of(vault.owner(sketches::DRAW, &"a heron".to_string(), home()));
    let doodle = sketches::key_of(vault.owner(sketches::DOODLE_ONE, &"a scribble".to_string(), home()));

    let of_file: Uploaded = vault.owner(verbs::EXPORT, &VersionAsked { artifact: file.clone(), version: 1 }, home());
    let exported = read_whole(&mut vault, &file_key(of_file.file), None);
    assert_eq!((exported.bytes.as_slice(), exported.name.as_str()), (b"a plain file".as_slice(), "notes.txt"), "this pack's own entry made the file");

    let of_sketch: Uploaded = vault.owner(verbs::EXPORT, &VersionAsked { artifact: sketch.clone(), version: 1 }, home());
    let exported = read_whole(&mut vault, &file_key(of_sketch.file), None);
    assert_eq!((exported.bytes, exported.name.as_str()), (sketches::svg("a heron"), "sketch.svg"), "the sketches pack's entry made the file");
    let versions: Vec<VersionSeen> = vault.owner(verbs::VERSIONS, &ArtifactAsked { artifact: file_key(of_sketch.file) }, home());
    assert_eq!(versions[0].made_from, Some(VersionAsked { artifact: sketch, version: 1 }), "an export says what it was made from");

    assert_eq!(word(vault.owner_answer(verbs::EXPORT, &VersionAsked { artifact: doodle, version: 1 }, home())), words::NO_FILLER);
}
