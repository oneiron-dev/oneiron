//! What every test starts from: two places, an installed vault, an archive made here, and the calls by name.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::{ActInput, base::register::Name};
use pack_source_import::forms::{
    Adapter, Attach, DocumentSeen, Format, Ran, Read, ReadAnswer, Run, SourceStated, TurnsSeen,
    UploadPut, Uploaded,
};
use pack_source_import::{body, declaration, verbs};
use proofs_host::{Build, KeyHandle, Vault, calling_pack, decode, done, openings::plain};
use std::io::{Cursor, Write};

pub const TEST: Purpose = Purpose::new("pack_source_import.tests");

pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"a study"]))
}

pub fn desk(name: &[u8]) -> Place {
    Place {
        facet: Axis::One(Id::of(TEST, &[name])),
        ..home()
    }
}

pub const MARCH: &[u8] = b"---\ntitle: Godwit ledger\n---\nThe sandpiper count was forty.\n";

pub fn ledger(words: &[u8]) -> Vec<u8> {
    zip_of(&[("ledgers/curlew.md", words)], &[])
}

pub fn mail_log() -> String {
    [
        r#"{"type":"user","uuid":"u-1","sessionId":"s-1","timestamp":"2026-09-20T10:00:00Z","message":{"role":"user","content":"Task for Friday: pay the plumber 500 and send him the receipt."}}"#,
        r#"{"type":"assistant","uuid":"a-1","parentUuid":"u-1","sessionId":"s-1","timestamp":"2026-09-20T10:00:02Z","message":{"role":"assistant","content":[{"type":"text","text":"I am sending the mail now."},{"type":"tool_use","id":"t-1","name":"mail.message.send","input":{"to":"plumber@example.com","body":"The money is on its way"}}]}}"#,
    ]
    .join("\n")
}

pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another study"]))
}

fn open(build: Build, extras: &[core_pack_api::Declaration]) -> Vault {
    let build = build.with_pack(declaration(), body());
    let mut v = Vault::open(build);
    v.install(&declaration());
    for d in extras {
        v.install(d);
    }
    v
}

pub fn installed() -> Vault {
    open(Build::default(), &[])
}

pub fn installed_with(
    other: core_pack_api::Declaration,
    its_body: impl core_pack_api::CompiledBody + Send + Sync + 'static,
) -> Vault {
    open(
        Build::default().with_pack(other.clone(), its_body),
        &[other],
    )
}

pub fn with_relay() -> Vault {
    let talk = pack_talk::declaration();
    let (relay, caller) = calling_pack::calling_any([
        verbs::RUN,
        pack_talk::powers::READ,
        core_pack_api::decls::grant::powers::READ,
    ]);
    let build = Build::default()
        .with_pack(talk.clone(), pack_talk::body())
        .with_pack(relay.clone(), caller);
    open(build, &[talk, relay])
}

pub fn nested_call(
    v: &mut Vault,
    verb: Name,
    args: &impl serde::Serialize,
) -> calling_pack::Called {
    let frame = ActInput {
        args: calling_pack::args_for(&verb, &plain(args)),
        ..ActInput::default()
    };
    let called = v.owner_frame(calling_pack::CALL, frame, home());
    decode(&done(called, &calling_pack::CALL).0)
}

pub fn signed<T: serde::de::DeserializeOwned>(
    v: &mut Vault,
    who: Option<KeyHandle>,
    verb: Name,
    args: &impl serde::Serialize,
) -> T {
    let result = v.call_frame_signed(who, verb.clone(), plain(args), home());
    decode(&done(result, &verb).0)
}

/// A zip of `(name, bytes)` files, stored, and then the symbolic links `(name, target)`.
pub fn zip_of(files: &[(&str, &[u8])], links: &[(&str, &str)]) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let stored =
        zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, bytes) in files {
        writer.start_file(*name, stored).expect("start");
        writer.write_all(bytes).expect("write");
    }
    for (name, target) in links {
        writer.add_symlink(*name, *target, stored).expect("link");
    }
    writer.finish().expect("finish").into_inner()
}

