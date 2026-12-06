//! What stands for a reader: a belief at an instant, a sealed row that is archived, and a row built on a source
//! whose own lineage does not read. Through a store in memory, as the Gate would apply the batches.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_memory::shapes::{KIND_CLAIM, KIND_RECORD};
use core_memory::*;
use core_rows::memory::KIND_LINEAGE;
use core_rows::scope::{Moment, Place, Window, level};
use core_rows::store::{Batch, Change, DocumentForm, Draft, KindDecl, RowKey, Shape, Stamp};
use core_scope::{ScopeValue, Sight};
use core_store::{Snapshot, Store, WriteHandle};

fn id(s: &str) -> Id {
    Id::of(Purpose::new("test.memory.standing"), &[s.as_bytes()])
}
fn whole() -> Place {
    Place::whole_world(id("world"))
}
fn human(at: u64) -> WriteContext {
    WriteContext { writer: Writer { id: id("writer-a"), class: WriterClass::Human }, at: Moment(at) }
}
fn reader(at: u64, floor: u8) -> ScopeValue {
    ScopeValue { reader: id("reader"), at: Moment(at), sights: vec![Sight { place: whole(), window: Window::ALWAYS, floor }] }
}
fn kind(name: Name) -> KindDecl {
    kinds().into_iter().find(|k| k.name == name).expect("a kind of Memory")
}

struct Vault {
    store: Store,
    handle: WriteHandle,
}

impl Vault {
    fn new() -> Vault {
        let (store, handle) = Store::open_in_memory();
        Vault { store, handle }
    }
    fn view(&self) -> Snapshot {
        self.store.snapshot()
    }
    fn apply(&mut self, cx: &WriteContext, batch: Batch) {
        let stamp = Stamp { who: cx.writer.id, when: cx.at, basis: id("act"), machine: id("machine") };
        self.handle.apply(Change::from_batch(batch, &stamp)).expect("the batch applies");
    }
    fn record(&mut self, at: u64, text: &str, from: Vec<RowKey>) -> RowKey {
        let new = NewRecord { place: whole(), text: text.into(), fields: Default::default(), source: Source::Observed, level: 0, written_from: from, origin: format!("act-{at}/1").into_bytes() };
        let (record, batch) = put_record(&self.view(), &kind(KIND_RECORD), &human(at), new).expect("the record is put");
        self.apply(&human(at), batch);
        record_key(record)
    }
}

/// ME5: the standing of a belief is read at the instant asked, and the instant is capped at the trusted present.
#[test]
fn me_5_a_belief_is_read_at_the_instant_asked_capped_at_the_readers_present() {
    let mut v = Vault::new();
    let note = KindDecl::new(Name::new("test.note"), TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) });
    let subject = entity_id(&note.name, b"act-1/1");
    let batch = put_entity(&v.view(), &note, &human(1), subject, whole(), &EntityBody::new(note.name.clone(), "a subject"), &[]).unwrap();
    v.apply(&human(1), batch);
    let claim = |value: &str, predicate: &'static str, origin: &str| NewClaim {
        subject,
        predicate: Name::new(predicate),
        value: value.into(),
        holds: Window::ALWAYS,
        place: whole(),
        source: Source::UserStated,
        stake: Stake::Ordinary,
        level: 0,
        written_from: Vec::new(),
        origin: origin.as_bytes().to_vec(),
    };
    let (first, batch) = state_claim(&v.view(), &kind(KIND_CLAIM), &human(10), claim("Kyoto", "test.lives_in", "c1")).unwrap();
    v.apply(&human(10), batch);
    let (_, batch) = supersede_claim(&v.view(), &kind(KIND_CLAIM), &human(20), first, claim("Osaka", "test.lives_in", "c2")).unwrap();
    v.apply(&human(20), batch);
    let (_, batch) = state_claim(&v.view(), &kind(KIND_CLAIM), &human(1500), claim("the mill", "test.works_at", "c3")).unwrap();
    v.apply(&human(1500), batch);

    let present = reader(1000, 9);
    let believed = |at: u64| -> Vec<String> { believed_about(&v.view(), &present, subject, Moment(at)).into_iter().map(|(_, c)| c.value).collect() };
    assert!(believed(5).is_empty(), "before the first claim nothing was believed");
    assert_eq!(believed(15), ["Kyoto"], "the replaced claim is what was believed then");
    assert_eq!(believed(25), ["Osaka"]);
    assert_eq!(claims_about(&v.view(), &present, subject).len(), 3, "the listing gives the whole history, the later claim included");
    assert_eq!(believed(9999), ["Osaka"], "an instant after the reader's present is read as that present: the claim of 1500 is not yet believed");
    assert_eq!(believed(9999), believed(1000));
    let mut later: Vec<String> = believed_about(&v.view(), &reader(2000, 9), subject, Moment(9999)).into_iter().map(|(_, c)| c.value).collect();
    later.sort();
    assert_eq!(later, ["Osaka", "the mill"], "a reader whose present is later reads it");

    // ME3: the chain of replacements is given in order, and a broken or an ambiguous chain is reported.
    let second = claim_about(&v, subject, "Osaka");
    assert_eq!(succession(&v.view(), &present, subject, first), (vec![first, second], ChainEnd::Last));
    // A second replacement of the first claim, as another machine's would arrive: written past the moves.
    let (rival, _) = state_claim(&v.view(), &kind(KIND_CLAIM), &human(30), claim("Nara", "test.lives_in", "c4")).unwrap();
    let body = ClaimBody { supersedes: Some(first), ..claim_body(&v, subject, second) };
    v.apply(&human(30), Batch::new().put(core_memory::stored::draft(claim_key(subject, rival), KIND_CLAIM, whole(), &ClaimBody { value: "Nara".into(), ..body })));
    assert_eq!(succession(&v.view(), &present, subject, first), (vec![first], ChainEnd::Ambiguous), "two claims replace the first: reported, not walked past");
    assert_eq!(succession(&v.view(), &present, subject, ClaimId(id("no such claim"))), (Vec::new(), ChainEnd::Broken));
}

