//! Row a-text-rewritten-on-two-machines-is-kept: a text put whole is a version of its entity. Two put apart are both
//! kept, the entity's row names the one that reads, and the other reads at its version, word for word.

use super::body_moves::{Vault, human, id, page, page_kind};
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

/// The document every test here writes.
fn the_page() -> DocumentId {
    DocumentId::head(entity_id(&page_kind().name, b"act-1/page"))
}

/// The page put again over `view`, whole (`None`: its row alone).
fn rewritten(view: &dyn View, cx: &WriteContext, text: Option<&str>) -> Batch {
    let new = page("act-1/page", text, vec![]);
    let put = put_entity_with_document(view, &|_| true, &page_kind(), cx, new);
    put.expect("the page is put").1
}

/// The version of the text the page's row names.
fn named(view: &dyn View) -> Version {
    let (_, body) = read_entity(view, &the_page().entity).expect("the page");
    body.text_version.expect("a named text")
}

// ---------------------------------------------------------------------------------------------
// The law, on two machines that write apart
// ---------------------------------------------------------------------------------------------

/// Rows in memory, in no store and with no index.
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

/// One machine's copy of the page, and what was put, typed and read on it. A text's words are letters, a mark is none.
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

/// What one person does on either machine, at any time.
#[derive(Clone, Debug)]
enum Act {
    /// The page put again with a text of its own.
    Whole,
    /// The page's row put alone.
    Row,
    /// One mark typed at one of the versions read here, at an offset (each counted round).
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

    /// A sign of this machine and this moment alone, counted from the laptop's first or the Mac's.
    fn sign(&self, laptop: char, mac: char) -> char {
        let first = if self.machine == id("mac") {
            mac
        } else {
            laptop
        };
        char::from_u32(first as u32 + self.clock as u32).expect("a sign")
    }

    /// The text that stands by the row's law: the one the page's row names, or the one put after it that no other was
    /// put after.
    fn stands(&self) -> Option<Version> {
        let named = &named(&self.rows);
        let texts = || {
            let of_it =
                |(text, put): &(&Version, &Text)| *text == named || put.after.contains(named);
            self.texts.iter().filter(of_it)
        };
        let under = |text: &Version| texts().any(|(_, put)| put.after.contains(text));
        let newest: Vec<&Version> = texts()
            .map(|(text, _)| text)
            .filter(|text| !under(text))
            .collect();
        match newest[..] {
            [one] => Some(one.clone()),
            _ => None,
        }
    }

    /// The marks that show while `stands` does: each typed on it or on a text it was put after, that it did not take out.
    fn marks_with(&self, stands: &Version) -> BTreeSet<char> {
        let text = &self.texts[stands];
        let shows = |mark: &char, on: &Version| {
            (on == stands || text.after.contains(on)) && !text.over.contains(mark)
        };
        let marks = self.marks.iter().filter(|(mark, on)| shows(mark, on));
        marks.map(|(mark, _)| *mark).collect()
    }

    /// Lands what a write put, and reads the head: as the write itself tells it will read.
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
        let pins: Vec<&Version> = self.read.keys().collect();
        let pin = pins[version % pins.len()].clone();
        let there = self.at(Some(&pin)).expect("a version read before");
        let mut text: Vec<char> = there.text.chars().collect();
        let at = offset % (text.len() + 1);
        let mark = self.sign('\u{2460}', '\u{24d0}');
        text.insert(at, mark);
        let (version, batch) = edit_text(
            &self.rows,
            &page_kind(),
            &human(self.clock),
            the_page(),
            &pin,
            vec![replace(&there, at, at, &mark.to_string())],
            Source::UserStated,
            &[],
        )
        .expect("an edit at a version read before is taken");
        let mut keys = batch.wants.iter().filter_map(|want| match want {
            Want::Put(draft) => op_of_key(&draft.key),
            _ => None,
        });
        let (_, made) = keys.next().expect("the operation of the edit");
        let words = words_of(&there.text);
        let mut texts = self.texts.iter();
        let (on, _) = texts
            .find(|(_, put)| put.words == words)
            .expect("the words of one text");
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

