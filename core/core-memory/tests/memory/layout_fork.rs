//! Row document-fork-keeps-the-tree: a document's layout belongs to the same line as its text. A fork takes it as it
//! stood, whatever the layout, and what is changed on either line stays there until it is brought in; the text of a
//! block is characters, so two writers of one block keep both edits; a change of both bodies is one move, and is taken
//! back by new operations; an exact version is kept frozen where the kind asks for it, and an erase reaches them all.

use super::body_moves::{Vault, everyone, human, page_kind};
use super::erased_with::register;
use super::text_ops::{a_page, op_rows_of, read, replace, two_machines};
use core_memory::layout_ops::{
    edit_cut, edit_layout, fork_cut, freeze, import_cut, layout_op_key, layout_op_of_key,
    read_layout, take_back,
};
use core_memory::text_ops::op_key;
use core_memory::words::{FREEZE_NOT_DECLARED, NOT_SHOWN};
use core_memory::*;
use core_rows::document::{DocumentId, DocumentRead, OpId, TextChange, Version};
use core_rows::layout::{
    CellValue, ChildPlace, ContainerId, DocumentCut, DocumentEdits, DocumentLayout, LayoutChange,
    LayoutRead, change_of_this_call,
};
use core_rows::memory::Query;
use core_rows::store::{Batch, KindDecl, View, Want};
use proptest::prelude::*;
use std::collections::BTreeSet;

const TREE: DocumentLayout = DocumentLayout::Tree;
const NOTE: core_base::register::Name = core_base::register::Name::new("text.note");

fn laid_out(layout: DocumentLayout) -> KindDecl {
    page_kind().laid_out_as(layout)
}

/// `changes` made on `line` at `at`, and landed.
fn change(
    v: &mut Vault,
    layout: DocumentLayout,
    moment: u64,
    line: DocumentId,
    at: &Version,
    changes: Vec<LayoutChange>,
) -> (Version, Batch) {
    let (kind, cx, source) = (laid_out(layout), human(moment), Source::UserStated);
    let made = edit_layout(&v.view(), &kind, &cx, line, at, changes, source, &[]);
    let (version, batch) = made.expect("the layout edit");
    v.apply(&cx, batch.clone());
    (version, batch)
}

fn at(
    v: &Vault,
    layout: DocumentLayout,
    line: DocumentId,
    version: Option<&Version>,
) -> LayoutRead {
    let read = read_layout(&v.view(), &laid_out(layout), line, version, None);
    read.expect("the layout reads")
}

fn now(v: &Vault, layout: DocumentLayout, line: DocumentId) -> LayoutRead {
    at(v, layout, line, None)
}

/// The cut a line stands at.
fn cut(v: &Vault, layout: DocumentLayout, line: DocumentId) -> DocumentCut {
    DocumentCut {
        text: read(v, line, None).version,
        layout: Some(now(v, layout, line).version),
    }
}

fn fork(v: &mut Vault, layout: DocumentLayout, moment: u64, line: DocumentId) -> DocumentId {
    let (cx, at) = (human(moment), read(v, line, None).version);
    let opened = fork_document(&v.view(), &laid_out(layout), &cx, line, &at);
    let (fork, batch) = opened.expect("the fork");
    v.apply(&cx, batch);
    fork
}

/// `from` as it stands brought into `into`.
fn bring_in(
    v: &mut Vault,
    layout: DocumentLayout,
    moment: u64,
    into: DocumentId,
    from: DocumentId,
) -> DocumentCut {
    let (cx, at) = (human(moment), cut(v, layout, from));
    let brought = import_cut(&v.view(), &laid_out(layout), &cx, into, from, &at);
    let (after, batch) = brought.expect("the import");
    v.apply(&cx, batch);
    after
}

fn child(parent: ContainerId, after: Option<OpId>) -> LayoutChange {
    let at = ChildPlace { parent, after };
    LayoutChange::Insert { at }
}

/// The child the call's change `n` puts in.
fn new(n: usize) -> ContainerId {
    ContainerId::made_by(change_of_this_call(n))
}

/// `insert` in place of the characters `from..to` of the block's text as `read` gives it.
fn write(
    read: &LayoutRead,
    block: ContainerId,
    from: usize,
    to: usize,
    insert: &str,
) -> LayoutChange {
    let none = DocumentRead::default();
    let change = replace(read.texts.get(&block).unwrap_or(&none), from, to, insert);
    LayoutChange::Text { block, change }
}

