//! A claim that another claim replaced is cut, and the reply names the claim that replaced it.

use crate::set_up::*;
use core_memory::shapes::KIND_CLAIM;
use core_pack_api::rows::store::RowKey;
use pack_recall_ranking::arms;
use pack_recall_ranking::forms::{AskArgs, CutWhy, Reply};
use serde_json::json;
use std::collections::BTreeMap;

/// Each row the reply cut: why, and the claim it says replaced it.
fn cuts(reply: &Reply) -> BTreeMap<RowKey, (CutWhy, Option<RowKey>)> {
    let cuts = reply.cut.iter().map(|cut| {
        let by = reply.replacer_of(&cut.key).cloned();
        (cut.key.clone(), (cut.why, by))
    });
    cuts.collect()
}

/// It names the claim that came in its place, and not the one believed now; of a claim that was withdrawn it names none.
/// So by the effort's own plan, by one the caller hands in, through a whole ranked search that is a leg of one, and for a
/// claim that is opened by its key.
#[test]
fn a_replaced_claim_is_cut_with_the_key_of_the_claim_that_replaced_it() {
    let mut vault = opened();
    let subject = person(&mut vault, "member-a");
    let drink = "preference.drink";
    let old = claim(&mut vault, subject, drink, "earl grey tea", "c1");
    let newer = supersede(&mut vault, subject, &old, drink, "green tea", "c2");
    let newest = supersede(&mut vault, subject, &newer, drink, "white tea", "c3");
    let gone = claim(&mut vault, subject, "preference.snack", "tea cakes", "c4");
    withdraw(&mut vault, &gone);

    let replaced_by = |by: &RowKey| (CutWhy::Replaced, Some(by.clone()));
    let expected = BTreeMap::from([
        (old.clone(), replaced_by(&newer)),
        (newer.clone(), replaced_by(&newest)),
        (gone, (CutWhy::Withdrawn, None)),
    ]);
    for asked in [
        light("tea"),
        by_leg("tea", json!({ "read": arms::WORDS })),
        by_leg("tea", json!({ "read": arms::RANKED })),
    ] {
        let asked = AskArgs {
            kinds: vec![KIND_CLAIM],
            ..asked
        };
        let reply = ask(&mut vault, &asked);
        let served: Vec<&RowKey> = reply.rows.iter().map(|row| &row.key).collect();
        assert_eq!(served, [&newest], "{:?}", asked.plan);
        assert_eq!(cuts(&reply), expected, "{:?}", asked.plan);
    }
    let whole = step(&mut vault, None, expand(&old));
    assert_eq!(cuts(&whole), BTreeMap::from([(old, replaced_by(&newer))]));
}
