//! The rows one cut of a document is made of ([`rows_of_cut`]): the whole of them or none, and never one that the cut
//! does not reach.

use super::fixture::{Vault, agent, human, id, page, page_kind, whole};
use super::layout_ops::{Line, child};
use super::text_ops::{edit, read, replace};
use core_memory::keys::document_key_parts;
use core_memory::layout_ops::{layout_op_of_key, rows_of_cut};
use core_memory::shapes::{
    KIND_DELETE_MARK, KIND_DOCUMENT_EDIT, KIND_REDACTION_MARK, TABLE_DOCUMENT,
};
use core_memory::stored::{bytes, draft};
use core_memory::text_ops::{KIND_DOCUMENT_OP, OpRow, op_of_key};
use core_memory::*;
use core_rows::document::{DocumentId, DocumentRead, OpId, Version};
use core_rows::layout::{ContainerId, DocumentLayout, LayoutChange, change_of_this_call};
use core_rows::store::{Batch, Draft, KindDecl, RowKey, View};
use std::collections::BTreeSet;

type Rows = BTreeSet<RowKey>;

/// A version of the text, and one of the layout.
#[derive(Clone)]
struct Cut {
    text: Version,
    layout: Version,
}

fn rows_at(v: &Vault, document: DocumentId, cut: &Cut) -> Option<Rows> {
    rows_of_cut(&v.view(), document, &cut.text, &cut.layout)
}

fn all_rows(v: &Vault, document: DocumentId) -> Rows {
    let rows = v.view();
    let rows = rows.scan(&TABLE_DOCUMENT, &document.entity.0.to_stored());
    rows.into_iter()
        .map(|(key, _)| RowKey::new(TABLE_DOCUMENT, key))
        .collect()
}

/// The stored row, written again with the body `change` makes of its own.
fn rewrite(v: &mut Vault, key: &RowKey, change: impl FnOnce(&[u8]) -> Vec<u8>) {
    let row = v.view().get(key).expect("the row stands");
    let row = Draft::new(key.clone(), row.kind.clone(), row.place, change(&row.body));
    v.apply(&human(90), Batch::new().put(row));
}

fn mark(v: &mut Vault, key: &RowKey, kind: core_base::register::Name, mark: &Mark) {
    let mark = draft(mark_key_of(key), kind, whole(), mark);
    v.apply(&human(91), Batch::new().put(mark));
}

/// A delete's mark over a row that stands as it was.
fn deleted(v: &mut Vault, key: &RowKey) {
    let deleted = Mark::Deleted {
        at: human(91).at,
        by_retention: false,
        parts: Vec::new(),
        kind: None,
    };
    mark(v, key, KIND_DELETE_MARK, &deleted);
}

/// The first commit of an erase: its mark, and the row with no body.
fn erased(v: &mut Vault, key: &RowKey) {
    let (_, begun) = erase_begin(&v.view(), &human(91), key).expect("the erase begins");
    v.apply(&human(91), begun);
    assert!(v.view().get(key).is_some_and(|row| row.body.is_empty()));
}

/// An erase that keeps the places of an operation's characters: its mark, and the operation with its words gone.
fn emptied(v: &mut Vault, key: &RowKey) {
    let mut op: OpRow = v.view().get(key).unwrap().read().expect("an operation");
    op.op.emptied = op.op.insert.chars().count() as u32;
    op.op.insert.clear();
    erased(v, key);
    rewrite(v, key, |_| bytes(&op));
    let ops = core_memory::text_ops::op_rows(&v.view(), op_of_key(key).unwrap().0);
    assert!(
        ops.contains_key(&op_of_key(key).unwrap().1),
        "an ordinary read takes it"
    );
}

/// What a row of the document is.
fn role(v: &Vault, document: DocumentId, key: &RowKey) -> &'static str {
    if document_key_parts(key).is_some() {
        return "an edit of the old door";
    }
    if layout_op_of_key(key).is_some() {
        return "a step of the layout";
    }
    let op: OpRow = v.view().get(key).unwrap().read().expect("an operation");
    if op.op.document == document {
        "an edit of the text"
    } else {
        "an edit of a block's text"
    }
}

