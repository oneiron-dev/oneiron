//! The registered input form of `vault.receipts` is `ReceiptsFilterAsk`.

use core_base::register::Name;
use core_pack_api::forms::{FormNames, Walked};

#[test]
fn the_receipts_ask_form_is_walked_as_receipts_by_grant_ask() {
    let mut walked = FormNames::default();
    core_gate_bodies::forms::all(&mut walked);
    assert_eq!(walked.twice(), Vec::<Name>::new());
    let found: Vec<&Walked> = walked
        .0
        .iter()
        .filter(|(name, _)| name.as_str() == "vault.receipts_ask")
        .map(|(_, form)| form)
        .collect();
    assert_eq!(found.len(), 1);
    let want = Walked::Form(std::any::type_name::<
        core_gate_bodies::core_body::part_b::vault::ReceiptsFilterAsk,
    >());
    assert_eq!(found[0], &want);
}
