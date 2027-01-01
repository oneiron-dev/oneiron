//! Text, layout and immutable cuts through the Gate.

use super::{TEXT, pages, vault};

use core_gate::{CallAnswer, ReceiptEnd};
use core_grant::Reach;
use core_pack_api::FormWalker;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::document::{DocumentId, DocumentSelector, Version};
use core_pack_api::layout::{CellValue, ContainerId, DocumentCut};
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use pack_document_editing::forms::{
    Block::{New, Of, Root},
    *,
};
use pack_document_editing::verbs;
use pages::{CLOSED_TREE, DECK, SHEET, TREE, home};
use proofs_host::{LetIn, Vault, refused};
use serde::{Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;

const LONG: &str = "the heron stood in the shallows; ";

fn page(v: &mut Vault, kind: Name) -> DocumentId {
    pages::write(v, kind, "heron", TEXT, vec![])
}

fn by<T: Serialize, O: DeserializeOwned>(
    v: &mut Vault,
    who: Option<&LetIn>,
    verb: Name,
    args: &T,
) -> O {
    v.done_by(who.map(|p| p.key), verb, args, home())
}

fn read(
    vault: &mut Vault,
    who: Option<&LetIn>,
    document: impl Into<DocumentSelector>,
    at: Option<&DocumentCut>,
) -> LayoutSeen {
    let args = ReadArgs::Layout {
        document: document.into(),
        at: at.and_then(|at| at.layout.clone()),
        text_at: at.map(|at| at.text.clone()),
    };
    match by(vault, who, verbs::READ, &args) {
        DocumentSeen::Layout(seen) => seen,
        other => panic!("a layout read answers a layout: {other:?}"),
    }
}

/// The text of each block under the root, in order.
fn words(seen: &LayoutSeen) -> Vec<&str> {
    let of = |block: &ContainerId| {
        let held = seen.blocks.iter().find(|held| held.block == *block);
        held.expect("a child is a block").text.as_str()
    };
    seen.blocks[0].children.iter().map(of).collect()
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
    who: Option<&LetIn>,
    doc: DocumentId,
    edits: impl Into<Vec<LayoutEdit>>,
) -> EditAnswer {
    by(v, who, verbs::EDIT, &changes(doc, edits.into()))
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
    let doc = page(v, kind.clone());
    let block = if kind == SHEET {
        ContainerId::root(doc.entity)
    } else {
        save(v, None, doc, add(0, None, "a block"))
            .layout
            .unwrap()
            .made[0]
            .unwrap()
    };
    (doc, block)
}

fn text_of(v: &mut Vault, doc: DocumentId, block: ContainerId) -> String {
    read(v, None, doc, None)
        .blocks
        .into_iter()
        .find(|b| b.block == block)
        .unwrap()
        .text
}

fn fork_at(head: DocumentId, at: Option<&DocumentCut>) -> ForkCall {
    let plain = ForkArgs {
        entity: head.entity,
        at: at.map(|v| v.text.clone()),
        proposal: None,
        reason: None,
    };
    let layout = Some(ForkLayout {
        at: at.and_then(|v| v.layout.clone()),
    });
    ForkCall { plain, layout }
}

fn fork(v: &mut Vault, who: Option<&LetIn>, head: DocumentId) -> (DocumentId, DocumentCut) {
    let opened: ForkAnswer = by(v, who, verbs::FORK, &fork_at(head, None));
    let base = DocumentCut {
        text: opened.plain.base,
        layout: opened.layout.map(|l| l.base),
    };
    (opened.plain.fork, base)
}

fn accept(v: &mut Vault, fork: DocumentId, how: AcceptHow) -> Settled {
    v.owner(verbs::ACCEPT, &AcceptArgs::Fork { fork, how }, home())
}

#[test]
fn confirmed_cut_merges_only_the_reviewed_fork_and_preserves_prior_pins() {
    let mut v = vault();
    let head = page(&mut v, TREE);
    let member = v.let_in("a member", Some(home()));
    let preset = DocumentSelector::Preset {
        kind: TREE,
        origin: pages::origin("heron"),
    };
    let empty = read(&mut v, None, preset, None);
    assert_eq!((empty.document, words(&empty).len()), (head, 0));

    let (first, base) = fork(&mut v, Some(&member), head);
    assert_eq!(base, empty.at, "the empty tree is a base like any other");
    let two = two_blocks();
    let saved = save(&mut v, Some(&member), first, two);
    let on_fork = read(&mut v, Some(&member), first, None);
    assert_eq!(words(&on_fork), ["one", "two"]);
    assert_eq!(on_fork.base, Some(base));
    let made = saved.layout.expect("its layout part").made;
    assert_eq!(made[0], Some(on_fork.blocks[0].children[0]));
    assert_eq!(
        read(&mut v, None, head, None),
        empty,
        "nothing of it is on the head"
    );
    let moved = accept(&mut v, first, AcceptHow::Merge);
    assert_eq!(moved.forks[0].state, ForkState::Merged);
    let pin = read(&mut v, None, head, None);
    assert_eq!(words(&pin), ["one", "two"]);
    let [one, two] = pin.blocks[0].children[..] else {
        panic!("two blocks: {pin:?}")
    };

    let (second, _) = fork(&mut v, Some(&member), head);
    save(
        &mut v,
        Some(&member),
        second,
        vec![write(Of(one), "one, on the fork")],
    );
    save(&mut v, None, head, vec![write(Of(two), "two, on the head")]);
    let ours = read(&mut v, None, head, None);
    let theirs = read(&mut v, None, second, None);
    assert_eq!(words(&ours), ["one", "two, on the head"]);
    assert_eq!(words(&theirs), ["one, on the fork", "two"]);

    // The vault's agents act only where a machine is named for them, and this one is named nowhere: its accept asks.
    v.agents_act_only_where_named();
    let agent = v.let_in_agent("an agent of the studio", Some(home()));

    v.give(
        Holder::person(agent.person),
        None,
        &[verbs::ACCEPT],
        Reach::At(home()),
    );
    let exact = AcceptArgs::ForkAt {
        fork: second,
        how: AcceptHow::Merge,
        at: theirs.at.clone(),
    };
    let held = v.call_as(&agent.key, verbs::ACCEPT, &exact, home());
    assert!(
        matches!(held, CallAnswer::Held { .. }),
        "Check-in asks: {held:?}"
    );
    save(
        &mut v,
        Some(&member),
        second,
        vec![write(Of(one), "written since")],
    );
    let ran = v.confirm_the_one_open_ask();
    let ran = ran.iter().filter(|receipt| receipt.verb == verbs::ACCEPT);
    assert_eq!(ran.filter(|r| r.end == ReceiptEnd::Applied).count(), 1);
    let both = read(&mut v, None, head, None);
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
    let mut first = vault();
    let head = page(&mut first, TREE);
    let member = first.let_in("a member", Some(home()));
    let long = LONG.repeat(200);
    save(&mut first, None, head, add(0, None, &long));
    let block = read(&mut first, None, head, None).blocks[0].children[0];
    let mut second = first.pair_a_second_machine();
    first.give_a_full_copy(&mut second);
    let near = long.replacen("heron", "grey heron", 1);
    let far = format!("{long}and flew");
    save(&mut first, None, head, vec![write(Of(block), &near)]);
    save(
        &mut second,
        Some(&member),
        head,
        vec![write(Of(block), &far)],
    );
    first.exchange_with(&mut second);
    let both = format!("{near}and flew");
    let here = read(&mut first, None, head, None);
    let there = read(&mut second, Some(&member), head, None);
    assert_eq!(words(&here), [both.as_str()]);
    assert_eq!(here, there, "one document on both machines");
}

#[test]
fn switch_requires_the_layout_base_and_frozen_cuts_survive_edits() {
    let mut v = vault();
    let head = page(&mut v, TREE);
    save(&mut v, None, head, add(0, None, "one"));
    let block = read(&mut v, None, head, None).blocks[0].children[0];
    let (stale, _) = fork(&mut v, None, head);
    save(&mut v, None, head, vec![write(Of(block), "one more")]);
    let how = AcceptHow::Switch;
    let switch = AcceptArgs::Fork { fork: stale, how };
    let refusal = refused(v.owner_answer(verbs::ACCEPT, &switch, home()));
    assert_eq!(
        refusal.word.as_str(),
        "documents.base_moved",
        "only the layout moved"
    );

    let (fork, _) = fork(&mut v, None, head);
    save(&mut v, None, fork, vec![write(Of(block), "switched")]);
    let settled = accept(&mut v, fork, how);
    assert_eq!(settled.forks[0].state, ForkState::Switched);
    let live = read(&mut v, None, head, None);
    assert_eq!((words(&live), live.frozen), (vec!["switched"], false));

    let kept: DocumentCut = v.owner(pages::KEEP, &(head, &live.at), home());
    let frozen = read(&mut v, None, head, Some(&kept));
    assert!(frozen.frozen);
    save(&mut v, None, head, vec![write(Of(block), "edited after")]);
    let live = read(&mut v, None, head, None);
    assert_eq!((words(&live), live.frozen), (vec!["edited after"], false));
    assert_eq!(read(&mut v, None, head, Some(&kept)), frozen);
}

#[test]
fn undo_restores_both_text_and_layout_for_accept_and_edit() {
    let mut v = vault();
    let head = page(&mut v, TREE);
    let two = two_blocks();
    save(&mut v, None, head, two);
    let before = read(&mut v, None, head, None);
    let [one, two] = before.blocks[0].children[..] else {
        panic!("two blocks: {before:?}")
    };
    let (fork, _) = fork(&mut v, None, head);
    let edits = vec![
        LayoutEdit::Move {
            block: Of(two),
            under: Root,
            after: None,
        },
        LayoutEdit::Remove { block: Of(one) },
        set(two, "state", Some(CellValue::Value("read".into()))),
    ];
    let mut call = changes(fork, edits);
    call.plain.edits = super::edit(
        &mut v,
        None,
        fork,
        Placement::ReplaceQuotedSpan,
        "dawn",
        "dusk",
    )
    .edits;
    let saved: EditAnswer = by(&mut v, None, verbs::EDIT, &call);
    assert_eq!(
        (saved.plain.said_new, super::read(&mut v, fork).text),
        (vec![true], TEXT.replace("dawn", "dusk"))
    );
    let settled = accept(&mut v, fork, AcceptHow::Merge);
    let accepted = read(&mut v, None, head, None);
    assert_eq!(words(&accepted), ["two"]);

    let as_before = |vault: &mut Vault, line: DocumentId| {
        let now = read(vault, None, line, None);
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
    let entity = head.entity;
    let head_move = settled.forks[0].head_move.expect("a merge names its move");
    let undo = UndoAcceptArgs { entity, head_move };
    let undone: Settled = by(&mut v, None, verbs::UNDO_ACCEPT, &undo);
    as_before(&mut v, head);
    assert_eq!(undone.head, Some(read(&mut v, None, head, None).at.text));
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
    let _: EditAnswer = by(&mut v, None, verbs::EDIT, &back);
    as_before(&mut v, line);
}

#[test]
fn recreating_a_map_drops_the_old_text_including_nested_cells() {
    let mut v = vault();
    for kind in [SHEET, DECK, TREE] {
        let (doc, block) = page_with_a_block(&mut v, kind);
        for (name, old, new) in [
            ("same", "two", "two"),
            ("longer", "two", "one two"),
            ("different", "old", "new"),
        ] {
            let outer = ContainerId::named(block, name);
            let inner = ContainerId::named(outer, "note");
            let create = || [set_map(block, name), set_map(outer, "note")];
            for gone in [None, Some(CellValue::Value("plain".into()))] {
                let [map, nested] = create();
                save(
                    &mut v,
                    None,
                    doc,
                    [map, nested, write(Of(outer), old), write(Of(inner), old)],
                );
                let [map, nested] = create();
                let target = if gone.is_none() { New(1) } else { Of(outer) };
                let drop = set(block, name, gone);
                save(
                    &mut v,
                    None,
                    doc,
                    [drop, map, nested, write(target, new), write(New(2), new)],
                );
                for cell in [outer, inner] {
                    assert_eq!(text_of(&mut v, doc, cell), new, "{name}");
                }
            }
        }
    }
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(24))]
    #[test]
    fn recreating_a_cell_preserves_a_shared_unicode_suffix(
        tail in "[a-z日é🧭]{1,7}", before in "[a-z日é🧭]{0,5}", after in "[a-z日é🧭]{0,5}",
        by_id in proptest::bool::ANY, replaced in proptest::bool::ANY,
    ) {
        let mut v = vault();
        let (doc, block) = page_with_a_block(&mut v, TREE);
        let cell = ContainerId::named(block, "cell");
        let (old, new) = (before + &tail, after + &tail);
        save(&mut v, None, doc, [set_map(block, "cell"), write(Of(cell), &old)]);
        let clear = set(block, "cell", replaced.then(|| CellValue::Value("plain".into())));
        let target = if by_id { Of(cell) } else { New(1) };
        save(&mut v, None, doc, [clear, set_map(block, "cell"), write(target, &new)]);
        proptest::prop_assert_eq!(text_of(&mut v, doc, cell), new);
    }
}

