//! The body on a bench that stands where the Gate stands (as the notes pack's bench): an in-memory store, Memory's
//! own moves, and a core whose `memory.delete` answers as each test says. The bench judges nothing and narrows
//! nothing. It carries the rules of a HELD delete, which a real vault cannot show today: a sealed clip is given to
//! the Owner alone, the Owner's own delete is not held, and the pack's job is given no sealed clip (CLIP-N4).

use crate::forms::{CaptureArgs, Captured, Cleaned, ClipSeen, ListArgs, RemoveArgs, Removed};
use crate::*;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::powers::DELETE;
use core_pack_api::decls::grant::{Holder, HolderKind, pack_holder};
use core_pack_api::decls::setting::Value;
use core_memory::narrowed::NarrowedMemory;
use core_pack_api::rows::memory::{Filter, Found, MemoryCalls, NewRecord, Query, RecordId, Seen, TABLE_RECORD, WriteContext, record_key};
use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, Change, Draft, KindDecl, Row, RowKey, Stamp, View, Want};
use core_pack_api::{ActContext, ActInput, Answer, BoundEnvelope, CompiledBody, CoreCalls, HeldAct, InnerCall, PortAnswer, PortCall, SettingsInForce};
use core_store::{Store, WriteHandle};
use std::cell::RefCell;
use std::collections::BTreeSet;

const TEST: Purpose = Purpose::new("pack_clipboard.bench");

fn id(text: &str) -> Id {
    Id::of(TEST, &[text.as_bytes()])
}

fn home() -> Place {
    Place::whole_world(id("a person's clipboard"))
}

fn person() -> Holder {
    Holder { kind: HolderKind::Person, id: id("the person") }
}

/// A core whose `memory.delete` holds the clips named in `held`, is done for every other, and keeps what it was
/// asked to delete. It deletes no row itself.
#[derive(Default)]
struct Deleting {
    held: BTreeSet<Id>,
    asked_for: RefCell<Vec<Id>>,
}

impl CoreCalls for Deleting {
    fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall {
        assert_eq!(verb, &DELETE, "the body calls the core's delete and no other verb");
        let frame: ActInput = postcard::from_bytes(input).expect("the inner call's frame reads");
        let key: RowKey = postcard::from_bytes(&frame.args).expect("the delete's argument is a row's key");
        assert_eq!(key.table, TABLE_RECORD, "it deletes a clip's record, by its key");
        let clip = Id::from_stored(&key.key).expect("a record's key is its id");
        self.asked_for.borrow_mut().push(clip);
        if self.held.contains(&clip) { InnerCall::Held(HeldAct(Id::of(TEST, &[b"held", &key.key]))) } else { InnerCall::Done(Vec::new()) }
    }
    fn stage_blob(&self, _bytes: &[u8]) -> Result<BlobHash, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, "no core in this test stages bytes"))
    }
    fn read_blob(&self, _view: &dyn View, _row: &RowKey, _hash: &BlobHash, _range: ByteRange) -> Result<Vec<u8>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, "no core in this test reads bytes"))
    }
    fn call_port(&self, call: &PortCall, _request: &[u8], _bound: Option<&BoundEnvelope>) -> PortAnswer {
        PortAnswer::Refused(Refusal::new(words::NO_SUCH_ENTRY, format!("no core in this test answers {}", call.port)))
    }
    fn memory(&self) -> &dyn MemoryCalls {
        &BenchMemory
    }
}

/// Memory's own moves over the bench's whole view: every row is shown, and the side rows are the view's.
struct BenchMemory;

impl MemoryCalls for BenchMemory {
    fn put_record(&self, view: &dyn View, kind: &KindDecl, cx: &WriteContext, new: NewRecord) -> Result<(RecordId, Batch), Refusal> {
        NarrowedMemory.put_record(view, kind, cx, new)
    }
    fn archive(&self, view: &dyn View, cx: &WriteContext, key: &RowKey) -> Result<Batch, Refusal> {
        NarrowedMemory.archive(view, cx, key)
    }
    fn put_table_row(&self, view: &dyn View, kind: &KindDecl, cx: &WriteContext, row: Draft, written_from: &[RowKey]) -> Result<Batch, Refusal> {
        core_memory::put_table_row(view, core_memory::SideRows(view), &|_| true, kind, cx, row, written_from)
    }
    fn read_row(&self, view: &dyn View, key: &RowKey) -> Option<Row> {
        NarrowedMemory.read_row(view, key)
    }
    fn read_rows(&self, view: &dyn View, table: &Name, filter: &Filter, limit: usize) -> Vec<Seen> {
        NarrowedMemory.read_rows(view, table, filter, limit)
    }
    fn plain_search(&self, view: &dyn View, query: &Query) -> Vec<Found> {
        NarrowedMemory.plain_search(view, query)
    }
}

struct Bench {
    store: Store,
    write: WriteHandle,
    acts: u64,
    settings: SettingsInForce,
}

