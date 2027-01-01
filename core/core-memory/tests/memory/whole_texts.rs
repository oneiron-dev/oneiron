use super::fixture::{Vault, human, id, page, page_kind};
use super::text_ops::{edit, op_rows_of, read, replace, two_machines};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_memory::shapes::{TABLE_DOCUMENT, TABLE_LINEAGE};
use core_memory::text_ops::{MOST_CHARS_OF_ONE_OP, op_key, op_of_key, read_at, read_written};
use core_memory::*;
use core_rows::document::{DocumentId, DocumentRead, Version};
use core_rows::scope::Moment;
use core_rows::store::{Batch, Row, RowKey, Stamp, View, Want};
use proofs_harness::proptest::prelude::*;
use proofs_harness::two_copies::{self, Apart};
use proofs_harness::{claim, join};
use std::collections::{BTreeMap, BTreeSet};

fn the_page() -> DocumentId {
    DocumentId::head(entity_id(&page_kind().name, b"act-1/page"))
}

fn rewritten(view: &dyn View, cx: &WriteContext, text: Option<&str>) -> Batch {
    let new = page("act-1/page", text, vec![]);
    let put = put_entity_with_document(view, &|_| true, &page_kind(), cx, new);
    put.expect("the page is put").1
}

fn named(view: &dyn View) -> Version {
    let (_, body) = read_entity(view, &the_page().entity).expect("the page");
    body.text_version.expect("a named text")
}

#[derive(Clone, Default)]
struct Rows(BTreeMap<RowKey, Row>);

impl View for Rows {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.0.get(key).cloned()
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let under = |key: &RowKey| key.table == *table && key.key.starts_with(prefix);
        let rows = self.0.iter().filter(|(key, _)| under(key));
        rows.map(|(key, row)| (key.key.clone(), row.clone()))
            .collect()
    }
    fn seq(&self) -> u64 {
        0
    }
}

/// A text put whole: its words, the texts it was put after, and the marks it took out.
#[derive(Clone)]
struct Text {
    words: String,
    after: BTreeSet<Version>,
    over: BTreeSet<char>,
}

#[derive(Clone)]
struct Page {
    machine: Id,
    clock: u64,
    rows: Rows,
    /// Every text put whole, by its version.
    texts: BTreeMap<Version, Text>,
    /// The text each mark was typed on.
    marks: BTreeMap<char, Version>,
    /// Every version read, with what it read.
    read: BTreeMap<Version, String>,
}

#[derive(Clone, Debug)]
enum Act {
    Whole,
    Row,
    Typed(usize, usize),
}

fn words_of(text: &str) -> String {
    text.chars().filter(char::is_ascii).collect()
}

fn marks_of(text: &str) -> BTreeSet<char> {
    text.chars().filter(|sign| !sign.is_ascii()).collect()
}

impl Page {
    fn at(&self, version: Option<&Version>) -> Option<DocumentRead> {
        read_at(&self.rows, the_page(), version)
    }

    fn sign(&self, laptop: char, mac: char) -> char {
        let first = if self.machine == id("mac") {
            mac
        } else {
            laptop
        };
        char::from_u32(first as u32 + self.clock as u32).unwrap()
    }

    // Each text records all its predecessors, so successors of any
    // candidate also descend from the named text.
    fn stands(&self) -> Option<Version> {
        let named = named(&self.rows);
        let mut latest = self.texts.iter().filter(|(v, put)| {
            (*v == &named || put.after.contains(&named))
                && !self.texts.values().any(|other| other.after.contains(*v))
        });
        let (version, _) = latest.next()?;
        latest.next().is_none().then(|| version.clone())
    }

    fn marks_with(&self, stands: &Version) -> BTreeSet<char> {
        let text = &self.texts[stands];
        let shows = |mark: &char, on: &Version| {
            (on == stands || text.after.contains(on)) && !text.over.contains(mark)
        };
        let marks = self.marks.iter().filter(|(mark, on)| shows(mark, on));
        marks.map(|(mark, _)| *mark).collect()
    }

    fn land(&mut self, batch: Batch) -> DocumentRead {
        let told = read_written(&self.rows, &batch, the_page().entity);
        let stamp = Stamp {
            who: human(self.clock).writer.id,
            when: Moment(self.clock),
            basis: id("act"),
            machine: self.machine,
        };
        for want in batch.wants {
            if let Want::Put(draft) = want
                && [TABLE_DOCUMENT, TABLE_ENTITY, TABLE_LINEAGE].contains(&draft.key.table)
            {
                let (key, row) = draft.stamped(&stamp);
                self.rows.0.insert(key, row);
            }
        }
        let head = self.at(None).expect("the page reads");
        assert_eq!(told.as_ref(), Some(&head), "a write tells what will read");
        self.read.insert(head.version.clone(), head.text.clone());
        head
    }

