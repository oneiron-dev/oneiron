use super::fixture::{Vault, everyone, human, register};
use super::layout_ops::{Line, child, set};
use super::text_ops::{op_rows_of, read, replace};
use core_base::register::Name;
use core_memory::layout_ops::{
    edit_cut, fork_cut, freeze, import_cut, layout_op_key, layout_op_of_key, read_layout, take_back,
};
use core_memory::text_ops::op_key;
use core_memory::words::{FREEZE_NOT_DECLARED, NOT_SHOWN};
use core_memory::*;
use core_rows::document::{CharSpan, DocumentRead};
use core_rows::layout::{
    CellValue, ChildPlace, ContainerId, CutWritten, DocumentCut, DocumentEdits, DocumentLayout::*,
    LayoutChange, LayoutRead, change_of_this_call,
};
use core_rows::store::{Batch, View, Want};
use proptest::prelude::*;
use std::collections::BTreeSet;

const NOTE: Name = Name::new("text.note");
const SOURCE: Source = Source::UserStated;

fn new(n: usize) -> ContainerId {
    ContainerId::made_by(change_of_this_call(n))
}

fn write(
    view: &LayoutRead,
    block: ContainerId,
    from: usize,
    to: usize,
    insert: &str,
) -> LayoutChange {
    let empty = DocumentRead::default();
    let original = view.texts.get(&block).unwrap_or(&empty);
    let change = replace(original, from, to, insert);
    LayoutChange::Text { block, change }
}

fn first(block: ContainerId, words: &str) -> LayoutChange {
    write(&LayoutRead::default(), block, 0, 0, words)
}

fn map(root: ContainerId, name: &str) -> LayoutChange {
    set(root, name, Some(CellValue::Map))
}

fn text(view: &LayoutRead, block: ContainerId) -> &str {
    view.texts.get(&block).map_or("", |r| r.text.as_str())
}

impl Line {
    fn cut(self, v: &Vault) -> DocumentCut {
        DocumentCut {
            text: read(v, self.doc, None).version,
            layout: Some(self.now(v).version),
        }
    }

    fn fork(self, v: &mut Vault, moment: u64) -> (Self, Batch) {
        let cx = human(moment);
        let at = read(v, self.doc, None).version;
        let (doc, batch) = fork_document(&v.view(), &self.kind(), &cx, self.doc, &at).unwrap();
        v.apply(&cx, batch.clone());
        (Self { doc, ..self }, batch)
    }

    fn import(self, v: &mut Vault, moment: u64, from: Self) {
        let cx = human(moment);
        let at = from.cut(v);
        let imported = import_cut(&v.view(), &self.kind(), &cx, self.doc, from.doc, &at);
        let (after, batch) = imported.unwrap();
        v.apply(&cx, batch);
        assert_eq!(self.cut(v), after);
    }

    fn save(
        self,
        v: &mut Vault,
        moment: u64,
        base: &DocumentCut,
        edits: DocumentEdits,
    ) -> (CutWritten, Batch) {
        let cx = human(moment);
        let edit = edit_cut(
            &v.view(),
            &self.kind(),
            &cx,
            self.doc,
            base,
            edits,
            SOURCE,
            &[],
        );
        let (changed, batch) = edit.unwrap();
        let mut keys = BTreeSet::new();
        for want in &batch.wants {
            if let Want::Put(draft) = want {
                assert!(keys.insert(&draft.key), "duplicate write {:?}", draft.key);
            }
        }
        v.apply(&cx, batch.clone());
        assert_eq!(self.cut(v), changed.after);
        (changed, batch)
    }

    fn undo(self, v: &mut Vault, changed: CutWritten) -> Batch {
        let cx = human(40);
        let (before, after) = (&changed.before, &changed.after);
        let back = take_back(
            &v.view(),
            &self.kind(),
            &cx,
            self.doc,
            before,
            after,
            SOURCE,
        );
        let (now, batch) = back.unwrap();
        v.apply(&cx, batch.clone());
        assert_eq!(self.cut(v), now);
        batch
    }

    fn two_places(self) -> Vec<LayoutChange> {
        let root = self.root();
        match self.layout {
            MarkedText => vec![],
            Map => ["a", "b"]
                .into_iter()
                .zip(["one", "two"])
                .flat_map(|(name, word)| {
                    [map(root, name), first(ContainerId::named(root, name), word)]
                })
                .collect(),
            MovableList | Tree => vec![
                child(root, None),
                first(new(0), "one"),
                child(root, Some(change_of_this_call(0))),
                first(new(2), "two"),
            ],
        }
    }