fn gone(v: &mut Vault, key: &RowKey) {
    v.apply(&human(91), Batch::new().delete(key.clone()));
}

type Change = (&'static str, fn(&mut Vault, &RowKey));

/// One document as two machines made it: what it began with, a save on that, another beside it that did not know of it,
/// and one made on both.
struct Apart {
    v: Vault,
    line: Line,
    bound: Cut,
    /// The rows of each, in that order.
    rows: [Rows; 4],
}

impl Apart {
    fn new() -> Apart {
        let mut v = Vault::new();
        let line = Line::page(&mut v, DocumentLayout::Tree, "the ledger");
        let first = Cut {
            text: read(&v, line.doc, None).version,
            layout: Version::default(),
        };
        let of_first = all_rows(&v, line.doc);
        let mut save = |on: &Cut, words: &str, at| {
            let before = all_rows(&v, line.doc);
            let cut = Self::save(&mut v, line, on, words, at);
            let wrote = &all_rows(&v, line.doc) - &before;
            // The edit of the text; the block, its words, and the step that names them.
            assert_eq!(wrote.len(), 4);
            (cut, wrote)
        };
        let (bound, of_bound) = save(&first, "bound. ", 21);
        let (beside, of_beside) = save(&first, "beside. ", 22);
        let heads = |of: fn(&Cut) -> &Version| {
            Version::of([&bound, &beside].map(|cut| of(cut).pin().expect("one head")))
        };
        let both = Cut {
            text: heads(|cut| &cut.text),
            layout: heads(|cut| &cut.layout),
        };
        let (_, of_later) = save(&both, "later. ", 23);
        let rows = [of_first, of_bound, of_beside, of_later];
        Apart {
            v,
            line,
            bound,
            rows,
        }
    }

    /// The cut as the machine that made it had it: of what the write answers, the operations it made.
    fn save(v: &mut Vault, line: Line, on: &Cut, words: &str, at: u64) -> Cut {
        let before = all_rows(v, line.doc);
        let made = |v: &Vault, heads: Version, of: fn(&RowKey) -> Option<OpId>| {
            let made: BTreeSet<OpId> = (&all_rows(v, line.doc) - &before)
                .iter()
                .filter_map(of)
                .collect();
            Version::of(heads.heads.into_iter().filter(|head| made.contains(head)))
        };
        let insert = replace(&read(v, line.doc, Some(&on.text)), 0, 0, words);
        let (text, _) = edit(v, at, line.doc, &on.text, vec![insert]);
        let block = ContainerId::made_by(change_of_this_call(0));
        let change = replace(
            &DocumentRead::default(),
            0,
            0,
            &format!("the block of {words}"),
        );
        let changes = vec![
            child(line.root(), None),
            LayoutChange::Text { block, change },
        ];
        let (layout, _) = line.change(v, at, &on.layout, changes);
        Cut {
            text: made(v, text, |key| Some(op_of_key(key)?.1)),
            layout: made(v, layout, |key| Some(layout_op_of_key(key)?.1)),
        }
    }

    fn of_the_cut(&self) -> Rows {
        &self.rows[0] | &self.rows[1]
    }

    fn read(&self) -> Option<Rows> {
        rows_at(&self.v, self.line.doc, &self.bound)
    }
}

/// What a mark keeps out is no row of a cut, though the row itself still stands and an ordinary read of the document
/// still takes it for the places of its characters. Beside the cut, or after it, it takes nothing of it.
#[test]
fn a_row_that_is_marked_gone_and_still_stands_is_of_no_cut() {
    let apart = Apart::new();
    let (cut, others) = (apart.of_the_cut(), &apart.rows[2] | &apart.rows[3]);
    assert_eq!(apart.read().as_ref(), Some(&cut));
    let role = |key| role(&apart.v, apart.line.doc, key);
    let mut roles: Vec<&str> = cut.iter().map(role).collect();
    roles.sort_unstable();
    let every = [
        "a step of the layout",
        "a step of the layout",
        "an edit of a block's text",
        "an edit of the old door",
        "an edit of the text",
    ];
    assert_eq!(roles, every);

    let changes: [Change; 4] = [
        ("deleted", deleted),
        ("erased", erased),
        ("emptied", emptied),
        ("gone", gone),
    ];
    let mut wrong = Vec::new();
    for (what, change) in changes {
        for key in cut.iter().chain(&others) {
            if what == "emptied" && op_of_key(key).is_none() {
                continue;
            }
            let mut apart = Apart::new();
            change(&mut apart.v, key);
            let reached = cut.contains(key);
            let given = apart.read();
            if given.as_ref() != Some(&cut).filter(|_| !reached) {
                let given = given.map(|rows| rows.len());
                let (role, is) = (role(key), if reached { "of the cut" } else { "beside it" });
                wrong.push(format!("{role} {is}, {what}: {given:?} rows"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A redaction takes words out and leaves the operation: the cut is made of the same rows. One that no longer says how
/// its characters stand, or that only looks redacted, is of none.
#[test]
fn a_redacted_row_is_of_its_cut_and_one_that_only_looks_redacted_is_not() {
    let cut = Apart::new().of_the_cut();
    let kinds = [KIND_DOCUMENT_EDIT, KIND_DOCUMENT_OP]
        .map(|kind| KindDecl::new(kind, TABLE_DOCUMENT, page_kind().shape));
    for key in cut.iter().filter(|key| layout_op_of_key(key).is_none()) {
        let mut apart = Apart::new();
        let kind = &kinds[usize::from(op_of_key(key).is_some())];
        for (at, words) in [(80, "taken out"), (81, "and again"), (82, "")] {
            let view = apart.v.view();
            let batch = redact(&view, kind, &human(at), key, words.into()).expect("redacted");
            apart.v.apply(&human(at), batch);
            assert_eq!(apart.read().as_ref(), Some(&cut), "{words:?}: {key:?}");
        }
        if op_of_key(key).is_none() {
            continue;
        }
        let split_apart = |body: &[u8]| {
            let mut op: OpRow = postcard::from_bytes(body).unwrap();
            assert!(op.op.emptied > 0);
            op.redaction_splits = vec![op.op.emptied];
            bytes(&op)
        };
        rewrite(&mut apart.v, key, split_apart);
        assert_eq!(apart.read(), None, "{key:?}");

        // Words gone under a redaction's mark are redacted; under no mark, or a delete's, they are not.
        let without_words = |body: &[u8]| {
            let mut op: OpRow = postcard::from_bytes(body).unwrap();
            op.op.emptied = op.op.insert.chars().count() as u32;
            op.op.insert.clear();
            bytes(&op)
        };
        let mut apart = Apart::new();
        rewrite(&mut apart.v, key, without_words);
        assert_eq!(apart.read(), None, "{key:?}");
        let at = human(91).at;
        mark(
            &mut apart.v,
            key,
            KIND_REDACTION_MARK,
            &Mark::Redacted { at },
        );
        assert_eq!(apart.read().as_ref(), Some(&cut), "{key:?}");
        deleted(&mut apart.v, key);
        assert_eq!(apart.read(), None, "{key:?}");
    }
}

/// A document of the old door's edits: three of one writer, and two of another that stand beside them.
struct OldDoor {
    v: Vault,
    head: DocumentId,
    own: [RowKey; 3],
    beside: [RowKey; 2],
}

/// The edit as the head's line names it.
fn link(key: &RowKey) -> OpId {
    OpId::of(&[b"legacy", &key.key])
}

const WHOLE: &str = "whole";
const NONE: &str = "none";

impl OldDoor {
    /// `named`: each edit names the one before it. Else they are as they were written before that field: a chain by
    /// the numbers of their keys alone.
    fn new(named: bool) -> OldDoor {
        let mut v = Vault::new();
        let entity = v.open_page(10, page("act-1/page", None, vec![]));
        let mut put = |writer: Writer, number: u64| {
            let edit = DocumentEdit {
                entity,
                offset: 0,
                remove: 0,
                insert: format!("{number} "),
                writer,
                source: Source::UserStated,
                follows: number.checked_sub(1).filter(|_| named),
            };
            let key = document_key(entity, number, writer.id);
            let row = draft(key.clone(), KIND_DOCUMENT_EDIT, whole(), &edit);
            v.apply(&human(11 + number), Batch::new().put(row));
            key
        };
        let own = [0, 1, 2].map(|number| put(human(0).writer, number));
        let beside = [0, 1].map(|number| put(agent(0).writer, number));
        let head = DocumentId::head(entity);
        let now = read(&v, head, None).version;
        assert_eq!(now, Version::of([link(&own[2]), link(&beside[1])]));
        OldDoor {
            v,
            head,
            own,
            beside,
        }
    }

    /// The rows of the version whose one head is `edit`.
    fn at(&self, edit: &RowKey) -> Option<Rows> {
        let text = Version::of([link(edit)]);
        let layout = Version::default();
        rows_at(&self.v, self.head, &Cut { text, layout })
    }

    /// What the version at each edit is given as: the edit with every one before it, or nothing.
    fn stand(&self) -> [&'static str; 5] {
        let of = |chain: &[RowKey]| match self.at(chain.last().unwrap()) {
            None => NONE,
            Some(rows) if rows == chain.iter().cloned().collect() => WHOLE,
            Some(_) => "in part",
        };
        let [own, beside] = [&self.own[..], &self.beside[..]];
        [
            of(&own[..1]),
            of(&own[..2]),
            of(own),
            of(&beside[..1]),
            of(beside),
        ]
    }
}

/// An edit of the old door that says another thing.
fn says(v: &mut Vault, key: &RowKey, change: impl FnOnce(&mut DocumentEdit)) {
    rewrite(v, key, |body| {
        let mut edit: DocumentEdit = postcard::from_bytes(body).unwrap();
        change(&mut edit);
        bytes(&edit)
    });
}

/// The edit of the old door a cut reaches stands itself, and so does the very one it names as the one before it: no
/// earlier one is taken in its place.
#[test]
fn an_edit_of_the_old_door_is_of_a_cut_only_with_the_one_it_was_made_on() {
    for named in [true, false] {
        assert_eq!(OldDoor::new(named).stand(), [WHOLE; 5]);
    }
    let broken: [Change; 7] = [
        ("deleted", deleted),
        ("erased", erased),
        ("gone with its mark", |v, key| {
            deleted(v, key);
            gone(v, key);
        }),
        ("no edit", |v, key| rewrite(v, key, |_| vec![0xff])),
        // It names one before it, and the number is cut off: an edit from before that field reads like it.
        ("half a name", |v, key| {
            says(v, key, |edit| edit.follows = None);
            rewrite(v, key, |body| [body, &[1]].concat());
        }),
        ("of another entity", |v, key| {
            says(v, key, |edit| edit.entity = EntityId(id("another")))
        }),
        ("of another writer", |v, key| {
            says(v, key, |edit| edit.writer.id = id("another"))
        }),
    ];
    let mut wrong = Vec::new();
    let mut meets = |what: &str, named: bool, door: &OldDoor, expected: [&str; 5]| {
        let stand = door.stand();
        if stand != expected {
            wrong.push(format!(
                "{what} (named: {named}): {stand:?}, not {expected:?}"
            ));
        }
    };
    let own_broken = [WHOLE, NONE, NONE, WHOLE, WHOLE];
    let beside_broken = [WHOLE, WHOLE, WHOLE, NONE, NONE];
    for named in [true, false] {
        for (what, change) in broken {
            let mut door = OldDoor::new(named);
            change(&mut door.v, &door.own[1].clone());
            meets(what, named, &door, own_broken);
            let mut door = OldDoor::new(named);
            change(&mut door.v, &door.beside[0].clone());
            meets(what, named, &door, beside_broken);
        }
    }
    // Gone, and no mark says so: only an edit that names it can tell.
    let mut door = OldDoor::new(true);
    gone(&mut door.v, &door.own[1].clone());
    meets("gone", true, &door, own_broken);
    // An edit that says it was made on itself, or on one after it.
    for after in [2, 3, u64::MAX] {
        let mut door = OldDoor::new(true);
        says(&mut door.v, &door.own[2].clone(), |edit| {
            edit.follows = Some(after)
        });
        let what = format!("made on {after}");
        meets(&what, true, &door, [WHOLE, WHOLE, NONE, WHOLE, WHOLE]);
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