    fn put(&mut self, words: String) {
        let (mut after, mut over) = (BTreeSet::new(), BTreeSet::new());
        if !self.texts.is_empty() {
            let below = self.stands().expect("one text stands");
            over = self.marks_with(&below);
            over.extend(self.texts[&below].over.iter());
            after = self.texts[&below].after.clone();
            after.insert(below);
        }
        let head = self.land(rewritten(&self.rows, &human(self.clock), Some(&words)));
        assert_eq!(head.text, words, "a text put whole reads, and nothing else");
        let version = named(&self.rows);
        assert_eq!(
            version, head.version,
            "the row names the text it was put with"
        );
        self.texts.insert(version, Text { words, after, over });
    }

    fn type_a_mark(&mut self, version: usize, offset: usize) {
        let pin = self.read.keys().nth(version % self.read.len()).unwrap();
        let there = self.at(Some(pin)).expect("a version read before");
        let mut text: Vec<char> = there.text.chars().collect();
        let at = offset % (text.len() + 1);
        let mark = self.sign('\u{2460}', '\u{24d0}');
        text.insert(at, mark);
        let (version, batch) = edit_text(
            &self.rows,
            &page_kind(),
            &human(self.clock),
            the_page(),
            pin,
            vec![replace(&there, at, at, &mark.to_string())],
            Source::UserStated,
            &[],
        )
        .expect("an edit at a version read before is taken");
        let (_, made) = batch
            .wants
            .iter()
            .find_map(|want| match want {
                Want::Put(draft) => op_of_key(&draft.key),
                _ => None,
            })
            .expect("the operation of the edit");
        let words = words_of(&there.text);
        let (on, _) = self
            .texts
            .iter()
            .find(|(_, put)| put.words == words)
            .unwrap();
        self.marks.insert(mark, on.clone());
        self.land(batch);
        let answered = self.at(Some(&version)).expect("the version answered");
        assert!(
            answered.text.contains(mark),
            "a version that holds the edit"
        );
        self.read.insert(version, answered.text);
        self.read
            .insert(Version::of([made]), text.into_iter().collect());
    }

    fn reads_meanwhile(&self) {
        let head = self.at(None).expect("the page reads while rows arrive");
        let words = words_of(&head.text);
        assert!(
            self.texts.values().any(|text| text.words == words),
            "{words:?} is no text"
        );
        let named = named(&self.rows);
        let waits = head.waiting.contains(&named.heads[0]);
        assert!(
            waits || self.at(Some(&named)).is_some(),
            "missing in silence"
        );
    }
}

impl Apart for Page {
    type Copy = Page;
    type Move = Act;
    type Sent = Page;
    type Shown = (DocumentRead, Version);

    fn start() -> (Page, Page) {
        let mut laptop = Page {
            machine: id("laptop"),
            clock: 0,
            rows: Rows::default(),
            texts: BTreeMap::new(),
            marks: BTreeMap::new(),
            read: BTreeMap::new(),
        };
        laptop.put("AAA".into());
        let mut mac = Page {
            machine: id("mac"),
            ..laptop.clone()
        };
        Page::make(&mut laptop, &Act::Whole);
        Page::make(&mut mac, &Act::Whole);
        let (from_laptop, from_mac) = (Page::send(&laptop), Page::send(&mac));
        Page::receive(&mut laptop, &from_mac);
        Page::receive(&mut mac, &from_laptop);
        (laptop, mac)
    }

    fn moves() -> BoxedStrategy<Act> {
        let typed = (0..64_usize, 0..8_usize).prop_map(|(at, offset)| Act::Typed(at, offset));
        prop_oneof![Just(Act::Whole), Just(Act::Row), typed].boxed()
    }

    fn make(copy: &mut Page, by: &Act) {
        copy.clock += 1;
        match by {
            Act::Whole => {
                let words = copy.sign('A', 'a').to_string().repeat(3);
                copy.put(words);
            }
            Act::Row => {
                let before = copy.at(None);
                let row = rewritten(&copy.rows, &human(copy.clock), None);
                let head = copy.land(row);
                assert_eq!(before, Some(head), "a row put alone changes no text");
            }
            Act::Typed(version, offset) => copy.type_a_mark(*version, *offset),
        }
    }

    fn send(copy: &Page) -> Page {
        copy.clone()
    }

