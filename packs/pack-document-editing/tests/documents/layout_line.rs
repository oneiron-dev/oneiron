//! Text, layout and immutable cuts through the Gate.

use super::*;
use Block::{New, Of, Root};
use core_pack_api::FormWalker;
use core_pack_api::document::DocumentSelector;
use core_pack_api::layout::{CellValue, ContainerId, DocumentCut};
use core_pack_api::rows::scope::Moment;
use pages::{CLOSED_TREE, DECK, SHEET, TREE};
use serde::{Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;

const LONG: &str = "the heron stood in the shallows; ";

fn read(
    vault: &mut Vault,
    who: Option<KeyHandle>,
    document: impl Into<DocumentSelector>,
    at: Option<&DocumentCut>,
) -> LayoutSeen {
    let args = ReadArgs::Layout {
        document: document.into(),
        at: at.and_then(|at| at.layout.clone()),
        text_at: at.map(|at| at.text.clone()),
    };
    match vault.done_by(who, verbs::READ, &args, home()) {
        DocumentSeen::Layout(seen) => seen,
        other => panic!("a layout read answers a layout: {other:?}"),
    }
}

fn current(v: &mut Vault, doc: impl Into<DocumentSelector>) -> LayoutSeen {
    read(v, None, doc, None)
}

fn block_text(layout: &LayoutSeen, id: ContainerId) -> &str {
    let block = layout.blocks.iter().find(|b| b.block == id);
    &block.expect("a visible block").text
}

fn words(seen: &LayoutSeen) -> Vec<&str> {
    let children = &seen.blocks[0].children;
    children.iter().map(|id| block_text(seen, *id)).collect()
}

fn changes(document: DocumentId, changes: Vec<LayoutEdit>) -> EditCall {
    let plain = EditArgs {
        document,
        edits: vec![],
        sources: vec![],
    };
    let layout = Some(EditLayout::Changes {
        at: None,
        text_at: None,
        changes,
    });
    EditCall { plain, layout }
}

fn save(
    v: &mut Vault,
    who: Option<KeyHandle>,
    doc: DocumentId,
    edits: impl Into<Vec<LayoutEdit>>,
) -> EditedLayout {
    let args = changes(doc, edits.into());
    let answer: EditAnswer = v.done_by(who, verbs::EDIT, &args, home());
    answer.layout.expect("an edit of the layout")
}

fn add_block(v: &mut Vault, doc: DocumentId, text: &str) -> ContainerId {
    save(v, None, doc, add(0, None, text)).made[0].unwrap()
}

fn add(n: u32, after: Option<Block>, text: &str) -> [LayoutEdit; 2] {
    [
        LayoutEdit::Insert { under: Root, after },
        write(New(n), text),
    ]
}

fn two_blocks() -> Vec<LayoutEdit> {
    [add(0, None, "one"), add(2, Some(New(0)), "two")].concat()
}

fn write(block: Block, text: &str) -> LayoutEdit {
    LayoutEdit::Write {
        block,
        text: text.into(),
    }
}

fn move_to_root(id: ContainerId) -> LayoutEdit {
    LayoutEdit::Move {
        block: Of(id),
        under: Root,
        after: None,
    }
}

fn remove(id: ContainerId) -> LayoutEdit {
    LayoutEdit::Remove { block: Of(id) }
}

fn set(parent: ContainerId, name: &str, value: Option<CellValue>) -> LayoutEdit {
    LayoutEdit::Set {
        block: Of(parent),
        name: name.into(),
        value,
    }
}

fn set_map(block: ContainerId, name: &str) -> LayoutEdit {
    set(block, name, Some(CellValue::Map))
}

fn page_with_a_block(v: &mut Vault, kind: Name) -> (DocumentId, ContainerId) {
    let doc = pages::write(v, kind.clone(), "heron", TEXT);
    let block = if kind == SHEET {
        ContainerId::root(doc.entity)
    } else {
        add_block(v, doc, "a block")
    };
    (doc, block)
}

fn fork_at(head: DocumentId, at: Option<&DocumentCut>) -> ForkCall {
    let mut plain = fork_args(head, None, None);
    plain.at = at.map(|v| v.text.clone());
    let layout = Some(ForkLayout {
        at: at.and_then(|v| v.layout.clone()),
    });
    ForkCall { plain, layout }
}

fn fork(v: &mut Vault, who: Option<KeyHandle>, head: DocumentId) -> (DocumentId, DocumentCut) {
    let open = fork_at(head, None);
    let opened: ForkAnswer = v.done_by(who, verbs::FORK, &open, home());
    let base = DocumentCut {
        text: opened.plain.base,
        layout: opened.layout.map(|l| l.base),
    };
    (opened.plain.fork, base)
}

#[test]
fn confirmed_cut_merges_only_the_reviewed_fork_and_preserves_prior_pins() {
    let (mut v, head) = heron(TREE);
    let member = Some(member_key(&mut v));
    let preset = DocumentSelector::Preset {
        kind: TREE,
        origin: pages::origin("heron"),
    };
    let empty = current(&mut v, preset);
    assert_eq!((empty.document, words(&empty).len()), (head, 0));

    let (first, base) = fork(&mut v, member, head);
    assert_eq!(base, empty.at, "the empty tree is a base like any other");
    let saved = save(&mut v, member, first, two_blocks());
    let on_fork = read(&mut v, member, first, None);
    assert_eq!(words(&on_fork), ["one", "two"]);
    assert_eq!(on_fork.base, Some(base));
    assert_eq!(saved.made[0], Some(on_fork.blocks[0].children[0]));
    assert_eq!(current(&mut v, head), empty, "nothing of it is on the head");
    let moved = accept_fork(&mut v, first, AcceptHow::Merge);
    assert_eq!(moved.forks[0].state, ForkState::Merged);
    let pin = current(&mut v, head);
    assert_eq!(words(&pin), ["one", "two"]);
    let [one, two] = pin.blocks[0].children[..] else {
        panic!("two blocks: {pin:?}")
    };

    let (second, _) = fork(&mut v, member, head);
    save(&mut v, member, second, [write(Of(one), "one, on the fork")]);
    save(&mut v, None, head, [write(Of(two), "two, on the head")]);
    let ours = current(&mut v, head);
    let theirs = current(&mut v, second);
    assert_eq!(words(&ours), ["one", "two, on the head"]);
    assert_eq!(words(&theirs), ["one, on the fork", "two"]);

    let agent = asking_agent(&mut v);
    let exact = AcceptArgs::ForkAt {
        fork: second,
        how: AcceptHow::Merge,
        at: theirs.at.clone(),
    };
    held_accept(&mut v, agent, &exact);
    save(&mut v, member, second, [write(Of(one), "written since")]);
    let ran = v.confirm_the_one_open_ask();
    let ran = ran.iter().filter(|receipt| receipt.verb == verbs::ACCEPT);
    assert_eq!(ran.filter(|r| r.end == ReceiptEnd::Applied).count(), 1);
    let both = current(&mut v, head);
    assert_eq!(words(&both), ["one, on the fork", "two, on the head"]);
    for (line, seen) in [
        (head, &empty),
        (head, &pin),
        (head, &ours),
        (second, &theirs),
    ] {
        assert_eq!(&read(&mut v, None, line, Some(&seen.at)), seen, "a pin");
    }
}

#[test]
fn two_machines_splice_one_long_block_and_both_read_both_words() {
    let (mut first, head) = heron(TREE);
    let member = Some(member_key(&mut first));
    let long = LONG.repeat(200);
    let block = add_block(&mut first, head, &long);
    let mut second = first.pair_a_second_machine();
    first.give_a_full_copy(&mut second);
    let near = long.replacen("heron", "grey heron", 1);
    let far = format!("{long}and flew");
    save(&mut first, None, head, [write(Of(block), &near)]);
    save(&mut second, member, head, [write(Of(block), &far)]);
    first.exchange_with(&mut second);
    let both = format!("{near}and flew");
    let here = current(&mut first, head);
    let there = read(&mut second, member, head, None);
    assert_eq!(words(&here), [both.as_str()]);
    assert_eq!(here, there, "one document on both machines");
}

#[test]
fn switch_requires_the_layout_base_and_frozen_cuts_survive_edits() {
    let mut v = vault();
    let (head, block) = page_with_a_block(&mut v, TREE);
    let (stale, _) = fork(&mut v, None, head);
    save(&mut v, None, head, [write(Of(block), "one more")]);
    let how = AcceptHow::Switch;
    let switch = AcceptArgs::Fork { fork: stale, how };
    let refusal = refused(v.owner_answer(verbs::ACCEPT, &switch, home()));
    assert_eq!(
        refusal.word.as_str(),
        "documents.base_moved",
        "only the layout moved"
    );

    let (fork, _) = fork(&mut v, None, head);
    save(&mut v, None, fork, [write(Of(block), "switched")]);
    let settled = accept_fork(&mut v, fork, how);
    assert_eq!(settled.forks[0].state, ForkState::Switched);
    let live = current(&mut v, head);
    assert_eq!((words(&live), live.frozen), (vec!["switched"], false));

    let kept: DocumentCut = v.owner(pages::KEEP, &(head, &live.at), home());
    let frozen = read(&mut v, None, head, Some(&kept));
    assert!(frozen.frozen);
    save(&mut v, None, head, [write(Of(block), "edited after")]);
    let live = current(&mut v, head);
    assert_eq!((words(&live), live.frozen), (vec!["edited after"], false));
    assert_eq!(read(&mut v, None, head, Some(&kept)), frozen);
}

#[test]
fn undo_restores_both_text_and_layout_for_accept_and_edit() {
    let (mut v, head) = heron(TREE);
    save(&mut v, None, head, two_blocks());
    let before = current(&mut v, head);
    let [one, two] = before.blocks[0].children[..] else {
        panic!("two blocks: {before:?}")
    };
    let (fork, _) = fork(&mut v, None, head);
    let edits = vec![
        move_to_root(two),
        remove(one),
        set(two, "state", Some(CellValue::Value("read".into()))),
    ];
    let mut call = changes(fork, edits);
    call.plain = edit(&mut v, None, fork, AT_DUSK);
    let saved: EditAnswer = v.owner(verbs::EDIT, &call, home());
    assert_eq!(saved.plain.said_new, [true]);
    assert_eq!(super::read(&mut v, fork).text, DUSK);
    let settled = accept_fork(&mut v, fork, AcceptHow::Merge);
    let accepted = current(&mut v, head);
    assert_eq!(words(&accepted), ["two"]);

    let as_before = |vault: &mut Vault, line: DocumentId| {
        let now = current(vault, line);
        assert_eq!(words(&now), ["one", "two"]);
        let blocks = &now.blocks[0].children;
        assert!(
            blocks[0] != one && blocks[1] == two,
            "a new id for the one that was gone"
        );
        assert!(now.blocks.iter().all(|block| block.cells.is_empty()));
        assert_eq!(super::read(vault, line).text, TEXT);
    };
    let layout = saved.layout.expect("its layout part");
    let cut = |text: Version, layout: Version| DocumentCut {
        text,
        layout: Some(layout),
    };
    let undo = undo_args(head, &settled);
    let undone: Settled = v.owner(verbs::UNDO_ACCEPT, &undo, home());
    as_before(&mut v, head);
    assert_eq!(undone.head, Some(current(&mut v, head).at.text));
    assert_eq!(
        read(&mut v, None, head, Some(&accepted.at)),
        accepted,
        "the accepted version is there"
    );

    // The save's own answer takes it back on a line where it stands alone: a fork of the accepted version.
    let opened: ForkAnswer = v.owner(verbs::FORK, &fork_at(head, Some(&accepted.at)), home());
    let line = opened.plain.fork;
    let mut back = changes(line, vec![]);
    back.layout = Some(EditLayout::TakeBack {
        before: cut(saved.plain.before, layout.before),
        after: cut(saved.plain.after, layout.after),
    });
    let _: EditAnswer = v.owner(verbs::EDIT, &back, home());
    as_before(&mut v, line);
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(24))]
    #[test]
    fn recreating_a_cell_preserves_a_shared_unicode_suffix(
        tail in "[a-z日é🧭]{1,7}", before in "[a-z日é🧭]{0,5}", after in "[a-z日é🧭]{0,5}",
        by_id in proptest::bool::ANY, replaced in proptest::bool::ANY,
    ) {
        let mut v = vault();
        let (old, new) = (before + &tail, after + &tail);
        for (kind, old_inner, new_inner) in [
            (SHEET, "two", "two"),
            (DECK, "two", "one two"),
            (TREE, "old", "new"),
        ] {
            let (doc, block) = page_with_a_block(&mut v, kind);
            let outer = ContainerId::named(block, "cell");
            let inner = ContainerId::named(outer, "note");
            let map = || set_map(block, "cell");
            let nested = || set_map(outer, "note");
            let original = [map(), nested(), write(Of(outer), &old), write(Of(inner), old_inner)];
            save(&mut v, None, doc, original);
            let clear = set(block, "cell", replaced.then(|| CellValue::Value("plain".into())));
            let target = if by_id { Of(outer) } else { New(1) };
            let edits = [clear, map(), nested(), write(target, &new), write(New(2), new_inner)];
            save(&mut v, None, doc, edits);
            let outer_state = current(&mut v, doc);
            proptest::prop_assert_eq!(block_text(&outer_state, outer), new.as_str());
            let inner_state = current(&mut v, doc);
            proptest::prop_assert_eq!(block_text(&inner_state, inner), new_inner);
        }
    }
}

