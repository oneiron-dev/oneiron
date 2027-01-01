use crate::set_up::*;
use core_memory::shapes::KIND_CLAIM;
use core_pack_api::rows::store::RowKey;
use pack_recall_ranking::arms;
use pack_recall_ranking::forms::{AskArgs, Clock, CutWhy, Reply, TimeWindow};
use serde_json::json;
use std::collections::BTreeMap;

fn cuts(reply: &Reply) -> BTreeMap<&RowKey, (CutWhy, Option<&RowKey>)> {
    let mut result = BTreeMap::new();
    for cut in &reply.cut {
        let by = reply.replacer_of(&cut.key);
        assert!(
            result.insert(&cut.key, (cut.why, by)).is_none(),
            "duplicate cut"
        );
    }
    result
}

#[test]
fn a_replaced_claim_is_cut_with_the_key_of_the_claim_that_replaced_it() {
    let mut vault = opened();
    let subject = person(&mut vault, "member-a");
    let drink = "preference.drink";
    let old = claim(&mut vault, subject, drink, "earl grey tea", "c1");
    let newer = supersede(
        &mut vault,
        subject,
        &old,
        drink,
        "earl grey tea with milk",
        "c2",
    );
    let gone = claim(&mut vault, subject, "preference.snack", "tea cakes", "c3");
    withdraw(&mut vault, &gone);
    let mut expected = BTreeMap::from([
        (&old, (CutWhy::Replaced, Some(&newer))),
        (&gone, (CutWhy::Withdrawn, None)),
    ]);
    let window = TimeWindow {
        from_ms: None,
        until_ms: None,
        clock: Clock::Learned,
    };
    let by_time = AskArgs {
        window: Some(window),
        ..light("")
    };
    let claims = |args| AskArgs {
        kinds: vec![KIND_CLAIM],
        ..args
    };
    for asked in [light("tea"), by_time] {
        let reply = ask(&mut vault, &claims(asked));
        assert_eq!(served(&reply), [&newer]);
        assert_eq!(cuts(&reply), expected);
    }

    let newest = supersede(&mut vault, subject, &newer, drink, "white tea", "c4");
    expected.insert(&newer, (CutWhy::Replaced, Some(&newest)));
    for asked in [
        light("tea"),
        by_leg("tea", json!({"read":arms::WORDS})),
        by_leg("tea", json!({"read":arms::RANKED})),
    ] {
        let reply = ask(&mut vault, &claims(asked));
        assert_eq!(served(&reply), [&newest]);
        assert_eq!(cuts(&reply), expected);
    }
    let whole = step(&mut vault, None, expand(&old));
    assert!(whole.rows.is_empty());
    assert_eq!(
        cuts(&whole),
        BTreeMap::from([(&old, (CutWhy::Replaced, Some(&newer)))])
    );
}
