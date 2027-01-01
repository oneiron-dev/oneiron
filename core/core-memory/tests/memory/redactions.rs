use super::fixture::{
    Vault, agent, everyone, human, id, indexed_page_kind, kind, new_record, page, register, whole,
};
use core_memory::layout_ops::LayoutOpRow;
use core_memory::shapes::KIND_DOCUMENT_EDIT;
use core_memory::stored::{bytes, draft, read_whole};
use core_memory::text_ops::{
    KIND_DOCUMENT_OP, MAX_REDACTIONS_PER_OP, MOST_CHARS_OF_ONE_OP, OpRow, cursor_offset, op_key,
    op_rows, read_at,
};
use core_memory::*;
use core_rows::document::{CharId, DocumentId, DocumentOp, OpId, TextChange, TextCursor, Version};
use core_rows::layout::{DocumentLayout, LayoutChange, LayoutOp, LayoutStep};
use core_rows::scope::Moment;
use core_rows::store::{Batch, Draft, KindDecl, RowKey, View};
use core_scope::ScopeValue;

struct Journal {
    vault: Vault,
    kind: KindDecl,
    reader: ScopeValue,
    entity: EntityId,
}

impl Journal {
    fn create(mut vault: Vault, note: NewEntity, reader: ScopeValue) -> Self {
        let kind = indexed_page_kind();
        let (entity, batch) =
            put_entity_with_document(&vault.view(), &|_| true, &kind, &human(1), note).unwrap();
        vault.apply(&human(1), batch);
        Self {
            vault,
            kind,
            reader,
            entity,
        }
    }

    fn new(text: &str) -> Self {
        let mut vault = Vault::new();
        vault.handle.keep_index(LINEAGE_BY_SOURCE);
        let mut reader = everyone();
        reader.sights[0].floor = 9;
        Self::create(vault, page("journal", Some(text), vec![]), reader)
    }

    fn derive(&mut self, at: u64, source: &RowKey, text: &str) -> RowKey {
        self.vault.put(
            &agent(at),
            new_record(
                whole(),
                text,
                vec![source.clone()],
                &format!("derived-{at}"),
            ),
        )
    }

    fn sealed(&self, row: &RowKey) {
        let view = self.vault.view();
        assert_eq!(presence(&view, row), Some(PresenceState::Sealed));
        assert_eq!(
            lineage_of(&view, row).unwrap().sealed,
            Some(SealCause::SourceRedacted)
        );
        assert!(read_row(&view, &self.reader, row).is_none());
    }

    fn search(&self, key: &RowKey, word: &str, expected: bool) {
        let found = self.vault.word_rows(&self.reader, word, None, 20);
        assert_eq!(found.contains(key), expected, "{word} in {key:?}");
    }

    fn words(&self, present: &[&str], missing: &[&str]) {
        let key = entity_key(self.entity);
        for (expected, words) in [(true, present), (false, missing)] {
            for word in words {
                self.search(&key, word, expected);
            }
        }
    }

    fn head(&self) -> DocumentId {
        DocumentId::head(self.entity)
    }

    fn text(&self, expected: &str) {
        let view = self.vault.view();
        assert_eq!(
            read_document(&view, &self.reader, self.entity).as_deref(),
            Some(expected)
        );
        assert_eq!(read_at(&view, self.head(), None).unwrap().text, expected);
    }

    fn change(&mut self, at: u64, from: usize, to: usize, insert: &str) -> OpId {
        let view = self.vault.view();
        let current = read_at(&view, self.head(), None).unwrap();
        let change = TextChange {
            from: current.cursor(from),
            to: current.cursor(to),
            insert: insert.into(),
        };
        let (version, batch) = edit_text(
            &view,
            &self.kind,
            &human(at),
            self.head(),
            &current.version,
            vec![change],
            Source::UserStated,
            &[],
        )
        .unwrap();
        self.vault.apply(&human(at), batch);
        version.pin().expect("one head after a sequential change")
    }

