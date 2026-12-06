//! What every test starts from: two places, an installed vault, an archive made here, and the calls by name.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Place;
use pack_source_import::forms::{Adapter, Attach, DocumentSeen, Format, Ran, Read, ReadAnswer, Run, SourceStated, TurnsSeen, UploadPut, Uploaded};
use pack_source_import::{body, declaration, verbs};
use proofs_host::{Build, Vault};
use std::io::{Cursor, Write};

pub const TEST: Purpose = Purpose::new("pack_source_import.tests");

pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"a study"]))
}

pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another study"]))
}

pub fn installed() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

/// The vault with one more pack beside the import, both installed.
pub fn installed_with(other: core_pack_api::Declaration, its_body: impl core_pack_api::CompiledBody + Send + Sync + 'static) -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(other.clone(), its_body));
    vault.install(&declaration());
    vault.install(&other);
    vault
}

/// A zip of `(name, bytes)` files, stored, and then the symbolic links `(name, target)`.
pub fn zip_of(files: &[(&str, &[u8])], links: &[(&str, &str)]) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let stored = zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Stored);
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
    vault.owner::<_, SourceStated>(verbs::SOURCE_ATTACH, &Attach { adapter, standing }, home()).source
}

pub fn folder(vault: &mut Vault, standing: bool) -> Id {
    attach(vault, Adapter::Shipped(Format::TextFolder), standing)
}

pub fn upload(vault: &mut Vault, bytes: &[u8]) -> Id {
    vault.owner::<_, Uploaded>(verbs::UPLOAD_PUT, &UploadPut { bytes: bytes.to_vec() }, home()).upload
}

/// One run of `source` over `bytes`, handed in first.
pub fn run(vault: &mut Vault, source: Id, bytes: &[u8], file_stem: Option<&str>) -> Ran {
    let upload = upload(vault, bytes);
    vault.owner(verbs::RUN, &Run { source, upload: Some(upload), file_stem: file_stem.map(str::to_owned), lose_unlanded: false }, home())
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

/// Every `import.document` the store holds, by its label, after a close and a reopen.
pub fn stored_documents(vault: &mut Vault) -> Vec<String> {
    use core_pack_api::rows::memory::EntityBody;
    let mut labels: Vec<String> = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == pack_source_import::kinds::DOCUMENT).filter_map(|(_, row)| Some(row.read::<EntityBody>()?.label)).collect();
    vault.reopen();
    labels.sort();
    labels
}
