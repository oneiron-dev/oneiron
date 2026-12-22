//! The pack's own tests, run alone (`cargo test -p proofs-test-client --lib`).
//!
//! [`Bench`] stands where the Gate stands: it makes the context, hands the body its input inside
//! the core's frame and a plain view of an in-memory store, stamps the body's batch with
//! `Change::from_batch` and applies it through the store's one write handle. It judges nothing: no
//! power, no narrowing of the view, no check that a batch writes only the pack's own kinds. The
//! pack in a real vault, through the Gate, is `tests/real_vault.rs` (DESIGN.md 4.3 item 16); the
//! four faults it found at the joins are ones this bench cannot meet (NOTES.md, "In a real vault").

use crate::forms::*;
use crate::*;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::{Holder, HolderKind};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, SettingsInForce};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_pack_api::decls::setting::{Value};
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
    fn stage_blob(&self, _bytes: &[u8]) -> Result<core_pack_api::rows::store::BlobHash, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, "no core in this test stages bytes"))
    }
    fn read_blob(&self, _view: &dyn View, _row: &core_pack_api::rows::store::RowKey, _hash: &core_pack_api::rows::store::BlobHash, _range: core_pack_api::rows::store::ByteRange) -> Result<Vec<u8>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, "no core in this test reads bytes"))
    }
    fn fill_outcome(&self, _: &core_pack_api::PortCall) -> Option<core_pack_api::PortAnswer> {
        None
    }
    fn call_port(&self, call: &core_pack_api::PortCall, _request: &[u8], _bound: Option<&core_pack_api::BoundEnvelope>) -> core_pack_api::PortAnswer {
        core_pack_api::PortAnswer::Refused(Refusal::new(words::NO_SUCH_ENTRY, format!("no core in this test answers {}", call.port)))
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

// ---------------------------------------------------------------------------------------------
// The verbs
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// The job
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// The hook
// ---------------------------------------------------------------------------------------------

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
