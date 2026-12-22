//! The instructions of a definition as a tree of blocks (`rules::tree`): edited by stable id, judged
//! as one save, rendered in tree order, and kept by a version as staged texts.

use core_pack_api::ContentHash;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::form;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{BlobHash, View};
use pack_agent_definitions::forms::{Definition, VersionRef};
use pack_agent_definitions::rules::tree::{BlockIndex, Edit, Entry, Tree};
use pack_agent_definitions::verbs;
use proofs_host::{Vault, decode};
use proptest::prelude::*;
use serde::{Deserialize, Serialize};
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

fn replace(id: &str, text: &str) -> Edit {
    Edit::Replace(id.into(), text.into())
}

fn drop_(id: &str) -> Edit {
    Edit::Drop(id.into())
}

/// A definition that still holds one text.
fn old(instructions: &str) -> Definition {
    Definition {
        name: "Card keeper".into(),
        instructions: instructions.into(),
        ..Definition::default()
    }
}

fn tree(entries: Vec<Entry>, edits: Vec<Edit>) -> Tree {
    let made = old("the old text").fork_tree(Some(entries), edits);
    made.unwrap_or_else(|refusal| panic!("the tree is sound: {refusal}"))
}

fn pool(texts: &[&str]) -> BTreeMap<ContentHash, String> {
    let addressed = |text: &&str| (ContentHash::of(text.as_bytes()), text.to_string());
    texts.iter().map(addressed).collect()
}

fn ids(tree: &Tree) -> Vec<&str> {
    tree.entries.iter().map(|entry| entry.id.as_str()).collect()
}

/// The rule in its plainest form: a recursion over the list, for a tree that is known to be sound.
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

/// Sound trees with many equal keys and equal texts, each beside the same entries in another order.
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
    assert_eq!(postcard::to_allocvec(&entry).unwrap(), wire);
    assert_eq!(
        postcard::to_allocvec(&zone("i", None, "k")).unwrap(),
        [1, b'i', 0, 1, b'k', 0, 0]
    );
    let edits = [replace("i", "t"), drop_("i"), Edit::Add(entry.clone())];
    let wires = [
        vec![0, 1, b'i', 1, b't'],
        vec![1, 1, b'i'],
        [&[2], &wire[..]].concat(),
    ];
    for (edit, wire) in edits.iter().zip(&wires) {
        assert_eq!(&postcard::to_allocvec(edit).unwrap(), wire);
        assert_eq!(&decode::<Edit>(wire), edit);
    }

    // The engine's stored form names fields and variants as JSON does: from the same serde names,
    // a variant as a map of its one name.
    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Named {
        text: Option<String>,
        labels: Vec<String>,
        key: String,
        parent: Option<String>,
        id: String,
    }
    fn named<T: Serialize>(value: &T) -> Vec<u8> {
        form::encode(value).expect("plain data")
    }
    let Entry {
        id,
        parent,
        key,
        labels,
        text,
    } = entry;
    let by_name = Named {
        text,
        labels,
        key,
        parent,
        id,
    };
    let [replace, drop_, add] = edits;
    assert_eq!(
        named(&replace),
        named(&BTreeMap::from([("Replace", ("i", "t"))]))
    );
    assert_eq!(named(&drop_), named(&BTreeMap::from([("Drop", "i")])));
    assert_eq!(named(&add), named(&BTreeMap::from([("Add", by_name)])));
}

// The block pool, in a rooted vault, on the pack's own version rows.

/// What the save answers. The version's row will keep the index; here the test does.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Kept {
    made: VersionRef,
    index: BlockIndex,
    staged: Vec<BlobHash>,
}

fn place() -> Place {
    Place::whole_world(Id::of(Purpose::new("agentdef.blocks_test"), &[b"workshop"]))
}

/// The tree of a version, read back from its row's large bytes and rendered by the same builder.
fn read(v: &mut Vault, kept: &Kept) -> Tree {
    tree(v.owner(verbs::GET, kept, place()), vec![])
}
