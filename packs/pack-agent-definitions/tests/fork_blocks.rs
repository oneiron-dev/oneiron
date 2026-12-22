//! The instructions of a definition as a tree of blocks (`rules::tree`): edited by stable id, judged
//! as one save, rendered in tree order, and kept by a version as staged texts.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::form;
use core_pack_api::rows::memory::MemoryCalls;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{BlobHash, ByteRange, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BoundEnvelope, CompiledBody, ContentHash, CoreCalls, HookOutcome,
    HookPoint, InnerCall, Pin, PortAnswer, PortCall,
};
use pack_agent_definitions::forms::{Definition, SaveArgs, Saved, VersionRef};
use pack_agent_definitions::rules::tree::{BlockIndex, Edit, Entry, Tree};
use pack_agent_definitions::{
    AgentDefinitionsBody, body, declaration, form_key, verbs, version_key, words,
};
use proofs_host::{Build, Vault, decode, refused};
use proptest::prelude::*;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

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

const ROLE: &str = "You keep the workshop's card index.";
const TONE: &str = "Answer in short sentences.";
const BY_TITLE: &str = "Sort the cards by title.";
const BY_DATE: &str = "Sort the cards by date: 日付順.";
const TWICE: &str = "Read each card twice.";
const NEVER: &str = "Never throw a card away.";

/// A nested prompt, listed in no order: an entry before its zone, the last block first.
fn working_prompt() -> Vec<Entry> {
    let mut titles = block("titles", Some("filing"), "a", BY_TITLE);
    titles.labels = vec!["daily".into(), "cards".into()];
    vec![
        block("limits", Some("work"), "b", NEVER),
        block("check", Some("filing"), "b", TWICE),
        titles,
        zone("filing", Some("work"), "a"),
        block("tone", Some("who"), "b", TONE),
        zone("work", None, "2"),
        block("role", Some("who"), "a", ROLE),
        zone("who", None, "1"),
    ]
}

/// One block replaced, another dropped, and a sibling added with a text that already stands.
fn the_edits() -> Vec<Edit> {
    vec![
        replace("titles", BY_DATE),
        drop_("tone"),
        Edit::Add(block("check-again", Some("filing"), "c", TWICE)),
    ]
}

#[test]
fn a_nested_prompt_is_edited_by_stable_id_and_rendered_in_tree_order() {
    let before = tree(working_prompt(), vec![]);
    let first = [ROLE, TONE, BY_TITLE, TWICE, NEVER];
    assert_eq!(before.rendered, first.join("\n"));
    assert_eq!(before.texts, pool(&first));

    let after = tree(working_prompt(), the_edits());
    // The repeated text is rendered twice and has one address; what was replaced or dropped has none.
    assert_eq!(
        after.rendered,
        [ROLE, BY_DATE, TWICE, TWICE, NEVER].join("\n")
    );
    assert_eq!(after.texts, pool(&[ROLE, BY_DATE, TWICE, NEVER]));

    // Every entry keeps its id, position and labels; a block's text is named by its hash.
    let kept: Vec<_> = after
        .entries
        .iter()
        .map(|e| (e.id.as_str(), e.parent.as_deref(), e.key.as_str(), e.text))
        .collect();
    let hash = |text: &str| Some(ContentHash::of(text.as_bytes()));
    let expected = [
        ("who", None, "1", None),
        ("role", Some("who"), "a", hash(ROLE)),
        ("work", None, "2", None),
        ("filing", Some("work"), "a", None),
        ("titles", Some("filing"), "a", hash(BY_DATE)),
        ("check", Some("filing"), "b", hash(TWICE)),
        ("check-again", Some("filing"), "c", hash(TWICE)),
        ("limits", Some("work"), "b", hash(NEVER)),
    ];
    assert_eq!(kept, expected);
    for entry in &after.entries {
        let labels: &[&str] = if entry.id == "titles" {
            &["daily", "cards"]
        } else {
            &[]
        };
        assert_eq!(entry.labels, labels, "{}", entry.id);
    }
}