#[test]
fn last_write_wins_even_across_aliases_and_map_recreation() {
    let mut v = vault();
    let (doc, block) = page_with_a_block(&mut v, TREE);
    let note = ContainerId::named(block, "note");
    let cell = Of(note);
    let clear = || set(block, "note", None);
    let map = || set_map(block, "note");
    save(&mut v, None, doc, [map(), write(cell, "two")]);
    for (edits, left) in [
        (vec![map(), write(New(0), "one two")], "one two"),
        (
            vec![map(), write(New(0), "first"), write(cell, "two")],
            "two",
        ),
        (
            vec![write(cell, "first"), clear(), map(), write(New(2), "old")],
            "old",
        ),
        (
            vec![
                map(),
                write(New(0), "first"),
                clear(),
                map(),
                write(cell, "new"),
            ],
            "new",
        ),
    ] {
        save(&mut v, None, doc, edits);
        assert_eq!(block_text(&current(&mut v, doc), note), left);
    }
}

#[test]
fn removing_a_tree_rejects_descendant_writes_but_spares_moved_children_and_map_cells() {
    let mut v = vault();
    let (doc, block) = page_with_a_block(&mut v, TREE);
    let note = ContainerId::named(block, "note");
    let insert = LayoutEdit::Insert {
        under: Of(block),
        after: None,
    };
    let edits = [
        insert,
        write(New(0), "two"),
        set_map(block, "note"),
        write(Of(note), "old"),
    ];
    let saved = save(&mut v, None, doc, edits);
    let inside = saved.made[0].unwrap();
    let before = current(&mut v, doc);
    for (gone, held) in [(block, "a block"), (inside, "two")] {
        let edit = changes(doc, vec![remove(block), write(Of(gone), held)]);
        let err = refused(v.owner_answer(verbs::EDIT, &edit, home()));
        assert_eq!(err.word.as_str(), "memory.not_shown");
        assert_eq!(current(&mut v, doc), before);
    }
    let update = [remove(note), write(Of(note), "an old note")];
    save(&mut v, None, doc, update);
    assert_eq!(block_text(&current(&mut v, doc), note), "an old note");
    let rescue = [
        move_to_root(inside),
        remove(block),
        write(Of(inside), "one two"),
    ];
    save(&mut v, None, doc, rescue);
    assert_eq!(block_text(&current(&mut v, doc), inside), "one two");
}