    fn block(self, view: &LayoutRead, n: usize) -> ContainerId {
        match self.layout {
            Map => ContainerId::named(self.root(), ["a", "b"][n]),
            _ => view.containers[&self.root()].children[n],
        }
    }

    fn say(self, view: &LayoutRead, n: usize, word: &str) -> LayoutChange {
        if self.layout != MarkedText {
            return write(view, self.block(view, n), 3, 3, word);
        }
        let places = &view.text.as_ref().unwrap().places;
        let chars = places[4 * n..4 * n + 3]
            .iter()
            .map(|p| CharSpan {
                op: p.op,
                from: p.index,
                to: p.index + 1,
            })
            .collect();
        LayoutChange::Mark {
            chars,
            mark: NOTE,
            value: Some(word.into()),
        }
    }

    fn said(self, view: &LayoutRead) -> [String; 2] {
        [0, 1].map(|n| {
            if self.layout != MarkedText {
                return text(view, self.block(view, n))[3..].to_owned();
            }
            let from = view.text.as_ref().unwrap().places[4 * n];
            let mark = view.marks.iter().find(|m| m.from == from);
            mark.map(|m| m.marks[&NOTE].clone()).unwrap_or_default()
        })
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 32, ..ProptestConfig::default() })]
    #[test]
    fn a_fork_of_any_layout_is_isolated_and_brings_both_sides_back(
        layout in prop::sample::select(vec![MarkedText, Map, MovableList, Tree]),
        (left, right) in ("[a-z]{1,6}", "[a-z]{1,6}"),
        head_first in any::<bool>(),
    ) {
        let mut v = Vault::new();
        let head = Line::page(&mut v, layout, "one two");
        head.change(&mut v, 20, &Default::default(), head.two_places());
        let base = head.now(&v);
        let (fork, _) = head.fork(&mut v, 21);
        prop_assert_eq!(fork.said(&fork.now(&v)), ["", ""]);
        let mut sides = [(head, 0, &left), (fork, 1, &right)];
        if !head_first {
            sides.reverse();
        }
        for (n, (line, place, word)) in sides.into_iter().enumerate() {
            let view = line.now(&v);
            let edit = line.say(&view, place, word);
            line.change(&mut v, 30 + n as u64, &view.version, vec![edit]);
        }
        let ours = head.now(&v);
        let on_head = head.said(&ours);
        let on_fork = fork.said(&fork.now(&v));
        prop_assert_eq!(&on_head, &[left.as_str(), ""]);
        prop_assert_eq!(&on_fork, &["", right.as_str()]);
        head.import(&mut v, 40, fork);
        prop_assert_eq!(head.said(&head.now(&v)), [left.as_str(), right.as_str()]);
        let before = head.at(&v, Some(&base.version)).unwrap();
        prop_assert_eq!(before.containers, base.containers);
        let old = head.at(&v, Some(&ours.version)).unwrap();
        prop_assert_eq!(head.said(&old), on_head);
        prop_assert_eq!(fork.said(&fork.now(&v)), on_fork);
    }
}