    // The two copies receive the row naming the text and its operations in opposite orders.
    fn receive(copy: &mut Page, sent: &Page) {
        copy.texts.extend(sent.texts.clone());
        copy.marks.extend(sent.marks.clone());
        let mut rows: Vec<(&RowKey, &Row)> = sent.rows.0.iter().collect();
        if copy.machine == id("mac") {
            rows.reverse();
        }
        let order = |row: &Row| (row.stamp.when, row.stamp.machine, row.version());
        for (key, row) in rows {
            let held = copy.rows.0.get(key);
            if held.is_none_or(|held| order(row) > order(held)) {
                copy.rows.0.insert(key.clone(), row.clone());
                copy.reads_meanwhile();
            }
        }
        copy.read.extend(sent.read.clone());
    }

    fn shown(copy: &Page) -> (DocumentRead, Version) {
        (copy.at(None).expect("the page reads"), named(&copy.rows))
    }

    fn rules(copy: &Page) -> Result<(), String> {
        let head = copy.at(None).ok_or("the page reads")?;
        let stands = copy.stands().ok_or("one text stands")?;
        let words = words_of(&head.text) == copy.texts[&stands].words;
        claim(
            words,
            "the head reads the text that stands, whole and alone",
        )?;
        let marks = marks_of(&head.text) == copy.marks_with(&stands);
        claim(marks, "with the marks typed on it, and none of another's")?;
        let settled = head.waiting.is_empty() && head.skipped.is_empty();
        claim(settled, "nothing waits where every row is here")?;
        for (version, text) in &copy.read {
            let read = copy.at(Some(version));
            let kept = read.is_some_and(|read| read.text == *text);
            claim(kept, "a version reads what it read, word for word")?;
        }
        let batch = rewritten(&copy.rows, &human(copy.clock + 1), Some("further"));
        let further = read_written(&copy.rows, &batch, the_page().entity);
        let taken = further.is_some_and(|read| read.text == "further");
        claim(taken, "a further text is taken, and reads as it was put")
    }
}

join!(h2_a_page_written_on_two_machines_reads_the_text_that_stands: two_copies::converge::<Page>());

fn writer(label: &str, at: u64) -> WriteContext {
    let mut cx = human(at);
    cx.writer.id = id(label);
    cx
}

fn put(v: &mut Vault, cx: &WriteContext, text: Option<&str>) -> Batch {
    let batch = rewritten(&v.view(), cx, text);
    v.apply(cx, batch.clone());
    batch
}

fn entity_row_of(batch: &Batch) -> Batch {
    let rows = batch.wants.iter();
    rows.fold(Batch::new(), |rows, want| match want {
        Want::Put(row) if row.key.table == TABLE_ENTITY => rows.put(row.clone()),
        _ => rows,
    })
}

fn long() -> String {
    "word ".repeat(MOST_CHARS_OF_ONE_OP as usize / 4)
}

fn arrive_in_parts(v: &mut Vault, from: &mut Vault, before: &str) -> String {
    let cx = human(20);
    let doc = the_page();
    let batch = put(from, &cx, Some(&long()));
    let last = op_key(doc.entity, named(&from.view()).heads[0]);
    let (mut part, mut rest) = (entity_row_of(&batch), Batch::new());
    for want in op_rows_of(&batch).wants {
        match want {
            Want::Put(row) if row.key == last => rest = rest.put(row),
            Want::Put(row) => part = part.put(row),
            _ => {}
        }
    }
    assert_eq!((part.wants.len(), rest.wants.len()), (2, 1));
    v.apply(&cx, part);
    let waiting = read(v, doc, None);
    assert_eq!(waiting.text, before);
    assert_eq!(waiting.waiting, named(&v.view()).heads);
    v.apply(&cx, rest);
    let full = read(v, doc, None);
    assert!(full.waiting.is_empty());
    full.text
}

#[test]
fn a_named_text_that_has_not_arrived_whole_waits_by_its_name() {
    let (mut a, mut b, _) = two_machines("the first words");
    put(&mut a, &human(19), Some("rewritten here"));
    assert_eq!(arrive_in_parts(&mut a, &mut b, "rewritten here"), long());
}

#[test]
fn a_part_of_a_text_is_left_out_where_no_whole_one_is_here() {
    let (mut a, mut b) = (Vault::new(), Vault::new());
    for v in [&mut a, &mut b] {
        put(v, &human(10), None);
    }
    let empty = read(&a, the_page(), None);
    let typed = vec![replace(&empty, 0, 0, "typed here")];
    edit(&mut a, 19, the_page(), &empty.version, typed);
    assert!(arrive_in_parts(&mut a, &mut b, "typed here").contains(&long()));
}