#[test]
fn a_closed_layout_is_readable_but_admits_no_edit_or_fork() {
    let (mut v, head) = heron(CLOSED_TREE);
    let before = current(&mut v, head);
    let edit = changes(head, add(0, None, "one").into());
    for answer in [
        v.owner_answer(verbs::EDIT, &edit, home()),
        v.owner_answer(verbs::FORK, &fork_at(head, None), home()),
    ] {
        assert_eq!(refused(answer).word.as_str(), "memory.wrong_shape");
    }
    assert_eq!(current(&mut v, head), before);
}

#[test]
fn erase_removes_blocks_from_every_line_and_version() {
    let (mut v, head) = heron(TREE);
    let block = add_block(&mut v, head, "OLD-MARKER");
    let at = current(&mut v, head).at;
    let _: DocumentCut = v.owner(pages::KEEP, &(head, &at), home());
    let (fork, _) = fork(&mut v, None, head);
    for (doc, marker) in [(fork, "FORK-MARKER"), (head, "HEAD-MARKER")] {
        let text = format!("OLD-MARKER and {marker}");
        save(&mut v, None, doc, [write(Of(block), &text)]);
    }
    let markers: [&[u8]; 3] = [b"OLD-MARKER", b"FORK-MARKER", b"HEAD-MARKER"];
    for marker in markers {
        assert!(!v.tables_holding(marker).is_empty());
    }
    v.reopen();
    let id = head.entity.id();
    v.erase(&entity_key(head.entity), home());
    assert!(
        !v.stored_rows()
            .iter()
            .any(|(key, row)| key.table.as_str() == "memory.document"
                && key.key.starts_with(&id.to_stored())
                && !row.body.is_empty())
    );
    for marker in markers {
        assert!(v.tables_holding(marker).is_empty());
    }
}

