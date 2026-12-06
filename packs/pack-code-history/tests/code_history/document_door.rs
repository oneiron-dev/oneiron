//! A file of a repository as a DOCUMENT (`code.file`, since 0.2.0): its kind admits the pack `documents`, so the
//! REAL pack's `documents.edit` edits the file's text through the Gate's door. No stand-in for the editor.

use core_pack_api::document::DocumentId;
use core_pack_api::rows::memory::EntityId;
use pack_code_history::forms::{FileOpenArgs, FileOpened};
use pack_code_history::{body, declaration, verbs};
use pack_document_editing::forms::{AnchorArgs, AnchorSeen, AnchoredEdit, DocumentSeen, EditArgs, Edited, Placement, ReadArgs};
use proofs_host::{Build, Vault};

use crate::{call, home, repository};

/// A rooted vault with this pack and the real `documents`, both installed with the core's verb.
pub fn vault_with_documents() -> Vault {
    let build = Build::default().with_pack(declaration(), body()).with_pack(pack_document_editing::declaration(), pack_document_editing::body());
    let mut vault = Vault::open(build);
    vault.install(&declaration());
    vault.install(&pack_document_editing::declaration());
    vault
}

/// A file of the repository made a document with its first text, by the Owner.
pub fn file(vault: &mut Vault, repository: core_pack_api::base::fingerprint::Id, path: &str, text: &str) -> DocumentId {
    let opened: FileOpened = call(vault, verbs::FILE_OPEN, &FileOpenArgs { repository, path: path.into(), text: text.into() });
    DocumentId::head(EntityId(opened.file))
}

/// The text of a document as the real `documents.read` gives it.
pub fn text(vault: &mut Vault, document: DocumentId) -> String {
    match vault.owner(pack_document_editing::verbs::READ, &ReadArgs::Text { document, at: None }, home()) {
        DocumentSeen::Text(seen) => seen.text,
        other => panic!("a text was asked for: {other:?}"),
    }
}

/// `documents.edit` of the real pack: the characters `start..end` of the text as it stands replaced by `by`.
pub fn edit(vault: &mut Vault, document: DocumentId, start: u32, end: u32, by: &str) -> Edited {
    let AnchorSeen::Made(anchor) = vault.owner(pack_document_editing::verbs::ANCHOR, &AnchorArgs::Make { document, at: None, start, end }, home()) else { panic!("an anchor is made") };
    let edit = AnchoredEdit { placement: Placement::ReplaceQuotedSpan, anchor, text: by.into() };
    vault.owner(pack_document_editing::verbs::EDIT, &EditArgs { document, edits: vec![edit], sources: Vec::new() }, home())
}

/// The work's first clause: the kind of a code file declares `writer_admission` for `documents`, so the real pack's
/// `documents.edit` edits a file's document through the door, and the file's text reads the edit.
#[test]
fn a_code_files_kind_admits_the_documents_pack_so_documents_edit_of_the_real_pack_edits_the_files_document_through_the_door() {
    let mut vault = vault_with_documents();
    let repository = repository(&mut vault);
    let lib = file(&mut vault, repository, "src/lib.rs", "pub fn one() {}\n");
    assert_eq!(text(&mut vault, lib), "pub fn one() {}\n", "the file's document holds its first text");
    let edited = edit(&mut vault, lib, 7, 10, "two");
    assert_ne!(edited.before, edited.after, "the edit is a new version of the file's document");
    assert_eq!(text(&mut vault, lib), "pub fn two() {}\n", "the real editor's edit is in the file's text");
}