#[test]
fn empty_forks_keep_their_first_children_and_nested_forks_keep_their_base() {
    let mut v = Vault::new();
    let head = Line::page(&mut v, Tree, "one two");
    let root = head.root();
    let (opened, _) = head.fork(&mut v, 20);
    let words = read(&v, head.doc, None);
    let changes = vec![replace(&words, 0, 3, "a")];
    let (view, kind, cx) = (v.view(), head.kind(), human(21));
    let edit = fork_and_edit(
        &view,
        &kind,
        &cx,
        head.doc,
        &words.version,
        changes,
        SOURCE,
        &[],
    );
    let (doc, _, batch) = edit.unwrap();
    let with_text = Line { doc, ..head };
    v.apply(&cx, batch);
    for (n, line) in [head, opened, with_text].into_iter().enumerate() {
        assert!(line.now(&v).containers[&root].children.is_empty());
        let edits = vec![child(root, None), first(new(0), &format!("line {n}"))];
        line.change(&mut v, 30 + n as u64, &Default::default(), edits);
    }
    let (nested, _) = opened.fork(&mut v, 40);
    let before = nested.now(&v);
    assert_eq!(before.containers, opened.now(&v).containers);
    let add = vec![child(root, None), first(new(0), "nested")];
    nested.change(&mut v, 41, &before.version, add);
    let words = |line: Line| {
        let view = line.now(&v);
        view.containers[&root]
            .children
            .iter()
            .map(|id| text(&view, *id).to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(words(head), ["line 0"]);
    assert_eq!(words(opened), ["line 1"]);
    assert_eq!(words(with_text), ["line 2"]);
    assert_eq!(words(nested), ["nested", "line 1"]);
    assert_eq!(read(&v, doc, None).text, "a two");
}

#[test]
fn waiting_and_pinned_versions_belong_to_their_line() {
    let (mut a, mut b, head) = Line::copies(Tree, "one two");
    let (_, base) = head.change(&mut a, 20, &Default::default(), head.two_places());
    let (fork, opened) = head.fork(&mut a, 21);
    let add = |v: &mut Vault, line: Line, at| {
        let version = line.now(v).version;
        line.change(v, at, &version, vec![child(line.root(), None)])
    };
    let (_, lost) = add(&mut a, fork, 22);
    let (last, late) = add(&mut a, fork, 23);
    for batch in [base, opened, late] {
        b.apply(&human(30), op_rows_of(&batch));
    }
    assert_eq!(fork.now(&b).waiting, last.heads);
    assert!(head.now(&b).waiting.is_empty());
    b.apply(&human(31), op_rows_of(&lost));
    assert_eq!(fork.now(&b).containers, fork.now(&a).containers);
    let (later, _) = add(&mut a, head, 24);
    assert_eq!(head.at(&a, Some(&last)).unwrap_err().word, NOT_SHOWN);
    assert_eq!(fork.at(&a, Some(&later)).unwrap_err().word, NOT_SHOWN);
    head.import(&mut a, 25, fork);
    assert!(head.at(&a, Some(&last)).is_ok());
}

#[test]
fn two_writers_of_one_long_block_keep_both_edits() {
    let (mut a, mut b, line) = Line::copies(Tree, "one two");
    let long = "the heron stands in the shallows; ".repeat(300);
    let init = vec![child(line.root(), None), first(new(0), &long)];
    let (_, base) = line.change(&mut a, 20, &Default::default(), init);
    b.apply(&human(20), op_rows_of(&base));
    let view = line.now(&a);
    let block = view.containers[&line.root()].children[0];
    let near = write(&view, block, 4, 9, "egret");
    let far = write(&view, block, 9_000, 9_000, "slowly ");
    let (_, ours) = line.change(&mut a, 30, &view.version, vec![near]);
    let (_, theirs) = line.change(&mut b, 31, &view.version, vec![far]);
    let met = line.exchange(&mut a, &mut b, 40, ours, theirs);
    let mut expected = long.replacen("heron", "egret", 1);
    expected.insert_str(9_000, "slowly ");
    assert_eq!(text(&met, block), expected);
}

#[test]
fn replacing_a_map_excludes_apart_edits_of_the_old_map() {
    let (mut a, mut b, line) = Line::copies(Map, "one two");
    let root = line.root();
    let note = ContainerId::named(root, "note");
    let init = vec![map(root, "note"), first(note, "old")];
    let (_, base) = line.change(&mut a, 20, &Default::default(), init);
    b.apply(&human(20), op_rows_of(&base));
    let view = line.now(&a);
    let reset = vec![
        set(root, "note", None),
        map(root, "note"),
        first(note, "new"),
    ];
    let (_, ours) = line.change(&mut a, 30, &view.version, reset);
    // The extra map changes put the old edit later in the causal fold.
    let mut edits = vec![map(root, "b"), map(root, "c"), map(root, "d")];
    edits.push(write(&view, note, 3, 3, " words"));
    let (edit, theirs) = line.change(&mut b, 31, &view.version, edits);
    let met = line.exchange(&mut a, &mut b, 40, ours, theirs);
    assert_eq!(text(&met, note), "new");
    assert_eq!(met.skipped, edit.heads);
}

fn words(v: &Vault, visible: &[&str], hidden: &[&str]) {
    for (shown, list) in [(true, visible), (false, hidden)] {
        for &word in list {
            let found = !v.word_rows(&everyone(), word, None, 5).is_empty();
            assert_eq!(found, shown, "{word}");
        }
    }
}

#[test]
fn a_joint_save_indexes_the_head_once_and_import_adds_fork_words() {
    let (mut v, mut copy, head) = Line::copies(Tree, "one two");
    let kind = head.kind();
    let start = read(&v, head.doc, None);
    let edits = |text, word| DocumentEdits {
        text,
        layout: vec![child(head.root(), None), first(new(0), word)],
    };
    let both = edits(vec![replace(&start, 0, 3, "heron")], "egret");
    let at = DocumentCut {
        text: start.version,
        layout: None,
    };
    let (_, batch) = head.save(&mut v, 20, &at, both);
    words(&v, &["heron", "egret"], &["one"]);
    copy.apply(&human(21), op_rows_of(&batch));
    let kinds = register(kinds().into_iter().chain([kind.clone()]).collect());
    let key = entity_key(head.doc.entity);
    copy.apply(&human(22), index_arrived(&copy.view(), &key, &kinds));
    words(&copy, &["egret"], &[]);

    let at = head.cut(&v);
    let add = edits(vec![], "plover");
    let fork = fork_cut(
        &v.view(),
        &kind,
        &human(30),
        head.doc,
        &at,
        add,
        SOURCE,
        &[],
    );
    let (doc, written, batch) = fork.unwrap();
    assert_eq!(written.before, at);
    v.apply(&human(30), batch);
    let now = read(&v, head.doc, None);
    let change = vec![replace(&now, 0, 5, "crane")];
    let (view, cx) = (v.view(), human(31));
    let edit = edit_text(
        &view,
        &kind,
        &cx,
        head.doc,
        &now.version,
        change,
        SOURCE,
        &[],
    );
    v.apply(&cx, edit.unwrap().1);
    words(&v, &["crane", "egret"], &["heron", "plover"]);
    head.import(&mut v, 32, Line { doc, ..head });
    words(&v, &["crane", "egret", "plover"], &["heron"]);
}

fn outline(view: &LayoutRead, block: ContainerId) -> String {
    let held = &view.containers[&block];
    let children: String = held.children.iter().map(|&id| outline(view, id)).collect();
    format!("({} {:?}{children})", text(view, block), held.cells)
}

#[test]
fn undo_preserves_later_edits_and_restored_words_follow_source_erasure() {
    let mut v = Vault::new();
    let head = Line::page(&mut v, Tree, "one two");
    let root = head.root();
    let slot = |n| Some(change_of_this_call(n));
    let state = |block, value: &str| set(block, "state", Some(CellValue::Value(value.into())));
    let init = vec![
        child(root, None),
        first(new(0), "alpha"),
        child(root, slot(0)),
        first(new(2), "beta"),
        child(new(2), None),
        first(new(4), "gamma"),
        child(root, slot(2)),
        first(new(6), "delta"),
        state(new(0), "open"),
    ];
    head.change(&mut v, 20, &Default::default(), init);
    let was = head.now(&v);
    let [alpha, beta, delta] = was.containers[&root].children[..] else {
        panic!("three blocks")
    };
    let gamma = was.containers[&beta].children[0];
    let move_to = |child, parent| LayoutChange::Move {
        child,
        at: ChildPlace {
            parent,
            after: None,
        },
    };
    let edits = DocumentEdits {
        text: vec![replace(&read(&v, head.doc, None), 0, 3, "zero")],
        layout: vec![
            move_to(gamma, delta),
            LayoutChange::Remove { child: beta },
            move_to(delta, root),
            write(&was, alpha, 0, 5, "omega"),
            state(alpha, "shut"),
            state(delta, "new"),
            child(root, None),
        ],
    };
    let before = head.cut(&v);
    let (changed, _) = head.save(&mut v, 30, &before, edits);
    let now = head.now(&v);
    let later = vec![write(&now, delta, 5, 5, " later")];
    head.change(&mut v, 31, &now.version, later);
    let batch = head.undo(&mut v, changed);
    let after = head.now(&v);
    assert_eq!(read(&v, head.doc, None).text, "one two");
    assert_eq!(
        outline(&after, root),
        outline(&was, root).replace("delta", "delta later")
    );
    let again = after.containers[&root].children[1];
    assert_ne!(again, beta);
    assert_eq!(after.containers[&root].children, [alpha, again, delta]);
    assert_eq!(after.containers[&again].children, [gamma]);

    let source = op_key(head.doc.entity, was.texts[&beta].places[0].op);
    let mut copies = 0;
    for want in batch.wants {
        if let Want::Put(draft) = want
            && layout_op_of_key(&draft.key).is_some()
        {
            let from = lineage_of(&v.view(), &draft.key).unwrap();
            assert!(from.written_from.contains(&source));
            copies += 1;
        }
    }
    assert!(copies > 0);
    let (_, erased) = erase_begin(&v.view(), &human(50), &source).unwrap();
    v.apply(&human(50), erased);
    assert!(!head.now(&v).texts.values().any(|r| r.text.contains("beta")));
    words(&v, &[], &["beta"]);
}

#[test]
fn undo_restores_marks_over_restored_characters() {
    let mut v = Vault::new();
    let head = Line::page(&mut v, MarkedText, "one two");
    let view = head.now(&v);
    let marks = [0, 1].map(|n| head.say(&view, n, "kept"));
    head.change(&mut v, 20, &view.version, marks.into());
    let before = head.cut(&v);
    let edits = DocumentEdits {
        text: vec![replace(&read(&v, head.doc, None), 0, 4, "")],
        layout: vec![head.say(&head.now(&v), 1, "lost")],
    };
    let (changed, _) = head.save(&mut v, 30, &before, edits);
    head.undo(&mut v, changed);
    let now = head.now(&v);
    assert_eq!(now.text.as_ref().unwrap().text, "one two");
    assert_eq!(head.said(&now), ["kept", "kept"]);
}

#[test]
fn freezing_pins_both_versions_and_erase_reaches_every_line() {
    let mut v = Vault::new();
    let head = Line::page(&mut v, Tree, "one two");
    head.change(&mut v, 20, &Default::default(), head.two_places());
    let pin = head.cut(&v);
    let cx = human(21);
    let refused = freeze(&v.view(), &head.kind(), &cx, head.doc, &pin);
    assert_eq!(refused.err().unwrap().word, FREEZE_NOT_DECLARED);
    let keeps = head.kind().keeping_frozen_versions();
    let (kept, batch) = freeze(&v.view(), &keeps, &cx, head.doc, &pin).unwrap();
    v.apply(&cx, batch);
    assert_eq!(kept, pin);
    assert_eq!(head.cut(&v), pin);
    let pinned = |v: &Vault| {
        read_layout(
            &v.view(),
            &keeps,
            head.doc,
            pin.layout.as_ref(),
            Some(&pin.text),
        )
        .unwrap()
    };
    let frozen = pinned(&v);
    assert!(frozen.frozen);

    let (view, cx, now) = (v.view(), human(22), read(&v, head.doc, None));
    let next = vec![replace(&now, 0, 3, "a")];
    let edit = edit_text(
        &view,
        &keeps,
        &cx,
        head.doc,
        &now.version,
        next,
        SOURCE,
        &[],
    );
    v.apply(&cx, edit.unwrap().1);
    let unchanged = head.now(&v);
    assert_eq!(unchanged.version, frozen.version);
    assert!(!unchanged.frozen);
    let (fork, _) = head.fork(&mut v, 23);
    for line in [head, fork] {
        let view = line.now(&v);
        let add = line.say(&view, 0, " secret");
        line.change(&mut v, 30, &view.version, vec![add]);
        assert!(!line.now(&v).frozen);
    }
    assert_eq!(pinned(&v), frozen);
    let entity = head.doc.entity;
    let (_, erase) = erase_begin(&v.view(), &human(40), &entity_key(entity)).unwrap();
    v.apply(&human(40), erase);
    let view = v.view();
    for (_, row) in view.scan(&shapes::TABLE_DOCUMENT, &entity.0.to_stored()) {
        assert!(
            !row.body
                .windows(6)
                .any(|s| s == b"secret" || s == b"one tw")
        );
    }
    for line in [head, fork] {
        let read = read_layout(&view, &keeps, line.doc, pin.layout.as_ref(), None);
        assert_eq!(read.unwrap_err().word, NOT_SHOWN);
    }
    for op in pin.layout.unwrap().heads {
        if let Some(row) = view.get(&layout_op_key(entity, op)) {
            assert!(row.body.is_empty() || row.kind != layout_ops::KIND_LAYOUT_OP);
        }
    }
}
