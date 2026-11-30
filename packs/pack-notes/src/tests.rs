//! The pack's own tests, run alone (`cargo test -p pack-notes --lib`).
//!
//! [`Bench`] stands where the Gate stands: it makes the context, hands the body its input inside
//! the core's frame and a plain view of an in-memory store, stamps the body's batch with
//! `Change::from_batch` and applies it through the store's one write handle. It judges nothing: no
//! power, no narrowing of the view, no check that a batch writes only the pack's own kinds. The
//! pack in a real vault, through the Gate, is `tests/real_vault.rs` (DESIGN.md 4.3 item 16); the
//! four faults it found at the joins are ones this bench cannot meet (NOTES.md, "In a real vault").

use core_schedule::TriggerRules;
use crate::body::{DigestRow, day_of, digest_key};
use crate::declaration::{DAY_MS, NO_CAP};
use crate::forms::*;
use crate::*;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::{Holder, HolderKind};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Phase, SettingsInForce, Version, check_outcomes};
use core_pack::{CORE, put_together, validate};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_pack_api::decls::setting::{Carrier, Value, WorkBound};
use core_pack_api::rows::store::{Batch, Change, Stamp, View};
use core_store::{Store, WriteHandle};
use serde::Serialize;

const TEST: Purpose = Purpose::new("notes.test");

fn id(text: &str) -> Id {
    Id::of(TEST, &[text.as_bytes()])
}

fn project(name: &str) -> Place {
    Place { world: id("world"), facet: Axis::Whole, relationship: Axis::Whole, project: Axis::One(id(name)) }
}

fn person(name: &str) -> Holder {
    Holder { kind: HolderKind::Person, id: id(name) }
}

/// The values in force of the pack's keys at their defaults, as the Gate would hand them.
fn defaults() -> SettingsInForce {
    declaration().keys.into_iter().map(|k| (k.name, k.default)).collect()
}

fn with(key: Name, value: i64) -> SettingsInForce {
    let mut s = defaults();
    s.insert(key, Value::Int(value));
    s
}

fn read<T: for<'a> serde::Deserialize<'a>>(bytes: &[u8]) -> T {
    postcard::from_bytes(bytes).expect("the body's output reads as its declared form")
}

fn bytes<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("a test's arguments encode")
}

/// A body of this pack reaches nobody in these tests.
struct NoCalls;

impl CoreCalls for NoCalls {
    fn call_verb(&self, verb: &Name, _input: &[u8]) -> core_pack_api::InnerCall {
        core_pack_api::InnerCall::Refused(Refusal::new(words::NO_SUCH_ENTRY, format!("no core in this test answers {verb}")))
    }
    fn send_outside(&self, port: &Name, _request: &[u8], _bound: Option<&core_pack_api::BoundEnvelope>) -> Result<u32, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("no core in this test answers {port}")))
    }
    fn stage_blob(&self, _bytes: &[u8]) -> Result<core_pack_api::rows::store::BlobHash, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, "no core in this test stages bytes"))
    }
    fn read_blob(&self, _view: &dyn View, _row: &core_pack_api::rows::store::RowKey, _hash: &core_pack_api::rows::store::BlobHash, _range: core_pack_api::rows::store::ByteRange) -> Result<Vec<u8>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, "no core in this test reads bytes"))
    }
    fn call_port(&self, port: &Name, _input: &[u8]) -> Result<Vec<u8>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("no core in this test answers {port}")))
    }
    fn memory(&self) -> &dyn core_pack_api::rows::memory::MemoryCalls {
        &core_memory::narrowed::NarrowedMemory
    }
}

/// Stands where the Gate will stand (see the file's head).
struct Bench {
    store: Store,
    write: WriteHandle,
    body: NotesBody,
    acts: u64,
}

impl Bench {
    fn new() -> Bench {
        let (store, write) = Store::open_in_memory();
        Bench { store, write, body: body(), acts: 0 }
    }

    /// A context for a new act by `actor` at `place` at the moment `at`.
    fn cx(&mut self, actor: Holder, place: Place, at: u64, settings: SettingsInForce) -> ActContext {
        self.acts += 1;
        // TRIAL[seam-T13]: this bench narrows by its view alone; brief 23's real-vault tests hand a body the reader's scope.
        let scope = core_pack_api::rows::scope::ScopeValue::nothing(actor.id, Moment(at));
        ActContext { actor, for_whom: actor, place, settings, at: Moment(at), act: id(&format!("act-{}", self.acts)), scope }
    }