#[test]
fn last_write_wins_even_across_aliases_and_map_recreation() {
    let mut v = vault();
    let (doc, block) = page_with_a_block(&mut v, TREE);
    let cell = Of(ContainerId::named(block, "note"));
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
        assert_eq!(
            text_of(&mut v, doc, ContainerId::named(block, "note")),
            left
        );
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
    let inside = saved.layout.unwrap().made[0].unwrap();
    let before = read(&mut v, None, doc, None);
    let remove = |id| LayoutEdit::Remove { block: Of(id) };
    for (gone, held) in [(block, "a block"), (inside, "two")] {
        let edit = changes(doc, vec![remove(block), write(Of(gone), held)]);
        let err = refused(v.owner_answer(verbs::EDIT, &edit, home()));
        assert_eq!(err.word.as_str(), "memory.not_shown");
        assert_eq!(read(&mut v, None, doc, None), before);
    }
    save(
        &mut v,
        None,
        doc,
        [remove(note), write(Of(note), "an old note")],
    );
    assert_eq!(text_of(&mut v, doc, note), "an old note");
    let out = LayoutEdit::Move {
        block: Of(inside),
        under: Root,
        after: None,
    };
    save(
        &mut v,
        None,
        doc,
        [out, remove(block), write(Of(inside), "one two")],
    );
    assert_eq!(text_of(&mut v, doc, inside), "one two");
}

