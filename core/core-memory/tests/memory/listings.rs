use super::access::archived;
use super::fixture::{Vault, everyone, human, id, record, whole};
use core_base::register::Name;
use core_memory::read::{ENTITY_BY_KIND, RECORD_BY_KIND};
use core_memory::*;
use core_rows::scope::{Axis, Place, level};
use core_rows::store::{Batch, ROWS_A_LOOK, Row, RowIndex, RowKey, View};
use std::cell::Cell;

const NOTE: Name = Name::new("test.note");
const OTHER: Name = Name::new("test.other");

struct Meter<'a> {
    view: &'a dyn View,
    cut: usize,
    reads: Cell<usize>,
    ranges: Cell<usize>,
    checks: Cell<usize>,
    indexed: Cell<usize>,
}
impl<'a> Meter<'a> {
    fn new(view: &'a dyn View) -> Self {
        Self {
            view,
            cut: usize::MAX,
            reads: Cell::default(),
            ranges: Cell::default(),
            checks: Cell::default(),
            indexed: Cell::default(),
        }
    }
}
impl View for Meter<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        let row = self.view.get(key)?;
        self.reads.set(self.reads.get() + 1);
        Some(row)
    }
    fn seq(&self) -> u64 {
        self.view.seq()
    }
    fn scan(&self, table: &Name, _: &[u8]) -> Vec<(Vec<u8>, Row)> {
        panic!("unbounded scan of {table:?}")
    }
    fn scan_range(
        &self,
        table: &Name,
        from: &[u8],
        to: Option<&[u8]>,
        limit: usize,
    ) -> Vec<(Vec<u8>, Row)> {
        assert!(limit <= ROWS_A_LOOK);
        self.ranges.set(self.ranges.get() + 1);
        let rows = self.view.scan_range(table, from, to, limit);
        self.reads.set(self.reads.get() + rows.len());
        rows
    }
    fn indexed_entries(
        &self,
        index: &RowIndex,
        from: (&[u8], &[u8]),
        to: Option<&[u8]>,
        limit: usize,
    ) -> Option<Vec<(Vec<u8>, Vec<u8>, Row)>> {
        let entries = self.view.indexed_entries(index, from, to, limit)?;
        self.indexed.set(self.indexed.get() + 1);
        Some(entries)
    }
    fn past_deadline(&self) -> bool {
        let check = self.checks.get();
        self.checks.set(check + 1);
        check >= self.cut
    }
}

fn sorted_entities(n: usize) -> Vec<EntityId> {
    let mut ids: Vec<_> = (0..n).map(|i| EntityId::of(&[&i.to_be_bytes()])).collect();
    ids.sort();
    ids
}

fn all(view: &dyn View) -> Vec<Seen> {
    view.scan(&TABLE_ENTITY, b"")
        .into_iter()
        .map(|(key, row)| Seen {
            key: RowKey::new(TABLE_ENTITY, key),
            row,
        })
        .collect()
}