#[test]
fn the_old_one_text_is_one_unchanged_block_and_an_empty_list_is_none() {
    let texts = [
        "Sort by title",
        "",
        "  two\r\nlines \n\n",
        "\u{feff}e\u{301} 索引\u{0}",
    ];
    for text in texts {
        let made = old(text).fork_tree(None, vec![]).unwrap();
        assert_eq!(made.rendered, text);
        assert_eq!(made.texts, pool(&[text]));
        assert_eq!(ids(&made), ["instructions"]);
        assert_eq!(made.entries[0].parent, None);
        // The same builder: the list that names that block gives the same tree.
        let key = made.entries[0].key.clone();
        assert_eq!(
            made,
            tree(vec![block("instructions", None, &key, text)], vec![])
        );
    }

    let empty = tree(vec![], vec![]);
    assert!(empty.entries.is_empty() && empty.texts.is_empty() && empty.rendered.is_empty());
    assert_ne!(empty, old("").fork_tree(None, vec![]).unwrap());

    // The old text is edited by its id like any block, and the definition stays as it was.
    let definition = old("Sort by title");
    let edited = definition.fork_tree(None, vec![replace("instructions", "Sort by date")]);
    assert_eq!(edited.unwrap().rendered, "Sort by date");
    assert_eq!(definition, old("Sort by title"));
    let dropped = definition.fork_tree(None, vec![drop_("instructions")]);
    assert_eq!(dropped.unwrap(), empty);
}

#[test]
fn texts_are_joined_by_one_line_feed_and_taken_as_they_are() {
    let list = vec![
        block("a", None, "1", ""),
        block("b", None, "2", "ends in a line feed\n"),
        zone("empty zone", None, "3"),
        block("c", None, "4", ""),
        block("d", None, "5", " e\u{301} is not é "),
        block("e", None, "6", " é is not e\u{301} "),
    ];
    let made = tree(list, vec![]);
    let expected = "\nends in a line feed\n\n\n e\u{301} is not é \n é is not e\u{301} ";
    assert_eq!(made.rendered, expected);
    assert_eq!(made.texts.len(), 4, "the empty text has one address too");
}

#[test]
fn siblings_stand_by_key_then_id_as_their_bytes_compare() {
    let list = vec![
        block("m", None, "索", "8"),
        block("n", None, "é", "7"),
        block("b", None, "same", "5"),
        block("é", None, "same", "6"),
        block("a", None, "same", "4"),
        block("z", None, "", "0"),
        block("y", None, "9", "2"),
        block("x", None, "10", "1"),
        block("w", None, "B", "3"),
    ];
    assert_eq!(tree(list, vec![]).rendered, "0\n1\n2\n3\n4\n5\n6\n7\n8");
}

/// A malformed tree is refused as bad input, and the refusal points into the caller's own lists.
fn refused_at(at: &str, entries: Vec<Entry>, edits: Vec<Edit>) {
    let made = old("").fork_tree(Some(entries), edits);
    let Refusal { word, why } = made.expect_err(at);
    assert_eq!(word, words::INPUT_UNREADABLE, "{why}");
    assert!(why.contains(at), "{at}: {why}");
    // Its sentence repeats nothing of what a version would store.
    let ids = ["kitchen", "kettle", "pantry", "cellar", "jar"];
    assert!(!ids.iter().any(|id| why.contains(id)), "{why}");
}