fn claim_about(v: &Vault, subject: EntityId, value: &str) -> ClaimId {
    claims_about(&v.view(), &reader(1000, 9), subject).into_iter().find(|(_, c)| c.value == value).expect("a claim of that value").0
}
fn claim_body(v: &Vault, subject: EntityId, claim: ClaimId) -> ClaimBody {
    read_claim(&v.view(), &reader(1000, 9), subject, claim).expect("the claim reads").1
}

/// The ruling "the Owner opens a sealed row", its limit: a seal does not lift an archive mark. Of two rows made
/// from one source and sealed by its redaction, the Owner opens the one that is not archived.
#[test]
fn a_sealed_row_that_is_archived_is_read_by_no_one_and_its_sealed_sibling_by_the_owner_alone() {
    let mut v = Vault::new();
    let source = v.record(10, "the source", Vec::new());
    let archived = v.record(11, "what was made of it and put away", vec![source.clone()]);
    let kept = v.record(12, "what was made of it and kept", vec![source.clone()]);
    let batch = archive(&v.view(), &human(13), &archived).expect("the derived row is archived");
    v.apply(&human(13), batch);
    let batch = redact(&v.view(), &kind(KIND_RECORD), &human(14), &source, "[taken out]".into()).expect("the source is redacted");
    v.apply(&human(14), batch);
    let (owner, other) = (reader(1000, level::SEALED), reader(1000, 9));
    for row in [&archived, &kept] {
        assert!(lineage_of(&v.view(), row).is_some_and(|l| l.sealed == Some(SealCause::SourceRedacted)), "the redaction sealed both rows");
        assert!(read_row(&v.view(), &other, row).is_none(), "a sealed row is sealed from everyone else");
    }
    assert!(is_archived(&v.view(), &archived));
    assert!(read_row(&v.view(), &owner, &archived).is_none(), "archived: the Owner's read does not give it either");
    assert!(read_row(&v.view(), &owner, &kept).is_some(), "sealed by a redaction and not archived: the Owner opens it");
}

/// ME8: a row written from a source whose own lineage does not read has unproved sources, and admits no one.
#[test]
fn a_row_built_on_a_source_whose_lineage_does_not_read_admits_no_one() {
    let mut v = Vault::new();
    let ground = v.record(10, "ground truth", Vec::new());
    let middle = v.record(11, "made of ground truth", vec![ground]);
    let unreadable = Draft { key: lineage_key(&middle), kind: KIND_LINEAGE, place: whole(), body: vec![0xff; 3], readers: None };
    v.apply(&human(12), Batch::new().put(unreadable));
    let last = v.record(13, "made of the middle row", vec![middle.clone()]);
    let lineage = lineage_of(&v.view(), &last).expect("the last row has a lineage");
    assert_eq!(lineage.sources.get(&middle), Some(&SourceMark::Unknown), "the source whose lineage does not read is held as unknown");
    let owner = reader(1000, level::SEALED);
    assert!(read_row(&v.view(), &owner, &last).is_none() && read_row(&v.view(), &owner, &middle).is_none(), "unproved: not even the Owner reads either row");
}
