//! The instructions of a definition as a tree of blocks (`rules::tree`): edited by stable id, judged
//! as one save and rendered in tree order.

use core_pack_api::ContentHash;
use core_pack_api::rows::form;
use pack_agent_definitions::forms::Definition;
use pack_agent_definitions::rules::tree::{Edit, Entry, Tree, fork_tree};
use proofs_host::decode;
use proofs_host::models::encode;
use proptest::prelude::*;
use serde_json::json;
use std::collections::BTreeMap;

fn zone(id: &str, parent: Option<&str>, key: &str) -> Entry {
    Entry {
        id: id.into(),
        parent: parent.map(Into::into),
        key: key.into(),
        labels: vec![],
        text: None,
    }
}

fn block(id: &str, parent: Option<&str>, key: &str, text: &str) -> Entry {
    Entry {
        text: Some(text.into()),
        ..zone(id, parent, key)
    }
}

fn tree(entries: Vec<Entry>, edits: Vec<Edit>) -> Tree {
    let original = Definition {
        name: "Card keeper".into(),
        instructions: "the old text".into(),
        ..Definition::default()
    };
    let made = fork_tree(&original, Some(entries), edits);
    made.unwrap_or_else(|refusal| panic!("the tree is sound: {refusal}"))
}

fn pool(texts: &[&str]) -> BTreeMap<ContentHash, String> {
    let addressed = |text: &&str| (ContentHash::of(text.as_bytes()), text.to_string());
    texts.iter().map(addressed).collect()
}

fn by_recursion(list: &[Entry], zone: Option<&str>) -> Vec<String> {
    let mut inside: Vec<&Entry> = list
        .iter()
        .filter(|e| e.parent.as_deref() == zone)
        .collect();
    inside.sort_by_key(|entry| (entry.key.as_bytes(), entry.id.as_bytes()));
    let texts = |entry: &Entry| match &entry.text {
        Some(text) => vec![text.clone()],
        None => by_recursion(list, Some(&entry.id)),
    };
    inside.into_iter().flat_map(texts).collect()
}

fn sound_trees() -> impl Strategy<Value = (Vec<Entry>, Vec<Entry>)> {
    let row = (
        any::<bool>(),
        any::<prop::sample::Index>(),
        "[abé]{0,2}",
        "[ab\n索]{0,2}",
    );
    let list = prop::collection::vec(row, 0..24).prop_map(|rows| {
        let mut zones = vec![None];
        let mut list = Vec::new();
        for (n, (is_zone, parent, key, text)) in rows.into_iter().enumerate() {
            let id = format!("e{n}");
            let parent: &Option<String> = parent.get(&zones);
            let mut entry = block(&id, parent.as_deref(), &key, &text);
            if is_zone {
                entry.text = None;
                zones.push(Some(id));
            }
            list.push(entry);
        }
        list
    });
    list.prop_flat_map(|list| (Just(list.clone()), Just(list).prop_shuffle()))
}

proptest! {
    #[test]
    fn the_order_a_tree_is_given_in_changes_nothing((list, shuffled) in sound_trees()) {
        let made = tree(list.clone(), vec![]);
        prop_assert_eq!(&made.rendered, &by_recursion(&list, None).join("\n"));
        let texts: Vec<&str> = list.iter().filter_map(|entry| entry.text.as_deref()).collect();
        prop_assert_eq!(&made.texts, &pool(&texts));
        prop_assert_eq!(&tree(shuffled.clone(), vec![]), &made);
        // A tree is what its edits make of an empty one.
        prop_assert_eq!(&tree(vec![], shuffled.into_iter().map(Edit::Add).collect()), &made);
    }
}

#[test]
fn the_wire_has_the_fields_and_variants_in_the_cards_order_and_by_their_names() {
    let mut entry = block("i", Some("p"), "k", "t");
    entry.labels = vec!["l".into()];
    let wire = [1, b'i', 1, 1, b'p', 1, b'k', 1, 1, b'l', 1, 1, b't'];
    assert_eq!(encode(&entry), wire);
    assert_eq!(encode(&zone("i", None, "k")), [1, b'i', 0, 1, b'k', 0, 0]);
    let fields = json!({"id":"i","parent":"p","key":"k","labels":["l"],"text":"t"});
    let cases = [
        (
            Edit::Replace("i".into(), "t".into()),
            vec![0, 1, b'i', 1, b't'],
            json!({"Replace":["i","t"]}),
        ),
        (
            Edit::Drop("i".into()),
            vec![1, 1, b'i'],
            json!({"Drop":"i"}),
        ),
        (
            Edit::Add(entry),
            [&[2], &wire[..]].concat(),
            json!({"Add":fields}),
        ),
    ];
    for (edit, bytes, named) in cases {
        assert_eq!(encode(&edit), bytes);
        assert_eq!(decode::<Edit>(&bytes), edit);
        assert_eq!(serde_json::to_value(&edit).unwrap(), named);
        assert_eq!(form::encode(&edit).unwrap(), form::encode(&named).unwrap());
    }
}
