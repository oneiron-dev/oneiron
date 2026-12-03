//! A file handed in: what a run takes and what it keeps, what a discard destroys, and that no other machine gives
//! it back after an erase of what it became.

use crate::fixtures::{documents_of, folder, home, installed, upload, zip_of};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::setting::Loss;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use core_pack_api::{Access, Undo};
use pack_source_import::forms::{ArchiveChecked, Counts, Ran, Run, UploadNamed};
use pack_source_import::{declaration, kinds, verbs, words};
use proofs_host::{Vault, decode, done, refused};

fn uploads(vault: &mut Vault) -> usize {
    let count = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == kinds::UPLOAD).count();
    vault.reopen();
    count
}

fn bytes_holding(vault: &mut Vault, value: &[u8]) -> Vec<String> {
    let found = vault.large_bytes_holding(value);
    vault.reopen();
    found
}

/// Nothing is lost unseen: a run takes the file handed in only when everything in it landed. When an entry was
/// left out the file, the last copy of those bytes, is kept, and the run says so. The discard is the verb that
/// destroys it, and its declaration says what it destroys.
#[test]
fn a_run_takes_the_file_handed_in_only_when_everything_in_it_landed_and_a_discard_declares_the_bytes_it_destroys() {
    let mut vault = installed();
    let source = folder(&mut vault, false);
    let mixed = zip_of(&[("heron.md", b"A heron stands in the reeds.\n"), ("otter-weir.txt", &[0xff, 0xfe, 0x00, 0xc3])], &[]);
    let handed = upload(&mut vault, &mixed);
    let ran: Ran = vault.owner(verbs::RUN, &Run { source, upload: Some(handed), file_stem: None }, home());
    assert_eq!(ran.counts, Counts { seen: 2, landed: 1, left_out: 1, ..Counts::default() });
    assert!(ran.upload_kept, "the run says that the file handed in is kept");
    assert!(!bytes_holding(&mut vault, b"otter-weir.txt").is_empty(), "the bytes that were left out are still stored");
    assert_eq!(decode::<ArchiveChecked>(&done(vault.owner_answer(verbs::ARCHIVE_CHECK, &UploadNamed { upload: handed }, home()), &verbs::ARCHIVE_CHECK).0).entries, 2, "and the upload is still there to be read");

    // The discard: a delete of items with no way back, which destroys data that has no copy.
    let d = declaration();
    let discard = d.verbs.iter().find(|verb| verb.name == verbs::UPLOAD_DISCARD).expect("the discard");
    assert_eq!(discard.losses, [Loss::DataWithNoCopy]);
    assert_eq!(discard.access, Access::Write { class: classes::DELETE_ITEMS, undo: Undo::OneWay });
    let answer = vault.owner_answer(verbs::UPLOAD_DISCARD, &UploadNamed { upload: handed }, home());
    vault.done_or_confirmed(answer, &verbs::UPLOAD_DISCARD);
    assert!(bytes_holding(&mut vault, b"otter-weir.txt").is_empty(), "a discarded upload leaves no byte");
    assert_eq!(refused(vault.owner_answer(verbs::ARCHIVE_CHECK, &UploadNamed { upload: handed }, home())).word, words::NO_SUCH_UPLOAD);

    // Everything landed: the run takes the upload, whose bytes stay as the originals of the documents alone.
    let whole = upload(&mut vault, &zip_of(&[("plover.md", b"A plover runs on the shingle.\n")], &[]));
    let ran: Ran = vault.owner(verbs::RUN, &Run { source, upload: Some(whole), file_stem: None }, home());
    assert_eq!(ran.counts, Counts { seen: 1, landed: 1, ..Counts::default() });
    assert!(!ran.upload_kept);
    assert_eq!(uploads(&mut vault), 0, "no upload is left");
}

/// A file handed in stays on the machine it was handed to: a run's taking of it and a discard need not be carried,
/// and after an erase of the document it became no machine holds a byte of it or gives it back.
#[test]
fn a_file_handed_in_stays_on_the_machine_it_was_handed_to_and_after_an_erase_of_the_document_it_became_no_machine_gives_it_back() {
    let ledger_file: [(&str, &[u8]); 1] = [("ledgers/curlew.md", b"---\ntitle: Godwit ledger\n---\nThe sandpiper count was forty.\n")];
    let mut vault = installed();
    let source = folder(&mut vault, false);
    let handed = upload(&mut vault, &zip_of(&ledger_file, &[]));
    let mut second = vault.pair_a_second_machine();
    vault.give_a_full_copy(&mut second);
    second.reopen();
    assert_eq!(uploads(&mut second), 0, "the second machine is handed no upload");
    assert!(bytes_holding(&mut second, b"sandpiper").is_empty(), "and no byte of the file");

    let ran: Ran = vault.owner(verbs::RUN, &Run { source, upload: Some(handed), file_stem: None }, home());
    let ledger = documents_of(&mut vault, ran.batch)[0];
    vault.exchange_with(&mut second);
    assert!(!bytes_holding(&mut second, b"sandpiper").is_empty(), "the landed document travels, with its original");
    vault.erase(&RowKey::by_id(TABLE_ENTITY, ledger), home());
    for _ in 0..2 {
        vault.exchange_after_an_erase_with(&mut second);
        second.ticks(2);
        vault.ticks(2);
    }
    for (machine, name) in [(&mut vault, "first"), (&mut second, "second")] {
        let rows = machine.tables_holding(b"sandpiper");
        machine.reopen();
        assert!(rows.is_empty(), "rows of the {name} machine that hold a word of the erased document: {rows:?}");
        assert!(bytes_holding(machine, b"sandpiper").is_empty(), "the {name} machine holds no byte of it");
        assert_eq!(uploads(machine), 0, "and no upload stands on the {name} machine");
    }
}
