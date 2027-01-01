//! A view must witness the exact served version, including the strictest source it depended on.
use super::{Ledger, id, stamp, world};
use core_base::register::Name;
use core_gate_read::folded::Folded;
use core_gate_read::types::{ReadState, Times};
use core_gate_read::verbs::VerbTable;
use core_gate_read::view::{BodyOf, NarrowedView, Reader};
use core_memory::shapes::*;
use core_memory::stored::bytes;
use core_memory::*;
use core_pack::{Tables, declaration_part, put_together};
use core_pack_api::{BodyForm, Declaration, Version};
use core_rows::memory::{EntityBody, Source, TABLE_ENTITY};
use core_rows::replica::CopyState;
use core_rows::scope::{
    Moment, Place,
    level::{PRIVATE, PUBLIC, RESTRICTED, SEALED, SENSITIVE, UNSTAMPED},
};
use core_rows::store::*;
use core_scope::reader::Sources;
use std::sync::Arc;

const PACK: Name = Name::new("notes");
const PAGE: Name = Name::new("notes.page");
const CARD: Name = Name::new("notes.card");

fn here() -> Place {
    world("here")
}

fn card(label: &str) -> RowKey {
    RowKey::by_id(CARD, id(label))
}

fn page(label: &str) -> RowKey {
    entity_key(entity_id(&PAGE, label.as_bytes()))
}

fn page_draft(label: &str, band: u8) -> Draft {
    let mut body = EntityBody::new(PAGE, label);
    body.level = band;
    entity_draft(entity_id(&PAGE, label.as_bytes()), here(), &body)
}

fn seen(level: u8) -> SourceMark {
    SourceMark::Seen {
        place: here(),
        written: Moment(1),
        level,
    }
}

fn lineage(source: &RowKey, mark: SourceMark) -> Lineage {
    Lineage {
        written_from: [source.clone()].into(),
        sources: [(source.clone(), mark)].into(),
        ..Lineage::default()
    }
}

fn lineage_draft(of: &RowKey, body: Vec<u8>) -> Draft {
    Draft::new(lineage_key(of), KIND_LINEAGE, here(), body)
}

fn card_batch(key: &RowKey, text: &str, stored: Vec<u8>) -> Batch {
    let row = Draft::of(key.clone(), CARD, here(), &text);
    Batch::new().put(row).put(lineage_draft(key, stored))
}

// The serialized prefix immediately before the Gate's version seal.
fn before_the_seal(of: &Lineage) -> Vec<u8> {
    bytes(&(&of.written_from, &of.sources, &of.sealed, &of.kept_levels))
}

type Bench = Ledger<Arc<Tables>>;

impl Bench {
    fn new() -> Bench {
        let mut core = declaration_part();
        core.kinds.extend(core_memory::kinds());
        let mut pack = Declaration::new(PACK, Version::new(1, 0, 0));
        pack.body = BodyForm::Compiled;
        let document = Some(DocumentForm::Text);
        let page = KindDecl::new(PAGE, TABLE_ENTITY, Shape::Entity { document });
        pack.kinds = vec![page, KindDecl::new(CARD, CARD, Shape::Table)];
        let tables = Arc::new(put_together(&core, &[pack]).unwrap());

        let mut bench = Self::open(tables, 10);
        bench.writer.set_kinds(&bench.tables.kinds).unwrap();
        bench
    }

    fn page(&mut self, label: &str, band: u8) -> RowKey {
        self.apply(Batch::new().put(page_draft(label, band)));
        page(label)
    }

    fn seal(&mut self, key: &RowKey, lineage: &Lineage, band: u8) -> Result<(), Name> {
        let mut batch = card_batch(key, "words", bytes(lineage));
        self.at += 1;
        seal_word_band(&self.rows(), &mut batch, key, &stamp(self.at), band).map_err(|e| e.word)?;
        self.apply_at(batch, self.at);
        Ok(())
    }

    fn proved_with(&mut self, key: &RowKey, stored: Vec<u8>, at: u64) -> Option<u8> {
        self.apply_at(card_batch(key, "words", stored), at);
        self.proved(key)
    }