fn first_words(block: ContainerId, words: &str) -> LayoutChange {
    write(&LayoutRead::default(), block, 0, 0, words)
}

fn text(read: &LayoutRead, block: ContainerId) -> &str {
    read.texts.get(&block).map_or("", |text| text.text.as_str())
}

fn map(map: ContainerId, name: &str) -> LayoutChange {
    let value = Some(CellValue::Map);
    LayoutChange::Set {
        map,
        name: name.into(),
        value,
    }
}

/// Two places of a document, `one` and `two`, of any layout: two blocks with a text each, or two words of a marked one.
fn two_places(layout: DocumentLayout, root: ContainerId) -> Vec<LayoutChange> {
    match layout {
        DocumentLayout::MarkedText => Vec::new(),
        DocumentLayout::Map => {
            let block = |name| ContainerId::named(root, name);
            vec![
                map(root, "a"),
                first_words(block("a"), "one"),
                map(root, "b"),
                first_words(block("b"), "two"),
            ]
        }
        DocumentLayout::MovableList | DocumentLayout::Tree => vec![
            child(root, None),
            first_words(new(0), "one"),
            child(root, Some(change_of_this_call(0))),
            first_words(new(2), "two"),
        ],
    }
}

fn blocks(read: &LayoutRead, layout: DocumentLayout, root: ContainerId) -> Vec<ContainerId> {
    match layout {
        DocumentLayout::Map => ["a", "b"].map(|n| ContainerId::named(root, n)).to_vec(),
        _ => read.containers[&root].children.clone(),
    }
}

/// What `word` says at the place `n`: written after the block's text, or as the mark over the word.
fn say(
    read: &LayoutRead,
    layout: DocumentLayout,
    root: ContainerId,
    n: usize,
    word: &str,
) -> LayoutChange {
    if layout != DocumentLayout::MarkedText {
        return write(read, blocks(read, layout, root)[n], 3, 3, word);
    }
    let marked = read.text.as_ref().expect("a marked text reads its text");
    let chars = marked.places[4 * n..4 * n + 3].iter();
    LayoutChange::Mark {
        chars: chars.map(over).collect(),
        mark: NOTE,
        value: Some(word.into()),
    }
}

fn over(place: &core_rows::document::CharId) -> core_rows::document::CharSpan {
    core_rows::document::CharSpan {
        op: place.op,
        from: place.index,
        to: place.index + 1,
    }
}

/// What each of the two places says beside its first text.
fn said(read: &LayoutRead, layout: DocumentLayout, root: ContainerId) -> [String; 2] {
    if layout != DocumentLayout::MarkedText {
        let blocks = blocks(read, layout, root);
        return [0, 1].map(|n| text(read, blocks[n])[3..].to_string());
    }
    let places = &read.text.as_ref().expect("its text").places;
    [0, 1].map(|n| {
        let run = read.marks.iter().find(|run| run.from == places[4 * n]);
        run.map(|run| run.marks[&NOTE].clone()).unwrap_or_default()
    })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 32, ..ProptestConfig::default() })]
    /// The law of the row, for every layout: what is written on a fork and on the line it was opened from, at two
    /// places and in either order, is read on neither of the two by the other; brought in, the line reads both; and
    /// every version named before reads as it did.
    #[test]
    fn a_fork_of_any_layout_is_isolated_and_brings_both_sides_back(
        layout in prop::sample::select(vec![DocumentLayout::MarkedText, DocumentLayout::Map, DocumentLayout::MovableList, TREE]),
        (left, right) in ("[a-z]{1,6}", "[a-z]{1,6}"),
        head_first in any::<bool>(),
    ) {
        let mut v = Vault::new();
        let head = a_page(&mut v, "act-1/page", "one two");
        let root = ContainerId::root(head.entity);
        change(&mut v, layout, 20, head, &Version::default(), two_places(layout, root));
        let base = now(&v, layout, head);
        let fork = fork(&mut v, layout, 21, head);
        let words = |read: LayoutRead| said(&read, layout, root);
        let opened = words(now(&v, layout, fork));
        prop_assert_eq!(opened, ["", ""], "the fork starts as its line stood");
        let mut sides = [(head, 0, &left), (fork, 1, &right)];
        if !head_first {
            sides.reverse();
        }
        for (n, (line, place, word)) in sides.into_iter().enumerate() {
            let read = now(&v, layout, line);
            let said = say(&read, layout, root, place, word);
            change(&mut v, layout, 30 + n as u64, line, &read.version, vec![said]);
        }
        let (ours, theirs) = (now(&v, layout, head), now(&v, layout, fork));
        let (on_the_line, on_the_fork) = (words(ours.clone()), words(theirs));
        prop_assert_eq!(&on_the_line, &[left.as_str(), ""], "the fork's change is not on the line");
        prop_assert_eq!(&on_the_fork, &["", right.as_str()], "nor the line's on the fork");
        bring_in(&mut v, layout, 40, head, fork);
        let both = words(now(&v, layout, head));
        prop_assert_eq!(both, [left.as_str(), right.as_str()], "both sides stand");
        prop_assert_eq!(at(&v, layout, head, Some(&base.version)).containers, base.containers);
        prop_assert_eq!(words(at(&v, layout, head, Some(&ours.version))), on_the_line);
        let source = words(now(&v, layout, fork));
        prop_assert_eq!(source, on_the_fork, "an import leaves its source as it was");
    }
}

