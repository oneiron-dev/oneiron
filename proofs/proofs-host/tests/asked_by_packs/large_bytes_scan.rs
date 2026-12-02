//! The door of the scan of the large bytes (need MQ-N5): a card's scan, kept as large bytes, is found by the scan and
//! by no row; the erase of its page leaves no large bytes that hold it.

use crate::example_packs::library::{self, CardArgs, PageArgs};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::{RecordId, record_key};
use proofs_host::{Build, Vault};

#[test]
fn a_cards_scan_is_found_in_the_large_bytes_and_the_erase_of_its_page_leaves_none() {
    let mut vault = Vault::open(Build::default().with_pack(library::declaration(), library::body()));
    vault.install(&library::declaration());
    let page: Id = vault.owner(library::verbs::ADD_PAGE, &PageArgs { text: "a page with a scan".into() }, super::home());
    let marker = b"a scan that only large bytes keep ";
    let scan: Vec<u8> = marker.iter().copied().cycle().take(3_000).collect();
    let () = vault.owner(library::verbs::MAKE_CARD, &CardArgs { page, note: "the card".into(), made_up_view: false, scan, filed_under: None }, super::home());
    let found = vault.large_bytes_holding(marker);
    assert!(matches!(found.as_slice(), [one] if one.starts_with("library.")), "the card's large bytes, named by its table: {found:?}");
    assert_eq!(vault.tables_holding(marker), Vec::<String>::new(), "no row holds the scan itself");
    vault.reopen();
    vault.erase(&record_key(RecordId(page)), super::home());
    assert_eq!(vault.large_bytes_holding(marker), Vec::<String>::new(), "the erase of the page left no large bytes of the scan");
}