#[test]
fn a_closed_layout_is_readable_but_admits_no_edit_or_fork() {
    let mut v = vault();
    let head = page(&mut v, CLOSED_TREE);
    let before = read(&mut v, None, head, None);
    let edit = changes(head, add(0, None, "one").into());
    for answer in [
        v.owner_answer(verbs::EDIT, &edit, home()),
        v.owner_answer(verbs::FORK, &fork_at(head, None), home()),
    ] {
        assert_eq!(refused(answer).word.as_str(), "memory.wrong_shape");
    }
    assert_eq!(read(&mut v, None, head, None), before);
}

#[test]
fn erase_removes_blocks_from_every_line_and_version() {
    let mut v = vault();
    let head = page(&mut v, TREE);
    let saved = save(&mut v, None, head, add(0, None, "OLD-MARKER"));
    let block = saved.layout.unwrap().made[0].unwrap();
    let at = read(&mut v, None, head, None).at;
    let _: DocumentCut = v.owner(pages::KEEP, &(head, &at), home());
    let (fork, _) = fork(&mut v, None, head);
    for (doc, marker) in [(fork, "FORK-MARKER"), (head, "HEAD-MARKER")] {
        save(
            &mut v,
            None,
            doc,
            [write(Of(block), &format!("OLD-MARKER and {marker}"))],
        );
    }
    let markers: [&[u8]; 3] = [b"OLD-MARKER", b"FORK-MARKER", b"HEAD-MARKER"];
    for marker in markers {
        assert!(!v.tables_holding(marker).is_empty());
    }
    v.reopen();
    let id = head.entity.id();
    v.erase(&RowKey::by_id(TABLE_ENTITY, id), home());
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
    /// Every one of the name's reads as the type the pack walks under it, and is written again to the byte.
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

/// A form beside a layout part: alone it is the plain form to the byte and to the JSON field, each alternative reads
/// back as it was written, and a byte past the plain form that names no layout part is refused. The bytes of both.
fn beside<P, F>(plain: P, with_layout: F) -> Vec<Vec<u8>>
where
    P: Serialize + Clone,
    F: From<P> + Serialize + DeserializeOwned + PartialEq + std::fmt::Debug,
{
    let json = |form: &F| serde_json::to_value(form).expect("plain data");
    let alone = F::from(plain.clone());
    assert_eq!(bytes(&alone), bytes(&plain));
    let both = vec![bytes(&alone), bytes(&with_layout)];
    assert_eq!(
        json(&alone),
        serde_json::to_value(&plain).expect("plain data")
    );
    for form in [alone, with_layout] {
        let written = bytes(&form);
        let (read, past) = postcard::take_from_bytes::<F>(&written).expect("it reads");
        assert_eq!((&read, past.len()), (&form, 0));
        let named: F = serde_json::from_value(json(&form)).expect("it reads by name");
        assert_eq!(named, form);
    }
    let past = [bytes(&plain), vec![7]].concat();
    assert!(postcard::from_bytes::<F>(&past).is_err());
    both
}

#[test]
fn plain_bytes_and_json_remain_compatible_with_the_walked_layout_forms() {
    let mut v = vault();
    let document = page(&mut v, TREE);
    let entity = document.entity;
    let ask = fork_at(document, None);
    let opened: ForkAnswer = v.owner(verbs::FORK, &ask, home());
    let fork = opened.plain.fork;
    let mut edit = changes(fork, add(0, None, "one").into());
    edit.plain.edits = super::edit(
        &mut v,
        None,
        fork,
        Placement::ReplaceQuotedSpan,
        "dawn",
        "dusk",
    )
    .edits;
    let edited: EditAnswer = v.owner(verbs::EDIT, &edit, home());
    let how = AcceptHow::Merge;
    let at = read(&mut v, None, fork, None).at;
    let exact = AcceptArgs::ForkAt { fork, how, at };
    let settled: SettleAnswer = v.owner(verbs::ACCEPT, &exact, home());
    assert!(edited.layout.is_some() && opened.layout.is_some() && settled.layout.is_some());
    let proposal = opened.plain.proposal;
    let mut walked = AsWalked(BTreeMap::from([
        (names::EDIT_ARGS, beside(edit.plain.clone(), edit)),
        (names::EDITED, beside(edited.plain.clone(), edited)),
        (names::FORK_ARGS, beside(ask.plain.clone(), ask)),
        (names::FORKED, beside(opened.plain.clone(), opened)),
        (names::SETTLED, beside(settled.plain.clone(), settled)),
    ]));
    let file = ShippedFile {
        pack: pack_document_editing::PACK,
        path: "PACK.md".into(),
    };
    let replace = vec![Replace {
        quote: "ten".into(),
        text: "nine".into(),
    }];
    let edit = EditOf::File(EditFile {
        file: file.clone(),
        replace,
        sources: vec![],
    });
    let open = ForkOf::File(ForkFile {
        file,
        proposal: None,
        reason: Some("mine".into()),
    });
    walked
        .0
        .get_mut(&names::EDIT_ARGS)
        .unwrap()
        .push(bytes(&edit));
    walked
        .0
        .get_mut(&names::FORK_ARGS)
        .unwrap()
        .push(bytes(&open));
    let mut both = serde_json::to_value(&edit).unwrap();
    both["document"] = serde_json::to_value(document).unwrap();
    assert!(serde_json::from_value::<EditOf>(both).is_err());
    assert!(serde_json::from_value::<ForkOf>(serde_json::json!({"reason":"mine"})).is_err());
    let mut past = |verb, mut args: Vec<u8>| {
        if !args.is_empty() {
            args.push(0);
        }
        let input = core_pack_api::ActInput {
            args,
            ..Default::default()
        };
        let answer = v.owner_frame(verb, input, home());
        assert_eq!(
            refused(answer).word,
            pack_document_editing::words::INPUT_UNREADABLE
        );
    };
    past(verbs::EDIT, bytes(&edit));
    past(verbs::ACCEPT, bytes(&exact));
    past(verbs::REJECT, vec![]);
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
    walked.0.insert(names::ACCEPT_ARGS, accepts.into());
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
    walked.0.insert(names::READ_ARGS, reads.into());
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