/// A fork of a document whose tree nobody wrote yet holds that empty tree, by its own id: the first child put in on
/// it, and the first one its line gets later, are each on their own line alone; so on a fork opened with its first
/// text change, and on a fork of the fork.
#[test]
fn the_first_child_of_an_empty_tree_put_in_on_a_fork_is_that_forks_alone() {
    let mut v = Vault::new();
    let head = a_page(&mut v, "act-1/page", "one two");
    let root = ContainerId::root(head.entity);
    let opened = fork(&mut v, TREE, 20, head);
    let words = read(&v, head, None);
    let (cx, source) = (human(21), Source::UserStated);
    let changes = vec![replace(&words, 0, 3, "a")];
    let edited = fork_and_edit(
        &v.view(),
        &laid_out(TREE),
        &cx,
        head,
        &words.version,
        changes,
        source,
        &[],
    );
    let (with_text, _, batch) = edited.expect("the fork with its first change");
    v.apply(&cx, batch);
    let empty = Version::default();
    for (n, line) in [head, opened, with_text].into_iter().enumerate() {
        let blank = now(&v, TREE, line);
        assert!(blank.containers[&root].children.is_empty(), "line {n}");
        let first = vec![child(root, None), first_words(new(0), &format!("line {n}"))];
        change(&mut v, TREE, 30 + n as u64, line, &empty, first);
    }
    let nested = fork(&mut v, TREE, 40, opened);
    let of_fork = now(&v, TREE, opened);
    let read_now = now(&v, TREE, nested);
    assert_eq!(
        read_now.containers, of_fork.containers,
        "a fork of the fork"
    );
    let second = vec![child(root, None), first_words(new(0), "nested")];
    change(&mut v, TREE, 41, nested, &read_now.version, second);
    let words_of = |line| {
        let read = now(&v, TREE, line);
        let children = read.containers[&root].children.iter();
        children
            .map(|block| text(&read, *block).to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(words_of(head), ["line 0"]);
    assert_eq!(words_of(opened), ["line 1"]);
    assert_eq!(words_of(with_text), ["line 2"]);
    assert_eq!(words_of(nested), ["nested", "line 1"]);
    assert_eq!(
        read(&v, with_text, None).text,
        "a two",
        "its text change stands"
    );
}

/// What waits and what a version names are asked of one line: an operation of a fork that waits for its cause is named
/// by a read of the fork and of no other line, and a version of one line is none of another's until it was brought in.
#[test]
fn what_waits_and_a_pinned_version_are_of_their_own_line() {
    let (mut a, mut b, head) = two_machines("one two");
    let root = ContainerId::root(head.entity);
    let (_, base) = change(
        &mut a,
        TREE,
        20,
        head,
        &Version::default(),
        two_places(TREE, root),
    );
    let (cx, words) = (human(21), read(&a, head, None).version);
    let opened = fork_document(&a.view(), &laid_out(TREE), &cx, head, &words);
    let (fork, opened) = opened.expect("the fork");
    a.apply(&cx, opened.clone());
    let on_fork = |a: &mut Vault, moment| {
        let version = now(a, TREE, fork).version;
        change(a, TREE, moment, fork, &version, vec![child(root, None)])
    };
    let (_, lost) = on_fork(&mut a, 22);
    let (last, late) = on_fork(&mut a, 23);
    for batch in [&base, &opened, &late] {
        b.apply(&human(30), op_rows_of(batch));
    }
    assert_eq!(
        now(&b, TREE, fork).waiting,
        last.heads,
        "the fork's operation waits"
    );
    assert!(
        now(&b, TREE, head).waiting.is_empty(),
        "and nothing of the head does"
    );
    b.apply(&human(31), op_rows_of(&lost));
    assert_eq!(
        now(&b, TREE, fork).containers,
        now(&a, TREE, fork).containers
    );

    let on_head = now(&a, TREE, head).version;
    let (later, _) = change(&mut a, TREE, 24, head, &on_head, vec![child(root, None)]);
    let named = |v: &Vault, line, version: &Version| {
        let read = read_layout(&v.view(), &laid_out(TREE), line, Some(version), None);
        read.map(|_| ()).map_err(|refusal| refusal.word)
    };
    assert_eq!(
        named(&a, head, &last),
        Err(NOT_SHOWN),
        "the fork's version is not the head's"
    );
    assert_eq!(
        named(&a, fork, &later),
        Err(NOT_SHOWN),
        "nor one made after the fork opened"
    );
    bring_in(&mut a, TREE, 25, head, fork);
    assert_eq!(
        named(&a, head, &last),
        Ok(()),
        "brought in, it is one of the head's"
    );
}

/// Two copies of one vault replace different words of the same long block before they meet: each writes only the
/// characters that differ, and both read both, in every order the rows come in.
#[test]
fn two_writers_of_one_long_block_keep_both_edits() {
    let (mut a, mut b, head) = two_machines("one two");
    let root = ContainerId::root(head.entity);
    let long = "the heron stands in the shallows; ".repeat(300);
    let first = vec![child(root, None), first_words(new(0), &long)];
    let (_, base) = change(&mut a, TREE, 20, head, &Version::default(), first);
    b.apply(&human(20), op_rows_of(&base));
    let read = now(&a, TREE, head);
    let block = read.containers[&root].children[0];
    let near = write(&read, block, 4, 9, "egret");
    let far = write(&read, block, 9_000, 9_000, "slowly ");
    let (_, on_a) = change(&mut a, TREE, 30, head, &read.version, vec![near]);
    let (_, on_b) = change(&mut b, TREE, 31, head, &read.version, vec![far]);
    a.apply(&human(40), op_rows_of(&on_b));
    b.apply(&human(40), op_rows_of(&on_a));
    let want = long.replacen("heron", "egret", 1);
    let want = format!("{}slowly {}", &want[..9_000], &want[9_000..]);
    let met = now(&a, TREE, head);
    assert_eq!(text(&met, block), want, "both edits stand");
    assert_eq!(met, now(&b, TREE, head), "and both copies read the same");
}

/// A cell's map that was cleared and set again starts empty: an edit of the old map's text made apart, without knowing
/// the new one, brings no word of it back.
#[test]
fn an_edit_made_apart_of_a_map_that_was_replaced_brings_no_old_word_back() {
    let (mut a, mut b, head) = two_machines("one two");
    let (layout, root) = (DocumentLayout::Map, ContainerId::root(head.entity));
    let note = ContainerId::named(root, "note");
    let first = vec![map(root, "note"), first_words(note, "old")];
    let (_, base) = change(&mut a, layout, 20, head, &Version::default(), first);
    b.apply(&human(20), op_rows_of(&base));
    let read = now(&a, layout, head);
    let clear = LayoutChange::Set {
        map: root,
        name: "note".into(),
        value: None,
    };
    let again = vec![clear, map(root, "note"), first_words(note, "new")];
    let (_, on_a) = change(&mut a, layout, 30, head, &read.version, again);
    // Made after more changes than the other copy's, so the fold comes to it once the new map stands.
    let mut apart = ["b", "c", "d"].map(|name| map(root, name)).to_vec();
    apart.push(write(&read, note, 3, 3, " words"));
    let (edit, on_b) = change(&mut b, layout, 31, head, &read.version, apart);
    a.apply(&human(40), op_rows_of(&on_b));
    b.apply(&human(40), op_rows_of(&on_a));
    let met = now(&a, layout, head);
    assert_eq!(text(&met, note), "new");
    assert_eq!(met.skipped, edit.heads, "the edit left out is named");
    assert_eq!(met, now(&b, layout, head));
}

fn found(v: &Vault, word: &str) -> bool {
    let query = Query {
        words: Some(word.into()),
        limit: 5,
        ..Query::default()
    };
    !plain_search(&v.view(), &everyone(), &query).is_empty()
}

/// A save of the text and of blocks is one batch with one rewrite of the page's index entry, whose words are those of
/// the head's text and of its blocks, however they came: by a save, by a write of the text alone, by an import, on a
/// copy the rows arrive at. A fork's words are found by nobody until they are brought in.
#[test]
fn one_save_of_both_bodies_makes_one_index_entry_that_finds_the_page_by_its_blocks() {
    let (mut v, mut copy, head) = two_machines("one two");
    let (kind, root) = (laid_out(TREE), ContainerId::root(head.entity));
    let words = read(&v, head, None);
    let edits = |text: Vec<TextChange>, word: &str| DocumentEdits {
        text,
        layout: vec![child(root, None), first_words(new(0), word)],
    };
    let at = DocumentCut {
        text: words.version.clone(),
        layout: None,
    };
    let both = edits(vec![replace(&words, 0, 3, "heron")], "egret");
    let source = Source::UserStated;
    let saved = edit_cut(&v.view(), &kind, &human(20), head, &at, both, source, &[]);
    let (written, batch) = saved.expect("one save");
    let puts = batch.wants.iter().filter_map(|want| match want {
        Want::Put(draft) => Some(draft.key.clone()),
        _ => None,
    });
    let puts: Vec<_> = puts.collect();
    let once: BTreeSet<_> = puts.iter().collect();
    assert_eq!(once.len(), puts.len(), "no row is written twice");
    v.apply(&human(20), batch.clone());
    assert_eq!(
        cut(&v, TREE, head),
        written.after,
        "the answer names both versions"
    );
    assert!(found(&v, "heron") && found(&v, "egret") && !found(&v, "one"));

    copy.apply(&human(21), op_rows_of(&batch));
    let kinds = register(kinds().into_iter().chain([kind.clone()]).collect());
    let arrived = index_arrived(&copy.view(), &entity_key(head.entity), &kinds);
    copy.apply(&human(22), arrived);
    assert!(
        found(&copy, "egret"),
        "found where the rows arrived by its block's words"
    );

    let at = cut(&v, TREE, head);
    let on_fork = edits(Vec::new(), "plover");
    let forked = fork_cut(
        &v.view(),
        &kind,
        &human(30),
        head,
        &at,
        on_fork,
        source,
        &[],
    );
    let (fork, written, batch) = forked.expect("a fork with its first save");
    assert_eq!(written.before, at, "the fork names its exact base");
    v.apply(&human(30), batch);
    let text_now = read(&v, head, None);
    let change = vec![replace(&text_now, 0, 5, "crane")];
    let edited = edit_text(
        &v.view(),
        &kind,
        &human(31),
        head,
        &text_now.version,
        change,
        source,
        &[],
    );
    v.apply(&human(31), edited.expect("an edit of the text alone").1);
    assert!(
        found(&v, "crane") && found(&v, "egret"),
        "the blocks' words stay"
    );
    assert!(
        !found(&v, "heron") && !found(&v, "plover"),
        "a fork's words are not the head's"
    );
    bring_in(&mut v, TREE, 32, head, fork);
    assert!(found(&v, "crane") && found(&v, "egret") && found(&v, "plover"));
}

/// The tree under `block`, by what it says: its text, its cells, its children.
fn outline(read: &LayoutRead, block: ContainerId) -> String {
    let held = &read.containers[&block];
    let cells = held
        .cells
        .iter()
        .map(|(name, value)| format!("{name}={value:?} "));
    let below = held.children.iter().map(|child| outline(read, *child));
    let (cells, below) = (cells.collect::<String>(), below.collect::<Vec<_>>());
    format!("({} {cells}{})", text(read, block), below.join(""))
}

/// A change of both bodies taken back: the document reads as before it, a later edit stands, and a block that was
/// taken out is there again under a new id, written from the rows that first wrote it, so an erase of one of those
/// takes the copy too.
#[test]
fn a_change_taken_back_restores_what_was_there_under_new_ids_that_go_with_an_erase_of_the_old_rows()
{
    let mut v = Vault::new();
    let head = a_page(&mut v, "act-1/page", "one two");
    let (kind, root) = (laid_out(TREE), ContainerId::root(head.entity));
    let slot = |n| Some(change_of_this_call(n));
    let value = |map, value: &str| LayoutChange::Set {
        map,
        name: "state".into(),
        value: Some(CellValue::Value(value.into())),
    };
    let first = vec![
        child(root, None),
        first_words(new(0), "alpha"),
        child(root, slot(0)),
        first_words(new(2), "beta"),
        child(new(2), None),
        first_words(new(4), "gamma"),
        child(root, slot(2)),
        first_words(new(6), "delta"),
        value(new(0), "open"),
    ];
    change(&mut v, TREE, 20, head, &Version::default(), first);
    let (was, before) = (now(&v, TREE, head), cut(&v, TREE, head));
    let [alpha, beta, delta] = was.containers[&root].children[..] else {
        panic!("three blocks")
    };
    let gamma = was.containers[&beta].children[0];
    let place = |parent, after| ChildPlace { parent, after };
    let edits = DocumentEdits {
        text: vec![replace(&read(&v, head, None), 0, 3, "zero")],
        layout: vec![
            LayoutChange::Move {
                child: gamma,
                at: place(delta, None),
            },
            LayoutChange::Remove { child: beta },
            LayoutChange::Move {
                child: delta,
                at: place(root, None),
            },
            write(&was, alpha, 0, 5, "omega"),
            value(alpha, "shut"),
            value(delta, "new"),
            child(root, None),
        ],
    };
    let (cx, source) = (human(30), Source::UserStated);
    let changed = edit_cut(&v.view(), &kind, &cx, head, &before, edits, source, &[]);
    let (changed, batch) = changed.expect("the change");
    v.apply(&cx, batch);
    let read_now = now(&v, TREE, head);
    let later = vec![write(&read_now, delta, 5, 5, " later")];
    change(&mut v, TREE, 31, head, &read_now.version, later);

    let cx = human(40);
    let back = take_back(
        &v.view(),
        &kind,
        &cx,
        head,
        &changed.before,
        &changed.after,
        source,
    );
    let (after, batch) = back.expect("it is taken back");
    v.apply(&cx, batch.clone());
    let is = now(&v, TREE, head);
    assert_eq!(after, cut(&v, TREE, head));
    assert_eq!(read(&v, head, None).text, "one two");
    assert_eq!(
        outline(&is, root),
        outline(&was, root).replace("delta", "delta later")
    );
    let again = is.containers[&root].children[1];
    assert_ne!(again, beta, "a removed id never comes back");
    assert_eq!(is.containers[&root].children, [alpha, again, delta]);
    assert_eq!(
        is.containers[&again].children,
        [gamma],
        "one that stands keeps its id"
    );

    // The word of the block that was taken out, by the operation that first wrote it.
    let first_wrote = op_key(head.entity, was.texts[&beta].places[0].op);
    let copies = batch.wants.iter().filter_map(|want| match want {
        Want::Put(draft) if layout_op_of_key(&draft.key).is_some() => Some(draft.key.clone()),
        _ => None,
    });
    for copy in copies {
        let from = lineage_of(&v.view(), &copy).expect("its lineage");
        assert!(from.written_from.contains(&first_wrote), "{copy:?}");
    }
    let (_, erased) = erase_begin(&v.view(), &human(50), &first_wrote).expect("the erase");
    v.apply(&human(50), erased);
    let left = now(&v, TREE, head);
    assert!(
        !left.texts.values().any(|text| text.text.contains("beta")),
        "{left:?}"
    );
    assert!(!found(&v, "beta"));
}

/// The marks of a marked text go back with its words, over the characters that stand for the deleted ones.
#[test]
fn marks_taken_back_stand_over_the_restored_words() {
    let mut v = Vault::new();
    let (layout, head) = (
        DocumentLayout::MarkedText,
        a_page(&mut v, "act-1/page", "one two"),
    );
    let (kind, root) = (laid_out(layout), ContainerId::root(head.entity));
    let read_now = now(&v, layout, head);
    let marks = [0, 1].map(|n| say(&read_now, layout, root, n, "kept"));
    change(&mut v, layout, 20, head, &read_now.version, marks.to_vec());
    let (was, before) = (now(&v, layout, head), cut(&v, layout, head));
    let edits = DocumentEdits {
        text: vec![replace(&read(&v, head, None), 0, 4, "")],
        layout: vec![say(&was, layout, root, 1, "lost")],
    };
    let (cx, source) = (human(30), Source::UserStated);
    let changed = edit_cut(&v.view(), &kind, &cx, head, &before, edits, source, &[]);
    let (changed, batch) = changed.expect("the change");
    v.apply(&cx, batch);
    let (from, to) = (&changed.before, &changed.after);
    let back = take_back(&v.view(), &kind, &human(40), head, from, to, source);
    v.apply(&human(40), back.expect("it is taken back").1);
    let is = now(&v, layout, head);
    assert_eq!(is.text.as_ref().expect("its text").text, "one two");
    assert_eq!(said(&is, layout, root), ["kept", "kept"]);
}

/// A version kept frozen says so, at exactly that version of both bodies, and reads the same after the next edit of
/// either, which it does not hinder; a kind that asks for none keeps none; and an erase of the page takes every line,
/// block text, pin and mark.
#[test]
fn a_frozen_version_reads_the_same_after_the_next_edit_and_goes_with_an_erase() {
    let mut v = Vault::new();
    let head = a_page(&mut v, "act-1/page", "one two");
    let (kind, root) = (laid_out(TREE), ContainerId::root(head.entity));
    change(
        &mut v,
        TREE,
        20,
        head,
        &Version::default(),
        two_places(TREE, root),
    );
    let pin = cut(&v, TREE, head);
    let refused = freeze(&v.view(), &kind, &human(21), head, &pin);
    assert_eq!(refused.err().map(|r| r.word), Some(FREEZE_NOT_DECLARED));
    let keeps = kind.keeping_frozen_versions();
    let kept = freeze(&v.view(), &keeps, &human(21), head, &pin);
    let (kept, batch) = kept.expect("the version is kept");
    v.apply(&human(21), batch);
    assert_eq!(kept, pin);
    assert_eq!(cut(&v, TREE, head), pin, "no version moves by it");
    let read_kept = |v: &Vault| {
        let (layout, text) = (pin.layout.as_ref(), Some(&pin.text));
        let read = read_layout(&v.view(), &keeps, head, layout, text);
        read.expect("the kept version reads")
    };
    let frozen = read_kept(&v);
    assert!(frozen.frozen);

    let (cx, words) = (human(22), read(&v, head, None));
    let (next, source) = (vec![replace(&words, 0, 3, "a")], Source::UserStated);
    let edited = edit_text(
        &v.view(),
        &keeps,
        &cx,
        head,
        &words.version,
        next,
        source,
        &[],
    );
    v.apply(&cx, edited.expect("an edit of the text alone").1);
    let blocks_alike = now(&v, TREE, head);
    assert_eq!(blocks_alike.version, frozen.version);
    assert!(!blocks_alike.frozen, "with a later text it is not it");
    let fork = fork(&mut v, TREE, 23, head);
    // The same words by the same hand at the same moment on two lines: two edits, neither in the other's way.
    for line in [head, fork] {
        let read_now = now(&v, TREE, line);
        let next = say(&read_now, TREE, root, 0, " secret");
        change(&mut v, TREE, 30, line, &read_now.version, vec![next]);
        assert!(!now(&v, TREE, line).frozen, "a later version is not it");
    }
    assert_eq!(read_kept(&v), frozen);

    let (_, erased) = erase_begin(&v.view(), &human(40), &entity_key(head.entity)).expect("erase");
    v.apply(&human(40), erased);
    let rows = v
        .view()
        .scan(&shapes::TABLE_DOCUMENT, &head.entity.0.to_stored());
    let holds = |(_, row): &(_, core_rows::store::Row)| {
        row.body
            .windows(6)
            .any(|window| window == b"secret" || window == b"one tw")
    };
    assert!(!rows.iter().any(holds), "no row keeps a word");
    for line in [head, fork] {
        let version = pin.layout.as_ref();
        let read = read_layout(&v.view(), &keeps, line, version, None);
        assert_eq!(read.err().map(|r| r.word), Some(NOT_SHOWN));
    }
    let mark = |op: &OpId| v.view().get(&layout_op_key(head.entity, *op));
    let heads = pin.layout.iter().flat_map(|layout| &layout.heads);
    assert!(
        heads
            .filter_map(mark)
            .all(|row| row.body.is_empty() || row.kind != layout_ops::KIND_LAYOUT_OP)
    );
}