impl Bench {
    fn new() -> Bench {
        let (store, write) = Store::open_in_memory();
        Bench { store, write, acts: 0, settings: declaration().keys.into_iter().map(|k| (k.name, k.default)).collect() }
    }

    /// One act: the body answers over the store as it stands, and its batch is stamped and applied.
    fn act<T: serde::Serialize>(&mut self, actor: Holder, entry: &Name, args: &T, at: u64, core: &Deleting) -> Result<Answer, Refusal> {
        self.acts += 1;
        let cx = ActContext {
            actor,
            for_whom: actor,
            place: home(),
            settings: self.settings.clone(),
            at: Moment(at),
            act: id(&format!("act {}", self.acts)),
            scope: ScopeValue::nothing(actor.id, Moment(at)),
        };
        let input = ActInput { args: postcard::to_allocvec(args).expect("a test's arguments encode"), ..ActInput::default() }.encode();
        let answer = body().call(entry, &cx, &self.store.snapshot(), &input, core)?;
        let stamp = Stamp { who: actor.id, when: cx.at, basis: cx.act, machine: id("machine") };
        self.write.apply(Change::from_batch(answer.batch.clone(), &stamp)).expect("the batch lands over the view it was made from");
        Ok(answer)
    }

    /// Three clips of 11 bytes each, captured at the moments 1,000, 2,000 and 3,000: their ids, oldest first.
    fn three_clips(&mut self) -> Vec<Id> {
        let capture = |bench: &mut Bench, n: u64| {
            let args = CaptureArgs { text: format!("clip no. {n:02}"), copied_at_ms: n, marks: Vec::new() };
            let answer = bench.act(person(), &verbs::CAPTURE, &args, n * 1_000, &Deleting::default()).expect("captured");
            postcard::from_bytes::<Captured>(&answer.output).expect("the capture's form").clip
        };
        (1..=3).map(|n| capture(self, n)).collect()
    }

    fn listed(&mut self) -> usize {
        let answer = self.act(person(), &verbs::LIST, &ListArgs { before: None, limit: 100 }, 9_000, &Deleting::default()).expect("listed");
        postcard::from_bytes::<Vec<ClipSeen>>(&answer.output).expect("the list's form").len()
    }

    /// One firing of the clean-up under the pack's own Grant: its answer and what it reported.
    fn firing(&mut self, at: u64, core: &Deleting) -> (Answer, Cleaned) {
        let answer = self.act(pack_holder(&PACK), &JOB_CLEANUP, &(), at, core).expect("the firing answers");
        let cleaned = postcard::from_bytes(&answer.output).expect("the clean-up's form");
        (answer, cleaned)
    }
}

fn holding(clips: &[Id]) -> Deleting {
    Deleting { held: clips.iter().copied().collect(), ..Deleting::default() }
}

/// The condition `clipboard.cleanup` is declared reversible work on: its own batch removes nothing. A firing whose
/// inner delete is held reports no deleted clip, wants no delete and no put but the asked row and that row's
/// lineage, and leaves the three clips; the next firing asks about the next clip and not about the first again.
#[test]
fn a_firing_whose_inner_delete_is_held_removes_nothing_and_asks_about_each_clip_once() {
    let mut bench = Bench::new();
    let clips = bench.three_clips();
    // 33 bytes of text against a cap of 11: the two oldest are selected.
    bench.settings.insert(keys::CLEANUP_SIZE_BYTES, Value::Int(11));
    let core = holding(&clips);
    let (answer, cleaned) = bench.firing(10_000, &core);
    assert_eq!((cleaned.deleted, cleaned.selected_text_bytes), (Vec::new(), 22), "two clips selected, none deleted");
    assert_eq!(*core.asked_for.borrow(), [clips[0]], "one firing asks about one clip, the oldest");
    for want in &answer.batch.wants {
        let Want::Put(draft) = want else { panic!("the verb's own batch deletes and owes nothing: {want:?}") };
        assert_ne!(draft.key.table, TABLE_RECORD, "and it writes no clip");
        assert!(draft.kind == kinds::DELETE_ASKED || draft.key.table.as_str().starts_with("memory.lineage"), "only the asked row and its lineage: {draft:?}");
    }
    assert!(answer.batch.wants.iter().any(|w| matches!(w, Want::Put(d) if d.kind == kinds::DELETE_ASKED && d.place == home())), "the asked row sits at its clip's place");
    assert_eq!(bench.listed(), 3, "the three clips stand");
    let core = holding(&clips);
    bench.firing(20_000, &core);
    assert_eq!(*core.asked_for.borrow(), [clips[1]], "the first clip is not asked about again; the next is");
    let core = holding(&clips);
    let (answer, _) = bench.firing(30_000, &core);
    assert!(core.asked_for.borrow().is_empty() && answer.batch.is_empty(), "both selected clips wait: a firing asks nothing and writes nothing");
}

