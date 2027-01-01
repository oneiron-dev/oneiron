//! Standing Lean trees through the Gate, including what the cut upload still contains.

use crate::fixtures::{
    TEST, attach, document, documents_of, home, installed, read, run, upload, zip_of,
};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::RowKey;
use pack_source_import::forms::{
    Adapter, Attach, BatchNamed, Counts, Format, LeftOutWhy, Planned, Ran, Read, ReadAnswer, Run,
    SegmentSeen, SourceStated, Undone, UploadPut, Uploaded,
};
use pack_source_import::normalized::cut_lean_module;
use pack_source_import::{keys, kinds, verbs, words};
use proofs_host::{Vault, done, holds, refused};
use std::collections::BTreeMap;
use std::io::{Cursor, Read as _};

const LEAN: Adapter = Adapter::Shipped(Format::LeanCorpusArchive);
const BASIC: &str = "namespace Math\ndef one := 1\ntheorem unit : one = 1 := rfl\nend Math\n";
const EXTRA: &str = "namespace Extra\n/-- The answer. -/\ndef answer := 42\nend Extra\n";
const README: (&str, &[u8]) = ("README.md", b"A library of lemmas");

fn commit(digit: &str, files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new_append(Cursor::new(zip_of(files, &[]))).unwrap();
    writer.set_comment(digit.repeat(40));
    writer.finish().unwrap().into_inner()
}

fn request(source: Id, upload: Id) -> Run {
    Run {
        source,
        upload: Some(upload),
        file_stem: None,
        lose_unlanded: false,
    }
}

fn only_readme_kept(vault: &mut Vault, upload: Id, absent: &[&str]) {
    let snapshot = vault.host().gate().store_snapshot();
    let blobs = snapshot.blobs_of_row(&RowKey::by_id(kinds::UPLOAD, upload));
    assert_eq!(blobs.len(), 1);
    let bytes = vault.file_bytes(&blobs[0]).unwrap();
    for module in absent {
        assert!(!holds(&bytes, module.as_bytes()));
    }
    let mut kept = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    assert_eq!(kept.len(), 1);
    let mut readme = Vec::new();
    kept.by_name(README.0)
        .unwrap()
        .read_to_end(&mut readme)
        .unwrap();
    assert_eq!(readme, README.1);
}

#[test]
fn lean_corpus_plan_publishes_exact_declarations_and_keeps_only_the_readme() {
    let mut vault = installed();
    let source = attach(&mut vault, LEAN, true);
    let files = [("Math/Basic.lean", BASIC), ("More/Extra.lean", EXTRA)];
    let archive = commit(
        "a",
        &[
            README,
            (files[1].0, EXTRA.as_bytes()),
            (files[0].0, BASIC.as_bytes()),
        ],
    );
    let handed = upload(&mut vault, &archive);
    let args = request(source, handed);
    let plan: Planned = vault.owner(verbs::PLAN, &args, home());
    let ran: Ran = vault.owner(verbs::RUN, &args, home());
    assert!(plan.complete && ran.complete);
    assert_eq!(plan.counts, ran.counts);
    assert_eq!(plan.left_out, ran.left_out);
    assert_eq!(
        ran.counts,
        Counts {
            seen: 3,
            landed: 2,
            left_out: 1,
            ..Counts::default()
        }
    );
    assert_eq!(ran.left_out[0].why, LeftOutWhy::NotRead);
    let ReadAnswer::Items(items) = read(&mut vault, Read::Items { batch: ran.batch }) else {
        panic!("expected the two modules")
    };
    let mut expected = BTreeMap::from(files);
    for item in items {
        let doc = document(&mut vault, item.document.unwrap());
        assert_eq!(doc.text, expected.remove(doc.title.as_str()).unwrap());
        let page = proofs_host::kit::hex(&item.item.to_stored());
        let parts = cut_lean_module("import", &page, &doc.text).unwrap();
        let segments: Vec<_> = parts
            .into_iter()
            .map(|p| SegmentSeen {
                id: p.decl_id,
                heading: format!("{} {}", p.kind, p.qualified_name),
                text: p.source_slice,
            })
            .collect();
        assert!(!doc.of_turns);
        assert_eq!(doc.segments, segments);
    }
    assert!(expected.is_empty());
    assert!(ran.upload_kept && ran.upload_erased_with == 0);
    only_readme_kept(&mut vault, handed, &[BASIC, EXTRA]);
}

fn modules(vault: &mut Vault, batch: Id) -> BTreeMap<String, (Id, String)> {
    documents_of(vault, batch)
        .into_iter()
        .map(|id| {
            let doc = document(vault, id);
            (doc.title, (id, doc.text))
        })
        .collect()
}