#[test]
fn pages_refill_across_hidden_rows_and_counts_use_bounded_ranges() {
    let mut v = Vault::new();
    let mut batch = Batch::new();
    for (i, entity) in sorted_entities(256).into_iter().enumerate() {
        let mut body = EntityBody::new(if i % 4 == 1 { OTHER } else { NOTE }, format!("row {i}"));
        if !(8..248).contains(&i) || i % 4 == 0 {
            body.level = level::PRIVATE
        }
        if i % 4 == 2 {
            batch = batch.put(archived(&entity_key(entity)))
        }
        batch = batch.put(entity_draft(entity, whole(), &body));
    }
    v.apply(&human(2), batch);
    let snapshot = v.view();
    let mut scope = everyone();
    scope.sights[0].floor = level::PUBLIC;
    let filter = Filter {
        kinds: vec![NOTE],
        ..Filter::default()
    };
    let candidates: Vec<_> = all(&snapshot)
        .into_iter()
        .filter(|s| s.row.kind == NOTE && !is_archived(&snapshot, &s.key))
        .collect();
    let visible: Vec<_> = candidates
        .iter()
        .filter(|s| read_row(&snapshot, &scope, &s.key).is_some())
        .cloned()
        .collect();
    assert_eq!((visible.len(), candidates.len()), (60, 128));
    for limit in [5, 7, 0, visible.len()] {
        let size = if limit == 0 { visible.len() } else { limit };
        let mut after = None;
        let mut expected = visible.chunks(size).peekable();
        while let Some(chunk) = expected.next() {
            let view = Meter::new(&snapshot);
            let (page, next) =
                read_page(&view, &scope, &TABLE_ENTITY, &filter, after.as_ref(), limit);
            assert_eq!(page, chunk);
            assert_eq!(next.is_some(), expected.peek().is_some());
            if let Some(cursor) = &next {
                // A wider reader exposes any hidden keys the cursor skipped.
                let last = &chunk.last().unwrap().key;
                let position = candidates.partition_point(|s| &s.key <= last);
                let broad = everyone();
                let resume = |after, limit| {
                    read_page(&snapshot, &broad, &TABLE_ENTITY, &filter, after, limit)
                };
                assert_eq!(resume(None, position).1.as_ref(), Some(cursor));
                assert_eq!(resume(Some(cursor), 0).0, &candidates[position..]);
            }
            assert!(view.ranges.get() > 0);
            if limit == 5 {
                assert!(view.reads.get() <= 3 * (8 + 4 * (limit + 1)))
            }
            after = next;
        }
    }
    let none = core_scope::ScopeValue::nothing(scope.reader, scope.at);
    assert_eq!(
        read_page(&snapshot, &none, &TABLE_ENTITY, &filter, None, 5),
        (vec![], None)
    );
    let view = Meter::new(&snapshot);
    assert_eq!(
        narrowed::read_rows(&view, &TABLE_ENTITY, &filter, 5),
        &candidates[..5]
    );
    assert!(view.ranges.get() > 0 && view.reads.get() <= 15);
    let view = Meter::new(&snapshot);
    assert_eq!(
        count_rows(&view, &scope, &TABLE_ENTITY, &filter),
        visible.len()
    );
    assert!(view.ranges.get() > 1);
    let view = Meter::new(&snapshot);
    assert_eq!(
        narrowed::count_rows(&view, &TABLE_ENTITY, &filter),
        candidates.len()
    );
    assert!(view.ranges.get() > 1);
}

#[test]
fn an_interrupted_listing_returns_the_complete_visible_prefix_without_retrying() {
    let mut v = Vault::new();
    let n = 4 * (ROWS_A_LOOK + 1);
    let here = Place {
        project: Axis::One(id("here")),
        ..whole()
    };
    let mut batch = Batch::new();
    for (i, entity) in sorted_entities(n).into_iter().enumerate() {
        let place = if i == 1 { whole() } else { here };
        let mut body = EntityBody::new(if i % 4 == 1 { OTHER } else { NOTE }, format!("row {i}"));
        if i > 1 && i < n - 1 {
            body.level = level::PRIVATE
        }
        batch = batch.put(entity_draft(entity, place, &body));
    }
    v.handle.keep_index(ENTITY_BY_KIND);
    v.apply(&human(1), batch);
    let snapshot = v.view();
    let full = all(&snapshot);
    let filter = Filter {
        inside: Some(here),
        ..Filter::default()
    };
    let mut public = everyone();
    public.sights[0].floor = level::PUBLIC;
    let lots = n.div_ceil(ROWS_A_LOOK);
    for cut in 0..=lots {
        let view = Meter {
            cut,
            ..Meter::new(&snapshot)
        };
        let observed = read_rows(&view, &public, &TABLE_ENTITY, &filter, 0);
        let expected: Vec<_> = full
            .iter()
            .take(cut * ROWS_A_LOOK)
            .enumerate()
            .filter_map(|(i, row)| (i == 0 || i == n - 1).then_some(row.clone()))
            .collect();
        assert_eq!(observed, expected, "scan cut {cut}");
        assert_eq!(view.ranges.get(), cut);
        assert_eq!(view.checks.get(), (cut + 1).min(lots));
    }

    let filter = Filter {
        kinds: vec![NOTE, OTHER],
        ..Filter::default()
    };
    let lots: usize = [n / 4, 3 * n / 4]
        .map(|count| count / ROWS_A_LOOK + 1)
        .into_iter()
        .sum();
    for cut in 0..=lots {
        let view = Meter {
            cut,
            ..Meter::new(&snapshot)
        };
        let rows = read_rows(&view, &everyone(), &TABLE_ENTITY, &filter, 0);
        assert_eq!(view.ranges.get(), 0);
        assert_eq!(view.indexed.get(), cut);
        assert_eq!(view.checks.get(), (cut + 1).min(lots));
        assert_eq!(rows.is_empty(), cut < 2);
        assert_eq!(rows.len() == n, cut == lots);
        assert_eq!(rows, &full[..rows.len()], "index cut {cut}");
    }
    let view = Meter::new(&snapshot);
    for filter in [Filter::default(), filter] {
        assert_eq!(
            read_rows(&view, &everyone(), &TABLE_ENTITY, &filter, 0),
            full
        );
    }
    assert!(view.ranges.get() > 3 && view.indexed.get() > 3);
}