    /// The body called as the Gate calls it: `args` inside the core's frame, with no place (every
    /// verb of this pack acts at the call's place).
    fn call(&self, cx: &ActContext, entry: &Name, args: &[u8]) -> Result<Answer, Refusal> {
        let view = self.store.snapshot();
        let input = core_pack_api::ActInput { args: args.to_vec(), ..core_pack_api::ActInput::default() }.encode();
        self.body.call(entry, cx, &view, &input, &NoCalls)
    }

    /// Stamps and applies a batch, as the Gate's commit will.
    fn apply(&mut self, cx: &ActContext, batch: Batch) {
        let stamp = Stamp { who: cx.actor.id, when: cx.at, basis: cx.act, machine: id("machine") };
        self.write.apply(Change::from_batch(batch, &stamp)).expect("a fresh batch over the view it was made from lands");
    }

    /// One act: the body answers, the batch is applied, the output is given back.
    fn act(&mut self, cx: &ActContext, entry: &Name, args: &[u8]) -> Result<Vec<u8>, Refusal> {
        let answer = self.call(cx, entry, args)?;
        self.apply(cx, answer.batch);
        Ok(answer.output)
    }

    fn put(&mut self, who: &str, place: Place, at: u64, text: &str) -> PutOutput {
        let cx = self.cx(person(who), place, at, defaults());
        read(&self.act(&cx, &verbs::PUT, &bytes(&PutArgs { text: text.into() })).expect("the note is put"))
    }

    fn list(&mut self, place: Place, at: u64, count: Option<u32>, settings: SettingsInForce) -> Vec<NoteSeen> {
        let cx = self.cx(person("ana"), place, at, settings);
        read(&self.call(&cx, &verbs::LIST, &bytes(&ListArgs { count })).expect("a list answers").output)
    }

    fn find(&mut self, place: Place, at: u64, words: &str) -> Vec<NoteFound> {
        let cx = self.cx(person("ana"), place, at, defaults());
        read(&self.call(&cx, &verbs::FIND, &bytes(&FindArgs { words: words.into(), count: None })).expect("a find answers").output)
    }

    /// A run of the digest's job under the pack's own Grant.
    fn run_job(&mut self, place: Place, at: u64) -> (u64, bool) {
        let cx = self.cx(Holder::pack(id("pack-notes")), place, at, defaults());
        let answer = self.call(&cx, &JOB_DIGEST_COUNT, &[]).expect("the job's body answers");
        let wrote = !answer.batch.is_empty();
        self.apply(&cx, answer.batch);
        (read(&answer.output), wrote)
    }

    fn digests(&mut self, place: Place, at: u64) -> Vec<(u64, u64)> {
        let cx = self.cx(person("ana"), place, at, defaults());
        let seen: Vec<DigestSeen> = read(&self.call(&cx, &verbs::DIGEST_READ, &bytes(&DigestArgs {})).expect("a read answers").output);
        seen.into_iter().map(|d| (d.day, d.count)).collect()
    }
}

fn texts(seen: &[NoteSeen]) -> Vec<&str> {
    seen.iter().map(|n| n.text.as_str()).collect()
}

// ---------------------------------------------------------------------------------------------
// The declaration
// ---------------------------------------------------------------------------------------------

#[test]
fn the_declaration_validates_and_the_body_is_pinned_to_it() {
    let decl = declaration();
    validate(&decl).expect("the notes pack's declaration validates");
    assert_eq!(body().pin(), decl.pin());
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    // Every refusal the body can give ends in a word it declared.
    for w in words::ALL {
        assert!(decl.words.error_words.contains(w));
    }
}