    fn view(&self) -> NarrowedView {
        let now = Moment(1_000);
        let read = ReadState {
            snapshot: self.rows(),
            folded: Arc::new(Folded::empty()),
            tables: self.tables.clone(),
            verbs: Arc::new(VerbTable::default()),
            copy: CopyState {
                storage: id("copy"),
                joined: true,
            },
            machine: id("machine"),
            times: Times {
                recording: now,
                authority: now,
            },
        };
        let owner = Reader::Everything {
            reader: id("owner"),
            at: now,
        };
        NarrowedView::new(&read, BodyOf::Pack(PACK), owner, Vec::new())
    }

    fn proved(&self, key: &RowKey) -> Option<u8> {
        let view = self.view();
        let version = view.get(key)?.version();
        let proved = view.word_sources(key, version).map(|sources| sources.max);
        assert_eq!(proved.is_none(), view.sources() == Sources::Unproved);
        proved
    }
}

#[test]
fn memory_witnesses_stamped_sources() {
    let mut bench = Bench::new();
    let key = bench.page("page", PRIVATE);
    let view = bench.view();
    let proved = |version| view.word_sources(&key, version).map(|s| s.max);
    let mut versions = vec![];
    let mut observe = |bench: &Bench, band| {
        let version = bench.rows().get(&key).unwrap().version();
        assert_eq!(proved(version), None);
        view.get(&key).unwrap();
        versions.push((version, band));
        for &(version, band) in &versions {
            assert_eq!(proved(version), Some(band));
        }
    };
    observe(&bench, PRIVATE);
    for band in [RESTRICTED, PUBLIC] {
        bench.page("page", band);
        view.see_own_inner_commit(bench.rows());
        observe(&bench, band);
    }
    assert_eq!(proved(id("no version")), None);
}

#[test]
fn the_stricter_of_then_and_now_counts_and_what_is_gone_proves_nothing() {
    let mut bench = Bench::new();
    let source = bench.page("source", PRIVATE);
    let row = card("row");

    bench
        .seal(&row, &lineage(&source, seen(PRIVATE)), PRIVATE)
        .unwrap();
    for (now, proved) in [(RESTRICTED, RESTRICTED), (PUBLIC, PRIVATE)] {
        bench.page("source", now);
        assert_eq!(bench.proved(&row), Some(proved));
    }
    let at = Moment(5);
    let erased = Mark::Erased {
        at,
        case: source.clone(),
        stage: PresenceState::ErasedSweepOwed,
        detail: None,
        kind: Some(PAGE),
    };
    let dropped = Mark::Deleted {
        at,
        by_retention: true,
        parts: Vec::new(),
        kind: Some(PAGE),
    };
    for (kind, mark, proved) in [
        (KIND_REDACTION_MARK, Mark::Redacted { at }, Some(SEALED)),
        (KIND_ERASE_MARK, erased, None),
        (KIND_DELETE_MARK, dropped, None),
    ] {
        let mark = Draft::of(mark_key_of(&source), kind.clone(), here(), &mark);
        bench.apply(Batch::new().put(mark));
        assert_eq!(bench.proved(&row), proved, "{kind}");
    }
    let other = bench.page("other", PUBLIC);
    let mut kept = lineage(&other, seen(PUBLIC));
    for cause in [SealCause::SourceErased, SealCause::SourceDropped] {
        kept.sealed = Some(cause);

        bench.apply(card_batch(&row, "words", bytes(&kept)));
        assert_eq!(bench.proved(&row), None);
    }
    let unknown = lineage(&other, SourceMark::Unknown);
    bench.apply(card_batch(&row, "words", bytes(&unknown)));
    assert_eq!(bench.proved(&row), None);
}