#[test]
fn repeated_kinds_never_cost_a_page_slot_in_the_indexed_paths() {
    let mut v = Vault::new();
    v.handle.keep_index(ENTITY_BY_KIND);
    v.handle.keep_index(RECORD_BY_KIND);
    let mut batch = Batch::new();
    for (kind, label) in [(NOTE, "one"), (NOTE, "two"), (OTHER, "three")] {
        let id = entity_id(&kind, label.as_bytes());
        batch = batch.put(entity_draft(id, whole(), &EntityBody::new(kind, label)));
    }
    v.apply(&human(1), batch);
    let key = record(&mut v, 2, "hello", "only");
    let snapshot = v.view();
    let view = Meter::new(&snapshot);
    let list = |table: &Name, kinds, limit| {
        read_rows(
            &view,
            &everyone(),
            table,
            &Filter {
                kinds,
                ..Filter::default()
            },
            limit,
        )
    };
    let entities = all(&snapshot);
    assert_eq!(entities.len(), 3);
    assert_eq!(
        list(&TABLE_ENTITY, vec![NOTE, NOTE, OTHER, NOTE], 0),
        entities
    );
    assert_eq!(list(&TABLE_ENTITY, vec![NOTE, OTHER], 0), entities);
    let notes: Vec<_> = entities
        .into_iter()
        .filter(|s| s.row.kind == NOTE)
        .collect();
    assert_eq!(notes.len(), 2);
    assert_eq!(list(&TABLE_ENTITY, vec![NOTE, NOTE], 2), notes);
    let kind = shapes::KIND_RECORD;
    let records = list(&key.table, vec![kind.clone(), kind], 0);
    assert_eq!(
        records.into_iter().map(|r| r.key).collect::<Vec<_>>(),
        [key]
    );
    assert_eq!(view.ranges.get(), 0);
    assert_eq!(view.indexed.get(), 6);
}

#[test]
fn a_record_cursor_never_selects_a_claim_even_if_it_sorts_later() {
    use super::fixture::{claim, new_claim, note_kind, record_at, sees};
    use core_rows::memory::{TABLE_CLAIM, TABLE_RECORD};
    let mut v = Vault::new();
    let project = |name| Place {
        project: Axis::One(id(name)),
        ..whole()
    };
    let here = project("seen");
    let away = project("hidden");
    let scope = sees(&[here]);
    let mut visible = Vec::new();
    for i in 0..12 {
        let at = 100 + i;
        let place = if i % 3 == 0 { here } else { away };
        let row = record_at(
            &mut v,
            &human(at),
            place,
            &format!("note {i}"),
            vec![],
            &format!("act-{at}/1"),
        );
        if place == here {
            visible.push(row);
        }
    }
    visible.sort();
    let before = v.view();
    let all = Filter::default();
    let (first, cursor) = read_page(&before, &scope, &TABLE_RECORD, &all, None, 3);
    let cursor = cursor.unwrap();
    let (rest, end) = read_page(&before, &scope, &TABLE_RECORD, &all, Some(&cursor), 3);
    assert_eq!((first.len(), rest.len(), end), (3, 1, None));
    let named = first.last().unwrap().key.clone();
    let pages = [first, rest].concat();
    assert_eq!(pages, read_rows(&before, &scope, &TABLE_RECORD, &all, 0));
    assert_eq!(
        pages.iter().map(|r| r.key.clone()).collect::<Vec<_>>(),
        visible
    );
    let cx = human(200);
    let note = note_kind();
    for n in 0..8 {
        let subject = entity_id(&note.name, &[b's', n]);
        let body = EntityBody::new(note.name.clone(), "a subject");
        v.apply(
            &cx,
            put_entity(&v.view(), &note, &cx, subject, here, &body, &[]).unwrap(),
        );
        let mut next = new_claim(subject, "test.lives_in", &format!("town {n}"), "claim");
        next.origin = vec![b'c', n];
        next.place = here;
        claim(&mut v, &cx, next);
    }
    let after = v.view();
    let claims = read_rows(&after, &scope, &TABLE_CLAIM, &all, 0);
    assert_eq!(claims.len(), 8);
    assert!(claims.iter().any(|claim| claim.key.key > named.key));
    for view in [&before, &after] {
        assert_eq!(
            read_page(view, &scope, &TABLE_CLAIM, &all, Some(&cursor), 3),
            (Vec::new(), None)
        );
    }
    assert_eq!(
        read_page(&after, &scope, &TABLE_RECORD, &all, None, 0),
        (pages, None)
    );
}
