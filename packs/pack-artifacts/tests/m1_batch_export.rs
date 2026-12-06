//! Whole-vault export must include the bytes of an uploaded file, not just the version row.
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Place;
use pack_artifacts::{body, declaration, file_key, forms::*, verbs};
use proofs_host::{Build, Vault};

#[test]
fn full_export_keeps_an_uploaded_attachment() {
    let mut v = Vault::open(Build::default().with_pack(declaration(), body()));
    v.install(&declaration());
    let place = Place::whole_world(Id::of(Purpose::new("test.export"), &[b"world"]));
    let payload = b"first OCR batch: specimen attachment";
    let up: Uploaded = v.owner(verbs::UPLOAD, &Upload { file: None, name:"page.txt".into(), media_type:"text/plain".into(),
        bytes:payload.to_vec(), fork_from:None, made_from:None }, place);
    let read: BytesRead = v.owner(verbs::READ, &ReadAsked {artifact:file_key(up.file), version:Some(up.version), from:0, len:None}, place);
    assert_eq!(read.bytes, payload);
    let archive = v.archive();
    assert!(archive.iter().any(|(name, data)| name.starts_with("files/") && data == payload),
        "source file reads correctly; archive has {} attachment members", archive.keys().filter(|p| p.starts_with("files/")).count());
}
