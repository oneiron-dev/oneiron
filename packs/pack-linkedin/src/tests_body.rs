//! The entries below the Gate, on a bench: a real store in memory, Memory's own move for the journal row, and a
//! scripted box whose verbs answer as the browser-automation pack's published names say. Through the base host the
//! send cannot run yet: a fill may not call the box's verbs (need G74, `tests/linkedin/gate.rs`). These tests prove
//! the entries' own rules: one press, the journal before it, a repeat that presses nothing, the read-back that
//! never says "not there", the session that ended, the request to connect that already stands.

use crate::forms::*;
use crate::*;
use core_memory::narrowed::NarrowedMemory;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, HolderKind};
use core_pack_api::rows::memory::{Filter, Found, MemoryCalls, NewRecord, Query, RecordId, Seen, Source, TABLE_RECORD, WriteContext, Writer, WriterClass, record_key};
use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, Change, Draft, KindDecl, Row, RowKey, Shape, Stamp, View, Want};
use core_pack_api::{ActContext, ActInput, Answer, BoundEnvelope, CompiledBody, CoreCalls, HeldAct, InnerCall, PortAnswer, PortCall, Recipient, RecipientRole, SettingsInForce};
use core_store::{Store, WriteHandle};
use std::cell::{Cell, RefCell};

const TEST: Purpose = Purpose::new("linkedin.bench");
const THREAD: &str = "2-OWE4YTFhMjM";
const WORDS: &str = "the kestrel hovers above the stubble field";

fn id(text: &str) -> Id {
    Id::of(TEST, &[text.as_bytes()])
}

fn home() -> Place {
    Place::whole_world(id("home"))
}

fn owner() -> Holder {
    Holder { kind: HolderKind::Person, id: id("the member") }
}

/// How the scripted box answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Site {
    Shows,
    SignedOut,
    ProfilePending,
    PersonHoldsTheSeat,
    PressIsHeld,
}

struct TheBox {
    site: Cell<Site>,
    messages: RefCell<Vec<(&'static str, &'static str, String)>>,
    /// What was typed, and into which control.
    typed: RefCell<Option<(String, String)>>,
    presses: RefCell<Vec<String>>,
}

impl TheBox {
    fn new(site: Site) -> TheBox {
        TheBox { site: Cell::new(site), messages: RefCell::new(vec![("Ada Example", "ada-example", "Are you free on Thursday?".into())]), typed: RefCell::default(), presses: RefCell::default() }
    }

    fn observed(&self) -> Observed {
        let mut observed = Observed { origin: Some("https://www.linkedin.com".into()), ..Observed::default() };
        let text = |name: &str| ObservedRow { role: "text".into(), name: name.into(), ..ObservedRow::default() };
        match self.site.get() {
            Site::SignedOut => observed.address = "https://www.linkedin.com/checkpoint/challenge/x".into(),
            Site::ProfilePending => {
                observed.address = "https://www.linkedin.com/in/ada-example/".into();
                observed.rows = vec![text("Ada Example"), ObservedRow { role: "button".into(), name: "Pending".into(), ..ObservedRow::default() }];
            }
            _ => {
                observed.address = format!("https://www.linkedin.com/messaging/thread/{THREAD}/");
                observed.rows.push(ObservedRow { role: "textbox".into(), name: "Search".into(), target: "search".into(), ..ObservedRow::default() });
                for (sender, member, words) in self.messages.borrow().iter() {
                    observed.rows.push(ObservedRow { role: "link".into(), name: (*sender).into(), href: Some(format!("https://www.linkedin.com/in/{member}/")), ..ObservedRow::default() });
                    observed.rows.extend([text("10:40 AM"), text(words)]);
                }
                observed.rows.push(ObservedRow { role: "textbox".into(), name: "Write a message…".into(), target: "composer".into(), ..ObservedRow::default() });
                observed.rows.push(ObservedRow { role: "button".into(), name: "Send".into(), target: "send".into(), press: Some(browser::PRESS_SEND), ..ObservedRow::default() });
            }
        }
        observed
    }
}