#[test]
fn lean_corpus_commit_preserves_unchanged_declaration_ids_and_undo_restores_the_tree() {
    let mut vault = installed();
    let source = attach(&mut vault, LEAN, true);
    let barrel = ("Math.lean", b"import Math.Basic\n".as_slice());
    let path = "Math/Basic.lean";
    let first = commit(
        "a",
        &[
            (path, BASIC.as_bytes()),
            barrel,
            ("Old.lean", EXTRA.as_bytes()),
        ],
    );
    let one = run(&mut vault, source, &first, None);
    let original = modules(&mut vault, one.batch);
    assert_eq!(original.len(), 3);
    let before = document(&mut vault, original[path].0).segments;
    assert_eq!(before.len(), 2);
    let edited = format!("theorem first : True := True.intro\n{BASIC}");
    let second = commit(
        "b",
        &[
            barrel,
            ("New.lean", b"def newValue := 0"),
            (path, edited.as_bytes()),
        ],
    );
    let two = run(&mut vault, source, &second, None);
    assert_eq!(
        two.counts,
        Counts {
            seen: 3,
            landed: 1,
            known: 1,
            superseded: 1,
            retracted: 1,
            left_out: 0,
        }
    );
    assert_eq!(documents_of(&mut vault, one.batch), [original[barrel.0].0]);
    let changed = modules(&mut vault, two.batch);
    assert_eq!(changed["New.lean"].1, "def newValue := 0");
    assert_eq!(changed[path].1, edited);
    let after = document(&mut vault, changed[path].0).segments;
    assert_eq!(after[0].heading, "theorem first");
    assert_eq!(after[1..], before);

    let undone: Undone = vault.owner(verbs::BATCH_UNDO, &BatchNamed { batch: two.batch }, home());
    assert_eq!(undone.archived, 2);
    assert!(documents_of(&mut vault, two.batch).is_empty());
    assert_eq!(modules(&mut vault, one.batch), original);
}

#[test]
fn lean_corpus_refusal_leaves_the_whole_standing_snapshot_untouched() {
    let mut vault = installed();
    let source = attach(&mut vault, LEAN, true);
    let first = commit(
        "a",
        &[("A.lean", BASIC.as_bytes()), ("B.lean", EXTRA.as_bytes())],
    );
    let one = run(&mut vault, source, &first, None);
    let original = modules(&mut vault, one.batch);
    let batches = Read::Batches {
        source: Some(source),
    };
    let before = read(&mut vault, batches.clone());
    let bounds = Value::Map([("note_bytes".into(), Value::Int(128))].into());
    done(
        vault.set(None, keys::PARSE_BOUNDS, bounds),
        &keys::PARSE_BOUNDS,
    );
    let changed = ("A.lean", b"def changed := 2".as_slice());
    let new = ("C.lean", b"def added := 3".as_slice());
    for (archive, word) in [
        (
            commit("b", &[changed, new, ("Z.lean", &[0xff])]),
            words::EXPORT_UNREADABLE,
        ),
        (
            commit("b", &[changed, new, ("Z.lean", &[b'x'; 129])]),
            words::OVER_CEILING,
        ),
        (
            commit("b", &[changed, new, ("../evil.lean", b"bad")]),
            words::UNSAFE_ARCHIVE,
        ),
        (commit("b", &[README]), words::EXPORT_UNREADABLE),
    ] {
        let args = request(source, upload(&mut vault, &archive));
        let result = vault.owner_answer(verbs::RUN, &args, home());
        assert_eq!(refused(result).word, word);
        assert_eq!(read(&mut vault, batches.clone()), before);
        assert_eq!(modules(&mut vault, one.batch), original);
    }
}

#[test]
fn lean_corpus_erase_fences_the_normalized_path_and_the_kept_upload() {
    let mut vault = installed();
    let source = attach(&mut vault, LEAN, true);
    let first = commit("a", &[("Math/Basic.lean", BASIC.as_bytes())]);
    let one = run(&mut vault, source, &first, None);
    let erased = documents_of(&mut vault, one.batch)[0];
    vault.erase(&RowKey::by_id(TABLE_ENTITY, erased), home());
    let again = commit("b", &[(r"Math\Basic.lean", BASIC.as_bytes()), README]);
    let handed = upload(&mut vault, &again);
    let ran: Ran = vault.owner(verbs::RUN, &request(source, handed), home());
    assert_eq!(
        ran.counts,
        Counts {
            seen: 2,
            known: 1,
            left_out: 1,
            ..Counts::default()
        }
    );
    assert!(documents_of(&mut vault, ran.batch).is_empty());
    assert!(ran.upload_kept && ran.upload_erased_with == 0);
    only_readme_kept(&mut vault, handed, &[BASIC]);
    assert!(vault.large_bytes_holding(BASIC.as_bytes()).is_empty());
}

#[test]
fn lean_corpus_documents_stay_inside_the_sources_sub_place() {
    let mut vault = installed();
    let desk = |name: &[u8]| Place {
        facet: Axis::One(Id::of(TEST, &[name])),
        ..home()
    };
    let (here, sibling) = (desk(b"algebra"), desk(b"geometry"));
    let source: SourceStated = vault.owner(
        verbs::SOURCE_ATTACH,
        &Attach {
            adapter: LEAN,
            standing: true,
        },
        here,
    );
    let bytes = commit("a", &[("Math/Basic.lean", BASIC.as_bytes())]);
    let handed: Uploaded = vault.owner(verbs::UPLOAD_PUT, &UploadPut { bytes }, here);
    let args = request(source.source, handed.upload);
    let ran: Ran = vault.owner(verbs::RUN, &args, home());
    let ReadAnswer::Items(items) =
        vault.owner(verbs::READ, &Read::Items { batch: ran.batch }, here)
    else {
        panic!("expected a module")
    };
    let id = items[0].document.unwrap();
    let ask = Read::Document { document: id };
    let ReadAnswer::Document(doc) = vault.owner(verbs::READ, &ask, here) else {
        panic!("the document should be visible here")
    };
    assert_eq!(doc.text, BASIC);
    assert_eq!(
        refused(vault.owner_answer(verbs::READ, &ask, sibling)).word,
        words::NO_SUCH_DOCUMENT
    );
    let key = RowKey::by_id(TABLE_ENTITY, id);
    let rows = vault.stored_rows();
    let (_, row) = rows.iter().find(|(k, _)| k == &key).unwrap();
    assert_eq!(row.place, here);
}
