//! An offer marked as an outside agent (`OfferRow::outside_agent`): every walk passes it over, and only an attempt
//! that names it is served by it.

use super::fillers::*;
use pack_model_routing::forms::{CallKind, OfferRow, PaidBy, RowsChanged};
use pack_model_routing::{verbs};

fn mark(vault: &mut proofs_host::Vault, pack: &str) {
    let marked = OfferRow {
        name: offer_of(pack),
        model: format!("family/{pack}"),
        provider: pack.to_string(),
        wire_model: model_of(pack),
        kinds: vec![CallKind::Generate],
        paid: PaidBy::Free,
        outside_agent: true,
        question_prefix: String::new(),
        document_prefix: String::new(),
        question_fields: Default::default(),
        document_fields: Default::default(),
    };
    let put: RowsChanged = vault.owner(verbs::OFFER_PUT, &marked, home());
    assert_eq!(put.put, 1);
}