pub fn attach(vault: &mut Vault, adapter: Adapter, standing: bool) -> Id {
    let source: SourceStated =
        vault.owner(verbs::SOURCE_ATTACH, &Attach { adapter, standing }, home());
    assert_eq!(
        source.state,
        pack_source_import::forms::SourceState::Attached
    );
    source.source
}

pub fn folder(vault: &mut Vault, standing: bool) -> Id {
    attach(vault, Adapter::Shipped(Format::TextFolder), standing)
}

pub fn upload(vault: &mut Vault, bytes: &[u8]) -> Id {
    vault
        .owner::<_, Uploaded>(
            verbs::UPLOAD_PUT,
            &UploadPut {
                bytes: bytes.to_vec(),
            },
            home(),
        )
        .upload
}

pub fn request(source: Id, upload: Option<Id>, file_stem: Option<&str>) -> Run {
    Run {
        source,
        upload,
        file_stem: file_stem.map(str::to_owned),
        lose_unlanded: false,
    }
}

pub fn run(vault: &mut Vault, source: Id, bytes: &[u8], file_stem: Option<&str>) -> Ran {
    let args = request(source, Some(upload(vault, bytes)), file_stem);
    vault.owner(verbs::RUN, &args, home())
}

/// All these calls must expose their own opening immediately, before any clock advance.
pub fn deny_now(v: &mut Vault, answer: core_gate::CallAnswer, verb: Name) {
    let core_gate::CallAnswer::Held { held, .. } = &answer else {
        panic!("{verb} should hold for power, got {answer:?}");
    };
    let snapshot = v.host().gate().store.snapshot();
    let (row, _) = core_gate::call::read_held(&snapshot, held).unwrap();
    assert!(v.open_asks().iter().any(|ask| ask.ask == row.ask));
    v.deny_held_power(answer, &verb);
}

pub fn batches(v: &mut Vault, source: Option<Id>) -> Vec<pack_source_import::forms::BatchSeen> {
    match read(v, Read::Batches { source }) {
        ReadAnswer::Batches(kept) => kept,
        other => panic!("expected batches, got {other:?}"),
    }
}

pub fn read(vault: &mut Vault, what: Read) -> ReadAnswer {
    vault.owner(verbs::READ, &what, home())
}

pub fn document(vault: &mut Vault, document: Id) -> DocumentSeen {
    match read(vault, Read::Document { document }) {
        ReadAnswer::Document(seen) => seen,
        other => panic!("a document was asked for: {other:?}"),
    }
}

pub fn turns(vault: &mut Vault, document: Id) -> TurnsSeen {
    match read(vault, Read::Turns { document }) {
        ReadAnswer::Turns(seen) => seen,
        other => panic!("turns were asked for: {other:?}"),
    }
}

/// The documents a batch's items name, in item order.
pub fn documents_of(vault: &mut Vault, batch: Id) -> Vec<Id> {
    match read(vault, Read::Items { batch }) {
        ReadAnswer::Items(items) => items.into_iter().filter_map(|item| item.document).collect(),
        other => panic!("items were asked for: {other:?}"),
    }
}

pub fn only_document(vault: &mut Vault, batch: Id) -> Id {
    let [doc]: [_; 1] = documents_of(vault, batch)
        .try_into()
        .expect("one document in batch");
    doc
}

/// Every `import.document` the store holds, by its label, after a close and a reopen.
pub fn stored_documents(vault: &mut Vault) -> Vec<String> {
    use core_pack_api::rows::memory::EntityBody;
    let mut labels: Vec<String> = vault
        .rows_and_reopen()
        .into_iter()
        .filter(|(_, row)| row.kind == pack_source_import::kinds::DOCUMENT)
        .map(|(_, row)| row.read::<EntityBody>().unwrap().label)
        .collect();
    labels.sort();
    labels
}