#[test]
fn a_malformed_tree_is_bad_input_and_never_a_shorter_prompt() {
    let kettle = block("kettle", Some("kitchen"), "1", "boil");
    let sound = || vec![zone("kitchen", None, "1"), kettle.clone()];
    let and = |more: Entry| [sound(), vec![more]].concat();
    let jar = |zone: &str| block("jar", Some(zone), "1", "jam");

    // One id twice, in the list or by an edit.
    let again = zone("kettle", None, "2");
    refused_at("entries[1] and entries[2]", and(again.clone()), vec![]);
    refused_at("entries[1] and edits[0]", sound(), vec![Edit::Add(again)]);
    // A parent that is not there, one that is there no longer, and one that is a block.
    refused_at("entries[2]", and(jar("pantry")), vec![]);
    refused_at("edits[0]", sound(), vec![Edit::Add(jar("pantry"))]);
    refused_at("entries[1]", sound(), vec![drop_("kitchen")]);
    refused_at("entries[2]", and(jar("kettle")), vec![]);
    // An edit of an id that no entry has, or has no longer, and a text for a zone.
    refused_at("edits[0]", sound(), vec![replace("pantry", "jam")]);
    refused_at("edits[0]", sound(), vec![drop_("pantry")]);
    refused_at(
        "edits[1]",
        sound(),
        vec![drop_("kettle"), replace("kettle", "")],
    );
    refused_at("edits[1]", sound(), vec![drop_("kettle"), drop_("kettle")]);
    refused_at("edits[0]", sound(), vec![replace("kitchen", "boil")]);
    // Zones that hold each other: beside a sound part, under a block, and closed by an edit.
    refused_at(
        "entries[2]",
        and(zone("pantry", Some("pantry"), "1")),
        vec![],
    );
    let (pantry, cellar) = (
        zone("pantry", Some("cellar"), "1"),
        zone("cellar", Some("pantry"), "1"),
    );
    let ring = vec![pantry, cellar];
    refused_at("entries[2]", [sound(), ring.clone()].concat(), vec![]);
    refused_at(
        "entries[0]",
        [vec![jar("cellar")], ring, sound()].concat(),
        vec![],
    );
    let turned = vec![
        drop_("kitchen"),
        Edit::Add(zone("kitchen", Some("pantry"), "1")),
    ];
    refused_at(
        "edits[1]",
        and(zone("pantry", Some("kitchen"), "2")),
        turned,
    );
}

#[test]
fn the_tree_is_judged_once_after_the_last_edit() {
    let list = || {
        vec![
            zone("z", None, "1"),
            block("b", Some("z"), "1", "text"),
            zone("y", None, "2"),
        ]
    };
    // An entry before its zone, and a zone with what stood in it, in either order.
    let added = vec![
        Edit::Add(block("c", Some("new"), "1", "more")),
        Edit::Add(zone("new", None, "0")),
    ];
    assert_eq!(tree(list(), added).rendered, "more\ntext");
    for gone in [vec![drop_("z"), drop_("b")], vec![drop_("b"), drop_("z")]] {
        assert_eq!(ids(&tree(list(), gone)), ["y"]);
    }
    // An id that is dropped and added is one block that moved, in either order.
    let moved = || Edit::Add(block("b", Some("y"), "1", "moved"));
    let there = tree(list(), vec![drop_("b"), moved()]);
    assert_eq!(
        (ids(&there), there.rendered.as_str()),
        (vec!["z", "y", "b"], "moved")
    );
    assert_eq!(tree(list(), vec![moved(), drop_("b")]), there);
    // A zone that is replaced under its id keeps what stands in it.
    let again = vec![drop_("z"), Edit::Add(zone("z", Some("y"), "9"))];
    assert_eq!(ids(&tree(list(), again)), ["y", "z", "b"]);
    // The edits are taken in turn, on what the save itself added too.
    let added = vec![
        moved_in("c", "one"),
        replace("c", "two"),
        replace("c", "three"),
    ];
    assert_eq!(tree(list(), added).rendered, "text\nthree");
    // A list that lacks a zone is sound once the save adds it.
    let orphan = vec![block("b", Some("z"), "1", "text")];
    assert_eq!(
        tree(orphan, vec![Edit::Add(zone("z", None, "1"))]).rendered,
        "text"
    );
}

fn moved_in(id: &str, text: &str) -> Edit {
    Edit::Add(block(id, Some("y"), "1", text))
}

