//! One rooted vault. Cross-vault delivery still needs a second participant.

#[path = "../common/mod.rs"]
mod common;
mod fail_closed;
mod mends;
mod sentences;

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::PactTerms;
use core_vault::log::log_place;
use proofs_host::Vault;

fn id(text: &str) -> Id {
    Id::of(Purpose::new("fed.gate_test"), &[text.as_bytes()])
}

fn garden() -> (Vault, impl Fn(&str) -> PactTerms) {
    let mut vault = common::vault();
    let place = vault.start_project("shared garden", log_place().world);
    (vault, move |opening| common::terms(place, id(opening)))
}

fn no_stored_rows(v: &mut Vault) {
    for (_, row) in v.rows_and_reopen() {
        if row.kind.as_str().starts_with("fed.") {
            assert!(row.body.is_empty(), "unexpected row {}", row.kind);
        }
    }
}