#[test]
fn the_pack_goes_into_a_build_beside_the_core_with_no_change_to_it() {
    // The core's own declaration is the Gate's to put together; here it holds only Memory's kinds,
    // the part this pack's kinds name.
    let mut core = Declaration::new(CORE, Version::new(0, 0, 1));
    core.kinds = core_memory::kinds();
    let tables = put_together(&core, &[declaration()]).expect("the pack fits a build of the core");
    // Five verbs and the job's own verb (notes-18).
    assert_eq!(tables.verbs_of(&PACK).count(), 6);
    assert!(tables.verbs.get(&JOB_DIGEST_COUNT).is_some(), "the job is also a verb of its name");
    assert_eq!(tables.hooks_on(&verbs::PUT, Phase::After).count(), 1);
    assert!(tables.jobs.contains(&JOB_DIGEST_COUNT));
    assert_eq!(tables.kinds.owner_of(&kinds::NOTE), Some(&PACK));
    let entry = |verb: &Name| tables.verbs.get(verb).expect("declared").holds_on_silence;
    assert!(!entry(&verbs::PUT), "put is undone by archive");
    assert!(entry(&verbs::ARCHIVE), "archive names no way to be undone, so it holds on silence");
    assert!(!entry(&verbs::LIST), "a read is never asked");

    // Card T15: a check-in class nobody declares stops the build.
    let mut odd = declaration();
    for verb in &mut odd.verbs {
        if let core_pack_api::Access::Write { class, .. } = &mut verb.access {
            *class = Name::new("checkin.no_such_class");
        }
    }
    assert_eq!(put_together(&core, &[odd]).unwrap_err().word, core_pack::words::UNKNOWN_REFERENCE);
}

#[test]
fn the_cadence_key_reads_as_the_jobs_trigger() {
    let every = declaration().keys.into_iter().find(|k| k.name == keys::DIGEST_EVERY).expect("declared");
    assert_eq!(Trigger::from_value(&every.default), Ok(Trigger::Every { period_ms: DAY_MS, first: None }));
}

#[test]
fn a_cap_whose_default_refuses_work_must_name_its_carrier() {
    let capped = |refuses: Option<Option<Carrier>>| {
        let mut d = declaration();
        let key = d.keys.iter_mut().find(|k| k.name == keys::MAX_BYTES).expect("declared");
        key.default = Value::Int(4096);
        key.strictest = Value::Int(4096);
        if let Some(carrier) = refuses {
            *key = key.clone().refuses_work(WorkBound::Cap, carrier);
        }
        validate(&d)
    };
    // The contract's rule: a default that says it refuses work and names no carrier is refused.
    let refused = capped(Some(None)).expect_err("a refusing default names its carrier");
    assert_eq!(refused.word, core_setting::words::DEFAULT_WITHOUT_CARRIER);
    // With a carrier it passes; whether the carrier is true is a reader's to judge.
    assert!(capped(Some(Some(Carrier::ProofOrFact { what: "a parser's bound".into() }))).is_ok());
    // TRIAL[notes-14]: the same cap that does not say it refuses work passes; nothing makes it say so.
    assert!(capped(None).is_ok());
}

// ---------------------------------------------------------------------------------------------
// The verbs
// ---------------------------------------------------------------------------------------------

#[test]
fn put_then_list_and_find_give_the_note() {
    let mut b = Bench::new();
    let here = project("garden");
    let put = b.put("ana", here, 1_000, "buy seeds for the tomatoes");
    assert_eq!(put.bytes, 26);

    let listed = b.list(here, 2_000, None, defaults());
    assert_eq!(texts(&listed), ["buy seeds for the tomatoes"]);
    assert_eq!(listed[0].note, put.note);
    assert_eq!(listed[0].writer, id("ana"));
    assert_eq!(listed[0].written, Moment(1_000));

    let found = b.find(here, 2_000, "tomatoes");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].note.note, put.note);
    assert!(found[0].score > 0.0);
    assert!(b.find(here, 2_000, "potatoes").is_empty());
}

#[test]
fn a_read_answers_an_empty_batch() {
    let mut b = Bench::new();
    let here = project("garden");
    b.put("ana", here, 1_000, "water the beans");
    b.run_job(here, DAY_MS);
    let cx = b.cx(person("ana"), here, DAY_MS + 1, defaults());
    for (verb, args) in [
        (verbs::LIST, bytes(&ListArgs::default())),
        (verbs::FIND, bytes(&FindArgs { words: "beans".into(), count: None })),
        (verbs::DIGEST_READ, bytes(&DigestArgs {})),
    ] {
        let answer = b.call(&cx, &verb, &args).expect("a read answers");
        assert!(answer.batch.is_empty() && answer.batch.expects.is_empty(), "{verb} wrote");
        assert!(!answer.output.is_empty());
    }
}