impl CoreCalls for TheBox {
    fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall {
        let frame: ActInput = postcard::from_bytes(input).expect("the inner call's frame reads");
        let started = |seat: Id| InnerCall::Done(postcard::to_allocvec(&StepStarted { step: id("step"), seat, sequence: 1, state: Name::new("browser.unknown") }).unwrap());
        if verb == &browser::SEAT_READ {
            let SeatRef { seat } = postcard::from_bytes(&frame.args).unwrap();
            return InnerCall::Done(postcard::to_allocvec(&SeatSeen { seat, state: Name::new("browser.opened"), holder: SeatHolder::Agent, engine: Name::new("browser.light"), steps: 0 }).unwrap());
        }
        if verb == &browser::OBSERVE {
            if self.site.get() == Site::PersonHoldsTheSeat {
                return InnerCall::Refused(Refusal::new(Name::new(browser::HELD_BY_PERSON), "a person holds the seat"));
            }
            return InnerCall::Done(postcard::to_allocvec(&self.observed()).unwrap());
        }
        if verb == &browser::ACT {
            let ActArgs { seat, act } = postcard::from_bytes(&frame.args).unwrap();
            if let Act::Type { target, text, .. } = act {
                *self.typed.borrow_mut() = Some((target, text));
            }
            return started(seat);
        }
        assert_eq!(verb, &browser::PRESS_SEND, "the body calls the box's look, act and press, and nothing else");
        assert!(!frame.binds.is_empty(), "the press names the turn its words come from");
        if self.site.get() == Site::PressIsHeld {
            return InnerCall::Held(HeldAct(id("held press")));
        }
        let PressArgs { seat, target } = postcard::from_bytes(&frame.args).unwrap();
        self.presses.borrow_mut().push(target);
        // Send sends what the composer holds; words typed into another box do not leave.
        if let Some((typed_into, words)) = self.typed.borrow_mut().take()
            && typed_into == "composer"
        {
            self.messages.borrow_mut().push(("Mo Member", "mo-member", words));
        }
        started(seat)
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, "no bytes here"))
    }
    fn read_blob(&self, _: &dyn View, _: &RowKey, _: &BlobHash, _: ByteRange) -> Result<Vec<u8>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, "no bytes here"))
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None
    }
    fn call_port(&self, call: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        PortAnswer::Refused(Refusal::new(words::NO_SUCH_ENTRY, format!("the body calls no port: {}", call.port)))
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
    turn: RowKey,
}

impl Bench {
    /// A store with the turn the words come from (a record of Memory's), and the member's seat named.
    fn new(core: &TheBox) -> Bench {
        let (store, write) = Store::open_in_memory();
        let settings = declaration().keys.into_iter().map(|k| (k.name, k.default)).collect();
        // The turn: a record of Memory's with the words, made with Memory's own move.
        let kind = KindDecl::new(Name::new("linkedin.bench_turn"), TABLE_RECORD, Shape::Record);
        let new = NewRecord { place: home(), text: WORDS.into(), fields: Default::default(), source: Source::Observed, level: 0, written_from: Vec::new(), origin: b"the turn".to_vec() };
        let writer = WriteContext { writer: Writer { id: owner().id, class: WriterClass::Agent }, at: Moment(1) };
        let (record, batch) = BenchMemory.put_record(&store.snapshot(), &kind, &writer, new).expect("the turn is made");
        let mut bench = Bench { store, write, acts: 0, settings, turn: record_key(record) };
        bench.apply(batch, Moment(1));
        let set: SeatSet = bench.run(&verbs::SEAT_SET, &SeatArgs { identity: id("identity"), seat: id("seat") }, Vec::new(), core).expect("the seat is named");
        assert_eq!(set.seat, id("seat"));
        bench
    }

    fn apply(&mut self, batch: Batch, at: Moment) {
        let stamp = Stamp { who: owner().id, when: at, basis: id(&format!("act {}", self.acts)), machine: id("machine") };
        self.write.apply(Change::from_batch(batch, &stamp)).expect("the batch lands over the view it was made from");
    }

    /// One act: the body answers over the store as it stands, and its batch is stamped and applied.
    fn act<T: serde::Serialize>(&mut self, entry: &Name, args: &T, recipients: Vec<Recipient>, core: &TheBox) -> Result<Answer, Refusal> {
        self.acts += 1;
        let cx = ActContext { actor: owner(), for_whom: owner(), place: home(), settings: self.settings.clone(), at: Moment(10 + self.acts), act: id(&format!("act {}", self.acts)), scope: ScopeValue::nothing(owner().id, Moment(10)) };
        let input = ActInput { args: postcard::to_allocvec(args).unwrap(), recipients, ..ActInput::default() }.encode();
        let answer = body().call(entry, &cx, &self.store.snapshot(), &input, core)?;
        self.apply(answer.batch.clone(), cx.at);
        Ok(answer)
    }

    fn run<T: serde::Serialize, A: serde::de::DeserializeOwned>(&mut self, entry: &Name, args: &T, recipients: Vec<Recipient>, core: &TheBox) -> Result<A, Refusal> {
        self.act(entry, args, recipients, core).map(|answer| postcard::from_bytes(&answer.output).expect("the entry answers its form"))
    }