    /// While the rows arrive one by one the page reads all the same: one text put whole, never a part of one and never
    /// two; and the text its row names, not here yet, is named among what waits.
    fn reads_meanwhile(&self) {
        let head = self.at(None).expect("the page reads while rows arrive");
        let words = words_of(&head.text);
        let mut texts = self.texts.values();
        assert!(
            texts.any(|text| text.words == words),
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

    /// They wrote apart once before, and met: each holds the text that stands and one that does not.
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

    /// Row by row, as Replica joins them: the page's later row stands, and every row of its document is kept. The
    /// laptop takes the texts before the row that names one, the Mac the row before the texts.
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

// ---------------------------------------------------------------------------------------------
// What two copies in memory do not reach: a long text in part, a third machine, two births, a row of before
// ---------------------------------------------------------------------------------------------

/// The words of one person on one machine: their class is a human's, their id is by a label.
fn writer(label: &str, at: u64) -> WriteContext {
    let mut cx = human(at);
    cx.writer.id = id(label);
    cx
}

/// The page put again on `v`, whole (`None`: its row alone): the batch, applied.
fn put(v: &mut Vault, cx: &WriteContext, text: Option<&str>) -> Batch {
    let batch = rewritten(&v.view(), cx, text);
    v.apply(cx, batch.clone());
    batch
}

/// The entity's row a batch puts: what a machine carries to another beside the rows of the text.
fn entity_row_of(batch: &Batch) -> Batch {
    let rows = batch.wants.iter();
    rows.fold(Batch::new(), |rows, want| match want {
        Want::Put(row) if row.key.table == TABLE_ENTITY => rows.put(row.clone()),
        _ => rows,
    })
}

/// A text longer than one operation holds, by a little.
fn long() -> String {
    "word ".repeat(MOST_CHARS_OF_ONE_OP as usize / 4)
}

/// A long text put on `v`, as another machine gets it in two parts: the page's row with the first operation of the text,
/// then its last, by which the row names it.
fn long_in_two_parts(v: &mut Vault, at: u64) -> [Batch; 2] {
    let batch = put(v, &human(at), Some(&long()));
    let last = op_key(the_page().entity, named(&v.view()).heads[0]);
    let (mut part, mut rest) = (entity_row_of(&batch), Batch::new());
    for want in op_rows_of(&batch).wants {
        match want {
            Want::Put(row) if row.key == last => rest = rest.put(row),
            Want::Put(row) => part = part.put(row),
            _ => {}
        }
    }
    let counts = (part.wants.len(), rest.wants.len());
    assert_eq!(counts, (2, 1), "a text of two operations");
    [part, rest]
}

/// The row and a part of its text came first: the line reads without the part, and says what it waits for.
#[test]
fn a_named_text_that_has_not_arrived_whole_waits_by_its_name() {
    let (mut a, mut b, doc) = two_machines("the first words");
    put(&mut a, &human(19), Some("rewritten here"));
    let [part, rest] = long_in_two_parts(&mut b, 20);
    a.apply(&human(20), part);
    let r = read(&a, doc, None);
    assert_eq!(
        (r.text.as_str(), r.waiting),
        ("rewritten here", named(&a.view()).heads)
    );
    a.apply(&human(20), rest);
    let r = read(&a, doc, None);
    assert!(r.text == long() && r.waiting.is_empty());
}

/// The same on a page that holds no whole text at all: a part is still no text to read, and what was typed there reads.
#[test]
fn a_part_of_a_text_is_left_out_where_no_whole_one_is_here() {
    let (mut a, mut b) = (Vault::new(), Vault::new());
    for v in [&mut a, &mut b] {
        put(v, &human(10), None);
    }
    let empty = read(&a, the_page(), None);
    let typed = vec![replace(&empty, 0, 0, "typed here")];
    edit(&mut a, 19, the_page(), &empty.version, typed);
    let [part, rest] = long_in_two_parts(&mut b, 20);
    a.apply(&human(20), part);
    let r = read(&a, the_page(), None);
    assert_eq!(
        (r.text.as_str(), r.waiting),
        ("typed here", named(&a.view()).heads)
    );
    a.apply(&human(20), rest);
    let r = read(&a, the_page(), None);
    assert!(r.text.contains(&long()) && r.waiting.is_empty());
}

/// Two whole texts, each put after the named one and apart from the other: one of them reads, never both.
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

/// Two people who made one entity apart, each with a text: the row that stands names one of them.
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

/// A row written before the field reads, names no text, and keeps its bytes; its document reads as the whole line.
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
