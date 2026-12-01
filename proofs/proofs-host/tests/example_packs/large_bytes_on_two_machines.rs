//! Need G3 on a second machine, through two base hosts of one vault: a pack's row that uses large bytes is on the
//! second machine with them, and an erase frees them on both. The pack is the `library` example; its card keeps a
//! scan as large bytes and is erased with its page.

use super::home;
use super::library::{CardArgs, verbs};
use super::memory_from_a_body::{card, page, vault};
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::store::{BlobHash, ByteRange};
use proofs_host::Vault;

/// The large bytes a machine's Store holds in use, and the files of large bytes in its folder. The vault is
/// closed for the look and opened again.
fn bytes_held(vault: &mut Vault) -> (usize, usize) {
    vault.close();
    let in_use = vault.machine.closed_store().blobs_in_use().len();
    let files = std::fs::read_dir(vault.machine.data().join("blobs")).map(|files| files.count()).unwrap_or(0);
    vault.reopen();
    (in_use, files)
}

#[test]
fn a_card_with_large_bytes_is_read_back_by_range_on_a_second_machine_and_the_erase_of_its_page_frees_them_on_both() {
    let mut first = vault();
    let mut second = first.pair_a_second_machine();
    first.give_a_full_copy(&mut second);
    let of = page(&mut first, "a page with a card");
    let scan: Vec<u8> = b"the scan of a card, carried to a second machine ".iter().copied().cycle().take(3_000).collect();
    let () = first.owner(verbs::MAKE_CARD, &CardArgs { scan: scan.clone(), ..card(of, "the card with a scan") }, home());
    first.exchange_with(&mut second);

    second.close();
    let stretch = second.machine.closed_store().blob_range(&BlobHash::of(&scan), ByteRange { from: 100, len: 64 }).expect("the Store reads");
    second.reopen();
    assert_eq!(stretch.as_deref(), Some(&scan[100..164]), "a stretch of the card's scan is read back on the second machine");
    assert_eq!((bytes_held(&mut first), bytes_held(&mut second)), ((1, 1), (1, 1)), "one file of them on each machine");

    first.erase(&record_key(RecordId(of)), home());
    first.exchange_after_an_erase_with(&mut second);
    second.ticks(8);
    assert_eq!((bytes_held(&mut first), bytes_held(&mut second)), ((0, 0), (0, 0)), "the erase left no use and no file of the scan on either machine");
}