struct AsWalked(BTreeMap<Name, Vec<Vec<u8>>>);

impl FormWalker for AsWalked {
    fn form<T: Serialize + DeserializeOwned + 'static>(&mut self, name: Name) {
        for bytes in self.0.remove(&name).into_iter().flatten() {
            let (form, past) = postcard::take_from_bytes::<T>(&bytes).expect("walked form");
            assert!(past.is_empty(), "{name}");
            assert_eq!(postcard::to_allocvec(&form).unwrap(), bytes, "{name}");
            let json = serde_json::to_value(&form).unwrap();
            let named: T = serde_json::from_value(json).unwrap();
            assert_eq!(postcard::to_allocvec(&named).unwrap(), bytes, "{name}");
        }
    }

    fn bytes(&mut self, _name: Name) {}
}

fn bytes(form: &impl Serialize) -> Vec<u8> {
    postcard::to_allocvec(form).expect("plain data")
}

fn beside<P, F>(plain: &P, with_layout: &F) -> Vec<Vec<u8>>
where
    P: Serialize + Clone,
    F: From<P> + Serialize + DeserializeOwned + PartialEq + std::fmt::Debug,
{
    let alone = F::from((*plain).clone());
    let legacy = bytes(plain);
    assert_eq!(bytes(&alone), legacy);
    assert_eq!(
        serde_json::to_value(&alone).unwrap(),
        serde_json::to_value(plain).unwrap()
    );
    let mut past = legacy;
    past.push(7);
    assert!(postcard::from_bytes::<F>(&past).is_err());
    [&alone, with_layout]
        .map(|form| {
            let encoded = bytes(form);
            let (decoded, rest) = postcard::take_from_bytes::<F>(&encoded).unwrap();
            assert!(rest.is_empty());
            assert_eq!(&decoded, form);
            let named = serde_json::to_value(form).unwrap();
            assert_eq!(&serde_json::from_value::<F>(named).unwrap(), form);
            encoded
        })
        .into()
}