#[test]
fn put_refuses_an_empty_note_and_a_note_over_the_cap_in_force() {
    let mut b = Bench::new();
    let here = project("garden");
    let cx = b.cx(person("ana"), here, 1_000, defaults());
    let refused = b.call(&cx, &verbs::PUT, &bytes(&PutArgs { text: "  ".into() })).expect_err("empty");
    assert_eq!(refused.word, words::NOTE_EMPTY);

    // The default is no cap: a long note goes in.
    let long = "word ".repeat(2_000);
    assert_eq!(NO_CAP, i64::MAX);
    assert!(b.call(&cx, &verbs::PUT, &bytes(&PutArgs { text: long.clone() })).is_ok());

    // A cap someone set is in force: the same note is refused, a short one is not.
    let capped = b.cx(person("ana"), here, 1_000, with(keys::MAX_BYTES, 64));
    let refused = b.call(&capped, &verbs::PUT, &bytes(&PutArgs { text: long })).expect_err("over the cap");
    assert_eq!(refused.word, words::NOTE_TOO_LONG);
    assert!(b.call(&capped, &verbs::PUT, &bytes(&PutArgs { text: "short".into() })).is_ok());

    // A value that does not read as a number counts as the strictest, which is no cap (SG-2).
    let mut odd = defaults();
    odd.insert(keys::MAX_BYTES, Value::Text("many".into()));
    let cx = b.cx(person("ana"), here, 1_000, odd);
    assert!(b.call(&cx, &verbs::PUT, &bytes(&PutArgs { text: "word ".repeat(100) })).is_ok());
}

#[test]
fn the_batches_of_put_and_archive_hold_rows_of_memorys_own_kinds() {
    // TRIAL[notes-17]: a check that a pack's batch writes only the pack's own kinds would refuse both.
    let mut b = Bench::new();
    let here = project("garden");
    let kinds_of = |batch: &Batch| -> Vec<Name> {
        let mut k: Vec<Name> = batch.wants.iter().filter_map(|w| match w {
            core_pack_api::rows::store::Want::Put(d) => Some(d.kind.clone()),
            _ => None,
        }).collect();
        k.sort();
        k.dedup();
        k
    };
    let cx = b.cx(person("ana"), here, 1_000, defaults());
    let put = b.call(&cx, &verbs::PUT, &bytes(&PutArgs { text: "net the brassicas".into() })).expect("put");
    let put_kinds = kinds_of(&put.batch);
    assert!(put_kinds.contains(&kinds::NOTE));
    assert!(put_kinds.iter().any(|k| k.is_under(&core_memory::index::INDEX_PREFIX)), "{put_kinds:?}");
    let note: PutOutput = read(&put.output);
    b.apply(&cx, put.batch);

    let cx = b.cx(person("ana"), here, 2_000, defaults());
    let archive = b.call(&cx, &verbs::ARCHIVE, &bytes(&ArchiveArgs { note: note.note })).expect("archive");
    assert_eq!(kinds_of(&archive.batch), [core_pack_api::rows::memory::KIND_ARCHIVE_MARK]);
}

#[test]
fn a_repeat_of_the_same_act_writes_no_second_note() {
    let mut b = Bench::new();
    let here = project("garden");
    let cx = b.cx(person("ana"), here, 1_000, defaults());
    let args = bytes(&PutArgs { text: "prune the roses".into() });
    b.act(&cx, &verbs::PUT, &args).expect("the first put");
    let again = b.call(&cx, &verbs::PUT, &args).expect_err("the same act again");
    assert_eq!(again.word, core_memory::words::ROW_EXISTS);
    assert_eq!(b.list(here, 2_000, None, defaults()).len(), 1);
}

#[test]
fn list_gives_the_newest_first_cut_at_the_count() {
    let mut b = Bench::new();
    let here = project("garden");
    for (at, text) in [(1_000, "first"), (3_000, "third"), (2_000, "second")] {
        b.put("ana", here, at, text);
    }
    assert_eq!(texts(&b.list(here, 9_000, None, defaults())), ["third", "second", "first"]);
    assert_eq!(texts(&b.list(here, 9_000, None, with(keys::DEFAULT_COUNT, 2))), ["third", "second"]);
    assert_eq!(texts(&b.list(here, 9_000, Some(1), with(keys::DEFAULT_COUNT, 2))), ["third"]);
}

#[test]
fn list_and_find_stay_inside_the_call_place() {
    let mut b = Bench::new();
    let (garden, kitchen) = (project("garden"), project("kitchen"));
    b.put("ana", garden, 1_000, "seeds for the garden");
    b.put("ana", kitchen, 1_000, "seeds for the bread");
    assert_eq!(texts(&b.list(garden, 2_000, None, defaults())), ["seeds for the garden"]);
    let found = b.find(kitchen, 2_000, "seeds");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].note.text, "seeds for the bread");
}