#[test]
fn of_two_texts_put_after_the_named_one_the_later_reads() {
    let (mut a, mut b, doc) = two_machines("the first words");
    let line = put(&mut a, &human(40), None);
    let (mut c, _, _) = two_machines("the first words");
    let earlier = put(&mut b, &writer("birch", 20), Some("the earlier"));
    let later = put(&mut c, &writer("cedar", 21), Some("the later"));
    let all = [
        op_rows_of(&earlier),
        op_rows_of(&later),
        entity_row_of(&line),
    ];
    for (v, order) in [
        (&mut a, [0, 1, 2]),
        (&mut b, [2, 1, 0]),
        (&mut c, [1, 2, 0]),
    ] {
        for rows in order {
            v.apply(&human(40), all[rows].clone());
        }
        assert_eq!(read(v, doc, None).text, "the later");
    }
}

#[test]
fn of_two_texts_an_entity_was_born_with_apart_the_named_one_reads() {
    let (mut a, mut b) = (Vault::new(), Vault::new());
    let on_a = put(&mut a, &writer("alder", 10), Some("born here"));
    let on_b = put(&mut b, &writer("birch", 11), Some("born there"));
    a.apply(&human(11), op_rows_of(&on_b).and(entity_row_of(&on_b)));
    b.apply(&human(10), op_rows_of(&on_a));
    for v in [&a, &b] {
        assert_eq!(read(v, the_page(), None).text, "born there");
    }
}

#[test]
fn an_entity_that_names_no_text_reads_as_before() {
    let (mut a, mut b, doc) = two_machines("the first words");
    let (row, mut body) = read_entity(&a.view(), &doc.entity).expect("the page");
    body.text_version = None;
    let older = entity_draft(doc.entity, row.place, &body);
    let fields = (&body.kind, &body.label, &body.fields, body.level);
    let bytes = postcard::to_allocvec(&fields).unwrap();
    assert_eq!(
        older.body, bytes,
        "a row that names none is written as before"
    );
    assert_eq!(postcard::from_bytes::<EntityBody>(&bytes).unwrap(), body);
    let r = read(&a, doc, None);
    let here = vec![replace(&r, 0, 0, "here ")];
    let (_, here) = edit(&mut a, 20, doc, &r.version, here);
    let there = vec![replace(&r, 15, 15, " there")];
    let (_, there) = edit(&mut b, 21, doc, &r.version, there);
    a.apply(&human(21), op_rows_of(&there));
    b.apply(&human(20), op_rows_of(&here));
    b.apply(&human(22), Batch::new().put(older));
    for v in [&a, &b] {
        assert_eq!(read(v, doc, None).text, "here the first words there");
    }
}
#[test]
fn a_whole_splice_counts_scalars_and_anchors_each_piece_to_the_previous_one() {
    use core_memory::shapes::DocumentEdit;
    use core_memory::text_ops::Loaded;
    use core_rows::document::{CharId, CharSpan};
    let mut v = Vault::new();
    let document = super::text_ops::a_page(&mut v, "boundary", "x");
    let view = v.view();
    let loaded = Loaded::of(&view, document.entity);
    let cx = human(20);
    let base = read(&v, document, None);
    let deleted = base.places[0];
    let width = 65_536;
    assert_eq!(MOST_CHARS_OF_ONE_OP as usize, width);
    for count in [0, 1, width - 1, width, width + 1, 2 * width, 2 * width + 1] {
        let insert = "aβ树🌲".chars().cycle().take(count).collect();
        let edit = DocumentEdit {
            entity: document.entity,
            offset: 0,
            remove: 1,
            insert,
            writer: cx.writer,
            source: Source::UserStated,
            follows: None,
        };
        let pieces = loaded.ops_for_splice(&view, &edit, &cx, true).unwrap();
        let first = &pieces[0].1.op;
        assert_eq!(first.cause, base.version);
        assert_eq!(first.after, None);
        assert_eq!(
            first.delete,
            [CharSpan {
                op: deleted.op,
                from: deleted.index,
                to: deleted.index + 1
            }]
        );
        let actual = pieces.iter().flat_map(|(_, row)| row.op.insert.chars());
        assert!(actual.eq(edit.insert.chars()));
        for (i, (_, row)) in pieces.iter().enumerate() {
            let len = row.op.insert.chars().count();
            assert_eq!(row.whole, Some((pieces.len() - i - 1) as u64));
            assert_eq!(row.op.delete.is_empty(), i != 0);
            assert_eq!(len, (count - i * width).min(width));
            assert_eq!(len == 0, count == 0);
            if i > 0 {
                let op = pieces[i - 1].0;
                assert_eq!(
                    row.op.after,
                    Some(CharId {
                        op,
                        index: MOST_CHARS_OF_ONE_OP - 1
                    })
                );
                assert_eq!(row.op.cause, Version::of([op]));
            }
        }
    }
}