#[test]
fn a_tree_is_as_deep_and_a_key_as_long_as_its_author_made_it() {
    let depth = 20_000;
    let long = "k".repeat(100_000);
    let mut list = vec![zone("0", None, &long)];
    for n in 1..depth {
        list.push(zone(&n.to_string(), Some(&(n - 1).to_string()), "1"));
    }
    list.push(block(
        "last",
        Some(&(depth - 1).to_string()),
        "1",
        "the bottom",
    ));
    let deep = tree(
        list,
        vec![Edit::Add(block(
            "top",
            None,
            &format!("{long}k"),
            "the top",
        ))],
    );
    assert_eq!(deep.rendered, "the bottom\nthe top");
    assert_eq!(deep.entries.len(), depth + 2);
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

/// The Gate's calls, with every staging written down: the Gate takes a second staging of the same
/// bytes in one act without a word.
struct Counting<'a> {
    gate: &'a dyn CoreCalls,
    staged: RefCell<Vec<BlobHash>>,
}

impl CoreCalls for Counting<'_> {
    fn stage_blob(&self, bytes: &[u8]) -> Result<BlobHash, Refusal> {
        let hash = self.gate.stage_blob(bytes)?;
        self.staged.borrow_mut().push(hash);
        Ok(hash)
    }
    fn read_blob(
        &self,
        view: &dyn View,
        row: &RowKey,
        hash: &BlobHash,
        range: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        self.gate.read_blob(view, row, hash, range)
    }
    fn memory(&self) -> &dyn MemoryCalls {
        self.gate.memory()
    }
    fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall {
        self.gate.call_verb(verb, input)
    }
    fn call_port(
        &self,
        call: &PortCall,
        request: &[u8],
        bound: Option<&BoundEnvelope>,
    ) -> PortAnswer {
        self.gate.call_port(call, request, bound)
    }
    fn fill_outcome(&self, call: &PortCall) -> Option<PortAnswer> {
        self.gate.fill_outcome(call)
    }
}

/// A save with the tree of the new version: the entries given, or those of a stored version.
#[derive(Serialize, Deserialize)]
struct Keep {
    save: SaveArgs,
    from: Option<Kept>,
    entries: Vec<Entry>,
    edits: Vec<Edit>,
}

/// What the save answers. The version's row will keep the index; here the test does.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Kept {
    made: VersionRef,
    index: BlockIndex,
    staged: Vec<BlobHash>,
}

/// The pack's own body, whose save also keeps a tree with the version it makes, and whose get reads
/// that tree back.
struct KeepsTrees(AgentDefinitionsBody);

impl CompiledBody for KeepsTrees {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let frame: ActInput = decode(input);
        let bytes = |args: &SaveArgs| postcard::to_allocvec(args).expect("plain data");
        if *name == verbs::GET {
            let kept: Kept = decode(&frame.args);
            let entries = kept.index.hydrate(core, view, &form_key(&kept.made))?;
            let output = postcard::to_allocvec(&entries).expect("plain data");
            return Ok(Answer {
                output,
                ..Answer::default()
            });
        }
        assert_eq!(*name, verbs::SAVE);
        let keep: Keep = decode(&frame.args);
        let counting = Counting {
            gate: core,
            staged: RefCell::default(),
        };
        let entries = match &keep.from {
            Some(from) => from.index.hydrate(&counting, view, &form_key(&from.made))?,
            None => keep.entries,
        };
        let tree = keep.save.fields.fork_tree(Some(entries), keep.edits)?;
        let staged = tree.stage(&counting)?;
        let args = bytes(&keep.save);
        let own = ActInput { args, ..frame }.encode();
        let answer = self.0.call(name, cx, view, &own, core)?;
        let made = decode::<Saved>(&answer.output).made;
        let kept = Kept {
            made,
            index: staged.index().clone(),
            staged: counting.staged.into_inner(),
        };
        Ok(Answer {
            output: postcard::to_allocvec(&kept).expect("plain data"),
            batch: staged.attach(answer.batch, &form_key(&made)),
            ..answer
        })
    }

    fn hook(
        &self,
        hook: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.0.hook(hook, cx, view, point)
    }
}