    fn request(&self, word: &str, key: &str, thread: &str, text: &str) -> EncodeRequest {
        EncodeRequest { word: word.into(), key: id(key), identity: id("identity"), from: "mo-member".into(), thread: thread.into(), text: text.into(), about: None, mark: None, take_back: false, source: self.turn.clone(), source_revision: id("revision") }
    }

    fn journal(&self) -> Vec<(Vec<u8>, Row)> {
        self.store.snapshot().scan(&kinds::SEND, &[])
    }
}

fn one(to: &str) -> Vec<Recipient> {
    vec![Recipient { role: RecipientRole::To, address: to.into() }]
}

/// Sentence 1's filler half, and sentence 2's "nothing pressed a second time": the send reads the seat, journals
/// the ids it saw before, types the words and presses Send ONCE, all in one batch; a repeat under the same key
/// answers from the journal and presses nothing; the journal holds no word of the send.
#[test]
fn a_send_journals_what_it_saw_types_and_presses_once_and_a_repeat_under_its_key_presses_nothing() {
    let core = TheBox::new(Site::Shows);
    let mut bench = Bench::new(&core);
    let request = bench.request("send", "send 1", THREAD, WORDS);
    let encoded: Encoded = bench.run(&verbs::ENCODE, &request, one("ada-example"), &core).expect("the send answers");
    assert_eq!(encoded, Encoded::Leaving, "a press is no proof: the outcome is the read-back's");
    assert_eq!((core.presses.borrow().clone(), core.messages.borrow().len()), (vec!["send".to_string()], 2), "one press of the Send control, the words typed into the composer and not into the search box above it");
    let journal = bench.journal();
    assert_eq!(journal.len(), 1);
    let row: SendRow = journal[0].1.read_in_form().expect("the journal row reads");
    assert_eq!((row.seat, row.before.len(), row.state), (id("seat"), 1, SendState::Pressed), "it saw one message before the press");
    assert!(!journal[0].1.body.windows(WORDS.len()).any(|w| w == WORDS.as_bytes()), "the journal holds no word of the send");
    let again: Encoded = bench.run(&verbs::ENCODE, &request, one("ada-example"), &core).expect("the repeat answers");
    assert_eq!((again, core.presses.borrow().len()), (Encoded::Leaving, 1), "the repeat pressed nothing");
}

/// The read-back: the box's look names no sender and no id, so the words on the page prove nothing and the
/// look-up says "cannot tell", never "not there" (the channels pack would settle a failure from it); a seat a person
/// holds waits for that person; no journal row is no proof either. Nothing is pressed.
#[test]
fn the_read_back_of_page_text_cannot_tell_and_never_says_not_there_and_a_seat_a_person_holds_waits_for_them() {
    let core = TheBox::new(Site::Shows);
    let mut bench = Bench::new(&core);
    let _: Encoded = bench.run(&verbs::ENCODE, &bench.request("send", "send 1", THREAD, WORDS), one("ada-example"), &core).unwrap();
    let ask = |key: &str| LookupRequest { identity: id("identity"), key: id(key) };
    assert_eq!(bench.run::<_, LookedUp>(&verbs::LOOKUP, &ask("send 1"), Vec::new(), &core).unwrap(), LookedUp::CannotTell);
    assert_eq!(bench.run::<_, LookedUp>(&verbs::LOOKUP, &ask("never sent"), Vec::new(), &core).unwrap(), LookedUp::CannotTell, "no row proves nothing");
    core.site.set(Site::PersonHoldsTheSeat);
    assert_eq!(bench.run::<_, LookedUp>(&verbs::LOOKUP, &ask("send 1"), Vec::new(), &core).unwrap(), LookedUp::WaitsForAPerson);
    assert_eq!(core.presses.borrow().len(), 1, "the look-up pressed nothing");
}

/// Sentence 7, the first loss: a session that ended (a checkpoint asks the member's second factor) presses nothing,
/// writes nothing, and the refusal says the member signs in again; the pull stops the same way and moves no cursor.
#[test]
fn a_session_that_ended_presses_nothing_and_the_send_and_the_pull_are_refused_with_linkedin_session_ended() {
    let core = TheBox::new(Site::SignedOut);
    let mut bench = Bench::new(&core);
    let refusal = bench.act(&verbs::ENCODE, &bench.request("send", "send 1", THREAD, WORDS), one("ada-example"), &core).unwrap_err();
    assert_eq!(refusal.word, words::SESSION_ENDED);
    let pull = bench.act(&verbs::PULL_PLAN, &PullRequest { identity: id("identity"), from: "mo-member".into(), cursor: Some("fallback-0011223344556677".into()) }, Vec::new(), &core).unwrap_err();
    assert_eq!(pull.word, words::SESSION_ENDED, "the pull stops; a refusal moves no cursor");
    assert!(core.presses.borrow().is_empty() && bench.journal().is_empty());
}