#[test]
fn a_document_is_as_strict_as_its_owner_and_its_edits() {
    let mut bench = Bench::new();
    let secret = bench.page("secret", RESTRICTED);
    let owner = bench.page("owner", PUBLIC);
    let edit = |bench: &mut Bench, of: &str, says: &str, n: u64, from: &Lineage| {
        let writer = Writer {
            id: id("owner"),
            class: WriterClass::Human,
        };
        let edit = DocumentEdit {
            entity: entity_id(&PAGE, says.as_bytes()),
            offset: 0,
            remove: 0,
            insert: "words".into(),
            writer,
            source: Source::UserStated,
            follows: None,
        };
        let key = document_key(entity_id(&PAGE, of.as_bytes()), n, id("owner"));
        let row = Draft::of(key.clone(), KIND_DOCUMENT_EDIT, here(), &edit);
        let batch = Batch::new().put(row).put(lineage_draft(&key, bytes(from)));
        bench.apply(batch);
        key
    };
    let from_secret = lineage(&secret, seen(RESTRICTED));
    let first = edit(&mut bench, "owner", "owner", 1, &from_secret);
    for key in [&owner, &first] {
        assert_eq!(bench.proved(key), Some(RESTRICTED));
    }
    let quoting = card("quoting");
    let from_owner = lineage(&owner, seen(RESTRICTED));
    assert!(bench.seal(&quoting, &from_owner, PUBLIC).is_err());
    bench.seal(&quoting, &from_owner, RESTRICTED).unwrap();
    let from_quote = lineage(&quoting, seen(RESTRICTED));
    edit(&mut bench, "owner", "owner", 2, &from_quote);
    for key in [&owner, &first, &quoting] {
        assert_eq!(bench.proved(key), Some(RESTRICTED));
    }
    bench.page("lowered", RESTRICTED);
    let none = Lineage::default();
    let of_lowered = edit(&mut bench, "lowered", "lowered", 1, &none);
    let view = bench.view();
    let version = view.get(&of_lowered).unwrap().version();
    bench.page("lowered", PUBLIC);
    view.see_own_inner_commit(bench.rows());
    let sources = view.word_sources(&of_lowered, version).unwrap();
    assert_eq!(sources.max, RESTRICTED);
    bench.page("crossed", PUBLIC);
    let crossed = edit(&mut bench, "crossed", "owner", 1, &none);
    assert_eq!(bench.proved(&crossed), None);
}

#[test]
fn a_seal_is_of_one_row_at_one_version_and_never_below_its_sources() {
    let mut bench = Bench::new();
    let source = bench.page("source", PRIVATE);
    let from = lineage(&source, seen(PRIVATE));
    let row = card("row");
    let mut looks_public = EntityBody::new(PAGE, "public");
    looks_public.level = PUBLIC;
    bench.apply(Batch::new().put(Draft::of(row.clone(), CARD, here(), &looks_public)));
    assert_eq!(bench.proved(&row), Some(UNSTAMPED));

    for band in [PUBLIC, 200] {
        assert!(bench.seal(&row, &from, band).is_err(), "band {band}");
    }
    let sealing = |bench: &Bench, batch: &mut Batch, key: &RowKey| {
        seal_word_band(&bench.rows(), batch, key, &stamp(99), PUBLIC).is_err()
    };
    assert!(sealing(&bench, &mut Batch::new(), &card("absent")));
    let mut a_page = Batch::new().put(page_draft("another", PUBLIC));
    assert!(sealing(&bench, &mut a_page, &page("another")));

    bench.seal(&row, &from, PRIVATE).unwrap();
    assert_eq!(bench.proved(&row), Some(PRIVATE));

    let sealed = bench.rows().get(&lineage_key(&row)).unwrap().body;
    let at = bench.at;

    let key = card("brought");
    let mut brought = card_batch(&key, "words", bytes(&from));
    seal_word_band(&bench.rows(), &mut brought, &key, &stamp(99), PRIVATE).unwrap();
    assert!(sources_read_as_the_batch_writes(&bench.rows(), &brought, Moment(99)).is_err());

    assert_eq!(
        bench.proved_with(&card("copy"), sealed.clone(), at),
        Some(UNSTAMPED)
    );
    let other = Draft::of(row.clone(), CARD, here(), &"other words");
    bench.apply(Batch::new().put(other));
    assert_eq!(bench.proved(&row), Some(UNSTAMPED));

    let whole = bench.proved_with(&row, sealed.clone(), at);
    assert_eq!(whole, Some(PRIVATE));
    for n in 0..sealed.len() {
        let mut broken = sealed.clone();
        broken[n] ^= 1;
        assert_eq!(bench.proved_with(&row, broken, at), None, "byte {n}");
    }
    for end in before_the_seal(&from).len() + 1..sealed.len() {
        let cut = sealed[..end].to_vec();
        assert_eq!(bench.proved_with(&row, cut, at), None, "cut at {end}");
    }
    // A lineage as it was written before there were seals still reads.
    let old = bytes(&(&from.written_from, &from.sources, &from.sealed));

    bench.apply(card_batch(&row, "words", old));
    assert_eq!(bench.proved(&row), Some(UNSTAMPED));
}