fn place() -> Place {
    Place::whole_world(Id::of(Purpose::new("agentdef.blocks_test"), &[b"workshop"]))
}

/// The tree of a version, read back from its row's large bytes and rendered by the same builder.
fn read(v: &mut Vault, kept: &Kept) -> Tree {
    tree(v.owner(verbs::GET, kept, place()), vec![])
}

#[test]
fn a_version_stages_each_live_text_once_and_reads_it_back_by_its_own_row() {
    let mut v = Vault::open(Build::default().with_pack(declaration(), KeepsTrees(body())));
    v.install(&declaration());
    // An empty text is a text of the pool like any other.
    let blank = block("blank", Some("work"), "c", "");
    let entries = [working_prompt(), vec![blank]].concat();
    let mut keep = Keep {
        save: SaveArgs {
            definition: None,
            after: None,
            fields: old("the old text"),
        },
        from: None,
        entries: entries.clone(),
        edits: vec![],
    };
    let first: Kept = v.owner(verbs::SAVE, &keep, place());
    let was = tree(entries.clone(), vec![]);

    // The next version starts from the first as it is stored, and is edited.
    keep.save.definition = Some(first.made.definition);
    keep.save.after = Some(first.made.version);
    keep.from = Some(first.clone());
    keep.entries = vec![];
    keep.edits = the_edits();
    let second: Kept = v.owner(verbs::SAVE, &keep, place());
    let is = tree(entries, the_edits());
    assert_ne!(first.made, second.made);

    for (kept, tree) in [(&first, &was), (&second, &is)] {
        // Each distinct live text is staged once, those the version before keeps as well.
        let live: Vec<BlobHash> = tree.texts.keys().map(|hash| BlobHash(hash.0)).collect();
        assert_eq!(kept.staged, live);
        assert_eq!(kept.index.entries, tree.entries);
        let lengths: Vec<_> = kept
            .index
            .texts
            .iter()
            .map(|text| (text.blob, text.len))
            .collect();
        let texts = tree.texts.values().map(|text| text.len() as u64);
        assert_eq!(lengths, live.into_iter().zip(texts).collect::<Vec<_>>());
        // The index is plain data for a row's body.
        let stored = form::encode(&kept.index).expect("it has a stored form");
        assert_eq!(form::decode::<BlockIndex>(&stored).unwrap(), kept.index);
        assert_eq!(&read(&mut v, kept), tree);
    }

    // No row holds a text; two versions that use one text keep it once, under their form rows.
    let every: BTreeSet<&str> = [&was, &is]
        .iter()
        .flat_map(|t| t.texts.values())
        .map(|t| t.as_str())
        .collect();
    for text in every.into_iter().filter(|text| !text.is_empty()) {
        assert_eq!(
            v.tables_holding(text.as_bytes()),
            Vec::<String>::new(),
            "{text}"
        );
        let kept_in = v.large_bytes_holding(text.as_bytes());
        assert_eq!(kept_in.len(), 1, "{text}: {kept_in:?}");
        assert!(
            kept_in[0].starts_with("agentdef.form ("),
            "{text}: {kept_in:?}"
        );
    }

    // A version's texts go with it, and only those no other version uses.
    v.reopen();
    v.erase(&version_key(&second.made), place());
    let gone = refused(v.owner_answer(verbs::GET, &second, place()));
    assert_eq!(gone.word.as_str(), "gate.no_such_large_bytes");
    assert_eq!(read(&mut v, &first), was);
    assert!(v.large_bytes_holding(BY_DATE.as_bytes()).is_empty());
    assert_eq!(v.large_bytes_holding(TWICE.as_bytes()).len(), 1);
}