    fn append(&mut self, at: u64, offset: usize, insert: &str) {
        let change = DocumentChange {
            offset,
            remove: 0,
            insert: insert.into(),
            source: Source::UserStated,
            written_from: vec![],
        };
        let batch = edit_document(
            &self.vault.view(),
            &self.kind,
            &human(at),
            self.entity,
            change,
        )
        .unwrap();
        self.vault.apply(&human(at), batch);
    }

    fn replace(&mut self, at: u64, kind: &KindDecl, key: &RowKey, text: &str) {
        let before = self.vault.view();
        let first = mark_of(&before, key).unwrap_or(Mark::Redacted { at: Moment(at) });
        let batch = redact(&before, kind, &human(at), key, text.into()).unwrap();
        self.vault.apply(&human(at), batch);
        assert_eq!(mark_of(&self.vault.view(), key), Some(first));
    }

    fn replace_op(&mut self, at: u64, op: OpId, text: &str) {
        self.replace(at, &kind(KIND_DOCUMENT_OP), &op_key(self.entity, op), text);
    }

    fn offsets(&self, op: OpId, positions: &[(u32, usize)]) {
        let view = self.vault.view();
        for &(index, expected) in positions {
            let cursor = TextCursor {
                after: Some(CharId { op, index }),
            };
            assert_eq!(
                cursor_offset(&view, self.head(), None, &cursor),
                Some(expected),
                "{cursor:?}"
            );
        }
    }

    fn original() -> (Self, OpId) {
        let mut j = Self::new("");
        let op = j.change(2, 0, 0, "secret");
        (j, op)
    }

    fn first_replacement(&mut self, op: OpId) {
        self.change(3, 6, 6, " tail");
        self.text("secret tail");
        self.replace_op(4, op, "[redacted]");
        self.text("[redacted] tail");
        self.change(5, 10, 10, " note");
        self.text("[redacted] note tail");
    }
}

#[test]
fn redacting_the_entity_and_the_edit_seals_only_their_own_derivatives() {
    let mut note = page("act-1/1", Some("nesting"), vec![]);
    note.label = "heron".into();
    note.fields.insert("habitat".into(), "marsh".into());
    let mut reader = everyone();
    reader.at = Moment(100);
    reader.sights[0].floor = 0;
    let mut j = Journal::create(Vault::new(), note, reader);
    let key = entity_key(j.entity);
    let edit = document_rows(&j.vault.view(), j.entity).pop().unwrap().0;
    let summary = j.derive(2, &key, "summary");
    let quote = j.derive(3, &edit, "quote");
    j.words(&["heron", "marsh", "nesting"], &[]);

    j.replace(4, &j.kind.clone(), &key, "bird");
    let view = j.vault.view();
    let body = view.get(&key).unwrap().body::<EntityBody>().unwrap();
    assert_eq!(body.label, "bird");
    assert_eq!(body.fields["habitat"], "bird");
    j.words(&["bird", "nesting"], &["heron", "marsh"]);
    j.sealed(&summary);
    assert_eq!(presence(&view, &quote), Some(PresenceState::Shown));

    j.replace(5, &kind(KIND_DOCUMENT_EDIT), &edit, "flying");
    let view = j.vault.view();
    let change = view.get(&edit).unwrap().body::<DocumentEdit>().unwrap();
    assert_eq!(change.insert, "flying");
    assert_eq!(document_text(&view, j.entity), "flying");
    j.words(&["bird", "flying"], &["nesting"]);
    j.sealed(&quote);
}

