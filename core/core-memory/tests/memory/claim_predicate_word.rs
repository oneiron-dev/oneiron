use super::fixture::{
    Vault, agent, claim, everyone, human, kind, new_claim, page, record, register, sourced_claim,
};
use core_base::register::Name;
use core_memory::shapes::{KIND_CLAIM, TABLE_CLAIM, TABLE_RECORD};
use core_memory::*;

#[test]
fn dotted_claim_predicates_stay_searchable_across_approval_redaction_and_reindexing() {
    let mut v = Vault::new();
    let subject = v.open_page(10, page("act-10/person", None, vec![]));
    let kind = kind(KIND_CLAIM);
    let find =
        |v: &Vault, table: Name, words: &str| v.word_rows(&everyone(), words, Some(table), 10);
    let new = new_claim(subject, "prefers.tea", "oolong", "act-20/tea");
    let (_, tea) = claim(&mut v, &human(20), new);
    for word in ["tea", "prefers", "prefers.tea", "oolong"] {
        assert_eq!(find(&v, TABLE_CLAIM, word), [tea.clone()]);
    }
    let held = sourced_claim(
        subject,
        "drinks.matcha",
        "ceremonial",
        Source::Generated,
        Stake::Critical,
        "act-25/matcha",
    );
    let (id, key) = claim(&mut v, &agent(25), held);
    assert!(find(&v, TABLE_CLAIM, "matcha").is_empty());
    v.apply(
        &human(30),
        accept_claim(&v.view(), &kind, &human(30), subject, id).unwrap(),
    );
    assert_eq!(find(&v, TABLE_CLAIM, "matcha"), [key.clone()]);
    v.apply(
        &human(35),
        withdraw_claim(&v.view(), &human(35), subject, id).unwrap(),
    );
    assert_eq!(find(&v, TABLE_CLAIM, "matcha"), [key]);

    v.apply(
        &human(40),
        redact(&v.view(), &kind, &human(40), &tea, "redacted".into()).unwrap(),
    );
    let kinds = register(vec![kind]);
    for reindex in [false, true] {
        if reindex {
            v.apply(&human(45), index_arrived(&v.view(), &tea, &kinds));
        }
        assert!(find(&v, TABLE_CLAIM, "oolong").is_empty());
        for word in ["tea", "prefers", "redacted"] {
            assert_eq!(find(&v, TABLE_CLAIM, word), [tea.clone()]);
        }
    }
    let rec = record(&mut v, 50, "domain prefers.tea note", "act-50/rec");
    assert_eq!(find(&v, TABLE_RECORD, "prefers.tea"), [rec]);
    assert!(find(&v, TABLE_RECORD, "tea").is_empty());
}