/// The person's remove is never stopped by the job's asked row, and it goes on past a held clip: every chosen
/// clip's delete is called, the done ones are answered as removed and the held one as waiting.
#[test]
fn a_remove_calls_the_delete_of_a_clip_the_job_asked_about_and_answers_the_clips_that_wait() {
    let mut bench = Bench::new();
    let clips = bench.three_clips();
    bench.settings.insert(keys::CLEANUP_SIZE_BYTES, Value::Int(20));
    bench.firing(10_000, &holding(&clips));
    let asked = bench.store.snapshot().scan(&kinds::TABLE_DELETE_ASKED, b"").len();
    assert_eq!(asked, 1, "the job asked about the oldest clip: its asked row stands");
    // The word for the oldest clip was given or declined since: its delete is done now; the second clip's waits.
    let core = holding(&clips[1..2]);
    let answer = bench.act(person(), &verbs::REMOVE, &RemoveArgs::All, 11_000, &core).expect("the remove answers");
    let removed: Removed = postcard::from_bytes(&answer.output).expect("the remove's form");
    let set = |ids: &[Id]| ids.iter().copied().collect::<BTreeSet<Id>>();
    assert_eq!(set(&core.asked_for.borrow()), set(&clips), "every clip's delete is called, the asked one's too");
    assert_eq!((set(&removed.removed), removed.waiting), (set(&[clips[0], clips[2]]), vec![clips[1]]), "it goes on past the held clip and names it");
    let core = Deleting::default();
    let one = bench.act(person(), &verbs::REMOVE, &RemoveArgs::Clip { clip: clips[0] }, 12_000, &core).expect("the remove answers");
    assert_eq!(postcard::from_bytes::<Removed>(&one.output).expect("the form").removed, [clips[0]], "by its id as well");
}

/// Old intake.rs:122-131 with retention.rs:67: a clip whose value does not read never entered the rows the
/// clean-up selects from. And a negative size or age is no number of bytes or days: the arm is off.
#[test]
fn the_clean_up_leaves_out_a_clip_whose_value_does_not_read_and_reads_a_negative_number_as_absent() {
    let mut bench = Bench::new();
    let clips = bench.three_clips();
    let unreadable = record_key(RecordId(id("a clip that does not read")));
    let stamp = Stamp { who: person().id, when: Moment(500), basis: id("an older build"), machine: id("machine") };
    let row = Draft::new(unreadable, kinds::CLIP, home(), vec![0xff; 7]);
    bench.write.apply(Change::from_batch(Batch::new().put(row), &stamp)).expect("the row lands");
    for key in [keys::CLEANUP_SIZE_BYTES, keys::CLEANUP_AGE_DAYS] {
        bench.settings.insert(key, Value::Int(-1));
    }
    let core = Deleting::default();
    let (_, cleaned) = bench.firing(10 * 86_400_000, &core);
    assert!(core.asked_for.borrow().is_empty() && cleaned.selected_text_bytes == 0, "a negative size and age select nothing");
    bench.settings.insert(keys::CLEANUP_AGE_DAYS, Value::Int(0));
    let core = Deleting::default();
    let (_, cleaned) = bench.firing(10 * 86_400_000, &core);
    assert_eq!(*core.asked_for.borrow(), clips, "every clip that reads is older than no days: oldest first, in one pass");
    assert_eq!(cleaned.deleted, clips, "and the row that does not read is not among them");
}

/// What a person copied is recorded as observed, not as a model's text, and at the sealed band.
#[test]
fn a_clip_is_recorded_as_observed_and_at_the_sealed_band() {
    use core_pack_api::rows::memory::{RecordBody, Source};
    let mut bench = Bench::new();
    let clips = bench.three_clips();
    let view = bench.store.snapshot();
    let stored: Vec<RecordBody> = clips.iter().map(|clip| view.get(&record_key(RecordId(*clip))).and_then(|row| row.read()).expect("the clip's record reads")).collect();
    assert!(stored.iter().all(|body| body.source == Source::Observed), "observed: {stored:?}");
    assert!(stored.iter().all(|body| body.level == core_pack_api::rows::scope::level::SEALED), "sealed: {stored:?}");
}

/// The ceiling on what a caller sends: one mark more than `MARKS_CEILING` is refused by that name, and writes nothing.
#[test]
fn a_capture_with_more_marks_than_the_ceiling_is_refused_and_names_the_ceiling() {
    let mut bench = Bench::new();
    let capture = |bench: &mut Bench, marks: usize| {
        let args = CaptureArgs { text: "an ordinary copy".into(), copied_at_ms: 1, marks: vec!["public.utf8-plain-text".to_owned(); marks] };
        bench.act(person(), &verbs::CAPTURE, &args, 1_000, &Deleting::default())
    };
    let refusal = capture(&mut bench, MARKS_CEILING + 1).expect_err("one mark too many");
    assert_eq!(refusal.word, words::TOO_MANY_MARKS);
    assert!(refusal.why.contains("MARKS_CEILING") && refusal.why.contains("1024"), "{}", refusal.why);
    assert_eq!(bench.listed(), 0);
    capture(&mut bench, MARKS_CEILING).expect("the ceiling itself is taken");
    assert_eq!(bench.listed(), 1);
}