#[test]
fn op_redaction_covers_history_search_and_lineage_but_preserves_later_edits() {
    let mut j = Journal::new("opening ");
    let op = j.change(2, 8, 8, "orchid ");
    let source = op_key(j.entity, op);
    assert_eq!(j.vault.view().get(&source).unwrap().kind, KIND_DOCUMENT_OP);
    j.append(3, "opening orchid ".len(), "cedar");
    let next = read_at(&j.vault.view(), j.head(), None).unwrap();
    assert_eq!(next.text, "opening orchid cedar");
    let excerpt = j.derive(4, &source, "excerpt of orchid");
    j.text("opening orchid cedar");
    j.words(&["orchid", "cedar"], &[]);
    j.search(&excerpt, "excerpt", true);

    j.replace_op(5, op, "[redacted-longer] ");
    let after = "opening [redacted-longer] cedar";
    j.text(after);
    let pin = Version::of([op]);
    let old = read_document_at(&j.vault.view(), &j.reader, j.head(), Some(&pin)).unwrap();
    assert_eq!(old.text, "opening [redacted-longer] ");
    j.words(&["opening", "redacted", "cedar"], &["orchid"]);
    j.sealed(&excerpt);
    j.search(&excerpt, "excerpt", false);
    j.append(6, after.len(), " willow");
    j.text("opening [redacted-longer] cedar willow");

    let later = next.version.pin().unwrap();
    let key = op_key(j.entity, later);
    let mut forged: OpRow = j.vault.view().get(&key).unwrap().body().unwrap();
    forged.op.insert = "forged-injection".into();
    for emptied in [0, 5] {
        forged.op.emptied = emptied;
        let mut vault = Vault::new();
        let row = draft(key.clone(), KIND_DOCUMENT_OP, whole(), &forged);
        vault.apply(&human(7), Batch::new().put(row));
        let view = vault.view();
        assert!(!op_rows(&view, j.entity).contains_key(&later));
        assert!(
            redact(
                &view,
                &kind(KIND_DOCUMENT_OP),
                &human(8),
                &key,
                "blocked".into()
            )
            .is_err()
        );
    }
}

#[test]
fn removing_replacements_preserves_newest_first_order_and_cursor_offsets() {
    // Each replacement has its own character IDs. The last positions of "secret",
    // "[redacted]" and "[gone]" are 5, 15 and 21 on the same operation.
    let (mut j, op) = Journal::original();
    j.first_replacement(op);
    j.replace_op(6, op, "[gone]");
    j.text("[gone] note tail");
    j.words(&["gone", "note", "tail"], &["redacted", "secret"]);
    j.change(7, 6, 6, " mid");
    j.text("[gone] mid note tail");
    j.replace_op(8, op, "");
    j.text(" mid note tail");
    j.offsets(op, &[(21, 0), (15, " mid".len()), (5, " mid note".len())]);

    let (mut j, op) = Journal::original();
    j.first_replacement(op);
    j.replace_op(6, op, "");
    j.text(" note tail");
    j.offsets(op, &[(15, 0), (5, " note".len())]);
    j.words(&["note", "tail"], &["redacted", "secret"]);
}

#[test]
fn redaction_never_restores_a_deleted_original_or_replacement() {
    let (mut j, op) = Journal::original();
    j.change(3, 6, 6, " tail");
    j.change(4, 0, 6, "");
    j.text(" tail");
    for (at, replacement) in [(5, "[redacted]"), (6, "[gone]")] {
        j.replace_op(at, op, replacement);
        j.text(" tail");
        j.words(&["tail"], &["secret", "redacted", "gone"]);
    }

    let (mut j, op) = Journal::original();
    j.first_replacement(op);
    j.change(6, 0, 10, "");
    j.text(" note tail");
    j.replace_op(7, op, "[gone]");
    j.text(" note tail");
    j.words(&["note", "tail"], &["redacted", "gone", "secret"]);
}