#[test]
fn find_ranks_only_notes_among_the_hits_it_is_handed() {
    let mut b = Bench::new();
    let here = project("garden");
    b.put("ana", here, 1_000, "the tomatoes need water");
    b.put("ana", here, 2_000, "tomatoes tomatoes tomatoes, pick the tomatoes");
    // A record of another kind with the same words, in the same table (Memory's own record).
    let other = core_memory::kinds().into_iter().find(|k| k.name == core_memory::shapes::KIND_RECORD).expect("Memory's record");
    let cx = b.cx(person("ana"), here, 3_000, defaults());
    let wcx = core_pack_api::rows::memory::WriteContext {
        writer: core_pack_api::rows::memory::Writer { id: cx.actor.id, class: core_pack_api::rows::memory::WriterClass::Agent },
        at: cx.at,
    };
    let record = core_pack_api::rows::memory::NewRecord {
        place: here,
        text: "tomatoes in another kind".into(),
        fields: Default::default(),
        source: core_pack_api::rows::memory::Source::Generated,
        level: 1,
        written_from: Vec::new(),
        origin: b"other".to_vec(),
    };
    let (_, batch) = core_memory::put_record(&b.store.snapshot(), &other, &wcx, record).expect("Memory's own record");
    b.apply(&cx, batch);

    let found = b.find(here, 4_000, "tomatoes");
    assert_eq!(found.len(), 2, "the record of another kind is not a note");
    assert_eq!(found[0].note.text, "tomatoes tomatoes tomatoes, pick the tomatoes");
    assert!(found[0].score >= found[1].score);
}

#[test]
fn archive_takes_the_note_out_of_list_and_find() {
    let mut b = Bench::new();
    let (here, elsewhere) = (project("garden"), project("kitchen"));
    let kept = b.put("ana", here, 1_000, "mulch the beds");
    let gone = b.put("ana", here, 2_000, "mulch the paths");

    let other_place = b.cx(person("ana"), elsewhere, 3_000, defaults());
    let refused = b.call(&other_place, &verbs::ARCHIVE, &bytes(&ArchiveArgs { note: gone.note })).expect_err("not at this place");
    assert_eq!(refused.word, words::NO_SUCH_NOTE);

    let cx = b.cx(person("ana"), here, 3_000, defaults());
    let out: ArchiveOutput = read(&b.act(&cx, &verbs::ARCHIVE, &bytes(&ArchiveArgs { note: gone.note })).expect("archived"));
    assert_eq!(out.note, gone.note);

    let listed = b.list(here, 4_000, None, defaults());
    assert_eq!(listed.iter().map(|n| n.note).collect::<Vec<_>>(), [kept.note]);
    assert_eq!(b.find(here, 4_000, "mulch").len(), 1);

    let cx = b.cx(person("ana"), here, 5_000, defaults());
    let again = b.call(&cx, &verbs::ARCHIVE, &bytes(&ArchiveArgs { note: gone.note })).expect_err("archived already");
    assert_eq!(again.word, words::NO_SUCH_NOTE);
}

// ---------------------------------------------------------------------------------------------
// The job
// ---------------------------------------------------------------------------------------------

#[test]
fn the_job_counts_the_notes_written_since_the_last_digest() {
    let mut b = Bench::new();
    let here = project("garden");
    let day = |d: u64, ms: u64| d * DAY_MS + ms;

    b.put("ana", here, day(10, 1_000), "one");
    b.put("ben", here, day(10, 2_000), "two");
    assert_eq!(b.run_job(here, day(10, 5_000)), (2, true));
    assert_eq!(b.digests(here, day(10, 5_001)), [(10, 2)]);

    // A later run counts on from the moment the last one counted through.
    b.put("ana", here, day(10, 6_000), "three");
    assert_eq!(b.run_job(here, day(10, 7_000)), (1, true));
    assert_eq!(b.digests(here, day(10, 7_001)), [(10, 3)]);

    // Nothing new: the run writes nothing.
    assert_eq!(b.run_job(here, day(10, 8_000)), (0, false));

    // A run that comes late (day 13 for a note of day 11) runs once and counts each note on its own day.
    b.put("ana", here, day(11, 1_000), "four");
    b.put("ana", here, day(12, 1_000), "five");
    assert_eq!(b.run_job(here, day(13, 1_000)), (2, true));
    assert_eq!(b.digests(here, day(13, 1_001)), [(10, 3), (11, 1), (12, 1)]);

    // The cursor is kept in the declared rows and nowhere else.
    let view = b.store.snapshot();
    let row = view.get(&digest_key(&here, 12)).expect("the digest of day 12");
    assert_eq!(row.read::<DigestRow>().map(|d| d.counted_through), Some(Moment(day(13, 1_000))));
    assert_eq!(day_of(Moment(day(12, 1_000))), 12);
}

