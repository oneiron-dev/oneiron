use super::home;
use super::library::{self, card_key, verbs};
use super::memory_from_a_body::{card, page};
use super::shelf_watch::{self, HEARD};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::store::RowKey;
use proofs_host::{Build, Steered, Steps, Vault};
use std::sync::{Arc, OnceLock};

fn card_of_a_page(vault: &mut Vault) -> Id {
    let page = page(vault, "a page");
    let () = vault.owner(verbs::MAKE_CARD, &card(page, "a card of the page"), home());
    page
}

#[test]
fn a_recorded_erase_is_told_to_a_pack_only_of_a_row_of_a_kind_it_hears() {
    let steps = Steps::default();
    let watch = Steered::new(shelf_watch::body(), steps.clone());
    let library = Build::default().with_pack(library::declaration(), library::body());
    let mut vault = Vault::open(library.with_pack(shelf_watch::declaration(), watch));
    vault.install(&library::declaration());
    vault.install(&shelf_watch::declaration());
    let erased = card_of_a_page(&mut vault);
    let stands = card_of_a_page(&mut vault);
    vault.erase(&record_key(RecordId(erased)), home());

    let told = Arc::new(OnceLock::new());
    let tell = told.clone();
    steps.next(HEARD, move |call| {
        let page = record_key(RecordId(erased));
        let on_record = |key: RowKey| call.core.memory().erase_recorded(call.view, &key, None);
        tell.set([card_key(erased), card_key(stands), page].map(on_record))
            .unwrap();
        call.answer()
    });
    card_of_a_page(&mut vault);
    vault.ticks(4);
    assert_eq!(told.get(), Some(&[true, false, false]));
}