#[test]
fn concurrent_delete_of_the_original_preserves_generation_order_on_arrival() {
    let (mut a, op) = Journal::original();
    let (mut b, original) = Journal::original();
    assert_eq!((a.entity, op), (b.entity, original));
    a.first_replacement(op);
    let delete = b.change(6, 0, 6, "");
    let key = op_key(b.entity, delete);
    let row = b.vault.view().get(&key).unwrap();
    let kinds = register(vec![a.kind.clone()]);
    let arrived = Draft::new(key.clone(), row.kind.clone(), row.place, row.body.clone());
    a.vault.apply(&human(7), Batch::new().put(arrived));
    a.vault
        .apply(&human(7), index_arrived(&a.vault.view(), &key, &kinds));
    a.text(" note tail");
    a.offsets(op, &[(15, 0), (5, " note".len())]);
    a.words(&["note", "tail"], &["redacted", "secret"]);
}

#[test]
fn the_longest_op_accepts_one_redaction_plus_the_split_limit() {
    let mut j = Journal::new("");
    let op = j.change(2, 0, 0, &"x".repeat(MOST_CHARS_OF_ONE_OP as usize));
    for n in 1..=MAX_REDACTIONS_PER_OP + 1 {
        let label = format!("[r{n}]");
        j.replace_op(2 + n as u64, op, &label);
        j.text(&label);
    }
    let result = redact(
        &j.vault.view(),
        &kind(KIND_DOCUMENT_OP),
        &human(100),
        &op_key(j.entity, op),
        "[too-many]".into(),
    );
    assert_eq!(result.unwrap_err().word, words::NOT_REDACTABLE);
}

#[test]
fn positional_op_rows_keep_legacy_bytes_and_reject_noncanonical_suffixes() {
    let document = DocumentId::head(EntityId(id("wire-entity")));
    let writer = human(10).writer;
    let source = Source::UserStated;
    let at = Moment(10);
    let text = |whole: Option<u64>, redaction_splits: Vec<u32>| {
        let (insert, emptied) = if redaction_splits.is_empty() {
            ("hello", 0)
        } else {
            ("[gone]", 16)
        };
        OpRow {
            op: DocumentOp {
                document,
                cause: Version::default(),
                after: None,
                insert: insert.into(),
                delete: vec![],
                emptied,
                opens_fork: false,
            },
            writer,
            source,
            at,
            whole,
            redaction_splits,
        }
    };
    let layout = LayoutOp {
        document,
        layout: DocumentLayout::Map,
        cause: Version::default(),
        change: LayoutChange::Step(LayoutStep::Joins),
    };
    for with_whole in [false, true] {
        for split in [false, true] {
            let op = text(
                with_whole.then_some(3),
                if split { vec![6] } else { vec![] },
            );
            let row = LayoutOpRow {
                op: layout.clone(),
                writer,
                source,
                at,
                whole: with_whole.then_some(2),
                redaction_splits: if split { vec![4] } else { vec![] },
            };
            assert_eq!(read_whole::<OpRow>(&bytes(&op)), Some(op));
            assert_eq!(read_whole::<LayoutOpRow>(&bytes(&row)), Some(row));
        }
    }

    let base = text(None, vec![]);
    let four = bytes(&base);
    let five = bytes(&text(Some(3), vec![]));
    let six = bytes(&text(None, vec![6]));
    assert_eq!(
        four,
        postcard::to_allocvec(&(&base.op, writer, source, at)).unwrap()
    );
    assert_eq!(
        five,
        postcard::to_allocvec(&(&base.op, writer, source, at, Some(3u64))).unwrap()
    );
    for (body, suffix) in [
        (&four, &[0][..]),
        (&four, &[0, 0]),
        (&five, &[0]),
        (&six, &[0x99]),
    ] {
        assert!(read_whole::<OpRow>(&[body.as_slice(), suffix].concat()).is_none());
    }
    for suffix in [&[2][..], &[1], &[0, 2, 6]] {
        let malformed = [four.as_slice(), suffix].concat();
        assert!(postcard::from_bytes::<OpRow>(&malformed).is_err());
        assert!(read_whole::<OpRow>(&malformed).is_none());
    }
}