#[test]
fn a_seal_above_its_sources_proves_nothing_once_its_level_is_lowered() {
    let mut bench = Bench::new();
    let source = bench.page("source", PRIVATE);
    let from = lineage(&source, seen(PRIVATE));
    let row = card("row");
    bench.seal(&row, &from, RESTRICTED).unwrap();
    assert_eq!(bench.proved(&row), Some(RESTRICTED));
    let (sealed, at) = (bench.rows().get(&lineage_key(&row)).unwrap().body, bench.at);
    let tag = before_the_seal(&from).len();
    let band = tag + b"MWB1".len();
    assert_eq!(
        (&sealed[tag..band], sealed[band]),
        (&b"MWB1"[..], RESTRICTED)
    );
    for lowered in [PUBLIC, PRIVATE] {
        let mut broken = sealed.clone();
        broken[band] = lowered;
        assert_eq!(bench.proved_with(&row, broken, at), None, "to {lowered}");
    }
}

#[test]
fn an_older_stricter_reading_of_a_source_is_not_lowered() {
    let mut bench = Bench::new();
    let source = bench.page("source", PUBLIC);
    let row = card("row");

    bench
        .seal(&row, &lineage(&source, seen(SENSITIVE)), RESTRICTED)
        .unwrap();
    for (mark, sealed) in [
        (seen(PRIVATE), false),
        (SourceMark::Unknown, false),
        (seen(SENSITIVE), true),
        (seen(RESTRICTED), true),
    ] {
        let answer = bench.seal(&row, &lineage(&source, mark), RESTRICTED);
        assert_eq!(answer.is_ok(), sealed, "{answer:?}");
    }
    // Both rows written again in one batch, the first sealed as public: the second read it unsealed once.
    let [first, second] = ["first", "second"].map(card);
    let written = |at| SourceMark::Seen {
        place: here(),
        written: Moment(at),
        level: UNSTAMPED,
    };
    let both = |at| {
        let rows = card_batch(&first, &format!("words {at}"), bytes(&Lineage::default()));
        let from = lineage(&first, written(at));
        rows.and(card_batch(&second, "words", bytes(&from)))
    };
    let at = bench.at + 1;
    bench.apply(both(at));
    let mut again = both(at + 1);
    let rows = bench.rows();
    let mut seal = |key, band| seal_word_band(&rows, &mut again, key, &stamp(at + 1), band);
    seal(&first, PUBLIC).unwrap();
    assert!(seal(&second, PUBLIC).is_err());
    seal(&second, UNSTAMPED).unwrap();
}

#[test]
fn a_chain_is_as_strict_as_its_strictest_link() {
    let mut bench = Bench::new();
    let root = bench.page("root", PUBLIC);
    let [a, b, c] = ["a", "b", "c"].map(card);
    let mut batch = Batch::new();
    bench.at += 1;
    let now = stamp(bench.at);
    let (mut before, mut written) = (root.clone(), bench.rows().get(&root).unwrap().stamp.when);
    for key in [&a, &b, &c] {
        let mark = SourceMark::Seen {
            place: here(),
            written,
            level: PUBLIC,
        };
        let from = lineage(&before, mark);
        written = now.when;
        batch = batch.and(card_batch(key, "words", bytes(&from)));
        before = key.clone();
    }
    for key in [&a, &b, &c] {
        seal_word_band(&bench.rows(), &mut batch, key, &now, PUBLIC).unwrap();
    }
    bench.apply_at(batch, bench.at);
    assert_eq!(bench.proved(&c), Some(PUBLIC));
    bench.page("root", SENSITIVE);
    assert_eq!(bench.proved(&c), Some(SENSITIVE));
    let secret = bench.page("secret", RESTRICTED);
    let middle = card("middle");

    let from = lineage(&secret, seen(RESTRICTED));
    bench.apply(card_batch(&middle, "words", bytes(&from)));
    let end = card("end");
    let from = lineage(&middle, seen(UNSTAMPED));
    assert!(bench.seal(&end, &from, UNSTAMPED).is_err());
    bench.seal(&end, &from, RESTRICTED).unwrap();
    assert_eq!(bench.proved(&end), Some(RESTRICTED));
}