#[test]
fn plain_bytes_and_json_remain_compatible_with_the_walked_layout_forms() {
    let (mut v, document) = heron(TREE);
    let entity = document.entity;
    let ask = fork_at(document, None);
    let opened: ForkAnswer = v.owner(verbs::FORK, &ask, home());
    let fork = opened.plain.fork;
    let mut edit = changes(fork, add(0, None, "one").into());
    edit.plain = super::edit(&mut v, None, fork, AT_DUSK);
    let edited: EditAnswer = v.owner(verbs::EDIT, &edit, home());
    let how = AcceptHow::Merge;
    let at = current(&mut v, fork).at;
    let exact = AcceptArgs::ForkAt { fork, how, at };
    let settled: SettleAnswer = v.owner(verbs::ACCEPT, &exact, home());
    assert!(edited.layout.is_some() && opened.layout.is_some() && settled.layout.is_some());
    let proposal = opened.plain.proposal;
    let mut edits = beside(&edit.plain, &edit);
    let mut forks = beside(&ask.plain, &ask);
    let replace = vec![Replace {
        quote: "ten".into(),
        text: "nine".into(),
    }];
    let edit = EditOf::File(EditFile {
        file: shipped_file(),
        replace,
        sources: vec![],
    });
    edits.push(bytes(&edit));
    forks.push(bytes(&shipped_fork(None, Some("mine"))));
    let mut both = serde_json::to_value(&edit).unwrap();
    both["document"] = serde_json::to_value(document).unwrap();
    assert!(serde_json::from_value::<EditOf>(both).is_err());
    assert!(serde_json::from_value::<ForkOf>(serde_json::json!({"reason":"mine"})).is_err());
    let trailing = |mut args: Vec<u8>| {
        args.push(0);
        args
    };
    for (verb, args) in [
        (verbs::EDIT, trailing(bytes(&edit))),
        (verbs::ACCEPT, trailing(bytes(&exact))),
        (verbs::REJECT, vec![]),
    ] {
        let input = core_pack_api::ActInput {
            args,
            ..Default::default()
        };
        let why = refused(v.owner_frame(verb, input, home()));
        assert_eq!(why.word, pack_document_editing::words::INPUT_UNREADABLE);
    }
    let accepts = [
        AcceptArgs::Fork { fork, how },
        AcceptArgs::Proposal {
            entity,
            proposal,
            how,
            each: vec![],
        },
        exact,
    ]
    .map(|form| bytes(&form));
    assert_eq!(accepts.each_ref().map(|form| form[0]), [0, 1, 2]);
    let reads = [
        ReadArgs::Text { document, at: None },
        ReadArgs::ForkAgainstHead { fork },
        ReadArgs::Tree {
            entity,
            archived: false,
        },
        ReadArgs::Layout {
            document: document.into(),
            at: None,
            text_at: None,
        },
    ]
    .map(|form| bytes(&form));
    assert_eq!(reads.each_ref().map(|form| form[0]), [0, 1, 2, 3]);

    let mut walked = AsWalked(BTreeMap::from([
        (names::EDIT_ARGS, edits),
        (names::EDITED, beside(&edited.plain, &edited)),
        (names::FORK_ARGS, forks),
        (names::FORKED, beside(&opened.plain, &opened)),
        (names::SETTLED, beside(&settled.plain, &settled)),
        (names::ACCEPT_ARGS, accepts.into()),
        (names::READ_ARGS, reads.into()),
    ]));
    pack_document_editing::forms(&mut walked);
    assert!(walked.0.is_empty(), "{:?}", walked.0.keys());

    let row = ForkRow {
        fork,
        base: Version::default(),
        proposal,
        opener: Holder::person(entity.id()),
        rewrite: false,
        state: ForkState::Open,
        opened_at: Moment(0),
        reopened: None,
        layout_base: None,
    };
    let old = serde_json::to_value(&row).unwrap();
    assert!(old.get("layout_base").is_none());
    assert_eq!(serde_json::from_value::<ForkRow>(old).unwrap(), row);
}