/// Sentence 5: a request to connect to a member whose request is pending presses nothing and reports what exists;
/// its look-up reports it again.
#[test]
fn a_request_to_connect_to_a_pending_member_presses_nothing_and_reports_already_pending() {
    let core = TheBox::new(Site::ProfilePending);
    let mut bench = Bench::new(&core);
    let encoded: Encoded = bench.run(&verbs::ENCODE, &bench.request("connect", "connect 1", "ada-example", ""), one("ada-example"), &core).unwrap();
    assert_eq!(encoded, Encoded::Failed { reason: "already_pending".into() });
    assert!(core.presses.borrow().is_empty(), "nothing pressed");
    let looked: LookedUp = bench.run(&verbs::LOOKUP, &LookupRequest { identity: id("identity"), key: id("connect 1") }, Vec::new(), &core).unwrap();
    assert_eq!(looked, LookedUp::Refused { reason: "already_stands".into() });
}

/// A press the Gate holds for an ask: the send waits on it and journals nothing yet (it runs again after the yes).
#[test]
fn a_held_press_makes_the_send_wait_on_it() {
    let core = TheBox::new(Site::PressIsHeld);
    let mut bench = Bench::new(&core);
    let answer = bench.act(&verbs::ENCODE, &bench.request("send", "send 1", THREAD, WORDS), one("ada-example"), &core).unwrap();
    assert_eq!(answer.waits_on, Some(HeldAct(id("held press"))));
    assert!(answer.batch.wants.iter().all(|want| !matches!(want, Want::Put(draft) if draft.key.table == kinds::SEND)), "no journal before the press is asked");
}

/// Sentence 7, the second loss: with `linkedin.sweeps` off, a send that names a list of people in one act is
/// refused and the refusal names the key; with the key on it goes.
#[test]
fn with_sweeps_off_a_send_to_a_list_of_people_is_refused_naming_the_key_and_with_the_key_on_it_goes() {
    let core = TheBox::new(Site::Shows);
    let mut bench = Bench::new(&core);
    let two = vec![Recipient { role: RecipientRole::To, address: "ada-example".into() }, Recipient { role: RecipientRole::To, address: "bo-sample".into() }];
    let refusal = bench.act(&verbs::ENCODE, &bench.request("send", "send 1", THREAD, WORDS), two.clone(), &core).unwrap_err();
    assert_eq!(refusal.word, words::NO_SWEEPS);
    assert!(refusal.why.contains(keys::SWEEPS.as_str()), "{refusal:?}");
    assert!(core.presses.borrow().is_empty());
    bench.settings.insert(keys::SWEEPS, core_pack_api::decls::setting::Value::Bool(true));
    let encoded: Encoded = bench.run(&verbs::ENCODE, &bench.request("send", "send 2", THREAD, WORDS), two, &core).unwrap();
    assert_eq!((encoded, core.presses.borrow().len()), (Encoded::Leaving, 1));
}

/// Sentence 4's filler half: the pull hands the seat's page on, and it is decoded into one event per message of
/// another member, by LinkedIn's ids and that member's profile key; the same page gives the same events.
#[test]
fn a_pulled_page_decodes_into_one_event_per_message_of_another_member_and_the_same_page_gives_the_same_events() {
    let core = TheBox::new(Site::Shows);
    let mut bench = Bench::new(&core);
    let _: Encoded = bench.run(&verbs::ENCODE, &bench.request("send", "send 1", THREAD, WORDS), one("ada-example"), &core).unwrap();
    let pulled: Pulled = bench.run(&verbs::PULL_PLAN, &PullRequest { identity: id("identity"), from: "mo-member".into(), cursor: None }, Vec::new(), &core).unwrap();
    assert!(pulled.cursor.is_some_and(|c| c.starts_with("fallback-")), "the cursor is the last message's id");
    let request = DecodeRequest { identity: id("identity"), bytes: pulled.bytes };
    let decoded: Decoded = bench.run(&verbs::DECODE, &request, Vec::new(), &core).unwrap();
    assert_eq!(decoded.events.iter().map(|e| (e.thread.as_str(), e.from.as_str(), e.text.as_str())).collect::<Vec<_>>(), vec![(THREAD, "ada-example", "Are you free on Thursday?")], "the seat's own turn is no event");
    let again: Decoded = bench.run(&verbs::DECODE, &request, Vec::new(), &core).unwrap();
    assert_eq!(decoded.events.iter().map(|e| &e.id).collect::<Vec<_>>(), again.events.iter().map(|e| &e.id).collect::<Vec<_>>());
}
