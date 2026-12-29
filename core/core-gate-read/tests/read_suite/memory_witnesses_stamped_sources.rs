//! What a row's words were written from, as a view answers it (`word_sources`): for the exact version it served, the
//! strictest level of the row, of everything it was written from and of all that stands on. A plain row's own level is
//! known only where the Gate sealed it, to that row and that version. What cannot be proved is `None`, never public.

use core_base::fingerprint::{Id, Purpose};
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
use core_rows::scope::{Moment, Place, level};
use core_rows::store::*;
use core_scope::reader::Sources;
use core_store::{Snapshot, Store, WriteHandle};
use std::sync::Arc;

const PACK: Name = Name::new("notes");
const PAGE: Name = Name::new("notes.page");
const CARD: Name = Name::new("notes.card");

fn id(label: &str) -> Id {
    Id::of(Purpose::new("test.word_sources"), &[label.as_bytes()])
}

fn here() -> Place {
    Place::whole_world(id("here"))
}

fn stamp(at: u64) -> Stamp {
    Stamp {
        who: id("owner"),
        when: Moment(at),
        basis: id(&format!("act {at}")),
        machine: id("machine"),
    }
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

/// The lineage of a row written from these, each with the reading of it that was kept.
fn lineage(sources: &[(&RowKey, SourceMark)]) -> Lineage {
    let mut lineage = Lineage::default();
    for (key, mark) in sources {
        lineage.written_from.insert((*key).clone());
        lineage.sources.insert((*key).clone(), mark.clone());
    }
    lineage
}

fn lineage_draft(of: &RowKey, body: Vec<u8>) -> Draft {
    Draft::new(lineage_key(of), KIND_LINEAGE, here(), body)
}

/// The four fields of a stored lineage. The Gate's seal is what stands behind them: `MWB1`, the level, and what binds
/// both to one row at one version.
fn before_the_seal(of: &Lineage) -> Vec<u8> {
    bytes(&(&of.written_from, &of.sources, &of.sealed, &of.kept_levels))
}

/// A plain row with this text and this lineage.
fn card_batch(key: &RowKey, text: &str, lineage: &Lineage) -> Batch {
    let row = Draft::of(key.clone(), CARD, here(), &text.to_string());
    Batch::new()
        .put(row)
        .put(lineage_draft(key, bytes(lineage)))
}

struct Bench {
    store: Store,
    writer: WriteHandle,
    tables: Arc<Tables>,
    at: u64,
}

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
        let (store, mut writer) = Store::open_in_memory();
        writer.set_kinds(&tables.kinds).unwrap();
        Bench {
            store,
            writer,
            tables,
            at: 10,
        }
    }

    fn rows(&self) -> Snapshot {
        self.store.snapshot()
    }

    fn apply(&mut self, batch: Batch) {
        self.at += 1;
        self.apply_at(batch, self.at);
    }

    fn apply_at(&mut self, batch: Batch, at: u64) {
        self.writer
            .apply(Change::from_batch(batch, &stamp(at)))
            .unwrap();
    }

    fn page(&mut self, label: &str, band: u8) -> RowKey {
        self.apply(Batch::new().put(page_draft(label, band)));
        page(label)
    }

    /// The row sealed at `band` by the Gate in the batch that writes it, or refused.
    fn seal(&mut self, key: &RowKey, lineage: &Lineage, band: u8) -> Result<(), Name> {
        let mut batch = card_batch(key, "words", lineage);
        self.at += 1;
        let sealed = seal_word_band(&self.rows(), &mut batch, key, &stamp(self.at), band);
        sealed.map_err(|refusal| refusal.word)?;
        self.apply_at(batch, self.at);
        Ok(())
    }

    /// The level proved for a row of [`Bench::seal`], written again as it was at `at` with these bytes as its lineage.
    fn proved_with(&mut self, key: &RowKey, stored: Vec<u8>, at: u64) -> Option<u8> {
        let row = Draft::of(key.clone(), CARD, here(), &"words".to_string());
        let batch = Batch::new().put(row).put(lineage_draft(key, stored));
        self.apply_at(batch, at);
        self.proved(key)
    }

    fn view(&self) -> NarrowedView {
        let now = Moment(1_000);
        let read = ReadState {
            snapshot: self.rows(),
            folded: std::sync::Arc::new(Folded::empty()),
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

    /// The level proved for the row as a new view serves it.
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
    let key = bench.page("page", level::PRIVATE);
    let view = bench.view();
    let first = bench.rows().get(&key).unwrap().version();
    let of = |view: &NarrowedView, version| view.word_sources(&key, version).map(|s| s.max);
    assert_eq!(of(&view, first), None, "not served yet");
    view.get(&key).unwrap();
    assert_eq!(of(&view, first), Some(level::PRIVATE));
    // The row is raised and lowered by the act itself: each version answers for itself.
    let mut versions = vec![(first, level::PRIVATE)];
    for band in [level::RESTRICTED, level::PUBLIC] {
        bench.page("page", band);
        view.see_own_inner_commit(bench.rows());
        let version = bench.rows().get(&key).unwrap().version();
        assert_eq!(of(&view, version), None);
        view.get(&key).unwrap();
        versions.push((version, band));
        for (version, band) in &versions {
            assert_eq!(of(&view, *version), Some(*band));
        }
    }
    assert_eq!(of(&view, id("no version")), None);
}

/// Of what a source was when it was read and what it is now, the stricter counts; a source that is gone proves nothing.
#[test]
fn the_stricter_of_then_and_now_counts_and_what_is_gone_proves_nothing() {
    let mut bench = Bench::new();
    let source = bench.page("source", level::PRIVATE);
    let row = card("row");
    bench
        .seal(
            &row,
            &lineage(&[(&source, seen(level::PRIVATE))]),
            level::PRIVATE,
        )
        .unwrap();
    for (now, proved) in [
        (level::RESTRICTED, level::RESTRICTED),
        (level::PUBLIC, level::PRIVATE),
    ] {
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
        (
            KIND_REDACTION_MARK,
            Mark::Redacted { at },
            Some(level::SEALED),
        ),
        (KIND_ERASE_MARK, erased, None),
        (KIND_DELETE_MARK, dropped, None),
    ] {
        let mark = Draft::of(mark_key_of(&source), kind.clone(), here(), &mark);
        bench.apply(Batch::new().put(mark));
        assert_eq!(bench.proved(&row), proved, "{kind}");
    }
    // What the row's own lineage says of a source that went, or never could be read.
    let other = bench.page("other", level::PUBLIC);
    let mut kept = lineage(&[(&other, seen(level::PUBLIC))]);
    for cause in [SealCause::SourceErased, SealCause::SourceDropped] {
        kept.sealed = Some(cause);
        bench.apply(card_batch(&row, "words", &kept));
        assert_eq!(bench.proved(&row), None);
    }
    bench.apply(card_batch(
        &row,
        "words",
        &lineage(&[(&other, SourceMark::Unknown)]),
    ));
    assert_eq!(bench.proved(&row), None);
}

/// An entity and the edits of its document are one: each is as strict as the other and as all they were written from.
#[test]
fn a_document_is_as_strict_as_its_owner_and_its_edits() {
    let mut bench = Bench::new();
    let secret = bench.page("secret", level::RESTRICTED);
    let owner = bench.page("owner", level::PUBLIC);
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
    let from_secret = lineage(&[(&secret, seen(level::RESTRICTED))]);
    let first = edit(&mut bench, "owner", "owner", 1, &from_secret);
    for key in [&owner, &first] {
        assert_eq!(bench.proved(key), Some(level::RESTRICTED));
    }
    // A row from the page, and a second edit from that row: they stand in a ring that is none.
    let quoting = card("quoting");
    let from_owner = lineage(&[(&owner, seen(level::RESTRICTED))]);
    assert!(bench.seal(&quoting, &from_owner, level::PUBLIC).is_err());
    bench
        .seal(&quoting, &from_owner, level::RESTRICTED)
        .unwrap();
    let from_quote = lineage(&[(&quoting, seen(level::RESTRICTED))]);
    edit(&mut bench, "owner", "owner", 2, &from_quote);
    for key in [&owner, &first, &quoting] {
        assert_eq!(bench.proved(key), Some(level::RESTRICTED));
    }
    // An edit served while its owner was restricted stays so when the owner is lowered under the reader.
    bench.page("lowered", level::RESTRICTED);
    let none = Lineage::default();
    let of_lowered = edit(&mut bench, "lowered", "lowered", 1, &none);
    let view = bench.view();
    let version = view.get(&of_lowered).unwrap().version();
    bench.page("lowered", level::PUBLIC);
    view.see_own_inner_commit(bench.rows());
    let sources = view.word_sources(&of_lowered, version).unwrap();
    assert_eq!(sources.max, level::RESTRICTED);
    // An edit that names another entity than its key does.
    bench.page("crossed", level::PUBLIC);
    let crossed = edit(&mut bench, "crossed", "owner", 1, &none);
    assert_eq!(bench.proved(&crossed), None);
}

/// A plain row says nothing of its level: the Gate seals it, at no less than what it was written from, and the seal is
/// good for that row and that version alone.
#[test]
fn a_seal_is_of_one_row_at_one_version_and_never_below_its_sources() {
    let mut bench = Bench::new();
    let source = bench.page("source", level::PRIVATE);
    let from = lineage(&[(&source, seen(level::PRIVATE))]);
    let row = card("row");
    let mut looks_public = EntityBody::new(PAGE, "public");
    looks_public.level = level::PUBLIC;
    bench.apply(Batch::new().put(Draft::of(row.clone(), CARD, here(), &looks_public)));
    assert_eq!(bench.proved(&row), Some(level::UNSTAMPED));

    for band in [level::PUBLIC, 200] {
        assert!(bench.seal(&row, &from, band).is_err(), "band {band}");
    }
    let sealing = |bench: &Bench, batch: &mut Batch, key: &RowKey| {
        seal_word_band(&bench.rows(), batch, key, &stamp(99), level::PUBLIC).is_err()
    };
    assert!(sealing(&bench, &mut Batch::new(), &card("absent")));
    let mut a_page = Batch::new().put(page_draft("another", level::PUBLIC));
    assert!(sealing(&bench, &mut a_page, &page("another")));

    bench.seal(&row, &from, level::PRIVATE).unwrap();
    assert_eq!(bench.proved(&row), Some(level::PRIVATE));
    let sealed = bench.rows().get(&lineage_key(&row)).unwrap().body.clone();
    let at = bench.at;
    // A body may not bring a seal of its own.
    let mut brought = card_batch(&card("brought"), "words", &from);
    let brings = seal_word_band(
        &bench.rows(),
        &mut brought,
        &card("brought"),
        &stamp(99),
        level::PRIVATE,
    );
    brings.unwrap();
    assert!(sources_read_as_the_batch_writes(&bench.rows(), &brought, Moment(99)).is_err());

    // Copied to another row, or left behind by a rewrite, it says nothing.
    let copy = card("copy");
    let plain = |key: &RowKey| Draft::of(key.clone(), CARD, here(), &"words".to_string());
    let copied = Batch::new()
        .put(plain(&copy))
        .put(lineage_draft(&copy, sealed.clone()));
    bench.apply_at(copied, at);
    assert_eq!(bench.proved(&copy), Some(level::UNSTAMPED));
    let other = Draft::of(row.clone(), CARD, here(), &"other words".to_string());
    bench.apply(Batch::new().put(other));
    assert_eq!(bench.proved(&row), Some(level::UNSTAMPED));

    // Put back whole it is good again. One byte changed anywhere in it, or its end cut off, and the row proves nothing.
    let whole = bench.proved_with(&row, sealed.clone(), at);
    assert_eq!(whole, Some(level::PRIVATE));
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
    let batch = Batch::new().put(plain(&row)).put(lineage_draft(&row, old));
    bench.apply(batch);
    assert_eq!(bench.proved(&row), Some(level::UNSTAMPED));
}

/// A seal above the row's sources is not lowered by hand: not below them, and not to their own level, where nothing but
/// the seal itself could tell.
#[test]
fn a_seal_above_its_sources_proves_nothing_once_its_level_is_lowered() {
    let mut bench = Bench::new();
    let source = bench.page("source", level::PRIVATE);
    let from = lineage(&[(&source, seen(level::PRIVATE))]);
    let row = card("row");
    bench.seal(&row, &from, level::RESTRICTED).unwrap();
    assert_eq!(bench.proved(&row), Some(level::RESTRICTED));
    let (sealed, at) = (bench.rows().get(&lineage_key(&row)).unwrap().body, bench.at);
    let tag = before_the_seal(&from).len();
    let band = tag + b"MWB1".len();
    assert_eq!(
        (&sealed[tag..band], sealed[band]),
        (&b"MWB1"[..], level::RESTRICTED)
    );
    for lowered in [level::PUBLIC, level::PRIVATE] {
        let mut broken = sealed.clone();
        broken[band] = lowered;
        assert_eq!(bench.proved_with(&row, broken, at), None, "to {lowered}");
    }
}

/// What a row once read of a source stays: neither its next lineage nor the source's own seal in the same batch says less.
#[test]
fn an_older_stricter_reading_of_a_source_is_not_lowered() {
    let mut bench = Bench::new();
    let source = bench.page("source", level::PUBLIC);
    let row = card("row");
    let read_at = |level| lineage(&[(&source, seen(level))]);
    let strict = level::RESTRICTED;
    bench
        .seal(&row, &read_at(level::SENSITIVE), strict)
        .unwrap();
    for (mark, sealed) in [
        (seen(level::PRIVATE), false),
        (SourceMark::Unknown, false),
        (seen(level::SENSITIVE), true),
        (seen(level::RESTRICTED), true),
    ] {
        let answer = bench.seal(&row, &lineage(&[(&source, mark)]), strict);
        assert_eq!(answer.is_ok(), sealed, "{answer:?}");
    }

    // Both rows written again in one batch, the first sealed as public: the second read it unsealed once.
    let [first, second] = ["first", "second"].map(card);
    let written = |at| SourceMark::Seen {
        place: here(),
        written: Moment(at),
        level: level::UNSTAMPED,
    };
    let both = |at| {
        let batch = card_batch(&first, &format!("words {at}"), &Lineage::default());
        batch.and(card_batch(
            &second,
            "words",
            &lineage(&[(&first, written(at))]),
        ))
    };
    let at = bench.at + 1;
    bench.apply(both(at));
    let mut again = both(at + 1);
    let rows = bench.rows();
    let mut seal = |key, band| seal_word_band(&rows, &mut again, key, &stamp(at + 1), band);
    seal(&first, level::PUBLIC).unwrap();
    assert!(seal(&second, level::PUBLIC).is_err());
    seal(&second, level::UNSTAMPED).unwrap();
}

/// Rows written from each other in one batch are sealed in their order, and an unsealed one on the way holds up what
/// stands on it.
#[test]
fn a_chain_is_as_strict_as_its_strictest_link() {
    let mut bench = Bench::new();
    let root = bench.page("root", level::PUBLIC);
    let [a, b, c] = ["a", "b", "c"].map(card);
    let mut batch = Batch::new();
    bench.at += 1;
    let now = stamp(bench.at);
    let (mut before, mut written) = (root.clone(), bench.rows().get(&root).unwrap().stamp.when);
    for key in [&a, &b, &c] {
        let mark = SourceMark::Seen {
            place: here(),
            written,
            level: level::PUBLIC,
        };
        let from = lineage(&[(&before, mark)]);
        written = now.when;
        batch = batch.and(card_batch(key, "words", &from));
        before = key.clone();
    }
    for key in [&a, &b, &c] {
        seal_word_band(&bench.rows(), &mut batch, key, &now, level::PUBLIC).unwrap();
    }
    bench.apply_at(batch, bench.at);
    assert_eq!(bench.proved(&c), Some(level::PUBLIC));
    bench.page("root", level::SENSITIVE);
    assert_eq!(bench.proved(&c), Some(level::SENSITIVE));

    let secret = bench.page("secret", level::RESTRICTED);
    let middle = card("middle");
    bench.apply(card_batch(
        &middle,
        "words",
        &lineage(&[(&secret, seen(level::RESTRICTED))]),
    ));
    let end = card("end");
    let from = lineage(&[(&middle, seen(level::UNSTAMPED))]);
    assert!(bench.seal(&end, &from, level::UNSTAMPED).is_err());
    bench.seal(&end, &from, level::RESTRICTED).unwrap();
    assert_eq!(bench.proved(&end), Some(level::RESTRICTED));
}
