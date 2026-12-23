//! A claim with a dotted predicate such as `prefers.tea` is indexed by its predicate words as well
//! as its value across every write path (`state_claim`, `accept_claim`, `withdraw_claim`, `redact`,
//! and `index_arrived`), while non-claim record tokenization and scores stay unchanged.

use super::body_moves::{Vault, everyone, human, id, page, page_kind, record, whole};
use super::erased_with::register;
use core_base::register::Name;
use core_memory::shapes::{KIND_CLAIM, TABLE_CLAIM, TABLE_RECORD};
use core_memory::*;
use core_rows::memory::Query;
use core_rows::scope::{Moment, Window};
use core_rows::store::{KindDecl, RowKey};

fn claim_kind() -> KindDecl {
    kinds()
        .into_iter()
        .find(|k| k.name == KIND_CLAIM)
        .expect("Memory's claim kind")
}

fn agent(at: u64) -> WriteContext {
    WriteContext {
        writer: Writer {
            id: id("agent"),
            class: WriterClass::Agent,
        },
        at: Moment(at),
    }
}

fn found_in(v: &Vault, table: Name, words: &str) -> Vec<RowKey> {
    plain_search(
        &v.view(),
        &everyone(),
        &Query {
            words: Some(words.into()),
            tables: vec![table],
            limit: 10,
            ..Query::default()
        },
    )
    .into_iter()
    .map(|f| f.hit.row)
    .collect()
}

#[test]
fn claim_with_dotted_predicate_is_found_by_predicate_word_across_lifecycle() {
    let mut v = Vault::new();
    let (subject, batch) = put_entity_with_document(
        &v.view(),
        &|_: &RowKey| true,
        &page_kind(),
        &human(10),
        page("act-10/person", None, vec![]),
    )
    .expect("subject entity");
    v.apply(&human(10), batch);

    // 1. Approved claim at birth: predicate `prefers.tea`, value `oolong`.
    let ck = claim_kind();
    let new = NewClaim {
        subject,
        predicate: Name::new("prefers.tea"),
        value: "oolong".into(),
        holds: Window::ALWAYS,
        place: whole(),
        source: Source::UserStated,
        stake: Stake::Ordinary,
        level: 0,
        written_from: vec![],
        origin: b"act-20/tea".to_vec(),
    };
    let (cid, batch) = state_claim(&v.view(), &ck, &human(20), new).expect("claim stated");
    v.apply(&human(20), batch);
    let ckey = claim_key(subject, cid);

    for query in ["tea", "prefers", "prefers.tea", "oolong"] {
        assert_eq!(
            found_in(&v, TABLE_CLAIM, query),
            vec![ckey.clone()],
            "claim must be found by `{query}`"
        );
    }

    // 2. Held claim is not indexed until accepted; once accepted, predicate word finds it.
    let held = NewClaim {
        subject,
        predicate: Name::new("drinks.matcha"),
        value: "ceremonial".into(),
        holds: Window::ALWAYS,
        place: whole(),
        source: Source::Generated,
        stake: Stake::Critical,
        level: 0,
        written_from: vec![],
        origin: b"act-25/matcha".to_vec(),
    };
    let (held_id, batch) = state_claim(&v.view(), &ck, &agent(25), held).expect("held claim");
    v.apply(&agent(25), batch);
    let held_key = claim_key(subject, held_id);
    assert!(
        found_in(&v, TABLE_CLAIM, "matcha").is_empty(),
        "unapproved claim must not be indexed"
    );
    let accept = accept_claim(&v.view(), &ck, &human(30), subject, held_id).expect("accepted");
    v.apply(&human(30), accept);
    assert_eq!(found_in(&v, TABLE_CLAIM, "matcha"), vec![held_key.clone()]);

    // 3. Reindexing in place via withdraw (`close_claim`) keeps predicate word indexed.
    let withdraw = withdraw_claim(&v.view(), &human(35), subject, held_id).expect("withdrawn");
    v.apply(&human(35), withdraw);
    assert_eq!(found_in(&v, TABLE_CLAIM, "matcha"), vec![held_key]);

    // 4. Redacting the claim removes the old value word while preserving predicate + new text.
    let redacted =
        redact(&v.view(), &ck, &human(40), &ckey, "redacted".into()).expect("claim redacted");
    v.apply(&human(40), redacted);
    assert!(found_in(&v, TABLE_CLAIM, "oolong").is_empty());
    assert_eq!(found_in(&v, TABLE_CLAIM, "tea"), vec![ckey.clone()]);
    assert_eq!(found_in(&v, TABLE_CLAIM, "redacted"), vec![ckey.clone()]);

    // 5. Reindexing from stored row (`index_arrived` -> `stored_doc`) produces the same match.
    let reg = register(vec![ck]);
    let arrived = index_arrived(&v.view(), &ckey, &reg);
    v.apply(&human(45), arrived);
    assert_eq!(found_in(&v, TABLE_CLAIM, "tea"), vec![ckey]);

    // 6. Non-claim record tokenization is untouched (`prefers.tea` in a record stays one token).
    let rec = record(&mut v, 50, "domain prefers.tea note", "act-50/rec");
    assert_eq!(found_in(&v, TABLE_RECORD, "prefers.tea"), vec![rec]);
    assert!(found_in(&v, TABLE_RECORD, "tea").is_empty());
}
