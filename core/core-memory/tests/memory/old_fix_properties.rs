use super::fixture::{Vault, human, record_at, sees, whole};
use core_memory::index::{self, Embedder};
use core_memory::*;
use core_rows::memory::{Query, TABLE_RECORD};
use core_rows::scope::Moment;
use core_rows::store::{RowKey, View};
use core_scope::ScopeValue;
use std::collections::BTreeSet;

fn put(v: &mut Vault, at: u64, text: &str, from: Vec<RowKey>) -> RowKey {
    record_at(v, &human(at), whole(), text, from, &format!("act-{at}/1"))
}

fn reader() -> ScopeValue {
    ScopeValue {
        at: Moment(100_000),
        ..sees(&[whole()])
    }
}

/// ME19 follows a deep chain and counts the end of a diamond once.
#[test]
fn me19_the_erase_walk_reaches_a_chain_of_any_depth_and_names_a_row_two_ways_lead_to_once() {
    let mut v = Vault::new();
    let root = put(&mut v, 10, "the first memo", vec![]);
    let mut all = vec![root.clone()];
    for depth in 0..60 {
        let source = all.last().unwrap().clone();
        let text = format!("a note built on note {depth}");
        all.push(put(&mut v, 100 + depth, &text, vec![source]));
    }
    let left = put(&mut v, 500, "one reading", vec![root.clone()]);
    let right = put(&mut v, 501, "another reading", vec![root.clone()]);
    let from = vec![left.clone(), right.clone(), root.clone()];
    all.extend([left, right, put(&mut v, 502, "both readings", from)]);
    let other = put(&mut v, 600, "unrelated", vec![]);

    let named = erase_statement(&v.view(), &root).keys();
    assert_eq!(named.len(), all.len());
    let expected: BTreeSet<_> = all.into_iter().collect();
    assert_eq!(named.into_iter().collect::<BTreeSet<_>>(), expected);
    assert!(!expected.contains(&other));

    let (_, taken) = erase_taken(&v.view(), &human(700), &root).unwrap();
    v.apply(&human(700), taken);
    let view = v.view();
    assert!(expected.iter().all(|k| view.get(k).is_none()));
    assert!(view.get(&other).is_some());
}

/// ME27 indexes the first, interior and last words of a long document.
#[test]
fn me27_a_long_text_is_indexed_whole_and_found_by_its_last_word() {
    let mut v = Vault::new();
    let letters = b"bcdfghjklmnpqrstvwxz";
    let letter = |n: usize| char::from(letters[n % letters.len()]);
    let mut text = String::from("harbour");
    for i in 0..4000 {
        text.push_str(&format!(
            " q{}{}{}a",
            letter(i),
            letter(i / 20),
            letter(i / 400)
        ));
    }
    text.push_str(" zenith");
    let long = put(&mut v, 10, &text, vec![]);
    let short = put(&mut v, 11, "a short note", vec![]);
    let view = v.view();
    let scope = reader();
    for word in ["harbour", "zenith", "qzzma"] {
        let q = Query {
            words: Some(word.into()),
            limit: 5,
            ..Query::default()
        };
        let found = plain_search(&view, &scope, &q);
        assert_eq!(found.len(), 1, "{word}");
        assert_eq!(found[0].hit.row, long, "{word}");
    }
    assert_eq!(
        count_rows(&view, &scope, &TABLE_RECORD, &Filter::default()),
        2
    );
    assert!(read_row(&view, &scope, &short).is_some());
}

struct Waits(&'static str);
impl Embedder for Waits {
    fn embed(&self, text: &str) -> Option<Vec<f32>> {
        (!text.contains(self.0))
            .then(|| vec![text.len() as f32, 1.0, text.split(' ').count() as f32])
    }
}

/// ME30 retries the one unanswered row without delaying other rows of any length.
#[test]
fn me30_a_row_the_embedder_cannot_answer_keeps_its_marker_and_holds_up_no_other_row() {
    let mut v = Vault::new();
    let blocked = put(&mut v, 10, "the blocked note", vec![]);
    let long = put(&mut v, 11, &vec!["harbour"; 20_000].join(" "), vec![]);
    let plain = put(&mut v, 12, "a plain note", vec![]);
    let owed = |v: &Vault, n| {
        assert_eq!(v.store.markers(&index::WORK_VECTOR).len(), n);
        assert_eq!(index::vectors_owed_in(&v.view(), index::unnamed_space()), n);
    };
    owed(&v, 3);
    assert_eq!(v.drain_vectors(20, &Waits("blocked")), (2, 1));
    owed(&v, 1);
    let kept = &v.store.markers(&index::WORK_VECTOR)[0];
    assert_eq!(index::decode_row_key(&kept.key).unwrap(), blocked);
    let q = Query {
        vector: Some(vec![1.0; 3]),
        limit: 0,
        ..Query::default()
    };
    let found: BTreeSet<_> = plain_search(&v.view(), &reader(), &q)
        .into_iter()
        .map(|f| f.hit.row)
        .collect();
    assert_eq!(found, BTreeSet::from([long, plain]));
    assert_eq!(v.drain_vectors(30, &Waits("nothing")), (1, 0));
    owed(&v, 0);
}