#[test]
fn the_job_keeps_one_digest_per_place() {
    let mut b = Bench::new();
    let (garden, kitchen) = (project("garden"), project("kitchen"));
    b.put("ana", garden, 1_000, "one");
    b.put("ana", kitchen, 1_000, "two");
    b.put("ana", kitchen, 2_000, "three");
    // The job's context names the whole world; every project lies inside it.
    let world = Place::whole_world(id("world"));
    assert_eq!(b.run_job(world, 5_000), (3, true));
    assert_eq!(b.digests(garden, 6_000), [(0, 1)]);
    assert_eq!(b.digests(kitchen, 6_000), [(0, 2)]);
}

// ---------------------------------------------------------------------------------------------
// The hook
// ---------------------------------------------------------------------------------------------

#[test]
fn the_hook_annotates_the_receipt_and_its_outcomes_pass_the_check() {
    let mut b = Bench::new();
    let here = project("garden");
    let cx = b.cx(person("ana"), here, 1_000, defaults());
    let args = bytes(&PutArgs { text: "stake the peas".into() });
    let output = b.act(&cx, &verbs::PUT, &args).expect("put");
    let decl = declaration().hooks.into_iter().find(|h| h.name == HOOK_ANNOTATE_LENGTH).expect("declared");

    let point = HookPoint { verb: verbs::PUT, phase: Phase::After, args: args.clone(), result: Some(output) };
    let outcomes = b.body.hook(&HOOK_ANNOTATE_LENGTH, &cx, &b.store.snapshot(), &point).expect("the hook answers");
    assert_eq!(outcomes, [HookOutcome::Annotate("note of 14 bytes".into())]);
    check_outcomes(&decl, &outcomes).expect("the hook returns only what it declared");

    // The check refuses what the hook did not declare.
    let undeclared = [HookOutcome::AddNote("more".into())];
    assert_eq!(check_outcomes(&decl, &undeclared).map_err(|r| r.word), Err(core_pack::words::HOOK_OUTCOME_NOT_ALLOWED));

    // Before the verb there is no result to read.
    let before = HookPoint { verb: verbs::PUT, phase: Phase::Before, args, result: None };
    let refused = b.body.hook(&HOOK_ANNOTATE_LENGTH, &cx, &b.store.snapshot(), &before).expect_err("no result");
    assert_eq!(refused.word, words::HOOK_POINT_UNREADABLE);
}

#[test]
fn a_name_or_an_input_the_body_does_not_have_is_refused() {
    let mut b = Bench::new();
    let cx = b.cx(person("ana"), project("garden"), 1_000, defaults());
    let refused = b.call(&cx, &Name::new("notes.note.delete"), &[]).expect_err("no such verb");
    assert_eq!(refused.word, words::NO_SUCH_ENTRY);
    let refused = b.call(&cx, &verbs::PUT, &[0xff, 0xff]).expect_err("not a put's arguments");
    assert_eq!(refused.word, words::INPUT_UNREADABLE);
    let point = HookPoint { verb: verbs::PUT, phase: Phase::After, args: Vec::new(), result: None };
    let refused = b.body.hook(&Name::new("notes.other_hook"), &cx, &b.store.snapshot(), &point).expect_err("no such hook");
    assert_eq!(refused.word, words::NO_SUCH_ENTRY);
}

/// A pack's closed list of words, derived in a crate that names `core-pack-api` and not `core-base`: the derive
/// is told where the trait is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, core_pack_api::base::register::Words)]
#[words(crate = "core_pack_api::base")]
#[register("notes.test_shelf", rename_all = "snake_case")]
enum Shelf {
    Inbox,
    ReadLater,
}

#[test]
fn a_pack_derives_a_list_of_words_through_the_contract_alone() {
    use core_pack_api::base::register::Words;
    assert_eq!(Shelf::NAME, "notes.test_shelf");
    assert_eq!(Shelf::ROWS, &[Shelf::Inbox, Shelf::ReadLater]);
    assert_eq!(Shelf::ReadLater.as_str(), "read_later");
    assert_eq!(Shelf::named("inbox"), Some(Shelf::Inbox));
}
